//! Re-export of the shared CDC change event contract from `todo-domain`.
//!
//! Schema v1 and its strict validation live in `crates/todo-domain` so the
//! consumer parses exactly what the producer emits.

pub use todo_domain::change_event::*;
