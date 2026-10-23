use crate::{Error, Result};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::Read,
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::Path,
};

pub(super) struct Asset {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
}

pub(super) type Publication = BTreeMap<String, Asset>;

/// Snapshot only public teaching assets. Descriptor-relative opens ensure that
/// replacing a directory with a symlink cannot escape the selected publication.
pub(super) fn load(root: &Path) -> Result<Publication> {
    let root = OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_DIRECTORY)
        .open(root)?;
    let mut assets = BTreeMap::new();
    let mut total = 0;
    for name in ["pages", "diagrams"] {
        let directory = open_child(&root, name)?;
        if !directory.metadata()?.is_dir() {
            return Err(Error::invalid(
                "temper::server",
                "publication must be a directory",
            ));
        }
        collect(&directory, name, &mut assets, &mut total, 0)?;
    }
    Ok(assets)
}

fn open_child(parent: &File, name: &str) -> Result<File> {
    Ok(OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK | nix::libc::O_CLOEXEC)
        .open(format!("/proc/self/fd/{}/{name}", parent.as_raw_fd()))?)
}

fn collect(
    directory: &File,
    prefix: &str,
    assets: &mut Publication,
    total: &mut usize,
    depth: usize,
) -> Result<()> {
    if depth > 16 {
        return Err(Error::invalid(
            "temper::server",
            "publication nesting exceeds 16 directories",
        ));
    }
    for entry in fs::read_dir(format!("/proc/self/fd/{}", directory.as_raw_fd()))? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| Error::invalid("temper::server", "non-UTF8 publication path"))?;
        if !safe_component(name) {
            return Err(Error::invalid("temper::server", "unsafe publication path"));
        }
        let file = open_child(directory, name)?;
        let metadata = file.metadata()?;
        let path = format!("{prefix}/{name}");
        if metadata.is_dir() {
            collect(&file, &path, assets, total, depth + 1)?;
        } else if metadata.is_file() {
            let content_type = match name.rsplit_once('.').map(|(_, ext)| ext) {
                Some("html") if prefix.starts_with("pages") => "text/html; charset=utf-8",
                Some("css") if prefix.starts_with("pages") => "text/css; charset=utf-8",
                Some("svg") => "image/svg+xml",
                _ => continue,
            };
            if metadata.len() > 8 * 1024 * 1024 || assets.len() >= 4096 {
                return Err(Error::invalid(
                    "temper::server",
                    "publication asset limit exceeded",
                ));
            }
            let mut bytes = Vec::new();
            file.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
            *total += bytes.len();
            if bytes.len() > 8 * 1024 * 1024 || *total > 64 * 1024 * 1024 {
                return Err(Error::invalid(
                    "temper::server",
                    "publication byte limit exceeded",
                ));
            }
            assets.insert(
                path,
                Asset {
                    bytes,
                    content_type,
                },
            );
        } else {
            return Err(Error::invalid(
                "temper::server",
                "publication contains a special file",
            ));
        }
    }
    Ok(())
}

pub(super) fn safe_component(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('.')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
}

pub(super) fn safe_path(value: &str) -> bool {
    value.split('/').all(safe_component)
        && (value.starts_with("pages/") || value.starts_with("diagrams/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excludes_private_assets_and_rejects_symlinks() -> Result<()> {
        let root = tempfile::tempdir()?;
        fs::create_dir(root.path().join("pages"))?;
        fs::create_dir(root.path().join("diagrams"))?;
        fs::write(root.path().join("pages/stage.html"), "lesson")?;
        fs::write(root.path().join("pages/secret.txt"), "private")?;
        fs::write(root.path().join("solution.html"), "solution")?;
        let assets = load(root.path())?;
        assert_eq!(assets.len(), 1);
        std::os::unix::fs::symlink(
            root.path().join("solution.html"),
            root.path().join("pages/link.html"),
        )?;
        assert!(load(root.path()).is_err());
        Ok(())
    }
    #[test]
    fn rejects_ambiguous_paths() {
        for path in [
            "pages/../secret",
            "pages/%2e%2e/secret",
            "pages//a.html",
            "pages/.hidden",
            "pages/a?b",
            "pages/a\\b",
            "solutions/a.html",
        ] {
            assert!(!safe_path(path), "{path}");
        }
        assert!(safe_path("pages/stage.html"));
        assert!(safe_path("diagrams/stage.svg"));
    }
}
