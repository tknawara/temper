use super::*;
use crate::{
    catalog::Pack,
    workspace::{Progress, Project},
};
use std::{path::PathBuf, process::Command};
use temper_protocol::{CaseResult, Request, TestResult};

fn fixture(root: &Path) -> Result<Workspace> {
    fs::create_dir_all(root)?;
    let manifest = serde_json::from_value(json!({
        "schema_version":1,"id":"transaction-fixture","version":"1.0.0","title":"Transactions","summary":"Boundary fixture","platform":"linux","sources":"sources.json",
        "tester":{"argv":["true"],"timeout_seconds":1},
        "profiles":{"test":{"starter":"starter","build":["true"],"run":["true"],"validation":"required"}},
        "stages":[{"id":"first","title":"First","minutes":1,"requires":[],"spec":"spec.md","hints":"hints.md","explanation":"explanation.md","tests":["first.case"],"solutions":{"test":"solution"},"page":"page.html","diagram":"diagram.svg"}],
        "mutants":[],"author_checks":[]
    }))?;
    let pack = Pack {
        root: root.join("pack"),
        manifest,
        digest: format!("sha256:{}", "0".repeat(64))
            .parse()
            .map_err(|e| Error::invalid("test", format!("{e}")))?,
    };
    let project = Project {
        schema_version: 1,
        pack_id: pack.manifest.id.clone(),
        pack_version: "1.0.0".into(),
        pack_digest: pack.digest.clone(),
        profile: "test".into(),
        learner_paths: vec![
            "source.txt"
                .parse()
                .map_err(|e| Error::invalid("test", format!("{e}")))?,
        ],
    };
    let progress = Progress {
        schema_version: 1,
        current: 0,
        completed: Vec::new(),
        assistance: json!({}),
    };
    let ws = Workspace {
        root: root.to_path_buf(),
        project,
        progress,
        pack,
    };
    fs::write(root.join("source.txt"), "original\n")?;
    workspace::atomic_write(
        &root.join(".temper/project.json"),
        &workspace::json_bytes(&ws.project)?,
    )?;
    workspace::atomic_write(
        &root.join(".temper/progress.json"),
        &workspace::json_bytes(&ws.progress)?,
    )?;
    fs::write(root.join(".gitignore"), "/.temper/local/\n")?;
    git::output(root, &["init", "--initial-branch=main", "."])?;
    git::output(root, &["config", "user.name", "Temper Test"])?;
    git::output(root, &["config", "user.email", "temper@example.invalid"])?;
    let index = git::Index::new(root, None)?;
    let paths = vec![
        "source.txt".into(),
        ".temper/project.json".into(),
        ".temper/progress.json".into(),
        ".gitignore".into(),
    ];
    index.add(root, &paths)?;
    let commit = git::commit(root, &index.tree()?, None, "initial")?;
    git::output(root, &["update-ref", "HEAD", commit.as_str()])?;
    git::IndexLock::acquire(root)?.finalize(&commit, &paths)?;
    Ok(ws)
}
fn passed_receipt(ws: &Workspace, snapshot: &Path, parent: &GitObjectId) -> Result<Receipt> {
    let candidate_digest: temper_core::CandidateDigest =
        crate::catalog::digest_tree(snapshot, true)?
            .parse()
            .map_err(|e| Error::invalid("test", format!("{e}")))?;
    let stage = ws.pack.manifest.stages[0].id.clone();
    let request = Request {
        schema_version: 1,
        run_id: uuid::Uuid::new_v4()
            .to_string()
            .parse()
            .map_err(|e| Error::invalid("test", format!("{e}")))?,
        pack_digest: ws.project.pack_digest.clone(),
        candidate_digest: candidate_digest.clone(),
        stage_ids: vec![stage.clone()],
        test_ids: vec!["first.case".into()],
        candidate_argv: vec!["candidate".into()],
        run_dir: snapshot.to_owned(),
    };
    let result = TestResult {
        schema_version: 1,
        run_id: request.run_id.clone(),
        pack_digest: request.pack_digest.clone(),
        candidate_digest: request.candidate_digest.clone(),
        stage_ids: request.stage_ids.clone(),
        status: Status::Pass,
        tests: vec![CaseResult {
            id: "first.case".into(),
            stage_id: stage.clone(),
            status: Status::Pass,
            message: "passed".into(),
            diagnostics: vec![],
        }],
        duration_ms: 1,
    };
    let mut progress = ws.progress.clone();
    progress.current = 1;
    progress.completed.push(stage.clone());
    progress.assistance[stage.as_str()] = json!({});
    Ok(Receipt {
        schema_version: 1,
        submission_id: new_id()?,
        kind: SubmissionKind::Submit,
        parent: parent.clone(),
        stage_index: 0,
        stage_id: Some(stage),
        pack_digest: ws.project.pack_digest.clone(),
        candidate_digest,
        source_tree: receipt::source_tree(ws, snapshot)?,
        request: Some(request),
        result: Some(result),
        progress,
        assistance: json!({}),
        message: "complete first".into(),
    })
}
fn prepared(ws: &Workspace) -> Result<(InitialState, tempfile::TempDir, Receipt)> {
    let state = begin(ws)?;
    let snapshot = tempfile::tempdir()?;
    workspace::snapshot(ws, snapshot.path())?;
    let receipt = passed_receipt(ws, snapshot.path(), &state.parent)?;
    Ok((state, snapshot, receipt))
}

#[test]
fn exact_tree_and_unrelated_staged_edits_are_preserved() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut ws = fixture(dir.path())?;
    fs::write(ws.root.join("unrelated.txt"), "staged\n")?;
    git::output(&ws.root, &["add", "--", "unrelated.txt"])?;
    fs::write(ws.root.join("unrelated.txt"), "newer unstaged\n")?;
    fs::write(ws.root.join("source.txt"), "tested\n")?;
    let (state, snapshot, receipt) = prepared(&ws)?;
    let (id, commit) = transact(&mut ws, state, snapshot.path(), receipt)?;
    assert_eq!(ws.progress.current, 1);
    assert_eq!(
        git::blob(&ws.root, git::BlobRevision::Object(&commit), "source.txt")?,
        b"tested\n"
    );
    assert!(
        git::blob(
            &ws.root,
            git::BlobRevision::Object(&commit),
            "unrelated.txt"
        )
        .is_err()
    );
    assert_eq!(
        git::blob(&ws.root, git::BlobRevision::Index, "unrelated.txt")?,
        b"staged\n"
    );
    assert_eq!(
        fs::read(ws.root.join("unrelated.txt"))?,
        b"newer unstaged\n"
    );
    let receipt_bytes = git::blob(
        &ws.root,
        git::BlobRevision::Object(&commit),
        &format!(".temper/submissions/{id}.json"),
    )?;
    assert!(!String::from_utf8_lossy(&receipt_bytes).contains(commit.as_str()));
    recover(&mut ws)?;
    recover(&mut ws)?;
    assert_eq!(ws.progress.current, 1);
    validate_completions(&ws)?;
    Ok(())
}
#[test]
fn source_head_index_and_symlink_changes_are_rejected() -> Result<()> {
    for changed in ["source", "head", "index", "symlink"] {
        let dir = tempfile::tempdir()?;
        let mut ws = fixture(dir.path())?;
        let (state, snapshot, receipt) = prepared(&ws)?;
        let original = state.parent.clone();
        match changed {
            "source" => fs::write(ws.root.join("source.txt"), "new editor bytes")?,
            "head" => {
                let tree = git::Index::new(&ws.root, Some(&original))?.tree()?;
                let commit = git::commit(&ws.root, &tree, Some(&original), "external")?;
                git::output(
                    &ws.root,
                    &[
                        "update-ref",
                        "refs/heads/main",
                        commit.as_str(),
                        original.as_str(),
                    ],
                )?;
            }
            "index" => fs::write(ws.root.join(".git/index"), b"external invalid index bytes")?,
            _ => {
                fs::remove_file(ws.root.join("source.txt"))?;
                std::os::unix::fs::symlink("/etc/passwd", ws.root.join("source.txt"))?;
            }
        }
        assert!(transact(&mut ws, state, snapshot.path(), receipt).is_err());
        assert_eq!(ws.progress.current, 0);
        if changed != "head" {
            assert_eq!(git::head(&ws.root)?, original);
        }
    }
    Ok(())
}
#[test]
fn staged_learner_changes_and_foreign_locks_are_untouched() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = fixture(dir.path())?;
    fs::write(ws.root.join("source.txt"), "staged source")?;
    git::output(&ws.root, &["add", "--", "source.txt"])?;
    let index = fs::read(ws.root.join(".git/index"))?;
    assert!(begin(&ws).is_err());
    assert_eq!(fs::read(ws.root.join(".git/index"))?, index);
    fs::write(ws.root.join(".git/index.lock"), "foreign lock")?;
    assert!(git::IndexLock::acquire(&ws.root).is_err());
    assert_eq!(fs::read(ws.root.join(".git/index.lock"))?, b"foreign lock");
    Ok(())
}
#[test]
fn all_journal_boundaries_recover_once() -> Result<()> {
    for phase in [
        "prepared",
        "commit-created",
        "ref-updated",
        "state-finalized",
    ] {
        let dir = tempfile::tempdir()?;
        let status = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "submission::tests::injected_child",
                "--nocapture",
            ])
            .env("TEMPER_TRANSACTION_TEST_ROOT", dir.path())
            .env("TEMPER_FAILPOINT", phase)
            .status()?;
        assert!(status.success(), "child boundary {phase} failed");
    }
    Ok(())
}
#[test]
fn injected_child() -> Result<()> {
    let Some(root) = std::env::var_os("TEMPER_TRANSACTION_TEST_ROOT") else {
        return Ok(());
    };
    let root = PathBuf::from(root);
    let mut ws = fixture(&root)?;
    let phase =
        std::env::var("TEMPER_FAILPOINT").map_err(|e| Error::invalid("test", e.to_string()))?;
    let parent = git::head(&root)?;
    let (state, snapshot, receipt) = prepared(&ws)?;
    let error = transact(&mut ws, state, snapshot.path(), receipt)
        .err()
        .ok_or_else(|| Error::invalid("test", "failpoint did not interrupt"))?;
    assert_eq!(error.code(), "temper::interrupted");
    fs::write(
        root.join("source.txt"),
        "new editor work after interruption",
    )?;
    fs::write(root.join("unrelated.txt"), "staged after interruption")?;
    git::output(&root, &["add", "--", "unrelated.txt"])?;
    fs::write(root.join("unrelated.txt"), "newer unrelated edit")?;
    recover(&mut ws)?;
    let after = git::head(&root)?;
    recover(&mut ws)?;
    assert_eq!(git::head(&root)?, after);
    let referenced = matches!(phase.as_str(), "ref-updated" | "state-finalized");
    assert_eq!(ws.progress.current, usize::from(referenced));
    assert_eq!(after != parent, referenced);
    assert_eq!(
        fs::read(root.join("source.txt"))?,
        b"new editor work after interruption"
    );
    assert_eq!(
        git::blob(&root, git::BlobRevision::Index, "unrelated.txt")?,
        b"staged after interruption"
    );
    assert_eq!(
        fs::read(root.join("unrelated.txt"))?,
        b"newer unrelated edit"
    );
    assert!(journal::pending(&ws)?.is_empty());
    validate_completions(&ws)?;
    Ok(())
}
#[test]
fn failed_receipt_and_unreferenced_commit_never_advance() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut ws = fixture(dir.path())?;
    let parent = git::head(&ws.root)?;
    let (state, snapshot, mut receipt) = prepared(&ws)?;
    receipt
        .result
        .as_mut()
        .ok_or_else(|| Error::invalid("test", "missing result"))?
        .status = Status::Fail;
    assert!(transact(&mut ws, state, snapshot.path(), receipt).is_err());
    recover(&mut ws)?;
    recover(&mut ws)?;
    assert_eq!(ws.progress.current, 0);
    assert_eq!(git::head(&ws.root)?, parent);
    Ok(())
}
#[test]
fn checkpoint_never_completes_and_local_database_is_disposable() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut ws = fixture(dir.path())?;
    fs::write(ws.root.join("source.txt"), "checkpoint")?;
    let value = checkpoint(&mut ws, "work in progress")?;
    assert_eq!(value["status"], "pass");
    assert_eq!(ws.progress.current, 0);
    let stage = ws.pack.manifest.stages[0].id.clone();
    workspace::note(&ws, "remember this")?;
    workspace::record_event(&ws, "hint", &stage, &json!({"level":2}))?;
    workspace::record_event(&ws, "solution", &stage, &json!({}))?;
    assert_eq!(workspace::last_note(&ws)?.as_deref(), Some("remember this"));
    assert_eq!(workspace::assistance(&ws)?["hint_level"], 2);
    assert_eq!(workspace::assistance(&ws)?["solution_revealed"], true);
    fs::remove_dir_all(ws.root.join(".temper/local"))?;
    recover(&mut ws)?;
    assert_eq!(ws.progress.current, 0);
    assert!(workspace::events(&ws)?.is_empty());
    Ok(())
}

#[test]
fn a_clone_restores_completion_from_tracked_receipts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut original = fixture(&dir.path().join("original"))?;
    let (state, snapshot, receipt) = prepared(&original)?;
    transact(&mut original, state, snapshot.path(), receipt)?;
    let clone = dir.path().join("clone");
    let mut command = git::command(dir.path());
    command
        .arg("clone")
        .arg("--")
        .arg(&original.root)
        .arg(&clone);
    git::checked(&mut command)?;
    assert!(!clone.join(".temper/local").exists());
    let mut restored = Workspace {
        root: clone.clone(),
        project: serde_json::from_slice(&fs::read(clone.join(".temper/project.json"))?)?,
        progress: serde_json::from_slice(&fs::read(clone.join(".temper/progress.json"))?)?,
        pack: original.pack,
    };
    recover(&mut restored)?;
    validate_completions(&restored)?;
    assert_eq!(restored.progress.current, 1);
    assert!(workspace::events(&restored)?.is_empty());
    Ok(())
}

#[test]
fn snapshot_rejects_nested_symlinks_and_preserves_executable_bits() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir()?;
    let mut ws = fixture(dir.path())?;
    fs::set_permissions(
        ws.root.join("source.txt"),
        fs::Permissions::from_mode(0o755),
    )?;
    let snapshot = tempfile::tempdir()?;
    workspace::snapshot(&ws, snapshot.path())?;
    assert_eq!(
        fs::metadata(snapshot.path().join("source.txt"))?
            .permissions()
            .mode()
            & 0o111,
        0o111
    );
    fs::create_dir(ws.root.join("src"))?;
    ws.project.learner_paths.push(
        "src"
            .parse()
            .map_err(|e| Error::invalid("test", format!("{e}")))?,
    );
    std::os::unix::fs::symlink("/etc/passwd", ws.root.join("src/escape"))?;
    assert!(workspace::snapshot(&ws, tempfile::tempdir()?.path()).is_err());
    Ok(())
}

#[test]
fn dead_process_git_locks_are_reclaimed_without_touching_user_bytes() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let status = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "submission::tests::orphan_lock_child",
            "--nocapture",
        ])
        .env("TEMPER_ORPHAN_LOCK_ROOT", directory.path())
        .status()?;
    assert_eq!(status.code(), Some(77));
    assert!(directory.path().join(".git/index.lock").exists());
    assert!(directory.path().join(".git/HEAD.lock").exists());
    let index = git::IndexLock::acquire(directory.path())?;
    let reference = git::ReferenceLock::acquire(directory.path())?;
    drop(reference);
    drop(index);
    assert!(!directory.path().join(".git/index.lock").exists());
    assert!(!directory.path().join(".git/HEAD.lock").exists());
    assert_eq!(
        fs::read(directory.path().join("source.txt"))?,
        b"original\n"
    );
    Ok(())
}

#[test]
fn orphan_lock_child() -> Result<()> {
    let Some(root) = std::env::var_os("TEMPER_ORPHAN_LOCK_ROOT") else {
        return Ok(());
    };
    let workspace = fixture(Path::new(&root))?;
    let _index = git::IndexLock::acquire(&workspace.root)?;
    let _reference = git::ReferenceLock::acquire(&workspace.root)?;
    std::process::exit(77);
}

#[test]
fn receipt_and_journal_reject_unknown_kinds_and_malformed_objects() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = fixture(dir.path())?;
    let (state, _snapshot, receipt) = prepared(&ws)?;
    let value = serde_json::to_value(&receipt)?;
    for (field, invalid) in [
        ("kind", json!("finish")),
        ("parent", json!("HEAD")),
        ("source_tree", json!("a".repeat(41))),
    ] {
        let mut malformed = value.clone();
        malformed[field] = invalid;
        assert!(serde_json::from_value::<Receipt>(malformed).is_err());
    }
    let record = Record {
        id: receipt.submission_id.clone(),
        phase: Phase::Prepared,
        kind: receipt.kind,
        parent: state.parent,
        reference: state.reference,
        commit: None,
        stage_index: receipt.stage_index,
        receipt_path: format!(".temper/submissions/{}.json", receipt.submission_id),
        before_progress: state.progress,
        after_progress: workspace::json_bytes(&receipt.progress)?,
        receipt: workspace::json_bytes(&receipt)?,
        index_fingerprint: state.index_fingerprint,
    };
    let mut malformed = serde_json::to_value(record)?;
    malformed["kind"] = json!("finish");
    assert!(serde_json::from_value::<Record>(malformed).is_err());
    Ok(())
}

#[test]
fn checkpoint_rejects_submission_payload_without_publishing() -> Result<()> {
    for payload in ["stage", "request", "result", "progress"] {
        let dir = tempfile::tempdir()?;
        let mut ws = fixture(dir.path())?;
        let parent = git::head(&ws.root)?;
        let (state, snapshot, mut receipt) = prepared(&ws)?;
        receipt.kind = SubmissionKind::Checkpoint;
        if payload != "stage" {
            receipt.stage_id = None;
        }
        if payload != "request" {
            receipt.request = None;
        }
        if payload != "result" {
            receipt.result = None;
        }
        if payload != "progress" {
            receipt.progress = ws.progress.clone();
        }
        assert!(
            transact(&mut ws, state, snapshot.path(), receipt).is_err(),
            "{payload}"
        );
        recover(&mut ws)?;
        assert_eq!(git::head(&ws.root)?, parent);
        assert_eq!(ws.progress.current, 0);
    }
    Ok(())
}

#[test]
fn native_repository_paths_preserve_bytes_through_transactions() -> Result<()> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let directory = tempfile::tempdir()?;
    let root = directory
        .path()
        .join(OsString::from_vec(b"repo-\xff \n".to_vec()));
    let mut ws = fixture(&root)?;
    assert_eq!(git::path(&root, &["rev-parse", "--show-toplevel"])?, root);
    assert_eq!(
        git::path(
            &root,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"]
        )?,
        root.join(".git/index"),
    );
    let (state, snapshot, receipt) = prepared(&ws)?;
    let (_, commit) = transact(&mut ws, state, snapshot.path(), receipt)?;
    assert_eq!(git::head(&root)?, commit);
    recover(&mut ws)?;
    validate_completions(&ws)?;
    assert_eq!(ws.progress.current, 1);
    Ok(())
}

#[test]
fn admitted_workspace_loads_and_recovers_native_paths() -> Result<()> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let directory = tempfile::tempdir()?;
    let root = directory
        .path()
        .join(OsString::from_vec(b"workspace-\xff \n".to_vec()));
    let status = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "submission::tests::native_workspace_child",
            "--nocapture",
        ])
        .env("TEMPER_NATIVE_WORKSPACE_ROOT", &root)
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env("GIT_AUTHOR_NAME", "Temper Test")
        .env("GIT_AUTHOR_EMAIL", "temper@example.invalid")
        .env("GIT_COMMITTER_NAME", "Temper Test")
        .env("GIT_COMMITTER_EMAIL", "temper@example.invalid")
        .status()?;
    assert!(status.success());
    Ok(())
}

#[test]
fn native_workspace_child() -> Result<()> {
    let Some(root) = std::env::var_os("TEMPER_NATIVE_WORKSPACE_ROOT") else {
        return Ok(());
    };
    let root = PathBuf::from(root);
    let source = root.join("catalog");
    crate::catalog::copy_tree(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/packs/binary-cli/0.1.0"),
        &source,
        false,
    )?;
    let pack = crate::catalog::register(&source)?
        .into_iter()
        .next()
        .ok_or_else(|| Error::invalid("test", "catalog has no pack"))?;
    let profile = pack
        .manifest()
        .profiles
        .keys()
        .next()
        .ok_or_else(|| Error::invalid("test", "pack has no profile"))?
        .clone();
    let mut ws = workspace::start(pack, &profile, &root.join("exercise \n"))?;
    checkpoint(&mut ws, "native-path checkpoint")?;
    let restored = workspace::load(ws.root())?;
    assert_eq!(restored.root(), ws.root());
    assert_eq!(restored.project().pack_digest, ws.project().pack_digest);
    assert_eq!(restored.progress(), ws.progress());
    Ok(())
}
