//! Arquivo de revisão `.prelo/review.json` (data-model.md, research.md R5).
//!
//! Entrada não confiável (FR-030 a FR-034), no padrão de `project/record.rs`:
//!
//! - arquivo grande demais, JSON inválido, `schema` ausente ou desconhecido, ou tipo errado no
//!   topo → [`ReviewState::Invalid`]: o projeto abre, nada é exibido e, antes da primeira
//!   gravação nova, o original é copiado para `.prelo/review.json.invalid-<AAAAMMDDThhmmssZ>`;
//! - `schema` maior que o suportado → [`ReviewState::Newer`]: só leitura;
//! - conversa inválida num arquivo válido → guardada bruta ([`Entry::Invalid`]), fora da
//!   exibição, e regravada intacta (FR-032).
//!
//! Campos desconhecidos são preservados ao regravar. A gravação é atômica: temporário na mesma
//! pasta, `fsync` e rename (FR-024).

use std::path::Path;

use serde_json::{Map, Value};

use super::crdt::Anchor;

/// Caminho do arquivo dentro do projeto.
pub const REVIEW_PATH: &str = ".prelo/review.json";
/// Versão do formato que este app lê e grava.
pub const SCHEMA: u64 = 1;
/// Limites de research.md R5 (FR-030).
pub const MAX_REVIEW_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_THREADS: usize = 5_000;
pub const MAX_TOMBSTONES: usize = 20_000;
pub const MAX_MESSAGES: usize = 500;
pub const MAX_BODY_CHARS: usize = 10_000;
pub const MAX_NAME_CHARS: usize = 100;
pub const MAX_QUOTE_CHARS: usize = 500;
pub const MAX_MENTIONS: usize = 50;

/// Estado de uma conversa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Open,
    Resolved,
}

/// Mensagem de uma conversa.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub id: String,
    pub author: String,
    pub at: String,
    pub body: String,
    pub mentions: Vec<String>,
    pub deleted: bool,
    /// Campos desconhecidos, preservados.
    pub extra: Map<String, Value>,
}

/// Conversa ancorada num trecho.
#[derive(Debug, Clone, PartialEq)]
pub struct Thread {
    pub file: String,
    pub anchor: Anchor,
    pub quote: String,
    pub status: Status,
    pub opened_by: String,
    pub opened_at: String,
    pub status_by: Option<String>,
    pub status_at: Option<String>,
    pub messages: Vec<Message>,
    /// Campos desconhecidos (também os de `anchor`), preservados.
    pub extra: Map<String, Value>,
}

/// Conversa lida do arquivo: válida, ou bruta com o motivo da recusa.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Valid(Thread),
    Invalid { raw: Value, why: String },
}

/// Conteúdo de `.prelo/review.json`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReviewFile {
    /// Por id (32 hex). Chaves fora do padrão ficam como [`Entry::Invalid`].
    pub threads: std::collections::BTreeMap<String, Entry>,
    /// Lápides de conversas excluídas, guardadas como vieram (a 005 as interpreta).
    pub tombstones: Map<String, Value>,
    /// `schema` lido (maior que [`SCHEMA`] = só leitura).
    pub schema: u64,
    /// Campos desconhecidos do topo, preservados.
    pub extra: Map<String, Value>,
}

/// Por que o arquivo inteiro foi recusado (aviso `review_json_invalid`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvalidReason {
    TooLarge,
    NotAFile,
    Json(String),
    Schema,
    WrongType(&'static str),
    TooMany(&'static str),
    Io(String),
}

/// Estado em que o arquivo foi lido.
#[derive(Debug, Clone, PartialEq)]
pub enum ReviewState {
    Missing,
    Valid,
    /// `schema` mais novo: exibido, nunca gravado (FR-034).
    Newer,
    /// Recusado; `backed_up` diz se a cópia `.invalid-<ts>` já foi feita.
    Invalid {
        reason: InvalidReason,
        backed_up: bool,
    },
}

/// Arquivo em uso pelo projeto aberto.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedReview {
    pub file: ReviewFile,
    pub state: ReviewState,
}

/// Falha ao gravar.
#[derive(Debug)]
pub enum SaveError {
    /// `schema` mais novo: só leitura (`review_read_only`).
    ReadOnly,
    Io(std::io::Error),
}

impl ReviewFile {
    /// Arquivo vazio na versão atual.
    pub fn new() -> Self {
        todo!("T015")
    }

    /// Interpreta os bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, InvalidReason> {
        let _ = bytes;
        todo!("T015")
    }

    /// JSON a gravar (inclui conversas inválidas e campos desconhecidos, intactos).
    pub fn to_json(&self) -> Vec<u8> {
        todo!("T015")
    }

    /// Conversas válidas, por id.
    pub fn valid_threads(&self) -> impl Iterator<Item = (&String, &Thread)> {
        self.threads.iter().filter_map(|(id, entry)| match entry {
            Entry::Valid(thread) => Some((id, thread)),
            Entry::Invalid { .. } => None,
        })
    }

    /// Quantas conversas foram recusadas (aviso `review_threads_skipped`).
    pub fn skipped(&self) -> usize {
        self.threads
            .values()
            .filter(|e| matches!(e, Entry::Invalid { .. }))
            .count()
    }
}

/// Id novo: 128 bits aleatórios em hex.
pub fn new_id() -> String {
    todo!("T015")
}

/// Agora, em RFC 3339 UTC com segundos (`2026-12-02T15:04:05Z`).
pub fn now_rfc3339() -> String {
    todo!("T015")
}

/// Lê `.prelo/review.json` de `root`. Nunca falha.
pub fn load(root: &Path) -> LoadedReview {
    let _ = root;
    todo!("T015")
}

/// Grava de forma atômica. Com o arquivo inválido, copia o original antes (FR-031).
pub fn save(root: &Path, loaded: &mut LoadedReview) -> Result<(), SaveError> {
    let _ = (root, loaded);
    todo!("T015")
}

/// Gravação atômica com um gancho antes do rename (testes de interrupção, T011).
fn write_atomic_with(
    path: &Path,
    bytes: &[u8],
    before_rename: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<()> {
    let _ = (path, bytes, before_rename);
    todo!("T015")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use tempfile::TempDir;

    const ANCHOR_START: &str = "AAG0AQA=";
    const ANCHOR_END: &str = "AAHIAUE=";
    const ID: &str = "000000000000000000000000000000a1";
    const MID: &str = "00000000000000000000000000000001";

    fn message() -> Value {
        json!({ "id": MID, "author": "Ana", "at": "2026-11-26T12:00:00Z",
                "body": "Citar aqui?", "mentions": [], "deleted": false })
    }

    fn thread() -> Value {
        json!({
            "file": "main.typ",
            "anchor": { "start": ANCHOR_START, "end": ANCHOR_END },
            "quote": "comentários ancorados",
            "status": "open",
            "openedBy": "Ana",
            "openedAt": "2026-11-26T12:00:00Z",
            "messages": [message()],
        })
    }

    fn file_with(thread: Value) -> Vec<u8> {
        serde_json::to_vec(&json!({ "schema": 1, "threads": { ID: thread } })).unwrap()
    }

    /// Conversa com `field` trocado por `value` (ou removido com `Value::Null` em `remove`).
    fn with(field: &str, value: Value) -> Value {
        let mut t = thread();
        set(&mut t, field, value);
        t
    }

    fn set(target: &mut Value, path: &str, value: Value) {
        let mut cur = target;
        let parts: Vec<&str> = path.split('.').collect();
        for part in &parts[..parts.len() - 1] {
            cur = match part.parse::<usize>() {
                Ok(i) => &mut cur[i],
                Err(_) => &mut cur[*part],
            };
        }
        let last = parts[parts.len() - 1];
        if value == json!("<remove>") {
            cur.as_object_mut().unwrap().remove(last);
        } else {
            cur[last] = value;
        }
    }

    fn skipped(thread: Value) -> usize {
        ReviewFile::parse(&file_with(thread)).unwrap().skipped()
    }

    #[test]
    fn valid_thread_round_trips_with_unknown_fields() {
        let mut t = thread();
        t["futuro"] = json!({ "x": 1 });
        t["anchor"]["extra"] = json!(true);
        t["messages"][0]["reacoes"] = json!(["👍"]);
        let bytes = serde_json::to_vec(&json!({
            "schema": 1, "threads": { ID: t }, "tombstones": {}, "novo": [1, 2]
        }))
        .unwrap();
        let file = ReviewFile::parse(&bytes).unwrap();
        assert_eq!(file.skipped(), 0);
        let (id, thread) = file.valid_threads().next().unwrap();
        assert_eq!(id, ID);
        assert_eq!(thread.status, Status::Open);
        assert_eq!(thread.messages[0].body, "Citar aqui?");

        let back: Value = serde_json::from_slice(&file.to_json()).unwrap();
        let original: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(back, original);
    }

    #[test]
    fn new_file_is_schema_1_with_empty_threads() {
        let back: Value = serde_json::from_slice(&ReviewFile::new().to_json()).unwrap();
        assert_eq!(back["schema"], 1);
        assert_eq!(back["threads"], json!({}));
    }

    #[test]
    fn top_level_problems_reject_the_whole_file() {
        let cases: Vec<(&[u8], InvalidReason)> = vec![
            (b"{", InvalidReason::Json(String::new())),
            (br#"[]"#, InvalidReason::WrongType("(raiz)")),
            (br#"{"threads":{}}"#, InvalidReason::Schema),
            (br#"{"schema":0,"threads":{}}"#, InvalidReason::Schema),
            (br#"{"schema":"1","threads":{}}"#, InvalidReason::Schema),
            (br#"{"schema":1}"#, InvalidReason::WrongType("threads")),
            (
                br#"{"schema":1,"threads":[]}"#,
                InvalidReason::WrongType("threads"),
            ),
            (
                br#"{"schema":1,"threads":{},"tombstones":[]}"#,
                InvalidReason::WrongType("tombstones"),
            ),
        ];
        for (bytes, want) in cases {
            let got = ReviewFile::parse(bytes).unwrap_err();
            match (&got, &want) {
                (InvalidReason::Json(_), InvalidReason::Json(_)) => {}
                _ => assert_eq!(got, want, "{}", String::from_utf8_lossy(bytes)),
            }
        }
        // Não UTF-8.
        assert!(matches!(
            ReviewFile::parse(b"{\"schema\":1,\"threads\":{\"\xff\":1}}"),
            Err(InvalidReason::Json(_))
        ));
    }

    #[test]
    fn newer_schema_is_read() {
        let bytes =
            serde_json::to_vec(&json!({ "schema": 2, "threads": { ID: thread() } })).unwrap();
        let file = ReviewFile::parse(&bytes).unwrap();
        assert_eq!(file.schema, 2);
        assert_eq!(file.valid_threads().count(), 1);
    }

    #[test]
    fn too_many_threads_or_tombstones() {
        let mut threads = Map::new();
        for i in 0..=MAX_THREADS {
            threads.insert(format!("{i:032x}"), thread());
        }
        let bytes = serde_json::to_vec(&json!({ "schema": 1, "threads": threads })).unwrap();
        assert_eq!(
            ReviewFile::parse(&bytes),
            Err(InvalidReason::TooMany("threads"))
        );

        let mut tombs = Map::new();
        for i in 0..=MAX_TOMBSTONES {
            tombs.insert(
                format!("{i:032x}"),
                json!({ "by": "Ana", "at": "2026-11-26T12:00:00Z" }),
            );
        }
        let bytes = serde_json::to_vec(&json!({ "schema": 1, "threads": {}, "tombstones": tombs }))
            .unwrap();
        assert_eq!(
            ReviewFile::parse(&bytes),
            Err(InvalidReason::TooMany("tombstones"))
        );
    }

    #[test]
    fn too_large_is_refused_before_parsing() {
        let mut bytes = file_with(thread());
        bytes.resize(MAX_REVIEW_BYTES as usize + 1, b' ');
        assert_eq!(ReviewFile::parse(&bytes), Err(InvalidReason::TooLarge));
    }

    #[test]
    fn each_restricted_field_is_validated() {
        let long = |n: usize| json!("x".repeat(n));
        let bad: Vec<(&str, Value)> = vec![
            // Thread.file
            ("file", json!("../fora.typ")),
            ("file", json!("/etc/passwd")),
            ("file", json!("cap\\metodo.typ")),
            ("file", json!("main\u{0}.typ")),
            ("file", json!("")),
            ("file", json!("C:/x.typ")),
            ("file", json!(1)),
            // Thread.anchor.start / end
            ("anchor.start", json!("!!não-base64!!")),
            ("anchor.start", json!(base64_of(&[7u8; 300]))),
            ("anchor.end", json!(1)),
            ("anchor.end", json!("<remove>")),
            ("anchor", json!("<remove>")),
            // Thread.quote
            ("quote", long(MAX_QUOTE_CHARS + 1)),
            ("quote", json!(null)),
            // Thread.status
            ("status", json!("talvez")),
            // Thread.openedBy
            ("openedBy", json!("")),
            ("openedBy", long(MAX_NAME_CHARS + 1)),
            ("openedBy", json!("Ana\u{7}")),
            // Thread.openedAt
            ("openedAt", json!("ontem")),
            ("openedAt", json!("2026-11-26T12:00:00+03:00")),
            ("openedAt", json!("2026-13-26T12:00:00Z")),
            // Thread.statusBy / statusAt
            ("statusBy", json!("")),
            ("statusAt", json!("2026-11-26")),
            // Thread.messages
            ("messages", json!([])),
            ("messages", json!(vec![message(); MAX_MESSAGES + 1])),
            // Message.id
            ("messages.0.id", json!("ABC")),
            // Message.author
            ("messages.0.author", long(MAX_NAME_CHARS + 1)),
            // Message.at
            ("messages.0.at", json!("2026-11-26 12:00")),
            // Message.body
            ("messages.0.body", long(MAX_BODY_CHARS + 1)),
            ("messages.0.body", json!("   ")),
            // Message.mentions
            ("messages.0.mentions", json!(vec!["Ana"; MAX_MENTIONS + 1])),
            ("messages.0.mentions", json!([""])),
            // Message.deleted
            ("messages.0.deleted", json!("não")),
        ];
        for (field, value) in bad {
            assert_eq!(skipped(with(field, value.clone())), 1, "{field} = {value}");
        }
        // Mensagem apagada: corpo e menções vazios; com texto é inválida.
        let mut t = thread();
        set(&mut t, "messages.0.deleted", json!(true));
        assert_eq!(skipped(t.clone()), 1, "apagada com corpo");
        set(&mut t, "messages.0.body", json!(""));
        assert_eq!(skipped(t), 0, "apagada vazia");
        // Ids de mensagem repetidos.
        assert_eq!(skipped(with("messages", json!([message(), message()]))), 1);
        // Limites exatos são aceitos.
        assert_eq!(skipped(with("quote", long(MAX_QUOTE_CHARS))), 0);
        assert_eq!(skipped(with("messages.0.body", long(MAX_BODY_CHARS))), 0);
        assert_eq!(skipped(with("openedBy", long(MAX_NAME_CHARS))), 0);
        // Data com fração de segundo.
        assert_eq!(
            skipped(with("openedAt", json!("2026-11-26T12:00:00.123Z"))),
            0
        );
        // Conteúdo hostil é só texto.
        assert_eq!(
            skipped(with(
                "messages.0.body",
                json!("<script>x</script> #import \"/x\": *")
            )),
            0
        );
    }

    #[test]
    fn thread_ids_must_be_32_hex() {
        for key in ["ABC", "000000000000000000000000000000A1", "a1"] {
            let bytes =
                serde_json::to_vec(&json!({ "schema": 1, "threads": { key: thread() } })).unwrap();
            assert_eq!(ReviewFile::parse(&bytes).unwrap().skipped(), 1, "{key}");
        }
    }

    #[test]
    fn tombstoned_id_is_skipped() {
        let bytes = serde_json::to_vec(&json!({
            "schema": 1, "threads": { ID: thread() },
            "tombstones": { ID: { "by": "Ana", "at": "2026-11-26T12:00:00Z" } }
        }))
        .unwrap();
        assert_eq!(ReviewFile::parse(&bytes).unwrap().skipped(), 1);
    }

    #[test]
    fn invalid_thread_is_kept_verbatim() {
        let bad = with("status", json!("talvez"));
        let bytes = serde_json::to_vec(&json!({
            "schema": 1, "threads": { ID: bad.clone(), "00000000000000000000000000000002": thread() }
        }))
        .unwrap();
        let file = ReviewFile::parse(&bytes).unwrap();
        assert_eq!(file.skipped(), 1);
        assert_eq!(file.valid_threads().count(), 1);
        let back: Value = serde_json::from_slice(&file.to_json()).unwrap();
        assert_eq!(back["threads"][ID], bad);
    }

    #[test]
    fn generated_ids_and_dates_are_valid() {
        let re_hex =
            |s: &str| s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        let a = new_id();
        let b = new_id();
        assert!(re_hex(&a) && re_hex(&b));
        assert_ne!(a, b);
        let now = now_rfc3339();
        assert_eq!(skipped(with("openedAt", json!(now))), 0, "{now}");
    }

    fn base64_of(bytes: &[u8]) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    // ---- load / save -------------------------------------------------------------------

    fn project(contents: Option<&[u8]>) -> TempDir {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join(".prelo")).unwrap();
        if let Some(bytes) = contents {
            fs::write(dir.path().join(REVIEW_PATH), bytes).unwrap();
        }
        dir
    }

    fn invalid_copies(dir: &TempDir) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir.path().join(".prelo"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with("review.json.invalid-"))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn missing_file_loads_empty_and_saves() {
        let dir = project(None);
        let mut loaded = load(dir.path());
        assert_eq!(loaded.state, ReviewState::Missing);
        loaded.file.threads.insert(
            ID.into(),
            Entry::Valid(
                ReviewFile::parse(&file_with(thread()))
                    .unwrap()
                    .valid_threads()
                    .next()
                    .unwrap()
                    .1
                    .clone(),
            ),
        );
        save(dir.path(), &mut loaded).unwrap();
        assert_eq!(loaded.state, ReviewState::Valid);
        let back = ReviewFile::parse(&fs::read(dir.path().join(REVIEW_PATH)).unwrap()).unwrap();
        assert_eq!(back.valid_threads().count(), 1);
    }

    #[test]
    fn invalid_file_is_copied_once_before_first_write() {
        let original = b"{ quebrado".to_vec();
        let dir = project(Some(&original));
        let mut loaded = load(dir.path());
        assert!(matches!(
            loaded.state,
            ReviewState::Invalid {
                backed_up: false,
                ..
            }
        ));
        // Ler não grava nada.
        assert_eq!(fs::read(dir.path().join(REVIEW_PATH)).unwrap(), original);
        assert!(invalid_copies(&dir).is_empty());

        save(dir.path(), &mut loaded).unwrap();
        let copies = invalid_copies(&dir);
        assert_eq!(copies.len(), 1);
        let name = &copies[0];
        // review.json.invalid-AAAAMMDDThhmmssZ
        let ts = name.trim_start_matches("review.json.invalid-");
        assert_eq!(ts.len(), 16, "{name}");
        assert!(ts.ends_with('Z') && ts.as_bytes()[8] == b'T', "{name}");
        assert_eq!(
            fs::read(dir.path().join(".prelo").join(name)).unwrap(),
            original
        );
        assert_eq!(loaded.state, ReviewState::Valid);
        // A segunda gravação não copia de novo.
        save(dir.path(), &mut loaded).unwrap();
        assert_eq!(invalid_copies(&dir).len(), 1);
    }

    #[test]
    fn newer_schema_is_read_only() {
        let bytes =
            serde_json::to_vec(&json!({ "schema": 2, "threads": { ID: thread() } })).unwrap();
        let dir = project(Some(&bytes));
        let mut loaded = load(dir.path());
        assert_eq!(loaded.state, ReviewState::Newer);
        assert_eq!(loaded.file.valid_threads().count(), 1);
        assert!(matches!(
            save(dir.path(), &mut loaded),
            Err(SaveError::ReadOnly)
        ));
        assert_eq!(fs::read(dir.path().join(REVIEW_PATH)).unwrap(), bytes);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_or_directory_is_not_read() {
        let outside = TempDir::new().unwrap();
        fs::write(outside.path().join("r.json"), file_with(thread())).unwrap();
        let dir = project(None);
        std::os::unix::fs::symlink(outside.path().join("r.json"), dir.path().join(REVIEW_PATH))
            .unwrap();
        assert!(matches!(
            load(dir.path()).state,
            ReviewState::Invalid {
                reason: InvalidReason::NotAFile,
                ..
            }
        ));
        let dir = project(None);
        fs::create_dir(dir.path().join(REVIEW_PATH)).unwrap();
        assert!(matches!(
            load(dir.path()).state,
            ReviewState::Invalid {
                reason: InvalidReason::NotAFile,
                ..
            }
        ));
    }

    // ---- T011: gravação atômica -------------------------------------------------------

    #[test]
    fn interrupted_write_keeps_previous_version() {
        let previous = file_with(thread());
        let dir = project(Some(&previous));
        let path = dir.path().join(REVIEW_PATH);
        let err = write_atomic_with(&path, b"{\"schema\":1,\"threads\":{}}", || {
            Err(std::io::Error::other("queda simulada antes do rename"))
        })
        .unwrap_err();
        assert!(err.to_string().contains("queda simulada"));
        assert_eq!(
            fs::read(&path).unwrap(),
            previous,
            "versão anterior inteira"
        );
        let names: Vec<_> = fs::read_dir(dir.path().join(".prelo"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["review.json"], "sem temporário largado");
    }

    #[test]
    fn completed_write_replaces_whole_file() {
        let dir = project(Some(&file_with(thread())));
        let path = dir.path().join(REVIEW_PATH);
        write_atomic_with(&path, b"{\"schema\":1,\"threads\":{}}", || Ok(())).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{\"schema\":1,\"threads\":{}}");
    }
}
