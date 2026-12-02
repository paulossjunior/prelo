//! Spike T001 (research.md R9): o PDF com comentários (RF-43) monta cada página do documento
//! como `image(bytes, format: "pdf", page: n)` ao lado de uma coluna de notas. Este teste
//! confere, no typst 0.15.1 embutido, que:
//!
//! - um PDF exportado em memória entra como imagem por página (`page: 2` pega a segunda);
//! - a página embutida continua vetorial (`ImageKind::Pdf`, não rasterizada), com o tamanho
//!   da página original;
//! - o documento sintético com a coluna de notas compila e exporta para PDF;
//! - texto de nota entra como string (`str`), nunca como marcação (FR-014).
//!
//! O documento sintético mora numa pasta temporária fora do projeto; a implementação (T060)
//! pode servir os bytes por um arquivo virtual do World, sem tocar no disco.

use prelo_lib::world::ProjectWorld;
use typst::layout::{Frame, FrameItem};
use typst::visualize::ImageKind;
use typst_layout::PagedDocument;
use typst_pdf::PdfOptions;

fn compile(dir: &std::path::Path, main: &str, source: &str) -> PagedDocument {
    std::fs::write(dir.join(main), source).unwrap();
    let mut world = ProjectWorld::open(dir, main).expect("World");
    let outcome = world.compile();
    outcome
        .output
        .unwrap_or_else(|| panic!("não compilou: {:?}", outcome.diagnostics))
}

/// Imagens do quadro, com recursão nos grupos.
fn images(frame: &Frame, out: &mut Vec<(&'static str, f64, f64)>) {
    for (_, item) in frame.items() {
        match item {
            FrameItem::Group(group) => images(&group.frame, out),
            FrameItem::Image(image, size, _) => out.push((
                match image.kind() {
                    ImageKind::Raster(_) => "raster",
                    ImageKind::Svg(_) => "svg",
                    ImageKind::Pdf(_) => "pdf",
                },
                size.x.to_pt(),
                size.y.to_pt(),
            )),
            _ => {}
        }
    }
}

#[test]
fn pdf_page_embeds_as_vector_image_next_to_notes() {
    // 1. Documento "do usuário": três páginas A5, a segunda com tamanho próprio para provar
    //    que `page: 2` pega a página certa.
    let user = tempfile::tempdir().unwrap();
    let doc = compile(
        user.path(),
        "main.typ",
        "#set page(paper: \"a5\")\n= Um\nTexto um.\n\
         #page(width: 300pt, height: 400pt)[= Dois\nTexto dois.]\n\
         = Três\nTexto três.\n",
    );
    assert_eq!(doc.pages().len(), 3);
    let pdf = typst_pdf::pdf(&doc, &PdfOptions::default()).expect("PDF em memória");

    // 2. Documento sintético: página 2 como imagem + coluna de notas de 6 cm. A nota tem
    //    marcação Typst e precisa sair literal.
    let synth = tempfile::tempdir().unwrap();
    std::fs::write(synth.path().join("doc.pdf"), &pdf).unwrap();
    let note = r#"#import "x.typ": * <script>"#;
    let source = format!(
        "#let notes = ({note:?},)\n\
         #let src = read(\"doc.pdf\", encoding: none)\n\
         #set page(width: auto, height: auto, margin: 0pt)\n\
         #grid(columns: (auto, 6cm),\n\
           image(src, format: \"pdf\", page: 2),\n\
           block(inset: 4pt, for n in notes [#text(size: 8pt, n)]),\n\
         )\n"
    );
    let composed = compile(synth.path(), "main.typ", &source);
    assert_eq!(composed.pages().len(), 1);

    // 3. A página embutida é vetorial e tem o tamanho da página 2 (300 × 400 pt).
    let mut found = Vec::new();
    images(&composed.pages()[0].frame, &mut found);
    assert_eq!(found.len(), 1, "uma imagem: {found:?}");
    let (kind, w, h) = &found[0];
    assert_eq!(*kind, "pdf", "página embutida não é vetorial");
    assert!(
        (w - 300.0).abs() < 0.5 && (h - 400.0).abs() < 0.5,
        "{w}×{h}"
    );

    // Largura = página + 6 cm de notas.
    let width = composed.pages()[0].frame.width().to_pt();
    let notes = 6.0 / 2.54 * 72.0;
    assert!((width - (300.0 + notes)).abs() < 0.5, "largura {width}");

    // 4. Exporta, e a nota apareceu como texto literal (não como import).
    let out = typst_pdf::pdf(&composed, &PdfOptions::default()).expect("PDF sintético");
    assert!(out.starts_with(b"%PDF-"));
    let text = frame_text(&composed.pages()[0].frame);
    assert!(text.contains("#import"), "nota não saiu literal: {text:?}");
}

fn frame_text(frame: &Frame) -> String {
    let mut s = String::new();
    for (_, item) in frame.items() {
        match item {
            FrameItem::Group(group) => s.push_str(&frame_text(&group.frame)),
            FrameItem::Text(text) => s.push_str(text.text.as_str()),
            _ => {}
        }
    }
    s
}
