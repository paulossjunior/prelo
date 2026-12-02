//! Segurança dos arquivos de revisão no projeto aberto (004; T008, T009; SC-004, FR-030 a
//! FR-034; data-model.md ReviewFile e CrdtState).
//!
//! T008: cada `review.json` adulterado de `tests/fixtures/review/adulterados` (e os gerados
//! aqui: > 16 MiB, 5.001 conversas, link simbólico) abre o projeto em até 1 s com o aviso
//! certo, o projeto edita normalmente e o arquivo fica intacto byte a byte.
//!
//! T009: cada `.prelo/crdt/<id>.yjs` adulterado vira `crdt_state_invalid`, o documento é
//! recriado do disco, as conversas daquele arquivo ficam sem trecho e, antes de regravar o
//! estado, o inválido é copiado para `<id>.yjs.invalid-<ts>`.

mod support;

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use prelo_lib::commands::{AppState, Change};
use prelo_lib::review::ReviewUpdate;
use serde_json::{json, Value};
use support::TempProject;

const MAIN_STATE: &str = ".prelo/crdt/0d17b34bf40cb67e2d6ed40719b4f764.yjs";
const THREAD: &str = "000000000000000000000000000000a1";
const WAIT: Duration = Duration::from_secs(5);

fn subscribed() -> (AppState, Receiver<ReviewUpdate>) {
    let state = AppState::default();
    let (tx, rx) = mpsc::channel();
    state.subscribe_review(move |update: &ReviewUpdate| {
        let _ = tx.send(update.clone());
    });
    (state, rx)
}

/// Projeto `artigo` com `.prelo/review.json` trocado por `review`.
fn artigo_with(review: &[u8]) -> TempProject {
    let project = TempProject::from_fixture("review/artigo");
    project.write(".prelo/review.json", review);
    project
}

fn tampered(case: &str) -> Vec<u8> {
    std::fs::read(
        support::fixtures_dir()
            .join("review/adulterados")
            .join(case)
            .join(".prelo/review.json"),
    )
    .expect("fixture adulterada")
}

fn codes(update: &ReviewUpdate) -> Vec<String> {
    update.warnings.iter().map(|w| w.code.clone()).collect()
}

/// Abre o projeto e devolve o primeiro `ReviewUpdate` (`loaded`) e o tempo de abertura.
fn open(state: &AppState, rx: &Receiver<ReviewUpdate>, root: &Path) -> (ReviewUpdate, Duration) {
    let started = Instant::now();
    state.open_project(root).expect("projeto abre");
    let update = rx.recv_timeout(WAIT).expect("ReviewUpdate ao abrir");
    (update, started.elapsed())
}

/// O projeto edita normalmente: abre `main.typ` e insere texto no início.
fn edits(state: &AppState) {
    let opened = state.open_file("main.typ").expect("abre main.typ");
    let change = Change {
        from: 0,
        to: 0,
        insert: "// ok\n".into(),
    };
    state
        .edit_file("main.typ", opened.version, &[change])
        .expect("edita main.typ");
}

fn check_case(name: &str, review: &[u8], want: &str, count: Option<u64>) {
    let project = artigo_with(review);
    let (state, rx) = subscribed();
    let (update, elapsed) = open(&state, &rx, &project.root());
    assert!(
        elapsed <= Duration::from_secs(1),
        "{name}: abriu em {elapsed:?}"
    );
    assert!(
        codes(&update).contains(&want.to_owned()),
        "{name}: {:?}",
        update.warnings
    );
    if let Some(count) = count {
        let warning = update.warnings.iter().find(|w| w.code == want).unwrap();
        assert_eq!(
            warning.detail.as_ref().and_then(|d| d["count"].as_u64()),
            Some(count),
            "{name}"
        );
    }
    edits(&state);
    assert_eq!(
        std::fs::read(project.path(".prelo/review.json")).unwrap(),
        review,
        "{name}: review.json intacto"
    );
}

// ---- T008 ---------------------------------------------------------------------------------

#[test]
fn valid_fixture_has_no_warning_and_counts_threads() {
    let project = TempProject::from_fixture("review/artigo");
    let (state, rx) = subscribed();
    let (update, _) = open(&state, &rx, &project.root());
    assert_eq!(update.reason, "loaded");
    assert!(update.warnings.is_empty(), "{:?}", update.warnings);
    assert_eq!((update.open, update.resolved), (1, 1));
}

#[test]
fn whole_file_invalid_cases() {
    for case in ["json-invalido", "truncado", "schema-ausente"] {
        check_case(case, &tampered(case), "review_json_invalid", None);
    }
}

#[test]
fn newer_schema_is_read_only() {
    check_case("schema-2", &tampered("schema-2"), "review_json_newer", None);
}

#[test]
fn invalid_threads_are_skipped_one_by_one() {
    for case in [
        "id-fora-do-padrao",
        "file-pontoponto",
        "file-absoluto",
        "file-contrabarra",
        "file-nulo",
        "anchor-base64-invalido",
        "anchor-grande",
        "mensagem-grande",
        "nome-grande",
        "misturada",
    ] {
        check_case(case, &tampered(case), "review_threads_skipped", Some(1));
    }
}

#[test]
fn hostile_content_is_just_text() {
    let review = tampered("conteudo-hostil");
    let project = artigo_with(&review);
    let (state, rx) = subscribed();
    let (update, _) = open(&state, &rx, &project.root());
    assert!(update.warnings.is_empty(), "{:?}", update.warnings);
    assert_eq!(update.open, 1);
}

#[test]
fn larger_than_16_mib_is_invalid() {
    let mut review = tampered("misturada");
    review.resize(16 * 1024 * 1024 + 1, b' ');
    check_case("> 16 MiB", &review, "review_json_invalid", None);
}

#[test]
fn more_than_5000_threads_is_invalid() {
    let base: Value = serde_json::from_slice(&tampered("conteudo-hostil")).unwrap();
    let thread = base["threads"][THREAD].clone();
    let threads: serde_json::Map<String, Value> = (0..5_001)
        .map(|i| (format!("{i:032x}"), thread.clone()))
        .collect();
    let review = serde_json::to_vec(&json!({ "schema": 1, "threads": threads })).unwrap();
    check_case("5.001 conversas", &review, "review_json_invalid", None);
}

#[test]
fn thread_file_that_links_outside_is_skipped() {
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("segredo.typ"), "segredo").unwrap();
    let mut review: Value = serde_json::from_slice(&tampered("conteudo-hostil")).unwrap();
    review["threads"][THREAD]["file"] = json!("fora.typ");
    let review = serde_json::to_vec(&review).unwrap();
    let project = artigo_with(&review);
    if support::symlink(
        &outside.path().join("segredo.typ"),
        &project.path("fora.typ"),
    )
    .is_err()
    {
        eprintln!("sem permissão para criar link simbólico; caso pulado");
        return;
    }
    let (state, rx) = subscribed();
    let (update, _) = open(&state, &rx, &project.root());
    assert!(codes(&update).contains(&"review_threads_skipped".to_owned()));
    assert_eq!(update.open, 0);
}

#[test]
fn review_json_that_is_a_symlink_is_invalid_and_not_followed() {
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("review.json");
    std::fs::write(&target, tampered("conteudo-hostil")).unwrap();
    let project = TempProject::from_fixture("review/artigo");
    std::fs::remove_file(project.path(".prelo/review.json")).unwrap();
    if support::symlink(&target, &project.path(".prelo/review.json")).is_err() {
        eprintln!("sem permissão para criar link simbólico; caso pulado");
        return;
    }
    let (state, rx) = subscribed();
    let (update, _) = open(&state, &rx, &project.root());
    assert!(codes(&update).contains(&"review_json_invalid".to_owned()));
    assert_eq!(update.open, 0);
}

// ---- T009 ---------------------------------------------------------------------------------

/// `ranges` do arquivo aberto depois de `open_file`.
fn ranges_after_open(state: &AppState, rx: &Receiver<ReviewUpdate>) -> ReviewUpdate {
    state.open_file("main.typ").expect("abre main.typ");
    rx.recv_timeout(WAIT)
        .expect("ReviewUpdate ao abrir arquivo")
}

#[test]
fn valid_state_resolves_fixture_anchor() {
    let project = TempProject::from_fixture("review/artigo");
    let (state, rx) = subscribed();
    open(&state, &rx, &project.root());
    let update = ranges_after_open(&state, &rx);
    assert!(update.warnings.is_empty(), "{:?}", update.warnings);
    let range = update
        .ranges
        .iter()
        .find(|r| r.thread_id == THREAD)
        .expect("conversa ancorada");
    assert_eq!(range.path, "main.typ");
    let text = std::fs::read_to_string(project.path("main.typ")).unwrap();
    let units: Vec<u16> = text.encode_utf16().collect();
    let quote = String::from_utf16(&units[range.from as usize..range.to as usize]).unwrap();
    assert_eq!(quote, "comentários ancorados");
}

fn tampered_states(original: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    let newline = original.iter().position(|&b| b == b'\n').unwrap();
    let body = &original[newline + 1..];
    let with = |header: &str| [header.as_bytes(), b"\n", body].concat();
    let mut corrupt = original.to_vec();
    let n = corrupt.len();
    corrupt.truncate(n - 3);
    corrupt.extend_from_slice(&[0xff, 0xff, 0xff, 0xff]);
    let mut huge = original.to_vec();
    huge.resize(32 * 1024 * 1024 + 1, 0);
    vec![
        ("cabeçalho inválido", with("lixo")),
        (
            "path que não gera o id",
            with(r#"{"schema":1,"path":"outro.typ"}"#),
        ),
        (
            "path fora da raiz",
            with(r#"{"schema":1,"path":"../main.typ"}"#),
        ),
        ("update corrompido", corrupt),
        ("> 32 MiB", huge),
    ]
}

#[test]
fn invalid_crdt_state_is_recreated_and_backed_up() {
    let original = std::fs::read(
        support::fixtures_dir()
            .join("review/artigo")
            .join(MAIN_STATE),
    )
    .unwrap();
    for (name, bad) in tampered_states(&original) {
        let project = TempProject::from_fixture("review/artigo");
        project.write(MAIN_STATE, &bad);
        let (state, rx) = subscribed();
        open(&state, &rx, &project.root());
        let update = ranges_after_open(&state, &rx);

        let warning = update
            .warnings
            .iter()
            .find(|w| w.code == "crdt_state_invalid")
            .unwrap_or_else(|| panic!("{name}: {:?}", update.warnings));
        assert_eq!(
            warning.detail.as_ref().and_then(|d| d["path"].as_str()),
            Some("main.typ"),
            "{name}"
        );
        assert!(
            update.ranges.iter().all(|r| r.thread_id != THREAD),
            "{name}: conversa deveria ficar sem trecho"
        );
        // Nada é gravado só por abrir.
        assert_eq!(
            std::fs::read(project.path(MAIN_STATE)).unwrap(),
            bad,
            "{name}"
        );

        // Editar e salvar regrava o estado, com a cópia do inválido antes.
        let opened = state.open_file("main.typ").unwrap();
        state
            .edit_file(
                "main.typ",
                opened.version,
                &[Change {
                    from: 0,
                    to: 0,
                    insert: "x".into(),
                }],
            )
            .unwrap();
        assert!(state
            .autosave(Instant::now() + Duration::from_secs(3600))
            .is_empty());

        let crdt = project.path(".prelo/crdt");
        let copies: Vec<_> = std::fs::read_dir(&crdt)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with("0d17b34bf40cb67e2d6ed40719b4f764.yjs.invalid-"))
            .collect();
        assert_eq!(copies.len(), 1, "{name}: {copies:?}");
        assert_eq!(
            std::fs::read(crdt.join(&copies[0])).unwrap(),
            bad,
            "{name}: cópia fiel"
        );
        let rewritten = std::fs::read(project.path(MAIN_STATE)).unwrap();
        assert!(
            rewritten.starts_with(br#"{"schema":1,"path":"main.typ"}"#),
            "{name}: estado regravado"
        );
    }
}
