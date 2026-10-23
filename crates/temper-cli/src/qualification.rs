use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use temper_runtime::{
    Error, Result,
    catalog::{self, Pack},
};

use crate::bundled;

fn validate(receipt: &Value, pack: &Pack) -> bool {
    receipt["schema_version"] == 1
        && receipt["status"] == "pass"
        && receipt["pack_id"].as_str() == Some(pack.manifest().id.as_str())
        && receipt["pack_version"].as_str() == Some(pack.manifest().version.as_str())
        && receipt["pack_digest"].as_str() == Some(pack.digest().as_str())
        && receipt["pack_unchanged"] == true
        && receipt["gates"].as_array().is_some_and(|gates| {
            !gates.is_empty() && gates.iter().all(|gate| gate["passed"] == true)
        })
        && receipt["qualified_profiles"]
            .as_array()
            .is_some_and(|profiles| {
                pack.manifest()
                    .profiles
                    .iter()
                    .filter(|(_, profile)| profile.validation == "required")
                    .all(|(name, _)| {
                        profiles
                            .iter()
                            .any(|profile| profile.as_str() == Some(name))
                    })
            })
}

fn read(path: &Path, pack: &Pack) -> Result<Option<Value>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > 1024 * 1024 {
        return Err(Error::invalid(
            "temper::qualification",
            "Qualification receipt is not a bounded regular file",
        ));
    }
    let receipt: Value = serde_json::from_slice(&fs::read(path)?)?;
    if validate(&receipt, pack) {
        Ok(Some(receipt))
    } else {
        Ok(None)
    }
}

pub fn status(pack: &Pack) -> Result<Value> {
    let name = format!(
        "{}.json",
        pack.digest().as_str().trim_start_matches("sha256:")
    );
    let local = catalog::data_dir()?.join("qualifications").join(&name);
    let receipt = match read(&local, pack)? {
        Some(receipt) => Some(receipt),
        None => {
            let relative = format!("catalog/qualifications/{name}");
            bundled::FILES
                .iter()
                .find(|(path, _, _)| *path == relative)
                .map(|(_, bytes, _)| serde_json::from_slice::<Value>(bytes))
                .transpose()?
                .filter(|receipt| validate(receipt, pack))
        }
    };
    Ok(match receipt {
        Some(receipt) => json!({"status":"qualified","pack_digest":pack.digest(),
            "profiles":receipt["qualified_profiles"],"validator_sha256":receipt["validator_sha256"],
            "scope":"Author qualification of these exact pack bytes; trusted native execution, not a sandbox"}),
        None => {
            json!({"status":"not-recorded","pack_digest":pack.digest(),"next":"temper pack verify PACK"})
        }
    })
}

pub fn record(pack: &Pack, receipt: &Value) -> Result<()> {
    if !validate(receipt, pack) {
        return Err(Error::invalid(
            "temper::qualification",
            "Qualification receipt does not prove this exact pack/profile matrix",
        ));
    }
    let root = catalog::data_dir()?.join("qualifications");
    fs::create_dir_all(&root)?;
    let path = root.join(format!(
        "{}.json",
        pack.digest().as_str().trim_start_matches("sha256:")
    ));
    let mut temporary = tempfile::NamedTempFile::new_in(&root)?;
    serde_json::to_writer_pretty(temporary.as_file_mut(), receipt)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    fs::File::open(root)?.sync_all()?;
    Ok(())
}
