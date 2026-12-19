//! Revisão por comentários ancorados (specs/004-comentarios). Nada desta pasta grava dentro de
//! um `.typ` (Princípio I): as conversas ficam em `.prelo/review.json` e o estado CRDT que
//! sustenta as âncoras em `.prelo/crdt/<id>.yjs`.

pub mod crdt;
pub mod file;
pub mod identity;
pub mod outline;
pub mod pdf;
pub mod reconcile;

use serde::Serialize;
use serde_json::Value;

/// Aviso entregue à interface (contracts/ipc.md, `Warning`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Warning {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
}

/// Trecho resolvido de uma conversa aberta no arquivo do editor.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RangeView {
    pub path: String,
    pub thread_id: String,
    pub from: u32,
    pub to: u32,
}

/// Evento `ReviewUpdate` (contracts/ipc.md).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReviewUpdate {
    /// `loaded`, `changed` ou `anchors_moved`.
    pub reason: String,
    pub open: usize,
    pub resolved: usize,
    pub ranges: Vec<RangeView>,
    pub warnings: Vec<Warning>,
}

// ---- Estado de revisão do projeto aberto (T017) ---------------------------------------------

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use crate::fs::save::Change;
use crate::fs::scope::{Refusal, Scope, MAX_FILE_BYTES};
use crdt::{state_id, CrdtDoc, MAX_STATE_BYTES};
use file::{Entry, LoadedReview, ReviewState, Status};

/// Pasta dos estados CRDT.
pub const CRDT_DIR: &str = ".prelo/crdt";

/// Documento CRDT de um `.typ` aberto.
struct DocState {
    doc: CrdtDoc,
    /// Mudou desde a última gravação do estado.
    dirty: bool,
    /// Estado lido era inválido: copiar o original antes de regravar.
    backup_pending: bool,
    warning: Option<Warning>,
}

/// Revisão do projeto aberto: `review.json` lido, documentos CRDT dos `.typ` abertos e o
/// arquivo ativo no editor (o das `ranges` do evento).
pub struct ProjectReview {
    root: PathBuf,
    loaded: LoadedReview,
    warnings: Vec<Warning>,
    docs: HashMap<String, DocState>,
    active: Option<String>,
    /// Teto do `.prelo/crdt/<id>.yjs` gravado: o mesmo da leitura, para o app nunca gravar um
    /// estado que ele mesmo recusaria ao abrir (T062). Menor só nos testes.
    state_limit: usize,
}

/// A partir desta fração do limite, o estado gravado ganha o aviso `crdt_state_large`.
const STATE_WARN_PERCENT: usize = 80;

fn warning(code: &str, message: String, detail: Option<Value>) -> Warning {
    Warning {
        code: code.to_owned(),
        message,
        detail,
    }
}

/// Erro de gravação do estado CRDT como código do contrato: acima do limite,
/// `state_too_large`; o resto, `write_failed`.
fn save_error(relative: &str) -> impl Fn(std::io::Error) -> &'static str + '_ {
    move |e| {
        eprintln!("prelo: estado das âncoras de {relative} não gravado: {e}");
        if e.kind() == std::io::ErrorKind::FileTooLarge {
            "state_too_large"
        } else {
            "write_failed"
        }
    }
}

/// `.prelo` é pasta de verdade (não link): senão nada de revisão é lido nem gravado nela.
fn prelo_dir_ok(root: &Path) -> bool {
    match std::fs::symlink_metadata(root.join(".prelo")) {
        Ok(meta) => meta.file_type().is_dir(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Lê um arquivo comum de até `limit` bytes sem seguir link. `Ok(None)` se não existe.
fn read_regular(path: &Path, limit: usize) -> Result<Option<Vec<u8>>, ()> {
    use std::io::Read;
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(()),
    };
    if !meta.file_type().is_file() {
        return Err(());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| ())?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    Ok(Some(bytes))
}

impl ProjectReview {
    /// Lê `.prelo/review.json` e confere o escopo do `file` de cada conversa (FR-033).
    pub fn load(scope: &Scope) -> Self {
        let root = scope.root().to_owned();
        let mut loaded = if prelo_dir_ok(&root) {
            file::load(&root)
        } else {
            LoadedReview {
                file: file::ReviewFile::new(),
                state: ReviewState::Invalid {
                    reason: file::InvalidReason::NotAFile,
                    backed_up: true,
                },
            }
        };
        for entry in loaded.file.threads.values_mut() {
            let Entry::Valid(thread) = entry else {
                continue;
            };
            // Arquivo apagado continua valendo (a conversa fica sem trecho); fora da raiz,
            // por link ou especial, não.
            if let Err(Refusal::OutsideProject { .. } | Refusal::SpecialFile { .. }) =
                scope.resolve(&thread.file)
            {
                *entry = Entry::Invalid {
                    raw: thread.to_value(),
                    why: "`file` fora do projeto".into(),
                };
            }
        }

        let mut warnings = Vec::new();
        match &loaded.state {
            ReviewState::Invalid { .. } => warnings.push(warning(
                "review_json_invalid",
                "Os comentários não puderam ser lidos (.prelo/review.json inválido). O arquivo \
                 não será sobrescrito sem uma cópia."
                    .into(),
                None,
            )),
            ReviewState::Newer => warnings.push(warning(
                "review_json_newer",
                "Os comentários foram gravados por uma versão mais nova do Prelo e estão só \
                 para leitura."
                    .into(),
                None,
            )),
            ReviewState::Missing | ReviewState::Valid => {}
        }
        let skipped = loaded.file.skipped();
        if skipped > 0 {
            warnings.push(warning(
                "review_threads_skipped",
                format!("{skipped} conversa(s) com dados inválidos foram ignoradas."),
                Some(serde_json::json!({ "count": skipped })),
            ));
        }
        Self {
            root,
            loaded,
            warnings,
            docs: HashMap::new(),
            active: None,
            state_limit: MAX_STATE_BYTES,
        }
    }

    /// O `.typ` existe na raiz como arquivo regular (link não conta, nem é seguido).
    fn file_exists(&self, relative: &str) -> bool {
        std::fs::symlink_metadata(self.root.join(relative)).is_ok_and(|m| m.file_type().is_file())
    }

    fn state_path(&self, relative: &str) -> PathBuf {
        self.root
            .join(CRDT_DIR)
            .join(format!("{}.yjs", state_id(relative)))
    }

    /// `.typ` aberto no editor com o texto `text`: carrega (ou cria) o documento CRDT e o
    /// concilia com o texto. Passa a ser o arquivo ativo. Nada é gravado aqui.
    pub fn open_doc(&mut self, relative: &str, text: &str) {
        if !relative.ends_with(".typ") {
            return;
        }
        self.active = Some(relative.to_owned());
        if self.docs.contains_key(relative) {
            return;
        }
        let read = if prelo_dir_ok(&self.root) {
            read_regular(&self.state_path(relative), MAX_STATE_BYTES)
        } else {
            Err(())
        };
        let decoded = match read {
            Ok(None) => Ok(None),
            Ok(Some(bytes)) => CrdtDoc::decode_state(relative, &bytes)
                .map(Some)
                .map_err(|_| ()),
            Err(()) => Err(()),
        };
        let state = match decoded {
            Ok(Some(mut doc)) => {
                let dirty =
                    reconcile::reconcile(&mut doc, text) != reconcile::Granularity::Unchanged;
                DocState {
                    doc,
                    dirty,
                    backup_pending: false,
                    warning: None,
                }
            }
            Ok(None) => DocState {
                doc: CrdtDoc::from_text(text),
                dirty: false,
                backup_pending: false,
                warning: None,
            },
            Err(()) => DocState {
                doc: CrdtDoc::from_text(text),
                dirty: false,
                backup_pending: true,
                warning: Some(warning(
                    "crdt_state_invalid",
                    format!(
                        "O estado das âncoras de {relative} estava inválido; os comentários \
                         desse arquivo ficaram sem trecho."
                    ),
                    Some(serde_json::json!({ "path": relative })),
                )),
            },
        };
        self.docs.insert(relative.to_owned(), state);
    }

    /// Mesmos deltas de `edit_file`, já validados no texto do arquivo.
    pub fn edit(&mut self, relative: &str, changes: &[Change]) {
        if let Some(state) = self.docs.get_mut(relative) {
            if state.doc.apply(changes).is_ok() {
                state.dirty = true;
            }
        }
    }

    /// O texto do arquivo foi trocado pelo do disco (mudança externa aceita): concilia.
    pub fn disk_replaced(&mut self, relative: &str, text: &str) {
        if let Some(state) = self.docs.get_mut(relative) {
            if reconcile::reconcile(&mut state.doc, text) != reconcile::Granularity::Unchanged {
                state.dirty = true;
            }
        }
    }

    /// Grava o estado CRDT de `relative` se mudou (com a cópia do inválido antes, se for o
    /// caso). Recusa gravar se `.prelo` ou `.prelo/crdt` não é pasta de verdade.
    pub fn save_doc(&mut self, relative: &str) -> std::io::Result<()> {
        let path = self.state_path(relative);
        let Some(state) = self.docs.get_mut(relative) else {
            return Ok(());
        };
        if !state.dirty {
            return Ok(());
        }
        let crdt_ok = match std::fs::symlink_metadata(self.root.join(CRDT_DIR)) {
            Ok(meta) => meta.file_type().is_dir(),
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        };
        if !prelo_dir_ok(&self.root) || !crdt_ok {
            return Err(std::io::Error::other(".prelo/crdt não é uma pasta"));
        }
        if state.backup_pending {
            file::backup_invalid(&path)?;
            state.backup_pending = false;
        }
        let encoded = state.doc.encode_state(relative);
        let size_warning = |code: &str, message: String| {
            Some(warning(
                code,
                message,
                Some(serde_json::json!({ "path": relative, "bytes": encoded.len() })),
            ))
        };
        let mib = |n: usize| n.div_ceil(1024 * 1024);
        if encoded.len() > self.state_limit {
            // Gravar daria um arquivo que a próxima abertura recusaria: fica o anterior, que a
            // conciliação com o texto atualiza ao abrir, e comentário novo é recusado.
            state.warning = size_warning(
                "crdt_state_too_large",
                format!(
                    "O histórico das âncoras de {relative} chegou ao limite de {} MiB. Os \
                     comentários existentes continuam, mas comentários novos nesse arquivo não \
                     podem ser criados.",
                    mib(self.state_limit)
                ),
            );
            return Err(std::io::Error::new(
                std::io::ErrorKind::FileTooLarge,
                "estado das âncoras acima do limite",
            ));
        }
        file::write_atomic(&path, &encoded)?;
        state.dirty = false;
        let near = encoded.len() * 100 > self.state_limit * STATE_WARN_PERCENT;
        let size_codes = ["crdt_state_large", "crdt_state_too_large"];
        if near {
            state.warning = size_warning(
                "crdt_state_large",
                format!(
                    "O histórico das âncoras de {relative} ocupa {} MiB de {} MiB. Perto do \
                     limite, comentários novos nesse arquivo deixam de ser aceitos.",
                    mib(encoded.len()),
                    mib(self.state_limit)
                ),
            );
        } else if state
            .warning
            .as_ref()
            .is_some_and(|w| size_codes.contains(&w.code.as_str()))
        {
            state.warning = None;
        }
        Ok(())
    }

    /// Caminhos com documento CRDT carregado.
    pub fn doc_paths(&self) -> Vec<String> {
        self.docs.keys().cloned().collect()
    }

    /// O arquivo tem conversa aberta (vale recalcular as faixas depois de uma edição).
    pub fn has_open_threads_in(&self, relative: &str) -> bool {
        self.loaded
            .file
            .valid_threads()
            .any(|(_, t)| t.status == Status::Open && t.file == relative)
    }

    pub fn active(&self) -> Option<&str> {
        self.active.as_deref()
    }

    /// Faixas das conversas abertas e não destacadas do arquivo ativo.
    fn ranges(&self) -> Vec<RangeView> {
        let Some(active) = &self.active else {
            return Vec::new();
        };
        let Some(state) = self.docs.get(active) else {
            return Vec::new();
        };
        self.loaded
            .file
            .valid_threads()
            .filter(|(_, t)| t.status == Status::Open && &t.file == active)
            .filter_map(|(id, t)| {
                let (from, to) = state.doc.resolve(&t.anchor).ok()??;
                Some(RangeView {
                    path: active.clone(),
                    thread_id: id.clone(),
                    from,
                    to,
                })
            })
            .collect()
    }

    /// Início (arquivo e linha) de cada conversa aberta e não destacada, para a contagem do
    /// outline (US4, R10). Arquivo aberto no editor usa o documento carregado; os outros, o
    /// estado de `.prelo/crdt` conciliado com o texto do disco numa cópia que não é gravada.
    pub fn open_starts(&self) -> Vec<outline::ThreadStart> {
        let mut starts = Vec::new();
        self.each_open_start(|_, path, text, from| {
            starts.push(outline::ThreadStart {
                path: path.to_owned(),
                line: outline::line_of(text, from),
            });
        });
        starts
    }

    /// Início (UTF-16) de cada conversa aberta e não destacada, por id, inclusive nos arquivos
    /// que não estão abertos no editor (PDF com comentários, FR-028).
    pub fn open_offsets(&self) -> HashMap<String, u32> {
        let mut offsets = HashMap::new();
        self.each_open_start(|id, _, _, from| {
            offsets.insert(id.to_owned(), from);
        });
        offsets
    }

    /// Chama `f(id, arquivo, texto, início)` para cada conversa aberta cujo trecho existe.
    /// Arquivo aberto no editor usa o documento carregado; os outros, o estado de
    /// `.prelo/crdt` conciliado com o texto do disco numa cópia que não é gravada.
    fn each_open_start(&self, mut f: impl FnMut(&str, &str, &str, u32)) {
        let mut by_file: HashMap<&str, Vec<(&str, &crdt::Anchor)>> = HashMap::new();
        for (id, t) in self.loaded.file.valid_threads() {
            if t.status == Status::Open {
                by_file
                    .entry(t.file.as_str())
                    .or_default()
                    .push((id.as_str(), &t.anchor));
            }
        }
        for (path, anchors) in by_file {
            let from_disk;
            let doc = match self.docs.get(path) {
                Some(state) => &state.doc,
                None => match self.doc_from_disk(path) {
                    Some(doc) => {
                        from_disk = doc;
                        &from_disk
                    }
                    None => continue,
                },
            };
            let text = doc.text();
            for (id, anchor) in anchors {
                if let Ok(Some((from, _))) = doc.resolve(anchor) {
                    f(id, path, &text, from);
                }
            }
        }
    }

    /// Documento CRDT de um `.typ` fora do editor, conciliado com o texto atual do disco. Sem
    /// estado válido ou sem o arquivo, `None` (as conversas dele não contam no outline).
    fn doc_from_disk(&self, relative: &str) -> Option<CrdtDoc> {
        if !prelo_dir_ok(&self.root) {
            return None;
        }
        let bytes = read_regular(&self.state_path(relative), MAX_STATE_BYTES).ok()??;
        let mut doc = CrdtDoc::decode_state(relative, &bytes).ok()?;
        let limit = usize::try_from(MAX_FILE_BYTES).unwrap_or(usize::MAX);
        let text = read_regular(&self.root.join(relative), limit).ok()??;
        if text.len() > limit {
            return None;
        }
        reconcile::reconcile(&mut doc, &String::from_utf8(text).ok()?);
        Some(doc)
    }

    /// Evento com o estado atual.
    pub fn update(&self, reason: &str) -> ReviewUpdate {
        let (mut open, mut resolved) = (0, 0);
        for (_, thread) in self.loaded.file.valid_threads() {
            match thread.status {
                Status::Open => open += 1,
                Status::Resolved => resolved += 1,
            }
        }
        let mut warnings = self.warnings.clone();
        let mut doc_warnings: Vec<&Warning> = self
            .docs
            .values()
            .filter_map(|d| d.warning.as_ref())
            .collect();
        doc_warnings.sort_by(|a, b| a.message.cmp(&b.message));
        warnings.extend(doc_warnings.into_iter().cloned());
        ReviewUpdate {
            reason: reason.to_owned(),
            open,
            resolved,
            ranges: self.ranges(),
            warnings,
        }
    }
}

// ---- Conversas: visão para a interface e comandos da US1 (T027) ----------------------------

/// Permissões calculadas pelo núcleo para a pessoa local.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Can {
    pub delete: bool,
}

/// Mensagem como a interface recebe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MessageView {
    pub id: String,
    pub author: String,
    pub at: String,
    pub body: String,
    pub mentions: Vec<String>,
    pub deleted: bool,
    pub can: Can,
}

/// Trecho resolvido (UTF-16 no texto atual).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Span {
    pub from: u32,
    pub to: u32,
}

/// Conversa como a interface recebe (contracts/ipc.md, `Thread`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadView {
    pub id: String,
    pub path: String,
    pub quote: String,
    pub status: &'static str,
    pub detached: bool,
    pub range: Option<Span>,
    pub opened_by: String,
    pub opened_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_at: Option<String>,
    pub messages: Vec<MessageView>,
    pub can: Can,
}

/// Quem age: nome local (das preferências, nunca da interface) e dono do projeto.
#[derive(Debug, Clone, Copy)]
pub struct Actor<'a> {
    pub name: Option<&'a str>,
    pub owner: Option<&'a str>,
}

/// Corpo aparado e dentro do limite (FR-021).
fn check_body(body: &str) -> Result<String, &'static str> {
    let body = body.trim();
    match body.chars().count() {
        0 => Err("body_empty"),
        n if n > file::MAX_BODY_CHARS => Err("body_too_long"),
        _ => Ok(body.to_owned()),
    }
}

/// Texto UTF-16 `[from, to)` de `text`.
fn slice_utf16(text: &str, from: u32, to: u32) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&units[from as usize..to as usize])
}

impl ProjectReview {
    fn writable(&self) -> Result<(), &'static str> {
        match self.loaded.state {
            ReviewState::Newer => Err("review_read_only"),
            _ => Ok(()),
        }
    }

    /// Menções `@{nome}` do corpo que são nomes conhecidos, na ordem, sem repetição (FR-004,
    /// research R7). Nome desconhecido fica só como texto.
    fn mentions(&self, body: &str, actor: Actor<'_>) -> Vec<String> {
        let known = self.known_names(actor);
        let mut found: Vec<String> = Vec::new();
        let mut rest = body;
        while let Some(start) = rest.find("@{") {
            rest = &rest[start + 2..];
            let Some(end) = rest.find('}') else { break };
            let name = &rest[..end];
            if known.iter().any(|k| k == name) && !found.iter().any(|f| f == name) {
                found.push(name.to_owned());
                if found.len() == file::MAX_MENTIONS {
                    break;
                }
            }
            rest = &rest[end + 1..];
        }
        found
    }

    fn new_message(&self, actor: Actor<'_>, author: &str, body: String) -> file::Message {
        file::Message {
            id: file::new_id(),
            author: author.to_owned(),
            at: file::now_rfc3339(),
            mentions: self.mentions(&body, actor),
            body,
            deleted: false,
            extra: serde_json::Map::new(),
        }
    }

    /// Grava `review.json`; em falha devolve `write_failed` (o chamador desfaz a mudança).
    /// `.prelo` é conferido de novo antes de gravar: pode ter virado link depois da abertura.
    fn persist(&mut self) -> Result<(), &'static str> {
        if !prelo_dir_ok(&self.root) {
            eprintln!("prelo: review.json não gravado: .prelo não é uma pasta comum");
            return Err("write_failed");
        }
        file::save(&self.root, &mut self.loaded).map_err(|e| match e {
            file::SaveError::ReadOnly => "review_read_only",
            file::SaveError::Io(e) => {
                eprintln!("prelo: review.json não gravado: {e}");
                "write_failed"
            }
        })
    }

    fn valid_thread(&self, id: &str) -> Option<&file::Thread> {
        match self.loaded.file.threads.get(id)? {
            Entry::Valid(thread) => Some(thread),
            Entry::Invalid { .. } => None,
        }
    }

    /// Visão de uma conversa para a pessoa `actor`. Trecho só é resolvido com o arquivo aberto;
    /// fechado, `range` é `None` sem `detached`.
    fn view(&self, id: &str, thread: &file::Thread, actor: Actor<'_>) -> ThreadView {
        let resolved = self
            .docs
            .get(&thread.file)
            .map(|state| state.doc.resolve(&thread.anchor).ok().flatten());
        let (range, detached) = match resolved {
            Some(Some((from, to))) => (Some(Span { from, to }), false),
            Some(None) => (None, true),
            // Fora do editor: se o `.typ` não existe mais (excluído ou renomeado), o trecho
            // também não; a conversa vira "trecho removido" e pode ser reancorada (FR-009).
            None => (None, !self.file_exists(&thread.file)),
        };
        let me = actor.name;
        let can_delete_thread =
            me.is_some() && (me == Some(thread.opened_by.as_str()) || me == actor.owner);
        ThreadView {
            id: id.to_owned(),
            path: thread.file.clone(),
            quote: thread.quote.clone(),
            status: match thread.status {
                Status::Open => "open",
                Status::Resolved => "resolved",
            },
            detached,
            range,
            opened_by: thread.opened_by.clone(),
            opened_at: thread.opened_at.clone(),
            status_by: thread.status_by.clone(),
            status_at: thread.status_at.clone(),
            messages: thread
                .messages
                .iter()
                .map(|m| MessageView {
                    id: m.id.clone(),
                    author: m.author.clone(),
                    at: m.at.clone(),
                    body: m.body.clone(),
                    mentions: m.mentions.clone(),
                    deleted: m.deleted,
                    can: Can {
                        delete: !m.deleted && me == Some(m.author.as_str()),
                    },
                })
                .collect(),
            can: Can {
                delete: can_delete_thread,
            },
        }
    }

    fn view_of(&self, id: &str, actor: Actor<'_>) -> Option<ThreadView> {
        self.valid_thread(id).map(|t| self.view(id, t, actor))
    }

    /// `create_thread` para `relative` (já validado no escopo pelo chamador; o `.typ` precisa
    /// estar aberto no editor). O estado CRDT com a âncora nova e o `review.json` são gravados
    /// antes de responder (FR-023, research R3).
    pub fn create_thread(
        &mut self,
        actor: Actor<'_>,
        relative: &str,
        from: u32,
        to: u32,
        body: &str,
    ) -> Result<ThreadView, &'static str> {
        let author = actor.name.ok_or("no_display_name")?;
        self.writable()?;
        if from == to {
            return Err("empty_selection");
        }
        let state = self.docs.get_mut(relative).ok_or("bad_range")?;
        let anchor = state.doc.anchor(from, to)?;
        let body = check_body(body)?;
        let quote: String = slice_utf16(&state.doc.text(), from, to)
            .chars()
            .take(file::MAX_QUOTE_CHARS)
            .collect();
        state.dirty = true;
        self.save_doc(relative).map_err(save_error(relative))?;

        let message = self.new_message(actor, author, body);
        let id = file::new_id();
        let thread = file::Thread {
            file: relative.to_owned(),
            anchor,
            quote,
            status: Status::Open,
            opened_by: author.to_owned(),
            opened_at: message.at.clone(),
            status_by: None,
            status_at: None,
            messages: vec![message],
            extra: serde_json::Map::new(),
            anchor_extra: serde_json::Map::new(),
        };
        self.loaded
            .file
            .threads
            .insert(id.clone(), Entry::Valid(Box::new(thread)));
        if let Err(e) = self.persist() {
            self.loaded.file.threads.remove(&id);
            return Err(e);
        }
        Ok(self.view_of(&id, actor).expect("conversa recém-criada"))
    }

    /// `reply`: responder não muda o estado da conversa (FR-003).
    pub fn reply(
        &mut self,
        actor: Actor<'_>,
        thread_id: &str,
        body: &str,
    ) -> Result<ThreadView, &'static str> {
        let author = actor.name.ok_or("no_display_name")?;
        self.writable()?;
        self.valid_thread(thread_id).ok_or("not_found")?;
        let body = check_body(body)?;
        let message = self.new_message(actor, author, body);
        let Some(Entry::Valid(thread)) = self.loaded.file.threads.get_mut(thread_id) else {
            return Err("not_found");
        };
        if thread.messages.len() >= file::MAX_MESSAGES {
            return Err("too_many_messages");
        }
        thread.messages.push(message);
        if let Err(e) = self.persist() {
            if let Some(Entry::Valid(thread)) = self.loaded.file.threads.get_mut(thread_id) {
                thread.messages.pop();
            }
            return Err(e);
        }
        Ok(self.view_of(thread_id, actor).expect("conversa existe"))
    }

    /// `set_thread_status`: resolver ou reabrir, com quem e quando (FR-015).
    /// Mesmo estado: nada muda nem é gravado. Responder não passa por aqui (FR-003).
    pub fn set_thread_status(
        &mut self,
        actor: Actor<'_>,
        thread_id: &str,
        status: Status,
    ) -> Result<ThreadView, &'static str> {
        let author = actor.name.ok_or("no_display_name")?;
        self.writable()?;
        let Some(Entry::Valid(thread)) = self.loaded.file.threads.get_mut(thread_id) else {
            return Err("not_found");
        };
        if thread.status != status {
            let before = (
                thread.status,
                thread.status_by.clone(),
                thread.status_at.clone(),
            );
            thread.status = status;
            thread.status_by = Some(author.to_owned());
            thread.status_at = Some(file::now_rfc3339());
            if let Err(e) = self.persist() {
                if let Some(Entry::Valid(thread)) = self.loaded.file.threads.get_mut(thread_id) {
                    (thread.status, thread.status_by, thread.status_at) = before;
                }
                return Err(e);
            }
        }
        Ok(self.view_of(thread_id, actor).expect("conversa existe"))
    }

    /// Grava; em falha devolve `write_failed` e põe conversas e lápides como estavam.
    fn persist_or_restore(
        &mut self,
        threads: std::collections::BTreeMap<String, Entry>,
        tombstones: serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), &'static str> {
        self.persist().inspect_err(|_| {
            self.loaded.file.threads = threads;
            self.loaded.file.tombstones = tombstones;
        })
    }

    /// Lápide `{ by, at }` para cada id excluído (data-model.md, emenda da 005). Acima de
    /// `MAX_TOMBSTONES` saem as mais antigas, para o arquivo continuar legível.
    fn bury(&mut self, ids: &[String], by: &str) {
        let at = file::now_rfc3339();
        let tombstones = &mut self.loaded.file.tombstones;
        for id in ids {
            tombstones.insert(id.clone(), serde_json::json!({ "by": by, "at": at }));
        }
        if tombstones.len() > file::MAX_TOMBSTONES {
            let mut by_age: Vec<(String, String)> = tombstones
                .iter()
                .map(|(id, t)| (t["at"].as_str().unwrap_or_default().to_owned(), id.clone()))
                .collect();
            by_age.sort();
            let excess = tombstones.len() - file::MAX_TOMBSTONES;
            for (_, id) in by_age.into_iter().take(excess) {
                tombstones.remove(&id);
            }
        }
    }

    /// `delete_message`: só o autor; a mensagem fica como "apagada", sem texto (FR-017).
    pub fn delete_message(
        &mut self,
        actor: Actor<'_>,
        thread_id: &str,
        message_id: &str,
    ) -> Result<ThreadView, &'static str> {
        self.writable()?;
        let Some(Entry::Valid(thread)) = self.loaded.file.threads.get_mut(thread_id) else {
            return Err("not_found");
        };
        let message = thread
            .messages
            .iter_mut()
            .find(|m| m.id == message_id)
            .ok_or("not_found")?;
        if actor.name != Some(message.author.as_str()) {
            return Err("forbidden");
        }
        if !message.deleted {
            let before = (message.body.clone(), message.mentions.clone());
            message.deleted = true;
            message.body.clear();
            message.mentions.clear();
            if let Err(e) = self.persist() {
                if let Some(Entry::Valid(thread)) = self.loaded.file.threads.get_mut(thread_id) {
                    if let Some(m) = thread.messages.iter_mut().find(|m| m.id == message_id) {
                        m.deleted = false;
                        (m.body, m.mentions) = before;
                    }
                }
                return Err(e);
            }
        }
        Ok(self.view_of(thread_id, actor).expect("conversa existe"))
    }

    /// `delete_thread`: quem abriu ou o dono, só com `confirm` (FR-018, Princípio V).
    pub fn delete_thread(
        &mut self,
        actor: Actor<'_>,
        thread_id: &str,
        confirm: bool,
    ) -> Result<(), &'static str> {
        self.writable()?;
        if !confirm {
            return Err("confirmation_required");
        }
        let thread = self.valid_thread(thread_id).ok_or("not_found")?;
        let me = actor.name.ok_or("forbidden")?;
        if thread.opened_by != me && actor.owner != Some(me) {
            return Err("forbidden");
        }
        let snapshot = (
            self.loaded.file.threads.clone(),
            self.loaded.file.tombstones.clone(),
        );
        self.loaded.file.threads.remove(thread_id);
        self.bury(&[thread_id.to_owned()], me);
        self.persist_or_restore(snapshot.0, snapshot.1)
    }

    /// `delete_resolved`: só o dono, só com `confirm`; abertas ficam (FR-019).
    pub fn delete_resolved(
        &mut self,
        actor: Actor<'_>,
        confirm: bool,
    ) -> Result<usize, &'static str> {
        self.writable()?;
        if !confirm {
            return Err("confirmation_required");
        }
        let me = actor.name.ok_or("forbidden")?;
        if actor.owner != Some(me) {
            return Err("forbidden");
        }
        let ids: Vec<String> = self
            .loaded
            .file
            .valid_threads()
            .filter(|(_, t)| t.status == Status::Resolved)
            .map(|(id, _)| id.to_owned())
            .collect();
        if ids.is_empty() {
            return Ok(0);
        }
        let snapshot = (
            self.loaded.file.threads.clone(),
            self.loaded.file.tombstones.clone(),
        );
        for id in &ids {
            self.loaded.file.threads.remove(id);
        }
        self.bury(&ids, me);
        self.persist_or_restore(snapshot.0, snapshot.1)?;
        Ok(ids.len())
    }

    /// `reanchor_thread`: âncora nova num trecho do `.typ` aberto; o trecho citado passa a ser
    /// o novo e a conversa deixa de estar "trecho removido" (FR-009). O estado CRDT é gravado
    /// antes do `review.json`, como em `create_thread`.
    pub fn reanchor_thread(
        &mut self,
        actor: Actor<'_>,
        thread_id: &str,
        relative: &str,
        from: u32,
        to: u32,
    ) -> Result<ThreadView, &'static str> {
        actor.name.ok_or("no_display_name")?;
        self.writable()?;
        self.valid_thread(thread_id).ok_or("not_found")?;
        if from == to {
            return Err("empty_selection");
        }
        let state = self.docs.get_mut(relative).ok_or("bad_range")?;
        let anchor = state.doc.anchor(from, to)?;
        let quote: String = slice_utf16(&state.doc.text(), from, to)
            .chars()
            .take(file::MAX_QUOTE_CHARS)
            .collect();
        state.dirty = true;
        self.save_doc(relative).map_err(save_error(relative))?;
        let Some(Entry::Valid(thread)) = self.loaded.file.threads.get_mut(thread_id) else {
            return Err("not_found");
        };
        let before = (
            thread.file.clone(),
            thread.anchor.clone(),
            thread.quote.clone(),
            std::mem::take(&mut thread.anchor_extra),
        );
        thread.file = relative.to_owned();
        thread.anchor = anchor;
        thread.quote = quote;
        if let Err(e) = self.persist() {
            if let Some(Entry::Valid(thread)) = self.loaded.file.threads.get_mut(thread_id) {
                (
                    thread.file,
                    thread.anchor,
                    thread.quote,
                    thread.anchor_extra,
                ) = before;
            }
            return Err(e);
        }
        Ok(self.view_of(thread_id, actor).expect("conversa existe"))
    }

    /// `list_threads`: abertas em ordem do documento; resolvidas da mais recente para a mais
    /// antiga.
    pub fn list_threads(&self, actor: Actor<'_>, status: Status) -> Vec<ThreadView> {
        let mut views: Vec<ThreadView> = self
            .loaded
            .file
            .valid_threads()
            .filter(|(_, t)| t.status == status)
            .map(|(id, t)| self.view(id, t, actor))
            .collect();
        match status {
            Status::Open => views.sort_by(|a, b| {
                let key = |v: &ThreadView| {
                    (
                        v.path.clone(),
                        v.range.map_or(u32::MAX, |r| r.from),
                        v.opened_at.clone(),
                    )
                };
                key(a).cmp(&key(b))
            }),
            Status::Resolved => views.sort_by(|a, b| {
                let key = |v: &ThreadView| v.status_at.clone().unwrap_or(v.opened_at.clone());
                key(b).cmp(&key(a))
            }),
        }
        views
    }

    /// Autores em `review.json` ∪ dono ∪ nome local, sem repetição, em ordem alfabética.
    pub fn known_names(&self, actor: Actor<'_>) -> Vec<String> {
        let mut names = std::collections::BTreeSet::new();
        for (_, thread) in self.loaded.file.valid_threads() {
            names.insert(thread.opened_by.clone());
            names.extend(thread.messages.iter().map(|m| m.author.clone()));
        }
        names.extend(actor.owner.map(str::to_owned));
        names.extend(actor.name.map(str::to_owned));
        names.into_iter().collect()
    }
}

/// Quem recebe um `ReviewUpdate`.
pub type ReviewSink = Arc<dyn Fn(&ReviewUpdate) + Send + Sync>;

/// Assinantes do evento e o `anchors_moved` pendente, emitido no máximo uma vez por
/// compilação ([`ReviewHub::flush_moved`], chamado pela bomba de compilações).
#[derive(Default)]
pub struct ReviewHub {
    sinks: RwLock<Vec<ReviewSink>>,
    pending_moved: Mutex<Option<ReviewUpdate>>,
}

impl ReviewHub {
    /// Troca o assinante (uma webview recarregada assina de novo; como a prévia).
    pub fn subscribe(&self, sink: ReviewSink) {
        *self.sinks.write().unwrap_or_else(PoisonError::into_inner) = vec![sink];
    }

    pub fn emit(&self, update: &ReviewUpdate) {
        let sinks = self
            .sinks
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        for sink in sinks {
            sink(update);
        }
    }

    /// Guarda o `anchors_moved` mais recente (substitui o anterior).
    pub fn defer_moved(&self, update: ReviewUpdate) {
        *self
            .pending_moved
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(update);
    }

    /// Emite o `anchors_moved` pendente, se houver.
    pub fn flush_moved(&self) {
        let pending = self
            .pending_moved
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(update) = pending {
            self.emit(&update);
        }
    }

    /// Descarta o pendente (projeto trocado).
    pub fn clear(&self) {
        self.pending_moved
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::scope::Scope;
    use serde_json::json;
    use std::fs;
    use tempfile::TempDir;

    const MAIN: &str = "= Introdução\nUm estudo sobre revisão com acentuação e 🎓.\n";

    fn project() -> (TempDir, ProjectReview) {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("main.typ"), MAIN).unwrap();
        let scope = Scope::new(dir.path()).unwrap();
        let mut review = ProjectReview::load(&scope);
        review.open_doc("main.typ", MAIN);
        (dir, review)
    }

    fn at(needle: &str) -> u32 {
        MAIN[..MAIN.find(needle).unwrap()].encode_utf16().count() as u32
    }

    fn range_of(needle: &str) -> (u32, u32) {
        let from = at(needle);
        (from, from + needle.encode_utf16().count() as u32)
    }

    const ANA: Actor<'static> = Actor {
        name: Some("Ana"),
        owner: Some("Ana"),
    };
    const BRUNO: Actor<'static> = Actor {
        name: Some("Bruno"),
        owner: Some("Ana"),
    };
    const NOBODY: Actor<'static> = Actor {
        name: None,
        owner: None,
    };

    fn on_disk(dir: &TempDir) -> serde_json::Value {
        serde_json::from_slice(&fs::read(dir.path().join(file::REVIEW_PATH)).unwrap()).unwrap()
    }

    #[test]
    fn create_thread_saves_before_answering() {
        let (dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "  Qual organização?  ")
            .unwrap();
        assert_eq!(thread.path, "main.typ");
        assert_eq!(thread.quote, "revisão");
        assert_eq!(thread.status, "open");
        assert!(!thread.detached);
        assert_eq!(thread.range, Some(Span { from, to }));
        assert_eq!(thread.opened_by, "Ana");
        assert_eq!(thread.messages.len(), 1);
        assert_eq!(thread.messages[0].author, "Ana");
        assert_eq!(thread.messages[0].body, "Qual organização?");
        assert!(file::is_id(&thread.id));
        assert!(thread.can.delete && thread.messages[0].can.delete);

        // Gravado antes de responder: review.json e o estado CRDT com a âncora.
        let saved = on_disk(&dir);
        assert_eq!(saved["threads"][&thread.id]["quote"], "revisão");
        let state = dir
            .path()
            .join(CRDT_DIR)
            .join(format!("{}.yjs", state_id("main.typ")));
        let doc = CrdtDoc::decode_state("main.typ", &fs::read(state).unwrap()).unwrap();
        let anchor: crdt::Anchor =
            serde_json::from_value(saved["threads"][&thread.id]["anchor"].clone()).unwrap();
        assert_eq!(doc.resolve(&anchor).unwrap(), Some((from, to)));
        // O `.typ` não muda (Princípio I).
        assert_eq!(
            fs::read_to_string(dir.path().join("main.typ")).unwrap(),
            MAIN
        );
    }

    #[test]
    fn create_thread_errors() {
        let (dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let cases: Vec<(Actor, &str, u32, u32, String, &str)> = vec![
            (NOBODY, "main.typ", from, to, "x".into(), "no_display_name"),
            (ANA, "main.typ", from, from, "x".into(), "empty_selection"),
            (ANA, "main.typ", to, from, "x".into(), "bad_range"),
            (ANA, "main.typ", 0, 10_000, "x".into(), "bad_range"),
            // Meio do par substituto do emoji.
            (
                ANA,
                "main.typ",
                at("🎓") + 1,
                at("🎓") + 2,
                "x".into(),
                "bad_range",
            ),
            // Arquivo que não está aberto no editor.
            (ANA, "outro.typ", 0, 1, "x".into(), "bad_range"),
            (ANA, "main.typ", from, to, "   \n ".into(), "body_empty"),
            (
                ANA,
                "main.typ",
                from,
                to,
                "x".repeat(10_001),
                "body_too_long",
            ),
        ];
        for (actor, path, from, to, body, want) in cases {
            assert_eq!(
                review.create_thread(actor, path, from, to, &body).err(),
                Some(want),
                "{path} {from}..{to}"
            );
        }
        // Limite exato aceito.
        assert!(review
            .create_thread(ANA, "main.typ", from, to, &"é".repeat(10_000))
            .is_ok());
        assert_eq!(on_disk(&dir)["threads"].as_object().unwrap().len(), 1);
    }

    #[test]
    fn long_quote_is_truncated_to_500() {
        let dir = TempDir::new().unwrap();
        let text = format!("{}\n", "a".repeat(800));
        fs::write(dir.path().join("main.typ"), &text).unwrap();
        let mut review = ProjectReview::load(&Scope::new(dir.path()).unwrap());
        review.open_doc("main.typ", &text);
        let thread = review.create_thread(ANA, "main.typ", 0, 800, "x").unwrap();
        assert_eq!(thread.quote.chars().count(), 500);
    }

    #[test]
    fn newer_review_json_is_read_only() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("main.typ"), MAIN).unwrap();
        fs::create_dir(dir.path().join(".prelo")).unwrap();
        let newer = json!({ "schema": 2, "threads": {} }).to_string();
        fs::write(dir.path().join(file::REVIEW_PATH), &newer).unwrap();
        let mut review = ProjectReview::load(&Scope::new(dir.path()).unwrap());
        review.open_doc("main.typ", MAIN);
        let (from, to) = range_of("revisão");
        assert_eq!(
            review.create_thread(ANA, "main.typ", from, to, "x").err(),
            Some("review_read_only")
        );
        assert_eq!(
            fs::read_to_string(dir.path().join(file::REVIEW_PATH)).unwrap(),
            newer
        );
    }

    #[test]
    fn reply_appends_with_author_and_keeps_status() {
        let (dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "Pergunta")
            .unwrap();
        let replied = review.reply(BRUNO, &thread.id, "Resposta").unwrap();
        assert_eq!(replied.messages.len(), 2);
        assert_eq!(replied.messages[1].author, "Bruno");
        assert_eq!(replied.messages[1].body, "Resposta");
        assert_eq!(replied.status, "open");
        // Bruno apaga a dele, não a da Ana; a conversa só a Ana (autora e dona) exclui.
        assert!(!replied.messages[0].can.delete && replied.messages[1].can.delete);
        assert!(!replied.can.delete);
        assert_eq!(
            on_disk(&dir)["threads"][&thread.id]["messages"][1]["author"],
            "Bruno"
        );

        assert_eq!(
            review.reply(BRUNO, "0".repeat(32).as_str(), "x").err(),
            Some("not_found")
        );
        assert_eq!(
            review.reply(NOBODY, &thread.id, "x").err(),
            Some("no_display_name")
        );
        assert_eq!(
            review.reply(BRUNO, &thread.id, " ").err(),
            Some("body_empty")
        );
        assert_eq!(
            review.reply(BRUNO, &thread.id, &"x".repeat(10_001)).err(),
            Some("body_too_long")
        );
    }

    #[test]
    fn mentions_only_known_names() {
        let (_dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "Oi")
            .unwrap();
        review.reply(BRUNO, &thread.id, "Olá").unwrap();
        let replied = review
            .reply(
                ANA,
                &thread.id,
                "@{Bruno} veja; @{Carla} não existe; @{Ana} e @{Bruno} de novo",
            )
            .unwrap();
        assert_eq!(replied.messages[2].mentions, ["Bruno", "Ana"]);
        // O texto fica como foi escrito.
        assert!(replied.messages[2].body.contains("@{Carla}"));
    }

    #[test]
    fn known_names_are_authors_owner_and_me() {
        let (_dir, mut review) = project();
        assert_eq!(review.known_names(BRUNO), ["Ana", "Bruno"]);
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "Oi")
            .unwrap();
        review
            .reply(
                Actor {
                    name: Some("Carla"),
                    owner: Some("Ana"),
                },
                &thread.id,
                "Oi",
            )
            .unwrap();
        assert_eq!(review.known_names(NOBODY), ["Ana", "Carla"]);
    }

    #[test]
    fn list_threads_in_document_order() {
        let (_dir, mut review) = project();
        let (a, b) = range_of("acentuação");
        let (c, d) = range_of("Introdução");
        let later = review
            .create_thread(ANA, "main.typ", a, b, "segunda")
            .unwrap();
        let first = review
            .create_thread(ANA, "main.typ", c, d, "primeira")
            .unwrap();
        let open = review.list_threads(ANA, Status::Open);
        assert_eq!(
            open.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            [first.id.as_str(), later.id.as_str()]
        );
        assert!(review.list_threads(ANA, Status::Resolved).is_empty());
    }

    #[test]
    fn deleted_quote_shows_as_detached() {
        let (_dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "x")
            .unwrap();
        review.edit(
            "main.typ",
            &[Change {
                from: from as usize - 1,
                to: to as usize + 1,
                insert: String::new(),
            }],
        );
        let listed = review.list_threads(ANA, Status::Open);
        let view = listed.iter().find(|t| t.id == thread.id).unwrap();
        assert!(view.detached);
        assert_eq!(view.range, None);
        assert_eq!(view.quote, "revisão");
    }

    // ---- set_thread_status (T033; FR-015, FR-003, D-03) ----

    #[test]
    fn resolve_records_who_and_when_and_hides_the_mark() {
        let (dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "Pergunta")
            .unwrap();
        let resolved = review
            .set_thread_status(BRUNO, &thread.id, Status::Resolved)
            .unwrap();
        assert_eq!(resolved.status, "resolved");
        assert_eq!(resolved.status_by.as_deref(), Some("Bruno"));
        let at = resolved.status_at.clone().expect("statusAt");
        assert!(at.ends_with('Z') && at.len() == 20, "{at}");
        // O histórico fica inteiro.
        assert_eq!(resolved.messages.len(), 1);

        let saved = &on_disk(&dir)["threads"][&thread.id];
        assert_eq!(saved["status"], "resolved");
        assert_eq!(saved["statusBy"], "Bruno");
        assert_eq!(saved["statusAt"], at.as_str());

        // Sai das abertas e da marcação; entra em "Resolvidos".
        assert!(review.list_threads(ANA, Status::Open).is_empty());
        assert_eq!(review.list_threads(ANA, Status::Resolved).len(), 1);
        let update = review.update("changed");
        assert!(update.ranges.iter().all(|r| r.thread_id != thread.id));
        assert_eq!((update.open, update.resolved), (0, 1));
    }

    #[test]
    fn reply_to_resolved_keeps_it_resolved() {
        let (_dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "Pergunta")
            .unwrap();
        review
            .set_thread_status(ANA, &thread.id, Status::Resolved)
            .unwrap();
        let replied = review.reply(BRUNO, &thread.id, "Ainda vale?").unwrap();
        assert_eq!(replied.status, "resolved");
        assert_eq!(replied.status_by.as_deref(), Some("Ana"));
        assert_eq!(replied.messages.len(), 2);
    }

    #[test]
    fn reopen_brings_back_the_mark_on_the_same_range() {
        let (dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "Pergunta")
            .unwrap();
        review
            .set_thread_status(ANA, &thread.id, Status::Resolved)
            .unwrap();
        let reopened = review
            .set_thread_status(BRUNO, &thread.id, Status::Open)
            .unwrap();
        assert_eq!(reopened.status, "open");
        assert_eq!(reopened.status_by.as_deref(), Some("Bruno"));
        assert_eq!(reopened.range, Some(Span { from, to }));
        assert_eq!(on_disk(&dir)["threads"][&thread.id]["status"], "open");
        let update = review.update("changed");
        assert!(update.ranges.iter().any(|r| r.thread_id == thread.id));
    }

    #[test]
    fn same_status_changes_nothing() {
        let (dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "Pergunta")
            .unwrap();
        let resolved = review
            .set_thread_status(ANA, &thread.id, Status::Resolved)
            .unwrap();
        let before = on_disk(&dir);
        let again = review
            .set_thread_status(BRUNO, &thread.id, Status::Resolved)
            .unwrap();
        assert_eq!(again.status_by, resolved.status_by);
        assert_eq!(again.status_at, resolved.status_at);
        assert_eq!(on_disk(&dir), before);
    }

    #[test]
    fn set_thread_status_errors() {
        let (_dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "Pergunta")
            .unwrap();
        assert_eq!(
            review
                .set_thread_status(ANA, &"0".repeat(32), Status::Resolved)
                .err(),
            Some("not_found")
        );
        assert_eq!(
            review
                .set_thread_status(NOBODY, &thread.id, Status::Resolved)
                .err(),
            Some("no_display_name")
        );

        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join(".prelo")).unwrap();
        let newer = json!({ "schema": 2, "threads": {} }).to_string();
        fs::write(dir.path().join(file::REVIEW_PATH), &newer).unwrap();
        let mut read_only = ProjectReview::load(&Scope::new(dir.path()).unwrap());
        assert_eq!(
            read_only
                .set_thread_status(ANA, &thread.id, Status::Resolved)
                .err(),
            Some("review_read_only")
        );
        assert_eq!(
            fs::read_to_string(dir.path().join(file::REVIEW_PATH)).unwrap(),
            newer
        );
    }

    // ---- apagar, excluir, reancorar (T039, T041; FR-009, FR-017 a FR-019) ----

    /// Conversa da Ana com resposta do Bruno.
    fn ana_and_bruno(review: &mut ProjectReview) -> ThreadView {
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "Pergunta @{Ana}")
            .unwrap();
        review.reply(BRUNO, &thread.id, "Resposta @{Ana}").unwrap()
    }

    #[test]
    fn deleted_message_keeps_its_id_without_text() {
        let (dir, mut review) = project();
        let thread = ana_and_bruno(&mut review);
        let bruno_msg = thread.messages[1].id.clone();
        let after = review
            .delete_message(BRUNO, &thread.id, &bruno_msg)
            .unwrap();
        let m = &after.messages[1];
        assert_eq!(m.id, bruno_msg);
        assert!(m.deleted);
        assert_eq!(m.body, "");
        assert!(m.mentions.is_empty());
        assert!(!m.can.delete, "apagada não se apaga de novo");
        let saved = &on_disk(&dir)["threads"][&thread.id]["messages"][1];
        assert_eq!(saved["id"], bruno_msg.as_str());
        assert_eq!(saved["deleted"], true);
        assert_eq!(saved["body"], "");
        assert_eq!(saved["mentions"], json!([]));
    }

    #[test]
    fn deleting_the_first_message_keeps_thread_and_anchor() {
        let (_dir, mut review) = project();
        let thread = ana_and_bruno(&mut review);
        let after = review
            .delete_message(ANA, &thread.id, &thread.messages[0].id)
            .unwrap();
        assert!(after.messages[0].deleted);
        assert_eq!(after.messages[1].body, "Resposta @{Ana}");
        assert_eq!(after.range, thread.range);
        assert_eq!(review.list_threads(ANA, Status::Open).len(), 1);
    }

    #[test]
    fn only_the_author_deletes_a_message() {
        let (dir, mut review) = project();
        let thread = ana_and_bruno(&mut review);
        let before = fs::read(dir.path().join(file::REVIEW_PATH)).unwrap();
        assert_eq!(
            review
                .delete_message(ANA, &thread.id, &thread.messages[1].id)
                .err(),
            Some("forbidden"),
            "nem a dona apaga mensagem alheia"
        );
        assert_eq!(
            review
                .delete_message(NOBODY, &thread.id, &thread.messages[1].id)
                .err(),
            Some("forbidden")
        );
        assert_eq!(
            review
                .delete_message(ANA, &thread.id, &"0".repeat(32))
                .err(),
            Some("not_found")
        );
        assert_eq!(
            fs::read(dir.path().join(file::REVIEW_PATH)).unwrap(),
            before
        );
    }

    #[test]
    fn delete_thread_needs_confirmation_and_leaves_a_tombstone() {
        let (dir, mut review) = project();
        let thread = ana_and_bruno(&mut review);
        assert_eq!(
            review.delete_thread(ANA, &thread.id, false).err(),
            Some("confirmation_required")
        );
        assert_eq!(
            review.delete_thread(BRUNO, &thread.id, true).err(),
            Some("forbidden"),
            "Bruno não abriu a conversa nem é o dono"
        );
        review.delete_thread(ANA, &thread.id, true).unwrap();
        let saved = on_disk(&dir);
        assert!(saved["threads"].get(&thread.id).is_none());
        assert_eq!(saved["tombstones"][&thread.id]["by"], "Ana");
        assert!(saved["tombstones"][&thread.id]["at"].as_str().is_some());
        assert!(review.list_threads(ANA, Status::Open).is_empty());
        assert_eq!(
            review.delete_thread(ANA, &thread.id, true).err(),
            Some("not_found")
        );
    }

    #[test]
    fn owner_deletes_someone_elses_thread() {
        let (_dir, mut review) = project();
        let (from, to) = range_of("estudo");
        let bruno = review
            .create_thread(BRUNO, "main.typ", from, to, "Minha")
            .unwrap();
        // Ana é a dona (ANA.owner).
        review.delete_thread(ANA, &bruno.id, true).unwrap();
        assert!(review.list_threads(ANA, Status::Open).is_empty());
    }

    #[test]
    fn delete_resolved_is_for_the_owner_and_spares_open_threads() {
        let (dir, mut review) = project();
        let (a, b) = range_of("estudo");
        let (c, d) = range_of("revisão");
        let open = review
            .create_thread(BRUNO, "main.typ", a, b, "aberta")
            .unwrap();
        let done = review
            .create_thread(BRUNO, "main.typ", c, d, "resolvida")
            .unwrap();
        review
            .set_thread_status(BRUNO, &done.id, Status::Resolved)
            .unwrap();

        assert_eq!(
            review.delete_resolved(ANA, false).err(),
            Some("confirmation_required")
        );
        assert_eq!(review.delete_resolved(BRUNO, true).err(), Some("forbidden"));
        assert_eq!(
            review
                .delete_resolved(
                    Actor {
                        name: Some("Ana"),
                        owner: None
                    },
                    true
                )
                .err(),
            Some("forbidden"),
            "sem dono registrado ninguém é dono"
        );
        assert_eq!(review.delete_resolved(ANA, true), Ok(1));
        let saved = on_disk(&dir);
        assert!(saved["threads"].get(&open.id).is_some());
        assert!(saved["threads"].get(&done.id).is_none());
        assert_eq!(saved["tombstones"][&done.id]["by"], "Ana");
        assert_eq!(review.delete_resolved(ANA, true), Ok(0));
    }

    #[test]
    fn can_delete_follows_the_rules() {
        let (_dir, mut review) = project();
        let thread = ana_and_bruno(&mut review);
        let carla = Actor {
            name: Some("Carla"),
            owner: Some("Ana"),
        };
        let views = |r: &ProjectReview, who| r.list_threads(who, Status::Open).remove(0);
        let as_bruno = views(&review, BRUNO);
        assert!(!as_bruno.can.delete);
        assert_eq!(
            as_bruno
                .messages
                .iter()
                .map(|m| m.can.delete)
                .collect::<Vec<_>>(),
            [false, true]
        );
        let as_ana = views(&review, ANA);
        assert!(as_ana.can.delete);
        assert_eq!(
            as_ana
                .messages
                .iter()
                .map(|m| m.can.delete)
                .collect::<Vec<_>>(),
            [true, false]
        );
        let as_carla = views(&review, carla);
        assert!(!as_carla.can.delete);
        assert!(as_carla.messages.iter().all(|m| !m.can.delete));
        assert!(!views(&review, NOBODY).can.delete);
        let _ = thread;
    }

    #[test]
    fn reanchor_detached_thread_on_a_new_range() {
        let (dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "x")
            .unwrap();
        review.edit(
            "main.typ",
            &[Change {
                from: from as usize,
                to: to as usize,
                insert: String::new(),
            }],
        );
        assert!(review.list_threads(ANA, Status::Open)[0].detached);

        let text = MAIN.replacen("revisão", "", 1);
        let new_from = text[..text.find("acentuação").unwrap()]
            .encode_utf16()
            .count() as u32;
        let new_to = new_from + "acentuação".encode_utf16().count() as u32;
        let moved = review
            .reanchor_thread(BRUNO, &thread.id, "main.typ", new_from, new_to)
            .unwrap();
        assert!(!moved.detached);
        assert_eq!(
            moved.range,
            Some(Span {
                from: new_from,
                to: new_to
            })
        );
        assert_eq!(moved.quote, "acentuação");
        assert_eq!(moved.messages.len(), 1, "histórico intacto");
        assert_eq!(on_disk(&dir)["threads"][&thread.id]["quote"], "acentuação");

        // A âncora nova sobrevive a reabrir o projeto (estado CRDT gravado antes de responder).
        let scope = Scope::new(dir.path()).unwrap();
        let mut reopened = ProjectReview::load(&scope);
        reopened.open_doc("main.typ", &text);
        assert_eq!(
            reopened.list_threads(ANA, Status::Open)[0].range,
            Some(Span {
                from: new_from,
                to: new_to
            })
        );
    }

    #[test]
    fn reanchor_errors() {
        let (_dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "x")
            .unwrap();
        assert_eq!(
            review
                .reanchor_thread(ANA, &"0".repeat(32), "main.typ", from, to)
                .err(),
            Some("not_found")
        );
        assert_eq!(
            review
                .reanchor_thread(ANA, &thread.id, "main.typ", 3, 3)
                .err(),
            Some("empty_selection")
        );
        assert_eq!(
            review
                .reanchor_thread(ANA, &thread.id, "main.typ", 0, 9_999)
                .err(),
            Some("bad_range")
        );
        assert_eq!(
            review
                .reanchor_thread(ANA, &thread.id, "fechado.typ", 0, 2)
                .err(),
            Some("bad_range"),
            "arquivo não aberto no editor"
        );
        assert_eq!(
            review
                .reanchor_thread(NOBODY, &thread.id, "main.typ", from, to)
                .err(),
            Some("no_display_name")
        );
    }

    // ---- outline (T045; FR-013, R10) ----

    fn starts(review: &ProjectReview) -> Vec<(String, u32)> {
        let mut all: Vec<_> = review
            .open_starts()
            .into_iter()
            .map(|s| (s.path, s.line))
            .collect();
        all.sort();
        all
    }

    #[test]
    fn open_starts_count_only_open_attached_threads_at_their_first_line() {
        let (_dir, mut review) = project();
        let (from, to) = range_of("revisão");
        review
            .create_thread(ANA, "main.typ", from, to, "a")
            .unwrap();
        // Atravessa o título e a linha 2: conta só onde começa (linha 1).
        let crossing = review
            .create_thread(ANA, "main.typ", at("Introdução"), at("estudo"), "b")
            .unwrap();
        let (from, to) = range_of("acentuação");
        let resolved = review
            .create_thread(ANA, "main.typ", from, to, "c")
            .unwrap();
        review
            .set_thread_status(ANA, &resolved.id, Status::Resolved)
            .unwrap();
        let (from, to) = range_of("Um");
        review
            .create_thread(ANA, "main.typ", from, to, "d")
            .unwrap();
        // Apaga "Um " inteiro: a conversa "d" fica destacada e sai da contagem.
        review.edit(
            "main.typ",
            &[Change {
                from: from as usize,
                to: to as usize + 1,
                insert: String::new(),
            }],
        );
        assert_eq!(
            starts(&review),
            [("main.typ".to_owned(), 1), ("main.typ".to_owned(), 2)]
        );
        assert!(review
            .list_threads(ANA, Status::Open)
            .iter()
            .any(|t| t.id == crossing.id && !t.detached));
    }

    #[test]
    fn open_starts_cover_files_not_open_in_the_editor() {
        let (dir, mut review) = project();
        let (from, to) = range_of("revisão");
        review
            .create_thread(ANA, "main.typ", from, to, "a")
            .unwrap();
        review.save_doc("main.typ").unwrap();
        // Projeto reaberto sem nenhum arquivo no editor: o trecho vem do estado em disco.
        let scope = Scope::new(dir.path()).unwrap();
        let reopened = ProjectReview::load(&scope);
        assert_eq!(starts(&reopened), [("main.typ".to_owned(), 2)]);
        // Arquivo editado fora do app: concilia com o texto do disco sem gravar nada.
        let state = review.state_path("main.typ");
        let before = fs::read(&state).unwrap();
        fs::write(dir.path().join("main.typ"), format!("// nota\n{MAIN}")).unwrap();
        assert_eq!(starts(&reopened), [("main.typ".to_owned(), 3)]);
        assert_eq!(fs::read(&state).unwrap(), before);
    }

    // ---- limite do estado CRDT (T062) ----

    fn state_len(review: &ProjectReview) -> usize {
        fs::read(review.state_path("main.typ")).unwrap().len()
    }

    fn insert_text(review: &mut ProjectReview, n: usize) {
        review.edit(
            "main.typ",
            &[Change {
                from: 0,
                to: 0,
                insert: "x".repeat(n),
            }],
        );
    }

    #[test]
    fn state_over_the_limit_is_not_written_and_new_comments_are_refused() {
        let (_dir, mut review) = project();
        let (from, to) = range_of("revisão");
        review
            .create_thread(ANA, "main.typ", from, to, "a")
            .unwrap();
        let before = fs::read(review.state_path("main.typ")).unwrap();
        review.state_limit = before.len() + 16;

        // O texto cresce além do limite: o arquivo anterior fica como estava.
        insert_text(&mut review, 4000);
        review.docs.get_mut("main.typ").unwrap().dirty = true;
        assert!(review.save_doc("main.typ").is_err());
        assert_eq!(fs::read(review.state_path("main.typ")).unwrap(), before);
        let update = review.update("changed");
        let warn = update
            .warnings
            .iter()
            .find(|w| w.code == "crdt_state_too_large")
            .expect("aviso de limite");
        assert!(warn.message.contains("main.typ"), "{}", warn.message);

        // Comentário novo nesse arquivo é recusado com código próprio, sem conversa criada.
        let open = review.list_threads(ANA, Status::Open).len();
        let (from, to) = range_of("estudo");
        assert_eq!(
            review
                .create_thread(ANA, "main.typ", from + 4000, to + 4000, "b")
                .unwrap_err(),
            "state_too_large"
        );
        assert_eq!(review.list_threads(ANA, Status::Open).len(), open);
    }

    #[test]
    fn state_near_the_limit_warns_but_still_saves() {
        let (_dir, mut review) = project();
        let (from, to) = range_of("revisão");
        review
            .create_thread(ANA, "main.typ", from, to, "a")
            .unwrap();
        insert_text(&mut review, 200);
        review.docs.get_mut("main.typ").unwrap().dirty = true;
        review.save_doc("main.typ").unwrap();
        let len = state_len(&review);
        assert!(review.update("changed").warnings.is_empty());

        // Com o limite a 90% do tamanho atual, a próxima gravação avisa e ainda grava.
        review.state_limit = len * 100 / 90;
        insert_text(&mut review, 1);
        review.docs.get_mut("main.typ").unwrap().dirty = true;
        review.save_doc("main.typ").unwrap();
        assert!(state_len(&review) > len, "gravou");
        let update = review.update("changed");
        assert!(
            update.warnings.iter().any(|w| w.code == "crdt_state_large"),
            "{:?}",
            update.warnings
        );
        assert!(!update
            .warnings
            .iter()
            .any(|w| w.code == "crdt_state_too_large"));

        // De volta abaixo de 80%, o aviso some.
        review.state_limit = MAX_STATE_BYTES;
        review.docs.get_mut("main.typ").unwrap().dirty = true;
        review.save_doc("main.typ").unwrap();
        assert!(review.update("changed").warnings.is_empty());
    }

    #[test]
    fn default_limit_is_the_read_limit() {
        let (_dir, review) = project();
        assert_eq!(review.state_limit, MAX_STATE_BYTES);
    }

    #[test]
    fn thread_of_a_deleted_or_renamed_file_is_detached() {
        // Achado 3 do QA (T058); edge case da spec e FR-009.
        let (dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let id = review
            .create_thread(ANA, "main.typ", from, to, "a")
            .unwrap()
            .id;
        let scope = Scope::new(dir.path()).unwrap();

        // Arquivo existe e não está aberto no editor: não é "trecho removido".
        let reopened = ProjectReview::load(&scope);
        let view = reopened.view_of(&id, ANA).unwrap();
        assert!(!view.detached, "{view:?}");

        // Renomeado (o caminho antigo some): "trecho removido", e pode ser reancorado.
        fs::rename(dir.path().join("main.typ"), dir.path().join("novo.typ")).unwrap();
        let reopened = ProjectReview::load(&scope);
        let view = reopened.view_of(&id, ANA).unwrap();
        assert!(view.detached && view.range.is_none(), "{view:?}");
        assert_eq!(view.path, "main.typ");
    }

    /// Troca `.prelo` por link para outra pasta depois da abertura (achado 10 do QA T058).
    #[cfg(unix)]
    fn swap_prelo_for_link(dir: &TempDir) -> TempDir {
        let elsewhere = TempDir::new().unwrap();
        let prelo = dir.path().join(".prelo");
        fs::rename(&prelo, elsewhere.path().join("orig")).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), &prelo).unwrap();
        elsewhere
    }

    #[cfg(unix)]
    #[test]
    fn persist_rechecks_prelo_and_writes_nothing_through_a_link() {
        let (dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "Pergunta")
            .unwrap();
        let elsewhere = swap_prelo_for_link(&dir);
        assert_eq!(
            review.reply(BRUNO, &thread.id, "Resposta").err(),
            Some("write_failed")
        );
        assert!(!elsewhere.path().join("review.json").exists());
    }

    /// Falha de gravação desfaz a mudança em memória (achado 7 do QA T058).
    #[cfg(unix)]
    #[test]
    fn write_failed_rolls_back_every_change() {
        let (dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "Pergunta")
            .unwrap();
        let message = thread.messages[0].id.clone();
        let before = serde_json::to_value(review.list_threads(ANA, Status::Open)).unwrap();
        let _elsewhere = swap_prelo_for_link(&dir);

        assert_eq!(
            review.reply(BRUNO, &thread.id, "x").err(),
            Some("write_failed")
        );
        assert_eq!(
            review
                .set_thread_status(ANA, &thread.id, Status::Resolved)
                .err(),
            Some("write_failed")
        );
        assert_eq!(
            review.delete_message(ANA, &thread.id, &message).err(),
            Some("write_failed")
        );
        assert_eq!(
            review.delete_thread(ANA, &thread.id, true).err(),
            Some("write_failed")
        );
        assert_eq!(
            review
                .create_thread(ANA, "main.typ", from, to, "Outra")
                .err(),
            Some("write_failed")
        );
        let after = serde_json::to_value(review.list_threads(ANA, Status::Open)).unwrap();
        assert_eq!(before, after);
        assert!(review.list_threads(ANA, Status::Resolved).is_empty());
    }

    /// Limite de mensagens tem código próprio (achado 8 do QA T058).
    #[test]
    fn reply_over_message_limit_is_too_many_messages() {
        let (_dir, mut review) = project();
        let (from, to) = range_of("revisão");
        let thread = review
            .create_thread(ANA, "main.typ", from, to, "Pergunta")
            .unwrap();
        let Some(Entry::Valid(t)) = review.loaded.file.threads.get_mut(&thread.id) else {
            panic!("conversa existe");
        };
        let first = t.messages[0].clone();
        t.messages.resize(file::MAX_MESSAGES, first);
        assert_eq!(
            review.reply(BRUNO, &thread.id, "mais uma").err(),
            Some("too_many_messages")
        );
    }
}
