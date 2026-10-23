//! Cumulative trusted-pack execution over captured learner inputs. Attempts never
//! update progress or source: the only writable products live in the run directory.
mod compiler;
use crate::{
    Error, Result, catalog, observability, process,
    workspace::{self, Workspace},
};
use serde::Serialize;
use serde_json::json;
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::Duration,
};
use temper_core::{CandidateDigest, PackDigest, RunId, StageId};
use temper_protocol::{Request, Status, TestResult};

const RESULT_LIMIT: u64 = temper_protocol::MAX_RESULT_BYTES as u64;

#[derive(Debug, Serialize)]
pub struct RunReport {
    pub run_id: RunId,
    pub candidate_digest: CandidateDigest,
    pub pack_digest: PackDigest,
    pub stage_id: StageId,
    pub status: Status,
    pub result: Option<TestResult>,
    #[serde(with = "temper_protocol::native::path")]
    pub run_dir: PathBuf,
    pub error: Option<String>,
    pub error_code: Option<String>,
    pub causes: Vec<String>,
    pub build_diagnostics: Vec<temper_protocol::Diagnostic>,
}

pub fn run(ws: &Workspace, stage: Option<&str>) -> Result<RunReport> {
    let index = stage_index(ws, stage)?;
    let stage_id = ws.pack.manifest.stages[index].id.clone();
    let run_id: RunId =
        uuid::Uuid::new_v4()
            .to_string()
            .parse()
            .map_err(|e: temper_core::Error| {
                Error::context("temper::run_id", "invalid generated run identifier", e)
            })?;
    let run_dir = run_root(ws)?.join(run_id.as_str());
    fs::create_dir(&run_dir)?;
    fs::set_permissions(&run_dir, fs::Permissions::from_mode(0o700))?;
    let snapshot = run_dir.join("workspace");
    let candidate_digest = {
        let _span = tracing::info_span!("snapshot",run_id = %run_id).entered();
        workspace::snapshot(ws, &snapshot)?
    };
    make_read_only(&snapshot)?;
    let snapshot_digest = catalog::digest_tree(&snapshot, false)?;
    let log = observability::run_log(
        &run_dir.join("events.jsonl"),
        &run_id,
        &ws.pack.digest,
        &candidate_digest,
    )?;
    let _span = tracing::info_span!("attempt",run_id = %run_id,stage_id = %stage_id).entered();
    let mut report = RunReport {
        run_id,
        candidate_digest,
        pack_digest: ws.pack.digest.clone(),
        stage_id,
        status: Status::Error,
        result: None,
        run_dir,
        error: None,
        error_code: None,
        causes: Vec::new(),
        build_diagnostics: Vec::new(),
    };
    write_json(
        &report.run_dir.join("run-start.json"),
        &json!({"schema_version":1,"run_id":report.run_id,
        "pack_digest":report.pack_digest,"candidate_digest":report.candidate_digest,"stage_id":report.stage_id,
        "status":"incomplete","error_code":"temper::incomplete","validated_result":false}),
    )?;
    fs::write(
        ws.root.join(".temper/local/last-run"),
        format!("{}\n", report.run_id),
    )?;
    observability::event(
        "input.identities",
        json!({"stage_id":report.stage_id,"snapshot":"workspace","snapshot_tree_digest":snapshot_digest}),
    );
    let outcome = execute(ws, index, &report);
    let integrity = check_inputs(ws, &snapshot, &snapshot_digest, &report);
    let inputs_unchanged = integrity.is_ok();
    record_outcome(ws, &mut report, integrity.and(outcome), inputs_unchanged)?;
    observability::event(
        "attempt.end",
        json!({"status":report.status,"error_code":report.error_code,"result":"result.json"}),
    );
    drop(_span);
    if let Err(error) = log.finish() {
        report.status = Status::Error;
        report.error_code = Some(error.code().into());
        report.error = Some(error.to_string());
        report.causes = error_chain(&error);
    }
    let metadata = json!({"schema_version":1,"run_id":report.run_id,"candidate_digest":report.candidate_digest,
        "pack_digest":report.pack_digest,"stage_id":report.stage_id,"status":report.status,"error_code":report.error_code,
        "error":report.error,"causes":report.causes,"run_dir":temper_protocol::native::value(report.run_dir.as_os_str()),"request":"request.json","result":"result.json","events":"events.jsonl",
        "validated_result":report.result.is_some(),"build_diagnostics":"build-diagnostics.json","build_diagnostic_count":report.build_diagnostics.len()});
    write_json(&report.run_dir.join("metadata.json"), &metadata)?;
    workspace::record_event(ws, "attempt", &report.stage_id, &metadata)?;
    Ok(report)
}

fn record_outcome(
    ws: &Workspace,
    report: &mut RunReport,
    outcome: Result<TestResult>,
    inputs_unchanged: bool,
) -> Result<()> {
    match outcome {
        Ok(result) => {
            report.status = result.status;
            if result.status == Status::Error {
                report.error_code = Some("temper::tester_failure".into());
                report.error = Some("tester reported an infrastructure error".into());
            }
            report.result = Some(result);
        }
        Err(error) => {
            report.error_code = Some(error.code().to_owned());
            report.error = Some(error.to_string().chars().take(4096).collect());
            report.causes = error_chain(&error);
            let kind = if error.code() == "temper::protocol_rejection" {
                "protocol.rejection"
            } else {
                "attempt.error"
            };
            observability::event(
                kind,
                json!({"error_code":error.code(),"causes":error_chain(&error),"evidence":["build.log","tester.log","result.json"]}),
            );
        }
    }
    if inputs_unchanged && report.error_code.as_deref() == Some("temper::build_failure") {
        match compiler::extract(ws, &report.stage_id, &report.run_dir) {
            Ok(diagnostics) => {
                report.build_diagnostics = diagnostics;
                write_json(
                    &report.run_dir.join("build-diagnostics.json"),
                    &report.build_diagnostics,
                )?;
                observability::event(
                    "build.diagnostics",
                    json!({"count":report.build_diagnostics.len(),"evidence":["build-diagnostics.json"]}),
                );
            }
            Err(error) => {
                observability::event(
                    "compiler.diagnostic_rejection",
                    json!({"error_code":error.code(),"causes":error_chain(&error),"evidence":["build.stdout.log"]}),
                );
                report.error = Some(format!(
                    "{}; compiler diagnostic capture failed: {error}",
                    report.error.as_deref().unwrap_or("build failed")
                ));
            }
        }
    }
    Ok(())
}

fn run_root(ws: &Workspace) -> Result<PathBuf> {
    let mut path = ws.root.clone();
    for component in [".temper", "local", "runs"] {
        path.push(component);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
            Ok(_) => {
                return Err(Error::invalid(
                    "temper::path",
                    "run evidence directory contains a symlink or non-directory",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&path)?;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(path)
}

fn stage_index(ws: &Workspace, stage: Option<&str>) -> Result<usize> {
    let stages = &ws.pack.manifest.stages;
    if stages.is_empty() {
        return Err(Error::invalid("temper::stage", "pack contains no stages"));
    }
    let current = ws.progress.current.min(stages.len() - 1);
    match stage {
        None => Ok(current),
        Some(stage) => {
            let selected = stages
                .iter()
                .position(|item| item.id.as_str() == stage)
                .ok_or_else(|| Error::invalid("temper::stage", "unknown stage"))?;
            if selected > current {
                return Err(Error::invalid(
                    "temper::future_stage",
                    "cannot test a stage before its predecessors are completed",
                ));
            }
            Ok(selected)
        }
    }
}

fn execute(ws: &Workspace, index: usize, report: &RunReport) -> Result<TestResult> {
    let profile = ws
        .pack
        .manifest
        .profiles
        .get(&ws.project.profile)
        .ok_or_else(|| {
            Error::invalid(
                "temper::profile",
                "workspace profile is missing from pinned pack",
            )
        })?;
    let artifact = report.run_dir.join("artifact");
    fs::create_dir(&artifact)?;
    let snapshot = report.run_dir.join("workspace");
    let candidate_argv = expand(
        &profile.run,
        &ws.pack.root,
        &snapshot,
        &artifact,
        &report.run_dir,
    )?;
    let selected = &ws.pack.manifest.stages[..=index];
    let request = Request {
        schema_version: 1,
        run_id: report.run_id.clone(),
        pack_digest: report.pack_digest.clone(),
        candidate_digest: report.candidate_digest.clone(),
        stage_ids: selected.iter().map(|stage| stage.id.clone()).collect(),
        test_ids: selected
            .iter()
            .flat_map(|stage| stage.tests.iter().cloned())
            .collect(),
        candidate_argv,
        run_dir: report.run_dir.clone(),
    };
    write_json(&report.run_dir.join("request.json"), &request)?;
    build_candidate(ws, &profile.build, report, &snapshot, &artifact)?;
    execute_tester(ws, report, &request, &snapshot, &artifact)
}

fn build_candidate(
    ws: &Workspace,
    argv: &[String],
    report: &RunReport,
    snapshot: &Path,
    artifact: &Path,
) -> Result<()> {
    {
        let _span = tracing::info_span!("build").entered();
        observability::event(
            "build.start",
            json!({"profile":ws.project.profile,"stdout":"build.stdout.log","stderr":"build.stderr.log"}),
        );
        let command = expand(argv, &ws.pack.root, snapshot, artifact, &report.run_dir)?;
        let result = process::run(
            &command,
            snapshot,
            &report.run_dir.join("build.log"),
            Duration::from_secs(120),
        )
        .map_err(|error| process_error(error, "temper::build_failure"))?;
        observability::event("build.end", json!({"outcome":result}));
        require_success(&result, "temper::build_failure")?;
    }
    let captured = catalog::digest_tree(snapshot, true)?;
    if captured != report.candidate_digest.as_str() {
        return Err(Error::invalid(
            "temper::input_changed",
            "build changed captured source inputs",
        ));
    }
    Ok(())
}

fn execute_tester(
    ws: &Workspace,
    report: &RunReport,
    request: &Request,
    snapshot: &Path,
    artifact: &Path,
) -> Result<TestResult> {
    match fs::symlink_metadata(report.run_dir.join("result.json")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
        Ok(_) => {
            return Err(Error::invalid(
                "temper::protocol_rejection",
                "result path was populated before the tester started",
            ));
        }
    }
    {
        let _span = tracing::info_span!("test").entered();
        observability::event(
            "test.start",
            json!({"test_ids":request.test_ids,"request":"request.json","result":"result.json"}),
        );
        let command = expand(
            &ws.pack.manifest.tester.argv,
            &ws.pack.root,
            snapshot,
            artifact,
            &report.run_dir,
        )?;
        let result = process::run(
            &command,
            &report.run_dir,
            &report.run_dir.join("tester.log"),
            Duration::from_secs(ws.pack.manifest.tester.timeout_seconds),
        )
        .map_err(|error| process_error(error, "temper::tester_failure"))?;
        observability::event("test.end", json!({"outcome":result}));
        require_success(&result, "temper::tester_failure")?;
        let bytes = read_result(&report.run_dir.join("result.json"))?;
        let result =
            temper_protocol::parse_result(&bytes, request, &ws.pack.manifest).map_err(|error| {
                Error::context("temper::protocol_rejection", "invalid tester result", error)
            })?;
        catalog::validate_result_links(&ws.pack, &result).map_err(|error| {
            Error::context(
                "temper::protocol_rejection",
                "invalid tester result links",
                error,
            )
        })?;
        for case in &result.tests {
            let _span = tracing::info_span!("case",case_id = %case.id).entered();
            observability::event(
                "case.outcome",
                json!({"case_id":case.id,"stage_id":case.stage_id,"status":case.status,
                "diagnostic_codes":case.diagnostics.iter().map(|diagnostic| &diagnostic.code).collect::<Vec<_>>(),"result":"result.json"}),
            );
        }
        Ok(result)
    }
}

fn require_success(result: &process::ProcessOutcome, code: &'static str) -> Result<()> {
    match result.termination {
        process::Termination::Cancelled => Err(Error::invalid(
            "temper::cancellation",
            "attempt cancelled; owned process group terminated",
        )),
        process::Termination::TimedOut => Err(Error::invalid(
            "temper::timeout",
            "attempt exceeded its deadline; owned process group terminated",
        )),
        process::Termination::Exited if result.code == Some(0) => Ok(()),
        process::Termination::Exited => Err(Error::invalid(
            code,
            format!(
                "process failed with exit code {:?}, signal {:?}",
                result.code, result.signal
            ),
        )),
    }
}

fn check_inputs(ws: &Workspace, snapshot: &Path, digest: &str, report: &RunReport) -> Result<()> {
    if catalog::digest_tree(snapshot, false)? != digest
        || catalog::digest_tree(&ws.pack.root, false)? != report.pack_digest.as_str()
    {
        return Err(Error::invalid(
            "temper::input_changed",
            "source snapshot or pinned pack changed during the attempt",
        ));
    }
    Ok(())
}
fn expand(
    argv: &[String],
    pack: &Path,
    workspace: &Path,
    artifact: &Path,
    run: &Path,
) -> Result<Vec<OsString>> {
    let paths = [
        ("{pack}", pack),
        ("{workspace}", workspace),
        ("{artifact}", artifact),
        ("{run}", run),
    ];
    argv.iter()
        .map(|argument| {
            let mut native = OsString::with_capacity(argument.len());
            let mut remaining = argument.as_str();
            while let Some((start, token, path)) = paths
                .iter()
                .filter_map(|(token, path)| {
                    remaining.find(token).map(|start| (start, *token, *path))
                })
                .min_by_key(|(start, _, _)| *start)
            {
                native.push(&remaining[..start]);
                native.push(path);
                remaining = &remaining[start + token.len()..];
            }
            native.push(remaining);
            Ok(native)
        })
        .collect()
}
fn make_read_only(path: &Path) -> Result<()> {
    for entry in walkdir::WalkDir::new(path)
        .contents_first(true)
        .follow_links(false)
    {
        let entry = entry.map_err(|error| Error::invalid("temper::snapshot", error.to_string()))?;
        if entry.file_type().is_symlink() {
            return Err(Error::invalid(
                "temper::snapshot",
                "snapshot contains a symlink",
            ));
        }
        let mode = fs::metadata(entry.path())?.permissions().mode() & !0o222;
        fs::set_permissions(entry.path(), fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}
fn read_result(path: &Path) -> Result<Vec<u8>> {
    let read = || -> Result<Vec<u8>> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > RESULT_LIMIT
        {
            return Err(Error::invalid(
                "temper::protocol_rejection",
                "result is not a bounded regular file",
            ));
        }
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        fs::File::open(path)?
            .take(RESULT_LIMIT + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > RESULT_LIMIT {
            return Err(Error::invalid(
                "temper::protocol_rejection",
                "result exceeds 8 MiB limit",
            ));
        }
        Ok(bytes)
    };
    read().map_err(|error| {
        Error::context(
            "temper::protocol_rejection",
            "could not read tester result",
            error,
        )
    })
}
fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    serde_json::to_writer_pretty(&mut file, value)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}
fn process_error(error: Error, phase: &'static str) -> Error {
    let code = if error.code() == "temper::spawn" {
        phase
    } else {
        "temper::runner_failure"
    };
    Error::context(code, "child process execution failed", error)
}
fn error_chain(error: &dyn std::error::Error) -> Vec<String> {
    let mut causes = Vec::new();
    let mut current = Some(error);
    while let Some(error) = current {
        if causes.len() == 8 {
            break;
        }
        causes.push(error.to_string().chars().take(4096).collect());
        current = error.source();
    }
    causes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    #[test]
    fn expansion_preserves_native_bytes_without_reexpanding_inserted_paths() -> Result<()> {
        let pack = PathBuf::from(OsString::from_vec(b"/tmp/opaque-\xff/{run}".to_vec()));
        let arguments = expand(
            &["prefix={pack}/tester".into(), "{workspace}".into()],
            &pack,
            &pack,
            Path::new("/artifact"),
            Path::new("/run"),
        )?;
        assert_eq!(
            arguments[0],
            OsString::from_vec(b"prefix=/tmp/opaque-\xff/{run}/tester".to_vec())
        );
        assert_eq!(arguments[1], pack.as_os_str());
        Ok(())
    }

    #[test]
    fn process_context_retains_original_io_cause() {
        use std::error::Error as _;
        let spawn = Error::context(
            "temper::spawn",
            "spawn failed",
            std::io::Error::from(std::io::ErrorKind::NotFound),
        );
        let error = process_error(spawn, "temper::build_failure");
        assert_eq!(error.code(), "temper::build_failure");
        let original = error
            .source()
            .and_then(|source| source.source())
            .and_then(|source| source.downcast_ref::<std::io::Error>());
        assert_eq!(
            original.map(std::io::Error::kind),
            Some(std::io::ErrorKind::NotFound)
        );
        assert!(error_chain(&error).len() >= 3);
    }

    #[test]
    fn missing_result_retains_io_cause() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let Err(error) = read_result(&directory.path().join("missing.json")) else {
            return Err(Error::invalid("test", "missing result was accepted"));
        };
        assert_eq!(error.code(), "temper::protocol_rejection");
        assert!(error_chain(&error).len() >= 3);
        Ok(())
    }

    #[test]
    fn cancellation_and_timeout_have_distinct_consumer_errors() {
        for (termination, expected) in [
            (process::Termination::Cancelled, "temper::cancellation"),
            (process::Termination::TimedOut, "temper::timeout"),
        ] {
            let outcome = process::ProcessOutcome {
                termination,
                code: Some(0),
                signal: None,
                truncated: true,
            };
            assert!(!outcome.succeeded());
            assert!(
                require_success(&outcome, "temper::tester_failure")
                    .is_err_and(|error| error.code() == expected)
            );
        }
    }
}
