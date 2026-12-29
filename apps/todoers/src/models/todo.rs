//! Re-export of the shared TODO model from `todo-domain`.
//!
//! The contract lives in `crates/todo-domain` so the producer and the CDC
//! consumer compile against one definition; this module keeps the web app's
//! existing import paths unchanged.

pub use todo_domain::todo::*;
