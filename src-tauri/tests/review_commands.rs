//! Comandos de conversa da US1 pela ponte IPC (004, T020; contracts/ipc.md "Conversas").
//!
//! - o autor vem sempre do `settings.json` lido pelo núcleo: argumento `author` (ou qualquer
//!   extra) → `invalid_arguments`, sem criar nada;
//! - `path` fora da raiz → `out_of_scope`;
//! - `create_thread`, `reply`, `list_threads` e `known_names` respondem no formato do contrato
//!   e emitem `ReviewUpdate` `changed`.

mod support;

use std::path::PathBuf;
use std::sync::mpsc;

use prelo_lib::commands::AppState;
use serde_json::{json, Value};
use support::TempProject;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY,
};
use tauri::webview::InvokeRequest;
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    _settings: tempfile::TempDir,
    _project: TempProject,
    root: PathBuf,
}

fn harness(name: Option<&str>) -> Harness {
    let settings_dir = tempfile::tempdir().unwrap();
    let settings = settings_dir.path().join("Prelo").join("settings.json");
    if let Some(name) = name {
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(&settings, json!({ "displayName": name }).to_string()).unwrap();
    }
    let state = AppState::default().with_settings_path(settings);
    let app = prelo_lib::configure_with_state(mock_builder(), state)
        .build(mock_context(noop_assets()))
        .expect("app de teste não montou");
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("janela de teste não abriu");
    let project = TempProject::from_fixture("review/artigo");
    let root = project.root();
    app.state::<AppState>().open_project(&root).unwrap();
    Harness {
        app,
        window,
        _settings: settings_dir,
        _project: project,
        root,
    }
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

    fn review_json(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.root.join(".prelo/review.json")).unwrap())
            .unwrap()
    }
}

/// Posição UTF-16 de `needle` em `main.typ` da fixture.
fn range_of(root: &std::path::Path, needle: &str) -> (usize, usize) {
    let text = std::fs::read_to_string(root.join("main.typ")).unwrap();
    let from = text[..text.find(needle).unwrap()].encode_utf16().count();
    (from, from + needle.encode_utf16().count())
}

#[test]
fn create_reply_list_and_names() {
    let h = harness(Some("Bruno"));
    let (tx, rx) = mpsc::channel();
    h.app.state::<AppState>().subscribe_review(move |u| {
        let _ = tx.send(u.clone());
    });
    let _ = rx.try_iter().count();
    h.invoke("open_file", json!({ "path": "main.typ" }))
        .unwrap();
    let (from, to) = range_of(&h.root, "retrabalho");

    let thread = h
        .invoke(
            "create_thread",
            json!({ "path": "main.typ", "from": from, "to": to, "body": "Fonte?" }),
        )
        .unwrap();
    assert_eq!(thread["quote"], "retrabalho");
    assert_eq!(thread["openedBy"], "Bruno");
    assert_eq!(thread["range"], json!({ "from": from, "to": to }));
    assert_eq!(thread["messages"][0]["can"], json!({ "delete": true }));
    let id = thread["id"].as_str().unwrap().to_owned();
    assert!(h.review_json()["threads"][&id].is_object());
    let changed: Vec<_> = rx.try_iter().filter(|u| u.reason == "changed").collect();
    assert!(!changed.is_empty(), "ReviewUpdate changed depois de criar");
    assert!(changed
        .last()
        .unwrap()
        .ranges
        .iter()
        .any(|r| r.thread_id == id));

    let replied = h
        .invoke(
            "reply",
            json!({ "threadId": id, "body": "@{Ana} confere?" }),
        )
        .unwrap();
    assert_eq!(replied["messages"][1]["mentions"], json!(["Ana"]));

    let open = h
        .invoke("list_threads", json!({ "status": "open" }))
        .unwrap();
    let ids: Vec<_> = open
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].clone())
        .collect();
    assert!(ids.contains(&json!(id)));
    let resolved = h
        .invoke("list_threads", json!({ "status": "resolved" }))
        .unwrap();
    assert_eq!(
        resolved.as_array().unwrap().len(),
        1,
        "a resolvida da fixture"
    );

    assert_eq!(
        h.invoke("known_names", json!({})).unwrap(),
        json!(["Ana", "Bruno"])
    );
}

#[test]
fn author_never_comes_from_arguments() {
    let h = harness(Some("Bruno"));
    h.invoke("open_file", json!({ "path": "main.typ" }))
        .unwrap();
    let (from, to) = range_of(&h.root, "retrabalho");
    let before = h.review_json();
    assert_eq!(
        h.invoke(
            "create_thread",
            json!({ "path": "main.typ", "from": from, "to": to, "body": "x", "author": "Ana" }),
        ),
        Err(json!("invalid_arguments"))
    );
    assert_eq!(
        h.invoke(
            "reply",
            json!({ "threadId": "000000000000000000000000000000a1", "body": "x", "author": "Ana" }),
        ),
        Err(json!("invalid_arguments"))
    );
    for (cmd, body) in [
        ("list_threads", json!({ "status": "talvez" })),
        ("list_threads", json!({})),
        ("known_names", json!({ "x": 1 })),
        (
            "create_thread",
            json!({ "path": "main.typ", "from": -1, "to": 2, "body": "x" }),
        ),
    ] {
        assert_eq!(
            h.invoke(cmd, body.clone()),
            Err(json!("invalid_arguments")),
            "{cmd} {body}"
        );
    }
    assert_eq!(h.review_json(), before, "nada gravado");
}

#[test]
fn without_display_name_nothing_is_created() {
    let h = harness(None);
    h.invoke("open_file", json!({ "path": "main.typ" }))
        .unwrap();
    let (from, to) = range_of(&h.root, "retrabalho");
    assert_eq!(
        h.invoke(
            "create_thread",
            json!({ "path": "main.typ", "from": from, "to": to, "body": "x" }),
        ),
        Err(json!("no_display_name"))
    );
}

#[test]
fn path_outside_the_project_is_out_of_scope() {
    let h = harness(Some("Bruno"));
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("fora.typ"), "fora").unwrap();
    for path in [
        "../fora.typ".to_owned(),
        outside
            .path()
            .join("fora.typ")
            .to_string_lossy()
            .into_owned(),
    ] {
        assert_eq!(
            h.invoke(
                "create_thread",
                json!({ "path": path, "from": 0, "to": 2, "body": "x" }),
            ),
            Err(json!("out_of_scope")),
            "{path}"
        );
    }
    if support::symlink(&outside.path().join("fora.typ"), &h.root.join("link.typ")).is_ok() {
        assert_eq!(
            h.invoke(
                "create_thread",
                json!({ "path": "link.typ", "from": 0, "to": 2, "body": "x" }),
            ),
            Err(json!("out_of_scope"))
        );
    }
}

#[test]
fn set_thread_status_resolves_and_reopens() {
    let h = harness(Some("Bruno"));
    let (tx, rx) = mpsc::channel();
    h.app.state::<AppState>().subscribe_review(move |u| {
        let _ = tx.send(u.clone());
    });
    h.invoke("open_file", json!({ "path": "main.typ" }))
        .unwrap();
    let _ = rx.try_iter().count();
    let (from, to) = range_of(&h.root, "retrabalho");
    let id = h
        .invoke(
            "create_thread",
            json!({ "path": "main.typ", "from": from, "to": to, "body": "Fonte?" }),
        )
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let _ = rx.try_iter().count();

    let resolved = h
        .invoke(
            "set_thread_status",
            json!({ "threadId": id, "status": "resolved" }),
        )
        .unwrap();
    assert_eq!(resolved["status"], "resolved");
    assert_eq!(resolved["statusBy"], "Bruno");
    let update = rx
        .try_iter()
        .last()
        .expect("ReviewUpdate depois de resolver");
    assert_eq!(update.reason, "changed");
    assert!(update.ranges.iter().all(|r| r.thread_id != id));
    assert_eq!(h.review_json()["threads"][&id]["status"], "resolved");

    let reopened = h
        .invoke(
            "set_thread_status",
            json!({ "threadId": id, "status": "open" }),
        )
        .unwrap();
    assert_eq!(reopened["status"], "open");
    assert_eq!(reopened["range"], json!({ "from": from, "to": to }));

    for body in [
        json!({ "threadId": id, "status": "talvez" }),
        json!({ "threadId": id }),
        json!({ "threadId": id, "status": "open", "author": "Ana" }),
        json!({ "threadId": id, "status": "accepted" }),
    ] {
        assert_eq!(
            h.invoke("set_thread_status", body.clone()),
            Err(json!("invalid_arguments")),
            "{body}"
        );
    }
    assert_eq!(
        h.invoke(
            "set_thread_status",
            json!({ "threadId": "0".repeat(32), "status": "open" })
        ),
        Err(json!("not_found"))
    );
}
