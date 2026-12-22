use std::path::PathBuf;
use thiserror::Error;

/// Typed errors for `dux`.
#[derive(Debug, Error)]
pub enum DuxError {
    #[error("path does not exist: {0}")]
    PathNotFound(PathBuf),

    #[error("invalid size threshold '{0}': expected e.g. 10M, 1GiB, 512")]
    InvalidSize(String),

    #[error("invalid exclude glob '{0}': {1}")]
    InvalidGlob(String, #[source] globset::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, DuxError>;
