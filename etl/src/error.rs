#[derive(Debug, thiserror::Error)]
pub enum EtlError {
    #[error("Extract error: {0}")]
    Extract(String),

    #[error("Transform error: {0}")]
    Transform(String),

    #[error("Load error: {0}")]
    Load(String),

    #[error("Config error: {0}")]
    Config(String),

    #[error("Quality check failed: {0}")]
    Quality(String),

    #[error("Watermark violation: {0}")]
    Watermark(String),
}
