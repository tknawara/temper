//! Validated domain identities and the production, Verus-checked decision kernels.
mod identity;
pub mod kernels;
mod ranges;

pub use identity::{
    ArtifactDigest, CandidateDigest, GitObjectId, PackDigest, PackId, RelativePath, RunId, StageId,
    SubmissionId,
};
pub use kernels::{accepts, advance, valid_range};
pub use ranges::{ByteOffset, ByteSpan};

#[derive(Debug, thiserror::Error)]
#[error("invalid {kind}: {value:?}")]
pub struct Error {
    pub kind: &'static str,
    pub value: String,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
