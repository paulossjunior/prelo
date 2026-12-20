//! Contagem de conversas abertas por seção do outline (004, US4; FR-013, research.md R10).
//!
//! Uma seção vai do seu título até o próximo título de nível igual ou menor **no mesmo
//! arquivo**; a conversa conta em toda seção que contém a linha onde o trecho começa (por isso
//! "2 Método" soma o que está em "2.1 Coleta"). Conversa num arquivo incluído por `#include`
//! conta nas seções do próprio arquivo, não na seção onde o `#include` aparece (limitação
//! documentada em R10). Conversa antes do primeiro título do arquivo não conta em nenhuma.

/// Título do outline: nível, arquivo de origem e linha (a partir de 1), em ordem de documento.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section<'a> {
    pub level: u32,
    pub path: &'a str,
    pub line: u32,
}

/// Início de uma conversa aberta e não destacada: arquivo e linha (a partir de 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadStart {
    pub path: String,
    pub line: u32,
}

/// Número de conversas abertas de cada seção, na mesma ordem de `sections`.
pub fn open_per_section(sections: &[Section<'_>], starts: &[ThreadStart]) -> Vec<u32> {
    sections
        .iter()
        .enumerate()
        .map(|(i, section)| {
            // Fim: o próximo título do mesmo arquivo, abaixo deste, de nível igual ou menor.
            let end = sections[i + 1..]
                .iter()
                .filter(|s| s.path == section.path && s.line > section.line)
                .find(|s| s.level <= section.level)
                .map_or(u32::MAX, |s| s.line);
            let count = starts
                .iter()
                .filter(|t| t.path == section.path && t.line >= section.line && t.line < end)
                .count();
            u32::try_from(count).unwrap_or(u32::MAX)
        })
        .collect()
}

/// Linha (a partir de 1) do deslocamento UTF-16 `offset` em `text`.
pub fn line_of(text: &str, offset: u32) -> u32 {
    let mut units = 0u32;
    let mut line = 1u32;
    for ch in text.chars() {
        if units >= offset {
            break;
        }
        units += ch.len_utf16() as u32;
        if ch == '\n' {
            line += 1;
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(path: &str, line: u32) -> ThreadStart {
        ThreadStart {
            path: path.into(),
            line,
        }
    }

    fn sec(level: u32, path: &'static str, line: u32) -> Section<'static> {
        Section { level, path, line }
    }

    #[test]
    fn counts_each_thread_in_the_section_where_it_starts() {
        let sections = [
            sec(1, "main.typ", 1),
            sec(1, "main.typ", 5),
            sec(1, "main.typ", 9),
        ];
        let starts = [
            start("main.typ", 2),
            start("main.typ", 3),
            start("main.typ", 9),
        ];
        assert_eq!(open_per_section(&sections, &starts), [2, 0, 1]);
    }

    #[test]
    fn nested_headings_count_in_the_parent_too() {
        // = Método (1) / == Coleta (3) / == Análise (6) / = Resultados (9)
        let sections = [
            sec(1, "main.typ", 1),
            sec(2, "main.typ", 3),
            sec(2, "main.typ", 6),
            sec(1, "main.typ", 9),
        ];
        let starts = [
            start("main.typ", 2),
            start("main.typ", 4),
            start("main.typ", 7),
        ];
        assert_eq!(open_per_section(&sections, &starts), [3, 1, 1, 0]);
    }

    #[test]
    fn included_file_counts_in_its_own_sections_only() {
        // main.typ: = Intro (1), #include "cap.typ" na linha 3, = Fim (5).
        // cap.typ: = Método (1).
        let sections = [
            sec(1, "main.typ", 1),
            sec(1, "cap.typ", 1),
            sec(1, "main.typ", 5),
        ];
        let starts = [start("cap.typ", 2), start("main.typ", 2)];
        assert_eq!(open_per_section(&sections, &starts), [1, 1, 0]);
    }

    #[test]
    fn thread_before_the_first_heading_counts_nowhere() {
        let sections = [sec(1, "main.typ", 4)];
        assert_eq!(open_per_section(&sections, &[start("main.typ", 1)]), [0]);
        assert_eq!(
            open_per_section(&[], &[start("main.typ", 1)]),
            Vec::<u32>::new()
        );
    }

    #[test]
    fn line_of_counts_utf16_units() {
        let text = "= Tí🎓tulo\nlinha dois\n";
        assert_eq!(line_of(text, 0), 1);
        // "= Tí🎓tulo" tem 10 unidades UTF-16 (o emoji vale 2); o '\n' é a 11ª.
        assert_eq!(line_of(text, 10), 1);
        assert_eq!(line_of(text, 11), 2);
        assert_eq!(line_of(text, 999), 3);
    }
}
