use std::fmt;

/// Error returned by repository operations. Never exposes credentials or URLs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepositoryError {
    Backend(String),
    /// A stored record failed strict validation (for example an invalid
    /// `time_minutes` in a CDC event). Read endpoints map this to 422.
    Validation(String),
}

impl fmt::Display for RepositoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(message) => write!(f, "repository error: {message}"),
            Self::Validation(message) => write!(f, "repository validation error: {message}"),
        }
    }
}

impl std::error::Error for RepositoryError {}
