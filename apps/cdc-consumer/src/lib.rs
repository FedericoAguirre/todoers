//! CDC consumer (features 020 + 021): a reliable consumer-group reader over
//! the shared `todo-domain` event contract with a SQLite batch-checkpoint
//! sink.
//!
//! The binary in `src/main.rs` wires configuration, Redis connection, SQLite
//! store, signal handling and [`SqliteHandler`]; the read loop lives in
//! [`consumer::Consumer`]. At-least-once delivery with commit-before-batch-ACK
//! is the contract; the sink buffers events and malformed dead letters behind
//! [`ChangeHandler`] and commits them in one SQLite transaction per checkpoint.

pub mod config;
pub mod consumer;
pub mod handler;
pub mod store;

pub use config::Config;
pub use consumer::{Consumer, ConsumerCounters};
pub use handler::{ChangeHandler, CheckpointOutcome, Clock, SqliteHandler, SystemClock};
pub use store::{CheckpointStats, InsertStats, SqliteStore, StoreError};
