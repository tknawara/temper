use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use temper_protocol::{Status, native};
use temper_runtime::{
    Error, Result, catalog, lessons, observability, process, runner, submission, workspace,
};

use crate::args::{CatalogCommand, Cli, Command, DebugCommand, PackCommand, ServerCommand};
use crate::{assistance, bundled, doctor, qualification};

pub struct Report {
    pub data: Value,
    pub code: u8,
}

impl Report {
    pub fn success(data: Value) -> Self {
        Self { data, code: 0 }
    }
    fn outcome(data: Value, status: Status) -> Self {
        let cancelled = data
            .get("error_code")
            .or_else(|| data.get("run").and_then(|run| run.get("error_code")))
            .and_then(Value::as_str)
            == Some("temper::cancellation");
        Self {
            data,
            code: if cancelled {
                130
            } else {
                match status {
                    Status::Pass => 0,
                    Status::Fail => 1,
                    Status::Error => 2,
                }
            },
        }
    }
}

pub fn dispatch(cli: &Cli) -> Result<Report> {
    match cli.command.as_ref() {
        Some(Command::Catalog { command }) => catalog_command(command),
        Some(Command::Start {
            exercise,
            profile,
            version,
            dir,
        }) => {
            bundled::ensure_catalog()?;
            let pack = catalog::find(exercise, version.as_deref())?;
            let ws = workspace::start(pack, profile, dir)?;
            resume(&ws, cli)
        }
        Some(Command::Doctor) => doctor::report(),
        Some(Command::Pack { command }) => pack_command(command),
        Some(Command::Serve { .. }) | Some(Command::Logs { .. }) => Err(Error::invalid(
            "temper::internal",
            "command requires direct dispatch",
        )),
        _ => workspace_command(cli),
    }
}

fn catalog_command(command: &CatalogCommand) -> Result<Report> {
    let packs = match command {
        CatalogCommand::Add { path } => catalog::register(path)?,
        CatalogCommand::List => {
            bundled::ensure_catalog()?;
            catalog::list()?
        }
    };
    let exercises: Vec<_> = packs
        .iter()
        .map(|pack| -> Result<Value> {
            Ok(json!({
                "id": pack.manifest().id, "version": pack.manifest().version,
                "title": pack.manifest().title, "summary": pack.manifest().summary,
                "digest": pack.digest(), "profiles": pack.manifest().profiles,
                "qualification":qualification::status(pack)?,"stages": pack.manifest().stages.len(),
            }))
        })
        .collect::<Result<_>>()?;
    Ok(Report::success(json!({"exercises": exercises})))
}

fn workspace_command(cli: &Cli) -> Result<Report> {
    let directory = std::env::current_dir()?;
    if !directory
        .ancestors()
        .any(|path| path.join(".temper/project.json").is_file())
    {
        return Err(Error::invalid(
            "temper::workspace",
            "No exercise here. Run temper catalog list, then temper start EXERCISE --dir PATH.",
        ));
    }
    let mut ws = workspace::load(&directory)?;
    match cli.command.as_ref() {
        None | Some(Command::Resume) => resume(&ws, cli),
        Some(Command::Test { stage }) => {
            let _lock = workspace::lock(&ws)?;
            let report = runner::run(&ws, stage.as_deref())?;
            let status = report.status;
            Ok(Report::outcome(serde_json::to_value(report)?, status))
        }
        Some(Command::Submit { open }) => {
            let mut value = submission::submit(&mut ws)?;
            let status = match value["status"].as_str() {
                Some("pass") => Status::Pass,
                Some("fail") => Status::Fail,
                _ => Status::Error,
            };
            if status == Status::Pass && ws.progress().current < ws.pack().manifest().stages.len() {
                match lessons::ensure(&ws) {
                    Ok(url) => {
                        value["url"] = json!(url);
                        if *open {
                            open_or_record(&url, &mut value);
                        }
                    }
                    Err(error) => record_server_warning(&mut value, &error),
                }
            }
            value["exercise_complete"] =
                json!(ws.progress().current == ws.pack().manifest().stages.len());
            Ok(Report::outcome(value, status))
        }
        Some(Command::Checkpoint { message }) => {
            Ok(Report::success(submission::checkpoint(&mut ws, message)?))
        }
        Some(Command::Hint { level, stage }) => assistance::hint(&ws, *level, stage.as_deref()),
        Some(Command::Solution { command }) => assistance::solution(&ws, command),
        Some(Command::Status) => status(&ws),
        Some(Command::Note { text }) => {
            let _lock = workspace::lock(&ws)?;
            workspace::note(&ws, text)?;
            Ok(Report::success(json!({"note": text})))
        }
        Some(Command::Server { command }) => match command {
            ServerCommand::Stop => {
                lessons::stop(&ws)?;
                Ok(Report::success(json!({"server": "stopped"})))
            }
            ServerCommand::Status => Ok(Report::success(lessons::status(&ws)?)),
        },
        Some(Command::Debug {
            command: DebugCommand::Bundle { run, output },
        }) => {
            observability::bundle(&ws, run, output)?;
            Ok(Report::success(
                json!({"run_id": run, "output": native::value(output.as_os_str())}),
            ))
        }
        _ => Err(Error::invalid(
            "temper::internal",
            "unexpected workspace command",
        )),
    }
}

fn resume(ws: &workspace::Workspace, cli: &Cli) -> Result<Report> {
    let mut value = json!({
        "exercise": ws.project().pack_id, "profile": ws.project().profile, "workspace": native::value(ws.root().as_os_str()),
        "profile_validation": ws.pack().manifest().profiles.get(&ws.project().profile).map(|profile| &profile.validation),
        "completed": ws.progress().completed, "note": workspace::last_note(ws)?,
        "session_minutes": cli.minutes,
    });
    if let Some(stage) = ws.pack().manifest().stages.get(ws.progress().current) {
        value["stage"] = serde_json::to_value(stage)?;
        let url = match lessons::ensure(ws) {
            Ok(url) => url,
            Err(error) if matches!(cli.command, Some(Command::Start { .. })) => {
                record_server_warning(&mut value, &error);
                return Ok(Report::success(value));
            }
            Err(error) => return Err(error),
        };
        value["url"] = json!(url);
        value["next"] =
            json!("Edit your source, then run temper test. Use --minutes 10 for a small step.");
        if !cli.no_open && !cli.json && !cli.jsonl {
            open_or_record(&url, &mut value);
        }
    } else {
        value["exercise_complete"] = json!(true);
        value["next"] = json!("Exercise complete. Revisit a stage with temper test --stage STAGE.");
    }
    Ok(Report::success(value))
}

fn open_or_record(url: &str, value: &mut Value) {
    if let Err(error) = lessons::open(url) {
        value["browser_warning"] = crate::error_details(&error);
        observability::event(
            "browser.open_failed",
            json!({"code":error.code(),"message":error.to_string(),"causes":crate::error_causes(&error)}),
        );
    } else {
        value["browser_opened"] = json!(true);
    }
}

fn record_server_warning(value: &mut Value, error: &Error) {
    value["server_warning"] = crate::error_details(error);
    value["next"] = json!(
        "Your exercise state is saved. Run temper --no-open in the exercise directory to retry the lesson preview."
    );
    observability::event(
        "lesson.unavailable",
        json!({"error_code":error.code(),"message":error.to_string(),"causes":crate::error_causes(error)}),
    );
}

fn status(ws: &workspace::Workspace) -> Result<Report> {
    let events = workspace::events(ws)?;
    let recent: Vec<_> = events.iter().rev().take(10).cloned().collect();
    let mut reviews: Vec<_> = ws.progress().completed.iter().map(|stage| {
        let assistance = &ws.progress().assistance[stage.as_str()];
        let (priority, reason) = if assistance["solution_revealed"] == true {
            (0, "A solution was revealed; revisit this concept when ready")
        } else if assistance["hint_level"].as_u64().is_some_and(|level| level > 0) {
            (1, "Hints helped this completion; try a small independent revisit")
        } else {
            (2, "Completed concept; revisit to reinforce it")
        };
        json!({"stage_id":stage,"priority":priority,"reason":reason,"command":format!("temper test --stage {stage}")})
    }).collect();
    reviews.sort_by_key(|review| review["priority"].as_u64());
    Ok(Report::success(json!({
        "exercise":ws.project().pack_id,"profile":ws.project().profile,"pack_digest":ws.project().pack_digest,
        "current":ws.progress().current,"stage":ws.pack().manifest().stages.get(ws.progress().current),
        "completed":ws.progress().completed,"exercise_complete":ws.progress().current == ws.pack().manifest().stages.len(),
        "assistance":workspace::assistance(ws)?,"recent":recent,"note":workspace::last_note(ws)?,
        "reviews":reviews,"review_policy":"Explicit heuristic; completion is not proof of mastery",
    })))
}

fn pack_command(command: &PackCommand) -> Result<Report> {
    match command {
        PackCommand::Lint { path } => {
            let pack = catalog::load_pack(path)?;
            Ok(Report::success(
                json!({"id":pack.manifest().id,"version":pack.manifest().version,"digest":pack.digest(),"lint":"pass","qualification":"not executed"}),
            ))
        }
        PackCommand::Verify(args) => verify_pack(&args.path, args.out.as_deref()),
    }
}

fn verify_pack(path: &Path, out: Option<&Path>) -> Result<Report> {
    let pack = catalog::load_pack(path)?;
    let bundle = bundled::install()?;
    let output = match out {
        Some(path) if path.is_absolute() => path.to_path_buf(),
        Some(path) => std::env::current_dir()?.join(path),
        None => catalog::state_dir()?
            .join("qualification")
            .join(uuid::Uuid::new_v4().to_string()),
    };
    let output = normalized_destination(&output)?;
    if output.exists() {
        return Err(Error::invalid(
            "temper::output-exists",
            "Qualification needs a fresh output directory",
        ));
    }
    if output.starts_with(pack.root()) {
        return Err(Error::invalid(
            "temper::pack-output",
            "Qualification evidence must be outside the immutable pack",
        ));
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let log = output.with_extension("log");
    let argv = vec![
        "python3".into(),
        bundle.join("tools/catalog_tool.py").into_os_string(),
        "verify".into(),
        pack.root().as_os_str().to_owned(),
        "--out".into(),
        output.as_os_str().to_owned(),
    ];
    let outcome = process::run(&argv, &bundle, &log, Duration::from_secs(3600))?;
    match outcome.termination {
        process::Termination::Cancelled => {
            return Err(Error::invalid(
                "temper::cancellation",
                "author qualification cancelled; owned process tree terminated",
            ));
        }
        process::Termination::TimedOut => {
            return Err(Error::invalid(
                "temper::timeout",
                "author qualification exceeded its deadline",
            ));
        }
        process::Termination::Exited if outcome.code == Some(0) => {}
        process::Termination::Exited => {
            return Err(Error::invalid(
                "temper::qualification",
                format!(
                    "Author qualification failed (exit {:?}, signal {:?}); evidence {} and log {}",
                    outcome.code,
                    outcome.signal,
                    output.display(),
                    log.display()
                ),
            ));
        }
    }
    let mut receipt: Value =
        serde_json::from_slice(&std::fs::read(output.join("qualification.json"))?)?;
    qualification::record(&pack, &receipt)?;
    receipt["output"] = native::value(output.as_os_str());
    Ok(Report::success(receipt))
}

fn normalized_destination(path: &Path) -> Result<std::path::PathBuf> {
    let mut resolved = std::path::PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                resolved.pop();
            }
            _ => {
                resolved.push(component);
                match std::fs::symlink_metadata(&resolved) {
                    Ok(_) => resolved = resolved.canonicalize()?,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
    }
    Ok(resolved)
}
