use std::error::Error;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

fn collect(root: &Path, path: &Path, files: &mut Vec<PathBuf>) -> Result<(), Box<dyn Error>> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            return Err(format!("bundle contains a symlink: {}", entry.path().display()).into());
        }
        let name = entry.file_name();
        if ["target", "__pycache__", ".git", ".temper"]
            .iter()
            .any(|ignored| name == *ignored)
        {
            continue;
        }
        if file_type.is_dir() {
            collect(root, &entry.path(), files)?;
        } else if file_type.is_file() {
            files.push(entry.path().strip_prefix(root)?.to_path_buf());
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?)
        .join("../..")
        .canonicalize()?;
    let mut files = Vec::new();
    for directory in ["catalog", "schemas"] {
        println!("cargo:rerun-if-changed={}", root.join(directory).display());
        collect(&root, &root.join(directory), &mut files)?;
    }
    println!(
        "cargo:rerun-if-changed={}",
        root.join("tools/catalog_tool.py").display()
    );
    files.push(PathBuf::from("tools/catalog_tool.py"));
    files.sort();
    let mut digest = Sha256::new();
    let mut source = String::from("pub static FILES: &[(&str, &[u8], bool)] = &[\n");
    for relative in files {
        let path = root.join(&relative);
        let name = relative.to_str().ok_or("non-UTF-8 bundle path")?;
        let bytes = fs::read(&path)?;
        let executable = fs::metadata(&path)?.permissions().mode() & 0o111 != 0;
        digest.update(format!(
            "{}:{name}{}{}:",
            name.len(),
            if executable { 'x' } else { '-' },
            bytes.len()
        ));
        digest.update(&bytes);
        source.push_str(&format!(
            "({name:?}, include_bytes!({:?}), {executable}),\n",
            path.to_str().ok_or("non-UTF-8 absolute path")?
        ));
    }
    source.push_str("];\n");
    source.push_str(&format!(
        "pub const BUNDLE_DIGEST: &str = {:?};\n",
        hex::encode(digest.finalize())
    ));
    fs::write(
        PathBuf::from(std::env::var("OUT_DIR")?).join("bundled.rs"),
        source,
    )?;
    Ok(())
}
