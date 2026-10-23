use crate::{Error, Result, workspace};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
pub(super) struct Owner {
    pid: u32,
    start: String,
    device: u64,
    inode: u64,
    token: String,
}
pub(super) struct Ownership {
    path: PathBuf,
    owner: Owner,
}
fn start(pid: u32) -> Result<Option<String>> {
    let stat = match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let fields = stat
        .rsplit_once(')')
        .ok_or_else(|| Error::invalid("temper::git-lock", "invalid process identity"))?
        .1;
    Ok(fields.split_whitespace().nth(19).map(str::to_owned))
}
fn matches(lock: &Path, owner: &Owner) -> bool {
    fs::symlink_metadata(lock).is_ok_and(|metadata| {
        metadata.is_file() && metadata.dev() == owner.device && metadata.ino() == owner.inode
    })
}
fn owner_path(root: &Path, lock: &Path) -> Result<PathBuf> {
    let name = lock
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or_else(|| Error::invalid("temper::git-lock", "invalid lock filename"))?;
    Ok(root
        .join(".temper/local")
        .join(format!("{name}-owner.json")))
}
impl Ownership {
    pub fn reclaim(root: &Path, lock: &Path) -> Result<()> {
        let path = owner_path(root, lock)?;
        workspace::reject_symlink(&path)?;
        let owner: Owner = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        if start(owner.pid)?.as_deref() == Some(owner.start.as_str()) {
            return Ok(());
        }
        if matches(lock, &owner) {
            fs::remove_file(lock)?;
        }
        fs::remove_file(path)?;
        Ok(())
    }
    pub fn record(root: &Path, lock: &Path) -> Result<Self> {
        let metadata = fs::symlink_metadata(lock)?;
        let pid = std::process::id();
        let owner = Owner {
            pid,
            start: start(pid)?
                .ok_or_else(|| Error::invalid("temper::git-lock", "process disappeared"))?,
            device: metadata.dev(),
            inode: metadata.ino(),
            token: uuid::Uuid::new_v4().to_string(),
        };
        let path = owner_path(root, lock)?;
        workspace::atomic_write(&path, &serde_json::to_vec(&owner)?)?;
        Ok(Self { path, owner })
    }
    pub fn release(&self, lock: &Path) {
        if matches(lock, &self.owner) {
            let _ = fs::remove_file(lock);
        }
        if fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Owner>(&bytes).ok())
            .is_some_and(|owner| owner.token == self.owner.token)
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}
