//! `typst` de linha de comando para os testes de equivalência (003 T066, 004 T023): o PDF do
//! Prelo e o do CLI na versão embutida, com o mesmo conjunto de fontes, comparados página a
//! página pelo mesmo leitor (`pdf.rs`). Quem usa declara `mod pdf` com `#[path]` na raiz.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::pdf;
use prelo_lib::project::EMBEDDED_TYPST;
use prelo_lib::world::ProjectWorld;

pub fn typst_cli() -> Option<PathBuf> {
    std::env::var_os("PRELO_TYPST_CLI")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn embedded_fonts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts")
}

/// PDF do Prelo: o mesmo World da prévia e a mesma exportação de `export_pdf_dialog`.
pub fn prelo_pdf(root: &Path) -> Vec<u8> {
    let mut world = ProjectWorld::open(root, "main.typ").expect("World");
    let outcome = world.compile();
    let document = outcome
        .output
        .unwrap_or_else(|| panic!("Prelo não compilou: {:?}", outcome.diagnostics));
    prelo_lib::compile::export::pdf(&document).expect("PDF do Prelo")
}

/// PDF do `typst` CLI com o mesmo conjunto de fontes.
pub fn cli_pdf(cli: &Path, root: &Path) -> Vec<u8> {
    let entry = root.join("main.typ");
    let out = root.join("cli.pdf");
    let output = Command::new(cli)
        .arg("compile")
        .arg("--ignore-system-fonts")
        .arg("--ignore-embedded-fonts")
        .arg("--font-path")
        .arg(embedded_fonts())
        .arg("--font-path")
        .arg(root.join("fonts"))
        .arg("--root")
        .arg(root)
        .arg(&entry)
        .arg(&out)
        .output()
        .expect("rodar o typst CLI");
    assert!(
        output.status.success(),
        "typst CLI falhou: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = std::fs::read(&out).expect("PDF do CLI");
    std::fs::remove_file(&out).unwrap();
    bytes
}

pub fn assert_cli_version(cli: &Path) {
    let output = Command::new(cli)
        .arg("--version")
        .output()
        .expect("typst --version");
    let version = String::from_utf8_lossy(&output.stdout);
    assert!(
        version.starts_with(&format!("typst {EMBEDDED_TYPST}")),
        "typst CLI {version:?} não é a versão embutida {EMBEDDED_TYPST}"
    );
}

/// Compara os dois PDFs página a página; devolve as diferenças encontradas.
pub fn compare(fixture: &str, prelo: &[u8], cli: &[u8]) -> Vec<String> {
    let a = pdf::open(prelo);
    let b = pdf::open(cli);
    // Padrão do `typst-render`: 2 pixels por ponto (144 dpi), sem sangria.
    let options = typst_render::RenderOptions::default();
    let mut problems = Vec::new();
    if a.document.pages().len() != b.document.pages().len() {
        problems.push(format!(
            "{fixture}: {} páginas no Prelo, {} no CLI",
            a.document.pages().len(),
            b.document.pages().len()
        ));
        return problems;
    }
    for (i, (pa, pb)) in a
        .document
        .pages()
        .iter()
        .zip(b.document.pages())
        .enumerate()
    {
        let ra = typst_render::render(pa, &options);
        let rb = typst_render::render(pb, &options);
        if (ra.width(), ra.height()) != (rb.width(), rb.height()) {
            problems.push(format!(
                "{fixture} p. {}: {}x{} px no Prelo, {}x{} px no CLI",
                i + 1,
                ra.width(),
                ra.height(),
                rb.width(),
                rb.height()
            ));
            continue;
        }
        let differing = ra
            .data()
            .chunks_exact(4)
            .zip(rb.data().chunks_exact(4))
            .filter(|(x, y)| x != y)
            .count();
        if differing > 0 {
            problems.push(format!(
                "{fixture} p. {}: {differing} pixels diferentes",
                i + 1
            ));
        }
    }
    problems
}
