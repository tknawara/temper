//! Git adapters: explicit paths, isolated indexes and compare-and-swap references.
mod ownership;
use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use temper_core::GitObjectId;

pub fn command(root: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(root);
    command.args(["-c", "core.fsync=committed", "-c", "core.fsyncMethod=fsync"]);
    for key in [
        "GIT_DIR",
        "GIT_COMMON_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
    ] {
        command.env_remove(key);
    }
    command
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1");
    command
}
pub fn output(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    checked(command(root).args(args))
}
pub fn text(root: &Path, args: &[&str]) -> Result<String> {
    let bytes = output(root, args)?;
    String::from_utf8(bytes)
        .map(|mut text| {
            // Remove Git's record delimiter, not whitespace belonging to a path.
            if text.ends_with('\n') {
                text.pop();
            }
            text
        })
        .map_err(|error| Error::context("temper::git", "Git output is not UTF-8", error))
}

/// Read one native pathname, removing only Git's final LF record delimiter.
pub fn path(root: &Path, args: &[&str]) -> Result<PathBuf> {
    let mut bytes = output(root, args)?;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    Ok(PathBuf::from(OsString::from_vec(bytes)))
}

fn parsed_object(bytes: &[u8]) -> Result<GitObjectId> {
    let value = std::str::from_utf8(bytes.strip_suffix(b"\n").unwrap_or(bytes))
        .map_err(|error| Error::context("temper::git", "Git object ID is not UTF-8", error))?;
    object_id(value)
}
pub(crate) fn checked(command: &mut Command) -> Result<Vec<u8>> {
    let output = command.output()?;
    if !output.status.success() {
        return Err(Error::invalid(
            "temper::git",
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    Ok(output.stdout)
}
pub fn head(root: &Path) -> Result<GitObjectId> {
    parsed_object(&output(root, &["rev-parse", "--verify", "HEAD"])?)
}

pub fn branch_head(root: &Path, reference: &str) -> Result<GitObjectId> {
    if !reference.starts_with("refs/heads/") {
        return Err(Error::invalid("temper::git", "expected a branch reference"));
    }
    parsed_object(&output(
        root,
        &["rev-parse", "--verify", "--end-of-options", reference],
    )?)
}

pub fn parent(root: &Path, commit: &GitObjectId) -> Result<GitObjectId> {
    parsed_object(&output(
        root,
        &["rev-parse", "--verify", &format!("{commit}^")],
    )?)
}
pub fn reference(root: &Path) -> Result<String> {
    text(root, &["symbolic-ref", "-q", "HEAD"])
}
/// Explicitly distinguish object identities from the two supported blob selectors.
#[derive(Clone, Copy)]
pub enum BlobRevision<'a> {
    Object(&'a GitObjectId),
    Head,
    Index,
}

pub fn blob(root: &Path, revision: BlobRevision<'_>, path: &str) -> Result<Vec<u8>> {
    let selector = match revision {
        BlobRevision::Object(object) => object.as_str(),
        BlobRevision::Head => "HEAD",
        BlobRevision::Index => "",
    };
    output(root, &["show", &format!("{selector}:{path}")])
}
pub fn ancestor(root: &Path, commit: &GitObjectId, descendant: &GitObjectId) -> Result<bool> {
    let output = command(root)
        .args([
            "merge-base",
            "--is-ancestor",
            commit.as_str(),
            descendant.as_str(),
        ])
        .output()?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(Error::invalid(
            "temper::git",
            format!(
                "cannot inspect receipt ancestry: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        )),
    }
}
pub fn commit(
    root: &Path,
    tree: &GitObjectId,
    parent: Option<&GitObjectId>,
    message: &str,
) -> Result<GitObjectId> {
    let mut cmd = command(root);
    cmd.args(["commit-tree", tree.as_str()]);
    if let Some(parent) = parent {
        cmd.args(["-p", parent.as_str()]);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or_else(|| Error::invalid("temper::git", "missing commit input"))?
        .write_all(message.as_bytes())?;
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(Error::invalid(
            "temper::git",
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    parsed_object(&output.stdout)
}
pub fn compare_and_swap(
    root: &Path,
    reference: &str,
    commit: &GitObjectId,
    parent: &GitObjectId,
) -> Result<()> {
    if self::reference(root)? != reference {
        return Err(Error::invalid(
            "temper::stale",
            "branch changed during submission",
        ));
    }
    output(
        root,
        &[
            "update-ref",
            "-m",
            "temper transaction",
            reference,
            commit.as_str(),
            parent.as_str(),
        ],
    )?;
    Ok(())
}

pub(crate) struct ReferenceLock {
    path: PathBuf,
    owner: ownership::Ownership,
}
impl ReferenceLock {
    pub(crate) fn acquire(root: &Path) -> Result<Self> {
        let path = path(
            root,
            &["rev-parse", "--path-format=absolute", "--git-path", "HEAD"],
        )?
        .with_extension("lock");
        ownership::Ownership::reclaim(root, &path)?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| Error::context("temper::git-lock", "cannot lock HEAD", error))?;
        let owner = match ownership::Ownership::record(root, &path) {
            Ok(owner) => owner,
            Err(error) => {
                let _ = fs::remove_file(&path);
                return Err(error);
            }
        };
        Ok(Self { path, owner })
    }
}
impl Drop for ReferenceLock {
    fn drop(&mut self) {
        self.owner.release(&self.path);
    }
}

pub struct Index {
    root: PathBuf,
    path: PathBuf,
    _directory: tempfile::TempDir,
}
impl Index {
    pub fn new(root: &Path, parent: Option<&GitObjectId>) -> Result<Self> {
        let directory = tempfile::tempdir()?;
        let index = Self {
            root: root.to_owned(),
            path: directory.path().join("index"),
            _directory: directory,
        };
        if let Some(parent) = parent {
            index.run(None, &["read-tree", parent.as_str()])?;
        } else {
            index.run(None, &["read-tree", "--empty"])?;
        }
        Ok(index)
    }
    pub fn run(&self, worktree: Option<&Path>, args: &[&str]) -> Result<Vec<u8>> {
        let mut cmd = command(&self.root);
        cmd.env("GIT_INDEX_FILE", &self.path);
        if let Some(worktree) = worktree {
            cmd.env("GIT_WORK_TREE", worktree);
        }
        checked(cmd.args(args))
    }
    pub fn add(&self, worktree: &Path, paths: &[String]) -> Result<()> {
        for path in paths {
            self.run(
                None,
                &["rm", "-r", "--cached", "--ignore-unmatch", "--", path],
            )?;
            if worktree.join(path).exists() {
                self.run(Some(worktree), &["add", "--force", "--", path])?;
            }
        }
        Ok(())
    }
    pub fn tree(&self) -> Result<GitObjectId> {
        parsed_object(&self.run(None, &["write-tree"])?)
    }
}

/// Own only a lock created by this process; Git and other Temper processes cannot mutate the index.
pub struct IndexLock {
    root: PathBuf,
    index: PathBuf,
    lock: PathBuf,
    file: Option<File>,
    original: Option<Vec<u8>>,
    ownership: ownership::Ownership,
}
impl IndexLock {
    pub fn acquire(root: &Path) -> Result<Self> {
        let index = path(
            root,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        )?;
        let lock = index.with_extension("lock");
        ownership::Ownership::reclaim(root, &lock)?;
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock)
            .map_err(|error| {
                Error::context("temper::git-lock", "cannot acquire index lock", error)
            })?;
        let ownership = match ownership::Ownership::record(root, &lock) {
            Ok(owner) => owner,
            Err(error) => {
                let _ = fs::remove_file(&lock);
                return Err(error);
            }
        };
        let original = match fs::read(&index) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                let _ = fs::remove_file(&lock);
                return Err(e.into());
            }
        };
        Ok(Self {
            root: root.to_owned(),
            index,
            lock,
            file: Some(file),
            original,
            ownership,
        })
    }
    pub fn unchanged(&self) -> Result<bool> {
        let now = match fs::read(&self.index) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        Ok(now == self.original)
    }
    pub fn fingerprint(&self) -> String {
        hex::encode(Sha256::digest(self.original.as_deref().unwrap_or_default()))
    }
    pub fn finalize(mut self, commit: &GitObjectId, paths: &[String]) -> Result<()> {
        if !self.unchanged()? {
            return Err(Error::invalid(
                "temper::stale",
                "Git index changed during transaction",
            ));
        }
        let index = Index::new(&self.root, None)?;
        if let Some(bytes) = &self.original {
            fs::write(&index.path, bytes)?;
        }
        for path in paths {
            index.run(None, &["reset", "-q", commit.as_str(), "--", path])?;
        }
        let bytes = fs::read(&index.path)?;
        let mut file = self
            .file
            .take()
            .ok_or_else(|| Error::invalid("temper::git-lock", "index lock lost"))?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&self.lock, &self.index)?;
        if let Some(parent) = self.index.parent() {
            File::open(parent)?.sync_all()?;
        }
        Ok(())
    }
}
impl Drop for IndexLock {
    fn drop(&mut self) {
        self.ownership.release(&self.lock);
    }
}

pub fn require_clean_index(root: &Path, paths: &[String]) -> Result<()> {
    let mut cmd = command(root);
    cmd.args(["diff", "--cached", "--name-only", "--"]);
    cmd.args(paths.iter().map(OsStr::new));
    if !checked(&mut cmd)?.is_empty() {
        return Err(Error::invalid(
            "temper::staged",
            "declared learner or Temper metadata paths have staged edits; unstage them before submitting",
        ));
    }
    Ok(())
}

pub(crate) fn require_compatible_index(
    root: &Path,
    before: &GitObjectId,
    after: &GitObjectId,
    paths: &[String],
) -> Result<()> {
    for path in paths {
        let old = output(
            root,
            &[
                "diff",
                "--cached",
                "--name-only",
                before.as_str(),
                "--",
                path,
            ],
        )?;
        let new = output(
            root,
            &[
                "diff",
                "--cached",
                "--name-only",
                after.as_str(),
                "--",
                path,
            ],
        )?;
        if !old.is_empty() && !new.is_empty() {
            return Err(Error::invalid(
                "temper::staged",
                format!(
                    "preserving newer staged edits in {path}; unstage that path before recovery"
                ),
            ));
        }
    }
    Ok(())
}

pub(crate) fn reclaim_index_lock(root: &Path) -> Result<()> {
    match fs::symlink_metadata(root.join(".temper/local/index-owner.json")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
        Ok(_) => {}
    }
    let index = path(
        root,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )?;
    ownership::Ownership::reclaim(root, &index.with_extension("lock"))
}

pub(crate) fn index_fingerprint(root: &Path) -> Result<String> {
    let path = path(
        root,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )?;
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error.into()),
    };
    Ok(hex::encode(Sha256::digest(bytes)))
}

pub(crate) fn object_id(value: &str) -> Result<GitObjectId> {
    value
        .parse()
        .map_err(|error| Error::context("temper::git", "invalid Git object identity", error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_output_accepts_only_full_ids_and_one_record_delimiter() -> Result<()> {
        for length in [40, 64] {
            let value = "a".repeat(length);
            assert_eq!(parsed_object(value.as_bytes())?.as_str(), value);
            assert_eq!(
                parsed_object(format!("{value}\n").as_bytes())?.as_str(),
                value
            );
            for output in [
                format!(" {value}\n"),
                format!("{value} \n"),
                format!("{value}\n\n"),
                format!("{value}\r\n"),
            ] {
                assert!(parsed_object(output.as_bytes()).is_err());
            }
        }
        for output in [b"HEAD\n".as_slice(), b"abc123\n", b"\xff\n", b"\n"] {
            assert!(parsed_object(output).is_err());
        }
        Ok(())
    }
}
