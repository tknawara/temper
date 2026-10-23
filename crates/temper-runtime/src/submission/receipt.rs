use crate::{
    Error, Result, catalog, git,
    journal::SubmissionKind,
    workspace::{self, Progress, Workspace},
};
use serde::{Deserialize, Serialize};
use std::{fs, os::unix::fs::PermissionsExt, path::Path};
use temper_core::{CandidateDigest, GitObjectId, PackDigest, StageId, SubmissionId};
use temper_protocol::{Request, TestResult};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    pub schema_version: u32,
    pub submission_id: SubmissionId,
    pub kind: SubmissionKind,
    pub parent: GitObjectId,
    pub stage_index: usize,
    pub stage_id: Option<StageId>,
    pub pack_digest: PackDigest,
    pub candidate_digest: CandidateDigest,
    pub source_tree: GitObjectId,
    pub request: Option<Request>,
    pub result: Option<TestResult>,
    pub progress: Progress,
    pub assistance: serde_json::Value,
    pub message: String,
}
pub(super) fn source_tree(ws: &Workspace, snapshot: &Path) -> Result<GitObjectId> {
    let index = git::Index::new(&ws.root, None)?;
    index.add(
        snapshot,
        &ws.project
            .learner_paths
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
    )?;
    index.tree()
}
fn materialize(ws: &Workspace, commit: &GitObjectId, destination: &Path) -> Result<()> {
    let mut cmd = git::command(&ws.root);
    cmd.args(["ls-tree", "-r", "-z", commit.as_str(), "--"]);
    for path in &ws.project.learner_paths {
        cmd.arg(path.as_str());
    }
    let entries = git::checked(&mut cmd)?;
    for entry in entries.split(|b| *b == 0).filter(|entry| !entry.is_empty()) {
        let entry = std::str::from_utf8(entry).map_err(|error| {
            Error::context("temper::receipt", "Git tree entry is not UTF-8", error)
        })?;
        let (header, path) = entry
            .split_once('\t')
            .ok_or_else(|| Error::invalid("temper::receipt", "invalid Git tree entry"))?;
        let fields: Vec<_> = header.split(' ').collect();
        if fields.len() != 3 || fields[1] != "blob" || !matches!(fields[0], "100644" | "100755") {
            return Err(Error::invalid(
                "temper::receipt",
                "receipt source contains nonregular entries",
            ));
        }
        let object = git::object_id(fields[2])?;
        let relative: temper_core::RelativePath = path
            .parse()
            .map_err(|error| Error::context("temper::receipt", "invalid source path", error))?;
        let target = destination.join(relative.as_str());
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(
            &target,
            git::output(&ws.root, &["cat-file", "blob", object.as_str()])?,
        )?;
        fs::set_permissions(
            target,
            fs::Permissions::from_mode(if fields[0] == "100755" { 0o755 } else { 0o644 }),
        )?;
    }
    Ok(())
}
pub(super) fn validate(
    ws: &Workspace,
    commit: &GitObjectId,
    receipt_path: &str,
) -> Result<Receipt> {
    let bytes = git::blob(&ws.root, git::BlobRevision::Object(commit), receipt_path)?;
    let receipt: Receipt = serde_json::from_slice(&bytes)?;
    if receipt.schema_version != 1
        || receipt.pack_digest != ws.project.pack_digest
        || receipt_path != format!(".temper/submissions/{}.json", receipt.submission_id)
    {
        return Err(Error::invalid(
            "temper::receipt",
            "receipt identity mismatch",
        ));
    }
    let project: workspace::Project = serde_json::from_slice(&git::blob(
        &ws.root,
        git::BlobRevision::Object(commit),
        ".temper/project.json",
    )?)?;
    if serde_json::to_value(project)? != serde_json::to_value(&ws.project)? {
        return Err(Error::invalid(
            "temper::receipt",
            "committed project differs from pinned exercise",
        ));
    }
    let parent = git::parent(&ws.root, commit)?;
    if parent != receipt.parent {
        return Err(Error::invalid(
            "temper::receipt",
            "receipt parent differs from commit parent",
        ));
    }
    let source = tempfile::tempdir()?;
    materialize(ws, commit, source.path())?;
    if source_tree(ws, source.path())? != receipt.source_tree
        || catalog::digest_tree(source.path(), true)? != receipt.candidate_digest.as_str()
    {
        return Err(Error::invalid(
            "temper::receipt",
            "committed source is not the tested snapshot",
        ));
    }
    let committed_progress: Progress = serde_json::from_slice(&git::blob(
        &ws.root,
        git::BlobRevision::Object(commit),
        ".temper/progress.json",
    )?)?;
    if committed_progress != receipt.progress {
        return Err(Error::invalid(
            "temper::receipt",
            "receipt progress differs from committed progress",
        ));
    }
    let before: Progress = serde_json::from_slice(&git::blob(
        &ws.root,
        git::BlobRevision::Object(&parent),
        ".temper/progress.json",
    )?)?;
    if !before.assistance.is_object()
        || before.schema_version != 1
        || before.current != before.completed.len()
        || before.current != receipt.stage_index
    {
        return Err(Error::invalid(
            "temper::receipt",
            "receipt stage differs from parent",
        ));
    }
    match receipt.kind {
        SubmissionKind::Submit => validate_submission(ws, &receipt, &before)?,
        SubmissionKind::Checkpoint => {
            if before != receipt.progress
                || receipt.stage_id.is_some()
                || receipt.result.is_some()
                || receipt.request.is_some()
            {
                return Err(Error::invalid(
                    "temper::receipt",
                    "checkpoint cannot advance progress or contain test evidence",
                ));
            }
        }
    }
    Ok(receipt)
}
fn validate_submission(ws: &Workspace, receipt: &Receipt, before: &Progress) -> Result<()> {
    let request = receipt
        .request
        .as_ref()
        .ok_or_else(|| Error::invalid("temper::receipt", "missing request"))?;
    let result = receipt
        .result
        .as_ref()
        .ok_or_else(|| Error::invalid("temper::receipt", "missing passing result"))?;
    let stage = ws
        .pack
        .manifest
        .stages
        .get(receipt.stage_index)
        .ok_or_else(|| Error::invalid("temper::receipt", "invalid stage"))?;
    if receipt.stage_id.as_ref() != Some(&stage.id)
        || request.candidate_digest != receipt.candidate_digest
        || request.pack_digest != receipt.pack_digest
        || request.stage_ids
            != ws.pack.manifest.stages[..=receipt.stage_index]
                .iter()
                .map(|stage| stage.id.clone())
                .collect::<Vec<_>>()
    {
        return Err(Error::invalid(
            "temper::receipt",
            "receipt test identities mismatch",
        ));
    }
    let parsed =
        temper_protocol::parse_result(&serde_json::to_vec(result)?, request, &ws.pack.manifest)?;
    if parsed.status != temper_protocol::Status::Pass {
        return Err(Error::invalid("temper::receipt", "receipt did not pass"));
    }
    let mut expected = before.clone();
    expected.current = temper_core::advance(before.current, receipt.stage_index, true, true);
    expected.completed.push(stage.id.clone());
    expected.assistance[stage.id.as_str()] = receipt.assistance.clone();
    if expected != receipt.progress {
        return Err(Error::invalid(
            "temper::receipt",
            "receipt does not represent one stage advancement",
        ));
    }
    Ok(())
}

pub(super) fn conditional_write(path: &Path, before: Option<&[u8]>, after: &[u8]) -> Result<()> {
    workspace::reject_symlink(path)?;
    match fs::read(path) {
        Ok(current) if current == after => Ok(()),
        Ok(current) if before == Some(current.as_slice()) => workspace::atomic_write(path, after),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && before.is_none() => {
            workspace::atomic_write(path, after)
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Err(Error::invalid(
            "temper::metadata",
            format!(
                "preserving newer metadata edit at {}; restore it to the recorded parent or commit before recovery",
                path.display()
            ),
        )),
    }
}
