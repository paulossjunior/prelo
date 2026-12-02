//! Âncoras sob edição (004, T021; SC-003, FR-006, FR-009).
//!
//! Dez conversas em trechos de `main.typ` da fixture; 200 edições aleatórias (semente fixa)
//! antes, dentro e depois dos trechos, pelo mesmo caminho de `edit_file` (deltas UTF-16);
//! nos passos 50 e 150 um trecho inteiro é apagado de propósito. `REVIEW_ANCHOR_SEED=<n>`
//! troca a semente para explorar outros casos (200 sementes passaram na escrita do teste).
//! Um modelo independente acompanha onde cada trecho deve estar:
//!
//! - inserção exatamente na borda fica fora do trecho (início `After`, fim `Before`);
//! - inserção no meio aumenta o trecho; apagar encolhe; apagar tudo deixa `detached`;
//! - se o primeiro caractere do trecho foi apagado, o início fica no caractere apagado, e o
//!   yrs põe texto novo depois dele: digitar ali entra no trecho (apagar o começo e digitar
//!   no lugar é substituir o começo, e o comentário cobre o texto novo);
//! - nenhuma conversa some, e trecho apagado nunca volta a ter `range`.
//!
//! No fim, uma mudança externa do `.typ` (texto novo inteiro no disco) passa pela
//! reconciliação: um prefixo inserido desloca os trechos vivos sem mudar o texto deles, e o
//! trecho cujo texto sumiu fica `detached`. Limite conhecido: mudança feita fora do editor não
//! traz intenção, só o texto final. Se o trecho apagado começa com o mesmo caractere que vem
//! antes dele, ou termina com o mesmo que vem depois, o diff mínimo pode "guardar" esse
//! caractere de dentro do trecho e apagar o vizinho igual; a conversa fica presa num caractere
//! de texto idêntico em vez de `detached`. O mesmo vale para qualquer caractere de dentro do
//! trecho que se repita ali perto: o diff mínimo não precisa apagar um bloco contínuo. Nada se
//! perde (FR-009); para conferir o caso exato, a vítima usa caracteres que não aparecem em
//! outro lugar do texto.

mod support;

use prelo_lib::fs::save::Change;
use prelo_lib::fs::scope::Scope;
use prelo_lib::review::file::Status;
use prelo_lib::review::{Actor, ProjectReview, ThreadView};
use support::TempProject;

const ACTOR: Actor<'static> = Actor {
    name: Some("Bruno"),
    owner: Some("Ana"),
};

/// Xorshift64 com semente fixa: o teste é reprodutível sem dependência nova.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Texto em unidades UTF-16 e o trecho esperado de cada conversa (`None` = apagado).
struct Model {
    text: Vec<u16>,
    ranges: Vec<Option<(usize, usize)>>,
    /// O caractere do início do trecho foi apagado (a âncora ficou num tombstone).
    start_deleted: Vec<bool>,
}

impl Model {
    /// Não deixa uma posição no meio de um par substituto.
    fn boundary(&self, pos: usize) -> usize {
        let pos = pos.min(self.text.len());
        if pos < self.text.len() && (0xDC00..0xE000).contains(&self.text[pos]) {
            pos - 1
        } else {
            pos
        }
    }

    fn insert(&mut self, at: usize, s: &str) {
        let units: Vec<u16> = s.encode_utf16().collect();
        let n = units.len();
        self.text.splice(at..at, units);
        for (range, start_deleted) in self.ranges.iter_mut().zip(&self.start_deleted) {
            let Some((from, to)) = range else { continue };
            if at < *from || (at == *from && !start_deleted) {
                *from += n;
            }
            if at < *to {
                *to += n;
            }
        }
    }

    fn delete(&mut self, a: usize, b: usize) {
        let n = b - a;
        self.text.drain(a..b);
        for (range, start_deleted) in self.ranges.iter_mut().zip(&mut self.start_deleted) {
            let Some((from, to)) = *range else { continue };
            if (a..b).contains(&from) {
                *start_deleted = true;
            }
            let from = match from {
                f if f < a => f,
                f if f < b => a,
                f => f - n,
            };
            let to = match to {
                t if t <= a => t,
                t if t <= b => a,
                t => t - n,
            };
            *range = (from < to).then_some((from, to));
        }
    }

    fn slice(&self, (from, to): (usize, usize)) -> String {
        String::from_utf16(&self.text[from..to]).unwrap()
    }
}

/// Trechos de `main.typ` comentados: palavras inteiras, sem sobreposição.
const WORDS: [&str; 10] = [
    "revisão\"",
    "Introdução",
    "estudo",
    "colaborativa",
    "acadêmicos",
    "comentários ancorados",
    "documento. 🎓",
    "Método",
    "resultados mostram",
    "retrabalho",
];

const INSERTS: [&str; 6] = ["x", "ação ", "🎓", "\n", "palavra nova ", "é"];

fn by_id<'a>(views: &'a [ThreadView], id: &str) -> &'a ThreadView {
    views
        .iter()
        .find(|v| v.id == id)
        .unwrap_or_else(|| panic!("conversa {id} sumiu"))
}

fn check(review: &ProjectReview, model: &Model, ids: &[String], step: &str) {
    let views = review.list_threads(ACTOR, Status::Open);
    assert_eq!(views.len(), ids.len() + 1, "{step}: conversas sumiram");
    for (id, expected) in ids.iter().zip(&model.ranges) {
        let view = by_id(&views, id);
        match expected {
            Some((from, to)) => {
                let span = view
                    .range
                    .unwrap_or_else(|| panic!("{step}: {id} perdeu o trecho"));
                assert_eq!(
                    (span.from as usize, span.to as usize),
                    (*from, *to),
                    "{step}: {id} esperado {:?}",
                    model.slice((*from, *to))
                );
                assert!(!view.detached, "{step}: {id}");
            }
            None => {
                assert!(view.detached, "{step}: {id} devia estar detached");
                assert_eq!(view.range, None, "{step}: {id}");
            }
        }
    }
}

#[test]
fn anchors_follow_200_random_edits_and_external_change() {
    let project = TempProject::from_fixture("review/artigo");
    let scope = Scope::new(project.root()).unwrap();
    let mut review = ProjectReview::load(&scope);
    let original = std::fs::read_to_string(project.root().join("main.typ")).unwrap();
    review.open_doc("main.typ", &original);

    let mut model = Model {
        text: original.encode_utf16().collect(),
        ranges: Vec::new(),
        start_deleted: Vec::new(),
    };
    let mut ids = Vec::new();
    for word in WORDS {
        let from = original[..original.find(word).unwrap()]
            .encode_utf16()
            .count();
        let to = from + word.encode_utf16().count();
        let view = review
            .create_thread(ACTOR, "main.typ", from as u32, to as u32, "nota")
            .unwrap();
        assert_eq!(view.quote, word);
        ids.push(view.id);
        model.ranges.push(Some((from, to)));
        model.start_deleted.push(false);
    }
    check(&review, &model, &ids, "criação");

    let seed: u64 = std::env::var("REVIEW_ANCHOR_SEED")
        .map(|s| s.parse().unwrap())
        .unwrap_or(0x5eed_0004_0021);
    let mut rng = Rng(seed);
    for step in 0..200 {
        // Dois terços das edições caem perto de um trecho (bordas incluídas).
        let near = if rng.below(3) < 2 {
            let live: Vec<(usize, usize)> = model.ranges.iter().flatten().copied().collect();
            live.get(rng.below(live.len())).copied()
        } else {
            None
        };
        let pos = match near {
            Some((from, to)) => {
                let lo = from.saturating_sub(3);
                lo + rng.below(to + 3 - lo + 1)
            }
            None => rng.below(model.text.len() + 1),
        };
        let a = model.boundary(pos);
        // Nos passos 50 e 150 um trecho vivo inteiro some (exato; depois com folga).
        let forced = match step {
            50 | 150 => {
                let live: Vec<(usize, usize)> = model.ranges.iter().flatten().copied().collect();
                live.get(rng.below(live.len())).map(|&(from, to)| {
                    let pad = usize::from(step == 150);
                    (
                        model.boundary(from.saturating_sub(pad)),
                        model.boundary(to + pad),
                    )
                })
            }
            _ => None,
        };
        let change = if let Some((a, b)) = forced {
            model.delete(a, b);
            Change {
                from: a,
                to: b,
                insert: String::new(),
            }
        } else if rng.below(5) < 3 {
            let s = INSERTS[rng.below(INSERTS.len())];
            model.insert(a, s);
            Change {
                from: a,
                to: a,
                insert: s.to_owned(),
            }
        } else {
            let b = model.boundary(a + 1 + rng.below(5));
            let b = if b <= a { model.boundary(a + 2) } else { b };
            if b <= a {
                continue;
            }
            model.delete(a, b);
            Change {
                from: a,
                to: b,
                insert: String::new(),
            }
        };
        review.edit("main.typ", std::slice::from_ref(&change));
        check(&review, &model, &ids, &format!("edição {step} {change:?}"));
    }
    let deleted = model.ranges.iter().filter(|r| r.is_none()).count();
    assert!(deleted > 0, "a semente devia apagar algum trecho");
    assert!(deleted < WORDS.len(), "a semente devia manter algum trecho");

    // Mudança externa: prefixo novo + um trecho comentado inteiro some. A vítima é escrita
    // agora no editor com caracteres que não existem no resto do texto (ver o cabeçalho).
    let at = model.boundary(model.text.len() / 2);
    model.insert(at, "§¶");
    review.edit(
        "main.typ",
        &[Change {
            from: at,
            to: at,
            insert: "§¶".into(),
        }],
    );
    let victim_view = review
        .create_thread(ACTOR, "main.typ", at as u32, at as u32 + 2, "nota")
        .unwrap();
    assert_eq!(victim_view.quote, "§¶");
    ids.push(victim_view.id);
    model.ranges.push(Some((at, at + 2)));
    model.start_deleted.push(false);
    check(&review, &model, &ids, "vítima criada");
    let victim = ids.len() - 1;
    model.delete(at, at + 2);
    let prefix = "// cabeçalho novo\n";
    model.insert(0, prefix);
    let disk = String::from_utf16(&model.text).unwrap();
    let before: Vec<Option<String>> = model
        .ranges
        .iter()
        .map(|r| r.map(|r| model.slice(r)))
        .collect();
    review.disk_replaced("main.typ", &disk);
    let views = review.list_threads(ACTOR, Status::Open);
    assert!(by_id(&views, &ids[victim]).detached, "trecho apagado fora");
    for (id, text) in ids.iter().zip(&before) {
        let view = by_id(&views, id);
        match text {
            Some(text) => {
                let span = view.range.expect("trecho vivo depois da reconciliação");
                let units: Vec<u16> = disk.encode_utf16().collect();
                let got = String::from_utf16(&units[span.from as usize..span.to as usize]).unwrap();
                assert_eq!(&got, text, "{id}");
            }
            None => assert!(view.detached, "{id}"),
        }
    }
}
