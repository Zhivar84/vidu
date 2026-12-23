use thiserror::Error;

pub type Result<T> = std::result::Result<T, ViduError>;

#[derive(Debug, Error)]
pub enum ViduError {
    #[error("libmpv library could not be loaded: {0}")]
    MpvNotAvailable(String),

    #[error("libmpv error ({code}): {message}")]
    Mpv { code: i32, message: String },

    #[error("invalid media source: {0}")]
    InvalidSource(String),

    #[error("unsupported command or state: {0}")]
    InvalidState(String),

    #[error("configuration error: {0}")]
    Config(String),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}
