//! Data layer error types for the reporting module.
//!
//! This module defines errors that can occur when interacting with the data
//! layer (Redis, memory repository). Errors are surfaced, not swallowed, so
//! higher layers can handle them appropriately.

/// Error type for data layer failures.
///
/// Represents failures when accessing the backend data store.
/// - For Redis: connection issues, authentication failures, query errors
/// - For memory: panics from invalid code paths (tests only)
///
/// This error is display-friendly for operators and implements `Error` for use
/// in code paths. Do not include Redis URL or credentials in error messages.
#[derive(Debug)]
pub enum RepositoryError {
    /// Backend (Redis) failure.
    Backend(String),
}

impl std::fmt::Display for RepositoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RepositoryError::Backend(msg) => {
                write!(f, "Data backend error: {}", msg)
            }
        }
    }
}

impl std::error::Error for RepositoryError {}
