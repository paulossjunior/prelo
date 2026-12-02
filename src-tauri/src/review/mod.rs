//! Revisão por comentários ancorados (specs/004-comentarios). Nada desta pasta grava dentro de
//! um `.typ` (Princípio I): as conversas ficam em `.prelo/review.json` e o estado CRDT que
//! sustenta as âncoras em `.prelo/crdt/<id>.yjs`.

pub mod crdt;
pub mod file;
pub mod identity;
pub mod reconcile;
