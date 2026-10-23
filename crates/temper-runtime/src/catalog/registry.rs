use super::{Pack, load_pack, read_bounded, tree};
use crate::Result;
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use temper_core::{PackDigest, PackId, RelativePath};
use temper_protocol::parse_json;
use tree::invalid;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    schema_version: u32,
    #[serde(with = "temper_protocol::native::paths")]
    roots: Vec<PathBuf>,
    packs: Vec<Pin>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    id: PackId,
    version: String,
    digest: PackDigest,
    #[serde(with = "temper_protocol::native::path")]
    source: PathBuf,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    schema_version: u32,
    packs: Vec<CatalogEntry>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogEntry {
    path: RelativePath,
}

pub(super) struct Store {
    pub(super) registry: PathBuf,
    pub(super) cache: PathBuf,
}
impl Store {
    fn configured() -> Result<Self> {
        Ok(Self {
            registry: xdg("XDG_CONFIG_HOME", ".config")?.join("catalogs.json"),
            cache: data_dir()?.join("packs"),
        })
    }
    fn lock(&self) -> Result<File> {
        let parent = self
            .registry
            .parent()
            .ok_or_else(|| invalid("registry has no parent"))?;
        tree::reject_symlink_components(parent)?;
        fs::create_dir_all(parent)?;
        tree::reject_symlink_components(&self.registry)?;
        let lock_path = self.registry.with_extension("lock");
        tree::reject_symlink_components(&lock_path)?;
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)?;
        file.lock_exclusive()?;
        Ok(file)
    }
    fn read(&self) -> Result<Registry> {
        if !self.registry.exists() {
            return Ok(Registry {
                schema_version: 1,
                ..Registry::default()
            });
        }
        let registry: Registry = parse_json(
            &read_bounded(&self.registry, 4 * 1024 * 1024)?,
            4 * 1024 * 1024,
        )?;
        if registry.schema_version != 1 {
            return Err(invalid("unsupported registry schema"));
        }
        let mut ids = BTreeSet::new();
        for pin in &registry.packs {
            if !ids.insert((&pin.id, &pin.version)) || semver::Version::parse(&pin.version).is_err()
            {
                return Err(invalid("invalid or duplicate registry pack/version"));
            }
        }
        Ok(registry)
    }
    fn save(&self, registry: &Registry) -> Result<()> {
        let parent = self
            .registry
            .parent()
            .ok_or_else(|| invalid("registry has no parent"))?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut temporary, registry)?;
        temporary.write_all(b"\n")?;
        temporary.as_file().sync_all()?;
        temporary
            .persist(&self.registry)
            .map_err(|error| error.error)?;
        File::open(parent)?.sync_all()?;
        Ok(())
    }
    fn cache_path(&self, digest: &PackDigest) -> PathBuf {
        self.cache.join(
            digest
                .as_str()
                .strip_prefix("sha256:")
                .unwrap_or(digest.as_str()),
        )
    }
    fn install(&self, pack: &Pack) -> Result<Pack> {
        tree::reject_symlink_components(&self.cache)?;
        fs::create_dir_all(&self.cache)?;
        let target = self.cache_path(&pack.digest);
        if target.exists()
            && let Ok(cached) = load_pack(&target)
            && cached.digest == pack.digest
        {
            return Ok(cached);
        }
        let temporary = tempfile::Builder::new()
            .prefix(".install-")
            .tempdir_in(&self.cache)?;
        let snapshot = temporary.path().join("pack");
        tree::copy_tree(&pack.root, &snapshot, false)?;
        let copied = load_pack(&snapshot)?;
        if copied.digest != pack.digest {
            return Err(invalid("pack changed during registration"));
        }
        for path in tree::entries(&snapshot, false)? {
            let metadata = fs::metadata(&path)?;
            if metadata.is_file() {
                fs::set_permissions(
                    &path,
                    fs::Permissions::from_mode(metadata.permissions().mode() & !0o222),
                )?;
                File::open(&path)?.sync_all()?;
            }
        }
        File::open(&snapshot)?.sync_all()?;
        if target.symlink_metadata().is_ok() {
            tree::reject_symlink_components(&target)?;
            fs::rename(&target, temporary.path().join("corrupt"))?;
        }
        fs::rename(&snapshot, &target)?;
        File::open(&self.cache)?.sync_all()?;
        Ok(Pack {
            root: target,
            ..copied
        })
    }
    fn restore(&self, digest: &PackDigest, registry: &Registry) -> Result<Pack> {
        let target = self.cache_path(digest);
        if let Ok(pack) = load_pack(&target)
            && &pack.digest == digest
        {
            return Ok(pack);
        }
        for pin in &registry.packs {
            if &pin.digest == digest
                && let Ok(pack) = load_pack(&pin.source)
                && &pack.digest == digest
            {
                return self.install(&pack);
            }
        }
        for root in &registry.roots {
            if let Ok(packs) = discover(root) {
                for pack in packs {
                    if &pack.digest == digest {
                        return self.install(&pack);
                    }
                }
            }
        }
        Err(invalid(format!(
            "pinned pack {digest} unavailable or changed; restore the exact registered bytes"
        )))
    }
    pub(super) fn register(&self, root: &Path) -> Result<Vec<Pack>> {
        let root = tree::checked_root(root)?;
        let packs = discover(&root)?;
        let _lock = self.lock()?;
        let mut registry = self.read()?;
        for pack in &packs {
            if registry.packs.iter().any(|pin| {
                pin.id == pack.manifest.id
                    && pin.version == pack.manifest.version
                    && pin.digest != pack.digest
            }) {
                return Err(invalid(
                    "registered pack/version is immutable; publish a new version",
                ));
            }
        }
        let mut cached = Vec::with_capacity(packs.len());
        for pack in &packs {
            cached.push(self.install(pack)?);
        }
        for pack in packs {
            if let Some(pin) = registry
                .packs
                .iter_mut()
                .find(|pin| pin.id == pack.manifest.id && pin.version == pack.manifest.version)
            {
                pin.source = pack.root;
            } else {
                registry.packs.push(Pin {
                    id: pack.manifest.id,
                    version: pack.manifest.version,
                    digest: pack.digest,
                    source: pack.root,
                });
            }
        }
        if !registry.roots.contains(&root) {
            registry.roots.push(root);
        }
        self.save(&registry)?;
        Ok(cached)
    }
    pub(super) fn pinned(&self, digest: &PackDigest) -> Result<Pack> {
        let _lock = self.lock()?;
        self.restore(digest, &self.read()?)
    }
    pub(super) fn list(&self) -> Result<Vec<Pack>> {
        let _lock = self.lock()?;
        let registry = self.read()?;
        let mut packs = Vec::with_capacity(registry.packs.len());
        for pin in &registry.packs {
            let pack = self.restore(&pin.digest, &registry)?;
            if pack.manifest.id != pin.id || pack.manifest.version != pin.version {
                return Err(invalid("registry identity does not match pinned bytes"));
            }
            packs.push(pack);
        }
        packs.sort_by(|left, right| {
            left.manifest.id.cmp(&right.manifest.id).then_with(|| {
                version(&left.manifest.version).cmp(&version(&right.manifest.version))
            })
        });
        Ok(packs)
    }
}

fn discover(root: &Path) -> Result<Vec<Pack>> {
    let root = tree::checked_root(root)?;
    if root.join("pack.json").exists() {
        return Ok(vec![load_pack(&root)?]);
    }
    let catalog: Catalog = parse_json(
        &read_bounded(&root.join("catalog.json"), 1024 * 1024)?,
        1024 * 1024,
    )?;
    if catalog.schema_version != 1 || catalog.packs.is_empty() {
        return Err(invalid("unsupported or empty catalog"));
    }
    let mut paths = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut packs = Vec::new();
    for entry in catalog.packs {
        if !paths.insert(entry.path.clone()) {
            return Err(invalid("duplicate catalog path"));
        }
        let pack = load_pack(&root.join(entry.path.as_str()))?;
        if !ids.insert((pack.manifest.id.clone(), pack.manifest.version.clone())) {
            return Err(invalid("duplicate catalog pack ID/version"));
        }
        packs.push(pack);
    }
    Ok(packs)
}
fn version(value: &str) -> Option<semver::Version> {
    semver::Version::parse(value).ok()
}

#[tracing::instrument(name = "catalog.register", skip_all, err)]
pub fn register(root: &Path) -> Result<Vec<Pack>> {
    Store::configured()?.register(root)
}
#[tracing::instrument(name = "catalog.list", skip_all, err)]
pub fn list() -> Result<Vec<Pack>> {
    Store::configured()?.list()
}
#[tracing::instrument(name = "catalog.restore", skip_all, fields(pack_digest = %digest), err)]
pub fn pinned(digest: &PackDigest) -> Result<Pack> {
    Store::configured()?.pinned(digest)
}
#[tracing::instrument(name = "catalog.find", skip_all, err)]
pub fn find(id: &str, requested_version: Option<&str>) -> Result<Pack> {
    let id: PackId = id
        .parse()
        .map_err(|error| crate::Error::context("temper::catalog", "invalid pack ID", error))?;
    if let Some(value) = requested_version {
        semver::Version::parse(value).map_err(|error| {
            crate::Error::context("temper::catalog", "invalid pack version", error)
        })?;
    }
    list()?
        .into_iter()
        .filter(|pack| {
            pack.manifest.id == id
                && requested_version.is_none_or(|value| value == pack.manifest.version)
        })
        .max_by(|left, right| {
            version(&left.manifest.version).cmp(&version(&right.manifest.version))
        })
        .ok_or_else(|| invalid(format!("pack {id} is not registered")))
}
fn xdg(variable: &str, fallback: &str) -> Result<PathBuf> {
    let base = match std::env::var_os(variable).filter(|value| !value.is_empty()) {
        Some(value) => PathBuf::from(value),
        None => PathBuf::from(
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .ok_or_else(|| invalid("HOME is unset"))?,
        )
        .join(fallback),
    };
    if !base.is_absolute() {
        return Err(invalid(format!("{variable} must be absolute")));
    }
    let path = base.join("temper");
    tree::reject_symlink_components(&path)?;
    Ok(path)
}
pub fn data_dir() -> Result<PathBuf> {
    xdg("XDG_DATA_HOME", ".local/share")
}
pub fn state_dir() -> Result<PathBuf> {
    xdg("XDG_STATE_HOME", ".local/state")
}
