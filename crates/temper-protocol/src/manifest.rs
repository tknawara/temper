use crate::{MAX_MANIFEST_BYTES, Result, parse_json, require, slug};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use temper_core::{PackId, RelativePath, StageId};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u32,
    pub id: PackId,
    pub version: String,
    pub title: String,
    pub summary: String,
    pub platform: String,
    pub sources: RelativePath,
    pub tester: Tester,
    pub profiles: BTreeMap<String, Profile>,
    pub stages: Vec<Stage>,
    pub mutants: Vec<Mutant>,
    pub author_checks: Vec<AuthorCheck>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tester {
    pub argv: Vec<String>,
    pub timeout_seconds: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub starter: RelativePath,
    pub build: Vec<String>,
    pub run: Vec<String>,
    pub validation: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    pub id: StageId,
    pub title: String,
    pub minutes: Option<u32>,
    pub requires: Vec<StageId>,
    pub spec: RelativePath,
    pub hints: RelativePath,
    pub explanation: RelativePath,
    pub tests: Vec<String>,
    pub solutions: BTreeMap<String, RelativePath>,
    pub page: RelativePath,
    pub diagram: RelativePath,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mutant {
    pub id: String,
    pub profile: String,
    pub path: RelativePath,
    pub stage: StageId,
    pub kill_tests: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorCheck {
    pub id: String,
    pub argv: Vec<String>,
}

pub fn parse_manifest(bytes: &[u8]) -> Result<Manifest> {
    let manifest: Manifest = parse_json(bytes, MAX_MANIFEST_BYTES)?;
    require(manifest.schema_version == 1, "unsupported manifest schema")?;
    let version = semver::Version::parse(&manifest.version)
        .map_err(|_| crate::Error::Invalid("invalid semantic version".into()))?;
    require(
        version.pre.is_empty() && version.build.is_empty(),
        "v1 requires major.minor.patch versions",
    )?;
    require(
        !manifest.title.trim().is_empty() && !manifest.summary.trim().is_empty(),
        "empty manifest title or summary",
    )?;
    require(manifest.platform == "linux-x86_64", "unsupported platform")?;
    require(
        (1..=600).contains(&manifest.tester.timeout_seconds),
        "tester timeout must be 1–600 seconds",
    )?;
    validate_argv(&manifest.tester.argv)?;
    require(
        !manifest.profiles.is_empty() && !manifest.stages.is_empty(),
        "empty profiles or stages",
    )?;
    let mut required = BTreeSet::new();
    for (name, profile) in &manifest.profiles {
        require(slug(name), "invalid profile ID")?;
        require(
            matches!(profile.validation.as_str(), "required" | "draft"),
            "invalid profile validation",
        )?;
        if profile.validation == "required" {
            required.insert(name.as_str());
        }
        validate_argv(&profile.build)?;
        validate_argv(&profile.run)?;
    }
    require(
        !required.is_empty(),
        "at least one required profile is necessary",
    )?;
    validate_stages(&manifest, &required)?;
    validate_mutants(&manifest, &required)?;
    let mut checks = BTreeSet::new();
    for check in &manifest.author_checks {
        require(
            slug(&check.id) && checks.insert(&check.id),
            "invalid or duplicate author-check ID",
        )?;
        validate_argv(&check.argv)?;
    }
    Ok(manifest)
}

fn validate_stages(manifest: &Manifest, required: &BTreeSet<&str>) -> Result<()> {
    let mut ids = BTreeSet::new();
    let mut tests = BTreeSet::new();
    for (index, stage) in manifest.stages.iter().enumerate() {
        require(ids.insert(&stage.id), "duplicate stage ID")?;
        let predecessor = index
            .checked_sub(1)
            .map(|previous| &manifest.stages[previous].id);
        require(
            stage.requires.iter().eq(predecessor),
            "stages must form one ordered predecessor chain",
        )?;
        require(
            stage
                .minutes
                .is_some_and(|minutes| (1..=240).contains(&minutes)),
            "stage minutes must be 1–240",
        )?;
        require(!stage.title.trim().is_empty(), "empty stage title")?;
        require(!stage.tests.is_empty(), "empty stage test set")?;
        for test in &stage.tests {
            require(
                slug(test) && tests.insert(test),
                "invalid or reused test ID",
            )?;
        }
        require(
            required
                .iter()
                .all(|profile| stage.solutions.contains_key(*profile)),
            "missing required profile solution",
        )?;
        require(
            stage
                .solutions
                .keys()
                .all(|profile| manifest.profiles.contains_key(profile)),
            "unknown solution profile",
        )?;
    }
    Ok(())
}

fn validate_mutants(manifest: &Manifest, required: &BTreeSet<&str>) -> Result<()> {
    let mut ids = BTreeSet::new();
    let mut covered = BTreeSet::new();
    for mutant in &manifest.mutants {
        require(
            slug(&mutant.id) && ids.insert(&mutant.id),
            "invalid or duplicate mutant ID",
        )?;
        require(
            manifest.profiles.contains_key(&mutant.profile),
            "unknown mutant profile",
        )?;
        let stage = manifest
            .stages
            .iter()
            .find(|stage| stage.id == mutant.stage)
            .ok_or_else(|| crate::Error::Invalid("unknown mutant stage".into()))?;
        let mut tests = BTreeSet::new();
        require(!mutant.kill_tests.is_empty(), "empty mutant kill tests")?;
        for test in &mutant.kill_tests {
            require(
                stage.tests.contains(test) && tests.insert(test),
                "invalid or duplicate mutant kill test",
            )?;
        }
        covered.insert((mutant.profile.as_str(), &stage.id));
    }
    for profile in required {
        for stage in &manifest.stages {
            require(
                covered.contains(&(*profile, &stage.id)),
                "every required profile/stage needs a calibration mutant",
            )?;
        }
    }
    Ok(())
}

/// Arguments remain argv entries, never shell-expanded strings.
pub fn validate_argv(argv: &[String]) -> Result<()> {
    require(!argv.is_empty(), "empty argv")?;
    for argument in argv {
        require(
            !argument.is_empty() && !argument.contains('\0'),
            "empty argument or NUL",
        )?;
        let mut rest = argument.as_str();
        while let Some(start) = rest.find(['{', '}']) {
            require(
                rest.as_bytes()[start] == b'{',
                "unmatched argv placeholder brace",
            )?;
            let suffix = &rest[start + 1..];
            let end = suffix
                .find('}')
                .ok_or_else(|| crate::Error::Invalid("unclosed argv placeholder".into()))?;
            require(
                matches!(&suffix[..end], "pack" | "workspace" | "artifact" | "run"),
                "unknown argv placeholder",
            )?;
            rest = &suffix[end + 1..];
        }
    }
    Ok(())
}
