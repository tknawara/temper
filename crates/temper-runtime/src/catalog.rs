//! Static pack admission and content-addressed, immutable workspace pins.
mod publication;
mod registry;
mod tree;

pub use registry::{data_dir, find, list, pinned, register, state_dir};
pub(crate) use tree::digest_selected;
pub use tree::{copy_tree, digest_tree};

use crate::Result;
use std::fs;
use std::path::{Path, PathBuf};
use temper_core::{PackDigest, RelativePath};
use temper_protocol::{Manifest, parse_json, parse_manifest};
use tree::invalid;

#[derive(Clone, Debug)]
pub struct Pack {
    pub(crate) root: PathBuf,
    pub(crate) manifest: Manifest,
    pub(crate) digest: PackDigest,
}

impl Pack {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn digest(&self) -> &PackDigest {
        &self.digest
    }
}

/// Validate all metadata and publication assets without executing any pack code.
#[tracing::instrument(name = "catalog.load", skip_all, err)]
pub fn load_pack(root: &Path) -> Result<Pack> {
    let root = tree::checked_root(root)?;
    let entries = tree::entries(&root, false)?;
    let bytes = read_bounded(&root.join("pack.json"), temper_protocol::MAX_MANIFEST_BYTES)?;
    let manifest = parse_manifest(&bytes)?;
    check_path(&root, &manifest.sources, false)?;
    check_argv_paths(&root, &manifest.tester.argv)?;
    for profile in manifest.profiles.values() {
        check_path(&root, &profile.starter, true)?;
        check_argv_paths(&root, &profile.build)?;
        check_argv_paths(&root, &profile.run)?;
    }
    for stage in &manifest.stages {
        for path in [
            &stage.spec,
            &stage.hints,
            &stage.explanation,
            &stage.page,
            &stage.diagram,
        ] {
            check_path(&root, path, false)?;
        }
        let hints: Vec<String> = parse_json(
            &read_bounded(&root.join(stage.hints.as_str()), 1024 * 1024)?,
            1024 * 1024,
        )?;
        if hints.len() < 2 || hints.iter().any(|hint| hint.trim().is_empty()) {
            return Err(invalid(
                "stage needs at least two nonempty progressive hints",
            ));
        }
        for solution in stage.solutions.values() {
            check_path(&root, solution, true)?;
        }
    }
    for mutant in &manifest.mutants {
        check_path(&root, &mutant.path, true)?;
    }
    for check in &manifest.author_checks {
        check_argv_paths(&root, &check.argv)?;
    }
    publication::lint(&root, &manifest, &entries)?;
    let digest = digest_tree(&root, false)?.parse().map_err(|error| {
        crate::Error::context("temper::catalog", "invalid computed digest", error)
    })?;
    Ok(Pack {
        root,
        manifest,
        digest,
    })
}

/// Bind diagnostic lesson anchors to the admitted snapshot, not just valid syntax.
pub fn validate_result_links(pack: &Pack, result: &temper_protocol::TestResult) -> Result<()> {
    use std::collections::{BTreeMap, BTreeSet};
    let selector = scraper::Selector::parse("[id]").map_err(|error| invalid(error.to_string()))?;
    let mut pages = BTreeMap::new();
    for diagnostic in result.tests.iter().flat_map(|case| &case.diagnostics) {
        let stage_id = &diagnostic.lesson.stage_id;
        if !pages.contains_key(stage_id) {
            let stage = pack
                .manifest
                .stages
                .iter()
                .find(|stage| &stage.id == stage_id)
                .ok_or_else(|| invalid("unknown diagnostic lesson stage"))?;
            let bytes = read_bounded(&pack.root.join(stage.page.as_str()), 2 * 1024 * 1024)?;
            let text = std::str::from_utf8(&bytes).map_err(|error| {
                crate::Error::context("temper::catalog", "lesson is not UTF-8", error)
            })?;
            let html = scraper::Html::parse_document(text);
            let anchors: BTreeSet<String> = html
                .select(&selector)
                .filter_map(|element| element.value().attr("id").map(str::to_owned))
                .collect();
            pages.insert(stage_id.clone(), anchors);
        }
        if !pages
            .get(stage_id)
            .is_some_and(|anchors| anchors.contains(&diagnostic.lesson.anchor))
        {
            return Err(invalid(
                "diagnostic lesson anchor does not exist in pinned page",
            ));
        }
    }
    Ok(())
}

fn check_path(root: &Path, relative: &RelativePath, directory: bool) -> Result<()> {
    let path = root.join(relative.as_str());
    tree::reject_symlink_components(&path)?;
    let metadata = fs::metadata(path)?;
    if (directory && !metadata.is_dir()) || (!directory && !metadata.is_file()) {
        return Err(invalid(format!("wrong metadata path type: {relative}")));
    }
    Ok(())
}

fn check_argv_paths(root: &Path, argv: &[String]) -> Result<()> {
    for argument in argv {
        for placeholder in ["{pack}", "{workspace}", "{artifact}", "{run}"] {
            if let Some((_, suffix)) = argument.split_once(placeholder) {
                if suffix.is_empty() {
                    continue;
                }
                let relative = suffix
                    .strip_prefix('/')
                    .ok_or_else(|| invalid("path placeholder must end or precede a slash"))?;
                let relative: RelativePath = relative.parse().map_err(|error| {
                    crate::Error::context("temper::catalog", "invalid argv path", error)
                })?;
                if placeholder == "{pack}" {
                    let path = root.join(relative.as_str());
                    tree::reject_symlink_components(&path)?;
                    if !path.exists() {
                        return Err(invalid(format!("missing pack argv path: {relative}")));
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn read_bounded(path: &Path, maximum: usize) -> Result<Vec<u8>> {
    use std::io::Read;
    tree::reject_symlink_components(path)?;
    let file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("expected a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(maximum as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > maximum {
        return Err(invalid("file exceeds size limit"));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests;
