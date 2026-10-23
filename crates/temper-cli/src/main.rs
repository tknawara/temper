#![forbid(unsafe_code)]

mod args;
mod assistance;
mod bundled;
mod commands;
mod doctor;
mod progress;
mod qualification;
mod render;

use std::error::Error as StdError;
use std::io::{self, Write};
use std::process::ExitCode;

use clap::Parser;
use serde_json::{Value, json};
use temper_runtime::{Error, Result, lessons, observability, process, workspace};

use args::{Cli, Command};

fn main() -> ExitCode {
    let cli = Cli::parse();
    match execute(&cli) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            let envelope = failure(&cli, &error, None);
            if let Err(output_error) = emit(&cli, &envelope) {
                eprintln!(
                    "temper::output: {}",
                    render::sanitize(&output_error.to_string())
                );
            }
            ExitCode::from(2)
        }
    }
}

fn execute(cli: &Cli) -> Result<u8> {
    if let Some(Command::Serve { workspace, session }) = &cli.command {
        let log = observability::init("__serve")?;
        let result = lessons::serve(workspace, session);
        if let Err(error) = &result {
            observability::event(
                "server.error",
                json!({"error_code":error.code(),"message":error.to_string(),"causes":error_causes(error)}),
            );
        }
        log.finish()?;
        result?;
        return Ok(0);
    }
    if let Some(Command::Logs { run, .. }) = &cli.command {
        return show_logs(cli, run.as_deref());
    }
    process::install_ctrlc()?;
    let log = observability::init(cli.command_name())?;
    let log_path = log.path().to_path_buf();
    let session = log.session_id().to_owned();
    let progress = progress::Progress::start(cli);
    let result = commands::dispatch(cli);
    progress.finish()?;
    let (envelope, code) = match result {
        Ok(report) => (
            json!({"schema_version":1,"command":cli.command_name(),"ok":report.code == 0,"session_id":session,"data":report.data}),
            report.code,
        ),
        Err(error) => {
            let envelope = failure(cli, &error, Some(&session));
            observability::event(
                "command.error",
                json!({"error_code":error.code(),"message":envelope["error"]["message"],"causes":envelope["error"]["causes"]}),
            );
            (
                envelope,
                if error.code() == "temper::cancellation" {
                    130
                } else {
                    2
                },
            )
        }
    };
    observability::event("command.result", json!({"exit_code":code,"ok":code == 0}));
    log.finish()?;
    if cli.jsonl {
        io::stdout().lock().write_all(&std::fs::read(log_path)?)?;
    } else {
        emit(cli, &envelope)?;
    }
    Ok(code)
}

fn emit(cli: &Cli, envelope: &Value) -> io::Result<()> {
    if cli.jsonl {
        let event = json!({
            "schema_version":1,"timestamp":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),
            "level":"error","target":"temper","event":"report.error",
            "fields":{"command":cli.command_name(),"message":envelope["error"]["message"],"log_available":false},
            "error":{"code":envelope["error"]["code"],"causes":envelope["error"]["causes"],"evidence":[]},
        });
        let mut writer = io::stdout().lock();
        serde_json::to_writer(&mut writer, &event)?;
        writeln!(writer)
    } else if cli.json {
        let mut writer = io::stdout().lock();
        serde_json::to_writer(&mut writer, envelope)?;
        writeln!(writer)
    } else {
        render::human(cli, envelope)
    }
}

fn error_causes(error: &Error) -> Vec<String> {
    let mut causes = Vec::new();
    let mut cause = error.source();
    while let Some(source) = cause {
        if causes.len() == 8 {
            break;
        }
        causes.push(source.to_string().chars().take(4096).collect::<String>());
        cause = source.source();
    }
    causes
}

fn error_details(error: &Error) -> Value {
    json!({"code":error.code(),"message":error.to_string(),"causes":error_causes(error)})
}

fn failure(cli: &Cli, error: &Error, session: Option<&str>) -> Value {
    json!({"schema_version":1,"command":cli.command_name(),"ok":false,"session_id":session,
        "error":error_details(error)})
}

fn show_logs(cli: &Cli, run: Option<&str>) -> Result<u8> {
    let cwd = std::env::current_dir()?;
    let ws = if cwd
        .ancestors()
        .any(|path| path.join(".temper/project.json").is_file())
    {
        Some(workspace::load(&cwd)?)
    } else {
        None
    };
    let path = observability::logs(ws.as_ref(), run)?;
    let content = std::fs::read(&path)?;
    if cli.jsonl {
        io::stdout().lock().write_all(&content)?;
    } else if cli.json {
        let mut events = Vec::new();
        let mut corrupt_lines = Vec::new();
        for (index, line) in content.split(|byte| *byte == b'\n').enumerate() {
            if line.is_empty() {
                continue;
            }
            match serde_json::from_slice::<Value>(line) {
                Ok(event) => events.push(event),
                Err(error) => {
                    corrupt_lines.push(json!({"line":index + 1,"error":error.to_string()}))
                }
            }
        }
        let complete = corrupt_lines.is_empty()
            && events
                .iter()
                .rev()
                .find(|event| event["event"] != "span.end")
                .is_some_and(|event| {
                    matches!(event["event"].as_str(), Some("command.end" | "attempt.end"))
                });
        emit(
            cli,
            &json!({"schema_version":1,"command":"logs","ok":true,"data":{"path":temper_protocol::native::value(path.as_os_str()),"events":events,"corrupt_lines":corrupt_lines,"complete":complete}}),
        )?;
    } else {
        io::stderr()
            .lock()
            .write_all(render::sanitize(&String::from_utf8_lossy(&content)).as_bytes())?;
    }
    Ok(0)
}
