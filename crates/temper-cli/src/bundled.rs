use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use fs2::FileExt;
use temper_runtime::{Error, Result, catalog};

include!(concat!(env!("OUT_DIR"), "/bundled.rs"));

/// Install exact bundled bytes once; external catalogues remain independent.
pub fn install() -> Result<PathBuf> {
    let parent = catalog::data_dir()?.join("bundles");
    fs::create_dir_all(&parent)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(parent.join("lock"))?;
    lock.lock_exclusive()?;
    let root = parent.join(BUNDLE_DIGEST);
    if !root.exists() {
        let temporary = tempfile::Builder::new()
            .prefix("extract-")
            .tempdir_in(&parent)?;
        for (relative, bytes, executable) in FILES {
            let path = temporary.path().join(relative);
            if let Some(directory) = path.parent() {
                fs::create_dir_all(directory)?;
            }
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            file.write_all(bytes)?;
            file.set_permissions(fs::Permissions::from_mode(if *executable {
                0o755
            } else {
                0o644
            }))?;
            file.sync_all()?;
        }
        fs::rename(temporary.path(), &root)?;
    }
    // Never silently repair tampered tooling or packs under an existing identity.
    for (relative, bytes, executable) in FILES {
        let path = root.join(relative);
        let metadata = fs::symlink_metadata(&path)?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || (metadata.permissions().mode() & 0o111 != 0) != *executable
            || fs::read(&path)? != *bytes
        {
            return Err(Error::invalid(
                "temper::bundle-integrity",
                format!("Bundled asset changed: {}", path.display()),
            ));
        }
    }
    lock.unlock()?;
    Ok(root)
}

pub fn ensure_catalog() -> Result<()> {
    let root = install()?;
    catalog::register(&root.join("catalog"))?;
    Ok(())
}
