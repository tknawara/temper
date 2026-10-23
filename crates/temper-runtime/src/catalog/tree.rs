use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

const GENERATED: [&str; 4] = [".git", "target", "__pycache__", ".temper"];

pub(super) fn checked_root(root: &Path) -> Result<PathBuf> {
    let absolute = if root.is_absolute() {
        root.to_owned()
    } else {
        std::env::current_dir()?.join(root)
    };
    reject_symlink_components(&absolute)?;
    if !absolute.is_dir() {
        return Err(invalid("pack root is not a directory"));
    }
    Ok(absolute.canonicalize()?)
}

pub(super) fn reject_symlink_components(path: &Path) -> Result<()> {
    let mut prefix = PathBuf::new();
    for component in path.components() {
        prefix.push(component);
        match fs::symlink_metadata(&prefix) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(invalid("symlink path component is forbidden"));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

pub(super) fn entries(root: &Path, exclude_generated: bool) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let walker = WalkDir::new(root)
        .min_depth(1)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            entry.depth() == 0
                || !exclude_generated
                || !GENERATED.iter().any(|name| entry.file_name() == *name)
        });
    for entry in walker {
        let entry = entry
            .map_err(|error| Error::context("temper::catalog", "cannot traverse pack", error))?;
        let kind = entry.file_type();
        if kind.is_symlink() || (!kind.is_file() && !kind.is_dir()) {
            return Err(invalid(format!(
                "unsupported symlink/special file: {}",
                entry.path().display()
            )));
        }
        if entry.file_name().to_str().is_none() {
            return Err(invalid("pack filenames must be UTF-8"));
        }
        paths.push(entry.into_path());
    }
    paths.sort();
    Ok(paths)
}

/// Python catalog_tool.py parity: sorted relative names, executable marker and length-framed bytes.
pub fn digest_tree(root: &Path, exclude_generated: bool) -> Result<String> {
    let root = checked_root(root)?;
    let paths = entries(&root, exclude_generated)?;
    digest_paths(&root, paths)
}

pub(crate) fn digest_selected(
    root: &Path,
    selected: &[temper_core::RelativePath],
) -> Result<String> {
    let root = checked_root(root)?;
    let mut paths = Vec::new();
    for relative in selected {
        if relative
            .as_str()
            .split('/')
            .any(|part| GENERATED.contains(&part))
        {
            continue;
        }
        let path = root.join(relative.as_str());
        reject_symlink_components(&path)?;
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() => paths.push(path),
            Ok(metadata) if metadata.is_dir() => paths.extend(entries(&path, true)?),
            Ok(_) => return Err(invalid("learner input is not a regular file or directory")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    paths.sort();
    digest_paths(&root, paths)
}

fn digest_paths(root: &Path, paths: Vec<PathBuf>) -> Result<String> {
    let mut buffer = [0u8; 65536];
    let mut digest = Sha256::new();
    for path in paths {
        let metadata = fs::symlink_metadata(&path)?;
        if !metadata.is_file() {
            continue;
        }
        let name = path
            .strip_prefix(root)
            .map_err(|error| {
                Error::context("temper::catalog", "pack entry is outside root", error)
            })?
            .to_str()
            .ok_or_else(|| invalid("non-UTF-8 pack filename"))?;
        digest.update(name.len().to_string().as_bytes());
        digest.update(b":");
        digest.update(name.as_bytes());
        digest.update(if metadata.permissions().mode() & 0o111 != 0 {
            b"x"
        } else {
            b"-"
        });
        digest.update(metadata.len().to_string().as_bytes());
        digest.update(b":");
        let mut file = File::open(&path)?;
        let mut bytes_read = 0u64;
        loop {
            let count = file.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            bytes_read += count as u64;
            digest.update(&buffer[..count]);
        }
        if bytes_read != metadata.len() {
            return Err(invalid("file changed while hashing pack"));
        }
    }
    Ok(format!("sha256:{}", hex::encode(digest.finalize())))
}

/// Copy only regular files/directories, keeping executable bits but making copies writable.
pub fn copy_tree(source: &Path, destination: &Path, exclude_generated: bool) -> Result<()> {
    let source = checked_root(source)?;
    let absolute_destination = if destination.is_absolute() {
        destination.to_owned()
    } else {
        std::env::current_dir()?.join(destination)
    };
    reject_symlink_components(&absolute_destination)?;
    let mut normalized = PathBuf::new();
    for component in absolute_destination.components() {
        match component {
            Component::ParentDir => {
                normalized.pop();
            }
            Component::CurDir => {}
            _ => normalized.push(component),
        }
    }
    if normalized.starts_with(&source) {
        return Err(invalid("copy destination is inside source"));
    }
    let paths = entries(&source, exclude_generated)?;
    if destination.exists() && fs::read_dir(destination)?.next().is_some() {
        return Err(invalid("copy destination must be empty"));
    }
    fs::create_dir_all(destination)?;
    for path in paths {
        let relative = path.strip_prefix(&source).map_err(|error| {
            Error::context("temper::catalog", "copy entry is outside source", error)
        })?;
        let target = destination.join(relative);
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.is_dir() {
            fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut input = File::open(&path)?;
            let mut output = File::options().write(true).create_new(true).open(&target)?;
            std::io::copy(&mut input, &mut output)?;
            output.flush()?;
            fs::set_permissions(
                &target,
                fs::Permissions::from_mode(0o644 | (metadata.permissions().mode() & 0o111)),
            )?;
        }
    }
    Ok(())
}

pub(super) fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("temper::catalog", message)
}
