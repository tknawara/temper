use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use temper_protocol::Stage;
use temper_runtime::{
    Error, Result,
    workspace::{self, Workspace},
};

use crate::args::SolutionCommand;
use crate::commands::Report;

fn selected<'a>(ws: &'a Workspace, requested: Option<&str>) -> Result<&'a Stage> {
    let index = match requested {
        Some(id) => ws
            .pack()
            .manifest()
            .stages
            .iter()
            .position(|stage| stage.id.as_str() == id)
            .ok_or_else(|| Error::invalid("temper::stage", format!("Unknown stage {id}")))?,
        None => ws
            .progress()
            .current
            .min(ws.pack().manifest().stages.len().saturating_sub(1)),
    };
    if index > ws.progress().current {
        return Err(Error::invalid(
            "temper::stage",
            "Finish the current stage before selecting a later stage",
        ));
    }
    ws.pack()
        .manifest()
        .stages
        .get(index)
        .ok_or_else(|| Error::invalid("temper::stage", "Pack has no stage"))
}

pub fn hint(ws: &Workspace, level: usize, requested: Option<&str>) -> Result<Report> {
    let stage = selected(ws, requested)?;
    let hints: Vec<String> =
        serde_json::from_slice(&fs::read(ws.pack().root().join(stage.hints.as_str()))?)?;
    if level == 0 || level > hints.len() {
        return Err(Error::invalid(
            "temper::hint",
            format!("Choose a hint level from 1 to {}", hints.len()),
        ));
    }
    let _lock = workspace::lock(ws)?;
    workspace::record_event(ws, "hint", &stage.id, &json!({"level":level}))?;
    Ok(Report::success(
        json!({"stage_id":stage.id,"level":level,"hints":hints[..level],"assistance_recorded":true}),
    ))
}

pub fn solution(ws: &Workspace, command: &SolutionCommand) -> Result<Report> {
    let SolutionCommand::Show {
        stage: requested,
        profile,
    } = command;
    let stage = selected(ws, requested.as_deref())?;
    let profile = profile.as_deref().unwrap_or(&ws.project().profile);
    let relative = stage.solutions.get(profile).ok_or_else(|| {
        Error::invalid(
            "temper::solution",
            format!("No stage solution for profile {profile}"),
        )
    })?;
    let root = ws.pack().root().join(relative.as_str());
    let mut files = Vec::new();
    collect(&root, &root, &mut files)?;
    let explanation = fs::read_to_string(ws.pack().root().join(stage.explanation.as_str()))?;
    let _lock = workspace::lock(ws)?;
    workspace::record_event(ws, "solution", &stage.id, &json!({"profile":profile}))?;
    Ok(Report::success(
        json!({"stage_id":stage.id,"profile":profile,"files":files,"explanation":explanation,"assistance_recorded":true,"workspace_unchanged":true}),
    ))
}

fn collect(root: &Path, directory: &Path, output: &mut Vec<Value>) -> Result<()> {
    let mut entries = fs::read_dir(directory)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            return Err(Error::invalid(
                "temper::solution",
                "Symlink in pinned solution",
            ));
        }
        if file_type.is_dir() {
            collect(root, &entry.path(), output)?;
        } else if file_type.is_file() {
            if entry.metadata()?.len() > 1024 * 1024 {
                return Err(Error::invalid(
                    "temper::solution",
                    "Solution source exceeds 1 MiB display limit",
                ));
            }
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .map_err(|error| Error::invalid("temper::solution", error.to_string()))?;
            let bytes = fs::read(&path)?;
            let content = match String::from_utf8(bytes) {
                Ok(text) => json!({"encoding":"utf8","content":text}),
                Err(error) => {
                    use base64::Engine;
                    json!({"encoding":"base64","content":base64::engine::general_purpose::STANDARD.encode(error.into_bytes())})
                }
            };
            output.push(json!({"path":relative,"source":content}));
        }
    }
    Ok(())
}
