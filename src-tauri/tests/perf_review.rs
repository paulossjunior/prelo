//! Desempenho da revisão com muitas conversas (004, T054; SC-005).
//!
//! Artigo de 40 páginas com texto literal (gerado no teste, sem nada versionado) e 500
//! conversas abertas espalhadas pelo texto. Mede, pela mesma cadeia do app (`AppState`):
//!
//! - **criar, resolver e reabrir → `ReviewUpdate`**: da chamada do comando até o evento chegar
//!   ao assinante, com 500 conversas no projeto (SC-005: p95 ≤ 200 ms);
//! - **edição → `PreviewUpdate`** com as 500 conversas carregadas: a revisão não pode pesar na
//!   prévia (SC-001 da 003: 100 ms por padrão; o CI usa a guarda de 250 ms por
//!   `PRELO_PERF_LIMIT_MS`).
//!
//! Só roda com a feature `perf` e em `--release`: job "perf" do CI,
//! `cargo test --release --features perf --test perf_review -- --nocapture`.
//! `PRELO_PERF_REVIEW_LIMIT_MS` e `PRELO_PERF_LIMIT_MS` mudam os limites.
#![cfg(feature = "perf")]

mod support;

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use prelo_lib::commands::{AppState, Change};
use prelo_lib::compile::preview::PreviewUpdate;
use prelo_lib::review::file::Status;
use prelo_lib::review::ReviewUpdate;
use serde_json::json;
use support::TempProject;

/// Conversas no projeto.
const THREADS: usize = 500;
/// Ações de estado medidas (cada uma: resolver e depois reabrir).
const STATUS_ACTIONS: usize = 100;
/// Edições medidas com as conversas carregadas, depois do aquecimento.
const EDITS: usize = 40;
const WARMUP: usize = 5;
/// SC-005.
const REVIEW_LIMIT_MS: u64 = 200;
/// Meta da prévia no computador de referência (SC-001 da 003). O CI passa
/// `PRELO_PERF_LIMIT_MS=250`, guarda contra ruído das máquinas compartilhadas (research R13
/// da 003); fora do CI vale a meta (achado 13 do QA T058).
const PREVIEW_LIMIT_MS: u64 = 100;
const WAIT: Duration = Duration::from_secs(120);

fn limit(var: &str, default: u64) -> Duration {
    Duration::from_millis(
        std::env::var(var)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default),
    )
}

fn p(samples: &[Duration], q: f64) -> Duration {
    let mut sorted = samples.to_vec();
    sorted.sort();
    let i = ((sorted.len() as f64 * q).ceil() as usize).clamp(1, sorted.len()) - 1;
    sorted[i]
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Artigo de 40+ páginas A4 só com texto literal: 40 seções de 6 parágrafos.
fn article() -> String {
    let words = [
        "revisão",
        "colaborativa",
        "texto",
        "acadêmico",
        "orientador",
        "trecho",
        "comentário",
        "método",
        "resultado",
        "análise",
        "entrevista",
        "participante",
        "dados",
        "estudo",
    ];
    let mut out = String::from("#set page(paper: \"a4\")\n#set heading(numbering: \"1.1\")\n\n");
    let mut k = 0usize;
    for s in 1..=40 {
        out.push_str(&format!("= Seção {s}\n\n"));
        for _ in 0..6 {
            for _ in 0..70 {
                out.push_str(words[k % words.len()]);
                out.push(' ');
                k = k.wrapping_mul(31).wrapping_add(7) % 9973;
            }
            out.push_str("fim.\n\n");
        }
    }
    out
}

struct Live {
    state: AppState,
    previews: Receiver<PreviewUpdate>,
    reviews: Receiver<ReviewUpdate>,
    _settings: tempfile::TempDir,
    _project: TempProject,
}

impl Live {
    fn open() -> Self {
        let settings = tempfile::tempdir().unwrap();
        let path = settings.path().join("settings.json");
        std::fs::write(&path, json!({ "displayName": "Ana" }).to_string()).unwrap();
        let state = AppState::default().with_settings_path(path);
        let (tx, previews) = mpsc::channel();
        state.subscribe_preview(move |u: &PreviewUpdate| {
            let _ = tx.send(u.clone());
        });
        let project = TempProject::from_fixture("artigo-basico");
        project.write("main.typ", article());
        state.open_project(&project.root()).expect("abrir projeto");
        let (tx, reviews) = mpsc::channel();
        state.subscribe_review(move |u: &ReviewUpdate| {
            let _ = tx.send(u.clone());
        });
        let live = Self {
            state,
            previews,
            reviews,
            _settings: settings,
            _project: project,
        };
        let first = live.next_preview();
        assert!(first.pages.len() >= 40, "{} páginas", first.pages.len());
        live.drain_reviews();
        live
    }

    fn next_preview(&self) -> PreviewUpdate {
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let u = self
                .previews
                .recv_timeout(left)
                .expect("PreviewUpdate no prazo");
            if u.ok {
                return u;
            }
        }
    }

    fn drain_reviews(&self) {
        while self.reviews.try_recv().is_ok() {}
    }

    /// Roda `action` e mede até o `ReviewUpdate` seguinte chegar.
    fn timed<T>(&self, action: impl FnOnce() -> T) -> (T, Duration) {
        self.drain_reviews();
        let start = Instant::now();
        let out = action();
        self.reviews
            .recv_timeout(WAIT)
            .expect("ReviewUpdate no prazo");
        (out, start.elapsed())
    }
}

#[test]
fn quinhentas_conversas_em_artigo_de_40_paginas() {
    let live = Live::open();
    let text = live.state.open_file("main.typ").expect("open_file").text;
    let units = text.encode_utf16().count() as u32;

    // Criar: 500 conversas espalhadas pelo texto (trechos de 8 unidades).
    let step = units / (THREADS as u32 + 1);
    let mut create = Vec::with_capacity(THREADS);
    let mut ids = Vec::with_capacity(THREADS);
    for i in 0..THREADS as u32 {
        let from = step * (i + 1);
        let (view, took) = live.timed(|| {
            live.state
                .create_thread("main.typ", from, from + 8, &format!("Comentário {i}."))
                .expect("create_thread")
        });
        ids.push(view.id);
        create.push(took);
    }
    let open = live.state.list_threads(Status::Open).unwrap();
    assert_eq!(open.len(), THREADS);

    // Resolver e reabrir com as 500 no projeto.
    let (mut resolve, mut reopen) = (Vec::new(), Vec::new());
    for id in ids.iter().step_by(THREADS / STATUS_ACTIONS) {
        let (_, took) = live.timed(|| live.state.set_thread_status(id, Status::Resolved).unwrap());
        resolve.push(took);
        let (_, took) = live.timed(|| live.state.set_thread_status(id, Status::Open).unwrap());
        reopen.push(took);
    }

    // Prévia com as 500 carregadas: edições no começo do texto.
    let anchor = text.find("revisão").unwrap();
    let at = text[..anchor].encode_utf16().count();
    let mut edits = Vec::new();
    for i in 0..WARMUP + EDITS {
        let version = live.state.open_file("main.typ").unwrap().version;
        let start = Instant::now();
        live.state
            .edit_file(
                "main.typ",
                version,
                &[Change {
                    from: at,
                    to: at,
                    insert: if i % 2 == 0 {
                        "x".into()
                    } else {
                        String::new()
                    },
                }],
            )
            .expect("edit_file");
        live.next_preview();
        if i >= WARMUP {
            edits.push(start.elapsed());
        }
    }

    let review_limit = limit("PRELO_PERF_REVIEW_LIMIT_MS", REVIEW_LIMIT_MS);
    let preview_limit = limit("PRELO_PERF_LIMIT_MS", PREVIEW_LIMIT_MS);
    println!(
        "perf_review: {THREADS} conversas; criar p50 {:.1} ms, p95 {:.1} ms, máx {:.1} ms; \
         resolver p95 {:.1} ms; reabrir p95 {:.1} ms (limite {} ms); edição→PreviewUpdate \
         p50 {:.1} ms, p95 {:.1} ms (limite {} ms)",
        ms(p(&create, 0.5)),
        ms(p(&create, 0.95)),
        ms(p(&create, 1.0)),
        ms(p(&resolve, 0.95)),
        ms(p(&reopen, 0.95)),
        review_limit.as_millis(),
        ms(p(&edits, 0.5)),
        ms(p(&edits, 0.95)),
        preview_limit.as_millis(),
    );
    for (name, samples) in [
        ("criar", &create),
        ("resolver", &resolve),
        ("reabrir", &reopen),
    ] {
        assert!(
            p(samples, 0.95) <= review_limit,
            "{name}: p95 {:.1} ms acima de {} ms (SC-005)",
            ms(p(samples, 0.95)),
            review_limit.as_millis()
        );
    }
    assert!(
        p(&edits, 0.95) <= preview_limit,
        "edição→PreviewUpdate p95 {:.1} ms acima de {} ms com {THREADS} conversas",
        ms(p(&edits, 0.95)),
        preview_limit.as_millis()
    );
}
