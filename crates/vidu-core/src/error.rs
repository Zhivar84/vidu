use thiserror::Error;

pub type Result<T> = std::result::Result<T, ViduError>;

#[derive(Debug, Error)]
pub enum ViduError {
    #[error("playback engine '{engine}' is not available: {reason}")]
    EngineUnavailable {
        engine: &'static str,
        reason: String,
    },

    #[error("libmpv library could not be loaded: {0}")]
    MpvNotAvailable(String),

    #[error("libmpv error ({code}): {message}")]
    Mpv { code: i32, message: String },

    #[error("FFmpeg library error ({code}): {message}")]
    Ffmpeg { code: i32, message: String },

    #[error("audio/video output error: {0}")]
    Output(String),

    #[error("invalid media source: {0}")]
    InvalidSource(String),

    #[error("unsupported operation in '{engine}': {feature}")]
    Unsupported {
        engine: &'static str,
        feature: &'static str,
    },

    #[error("unsupported command or state: {0}")]
    InvalidState(String),

    #[error("configuration error: {0}")]
    Config(String),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}
