//! PDF com comentários na margem (004, US5; FR-014, FR-028, FR-029, SC-007; research.md R9).
//!
//! Fixture `review/artigo`: conversa aberta `…a1` em "comentários ancorados" (página 1) e
//! conversa resolvida `…a2` em `cap/metodo.typ`. Os testes leem o texto das notas no documento
//! composto (passagem 2, antes de virar PDF): a página do documento entra como imagem, então
//! todo texto da página composta é de nota.
//!
//! - T049: uma nota por conversa aberta, na página do trecho e perto da altura dele; nenhuma
//!   resolvida nem em "trecho removido"; `.typ`, `.prelo/` e o PDF final iguais byte a byte
//!   antes e depois; com erro de compilação, `compile_errors` como o PDF final.
//! - T050: mensagem com sintaxe Typst, caracteres de controle e 10.000 caracteres sai literal e
//!   não quebra a compilação; o documento composto não lê arquivo do disco.

#[path = "support/pdf.rs"]
mod pdf;
mod support;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use prelo_lib::commands::{AppState, Change};
use prelo_lib::compile::export::ExportError;
use prelo_lib::compile::preview::PreviewUpdate;
use prelo_lib::review::file::Status;
use serde_json::json;
use support::TempProject;
use typst::layout::{Frame, FrameItem, Point};
use typst_layout::PagedDocument;

const A1: &str = "000000000000000000000000000000a1";
const WAIT: Duration = Duration::from_secs(60);

struct Session {
    state: AppState,
    updates: Receiver<PreviewUpdate>,
    _settings: tempfile::TempDir,
    project: TempProject,
}

impl Session {
    fn open() -> Self {
        Self::reopen(TempProject::from_fixture("review/artigo"))
    }

    /// Abre `project` num app novo (outra sessão: nenhum arquivo aberto no editor).
    fn reopen(project: TempProject) -> Self {
        let settings = tempfile::tempdir().unwrap();
        let path = settings.path().join("settings.json");
        std::fs::write(&path, json!({ "displayName": "Ana" }).to_string()).unwrap();
        let state = AppState::default().with_settings_path(path);
        let (tx, updates) = mpsc::channel();
        state.subscribe_preview(move |update: &PreviewUpdate| {
            let _ = tx.send(update.clone());
        });
        state.open_project(&project.root()).expect("abrir projeto");
        let s = Self {
            state,
            updates,
            _settings: settings,
            project,
        };
        s.next(true);
        s
    }

    fn next(&self, want: bool) -> PreviewUpdate {
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let update = self
                .updates
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("nenhum PreviewUpdate com ok={want} no prazo"));
            if update.ok == want {
                return update;
            }
        }
    }

    fn text(&self, path: &str) -> String {
        self.state.open_file(path).expect("open_file").text
    }

    fn utf16_range(&self, path: &str, needle: &str) -> (u32, u32) {
        let text = self.text(path);
        let byte = text
            .find(needle)
            .unwrap_or_else(|| panic!("{needle:?} não está"));
        let from = text[..byte].encode_utf16().count() as u32;
        (from, from + needle.encode_utf16().count() as u32)
    }

    /// Troca `needle` por `insert` no texto aberto (não salvo) e espera a prévia.
    fn replace(&self, path: &str, needle: &str, insert: &str, ok: bool) {
        let (from, to) = self.utf16_range(path, needle);
        let version = self.state.open_file(path).unwrap().version;
        self.state
            .edit_file(
                path,
                version,
                &[Change {
                    from: from as usize,
                    to: to as usize,
                    insert: insert.into(),
                }],
            )
            .expect("edit_file");
        self.next(ok);
    }

    fn comment(&self, path: &str, needle: &str, body: &str) -> String {
        let (from, to) = self.utf16_range(path, needle);
        self.state
            .create_thread(path, from, to, body)
            .expect("create_thread")
            .id
    }

    fn composed(&self) -> PagedDocument {
        self.state
            .pdf_with_comments_document()
            .expect("documento com comentários")
    }

    /// Todos os arquivos do projeto (inclusive `.prelo/`), caminho → bytes.
    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    let rel = path
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned();
                    out.insert(rel, std::fs::read(&path).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        let root = self.project.root();
        walk(&root, &root, &mut out);
        out
    }
}

/// Textos da página, com a posição absoluta de cada um.
fn texts(frame: &Frame, at: Point, out: &mut Vec<(String, Point)>) {
    for (pos, item) in frame.items() {
        let here = at + *pos;
        match item {
            FrameItem::Group(group) => texts(&group.frame, here, out),
            FrameItem::Text(text) => out.push((text.text.to_string(), here)),
            _ => {}
        }
    }
}

/// Texto de cada página composta, sem espaços (a quebra de linha da coluna não importa).
fn page_texts(doc: &PagedDocument) -> Vec<String> {
    doc.pages()
        .iter()
        .map(|page| {
            let mut out = Vec::new();
            texts(&page.frame, Point::zero(), &mut out);
            squash(&out.into_iter().map(|(t, _)| t).collect::<String>())
        })
        .collect()
}

fn squash(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Índice da página composta onde `needle` aparece.
fn pages_with(doc: &PagedDocument, needle: &str) -> Vec<usize> {
    let needle = squash(needle);
    page_texts(doc)
        .iter()
        .enumerate()
        .filter(|(_, t)| t.contains(&needle))
        .map(|(i, _)| i)
        .collect()
}

/// Altura (pt) do primeiro texto da página que começa com `prefix`.
fn y_of(doc: &PagedDocument, page: usize, prefix: &str) -> f64 {
    let mut out = Vec::new();
    texts(&doc.pages()[page].frame, Point::zero(), &mut out);
    out.iter()
        .find(|(t, _)| t.starts_with(prefix))
        .unwrap_or_else(|| panic!("{prefix:?} não está na página {page}: {out:?}"))
        .1
        .y
        .to_pt()
}

// ---------------------------------------------------------------- T049

#[test]
fn nota_de_cada_conversa_aberta_na_pagina_do_trecho() {
    let s = Session::open();
    // Segunda página: "Resultados" vai para a página 2.
    s.replace(
        "main.typ",
        "= Resultados",
        "#pagebreak()\n= Resultados",
        true,
    );
    s.comment(
        "main.typ",
        "reduzem retrabalho",
        "Mostrar os números da tabela.",
    );

    let doc = s.composed();
    assert!(doc.pages().len() >= 2, "uma página composta por página");
    assert_eq!(
        pages_with(&doc, "Citar Greenberg (2019) aqui?"),
        [0],
        "a1 na página 1"
    );
    assert_eq!(
        pages_with(&doc, "Mostrar os números da tabela."),
        [1],
        "nova na página 2"
    );
    // Autor e hora de cada nota (FR-028).
    assert!(page_texts(&doc)[0].contains("Ana"));
    assert!(page_texts(&doc)[0].contains(&squash("26/11/2026 12:00 UTC")));

    // Resolvida não aparece.
    assert!(
        pages_with(&doc, "Quantos eram de cada área?").is_empty(),
        "FR-028"
    );
    assert!(pages_with(&doc, "cinco de humanas").is_empty(), "FR-028");
}

#[test]
fn conversa_de_arquivo_nao_aberto_no_editor_entra_no_pdf() {
    // Achado 2 da revisão do QA (T058): conversa aberta num `.typ` incluído que não está aberto
    // no editor nesta sessão sumia do PDF com comentários.
    let s = Session::open();
    s.comment("cap/metodo.typ", "doze participantes", "Nota do método.");
    let Session { project, .. } = s;
    let s = Session::reopen(project);
    s.state.open_file("main.typ").unwrap();
    let doc = s.composed();
    assert_eq!(pages_with(&doc, "Nota do método."), [0], "FR-028");
}

#[test]
fn nota_fica_na_altura_do_trecho() {
    let s = Session::open();
    let (from, _) = s.utf16_range("main.typ", "comentários ancorados");
    let target = s.state.jump_from_cursor("main.typ", from as usize).unwrap();
    let target = target.first().expect("trecho na prévia");
    assert_eq!(target.page, 0);

    let doc = s.composed();
    // O número da nota (1) começa a nota; ela fica perto da altura do trecho (SC-007).
    let y = y_of(&doc, 0, "1");
    assert!(
        (y - target.y_pt).abs() < 24.0,
        "nota em y={y}, trecho em y={}",
        target.y_pt
    );
}

#[test]
fn resolvida_e_trecho_removido_nao_aparecem() {
    let s = Session::open();
    let id = s.comment("main.typ", "reduzem retrabalho", "Conversa que vai sumir.");
    s.state
        .set_thread_status(&id, Status::Resolved)
        .expect("resolver");
    assert!(pages_with(&s.composed(), "Conversa que vai sumir.").is_empty());

    // Trecho removido: a conversa a1 fica `detached`.
    s.replace("main.typ", "comentários ancorados", "notas", true);
    let open = s.state.list_threads(Status::Open).expect("list_threads");
    assert!(open.iter().any(|t| t.id == A1 && t.detached), "{open:?}");
    assert!(
        pages_with(&s.composed(), "Citar Greenberg").is_empty(),
        "FR-028"
    );
}

#[test]
fn notas_que_nao_cabem_vao_para_a_pagina_de_continuacao() {
    let s = Session::open();
    let long = "Uma observação longa sobre o trecho. ".repeat(8);
    for i in 0..10 {
        s.comment(
            "main.typ",
            "reduzem retrabalho",
            &format!("Nota {i}. {long}"),
        );
    }
    let doc = s.composed();
    let pages: Vec<Vec<usize>> = (0..10)
        .map(|i| pages_with(&doc, &format!("Nota {i}.")))
        .collect();
    assert!(
        pages.iter().any(|p| p == &[0]),
        "algumas cabem na margem: {pages:?}"
    );
    assert!(
        pages
            .iter()
            .any(|p| !p.is_empty() && p.iter().all(|&n| n > 0)),
        "as que não cabem vão para depois da página: {pages:?}"
    );
    assert!(page_texts(&doc)[1].contains(&squash("Comentários da página 1 (continuação)")));
    // Toda nota aparece em algum lugar.
    for i in 0..10 {
        assert!(
            !pages_with(&doc, &format!("Nota {i}.")).is_empty(),
            "nota {i}"
        );
    }
}

#[test]
fn exportar_nao_altera_projeto_nem_pdf_final() {
    let s = Session::open();
    s.comment("main.typ", "reduzem retrabalho", "Mostrar os números.");
    let out = tempfile::tempdir().unwrap();
    let final_pdf = out.path().join("artigo.pdf");
    s.state.export_pdf(&final_pdf).expect("PDF final");
    let final_before = std::fs::read(&final_pdf).unwrap();
    let before = s.files();

    let with = out.path().join("artigo-comentarios.pdf");
    let exported = s.state.export_pdf_with_comments(&with).expect("exportar");
    let bytes = std::fs::read(&with).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(!pdf::open(&bytes).sizes().is_empty());

    assert_eq!(s.files(), before, "FR-029: .typ e .prelo intactos");
    assert_eq!(std::fs::read(&final_pdf).unwrap(), final_before, "FR-029");
    // O PDF final continua saindo igual.
    let again = out.path().join("de-novo.pdf");
    let final_again = s.state.export_pdf(&again).expect("PDF final de novo");
    assert_eq!(std::fs::read(&again).unwrap(), final_before, "FR-029");
    assert_eq!(
        exported.compile_id, final_again.compile_id,
        "mesma compilação"
    );
}

#[test]
fn pagina_composta_mostra_a_pagina_do_documento_a_esquerda() {
    let s = Session::open();
    let pages = s.next_preview_pages();
    let doc = s.composed();
    let (w, h) = pages[0];
    let page = &doc.pages()[0];
    assert!(
        (page.frame.height().to_pt() - h).abs() < 0.01,
        "mesma altura"
    );
    assert!(
        page.frame.width().to_pt() > w + 100.0,
        "margem de notas à direita"
    );
}

#[test]
fn erro_de_compilacao_recusa_como_o_pdf_final() {
    let s = Session::open();
    s.replace(
        "main.typ",
        "= Resultados",
        "#variavel_que_nao_existe\n= Resultados",
        false,
    );
    let out = tempfile::tempdir().unwrap();
    let path = out.path().join("c.pdf");
    let with = s.state.export_pdf_with_comments(&path).unwrap_err();
    let plain = s.state.export_pdf(&path).unwrap_err();
    assert!(matches!(with, ExportError::CompileErrors(_)), "{with:?}");
    assert_eq!(with, plain, "FR-029");
    assert!(!path.exists(), "nada gravado");
}

#[test]
fn sem_projeto_recusa() {
    let state = AppState::default();
    let out = tempfile::tempdir().unwrap();
    assert_eq!(
        state
            .export_pdf_with_comments(&out.path().join("a.pdf"))
            .unwrap_err(),
        ExportError::NoProject
    );
}

#[test]
fn falha_de_gravacao_responde_write_failed() {
    let s = Session::open();
    let out = tempfile::tempdir().unwrap();
    assert_eq!(
        s.state
            .export_pdf_with_comments(&out.path().join("nao-existe").join("a.pdf"))
            .unwrap_err(),
        ExportError::WriteFailed
    );
}

// ---------------------------------------------------------------- T050

#[test]
fn mensagem_com_sintaxe_typst_sai_literal() {
    let s = Session::open();
    let hostile = [
        r#"#import "/etc/passwd": *"#,
        r#"#read("/etc/passwd")"#,
        "fecha ] colchete } chave ) parêntese",
        "$ x^2 $ e \\ barra e \"aspas\"",
        "<script>alert(1)</script> // comentário /* bloco",
        "#set page(width: 1pt) #pagebreak()",
    ];
    for body in hostile {
        s.comment("main.typ", "reduzem retrabalho", body);
    }
    let doc = s.composed();
    for body in hostile {
        assert!(!pages_with(&doc, body).is_empty(), "{body:?} literal");
    }
    // `#set page(width: 1pt)` não mudou a página composta.
    assert!(doc.pages()[0].frame.width().to_pt() > 100.0);
}

/// #413: menção gravada sai como `@nome`, como no painel; `@{x}` de nome desconhecido (não está
/// em `mentions`) fica como foi escrito.
#[test]
fn mencao_sai_como_no_painel() {
    let s = Session::open();
    s.comment(
        "main.typ",
        "reduzem retrabalho",
        "veja @{Ana} e @{Zé} depois",
    );
    let doc = s.composed();
    assert!(
        !pages_with(&doc, "veja @Ana e @{Zé} depois").is_empty(),
        "{:?}",
        page_texts(&doc)
    );
    assert!(pages_with(&doc, "@{Ana}").is_empty());
}

#[test]
fn caracteres_de_controle_e_mensagem_longa_nao_quebram() {
    let s = Session::open();
    s.comment(
        "main.typ",
        "reduzem retrabalho",
        "antes\u{0}\u{7}\u{1b}[31m\u{202e}depois",
    );
    let long = format!("{}fim", "palavra ".repeat(1249));
    assert!(long.chars().count() <= 10_000);
    s.comment("main.typ", "comentários ancorados", &long);

    let doc = s.composed();
    let all: String = page_texts(&doc).concat();
    assert!(all.contains("antes"), "texto antes do controle");
    assert!(all.contains("depois"), "texto depois do controle");
    assert!(all.contains(&squash(&long)), "mensagem longa inteira");

    let out = tempfile::tempdir().unwrap();
    s.state
        .export_pdf_with_comments(&out.path().join("a.pdf"))
        .expect("exporta");
}

#[test]
fn documento_composto_nao_le_arquivo_do_disco() {
    let s = Session::open();
    // Um arquivo do projeto com o nome que o documento composto usaria: ele não pode entrar.
    s.project.write("doc.pdf", "isto não é PDF");
    s.project.write("notes.json", "[]");
    s.comment("main.typ", "reduzem retrabalho", "Ainda aparece.");
    let doc = s.composed();
    assert_eq!(pages_with(&doc, "Ainda aparece.").len(), 1);
    // E a leitura de qualquer outro arquivo é recusada pelo World em memória.
    assert!(prelo_lib::review::pdf::memory_world_refuses(
        "/cap/metodo.typ"
    ));
    assert!(prelo_lib::review::pdf::memory_world_refuses("/etc/passwd"));
    assert!(prelo_lib::review::pdf::memory_world_refuses(
        "/../segredo.txt"
    ));
}

impl Session {
    /// Tamanho (pt) de cada página da última prévia.
    fn next_preview_pages(&self) -> Vec<(f64, f64)> {
        let out = tempfile::tempdir().unwrap();
        let path = out.path().join("p.pdf");
        self.state.export_pdf(&path).unwrap();
        pdf::open(&std::fs::read(&path).unwrap()).sizes()
    }
}
