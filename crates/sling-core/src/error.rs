use std::path::PathBuf;
use thiserror::Error;

pub type SlingResult<T> = Result<T, SlingError>;

#[derive(Debug, Error)]
pub enum SlingError {
    #[error("I/O error at {path}: {source}")]
    IoPath {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("failed to parse config TOML: {0}")]
    ConfigParse(#[from] toml::de::Error),

    #[error("failed to serialize config TOML: {0}")]
    ConfigSerialize(#[from] toml::ser::Error),

    #[error("unable to resolve platform storage directory")]
    StorageUnavailable,

    #[error("storage error: {0}")]
    Storage(String),

    #[error("platform operation failed: {0}")]
    Platform(String),
}
