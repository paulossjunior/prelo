//! Comandos de identidade da 004 (T019, lado do núcleo; contracts/ipc.md "Identidade e dono";
//! FR-005, FR-020, FR-027).
//!
//! - `get_identity` devolve o nome de exibição lido pelo núcleo e o dono do projeto aberto;
//!   sem projeto, `owner` é `null` e `isOwner` é `false`;
//! - `set_display_name` apara e valida o nome (`invalid_name`), grava nas preferências e não
//!   aceita argumentos extras;
//! - `subscribe_review` está registrado e aceita só o canal.
//!
//! O `settings.json` dos testes fica numa pasta temporária (`AppState::with_settings_path`):
//! nenhum teste toca as preferências reais da máquina.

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
use tauri::{App, Manager, WebviewWindow, WebviewWindowBuilder};

struct Harness {
    app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
    _settings: tempfile::TempDir,
    settings: PathBuf,
}

fn harness() -> Harness {
    let settings_dir = tempfile::tempdir().unwrap();
    let settings = settings_dir.path().join("Prelo").join("settings.json");
    let state = AppState::default().with_settings_path(settings.clone());
    let app = prelo_lib::configure_with_state(mock_builder(), state)
        .build(mock_context(noop_assets()))
        .expect("app de teste não montou");
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .expect("janela de teste não abriu");
    Harness {
        app,
        window,
        _settings: settings_dir,
        settings,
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

    fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state::<AppState>()
    }
}

#[test]
fn identity_without_name_or_project() {
    let h = harness();
    assert_eq!(
        h.invoke("get_identity", json!({})).unwrap(),
        json!({ "displayName": null, "owner": null, "isOwner": false })
    );
}

#[test]
fn set_display_name_trims_saves_and_is_read_back() {
    let h = harness();
    assert_eq!(
        h.invoke("set_display_name", json!({ "name": "  Ana  " }))
            .unwrap(),
        json!({ "displayName": "Ana" })
    );
    let saved: Value = serde_json::from_slice(&std::fs::read(&h.settings).unwrap()).unwrap();
    assert_eq!(saved["displayName"], "Ana");
    assert_eq!(
        h.invoke("get_identity", json!({})).unwrap()["displayName"],
        "Ana"
    );
}

#[test]
fn invalid_names_are_refused() {
    let h = harness();
    for name in [
        json!(""),
        json!("   "),
        json!("N".repeat(101)),
        json!("Ana\u{7}"),
    ] {
        assert_eq!(
            h.invoke("set_display_name", json!({ "name": name })),
            Err(json!("invalid_name")),
            "{name}"
        );
    }
    assert!(!h.settings.exists());
}

#[test]
fn malformed_arguments_are_refused() {
    let h = harness();
    for body in [
        json!({}),
        json!({ "name": 7 }),
        json!({ "name": "Ana", "author": "Bruno" }),
        json!(["Ana"]),
    ] {
        assert_eq!(
            h.invoke("set_display_name", body.clone()),
            Err(json!("invalid_arguments")),
            "{body}"
        );
    }
    assert_eq!(
        h.invoke("get_identity", json!({ "as": "Bruno" })),
        Err(json!("invalid_arguments"))
    );
}

#[test]
fn owner_comes_from_the_open_project() {
    let h = harness();
    let project = TempProject::from_fixture("review/artigo");
    h.state().open_project(&project.root()).unwrap();
    assert_eq!(
        h.invoke("get_identity", json!({})).unwrap(),
        json!({ "displayName": null, "owner": "Ana", "isOwner": false })
    );
    h.invoke("set_display_name", json!({ "name": "Ana" }))
        .unwrap();
    assert_eq!(
        h.invoke("get_identity", json!({})).unwrap(),
        json!({ "displayName": "Ana", "owner": "Ana", "isOwner": true })
    );
}

#[test]
fn subscribe_review_is_registered() {
    let h = harness();
    // Sem o canal o Tauri recusa antes do núcleo, como no `subscribe_preview`; a mensagem
    // cita a chave que falta, o que só acontece com comando registrado.
    let err = h.invoke("subscribe_review", json!({})).unwrap_err();
    assert!(
        err.as_str()
            .is_some_and(|e| e.contains("missing required key channel")),
        "{err}"
    );
    let unknown = h.invoke("subscribe_reviews", json!({})).unwrap_err();
    assert!(
        !unknown
            .as_str()
            .unwrap_or_default()
            .contains("missing required key"),
        "{unknown}"
    );
}
