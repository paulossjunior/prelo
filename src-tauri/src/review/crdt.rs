//! Documento CRDT por `.typ` aberto e âncoras que seguem a edição (research.md R1–R3).
//!
//! Cada arquivo tem um [`yrs::Doc`] com um `TextRef` `"content"` em [`OffsetKind::Utf16`], o
//! mesmo texto do World: `edit_file` aplica nele os mesmos deltas `{from,to,insert}`. As
//! âncoras de uma conversa são dois [`StickyIndex`] (início com [`Assoc::After`], fim com
//! [`Assoc::Before`]) em base64 do encoding v1 do yrs. Um trecho apagado deixa a conversa
//! `detached` ([`CrdtDoc::resolve`] devolve `None`).
//!
//! O estado vai para `.prelo/crdt/<id>.yjs`: uma linha JSON `{"schema":1,"path":…}` e o update
//! v1 do documento. Arquivo de estado é entrada não confiável ([`CrdtDoc::decode_state`]).

use crate::fs::save::Change;

/// Teto do arquivo de estado (research.md R3).
pub const MAX_STATE_BYTES: usize = 32 * 1024 * 1024;

/// Teto de cada âncora decodificada (data-model.md, `Thread.anchor`).
pub const MAX_ANCHOR_BYTES: usize = 256;

/// Início e fim de uma conversa, em base64 do `StickyIndex` v1.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Anchor {
    pub start: String,
    pub end: String,
}

/// Por que um arquivo de estado foi recusado (vira o aviso `crdt_state_invalid`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    TooLarge,
    BadHeader,
    PathMismatch,
    OutOfRoot,
    BadUpdate,
}

/// Âncora que não decodifica (base64 inválido, grande demais ou `StickyIndex` ilegível).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadAnchor;

/// `<id>` do arquivo de estado: 16 primeiros bytes do sha256 do caminho relativo, em hex.
pub fn state_id(path: &str) -> String {
    let _ = path;
    todo!("T012")
}

/// Documento CRDT de um `.typ`.
pub struct CrdtDoc {
    _private: (),
}

impl CrdtDoc {
    /// Documento novo com `text` (arquivo sem estado salvo).
    pub fn from_text(text: &str) -> Self {
        let _ = text;
        todo!("T012")
    }

    /// Texto atual do `TextRef "content"`.
    pub fn text(&self) -> String {
        todo!("T012")
    }

    /// Aplica os deltas de `edit_file` (UTF-16, do texto anterior, em ordem crescente) numa
    /// transação só. Intervalo inválido → `bad_range` sem aplicar nada.
    pub fn apply(&mut self, changes: &[Change]) -> Result<(), &'static str> {
        let _ = changes;
        todo!("T012")
    }

    /// Âncora para o trecho `[from, to)` em UTF-16. `from >= to` ou fora do texto → `bad_range`.
    pub fn anchor(&self, from: u32, to: u32) -> Result<Anchor, &'static str> {
        let _ = (from, to);
        todo!("T012")
    }

    /// Trecho atual da âncora em UTF-16, ou `None` se ele foi apagado (`detached`).
    pub fn resolve(&self, anchor: &Anchor) -> Result<Option<(u32, u32)>, BadAnchor> {
        let _ = anchor;
        todo!("T012")
    }

    /// Conteúdo de `.prelo/crdt/<state_id(path)>.yjs`.
    pub fn encode_state(&self, path: &str) -> Vec<u8> {
        let _ = path;
        todo!("T012")
    }

    /// Lê o arquivo de estado de `path` (caminho relativo pedido pelo núcleo).
    pub fn decode_state(path: &str, bytes: &[u8]) -> Result<Self, StateError> {
        let _ = (path, bytes);
        todo!("T012")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(from: usize, to: usize, insert: &str) -> Change {
        Change {
            from,
            to,
            insert: insert.into(),
        }
    }

    /// Posição UTF-16 de `needle` em `text`.
    fn at(text: &str, needle: &str) -> u32 {
        let byte = text.find(needle).expect("trecho");
        text[..byte].encode_utf16().count() as u32
    }

    fn len16(s: &str) -> u32 {
        s.encode_utf16().count() as u32
    }

    /// Texto do trecho resolvido.
    fn slice(text: &str, (from, to): (u32, u32)) -> String {
        let units: Vec<u16> = text.encode_utf16().collect();
        String::from_utf16(&units[from as usize..to as usize]).unwrap()
    }

    const TEXT: &str = "= Introdução 🎓\nTexto com acentos: ação, coração.\nFim.\n";

    #[test]
    fn deltas_keep_text_equal_to_world_text() {
        let mut doc = CrdtDoc::from_text(TEXT);
        assert_eq!(doc.text(), TEXT);
        // Duas mudanças na mesma edição, posições do texto anterior, depois do emoji (2 unidades).
        let changes = [
            change(
                at(TEXT, "Texto") as usize,
                at(TEXT, "Texto") as usize + 5,
                "Corpo",
            ),
            change(at(TEXT, "Fim") as usize, at(TEXT, "Fim") as usize, "👍 "),
        ];
        doc.apply(&changes).unwrap();
        let world = crate::fs::save::apply_changes(TEXT, &changes).unwrap();
        assert_eq!(doc.text(), world);
    }

    #[test]
    fn invalid_delta_changes_nothing() {
        let mut doc = CrdtDoc::from_text(TEXT);
        // Meio do par substituto do emoji.
        let emoji = at(TEXT, "🎓") as usize;
        assert_eq!(
            doc.apply(&[change(emoji + 1, emoji + 1, "x")]),
            Err("bad_range")
        );
        // Fora de ordem.
        assert_eq!(
            doc.apply(&[change(10, 10, "a"), change(2, 2, "b")]),
            Err("bad_range")
        );
        // Fora do texto.
        assert_eq!(doc.apply(&[change(0, 10_000, "")]), Err("bad_range"));
        assert_eq!(doc.text(), TEXT);
    }

    #[test]
    fn anchor_follows_edits_before_inside_and_after() {
        let mut doc = CrdtDoc::from_text(TEXT);
        let quote = "ação, coração";
        let from = at(TEXT, quote);
        let anchor = doc.anchor(from, from + len16(quote)).unwrap();

        // Antes: insere no título.
        doc.apply(&[change(2, 2, "Nova ")]).unwrap();
        let range = doc.resolve(&anchor).unwrap().unwrap();
        assert_eq!(slice(&doc.text(), range), quote);

        // Dentro: troca a vírgula; o trecho cresce junto.
        let text = doc.text();
        let comma = at(&text, ", coração") as usize;
        doc.apply(&[change(comma, comma + 1, " e")]).unwrap();
        let range = doc.resolve(&anchor).unwrap().unwrap();
        assert_eq!(slice(&doc.text(), range), "ação e coração");

        // Depois: acrescenta no fim; nada muda no trecho.
        let end = len16(&doc.text()) as usize;
        doc.apply(&[change(end, end, "Mais.\n")]).unwrap();
        let range = doc.resolve(&anchor).unwrap().unwrap();
        assert_eq!(slice(&doc.text(), range), "ação e coração");
    }

    #[test]
    fn typing_at_the_edges_stays_outside() {
        let mut doc = CrdtDoc::from_text(TEXT);
        let quote = "acentos";
        let from = at(TEXT, quote);
        let to = from + len16(quote);
        let anchor = doc.anchor(from, to).unwrap();
        // Início com Assoc::After e fim com Assoc::Before: digitar colado fica de fora.
        doc.apply(&[
            change(from as usize, from as usize, "X"),
            change(to as usize, to as usize, "Y"),
        ])
        .unwrap();
        let range = doc.resolve(&anchor).unwrap().unwrap();
        assert_eq!(slice(&doc.text(), range), quote);
    }

    #[test]
    fn deleted_range_is_detached() {
        let mut doc = CrdtDoc::from_text(TEXT);
        let quote = "coração";
        let from = at(TEXT, quote);
        let anchor = doc.anchor(from, from + len16(quote)).unwrap();
        let start = at(TEXT, "Texto") as usize;
        let end = at(TEXT, "Fim") as usize;
        doc.apply(&[change(start, end, "")]).unwrap();
        assert_eq!(doc.resolve(&anchor), Ok(None));
    }

    #[test]
    fn empty_or_bad_range_has_no_anchor() {
        let doc = CrdtDoc::from_text(TEXT);
        assert_eq!(doc.anchor(5, 5), Err("bad_range"));
        assert_eq!(doc.anchor(6, 5), Err("bad_range"));
        assert_eq!(doc.anchor(0, 10_000), Err("bad_range"));
    }

    #[test]
    fn anchors_are_small_base64() {
        use base64::Engine;
        let doc = CrdtDoc::from_text(TEXT);
        let anchor = doc.anchor(0, 5).unwrap();
        for part in [&anchor.start, &anchor.end] {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(part)
                .unwrap();
            assert!(bytes.len() <= MAX_ANCHOR_BYTES);
        }
    }

    #[test]
    fn bad_anchor_is_refused() {
        use base64::Engine;
        let doc = CrdtDoc::from_text(TEXT);
        let good = doc.anchor(0, 5).unwrap();
        let big = base64::engine::general_purpose::STANDARD.encode([7u8; MAX_ANCHOR_BYTES + 1]);
        for start in ["!!não-base64!!".to_string(), big, "AAAA".to_string()] {
            let anchor = Anchor {
                start,
                end: good.end.clone(),
            };
            assert_eq!(doc.resolve(&anchor), Err(BadAnchor), "{anchor:?}");
        }
    }

    #[test]
    fn state_id_is_sha256_prefix() {
        // Mesmo valor das fixtures (tests/fixtures/review/artigo/.prelo/crdt).
        assert_eq!(state_id("main.typ"), "0d17b34bf40cb67e2d6ed40719b4f764");
        assert_eq!(
            state_id("cap/metodo.typ"),
            "2b39c8299d8f1324b05fbc54813e3b98"
        );
        assert_eq!(state_id("main.typ").len(), 32);
    }

    #[test]
    fn state_round_trip_keeps_anchors() {
        let mut doc = CrdtDoc::from_text(TEXT);
        let from = at(TEXT, "acentos");
        let anchor = doc.anchor(from, from + 7).unwrap();
        doc.apply(&[change(0, 0, "Prefácio\n")]).unwrap();

        let bytes = doc.encode_state("cap/intro.typ");
        let first = bytes.split(|&b| b == b'\n').next().unwrap();
        let header: serde_json::Value = serde_json::from_slice(first).unwrap();
        assert_eq!(
            header,
            serde_json::json!({ "schema": 1, "path": "cap/intro.typ" })
        );

        let back = CrdtDoc::decode_state("cap/intro.typ", &bytes).unwrap();
        assert_eq!(back.text(), doc.text());
        let range = back.resolve(&anchor).unwrap().unwrap();
        assert_eq!(slice(&back.text(), range), "acentos");
    }

    #[test]
    fn fixture_state_resolves_fixture_anchors() {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/review/artigo");
        let bytes =
            std::fs::read(root.join(".prelo/crdt/0d17b34bf40cb67e2d6ed40719b4f764.yjs")).unwrap();
        let doc = CrdtDoc::decode_state("main.typ", &bytes).unwrap();
        assert_eq!(
            doc.text(),
            std::fs::read_to_string(root.join("main.typ")).unwrap()
        );
        let review: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join(".prelo/review.json")).unwrap())
                .unwrap();
        let thread = &review["threads"]["000000000000000000000000000000a1"];
        let anchor: Anchor = serde_json::from_value(thread["anchor"].clone()).unwrap();
        let range = doc.resolve(&anchor).unwrap().unwrap();
        assert_eq!(slice(&doc.text(), range), thread["quote"].as_str().unwrap());
    }

    #[test]
    fn invalid_state_is_refused() {
        let doc = CrdtDoc::from_text(TEXT);
        let good = doc.encode_state("main.typ");
        let body = &good[good.iter().position(|&b| b == b'\n').unwrap() + 1..];
        let with = |header: &str| [header.as_bytes(), b"\n", body].concat();

        assert_eq!(
            CrdtDoc::decode_state("main.typ", b"sem cabecalho").err(),
            Some(StateError::BadHeader)
        );
        assert_eq!(
            CrdtDoc::decode_state("main.typ", &with(r#"{"schema":2,"path":"main.typ"}"#)).err(),
            Some(StateError::BadHeader)
        );
        // `path` que não gera o `<id>` pedido.
        assert_eq!(
            CrdtDoc::decode_state("main.typ", &with(r#"{"schema":1,"path":"outro.typ"}"#)).err(),
            Some(StateError::PathMismatch)
        );
        // `path` fora da raiz.
        for path in ["../fora.typ", "/etc/passwd", "a\\\\b.typ"] {
            let header = format!(r#"{{"schema":1,"path":"{path}"}}"#);
            assert_eq!(
                CrdtDoc::decode_state(path, &with(&header)).err(),
                Some(StateError::OutOfRoot),
                "{path}"
            );
        }
        // Update corrompido.
        let mut broken = good.clone();
        let n = broken.len();
        broken.truncate(n - 3);
        broken.extend_from_slice(&[0xff, 0xff, 0xff, 0xff]);
        assert_eq!(
            CrdtDoc::decode_state("main.typ", &broken).err(),
            Some(StateError::BadUpdate)
        );
        // Grande demais.
        let mut huge = with(r#"{"schema":1,"path":"main.typ"}"#);
        huge.resize(MAX_STATE_BYTES + 1, 0);
        assert_eq!(
            CrdtDoc::decode_state("main.typ", &huge).err(),
            Some(StateError::TooLarge)
        );
    }
}
