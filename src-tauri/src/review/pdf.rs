//! PDF com comentários na margem (004, US5; FR-014, FR-028, FR-029; research.md R9).
//!
//! Duas passagens, sem mudar o leiaute do documento:
//!
//! 1. O documento da última prévia `Ok` vira PDF em memória ([`export::pdf`], o mesmo do PDF
//!    final), e cada conversa aberta e não destacada ganha a posição do seu trecho na página
//!    pelo mesmo caminho do `jump_from_cursor` da prévia (quem chama passa as [`Note`]s).
//! 2. Um documento composto, compilado num World só de memória ([`MemoryWorld`]), põe cada
//!    página do PDF como imagem vetorial à esquerda e uma coluna de notas de 6 cm à direita,
//!    com uma marca numerada no trecho e uma linha até a nota. As notas empilham em ordem de
//!    altura; a que não cabe na coluna vai para uma página de continuação logo depois, com o
//!    mesmo número.
//!
//! O texto das notas nunca vira código Typst: vai num JSON servido pelo World em memória e
//! entra no documento como valor `str` (FR-014). O World em memória só tem três arquivos (o
//! fonte fixo abaixo, o PDF e o JSON) e recusa qualquer outro caminho: nada é lido do disco nem
//! do projeto, e nada é gravado.
//!
//! [`export::pdf`]: crate::compile::export::pdf

use std::sync::Arc;

use serde::Serialize;
use tinymist_world::font::{FontResolver, FontResolverImpl};
use typst::diag::{FileError, FileResult, Warned};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;

use crate::diagnostic::{Diagnostic, Kind};

/// Mensagem de uma conversa, como entra na nota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteMessage {
    pub author: String,
    /// Data e hora em RFC 3339 (UTC), como em `review.json`.
    pub at: String,
    pub body: String,
    /// Nomes mencionados gravados na mensagem: só esses `@{nome}` viram menção (#413).
    pub mentions: Vec<String>,
    pub deleted: bool,
}

/// Conversa aberta com a posição do trecho na prévia. `at = None`: o trecho não aparece no
/// documento (ex.: dentro de código que não gera texto); a nota vai para a página final.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// `(página a partir de 0, x, y em pt)`.
    pub at: Option<(usize, f64, f64)>,
    pub quote: String,
    pub messages: Vec<NoteMessage>,
}

/// Monta o documento composto (passagem 2). `pdf` são os bytes do PDF de `document`.
pub fn compose(
    document: &PagedDocument,
    pdf: Vec<u8>,
    notes: Vec<Note>,
) -> Result<PagedDocument, Vec<Diagnostic>> {
    let data = layout_data(document, notes);
    let json = serde_json::to_vec(&data).expect("JSON das notas");
    let world = MemoryWorld::new(SOURCE, pdf, json);
    let Warned { output, .. } = typst::compile::<PagedDocument>(&world);
    output.map_err(|errors| {
        errors
            .iter()
            .map(|e| Diagnostic::error(Kind::Typst, e.message.as_str()))
            .collect()
    })
}

/// O World em memória recusa `path`? Para o teste de segurança (T050): todo caminho fora dos
/// três arquivos do documento composto é recusado.
pub fn memory_world_refuses(path: &str) -> bool {
    let world = MemoryWorld::new("", Vec::new(), Vec::new());
    match VirtualPath::new(path) {
        Ok(vpath) => {
            let id = RootedPath::new(VirtualRoot::Project, vpath).intern();
            id != world.main && world.file(id).is_err() && world.source(id).is_err()
        }
        Err(_) => true,
    }
}

// ---------------------------------------------------------------- dados das notas

#[derive(Debug, Serialize)]
struct Data {
    pages: Vec<PageData>,
    unplaced: Vec<NoteData>,
}

#[derive(Debug, Serialize)]
struct PageData {
    w: f64,
    h: f64,
    notes: Vec<NoteData>,
}

#[derive(Debug, Serialize)]
struct NoteData {
    n: usize,
    x: f64,
    y: f64,
    quote: String,
    messages: Vec<MessageData>,
}

#[derive(Debug, Serialize)]
struct MessageData {
    author: String,
    at: String,
    body: Vec<Part>,
}

/// Trecho do corpo de uma mensagem: texto comum ou menção (`@nome`, destacada).
#[derive(Debug, Serialize, PartialEq, Eq)]
struct Part {
    text: String,
    mention: bool,
}

/// Notas por página, em ordem de altura, numeradas em ordem de leitura.
fn layout_data(document: &PagedDocument, notes: Vec<Note>) -> Data {
    let mut pages: Vec<PageData> = document
        .pages()
        .iter()
        .map(|p| PageData {
            w: p.frame.width().to_pt(),
            h: p.frame.height().to_pt(),
            notes: Vec::new(),
        })
        .collect();
    let mut placed: Vec<(usize, f64, f64, Note)> = Vec::new();
    let mut unplaced = Vec::new();
    for note in notes {
        match note.at {
            Some((page, x, y)) if page < pages.len() => placed.push((page, y, x, note)),
            _ => unplaced.push(note),
        }
    }
    placed.sort_by(|a, b| (a.0, a.1, a.2).partial_cmp(&(b.0, b.1, b.2)).unwrap());
    let mut n = 0;
    for (page, y, x, note) in placed {
        n += 1;
        pages[page].notes.push(note_data(n, x, y, note));
    }
    let unplaced = unplaced
        .into_iter()
        .map(|note| {
            n += 1;
            note_data(n, 0.0, 0.0, note)
        })
        .collect();
    Data { pages, unplaced }
}

fn note_data(n: usize, x: f64, y: f64, note: Note) -> NoteData {
    NoteData {
        n,
        x,
        y,
        quote: clean(&note.quote),
        messages: note
            .messages
            .into_iter()
            .map(|m| MessageData {
                author: clean(&m.author),
                at: when(&m.at),
                body: if m.deleted {
                    vec![Part {
                        text: "(mensagem apagada)".into(),
                        mention: false,
                    }]
                } else {
                    parts(&clean(&m.body), &m.mentions)
                },
            })
            .collect(),
    }
}

/// Corpo em trechos, como o painel mostra: `@{nome}` com `nome` em `mentions` vira a menção
/// `@nome`; qualquer outro `@{…}` fica como foi escrito.
fn parts(body: &str, mentions: &[String]) -> Vec<Part> {
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut rest = body;
    while let Some(start) = rest.find("@{") {
        let after = &rest[start + 2..];
        let name = after
            .find(['}', '{', '\n'])
            .filter(|&end| after[end..].starts_with('}'))
            .map(|end| &after[..end]);
        match name {
            Some(name) if !name.is_empty() && mentions.iter().any(|m| m == name) => {
                plain.push_str(&rest[..start]);
                if !plain.is_empty() {
                    out.push(Part {
                        text: std::mem::take(&mut plain),
                        mention: false,
                    });
                }
                out.push(Part {
                    text: format!("@{name}"),
                    mention: true,
                });
                rest = &after[name.len() + 1..];
            }
            _ => {
                plain.push_str(&rest[..start + 2]);
                rest = after;
            }
        }
    }
    plain.push_str(rest);
    if !plain.is_empty() || out.is_empty() {
        out.push(Part {
            text: plain,
            mention: false,
        });
    }
    out
}

/// Texto sem caracteres de controle nem de direção do texto (só a quebra de linha fica).
fn clean(text: &str) -> String {
    text.chars()
        .filter(|&c| c == '\n' || !(c.is_control() || is_bidi_control(c)))
        .collect()
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// `2026-11-26T12:00:00Z` → `26/11/2026 12:00 UTC`; outro formato sai como veio.
fn when(at: &str) -> String {
    let parts = (at.get(0..4), at.get(5..7), at.get(8..10), at.get(11..16));
    match parts {
        (Some(y), Some(m), Some(d), Some(hm)) if at.len() >= 16 => {
            format!("{d}/{m}/{y} {hm} UTC")
        }
        _ => clean(at),
    }
}

// ---------------------------------------------------------------- documento composto

/// Fonte fixo do documento composto. Nenhum texto de nota entra aqui: tudo vem de
/// `/notes.json` como valor.
const SOURCE: &str = r##"
#let data = json("/notes.json")
#let src = read("/doc.pdf", encoding: none)
#let col = 6cm
#let gap = 6pt
#let accent = rgb("#b45309")
#set page(margin: 0pt)
#set text(size: 8pt, lang: "pt")
#set par(justify: false)

#let marker(n) = box(
  fill: accent, radius: 2pt, inset: (x: 2pt, y: 1pt),
  text(fill: white, weight: "bold", size: 7pt, str(n)),
)

#let note(it, width) = block(
  width: width, inset: 5pt, radius: 2pt, breakable: true,
  fill: rgb("#fff8eb"), stroke: 0.5pt + accent,
  {
    marker(it.n)
    if it.quote != "" {
      h(4pt)
      text(style: "italic", fill: luma(90), "“" + it.quote + "”")
    }
    for m in it.messages {
      parbreak()
      text(weight: "bold", m.author)
      text(fill: luma(90), " · " + m.at)
      linebreak()
      for p in m.body {
        if p.mention { text(weight: "bold", fill: accent, p.text) } else { text(p.text) }
      }
    }
  },
)

#let continuation(title, notes, w, h) = page(width: w, height: h, margin: 1.5cm, {
  text(size: 10pt, weight: "bold", title)
  v(gap)
  for it in notes {
    note(it, 100%)
    v(gap)
  }
})

#for (i, p) in data.pages.enumerate() {
  let w = p.w * 1pt
  let h = p.h * 1pt
  context {
    let cursor = gap
    let placed = ()
    let over = ()
    for it in p.notes {
      let size = measure(note(it, col - 2 * gap))
      let ny = calc.max(it.y * 1pt - 8pt, cursor)
      if over.len() == 0 and ny + size.height <= h - gap {
        placed.push((it, ny))
        cursor = ny + size.height + gap
      } else {
        over.push(it)
      }
    }
    page(width: w + col, height: h, {
      place(top + left, image(src, format: "pdf", page: i + 1, width: w, height: h))
      place(top + left, dx: w, rect(width: col, height: h, fill: luma(246)))
      for (it, ny) in placed {
        let (x, y) = (it.x * 1pt, it.y * 1pt)
        place(top + left, line(start: (x, y + 2pt), end: (w, y + 2pt), stroke: 0.4pt + accent))
        place(top + left, line(start: (w, y + 2pt), end: (w + gap, ny + 6pt), stroke: 0.4pt + accent))
        place(top + left, dx: w + gap, dy: ny, note(it, col - 2 * gap))
      }
      for it in over {
        let (x, y) = (it.x * 1pt, it.y * 1pt)
        place(top + left, line(start: (x, y), end: (w, y + 2pt), stroke: (paint: accent, thickness: 0.4pt, dash: "dotted")))
      }
      if over.len() > 0 {
        place(bottom + left, dx: w + gap, dy: -gap, block(width: col - 2 * gap,
          text(fill: luma(60), "Mais " + str(over.len()) + " nota(s) na página seguinte.")))
      }
      for it in p.notes {
        place(top + left, dx: it.x * 1pt, dy: it.y * 1pt - 17pt, marker(it.n))
      }
    })
    if over.len() > 0 {
      continuation("Comentários da página " + str(i + 1) + " (continuação)", over, w + col, h)
    }
  }
}

#if data.unplaced.len() > 0 {
  let first = data.pages.at(0, default: (w: 595, h: 842))
  continuation(
    "Conversas cujo trecho não aparece no documento",
    data.unplaced, first.w * 1pt + 6cm, first.h * 1pt,
  )
}
"##;

/// World do documento composto: o fonte fixo, o PDF e o JSON das notas, só em memória, com as
/// fontes embutidas. Qualquer outro arquivo é recusado.
struct MemoryWorld {
    library: LazyHash<Library>,
    fonts: Arc<FontResolverImpl>,
    main: FileId,
    source: Source,
    pdf: (FileId, Bytes),
    notes: (FileId, Bytes),
}

fn id(path: &str) -> FileId {
    RootedPath::new(
        VirtualRoot::Project,
        VirtualPath::new(path).expect("caminho fixo"),
    )
    .intern()
}

impl MemoryWorld {
    fn new(source: &str, pdf: Vec<u8>, notes: Vec<u8>) -> Self {
        let main = id("/main.typ");
        Self {
            library: LazyHash::new(Library::builder().build()),
            fonts: crate::world::fonts::resolver(),
            main,
            source: Source::new(main, source.to_owned()),
            pdf: (id("/doc.pdf"), Bytes::new(pdf)),
            notes: (id("/notes.json"), Bytes::new(notes)),
        }
    }
}

impl World for MemoryWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.fonts.font_book()
    }

    fn main(&self) -> FileId {
        self.main
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main {
            Ok(self.source.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.pdf.0 {
            Ok(self.pdf.1.clone())
        } else if id == self.notes.0 {
            Ok(self.notes.1.clone())
        } else if id == self.main {
            Ok(Bytes::from_string(self.source.clone()))
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.font(index)
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_tira_controle_e_direcao_mas_mantem_quebra() {
        assert_eq!(clean("a\u{0}b\u{7}c\u{1b}d\u{202e}e\nf\tg"), "abcde\nfg");
        assert_eq!(clean("#import \"x\": *"), "#import \"x\": *");
    }

    fn plain(text: &str) -> Part {
        Part {
            text: text.into(),
            mention: false,
        }
    }

    fn mention(text: &str) -> Part {
        Part {
            text: text.into(),
            mention: true,
        }
    }

    #[test]
    fn parts_troca_so_mencoes_gravadas() {
        let ana = vec!["Ana".to_owned()];
        assert_eq!(
            parts("oi @{Ana}, veja @{Zé}", &ana),
            vec![plain("oi "), mention("@Ana"), plain(", veja @{Zé}")]
        );
        assert_eq!(parts("@{Ana}", &ana), vec![mention("@Ana")]);
        assert_eq!(
            parts("@{Ana}@{Ana} fim", &ana),
            vec![mention("@Ana"), mention("@Ana"), plain(" fim")]
        );
        assert_eq!(parts("sem menção", &[]), vec![plain("sem menção")]);
        assert_eq!(parts("", &[]), vec![plain("")]);
    }

    #[test]
    fn parts_nao_quebra_com_chaves_soltas() {
        let ana = vec!["Ana".to_owned()];
        for body in [
            "@{",
            "@{Ana",
            "@{}",
            "@{{Ana}}",
            "@{A\nna}",
            "a @{ b } @{Ana",
        ] {
            let joined: String = parts(body, &ana).into_iter().map(|p| p.text).collect();
            assert_eq!(joined, body, "{body:?}");
        }
        // Como a regex do painel (`@\{([^{}\n]+)\}`): `@{{Ana}}` não tem menção.
        assert_eq!(parts("x @{{Ana}}", &ana), vec![plain("x @{{Ana}}")]);
        assert_eq!(parts("@{@{Ana}", &ana), vec![plain("@{"), mention("@Ana")]);
    }

    #[test]
    fn when_formata_rfc3339() {
        assert_eq!(when("2026-11-26T12:00:00Z"), "26/11/2026 12:00 UTC");
        assert_eq!(when("ontem"), "ontem");
    }

    #[test]
    fn world_em_memoria_so_serve_os_tres_arquivos() {
        let world = MemoryWorld::new("oi", vec![1, 2], b"[]".to_vec());
        assert!(world.file(id("/doc.pdf")).is_ok());
        assert!(world.file(id("/notes.json")).is_ok());
        assert!(world.source(world.main).is_ok());
        for other in ["/main.pdf", "/fonts/a.ttf", "/etc/passwd", "/doc.pdf.bak"] {
            assert!(world.file(id(other)).is_err(), "{other}");
            assert!(world.source(id(other)).is_err(), "{other}");
        }
    }
}
