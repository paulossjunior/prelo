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

use super::crdt::{check_anchor, is_relative_path, Anchor};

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
    /// Campos desconhecidos, preservados.
    pub extra: Map<String, Value>,
    /// Campos desconhecidos de `anchor`, preservados.
    pub anchor_extra: Map<String, Value>,
}

/// Conversa lida do arquivo: válida, ou bruta com o motivo da recusa.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Valid(Box<Thread>),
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
        Self {
            schema: SCHEMA,
            ..Self::default()
        }
    }

    /// Interpreta os bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, InvalidReason> {
        if bytes.len() as u64 > MAX_REVIEW_BYTES {
            return Err(InvalidReason::TooLarge);
        }
        let value: Value =
            serde_json::from_slice(bytes).map_err(|e| InvalidReason::Json(e.to_string()))?;
        let Value::Object(mut root) = value else {
            return Err(InvalidReason::WrongType("(raiz)"));
        };
        let schema = match root.remove("schema") {
            Some(Value::Number(n)) => n.as_u64().filter(|&n| n >= SCHEMA),
            _ => None,
        }
        .ok_or(InvalidReason::Schema)?;
        let Some(Value::Object(threads)) = root.remove("threads") else {
            return Err(InvalidReason::WrongType("threads"));
        };
        if threads.len() > MAX_THREADS {
            return Err(InvalidReason::TooMany("threads"));
        }
        let tombstones = match root.remove("tombstones") {
            None => Map::new(),
            Some(Value::Object(t)) if t.len() > MAX_TOMBSTONES => {
                return Err(InvalidReason::TooMany("tombstones"))
            }
            Some(Value::Object(t)) => t,
            Some(_) => return Err(InvalidReason::WrongType("tombstones")),
        };

        let threads = threads
            .into_iter()
            .map(|(id, raw)| {
                let entry = if !is_id(&id) {
                    Entry::Invalid {
                        raw,
                        why: "id fora do padrão".into(),
                    }
                } else if tombstones.contains_key(&id) {
                    Entry::Invalid {
                        raw,
                        why: "conversa excluída (lápide)".into(),
                    }
                } else {
                    match Thread::from_value(&raw) {
                        Ok(thread) => Entry::Valid(Box::new(thread)),
                        Err(why) => Entry::Invalid { raw, why },
                    }
                };
                (id, entry)
            })
            .collect();
        Ok(Self {
            threads,
            tombstones,
            schema,
            extra: root,
        })
    }

    /// JSON a gravar (inclui conversas inválidas e campos desconhecidos, intactos).
    pub fn to_json(&self) -> Vec<u8> {
        let mut root = self.extra.clone();
        root.insert("schema".into(), Value::from(self.schema));
        let threads: Map<String, Value> = self
            .threads
            .iter()
            .map(|(id, entry)| {
                let value = match entry {
                    Entry::Valid(thread) => thread.to_value(),
                    Entry::Invalid { raw, .. } => raw.clone(),
                };
                (id.clone(), value)
            })
            .collect();
        root.insert("threads".into(), Value::Object(threads));
        root.insert("tombstones".into(), Value::Object(self.tombstones.clone()));
        let mut out = serde_json::to_vec_pretty(&Value::Object(root)).expect("JSON");
        out.push(b'\n');
        out
    }

    /// Conversas válidas, por id.
    pub fn valid_threads(&self) -> impl Iterator<Item = (&String, &Thread)> {
        self.threads.iter().filter_map(|(id, entry)| match entry {
            Entry::Valid(thread) => Some((id, &**thread)),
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
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("fonte de aleatoriedade do sistema");
    hex(&bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Agora, em RFC 3339 UTC com segundos (`2026-12-02T15:04:05Z`).
pub fn now_rfc3339() -> String {
    let (y, mo, d, h, mi, s) = utc_now();
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// Agora em UTC: (ano, mês, dia, hora, minuto, segundo).
fn utc_now() -> (i64, u32, u32, u32, u32, u32) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Dias desde 1970-01-01 → data civil (algoritmo de Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        y,
        m,
        d,
        (rem / 3_600) as u32,
        (rem % 3_600 / 60) as u32,
        (rem % 60) as u32,
    )
}

/// Data RFC 3339 em UTC (`Z`), com fração de segundo opcional.
fn is_utc_date(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    let num = |r: std::ops::Range<usize>| s[r].parse::<u32>().unwrap_or(99);
    if b.len() < 20 || !b.ends_with(b"Z") {
        return false;
    }
    let shape = digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && b[10] == b'T'
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19);
    let fraction = match &b[19..b.len() - 1] {
        [] => true,
        [b'.', rest @ ..] => {
            !rest.is_empty() && rest.len() <= 9 && rest.iter().all(u8::is_ascii_digit)
        }
        _ => false,
    };
    shape
        && fraction
        && (1..=12).contains(&num(5..7))
        && (1..=31).contains(&num(8..10))
        && num(11..13) <= 23
        && num(14..16) <= 59
        && num(17..19) <= 60
}

/// Id de conversa ou de mensagem: 32 hex minúsculos.
pub fn is_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Nome de pessoa: 1–100 caracteres, sem caracteres de controle.
pub fn is_name(s: &str) -> bool {
    let n = s.chars().count();
    (1..=MAX_NAME_CHARS).contains(&n) && !s.chars().any(char::is_control)
}

fn string(map: &Map<String, Value>, key: &str) -> Result<String, String> {
    match map.get(key) {
        Some(Value::String(s)) => Ok(s.clone()),
        _ => Err(format!("`{key}` ausente ou não é texto")),
    }
}

fn optional(map: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match map.get(key) {
        None => Ok(None),
        Some(_) => string(map, key).map(Some),
    }
}

fn check(ok: bool, why: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(why.to_owned())
    }
}

const THREAD_FIELDS: [&str; 9] = [
    "file", "anchor", "quote", "status", "openedBy", "openedAt", "statusBy", "statusAt", "messages",
];
const MESSAGE_FIELDS: [&str; 6] = ["id", "author", "at", "body", "mentions", "deleted"];

impl Thread {
    fn from_value(raw: &Value) -> Result<Self, String> {
        let Value::Object(map) = raw else {
            return Err("conversa não é objeto".into());
        };
        let file = string(map, "file")?;
        check(is_relative_path(&file), "`file` fora do projeto")?;

        let Some(Value::Object(anchor_map)) = map.get("anchor") else {
            return Err("`anchor` ausente".into());
        };
        let anchor = Anchor {
            start: string(anchor_map, "start")?,
            end: string(anchor_map, "end")?,
        };
        check(check_anchor(&anchor).is_ok(), "`anchor` inválida")?;

        let quote = string(map, "quote")?;
        check(
            quote.chars().count() <= MAX_QUOTE_CHARS,
            "`quote` longa demais",
        )?;
        let status = match map.get("status").and_then(Value::as_str) {
            Some("open") => Status::Open,
            Some("resolved") => Status::Resolved,
            _ => return Err("`status` desconhecido".into()),
        };
        let opened_by = string(map, "openedBy")?;
        check(is_name(&opened_by), "`openedBy` inválido")?;
        let opened_at = string(map, "openedAt")?;
        check(is_utc_date(&opened_at), "`openedAt` inválido")?;
        let status_by = optional(map, "statusBy")?;
        check(
            status_by.as_deref().is_none_or(is_name),
            "`statusBy` inválido",
        )?;
        let status_at = optional(map, "statusAt")?;
        check(
            status_at.as_deref().is_none_or(is_utc_date),
            "`statusAt` inválido",
        )?;

        let Some(Value::Array(raw_messages)) = map.get("messages") else {
            return Err("`messages` ausente".into());
        };
        check(
            (1..=MAX_MESSAGES).contains(&raw_messages.len()),
            "número de mensagens fora do limite",
        )?;
        let messages = raw_messages
            .iter()
            .map(Message::from_value)
            .collect::<Result<Vec<_>, _>>()?;
        let mut ids: Vec<&str> = messages.iter().map(|m| m.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        check(ids.len() == messages.len(), "id de mensagem repetido")?;

        let mut extra = map.clone();
        for key in THREAD_FIELDS {
            extra.remove(key);
        }
        let mut anchor_extra = anchor_map.clone();
        anchor_extra.remove("start");
        anchor_extra.remove("end");
        Ok(Self {
            file,
            anchor,
            quote,
            status,
            opened_by,
            opened_at,
            status_by,
            status_at,
            messages,
            extra,
            anchor_extra,
        })
    }

    fn to_value(&self) -> Value {
        let mut map = self.extra.clone();
        let mut anchor = self.anchor_extra.clone();
        anchor.insert("start".into(), Value::from(self.anchor.start.clone()));
        anchor.insert("end".into(), Value::from(self.anchor.end.clone()));
        map.insert("file".into(), Value::from(self.file.clone()));
        map.insert("anchor".into(), Value::Object(anchor));
        map.insert("quote".into(), Value::from(self.quote.clone()));
        let status = match self.status {
            Status::Open => "open",
            Status::Resolved => "resolved",
        };
        map.insert("status".into(), Value::from(status));
        map.insert("openedBy".into(), Value::from(self.opened_by.clone()));
        map.insert("openedAt".into(), Value::from(self.opened_at.clone()));
        if let Some(by) = &self.status_by {
            map.insert("statusBy".into(), Value::from(by.clone()));
        }
        if let Some(at) = &self.status_at {
            map.insert("statusAt".into(), Value::from(at.clone()));
        }
        map.insert(
            "messages".into(),
            Value::Array(self.messages.iter().map(Message::to_value).collect()),
        );
        Value::Object(map)
    }
}

impl Message {
    fn from_value(raw: &Value) -> Result<Self, String> {
        let Value::Object(map) = raw else {
            return Err("mensagem não é objeto".into());
        };
        let id = string(map, "id")?;
        check(is_id(&id), "id de mensagem fora do padrão")?;
        let author = string(map, "author")?;
        check(is_name(&author), "`author` inválido")?;
        let at = string(map, "at")?;
        check(is_utc_date(&at), "`at` inválido")?;
        let body = string(map, "body")?;
        let Some(Value::Array(raw_mentions)) = map.get("mentions") else {
            return Err("`mentions` ausente".into());
        };
        check(raw_mentions.len() <= MAX_MENTIONS, "menções demais")?;
        let mentions = raw_mentions
            .iter()
            .map(|m| match m.as_str() {
                Some(name) if is_name(name) => Ok(name.to_owned()),
                _ => Err("menção inválida".to_owned()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let Some(Value::Bool(deleted)) = map.get("deleted") else {
            return Err("`deleted` ausente ou não é booleano".into());
        };
        if *deleted {
            check(
                body.is_empty() && mentions.is_empty(),
                "mensagem apagada com conteúdo",
            )?;
        } else {
            let n = body.trim().chars().count();
            check(
                (1..=MAX_BODY_CHARS).contains(&n),
                "corpo vazio ou longo demais",
            )?;
        }
        let mut extra = map.clone();
        for key in MESSAGE_FIELDS {
            extra.remove(key);
        }
        Ok(Self {
            id,
            author,
            at,
            body,
            mentions,
            deleted: *deleted,
            extra,
        })
    }

    fn to_value(&self) -> Value {
        let mut map = self.extra.clone();
        map.insert("id".into(), Value::from(self.id.clone()));
        map.insert("author".into(), Value::from(self.author.clone()));
        map.insert("at".into(), Value::from(self.at.clone()));
        map.insert("body".into(), Value::from(self.body.clone()));
        map.insert("mentions".into(), Value::from(self.mentions.clone()));
        map.insert("deleted".into(), Value::from(self.deleted));
        Value::Object(map)
    }
}

/// Lê `.prelo/review.json` de `root`. Nunca falha.
pub fn load(root: &Path) -> LoadedReview {
    let invalid = |reason| LoadedReview {
        file: ReviewFile::new(),
        state: ReviewState::Invalid {
            reason,
            backed_up: false,
        },
    };
    match read_limited(&root.join(REVIEW_PATH)) {
        Ok(None) => LoadedReview {
            file: ReviewFile::new(),
            state: ReviewState::Missing,
        },
        Ok(Some(bytes)) => match ReviewFile::parse(&bytes) {
            Ok(file) if file.schema > SCHEMA => LoadedReview {
                file,
                state: ReviewState::Newer,
            },
            Ok(file) => LoadedReview {
                file,
                state: ReviewState::Valid,
            },
            Err(reason) => invalid(reason),
        },
        Err(reason) => invalid(reason),
    }
}

/// Lê no máximo [`MAX_REVIEW_BYTES`] + 1 bytes; não segue link simbólico nem abre o que não for
/// arquivo comum. `Ok(None)` se não existe.
fn read_limited(path: &Path) -> Result<Option<Vec<u8>>, InvalidReason> {
    use std::io::Read;

    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(InvalidReason::Io(e.to_string())),
    };
    if !meta.file_type().is_file() {
        return Err(InvalidReason::NotAFile);
    }
    if meta.len() > MAX_REVIEW_BYTES {
        return Err(InvalidReason::TooLarge);
    }
    let file = std::fs::File::open(path).map_err(|e| InvalidReason::Io(e.to_string()))?;
    let mut bytes = Vec::new();
    file.take(MAX_REVIEW_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| InvalidReason::Io(e.to_string()))?;
    Ok(Some(bytes))
}

/// Grava de forma atômica. Com o arquivo inválido, copia o original antes (FR-031).
pub fn save(root: &Path, loaded: &mut LoadedReview) -> Result<(), SaveError> {
    let path = root.join(REVIEW_PATH);
    match loaded.state {
        ReviewState::Newer => return Err(SaveError::ReadOnly),
        ReviewState::Invalid {
            backed_up: false, ..
        } => backup_invalid(&path)?,
        _ => {}
    }
    write_atomic_with(&path, &loaded.file.to_json(), || Ok(()))?;
    loaded.state = ReviewState::Valid;
    Ok(())
}

/// Copia o arquivo inválido para `review.json.invalid-<AAAAMMDDThhmmssZ>` (FR-031). Se ele
/// sumiu ou é um link/pasta, não há o que copiar: link e pasta não são seguidos nem apagados
/// pela cópia, e o rename da gravação troca só a entrada do diretório.
fn backup_invalid(path: &Path) -> std::io::Result<()> {
    let is_file = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file());
    if !is_file {
        return Ok(());
    }
    let (y, mo, d, h, mi, s) = utc_now();
    let name = format!("review.json.invalid-{y:04}{mo:02}{d:02}T{h:02}{mi:02}{s:02}Z");
    let target = path.with_file_name(name);
    let bytes = std::fs::read(path)?;
    write_atomic_with(&target, &bytes, || Ok(()))
}

/// Gravação atômica com um gancho antes do rename (testes de interrupção, T011).
fn write_atomic_with(
    path: &Path,
    bytes: &[u8],
    before_rename: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::io::Write;

    let dir = path.parent().expect("caminho com pasta");
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    before_rename()?;
    tmp.persist(path).map_err(|e| e.error)?;
    // O rename só é durável depois do fsync da pasta (Unix; no Windows não se abre pasta).
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
    Ok(())
}

impl From<std::io::Error> for SaveError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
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
        let parsed = ReviewFile::parse(&file_with(thread())).unwrap();
        let entry = parsed.threads[ID].clone();
        loaded.file.threads.insert(ID.into(), entry);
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
