use super::storage;
use crate::{Error, Result, workspace::Workspace};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use temper_core::RunId;

const BUNDLE_LIMIT: u64 = 16 * 1024 * 1024;
fn run_directory(ws: &Workspace, run: &str) -> Result<PathBuf> {
    let id: RunId = run
        .parse()
        .map_err(|e: temper_core::Error| Error::invalid("temper::run_id", e.to_string()))?;
    let mut path = ws.root.clone();
    for component in [".temper", "local", "runs", id.as_str()] {
        path.push(component);
        let metadata = fs::symlink_metadata(&path)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(Error::invalid(
                "temper::path",
                "run evidence path contains a symlink or non-directory",
            ));
        }
    }
    Ok(path)
}

pub fn logs(ws: Option<&Workspace>, run: Option<&str>) -> Result<PathBuf> {
    let path = match (ws, run) {
        (Some(ws), Some(run)) => run_directory(ws, run)?.join("events.jsonl"),
        (Some(ws), None) => {
            let last = fs::read_to_string(ws.root.join(".temper/local/last-run"))?;
            run_directory(ws, last.trim())?.join("events.jsonl")
        }
        (None, Some(_)) => {
            return Err(Error::invalid(
                "temper::workspace",
                "--run requires a workspace",
            ));
        }
        (None, None) => {
            let root = storage::log_root()?;
            let last = fs::read_to_string(root.join("last"))?;
            let id = uuid::Uuid::parse_str(last.trim()).map_err(|_| {
                Error::invalid("temper::logging", "invalid last session identifier")
            })?;
            root.join(id.to_string()).join("events.jsonl")
        }
    };
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(Error::invalid(
            "temper::logging",
            "log is not a regular file",
        ));
    }
    Ok(path)
}

fn bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > limit {
        return Err(Error::invalid(
            "temper::bundle",
            "bundle input is not a bounded regular file",
        ));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(Error::invalid(
            "temper::bundle",
            "bundle input grew beyond budget",
        ));
    }
    Ok(bytes)
}

/// The bundle is a single JSON document, not an archive. Raw logs, candidate
/// source, diagnostic contents, unrestricted argv and environment are excluded.
pub fn bundle(ws: &Workspace, run: &str, output: &Path) -> Result<()> {
    let directory = run_directory(ws, run)?;
    let metadata_path = if directory.join("metadata.json").try_exists()? {
        directory.join("metadata.json")
    } else {
        directory.join("run-start.json")
    };
    let metadata: Value = serde_json::from_slice(&bounded(&metadata_path, 1024 * 1024)?)?;
    let identity = json!({"run_id":metadata["run_id"],"pack_digest":metadata["pack_digest"],
        "candidate_digest":metadata["candidate_digest"],"stage_id":metadata["stage_id"],"status":metadata["status"],"error_code":metadata["error_code"]});
    let mut included = Vec::new();
    let mut evidence = Vec::new();
    for name in [
        "run-start.json",
        "metadata.json",
        "build.log",
        "build.stdout.log",
        "build.stderr.log",
        "build-diagnostics.json",
        "tester.log",
        "tester.stdout.log",
        "tester.stderr.log",
        "request.json",
        "result.json",
        "events.jsonl",
    ] {
        let path = directory.join(name);
        if !path.try_exists()? {
            continue;
        }
        let bytes = bounded(&path, BUNDLE_LIMIT)?;
        evidence.push(json!({"path":name,"bytes":bytes.len(),"sha256":format!("sha256:{:x}",Sha256::digest(&bytes)),"contents_included":false}));
        if name == "result.json" && metadata["validated_result"] == true {
            let result: Value = serde_json::from_slice(&bytes)?;
            if let Some(cases) = result["tests"].as_array() {
                let summaries: Vec<Value> = cases.iter().map(|case| json!({"id":case["id"],"stage_id":case["stage_id"],"status":case["status"],
                    "diagnostic_codes":case["diagnostics"].as_array().map(|items| items.iter().map(|item| item["code"].clone()).collect::<Vec<_>>()).unwrap_or_default()})).collect();
                included.push(json!({"path":"case-summary.json","content":summaries}));
            }
        }
        if name == "build-diagnostics.json" {
            let diagnostics: Vec<Value> = serde_json::from_slice(&bytes)?;
            included.push(json!({"path":"compiler-summary.json","content":diagnostics.iter().map(|diagnostic| json!({
                "code":diagnostic["code"],"severity":diagnostic["severity"],"lesson":diagnostic["lesson"]})).collect::<Vec<_>>()}));
        }
        if name == "events.jsonl" {
            included.push(
                json!({"path":"event-summary.json","content":event_summaries(&bytes)?,
                "capture":"Last 256 records from the current segment; free-form fields omitted."}),
            );
        }
    }
    let value = json!({"schema_version":1,"format":"temper-debug-bundle","identity":identity,"files":included,"evidence":evidence,
        "evidence_root":temper_protocol::native::value(directory.as_os_str()),
        "excluded":["raw output contents","source snapshots","solutions","environment","argv","diagnostic source contents","free-form messages"],
        "capture":"Bounded identity and case summary; original evidence is hash-referenced locally, not exported."});
    let bytes = serde_json::to_vec_pretty(&value)?;
    if bytes.len() as u64 > BUNDLE_LIMIT {
        return Err(Error::invalid(
            "temper::bundle",
            "bundle exceeds 16 MiB budget",
        ));
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(&bytes)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}

fn event_summaries(bytes: &[u8]) -> Result<Vec<Value>> {
    let mut records = std::collections::VecDeque::new();
    for line in bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let event: Value = serde_json::from_slice(line)?;
        let mut summary = serde_json::Map::new();
        for key in [
            "schema_version",
            "timestamp",
            "elapsed_ms",
            "level",
            "target",
            "event",
            "session_id",
            "sequence",
            "command_id",
            "run_id",
            "span_id",
            "parent_span_id",
            "pack_digest",
            "candidate_digest",
        ] {
            if let Some(value) = event.get(key) {
                summary.insert(key.into(), value.clone());
            }
        }
        let mut fields = serde_json::Map::new();
        for key in [
            "case_id",
            "stage_id",
            "status",
            "error_code",
            "outcome",
            "duration_ms",
            "diagnostic_codes",
            "dropped_records",
            "truncated",
        ] {
            if let Some(value) = event["fields"].get(key) {
                fields.insert(key.into(), value.clone());
            }
        }
        summary.insert("fields".into(), Value::Object(fields));
        if records.len() == 256 {
            records.pop_front();
        }
        records.push_back(Value::Object(summary));
    }
    Ok(records.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_export_excludes_secrets_and_free_form_evidence() -> Result<()> {
        let event = json!({"event":"case.outcome","sequence":1,"run_id":"run-one","fields":{
            "case_id":"case-one","status":"fail","message":"seeded-secret","environment":{"TOKEN":"seeded-secret"},
            "stdout":{"content":"seeded-secret"},"sources":[{"content":"seeded-secret"}]}});
        let summaries = event_summaries(&serde_json::to_vec(&event)?)?;
        let exported = serde_json::to_string(&summaries)?;
        assert!(!exported.contains("seeded-secret"));
        assert_eq!(summaries[0]["fields"]["case_id"], "case-one");
        assert_eq!(summaries[0]["fields"]["status"], "fail");
        Ok(())
    }
}
