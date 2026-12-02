//! Comentários não tocam o documento (004, T023; SC-001, Princípio I, FR-022).
//!
//! Na fixture `review/artigo`, conversas e respostas criadas pelo caminho do app (`AppState`,
//! com os `.typ` abertos e salvos) deixam:
//! - todo arquivo fora de `.prelo/` igual byte a byte ao de antes;
//! - só `.prelo/review.json` e `.prelo/crdt/*.yjs` mudados dentro de `.prelo/`;
//! - o PDF do Prelo idêntico ao de antes dos comentários.
//!
//! Com a feature `equivalence` (job "equivalence" do CI, `PRELO_TYPST_CLI`), o PDF do Prelo
//! depois dos comentários é também comparado página a página com o do `typst` 0.15.1 CLI, pelo
//! mesmo mecanismo da suíte `equivalence` da 003 (`support/cli.rs`).

#[cfg(feature = "equivalence")]
#[path = "support/cli.rs"]
mod cli;
#[cfg(feature = "equivalence")]
#[path = "support/pdf.rs"]
mod pdf;
mod support;

use std::collections::BTreeMap;
use std::path::Path;

use prelo_lib::commands::AppState;
use prelo_lib::world::ProjectWorld;
use support::TempProject;

/// Todos os arquivos da raiz (caminho relativo → bytes).
fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_string_lossy();
                out.insert(rel.replace('\\', "/"), std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn prelo_pdf(root: &Path) -> Vec<u8> {
    let mut world = ProjectWorld::open(root, "main.typ").expect("World");
    let outcome = world.compile();
    let document = outcome
        .output
        .unwrap_or_else(|| panic!("não compilou: {:?}", outcome.diagnostics));
    prelo_lib::compile::export::pdf(&document).expect("PDF")
}

fn utf16_range(text: &str, needle: &str) -> (u32, u32) {
    let from = text[..text.find(needle).unwrap()].encode_utf16().count() as u32;
    (from, from + needle.encode_utf16().count() as u32)
}

/// Abre a fixture, comenta nos dois `.typ` e salva-os pelo app.
fn comment_everywhere(project: &TempProject) -> tempfile::TempDir {
    let settings_dir = tempfile::tempdir().unwrap();
    let settings = settings_dir.path().join("Prelo").join("settings.json");
    let state = AppState::default().with_settings_path(settings);
    state.set_display_name("Bruno").unwrap();
    state.open_project(&project.root()).unwrap();
    for (file, words) in [
        (
            "main.typ",
            ["estudo", "comentários ancorados", "documento. 🎓"],
        ),
        (
            "cap/metodo.typ",
            ["entrevistas", "doze participantes", "minutos."],
        ),
    ] {
        let text = std::fs::read_to_string(project.path(file)).unwrap();
        state.open_file(file).unwrap();
        for word in words {
            let (from, to) = utf16_range(&text, word);
            let body = format!("#import \"x.typ\": * — sobre {word} `<script>`");
            let thread = state.create_thread(file, from, to, &body).unwrap();
            state.reply(&thread.id, "@{Ana} confere?").unwrap();
        }
        state.save_file(file).unwrap();
    }
    settings_dir
}

#[test]
fn comments_leave_typ_files_and_pdf_untouched() {
    let project = TempProject::from_fixture("review/artigo");
    let root = project.root();
    let before = snapshot(&root);
    let pdf_before = prelo_pdf(&root);

    let _settings = comment_everywhere(&project);

    let after = snapshot(&root);
    let outside = |m: &BTreeMap<String, Vec<u8>>| -> BTreeMap<String, Vec<u8>> {
        m.iter()
            .filter(|(k, _)| !k.starts_with(".prelo/"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    };
    assert_eq!(
        outside(&before),
        outside(&after),
        "arquivo fora de .prelo/ mudou"
    );
    for (path, bytes) in &after {
        if !path.starts_with(".prelo/") || before.get(path) == Some(bytes) {
            continue;
        }
        let allowed = path == ".prelo/review.json"
            || (path.starts_with(".prelo/crdt/") && path.ends_with(".yjs"));
        assert!(allowed, "{path} mudou");
    }
    assert_ne!(
        before.get(".prelo/review.json"),
        after.get(".prelo/review.json"),
        "os comentários deviam estar em review.json"
    );
    assert_eq!(prelo_pdf(&root), pdf_before, "PDF mudou com os comentários");
}

#[cfg(feature = "equivalence")]
#[test]
fn pdf_with_comments_in_review_json_matches_typst_cli() {
    let Some(typst) = cli::typst_cli() else {
        assert!(
            std::env::var_os("PRELO_EQUIVALENCE_REQUIRED").is_none(),
            "PRELO_EQUIVALENCE_REQUIRED definido, mas PRELO_TYPST_CLI não"
        );
        eprintln!("review_typ_pure: PRELO_TYPST_CLI não definido; comparação não executada");
        return;
    };
    cli::assert_cli_version(&typst);
    let project = TempProject::from_fixture("review/artigo");
    let _settings = comment_everywhere(&project);
    let root = project.root();
    let problems = cli::compare(
        "review/artigo",
        &cli::prelo_pdf(&root),
        &cli::cli_pdf(&typst, &root),
    );
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
