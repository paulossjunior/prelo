//! Conciliação do documento CRDT com o texto do disco (research.md R4, FR-008).
//!
//! Ao abrir um `.typ` com estado salvo, ou ao aceitar a versão do disco depois de uma mudança
//! externa, o texto do disco pode diferir do documento. Trocar o texto inteiro apagaria todos
//! os itens e descolaria todas as âncoras; em vez disso, um diff por caracteres (Myers, do
//! `similar`) vira deltas aplicados numa transação, e os trechos intactos mantêm os itens. Se o
//! diff por caracteres passa do limite de tempo, cai para diff por linhas.

use std::time::Duration;

use super::crdt::CrdtDoc;

/// Limite do diff por caracteres (research.md R4).
pub const CHAR_DIFF_LIMIT: Duration = Duration::from_millis(200);

/// Como o documento foi conciliado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Granularity {
    /// Texto igual; nada mudou.
    Unchanged,
    Chars,
    Lines,
}

/// Deixa `doc` com o texto `disk`, preservando os itens dos trechos intactos.
pub fn reconcile(doc: &mut CrdtDoc, disk: &str) -> Granularity {
    reconcile_within(doc, disk, CHAR_DIFF_LIMIT)
}

/// Como [`reconcile`], com o limite do diff por caracteres dado.
pub fn reconcile_within(doc: &mut CrdtDoc, disk: &str, limit: Duration) -> Granularity {
    let _ = (doc, disk, limit);
    todo!("T014")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "= Introdução 🎓\nPrimeira linha com ação.\nSegunda linha, coração.\nFim.\n";

    fn at(text: &str, needle: &str) -> u32 {
        text[..text.find(needle).unwrap()].encode_utf16().count() as u32
    }

    fn len16(s: &str) -> u32 {
        s.encode_utf16().count() as u32
    }

    fn quote(doc: &CrdtDoc, (from, to): (u32, u32)) -> String {
        let units: Vec<u16> = doc.text().encode_utf16().collect();
        String::from_utf16(&units[from as usize..to as usize]).unwrap()
    }

    fn anchored(text: &str, needle: &str) -> (CrdtDoc, crate::review::crdt::Anchor) {
        let doc = CrdtDoc::from_text(text);
        let from = at(text, needle);
        let anchor = doc.anchor(from, from + len16(needle)).unwrap();
        (doc, anchor)
    }

    #[test]
    fn same_text_changes_nothing() {
        let (mut doc, anchor) = anchored(TEXT, "coração");
        assert_eq!(reconcile(&mut doc, TEXT), Granularity::Unchanged);
        assert_eq!(quote(&doc, doc.resolve(&anchor).unwrap().unwrap()), "coração");
    }

    #[test]
    fn edits_elsewhere_keep_the_anchor() {
        let (mut doc, anchor) = anchored(TEXT, "coração");
        let disk = TEXT
            .replace("Primeira linha com ação.", "Linha nova 👍 escrita fora do Prelo.")
            .replace("Fim.", "Fim, com mais texto.");
        assert_eq!(reconcile(&mut doc, &disk), Granularity::Chars);
        assert_eq!(doc.text(), disk);
        assert_eq!(quote(&doc, doc.resolve(&anchor).unwrap().unwrap()), "coração");
    }

    #[test]
    fn edit_inside_the_quote_moves_with_it() {
        let (mut doc, anchor) = anchored(TEXT, "Segunda linha, coração");
        let disk = TEXT.replace("Segunda linha, coração", "Segunda linha e coração");
        reconcile(&mut doc, &disk);
        assert_eq!(doc.text(), disk);
        assert_eq!(
            quote(&doc, doc.resolve(&anchor).unwrap().unwrap()),
            "Segunda linha e coração"
        );
    }

    #[test]
    fn total_replacement_detaches() {
        let (mut doc, anchor) = anchored(TEXT, "coração");
        let disk = "Um arquivo completamente diferente.\n";
        reconcile(&mut doc, disk);
        assert_eq!(doc.text(), disk);
        assert_eq!(doc.resolve(&anchor), Ok(None));
    }

    #[test]
    fn over_the_limit_falls_back_to_lines() {
        let (mut doc, anchor) = anchored(TEXT, "coração");
        let disk = TEXT.replace("Primeira linha com ação.", "Outra primeira linha.");
        assert_eq!(
            reconcile_within(&mut doc, &disk, Duration::ZERO),
            Granularity::Lines
        );
        assert_eq!(doc.text(), disk);
        // A linha da âncora ficou intacta.
        assert_eq!(quote(&doc, doc.resolve(&anchor).unwrap().unwrap()), "coração");
    }

    #[test]
    fn empty_sides() {
        let mut doc = CrdtDoc::from_text("");
        reconcile(&mut doc, TEXT);
        assert_eq!(doc.text(), TEXT);
        reconcile(&mut doc, "");
        assert_eq!(doc.text(), "");
    }
}
