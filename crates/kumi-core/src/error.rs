use thiserror::Error;

pub type Result<T> = std::result::Result<T, KumiCoreError>;

#[derive(Debug, Error, PartialEq)]
pub enum KumiCoreError {
    #[error("invalid geometry: {0}")]
    InvalidGeometry(&'static str),
    #[error("missing asset: {0}")]
    MissingAsset(String),
    #[error("import failed: {0}")]
    Import(String),
    #[error("layout failed: {0}")]
    Layout(&'static str),
}
