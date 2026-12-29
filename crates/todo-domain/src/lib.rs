//! Shared contract between the Todoers web app (producer) and the CDC
//! consumer.
//!
//! This crate owns the persisted TODO model and the schema-v1 change event
//! contract. It contains pure types and conversion only: no Axum, no HTTP,
//! no HTMX, and no Redis client. Redis field maps cross the boundary as
//! plain `(String, String)` vectors so both apps compile against the same
//! definitions and schema changes start here.

pub mod change_event;
pub mod todo;

pub use change_event::{
    ChangeEvent, ChangeLogError, ChangeOp, ChangeSource, parse_time_minutes_strict,
    validate_time_minutes,
};
pub use todo::{MAX_TIME_MINUTES, Todo};

/// The CDC event log stream key.
pub const CHANGES_STREAM: &str = "todo:changes";
