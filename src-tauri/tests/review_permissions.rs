//! Permissões dos comentários pela ponte IPC (004, T038; SC-006, FR-017 a FR-020, Princípio VI).
//!
//! Fixture `review/artigo`: dona Ana; conversa aberta `…a1` aberta pela Ana; conversa resolvida
//! `…a2` aberta pela Ana, com resposta do Bruno (mensagem `…03`). Cada ação proibida que chega
//! ao núcleo volta `forbidden` com `review.json` igual byte a byte; excluir sem `confirm: true`
//! volta `confirmation_required`; editar `review.json` à mão não muda quem é a pessoa local.

mod support;

use std::path::PathBuf;

use prelo_lib::commands::AppState;
use serde_json::{json, Value};
use support::TempProject;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY,
};
use tauri::webview::InvokeRequest;
use tauri::{Manager, WebviewWindow, WebviewWindowBuilder};

const A1: &str = "000000000000000000000000000000a1";
const A2: &str = "000000000000000000000000000000a2";
const MSG_ANA_A2: &str = "00000000000000000000000000000002";
const MSG_BRUNO_A2: &str = "00000000000000000000000000000003";

struct Harness {
    _app: tauri::App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    _settings: tempfile::TempDir,
    _project: TempProject,
    root: PathBuf,
}

/// Projeto da fixture aberto com `name` como pessoa local; `prepare` mexe nos arquivos antes.
fn harness_with(name: &str, prepare: impl FnOnce(&std::path::Path)) -> Harness {
    let settings_dir = tempfile::tempdir().unwrap();
    let settings = settings_dir.path().join("settings.json");
    std::fs::write(&settings, json!({ "displayName": name }).to_string()).unwrap();
    let app = prelo_lib::configure_with_state(
        mock_builder(),
        AppState::default().with_settings_path(settings),
    )
    .build(mock_context(noop_assets()))
    .unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let project = TempProject::from_fixture("review/artigo");
    let root = project.root();
    prepare(&root);
    app.state::<AppState>().open_project(&root).unwrap();
    Harness {
        _app: app,
        window,
        _settings: settings_dir,
        _project: project,
        root,
    }
}

fn harness(name: &str) -> Harness {
    harness_with(name, |_| {})
}

impl Harness {
    fn invoke(&self, cmd: &str, body: Value) -> Result<Value, Value> {
        let url = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        get_ipc_response(
            &self.window,
            InvokeRequest {
                cmd: cmd.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: url.parse().unwrap(),
                body: InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|b| b.deserialize::<Value>().expect("resposta não é JSON"))
    }

    fn review_bytes(&self) -> Vec<u8> {
        std::fs::read(self.root.join(".prelo/review.json")).unwrap()
    }

    /// `cmd` recusado com `code` e `review.json` igual byte a byte.
    fn refused(&self, cmd: &str, body: Value, code: &str) {
        let before = self.review_bytes();
        assert_eq!(
            self.invoke(cmd, body.clone()),
            Err(json!(code)),
            "{cmd} {body}"
        );
        assert_eq!(
            self.review_bytes(),
            before,
            "{cmd} {body} mudou review.json"
        );
    }
}

#[test]
fn forbidden_actions_change_nothing() {
    let h = harness("Bruno");
    h.refused(
        "delete_message",
        json!({ "threadId": A2, "messageId": MSG_ANA_A2 }),
        "forbidden",
    );
    h.refused(
        "delete_thread",
        json!({ "threadId": A1, "confirm": true }),
        "forbidden",
    );
    h.refused("delete_resolved", json!({ "confirm": true }), "forbidden");
}

#[test]
fn deleting_without_confirmation_is_refused() {
    for name in ["Ana", "Bruno"] {
        let h = harness(name);
        for body in [
            json!({ "threadId": A1, "confirm": false }),
            json!({ "threadId": A1 }),
        ] {
            h.refused("delete_thread", body, "confirmation_required");
        }
        for body in [json!({ "confirm": false }), json!({})] {
            h.refused("delete_resolved", body, "confirmation_required");
        }
    }
}

#[test]
fn allowed_actions_work() {
    let h = harness("Bruno");
    let thread = h
        .invoke(
            "delete_message",
            json!({ "threadId": A2, "messageId": MSG_BRUNO_A2 }),
        )
        .unwrap();
    assert_eq!(thread["messages"][1]["deleted"], true);
    assert_eq!(thread["messages"][1]["body"], "");

    let ana = harness("Ana");
    assert_eq!(
        ana.invoke("delete_thread", json!({ "threadId": A1, "confirm": true }))
            .unwrap(),
        json!({})
    );
    assert_eq!(
        ana.invoke("delete_resolved", json!({ "confirm": true }))
            .unwrap(),
        json!({ "deleted": 1 })
    );
    let saved: Value = serde_json::from_slice(&ana.review_bytes()).unwrap();
    assert_eq!(saved["threads"], json!({}));
    assert_eq!(saved["tombstones"][A1]["by"], "Ana");
    assert_eq!(saved["tombstones"][A2]["by"], "Ana");
}

#[test]
fn editing_review_json_by_hand_grants_nothing() {
    // Alguém troca `openedBy` de a1 para "Bruno" e põe Bruno como autor da mensagem da Ana. A
    // pessoa local continua sendo Carla, que não ganha nada com isso.
    let h = harness_with("Carla", |root| {
        let path = root.join(".prelo/review.json");
        let mut doc: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        doc["threads"][A1]["openedBy"] = json!("Bruno");
        doc["threads"][A2]["messages"][0]["author"] = json!("Bruno");
        std::fs::write(&path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
    });
    h.refused(
        "delete_thread",
        json!({ "threadId": A1, "confirm": true }),
        "forbidden",
    );
    h.refused(
        "delete_message",
        json!({ "threadId": A2, "messageId": MSG_ANA_A2 }),
        "forbidden",
    );
    h.refused("delete_resolved", json!({ "confirm": true }), "forbidden");
}

#[test]
fn ownership_is_claimed_once() {
    let h = harness("Bruno");
    assert_eq!(
        h.invoke("claim_ownership", json!({})),
        Err(json!("owner_already_set"))
    );

    let free = harness_with("Bruno", |root| {
        let path = root.join(".prelo/project.json");
        let mut doc: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        doc.as_object_mut().unwrap().remove("owner");
        std::fs::write(&path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
    });
    free.refused("delete_resolved", json!({ "confirm": true }), "forbidden");
    assert_eq!(
        free.invoke("claim_ownership", json!({})).unwrap(),
        json!({ "owner": "Bruno" })
    );
    assert_eq!(
        free.invoke("get_identity", json!({})).unwrap()["isOwner"],
        true
    );
    assert_eq!(
        free.invoke("delete_resolved", json!({ "confirm": true }))
            .unwrap(),
        json!({ "deleted": 1 })
    );
    assert_eq!(
        free.invoke("claim_ownership", json!({})),
        Err(json!("owner_already_set"))
    );
}

#[test]
fn malformed_arguments_are_refused() {
    let h = harness("Ana");
    for (cmd, body) in [
        (
            "delete_thread",
            json!({ "threadId": A1, "confirm": true, "author": "Ana" }),
        ),
        ("delete_thread", json!({ "threadId": A1, "confirm": "sim" })),
        ("delete_message", json!({ "threadId": A2 })),
        ("delete_resolved", json!({ "confirm": true, "as": "Ana" })),
        ("claim_ownership", json!({ "name": "Ana" })),
        (
            "reanchor_thread",
            json!({ "threadId": A1, "path": "main.typ", "from": -1, "to": 3 }),
        ),
    ] {
        h.refused(cmd, body, "invalid_arguments");
    }
}

#[test]
fn reanchor_outside_the_project_is_out_of_scope() {
    let h = harness("Ana");
    h.refused(
        "reanchor_thread",
        json!({ "threadId": A1, "path": "../fora.typ", "from": 0, "to": 2 }),
        "out_of_scope",
    );
}
