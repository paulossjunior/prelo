//! Equivalência com o `typst` de linha de comando (T066; FR-031, SC-005; US5 cenário 2).
//!
//! Para cada fixture, o PDF exportado pelo Prelo e o do `typst` CLI na versão embutida, com o
//! mesmo conjunto de fontes (embutidas no Prelo + `fonts/` do projeto, D-15):
//!
//! ```text
//! typst compile --ignore-system-fonts --ignore-embedded-fonts \
//!   --font-path src-tauri/fonts --font-path <projeto>/fonts --root <projeto> \
//!   main.typ out.pdf
//! ```
//!
//! `src-tauri/fonts/` contém as fontes que o CLI embute (mesmos bytes do `typst-assets` 0.15.1)
//! mais as Libertinus Sans/Math/Mono, e o Prelo usa os padrões de fonte do próprio Typst; o
//! `main.typ` vai direto ao CLI, sem arquivo de entrada extra (D-15, emenda de 2026-11-23).
//! Os dois PDFs são abertos pelo mesmo leitor (o PDF entra como imagem num documento Typst, `support/pdf.rs`),
//! renderizados com `typst-render` e comparados página a página: mesmo número de páginas, mesmo
//! tamanho e os mesmos pixels.
//!
//! Só roda com a feature `equivalence` (job "equivalence" do CI, que instala o `typst` 0.15.1,
//! aponta `PRELO_TYPST_CLI` para ele e define `PRELO_EQUIVALENCE_REQUIRED`). Fora do CI, sem
//! `PRELO_TYPST_CLI` o teste avisa e não compara: a
//! suíte normal (`npm run verify`) não compila este arquivo e não depende de `typst` instalado
//! (FR-010, SC-006).
#![cfg(feature = "equivalence")]

#[path = "support/cli.rs"]
mod cli;
#[path = "support/pdf.rs"]
mod pdf;
mod support;

use std::path::PathBuf;

use cli::{assert_cli_version, cli_pdf, compare, prelo_pdf, typst_cli};
use support::TempProject;

/// Fixtures da equivalência (tasks.md T066): `.bib`/`.yml`/`.csl`, uma figura de cada formato e
/// fonte do projeto.
const FIXTURES: [&str; 4] = ["artigo-basico", "bibliografia", "imagens", "fontes"];

/// Fixtures que ainda diferem por uma tarefa aberta, com o motivo. O teste exige que elas
/// continuem diferentes: quando a tarefa entregar, ele falha e pede para tirar a fixture
/// daqui, e a comparação passa a valer para ela também.
const PENDING: [(&str, &str); 0] = [];

/// Com `PRELO_EQUIVALENCE_OUT`, grava os dois PDFs que diferem (o job do CI os anexa).
fn keep_for_inspection(fixture: &str, prelo: &[u8], cli: &[u8]) {
    let Some(dir) = std::env::var_os("PRELO_EQUIVALENCE_OUT").filter(|v| !v.is_empty()) else {
        return;
    };
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("pasta de saída");
    std::fs::write(dir.join(format!("{fixture}-prelo.pdf")), prelo).unwrap();
    std::fs::write(dir.join(format!("{fixture}-cli.pdf")), cli).unwrap();
}

#[test]
fn pdf_do_prelo_e_igual_ao_do_typst_cli() {
    let Some(cli) = typst_cli() else {
        // No CI o job define `PRELO_EQUIVALENCE_REQUIRED=1`: sem o CLI, falha em vez de passar
        // sem comparar.
        assert!(
            std::env::var_os("PRELO_EQUIVALENCE_REQUIRED").is_none(),
            "PRELO_EQUIVALENCE_REQUIRED definido, mas PRELO_TYPST_CLI não"
        );
        eprintln!(
            "equivalence: PRELO_TYPST_CLI não definido; comparação não executada \
             (o job \"equivalence\" do CI define)"
        );
        return;
    };
    assert_cli_version(&cli);
    let mut problems = Vec::new();
    for fixture in FIXTURES {
        let project = TempProject::from_fixture(fixture);
        let root = project.root();
        let prelo = prelo_pdf(&root);
        let cli = cli_pdf(&cli, &root);
        let found = compare(fixture, &prelo, &cli);
        if !found.is_empty() {
            keep_for_inspection(fixture, &prelo, &cli);
        }
        match PENDING.iter().find(|(name, _)| *name == fixture) {
            Some((_, reason)) if found.is_empty() => problems.push(format!(
                "{fixture}: já coincide com o CLI; tire-a de PENDING ({reason})"
            )),
            Some((_, reason)) => eprintln!("equivalence: {fixture} pendente, {reason}"),
            None => problems.extend(found),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
