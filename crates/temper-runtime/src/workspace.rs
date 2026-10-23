//! Dedicated exercise repositories and declared learner-source snapshots.
mod storage;
use crate::{Error, Result, catalog, git};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
pub(crate) use storage::connection;
pub use storage::{assistance, events, last_note, note, record_event};
use temper_core::{CandidateDigest, PackDigest, PackId, RelativePath, StageId};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub schema_version: u32,
    pub pack_id: PackId,
    pub pack_version: String,
    pub pack_digest: PackDigest,
    pub profile: String,
    pub learner_paths: Vec<RelativePath>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    pub schema_version: u32,
    pub current: usize,
    pub completed: Vec<StageId>,
    pub assistance: serde_json::Value,
}
pub struct Workspace {
    pub(crate) root: PathBuf,
    pub(crate) project: Project,
    pub(crate) progress: Progress,
    pub(crate) pack: catalog::Pack,
}
impl Workspace {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn progress(&self) -> &Progress {
        &self.progress
    }

    pub fn pack(&self) -> &catalog::Pack {
        &self.pack
    }
}
pub struct WorkspaceLock {
    file: File,
}
impl Drop for WorkspaceLock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.file);
    }
}

pub fn lock(ws: &Workspace) -> Result<WorkspaceLock> {
    let local = local_dir(ws)?;
    let path = local.join("lock");
    reject_symlink(&path)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    // Serialize brief recovery/resume contention without waiting indefinitely
    // behind another attempt, and keep lock waits responsive to Ctrl-C.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if crate::process::is_cancelled() {
            return Err(Error::invalid(
                "temper::cancellation",
                "cancelled while waiting for the exercise lock",
            ));
        }
        match file.try_lock_exclusive() {
            Ok(()) => break,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => {
                return Err(Error::invalid(
                    "temper::locked",
                    format!("exercise is in use: {error}"),
                ));
            }
        }
    }
    Ok(WorkspaceLock { file })
}
pub(crate) fn local_dir(ws: &Workspace) -> Result<PathBuf> {
    let metadata = ws.root.join(".temper");
    reject_symlink(&metadata)?;
    let local = metadata.join("local");
    reject_symlink(&local)?;
    fs::create_dir_all(&local)?;
    Ok(local)
}
pub(crate) fn reject_symlink(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(Error::invalid(
            "temper::path",
            format!("symlink rejected: {}", path.display()),
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    reject_symlink(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| Error::invalid("temper::path", "file has no parent"))?;
    reject_symlink(parent)?;
    fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|e| e.error)?;
    File::open(parent)?.sync_all()?;
    Ok(())
}
pub(crate) fn json_bytes(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}
pub(crate) fn selected_paths(ws: &Workspace) -> Vec<String> {
    let mut paths: Vec<_> = ws
        .project
        .learner_paths
        .iter()
        .map(ToString::to_string)
        .collect();
    paths.extend([
        ".temper/project.json".to_owned(),
        ".temper/progress.json".to_owned(),
        ".temper/submissions".to_owned(),
    ]);
    paths
}

pub fn start(pack: catalog::Pack, profile: &str, dir: &Path) -> Result<Workspace> {
    let starter = pack
        .manifest
        .profiles
        .get(profile)
        .ok_or_else(|| Error::invalid("temper::profile", format!("unknown profile {profile}")))?
        .starter
        .clone();
    if dir.exists() && fs::read_dir(dir)?.next().is_some() {
        return Err(Error::invalid(
            "temper::directory",
            "start requires an empty dedicated directory",
        ));
    }
    reject_symlink(dir)?;
    fs::create_dir_all(dir)?;
    let root = fs::canonicalize(dir)?;
    catalog::copy_tree(&pack.root.join(starter.as_str()), &root, true)?;
    let mut learner_paths = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| Error::invalid("temper::path", "starter path is not UTF-8"))?;
        if name == ".git" || name == ".temper" {
            return Err(Error::invalid(
                "temper::path",
                "starter contains reserved metadata",
            ));
        }
        if name != ".gitignore" {
            learner_paths.push(
                name.parse().map_err(|error| {
                    Error::context("temper::path", "invalid starter path", error)
                })?,
            );
        }
    }
    learner_paths.sort();
    if learner_paths.is_empty() {
        return Err(Error::invalid(
            "temper::profile",
            "starter has no learner source",
        ));
    }
    let project = Project {
        schema_version: 1,
        pack_id: pack.manifest.id.clone(),
        pack_version: pack.manifest.version.clone(),
        pack_digest: pack.digest.clone(),
        profile: profile.to_owned(),
        learner_paths,
    };
    let progress = Progress {
        schema_version: 1,
        current: 0,
        completed: Vec::new(),
        assistance: serde_json::json!({}),
    };
    let ws = Workspace {
        root,
        project,
        progress,
        pack,
    };
    atomic_write(
        &ws.root.join(".temper/project.json"),
        &json_bytes(&ws.project)?,
    )?;
    atomic_write(
        &ws.root.join(".temper/progress.json"),
        &json_bytes(&ws.progress)?,
    )?;
    let ignore = ws.root.join(".gitignore");
    let mut ignores = if ignore.exists() {
        fs::read(&ignore)?
    } else {
        Vec::new()
    };
    ignores.extend_from_slice(b"\n/.temper/local/\n/target/\n/__pycache__/\n*.pyc\n");
    atomic_write(&ignore, &ignores)?;
    git::output(&ws.root, &["init", "--initial-branch=main", "."])?;
    git::output(&ws.root, &["var", "GIT_AUTHOR_IDENT"])?;
    let index = git::Index::new(&ws.root, None)?;
    let mut paths = selected_paths(&ws);
    paths.push(".gitignore".to_owned());
    index.add(&ws.root, &paths)?;
    let commit = git::commit(&ws.root, &index.tree()?, None, "temper: start exercise\n")?;
    git::output(&ws.root, &["update-ref", "HEAD", commit.as_str(), ""])?;
    git::IndexLock::acquire(&ws.root)?.finalize(&commit, &paths)?;
    storage::connection(&ws)?;
    Ok(ws)
}

pub fn load(path: &Path) -> Result<Workspace> {
    let path = fs::canonicalize(path)?;
    let root = git::path(&path, &["rev-parse", "--show-toplevel"])?;
    reject_symlink(&root.join(".temper"))?;
    let project_path = root.join(".temper/project.json");
    let progress_path = root.join(".temper/progress.json");
    reject_symlink(&project_path)?;
    reject_symlink(&progress_path)?;
    let project: Project = serde_json::from_slice(&fs::read(&project_path)?)?;
    let progress: Progress = serde_json::from_slice(&fs::read(&progress_path)?)?;
    if project.schema_version != 1 || progress.schema_version != 1 {
        return Err(Error::invalid(
            "temper::schema",
            "unsupported exercise schema",
        ));
    }
    let pack = catalog::pinned(&project.pack_digest).map_err(|error| {
        Error::context(
            "temper::pack",
            "required pinned pack unavailable; register its catalogue",
            error,
        )
    })?;
    if pack.manifest.id != project.pack_id
        || pack.manifest.version != project.pack_version
        || !pack.manifest.profiles.contains_key(&project.profile)
    {
        return Err(Error::invalid(
            "temper::pack",
            "tracked exercise identity does not match pinned pack",
        ));
    }
    let mut ws = Workspace {
        root,
        project,
        progress,
        pack,
    };
    validate_paths(&ws)?;
    crate::submission::recover(&mut ws)?;
    let tracked_project: Project = serde_json::from_slice(&git::blob(
        &ws.root,
        git::BlobRevision::Head,
        ".temper/project.json",
    )?)?;
    let tracked_progress: Progress = serde_json::from_slice(&git::blob(
        &ws.root,
        git::BlobRevision::Head,
        ".temper/progress.json",
    )?)?;
    if serde_json::to_value(tracked_project)? != serde_json::to_value(&ws.project)?
        || tracked_progress != ws.progress
    {
        return Err(Error::invalid(
            "temper::metadata",
            "tracked metadata has uncommitted changes",
        ));
    }
    if !ws.progress.assistance.is_object()
        || ws.progress.current != ws.progress.completed.len()
        || ws.progress.current > ws.pack.manifest.stages.len()
        || ws
            .progress
            .completed
            .iter()
            .zip(&ws.pack.manifest.stages)
            .any(|(done, stage)| done != &stage.id)
    {
        return Err(Error::invalid(
            "temper::progress",
            "tracked stage progression is inconsistent",
        ));
    }
    crate::submission::validate_completions(&ws)?;
    Ok(ws)
}
fn validate_paths(ws: &Workspace) -> Result<()> {
    if ws.project.learner_paths.is_empty() {
        return Err(Error::invalid("temper::path", "no declared learner paths"));
    }
    let mut unique = std::collections::BTreeSet::new();
    for path in &ws.project.learner_paths {
        if path.as_str().contains('/')
            || matches!(path.as_str(), ".git" | ".temper" | ".gitignore")
            || !unique.insert(path.as_str())
        {
            return Err(Error::invalid(
                "temper::path",
                "invalid or overlapping learner paths",
            ));
        }
    }
    Ok(())
}
pub fn snapshot(ws: &Workspace, dest: &Path) -> Result<CandidateDigest> {
    validate_paths(ws)?;
    if dest.exists() && fs::read_dir(dest)?.next().is_some() {
        return Err(Error::invalid(
            "temper::snapshot",
            "snapshot destination must be empty",
        ));
    }
    reject_symlink(dest)?;
    fs::create_dir_all(dest)?;
    for relative in &ws.project.learner_paths {
        let source = ws.root.join(relative.as_str());
        reject_symlink(&source)?;
        match fs::symlink_metadata(&source) {
            Ok(metadata) if metadata.is_dir() => {
                catalog::copy_tree(&source, &dest.join(relative.as_str()), true)?
            }
            Ok(metadata) if metadata.is_file() => {
                fs::copy(&source, dest.join(relative.as_str()))?;
            }
            Ok(_) => {
                return Err(Error::invalid(
                    "temper::path",
                    "learner source is not a regular file or directory",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    catalog::digest_tree(dest, true)?
        .parse()
        .map_err(|error| Error::context("temper::digest", "invalid snapshot digest", error))
}
pub fn source_digest(ws: &Workspace) -> Result<CandidateDigest> {
    validate_paths(ws)?;
    catalog::digest_selected(&ws.root, &ws.project.learner_paths)?
        .parse()
        .map_err(|error| Error::context("temper::digest", "invalid source digest", error))
}
