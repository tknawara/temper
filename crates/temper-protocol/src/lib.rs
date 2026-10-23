//! Strict, bounded wire records for trusted-pack execution.
#![forbid(unsafe_code)]

mod diagnostic;
mod manifest;
pub mod native;
mod result;
mod strict;

pub use diagnostic::{
    Diagnostic, Encoding, Evidence, Label, LabelRole, Lesson, Severity, validate_diagnostic,
};
pub use manifest::{
    AuthorCheck, Manifest, Mutant, Profile, Stage, Tester, parse_manifest, validate_argv,
};
pub use result::{CaseResult, Request, Status, TestResult, parse_result};
pub use strict::parse_json;

pub const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
pub const MAX_RESULT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_EVIDENCE_BYTES: usize = 65536;
pub const MAX_TOTAL_EVIDENCE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(String),
    #[error("invalid base64 evidence: {0}")]
    Base64(#[from] base64::DecodeError),
}
pub type Result<T, E = Error> = std::result::Result<T, E>;

pub(crate) fn require(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::Invalid(message.to_owned()))
    }
}

pub(crate) fn slug(value: &str) -> bool {
    !value.is_empty()
        && value.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests;
