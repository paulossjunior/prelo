//! Encerramento forçado (004, T022; SC-002, FR-023, Princípio III).
//!
//! O próprio binário deste teste roda como processo filho (`REVIEW_CRASH_ROOT` aponta o
//! projeto): ele cria conversas e respostas em sequência e escreve `CONFIRMED <tipo> <id>` só
//! depois de a ação voltar `Ok` (o ponto em que a interface mostraria a ação como feita). O pai
//! lê algumas confirmações e mata o filho (`Child::kill`: `SIGKILL` no Unix, `TerminateProcess`
//! no Windows) com um atraso aleatório, para cair em pontos diferentes da gravação seguinte.
//!
//! Em 100 repetições, ao reabrir:
//! - `.prelo/review.json` é sempre JSON válido e carrega sem aviso (nada de `.invalid-*`);
//! - toda conversa e toda resposta confirmadas estão presentes;
//! - toda conversa confirmada tem a âncora resolvida no `.typ` (o estado CRDT foi gravado
//!   antes de confirmar).

mod support;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use prelo_lib::fs::scope::Scope;
use prelo_lib::review::file::Status;
use prelo_lib::review::{Actor, ProjectReview};
use support::TempProject;

const ROOT_VAR: &str = "REVIEW_CRASH_ROOT";
const CHILD: &str = "child_creates_comments_until_killed";
const REPETITIONS: usize = 100;

const ACTOR: Actor<'static> = Actor {
    name: Some("Bruno"),
    owner: Some("Ana"),
};

/// Trechos comentados pelo filho, em rodízio.
const WORDS: [&str; 4] = ["estudo", "colaborativa", "Método", "retrabalho"];

fn utf16_range(text: &str, needle: &str) -> (u32, u32) {
    let from = text[..text.find(needle).unwrap()].encode_utf16().count() as u32;
    (from, from + needle.encode_utf16().count() as u32)
}

/// Processo filho: só age com `REVIEW_CRASH_ROOT`; rodado direto, não faz nada.
#[test]
fn child_creates_comments_until_killed() {
    let Ok(root) = std::env::var(ROOT_VAR) else {
        return;
    };
    let scope = Scope::new(&root).unwrap();
    let mut review = ProjectReview::load(&scope);
    let text = std::fs::read_to_string(Path::new(&root).join("main.typ")).unwrap();
    review.open_doc("main.typ", &text);
    let mut out = std::io::stdout().lock();
    let mut last: Option<String> = None;
    for i in 0..4_000 {
        let (kind, id) = match (&last, i % 3) {
            (Some(thread), 2) => {
                let view = review
                    .reply(ACTOR, thread, &format!("resposta {i}"))
                    .unwrap();
                ("reply", view.messages.last().unwrap().id.clone())
            }
            _ => {
                let (from, to) = utf16_range(&text, WORDS[i % WORDS.len()]);
                let view = review
                    .create_thread(ACTOR, "main.typ", from, to, &format!("nota {i}"))
                    .unwrap();
                last = Some(view.id.clone());
                ("thread", view.id)
            }
        };
        writeln!(out, "CONFIRMED {kind} {id}").unwrap();
        out.flush().unwrap();
    }
}

/// Xorshift64 com semente fixa.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

#[test]
fn confirmed_comments_survive_a_forced_kill() {
    let exe = std::env::current_exe().unwrap();
    let mut rng = Rng(0x5eed_0004_0022);
    for rep in 0..REPETITIONS {
        let project = TempProject::from_fixture("review/artigo");
        let root = project.root();
        let mut child = Command::new(&exe)
            .args([CHILD, "--exact", "--nocapture", "--test-threads=1"])
            .env(ROOT_VAR, &root)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("processo filho");
        let wanted = 1 + rng.below(4) as usize;
        let mut threads = Vec::new();
        let mut replies = Vec::new();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        while threads.len() + replies.len() < wanted {
            let line = lines
                .next()
                .unwrap_or_else(|| panic!("repetição {rep}: filho terminou antes da hora"))
                .unwrap();
            let Some(rest) = line.strip_prefix("CONFIRMED ") else {
                continue;
            };
            match rest.split_once(' ') {
                Some(("thread", id)) => threads.push(id.to_owned()),
                Some(("reply", id)) => replies.push(id.to_owned()),
                _ => panic!("linha inesperada: {line}"),
            }
        }
        std::thread::sleep(Duration::from_micros(rng.below(3_000)));
        child.kill().expect("matar o filho");
        child.wait().unwrap();
        drop(lines);

        check_reopened(&root, &threads, &replies, rep);
    }
}

fn check_reopened(root: &Path, threads: &[String], replies: &[String], rep: usize) {
    let raw = std::fs::read(root.join(".prelo/review.json")).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&raw)
        .unwrap_or_else(|e| panic!("repetição {rep}: review.json inválido: {e}"));
    let backups = std::fs::read_dir(root.join(".prelo"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains(".invalid-"))
        .count();
    assert_eq!(backups, 0, "repetição {rep}: cópia de arquivo inválido");

    let scope = Scope::new(root).unwrap();
    let mut review = ProjectReview::load(&scope);
    let loaded = serde_json::to_value(review.update("loaded")).unwrap();
    assert_eq!(loaded["warnings"], serde_json::json!([]), "repetição {rep}");
    let text = std::fs::read_to_string(root.join("main.typ")).unwrap();
    review.open_doc("main.typ", &text);
    let open = review.list_threads(ACTOR, Status::Open);
    for id in threads {
        let view = open
            .iter()
            .find(|v| &v.id == id)
            .unwrap_or_else(|| panic!("repetição {rep}: conversa confirmada {id} sumiu"));
        let span = view
            .range
            .unwrap_or_else(|| panic!("repetição {rep}: âncora de {id} não resolve"));
        let units: Vec<u16> = text.encode_utf16().collect();
        let quote = String::from_utf16(&units[span.from as usize..span.to as usize]).unwrap();
        assert_eq!(quote, view.quote, "repetição {rep}: {id}");
    }
    let messages: Vec<&str> = json["threads"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|t| t["messages"].as_array().unwrap())
        .filter_map(|m| m["id"].as_str())
        .collect();
    for id in replies {
        assert!(
            messages.contains(&id.as_str()),
            "repetição {rep}: resposta confirmada {id} sumiu"
        );
    }
}
