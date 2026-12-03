//! Contagem de conversas abertas no outline pelo núcleo (004, US4; FR-013, research.md R10).
//!
//! Fixture `review/artigo`: conversa aberta `…a1` em "comentários ancorados" (seção Introdução
//! do `main.typ`) e conversa resolvida `…a2` em `cap/metodo.typ`. A contagem sai do estado em
//! disco antes de qualquer arquivo abrir no editor e acompanha criar e resolver sem recompilar.

mod support;

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use prelo_lib::commands::AppState;
use prelo_lib::compile::preview::PreviewUpdate;
use prelo_lib::review::file::Status;
use serde_json::json;
use support::TempProject;

const A1: &str = "000000000000000000000000000000a1";

struct Session {
    state: AppState,
    updates: Receiver<PreviewUpdate>,
    _settings: tempfile::TempDir,
    _project: TempProject,
}

impl Session {
    fn open() -> Self {
        let settings = tempfile::tempdir().unwrap();
        let path = settings.path().join("settings.json");
        std::fs::write(&path, json!({ "displayName": "Ana" }).to_string()).unwrap();
        let state = AppState::default().with_settings_path(path);
        let (tx, updates) = mpsc::channel();
        state.subscribe_preview(move |update: &PreviewUpdate| {
            let _ = tx.send(update.clone());
        });
        let project = TempProject::from_fixture("review/artigo");
        state.open_project(&project.root()).expect("abrir projeto");
        let s = Self {
            state,
            updates,
            _settings: settings,
            _project: project,
        };
        s.wait_ok();
        s
    }

    fn wait_ok(&self) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let update = self
                .updates
                .recv_timeout(left)
                .expect("nenhuma prévia boa no prazo");
            if update.ok {
                return;
            }
        }
    }

    /// `(título, conversas abertas)` de cada seção, em ordem.
    fn counts(&self) -> Vec<(String, u32)> {
        self.state
            .outline()
            .expect("outline")
            .into_iter()
            .map(|i| (i.title, i.open_comments))
            .collect()
    }

    fn utf16_range(&self, path: &str, needle: &str) -> (u32, u32) {
        let text = self.state.open_file(path).expect("open_file").text;
        let byte = text.find(needle).unwrap();
        let from = text[..byte].encode_utf16().count() as u32;
        (from, from + needle.encode_utf16().count() as u32)
    }
}

fn counts(pairs: &[(&str, u32)]) -> Vec<(String, u32)> {
    pairs.iter().map(|(t, n)| ((*t).to_owned(), *n)).collect()
}

#[test]
fn outline_counts_open_threads_per_section_and_follows_actions() {
    let s = Session::open();
    // Nenhum arquivo aberto no editor ainda: o trecho vem de `.prelo/crdt`.
    assert_eq!(
        s.counts(),
        counts(&[("Introdução", 1), ("Método", 0), ("Resultados", 0)])
    );

    let (from, to) = s.utf16_range("main.typ", "reduzem retrabalho");
    s.state
        .create_thread("main.typ", from, to, "Qual a fonte?")
        .expect("create_thread");
    assert_eq!(
        s.counts(),
        counts(&[("Introdução", 1), ("Método", 0), ("Resultados", 1)])
    );

    s.state
        .set_thread_status(A1, Status::Resolved)
        .expect("resolver");
    assert_eq!(
        s.counts(),
        counts(&[("Introdução", 0), ("Método", 0), ("Resultados", 1)])
    );
}

#[test]
fn outline_items_serialize_open_comments() {
    let s = Session::open();
    let items = serde_json::to_value(s.state.outline().unwrap()).unwrap();
    assert_eq!(items[0]["openComments"], 1);
    assert_eq!(items[1]["openComments"], 0);
}
