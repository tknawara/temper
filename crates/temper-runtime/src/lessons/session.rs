use crate::{Error, Result, workspace::Workspace};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Session {
    pub schema_version: u32,
    pub session: String,
    pub token: String,
    pub control_token: String,
    pub pid: u32,
    pub process_start: String,
    #[serde(with = "temper_protocol::native::path")]
    pub workspace: PathBuf,
    pub workspace_digest: String,
    pub pack_digest: temper_core::PackDigest,
    pub port: u16,
    pub idle_seconds: u64,
    pub idle_deadline: u64,
}

pub(super) fn now() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| Error::invalid("temper::server", error.to_string()))?
        .as_secs())
}

pub(super) fn directory(root: &Path) -> Result<PathBuf> {
    let directory = root.join(".temper");
    if !fs::symlink_metadata(&directory)?.is_dir() {
        return Err(Error::invalid(
            "temper::server",
            "workspace state must be a real directory",
        ));
    }
    let directory = directory.join("local");
    if !fs::symlink_metadata(&directory)?.is_dir() {
        return Err(Error::invalid(
            "temper::server",
            "local state must be a real directory",
        ));
    }
    Ok(directory)
}

pub(super) fn lock(root: &Path, name: &str, wait: bool) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_CLOEXEC)
        .open(directory(root)?.join(name))?;
    if !file.metadata()?.is_file() {
        return Err(Error::invalid(
            "temper::server",
            "server lock is not a regular file",
        ));
    }
    if wait {
        file.lock_exclusive()?;
    } else {
        file.try_lock_exclusive()?;
    }
    Ok(file)
}

pub(super) fn read(root: &Path) -> Result<Option<Session>> {
    let path = directory(root)?.join("server.json");
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !file.metadata()?.is_file() || file.metadata()?.len() > 16_384 {
        return Err(Error::invalid(
            "temper::server",
            "invalid server identity file",
        ));
    }
    let mut bytes = Vec::new();
    file.take(16_385).read_to_end(&mut bytes)?;
    let session: Session = serde_json::from_slice(&bytes)?;
    Ok(Some(session))
}

pub(super) fn save(session: &Session) -> Result<()> {
    let directory = directory(&session.workspace)?;
    let mut temporary = tempfile::NamedTempFile::new_in(&directory)?;
    temporary.write_all(&serde_json::to_vec(session)?)?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(directory.join("server.json"))
        .map_err(|error| Error::Io(error.error))?;
    File::open(directory)?.sync_all()?;
    Ok(())
}

pub(super) fn remove(session: &Session) -> Result<()> {
    if read(&session.workspace)?.is_some_and(|current| current.session == session.session) {
        fs::remove_file(directory(&session.workspace)?.join("server.json"))?;
    }
    Ok(())
}

pub(super) fn process_start(pid: u32) -> Result<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let fields = stat
        .rsplit_once(") ")
        .ok_or_else(|| Error::invalid("temper::server", "invalid process identity"))?
        .1;
    let start = fields
        .split_whitespace()
        .nth(19)
        .ok_or_else(|| Error::invalid("temper::server", "missing process start time"))?;
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    Ok(format!("{}:{start}", boot.trim()))
}

pub(super) fn workspace_digest(root: &Path) -> Result<String> {
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
    let metadata = fs::metadata(root)?;
    let mut digest = Sha256::new();
    digest.update(metadata.dev().to_le_bytes());
    digest.update(metadata.ino().to_le_bytes());
    digest.update(root.as_os_str().as_bytes());
    Ok(format!("sha256:{}", hex::encode(digest.finalize())))
}

pub(super) fn belongs(session: &Session, ws: &Workspace) -> Result<bool> {
    let root = ws.root.canonicalize()?;
    Ok(session.schema_version == 1
        && session.workspace == root
        && session.workspace_digest == workspace_digest(&root)?
        && session.pack_digest == ws.project.pack_digest
        && session.port != 0
        && valid_secret(&session.token)
        && valid_secret(&session.control_token)
        && uuid::Uuid::parse_str(&session.session).is_ok()
        && process_start(session.pid).is_ok_and(|start| start == session.process_start))
}

fn valid_secret(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn secret() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}
