//! CDC consumer base (feature 020): a reliable consumer-group reader over the
//! shared `todo-domain` event contract.
//!
//! The binary in `src/main.rs` wires configuration, Redis connection, signal
//! handling and the placeholder [`LoggingHandler`]; the read loop lives in
//! [`consumer::Consumer`]. At-least-once delivery with ACK-after-handle is
//! the contract; a future analytical sink plugs into [`ChangeHandler`].

pub mod config;
pub mod consumer;
pub mod handler;
pub mod store;

pub use config::Config;
pub use consumer::{Consumer, ConsumerCounters};
pub use handler::{ChangeHandler, HandlerCounters, LoggingHandler};
pub use store::{CheckpointStats, InsertStats, SqliteStore, StoreError};
