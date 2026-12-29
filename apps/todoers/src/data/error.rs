use std::fmt;

/// Error returned by repository operations. Never exposes credentials or URLs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepositoryError {
    Backend(String),
}

impl fmt::Display for RepositoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(message) => write!(f, "repository error: {message}"),
        }
    }
}

impl std::error::Error for RepositoryError {}
