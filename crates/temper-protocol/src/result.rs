use crate::{
    Diagnostic, Encoding, MAX_RESULT_BYTES, MAX_TOTAL_EVIDENCE_BYTES, Manifest, Result, parse_json,
    require, validate_diagnostic,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use temper_core::{CandidateDigest, PackDigest, RunId, StageId};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub schema_version: u32,
    pub run_id: RunId,
    pub pack_digest: PackDigest,
    pub candidate_digest: CandidateDigest,
    pub stage_ids: Vec<StageId>,
    pub test_ids: Vec<String>,
    #[serde(with = "crate::native::argv")]
    pub candidate_argv: Vec<std::ffi::OsString>,
    #[serde(with = "crate::native::path")]
    pub run_dir: PathBuf,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestResult {
    pub schema_version: u32,
    pub run_id: RunId,
    pub pack_digest: PackDigest,
    pub candidate_digest: CandidateDigest,
    pub stage_ids: Vec<StageId>,
    pub status: Status,
    pub tests: Vec<CaseResult>,
    pub duration_ms: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Fail,
    Error,
}
impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Error => "error",
        })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseResult {
    pub id: String,
    pub stage_id: StageId,
    pub status: Status,
    pub message: String,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn parse_result(bytes: &[u8], request: &Request, manifest: &Manifest) -> Result<TestResult> {
    let result: TestResult = parse_json(bytes, MAX_RESULT_BYTES)?;
    let expected = requested_tests(request, manifest)?;
    let identities = result.schema_version == 1
        && result.schema_version == request.schema_version
        && result.run_id == request.run_id
        && result.pack_digest == request.pack_digest
        && result.candidate_digest == request.candidate_digest
        && result.stage_ids == request.stage_ids;
    require(identities, "result identity mismatch")?;
    require(
        result.tests.len() == expected.len(),
        "missing or extra test results",
    )?;
    let mut seen = BTreeSet::new();
    let mut total_evidence = 0;
    let mut diagnostic_count = 0;
    let mut overall = Status::Pass;
    for case in &result.tests {
        require(seen.insert(case.id.as_str()), "duplicate test result")?;
        require(
            expected.get(case.id.as_str()) == Some(&&case.stage_id),
            "unexpected test or mismatched stage",
        )?;
        require(case.message.len() <= 65536, "oversized case message")?;
        require(
            case.status == Status::Pass || !case.diagnostics.is_empty(),
            "failure/error requires a diagnostic",
        )?;
        if case.status == Status::Error {
            overall = Status::Error;
        } else if case.status == Status::Fail && overall != Status::Error {
            overall = Status::Fail;
        }
        diagnostic_count += case.diagnostics.len();
        require(diagnostic_count <= 256, "too many diagnostics in result")?;
        for diagnostic in &case.diagnostics {
            validate_diagnostic(diagnostic, &case.stage_id)?;
            for source in &diagnostic.sources {
                total_evidence += match source.encoding {
                    Encoding::Utf8 => source.content.len(),
                    Encoding::Base64 => {
                        source.content.len() / 4 * 3
                            - source
                                .content
                                .bytes()
                                .rev()
                                .take_while(|b| *b == b'=')
                                .count()
                    }
                };
            }
            require(
                total_evidence <= MAX_TOTAL_EVIDENCE_BYTES,
                "aggregate evidence exceeds 4 MiB",
            )?;
        }
    }
    require(
        result.status == overall,
        "inconsistent overall result status",
    )?;
    let accepted = temper_core::accepts(
        expected.len(),
        result.tests.len(),
        seen.len() == expected.len(),
        identities,
        true,
        overall == Status::Pass,
    );
    require(
        accepted == (result.status == Status::Pass),
        "result rejected by acceptance policy",
    )?;
    Ok(result)
}

fn requested_tests<'a>(
    request: &Request,
    manifest: &'a Manifest,
) -> Result<BTreeMap<&'a str, &'a StageId>> {
    require(
        request.schema_version == 1 && !request.stage_ids.is_empty(),
        "invalid request schema or empty stages",
    )?;
    require(
        !request.candidate_argv.is_empty()
            && request
                .candidate_argv
                .iter()
                .all(|arg| !arg.is_empty() && !arg.as_encoded_bytes().contains(&0)),
        "invalid candidate argv",
    )?;
    let stages: BTreeSet<_> = request.stage_ids.iter().collect();
    require(
        stages.len() == request.stage_ids.len(),
        "duplicate requested stage",
    )?;
    let mut tests = BTreeMap::new();
    for id in &request.stage_ids {
        let stage = manifest
            .stages
            .iter()
            .find(|stage| &stage.id == id)
            .ok_or_else(|| crate::Error::Invalid("unknown requested stage".into()))?;
        for test in &stage.tests {
            tests.insert(test.as_str(), &stage.id);
        }
    }
    let requested: BTreeSet<_> = request.test_ids.iter().map(String::as_str).collect();
    require(
        !requested.is_empty() && requested.len() == request.test_ids.len(),
        "empty or duplicate requested tests",
    )?;
    require(
        requested.iter().copied().eq(tests.keys().copied()),
        "request tests do not exactly cover requested stages",
    )?;
    Ok(tests)
}
