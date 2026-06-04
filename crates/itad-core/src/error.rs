use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("schema version mismatch: expected {expected}, got {actual}")]
    SchemaVersion { expected: String, actual: String },

    #[error("invalid identifier source: {0}")]
    InvalidIdSource(String),

    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, CoreError>;
