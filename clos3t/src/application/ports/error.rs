use std::error::Error;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("Resource not found")]
    NotFound,

    #[error("Resource alreayd exists")]
    AlreadyExists,

    #[error("Resource is not empty")]
    NotEmpty,

    #[error("Invalid data is stored: {0}")]
    InvalidData(String),

    #[error("Storage backend failure: {0}")]
    Backend(#[source] Box<dyn Error + Send + Sync>),
}
