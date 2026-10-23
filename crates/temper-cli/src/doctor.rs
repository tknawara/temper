use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use temper_runtime::{Result, catalog, lessons, workspace};

use crate::commands::Report;

fn executable(name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .map(|directory| directory.join(name))
        .find(|path| {
            fs::metadata(path).is_ok_and(|metadata| {
                metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
            })
        })
}

fn tool(name: &str, required: bool) -> Value {
    match executable(name) {
        Some(path) => {
            json!({"name":name,"available":true,"required":required,"path":temper_protocol::native::value(path.as_os_str())})
        }
        None => json!({"name":name,"available":false,"required":required}),
    }
}

pub fn report() -> Result<Report> {
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")?;
    let wsl = kernel.to_ascii_lowercase().contains("microsoft");
    let tools = vec![
        tool("git", true),
        tool("python3", true),
        tool("cargo", true),
        tool("wslview", false),
        tool("xdg-open", false),
        tool("docker", false),
    ];
    let platform_ok = env::consts::OS == "linux" && env::consts::ARCH == "x86_64";
    let mut data = json!({
        "version":env!("CARGO_PKG_VERSION"),"platform":env::consts::OS,"arch":env::consts::ARCH,
        "kernel":kernel.trim(),"wsl":wsl,"tools":tools,"supported":platform_ok,
        "catalog_data":temper_protocol::native::value(catalog::data_dir()?.as_os_str()),"state":temper_protocol::native::value(catalog::state_dir()?.as_os_str()),
        "trusted_execution":"Pack build/test code runs with your user privileges; it is not sandboxed",
        "localhost_forwarding":"Not inferred: open a lesson URL from your Windows browser to verify forwarding",
        "release_prerequisites":"Docker/BuildKit and proof tools are development-only, not required for daily practice",
        "health_scope":"Linux x86_64, Git/Python and the default Rust toolchain, Git identity and any current workspace pin; tools are diagnosed, never silently installed",
    });
    let cwd = env::current_dir()?;
    if has_workspace(&cwd) {
        match workspace::load(&cwd) {
            Ok(ws) => {
                data["workspace"] = json!({"root":temper_protocol::native::value(ws.root().as_os_str()),"pack_digest":ws.project().pack_digest,"pin_valid":true,"profile":ws.project().profile});
                data["server"] = lessons::status(&ws)?;
            }
            Err(error) => {
                data["workspace_error"] = crate::error_details(&error);
            }
        }
    }
    if let Some(path) = executable("git") {
        let output = Command::new(path)
            .args(["var", "GIT_AUTHOR_IDENT"])
            .output()?;
        data["git_identity_configured"] = json!(output.status.success());
    }
    let required_ok = tools
        .iter()
        .all(|item| item["required"] != true || item["available"] == true);
    data["healthy"] = json!(
        platform_ok
            && required_ok
            && data["git_identity_configured"] == true
            && data.get("workspace_error").is_none()
    );
    Ok(Report {
        code: if data["healthy"] == true { 0 } else { 2 },
        data,
    })
}

fn has_workspace(path: &Path) -> bool {
    path.ancestors()
        .any(|ancestor| ancestor.join(".temper/project.json").is_file())
}
