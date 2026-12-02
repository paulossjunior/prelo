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
