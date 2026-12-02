//! Revisão por comentários ancorados (specs/004-comentarios). Nada desta pasta grava dentro de
//! um `.typ` (Princípio I): as conversas ficam em `.prelo/review.json` e o estado CRDT que
//! sustenta as âncoras em `.prelo/crdt/<id>.yjs`.

pub mod crdt;
pub mod file;
pub mod identity;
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
use crate::fs::scope::{Refusal, Scope};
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
}

fn warning(code: &str, message: String, detail: Option<Value>) -> Warning {
    Warning {
        code: code.to_owned(),
        message,
        detail,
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
        }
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
        file::write_atomic(&path, &state.doc.encode_state(relative))?;
        state.dirty = false;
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
