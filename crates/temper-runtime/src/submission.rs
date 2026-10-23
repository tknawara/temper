//! Exact tested-tree commits, CAS publication and idempotent receipt-based recovery.
mod receipt;
#[cfg(test)]
mod tests;
use crate::{
    Error, Result, git,
    journal::{self, Phase, Record, SubmissionKind},
    runner,
    workspace::{self, Workspace},
};
use receipt::Receipt;
use serde_json::{Value, json};
use std::{fs, path::Path};
use temper_core::GitObjectId;
use temper_protocol::Status;

pub fn submit(ws: &mut Workspace) -> Result<Value> {
    let _span = tracing::info_span!("submit").entered();
    let _lock = workspace::lock(ws)?;
    recover_locked(ws)?;
    if ws.progress.current >= ws.pack.manifest.stages.len() {
        return Err(Error::invalid(
            "temper::complete",
            "exercise is already complete",
        ));
    }
    let state = begin(ws)?;
    let report = runner::run(ws, None)?;
    if report.status != Status::Pass {
        return Ok(
            json!({"status":report.status,"submitted":false,"current":ws.progress.current,"completed":ws.progress.completed,"run":report}),
        );
    }
    if report.pack_digest != ws.project.pack_digest
        || report.stage_id != ws.pack.manifest.stages[ws.progress.current].id
        || report
            .result
            .as_ref()
            .is_none_or(|result| result.status != Status::Pass)
    {
        return Err(Error::invalid(
            "temper::receipt",
            "runner returned mismatched passing receipt",
        ));
    }
    let snapshot = report.run_dir.join("workspace");
    let request = serde_json::from_slice(&fs::read(report.run_dir.join("request.json"))?)?;
    let assistance = workspace::assistance(ws)?;
    let mut progress = ws.progress.clone();
    progress.current = temper_core::advance(progress.current, ws.progress.current, true, true);
    progress.completed.push(report.stage_id.clone());
    progress.assistance[report.stage_id.as_str()] = assistance.clone();
    let receipt = Receipt {
        schema_version: 1,
        submission_id: new_id()?,
        kind: SubmissionKind::Submit,
        parent: state.parent.clone(),
        stage_index: ws.progress.current,
        stage_id: Some(report.stage_id.clone()),
        pack_digest: ws.project.pack_digest.clone(),
        candidate_digest: report.candidate_digest.clone(),
        source_tree: receipt::source_tree(ws, &snapshot)?,
        request: Some(request),
        result: report.result.clone(),
        progress,
        assistance,
        message: format!("temper: complete {}", report.stage_id),
    };
    let (id, commit) = transact(ws, state, &snapshot, receipt)?;
    Ok(
        json!({"status":"pass","submitted":true,"current":ws.progress.current,"completed":ws.progress.completed,"run":report,"submission_id":id,"commit":commit}),
    )
}
pub fn checkpoint(ws: &mut Workspace, message: &str) -> Result<Value> {
    let _span = tracing::info_span!("checkpoint").entered();
    let _lock = workspace::lock(ws)?;
    recover_locked(ws)?;
    let state = begin(ws)?;
    let directory = tempfile::tempdir()?;
    let candidate_digest = workspace::snapshot(ws, directory.path())?;
    let receipt = Receipt {
        schema_version: 1,
        submission_id: new_id()?,
        kind: SubmissionKind::Checkpoint,
        parent: state.parent.clone(),
        stage_index: ws.progress.current,
        stage_id: None,
        pack_digest: ws.project.pack_digest.clone(),
        candidate_digest,
        source_tree: receipt::source_tree(ws, directory.path())?,
        request: None,
        result: None,
        progress: ws.progress.clone(),
        assistance: workspace::assistance(ws)?,
        message: message.to_owned(),
    };
    let (id, commit) = transact(ws, state, directory.path(), receipt)?;
    Ok(
        json!({"status":"pass","current":ws.progress.current,"completed":ws.progress.completed,"checkpoint_id":id,"commit":commit}),
    )
}
struct InitialState {
    parent: GitObjectId,
    reference: String,
    index_fingerprint: String,
    project: Vec<u8>,
    progress: Vec<u8>,
}
fn begin(ws: &Workspace) -> Result<InitialState> {
    let _span = tracing::info_span!("prepare").entered();
    let index_fingerprint = git::index_fingerprint(&ws.root)?;
    let parent = git::head(&ws.root)?;
    let reference = git::reference(&ws.root)?;
    git::require_clean_index(&ws.root, &workspace::selected_paths(ws))?;
    git::output(&ws.root, &["var", "GIT_AUTHOR_IDENT"])?;
    let project = fs::read(ws.root.join(".temper/project.json"))?;
    let progress = fs::read(ws.root.join(".temper/progress.json"))?;
    if project
        != git::blob(
            &ws.root,
            git::BlobRevision::Object(&parent),
            ".temper/project.json",
        )?
        || progress
            != git::blob(
                &ws.root,
                git::BlobRevision::Object(&parent),
                ".temper/progress.json",
            )?
    {
        return Err(Error::invalid(
            "temper::metadata",
            "tracked metadata must be unchanged",
        ));
    }
    if serde_json::from_slice::<workspace::Progress>(&progress)? != ws.progress
        || serde_json::from_slice::<Value>(&project)? != serde_json::to_value(&ws.project)?
    {
        return Err(Error::invalid(
            "temper::stale",
            "exercise state changed since loading; reload before submitting",
        ));
    }
    Ok(InitialState {
        parent,
        reference,
        index_fingerprint,
        project,
        progress,
    })
}
fn revalidate(
    ws: &Workspace,
    state: &InitialState,
    receipt: &Receipt,
    index: &git::IndexLock,
) -> Result<()> {
    if git::head(&ws.root)? != state.parent
        || git::reference(&ws.root)? != state.reference
        || index.fingerprint() != state.index_fingerprint
        || !index.unchanged()?
        || workspace::source_digest(ws)? != receipt.candidate_digest
        || fs::read(ws.root.join(".temper/project.json"))? != state.project
        || fs::read(ws.root.join(".temper/progress.json"))? != state.progress
    {
        return Err(Error::invalid(
            "temper::stale",
            "source, branch, index or metadata changed; rerun submission",
        ));
    }
    Ok(())
}
fn transact(
    ws: &mut Workspace,
    state: InitialState,
    snapshot: &Path,
    receipt: Receipt,
) -> Result<(temper_core::SubmissionId, GitObjectId)> {
    if crate::catalog::digest_tree(snapshot, true)? != receipt.candidate_digest.as_str() {
        return Err(Error::invalid(
            "temper::stale",
            "runner snapshot changed after testing",
        ));
    }
    let index_lock = git::IndexLock::acquire(&ws.root)?;
    revalidate(ws, &state, &receipt, &index_lock)?;
    let path = format!(".temper/submissions/{}.json", receipt.submission_id);
    let mut record = Record {
        id: receipt.submission_id.clone(),
        phase: Phase::Prepared,
        kind: receipt.kind,
        parent: receipt.parent.clone(),
        reference: state.reference.clone(),
        commit: None,
        stage_index: receipt.stage_index,
        receipt_path: path.clone(),
        before_progress: state.progress.clone(),
        after_progress: workspace::json_bytes(&receipt.progress)?,
        receipt: workspace::json_bytes(&receipt)?,
        index_fingerprint: state.index_fingerprint.clone(),
    };
    journal::boundary(ws, &mut record, Phase::Prepared)?;
    // The immutable test snapshot is not modified: metadata lives in a separate staging copy.
    let tree_span = tracing::info_span!("tree").entered();
    let staging = tempfile::tempdir()?;
    crate::catalog::copy_tree(snapshot, staging.path(), true)?;
    workspace::atomic_write(&staging.path().join(".temper/project.json"), &state.project)?;
    workspace::atomic_write(
        &staging.path().join(".temper/progress.json"),
        &record.after_progress,
    )?;
    workspace::atomic_write(&staging.path().join(&path), &record.receipt)?;
    let index = git::Index::new(&ws.root, Some(&state.parent))?;
    let mut paths: Vec<_> = ws
        .project
        .learner_paths
        .iter()
        .map(ToString::to_string)
        .collect();
    paths.extend([
        ".temper/project.json".to_owned(),
        ".temper/progress.json".to_owned(),
        path.clone(),
    ]);
    index.add(staging.path(), &paths)?;
    let tree = index.tree()?;
    drop(tree_span);
    let commit = {
        let _span = tracing::info_span!("commit").entered();
        git::commit(&ws.root, &tree, Some(&state.parent), &receipt.message)?
    };
    // Validate the actual constructed tree, not mutable working files or a hook's claim.
    receipt::validate(ws, &commit, &path)?;
    record.commit = Some(commit.clone());
    journal::boundary(ws, &mut record, Phase::CommitCreated)?;
    revalidate(ws, &state, &receipt, &index_lock)?;
    let reference_span = tracing::info_span!("ref-update").entered();
    git::compare_and_swap(&ws.root, &state.reference, &commit, &state.parent)?;
    journal::boundary(ws, &mut record, Phase::RefUpdated)?;
    let _reference_lock = git::ReferenceLock::acquire(&ws.root)?;
    // Git's CAS takes HEAD.lock itself for the current branch's reflog. Hold
    // our guard only after publication, then recheck branch identity before
    // reconciling local metadata into that branch.
    if git::head(&ws.root)? != commit || git::reference(&ws.root)? != state.reference {
        return Err(Error::invalid(
            "temper::recovery_required",
            "submission was published but the branch moved before local finalization; recovery will inspect its referenced receipt",
        ));
    }
    drop(reference_span);
    let _span = tracing::info_span!("finalize").entered();
    reconcile(ws, &record)?;
    index_lock.finalize(&commit, &paths)?;
    journal::boundary(ws, &mut record, Phase::StateFinalized)?;
    Ok((record.id, commit))
}
fn reconcile(ws: &mut Workspace, record: &Record) -> Result<()> {
    receipt::conditional_write(&ws.root.join(&record.receipt_path), None, &record.receipt)?;
    receipt::conditional_write(
        &ws.root.join(".temper/progress.json"),
        Some(&record.before_progress),
        &record.after_progress,
    )?;
    ws.progress = serde_json::from_slice(&record.after_progress)?;
    Ok(())
}

pub fn recover(ws: &mut Workspace) -> Result<()> {
    let _lock = workspace::lock(ws)?;
    recover_locked(ws)
}
fn recover_locked(ws: &mut Workspace) -> Result<()> {
    let _span = tracing::info_span!("recovery").entered();
    let _reference_lock = git::ReferenceLock::acquire(&ws.root)?;
    // Prepared-but-unpublished and already-finalized crashes can leave an
    // owned index lock without a journal entry that needs index reconciliation.
    git::reclaim_index_lock(&ws.root)?;
    for mut record in journal::pending(ws)? {
        let referenced = if let Some(commit) = &record.commit {
            git::ancestor(
                &ws.root,
                commit,
                &git::branch_head(&ws.root, &record.reference)?,
            )? && git::ancestor(&ws.root, commit, &git::head(&ws.root)?)?
        } else {
            false
        };
        if !referenced {
            record.phase = Phase::StateFinalized;
            journal::save(ws, &record)?;
            crate::observability::event(
                "submission.recovered",
                json!({"submission_id":record.id,"referenced":false}),
            );
            continue;
        }
        let commit = record
            .commit
            .as_ref()
            .ok_or_else(|| Error::invalid("temper::journal", "referenced journal has no commit"))?;
        let receipt = receipt::validate(ws, commit, &record.receipt_path)?;
        if receipt.submission_id != record.id
            || receipt.parent != record.parent
            || receipt.kind != record.kind
            || receipt.stage_index != record.stage_index
            || workspace::json_bytes(&receipt.progress)? != record.after_progress
            || git::blob(
                &ws.root,
                git::BlobRevision::Object(commit),
                &record.receipt_path,
            )? != record.receipt
        {
            return Err(Error::invalid(
                "temper::journal",
                "journal differs from referenced receipt",
            ));
        }
        let head = git::head(&ws.root)?;
        let committed_progress = git::blob(
            &ws.root,
            git::BlobRevision::Object(&head),
            ".temper/progress.json",
        )?;
        if committed_progress == record.after_progress {
            let index = git::IndexLock::acquire(&ws.root)?;
            let mut paths: Vec<_> = ws
                .project
                .learner_paths
                .iter()
                .map(ToString::to_string)
                .collect();
            paths.extend([
                ".temper/progress.json".to_owned(),
                record.receipt_path.clone(),
            ]);
            git::require_compatible_index(&ws.root, &record.parent, &head, &paths)?;
            reconcile(ws, &record)?;
            index.finalize(&head, &paths)?;
        } else if fs::read(ws.root.join(".temper/progress.json"))? == committed_progress {
            ws.progress = serde_json::from_slice(&committed_progress)?;
            validate_completions(ws)?;
        } else {
            return Err(Error::invalid(
                "temper::metadata",
                "newer referenced progress differs from local edits; preserve and reconcile those edits before recovery",
            ));
        }
        record.phase = Phase::StateFinalized;
        journal::save(ws, &record)?;
        crate::observability::event(
            "submission.recovered",
            json!({"submission_id":record.id,"referenced":true,"commit":commit}),
        );
    }
    Ok(())
}

pub(crate) fn validate_completions(ws: &Workspace) -> Result<()> {
    if ws.progress.completed.is_empty() {
        return Ok(());
    }
    let history = git::text(
        &ws.root,
        &[
            "log",
            "--format=%H",
            "--diff-filter=A",
            "--",
            ".temper/submissions",
        ],
    )?;
    let mut completed = std::collections::BTreeSet::new();
    for commit in history.lines() {
        let commit = git::object_id(commit)?;
        let paths = git::output(
            &ws.root,
            &[
                "diff-tree",
                "--no-commit-id",
                "--name-only",
                "-z",
                "--diff-filter=A",
                "-r",
                commit.as_str(),
                "--",
                ".temper/submissions",
            ],
        )?;
        for path in paths.split(|b| *b == 0).filter(|path| !path.is_empty()) {
            let path = std::str::from_utf8(path).map_err(|error| {
                Error::context("temper::receipt", "receipt path is not UTF-8", error)
            })?;
            let receipt = receipt::validate(ws, &commit, path)?;
            match receipt.kind {
                SubmissionKind::Submit => {
                    completed.insert(receipt.stage_index);
                }
                SubmissionKind::Checkpoint => {}
            }
        }
    }
    if (0..ws.progress.current).any(|stage| !completed.contains(&stage)) {
        return Err(Error::invalid(
            "temper::receipt",
            "completed stage has no referenced valid receipt",
        ));
    }
    Ok(())
}

fn new_id() -> Result<temper_core::SubmissionId> {
    uuid::Uuid::new_v4()
        .to_string()
        .parse()
        .map_err(|error| Error::context("temper::submission", "invalid submission identity", error))
}
