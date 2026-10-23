use super::*;
use serde_json::{Value, json};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Command;

type TestResult<E = Box<dyn std::error::Error>> = std::result::Result<(), E>;
fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/packs/binary-cli/0.1.0")
}
fn store(root: &Path) -> registry::Store {
    registry::Store {
        registry: root.join("config/catalogs.json"),
        cache: root.join("data/packs"),
    }
}
fn fixture(root: &Path) -> Result<PathBuf> {
    let destination = root.join("pack");
    copy_tree(&example(), &destination, false)?;
    Ok(destination)
}
fn mutate_manifest(path: &Path, pointer: &str, value: Value) -> TestResult {
    let filename = path.join("pack.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&filename)?)?;
    *manifest
        .pointer_mut(pointer)
        .ok_or("missing fixture pointer")? = value;
    fs::write(filename, serde_json::to_vec(&manifest)?)?;
    Ok(())
}

#[test]
fn supplied_packs_pass_static_admission() -> TestResult {
    load_pack(&example())?;
    load_pack(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/packs/git-loose-objects/0.1.0"),
    )?;
    Ok(())
}

#[test]
fn digest_matches_python_for_order_lengths_unicode_and_modes() -> TestResult {
    let temporary = tempfile::tempdir()?;
    let root = temporary.path();
    fs::create_dir(root.join("a"))?;
    fs::write(root.join("a/z"), [0, 255, 10])?;
    fs::write(root.join("a.txt"), "é")?;
    fs::write(root.join("å"), "")?;
    fs::set_permissions(root.join("a/z"), fs::Permissions::from_mode(0o741))?;
    fs::create_dir(root.join("target"))?;
    fs::write(root.join("target/ignored"), "generated")?;
    let utility = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/catalog_tool.py");
    for exclude in [false, true] {
        let output = Command::new("python3").arg("-c")
            .arg("import runpy,sys; from pathlib import Path; m=runpy.run_path(sys.argv[1]); print(m['digest_tree'](Path(sys.argv[2]),sys.argv[3]=='true'))")
            .arg(&utility).arg(root).arg(exclude.to_string()).output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            digest_tree(root, exclude)?,
            String::from_utf8(output.stdout)?.trim()
        );
    }
    Ok(())
}

#[test]
fn generated_root_name_is_not_excluded_from_its_own_digest() -> TestResult {
    let temporary = tempfile::tempdir()?;
    let root = temporary.path().join("target");
    fs::create_dir(&root)?;
    fs::write(root.join("source.py"), "print('source')")?;
    let utility = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/catalog_tool.py");
    let output = Command::new("python3").arg("-c")
        .arg("import runpy,sys; from pathlib import Path; m=runpy.run_path(sys.argv[1]); print(m['digest_tree'](Path(sys.argv[2]),True))")
        .arg(utility).arg(&root).output()?;
    assert!(output.status.success());
    assert_eq!(
        digest_tree(&root, true)?,
        String::from_utf8(output.stdout)?.trim()
    );
    Ok(())
}

#[test]
fn paths_symlinks_special_files_and_copy_boundaries_are_rejected() -> TestResult {
    let temporary = tempfile::tempdir()?;
    let pack = fixture(temporary.path())?;
    symlink("/etc/passwd", pack.join("unreferenced-link"))?;
    assert!(load_pack(&pack).is_err());
    assert!(copy_tree(&pack, &temporary.path().join("copy"), false).is_err());
    fs::remove_file(pack.join("unreferenced-link"))?;
    let socket_path = pack.join("unreferenced-socket");
    let socket = std::os::unix::net::UnixListener::bind(&socket_path)?;
    assert!(load_pack(&pack).is_err());
    drop(socket);
    fs::remove_file(socket_path)?;
    mutate_manifest(&pack, "/sources", json!("../secret"))?;
    assert!(load_pack(&pack).is_err());
    let plain = temporary.path().join("plain");
    fs::create_dir(&plain)?;
    fs::write(plain.join("tool"), "script")?;
    fs::set_permissions(plain.join("tool"), fs::Permissions::from_mode(0o751))?;
    let destination = temporary.path().join("copied");
    fs::create_dir(&destination)?;
    copy_tree(&plain, &destination, false)?;
    assert_eq!(
        fs::metadata(destination.join("tool"))?.permissions().mode() & 0o111,
        0o111
    );
    assert!(copy_tree(&plain, &plain.join("nested"), false).is_err());
    assert!(copy_tree(&plain, &destination, false).is_err());
    Ok(())
}

#[test]
fn admission_never_executes_pack_programs() -> TestResult {
    let temporary = tempfile::tempdir()?;
    let pack = fixture(temporary.path())?;
    let marker = temporary.path().join("executed");
    fs::write(
        pack.join("tools/trap.py"),
        format!("from pathlib import Path\nPath({:?}).touch()\n", marker),
    )?;
    mutate_manifest(
        &pack,
        "/tester/argv",
        json!(["python3", "{pack}/tools/trap.py"]),
    )?;
    mutate_manifest(
        &pack,
        "/author_checks/0/argv",
        json!(["python3", "{pack}/tools/trap.py"]),
    )?;
    let registered = store(temporary.path()).register(&pack)?;
    assert_eq!(registered.len(), 1);
    assert!(!marker.exists());
    Ok(())
}

#[test]
fn immutable_pins_restore_exact_bytes_but_never_follow_updates() -> TestResult {
    let temporary = tempfile::tempdir()?;
    let pack = fixture(temporary.path())?;
    let registry = store(temporary.path());
    let original = registry.register(&pack)?.remove(0);
    fs::remove_dir_all(&original.root)?;
    let restored = registry.pinned(&original.digest)?;
    assert_eq!(restored.digest, original.digest);
    fs::write(pack.join("SOURCES.md"), "changed bytes")?;
    assert!(registry.register(&pack).is_err());
    assert_eq!(registry.pinned(&original.digest)?.digest, original.digest);
    fs::remove_dir_all(restored.root)?;
    assert!(registry.pinned(&original.digest).is_err());
    Ok(())
}

#[test]
fn catalog_duplicates_and_versions_use_semver() -> TestResult {
    let temporary = tempfile::tempdir()?;
    let pack = fixture(temporary.path())?;
    let registry = store(temporary.path());
    mutate_manifest(&pack, "/version", json!("0.10.0"))?;
    registry.register(&pack)?;
    mutate_manifest(&pack, "/version", json!("0.2.0"))?;
    registry.register(&pack)?;
    let versions: Vec<_> = registry
        .list()?
        .into_iter()
        .map(|pack| pack.manifest.version)
        .collect();
    assert_eq!(versions, ["0.2.0", "0.10.0"]);
    fs::write(
        temporary.path().join("catalog.json"),
        serde_json::to_vec(&json!({"schema_version":1,"packs":[{"path":"pack"},{"path":"pack"}]}))?,
    )?;
    assert!(registry.register(temporary.path()).is_err());
    Ok(())
}

#[test]
fn lesson_links_cannot_escape_or_fetch_remote_assets() -> TestResult {
    let temporary = tempfile::tempdir()?;
    let pack = fixture(temporary.path())?;
    let page = pack.join("pages/s01.html");
    let original = fs::read_to_string(&page)?;
    for extra in [
        "<img alt='remote' src='https://example.com/track'>",
        "<a href='../solutions/python/s01/main.py'>solution</a>",
        "<a href='%2e%2e/%2e%2e/secret'>escape</a>",
        "<a href='s02.html#absent-anchor'>broken</a>",
        "<script>alert(1)</script>",
        "<img src='s01.html' onerror='alert(1)' alt='active'>",
        "<p id='contract'>duplicate anchor</p>",
    ] {
        fs::write(&page, format!("{original}{extra}"))?;
        assert!(load_pack(&pack).is_err(), "{extra}");
    }
    Ok(())
}

#[test]
fn native_catalog_roots_survive_registry_restore() -> TestResult {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let temporary = tempfile::tempdir()?;
    let root = temporary
        .path()
        .join(OsString::from_vec(b"catalog-\xff \n".to_vec()));
    fs::create_dir(&root)?;
    let source = fixture(&root)?;
    let registry = store(&root);
    let admitted = registry.register(&source)?.remove(0);
    let digest = admitted.digest().clone();
    fs::remove_dir_all(admitted.root())?;
    let restored = registry.pinned(&digest)?;
    assert_eq!(restored.digest(), &digest);
    assert_eq!(registry.list()?.len(), 1);
    // Opaque native parents do not relax the UTF-8 pack-content contract.
    fs::write(
        source.join(OsString::from_vec(b"asset-\xff".to_vec())),
        b"invalid",
    )?;
    assert!(load_pack(&source).is_err());
    Ok(())
}
