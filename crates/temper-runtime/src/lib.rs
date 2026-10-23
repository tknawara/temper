//! Filesystem, process and Git adapters for trusted local exercise packs.
#![forbid(unsafe_code)]

pub mod catalog;
pub mod git;
pub mod journal;
pub mod lessons;
pub mod observability;
pub mod process;
pub mod runner;
pub mod submission;
pub mod workspace;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Sql(#[from] rusqlite::Error),
    #[error("{code}: {message}")]
    Invalid { code: &'static str, message: String },
    #[error("protocol: {0}")]
    Protocol(#[from] temper_protocol::Error),
    #[error("{0}")]
    Core(#[from] temper_core::Error),
    #[error("{code}: {message}")]
    Context {
        code: &'static str,
        message: &'static str,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl Error {
    pub fn context(
        code: &'static str,
        message: &'static str,
        source: impl Into<Box<dyn std::error::Error + Send + Sync>>,
    ) -> Self {
        Self::Context {
            code,
            message,
            source: source.into(),
        }
    }
    pub fn invalid(code: &'static str, message: impl Into<String>) -> Self {
        Self::Invalid {
            code,
            message: message.into(),
        }
    }
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "temper::io",
            Self::Json(_) => "temper::json",
            Self::Sql(_) => "temper::state",
            Self::Protocol(_) => "temper::protocol",
            Self::Core(_) => "temper::core",
            Self::Context { code, .. } => code,
            Self::Invalid { code, .. } => code,
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
