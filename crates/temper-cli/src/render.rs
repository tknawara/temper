use std::io::{self, IsTerminal, Write};

use serde_json::Value;
use unicode_width::UnicodeWidthChar;

use crate::args::{Cli, Policy};

pub fn sanitize(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for character in text.chars() {
        if (character.is_control() && character != '\n' && character != '\t')
            || matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            output.extend(character.escape_default());
        } else {
            output.push(character);
        }
    }
    output
}

pub fn color_enabled(cli: &Cli) -> bool {
    if std::env::var_os("NO_COLOR").is_some()
        || std::env::var("TERM").is_ok_and(|value| value == "dumb")
    {
        return false;
    }
    match cli.color {
        Policy::Always => true,
        Policy::Never => false,
        Policy::Auto => io::stderr().is_terminal(),
    }
}

fn width() -> usize {
    terminal_size::terminal_size()
        .map(|(width, _)| usize::from(width.0))
        .unwrap_or(80)
        .max(20)
}

fn line(writer: &mut impl Write, text: &str) -> io::Result<()> {
    let limit = width();
    let mut column = 0;
    for character in sanitize(text).chars() {
        if character == '\n' {
            writeln!(writer)?;
            column = 0;
            continue;
        }
        let columns = if character == '\t' {
            4
        } else {
            character.width().unwrap_or(0)
        };
        if column > 0 && column + columns > limit {
            writeln!(writer)?;
            column = 0;
        }
        if character == '\t' {
            write!(writer, "    ")?;
        } else {
            write!(writer, "{character}")?;
        }
        column += columns;
    }
    writeln!(writer)
}

fn render_error(writer: &mut impl Write, error: &Value) -> io::Result<()> {
    line(
        writer,
        &format!("{}: {}", text(&error["code"]), text(&error["message"])),
    )?;
    if let Some(causes) = error["causes"].as_array() {
        for cause in causes {
            line(writer, &format!("  caused by: {}", text(cause)))?;
        }
    }
    Ok(())
}

pub fn human(cli: &Cli, envelope: &Value) -> io::Result<()> {
    let mut writer = io::stderr().lock();
    if let Some(error) = envelope.get("error") {
        return render_error(&mut writer, error);
    }
    let data = &envelope["data"];
    let summary = if envelope["ok"] == true {
        "ok"
    } else {
        "not accepted"
    };
    let colored_success = color_enabled(cli) && envelope["ok"] == true;
    if colored_success {
        write!(writer, "\x1b[32m")?;
    }
    write!(writer, "{}: {summary}", cli.command_name())?;
    if colored_success {
        write!(writer, "\x1b[0m")?;
    }
    writeln!(writer)?;
    if let Some(exercises) = data["exercises"].as_array() {
        for exercise in exercises {
            line(
                &mut writer,
                &format!(
                    "  {}@{} — {}",
                    text(&exercise["id"]),
                    text(&exercise["version"]),
                    text(&exercise["title"])
                ),
            )?;
            line(
                &mut writer,
                &format!(
                    "    qualification: {}",
                    text(&exercise["qualification"]["status"])
                ),
            )?;
            if let Some(profiles) = exercise["profiles"].as_object() {
                for (name, profile) in profiles {
                    line(
                        &mut writer,
                        &format!("    {name}: {}", text(&profile["validation"])),
                    )?;
                }
            }
        }
    }
    render_learning(&mut writer, data)?;
    render_run(&mut writer, data)?;
    if !data["run"].is_null() {
        render_run(&mut writer, &data["run"])?;
    }
    for key in [
        "note",
        "url",
        "next",
        "workspace",
        "output",
        "commit",
        "server",
    ] {
        if let Some(value) = data.get(key).filter(|value| !value.is_null()) {
            line(&mut writer, &format!("{key}: {}", text(value)))?;
        }
    }
    for key in ["browser_warning", "server_warning"] {
        if let Some(error) = data.get(key).filter(|value| !value.is_null()) {
            line(&mut writer, key)?;
            render_error(&mut writer, error)?;
        }
    }
    if data["exercise_complete"] == true {
        line(&mut writer, "Exercise complete. All stages submitted.")?;
    }
    if cli.command_name() == "doctor"
        || (cli.command_name() == "server" && data.get("server").is_none())
    {
        for (key, value) in data.as_object().into_iter().flatten() {
            line(&mut writer, &format!("{key}: {}", text(value)))?;
        }
    }
    Ok(())
}

fn render_learning(writer: &mut impl Write, data: &Value) -> io::Result<()> {
    if let Some(profile) = data.get("profile") {
        let qualifier = data
            .get("profile_validation")
            .and_then(Value::as_str)
            .map_or(String::new(), |value| format!(" ({value})"));
        line(writer, &format!("Profile: {}{qualifier}", text(profile)))?;
    }
    if let Some(stage) = data.get("stage").filter(|value| !value.is_null()) {
        line(
            writer,
            &format!("{} — {}", text(&stage["id"]), text(&stage["title"])),
        )?;
    }
    if let Some(minutes) = data.get("session_minutes") {
        line(
            writer,
            &format!("Session: {minutes} minutes; time never changes stage completion."),
        )?;
    }
    if let Some(hints) = data["hints"].as_array() {
        for (index, hint) in hints.iter().enumerate() {
            line(writer, &format!("Hint {}: {}", index + 1, text(hint)))?;
        }
    }
    if let Some(files) = data["files"].as_array() {
        line(
            writer,
            "Solution reveal recorded. Your working files are unchanged.",
        )?;
        for file in files {
            line(
                writer,
                &format!(
                    "--- {} ({})",
                    text(&file["path"]),
                    text(&file["source"]["encoding"])
                ),
            )?;
            line(writer, &text(&file["source"]["content"]))?;
        }
    }
    if let Some(explanation) = data.get("explanation") {
        line(writer, &text(explanation))?;
    }
    if let Some(reviews) = data["reviews"].as_array() {
        for review in reviews {
            line(
                writer,
                &format!(
                    "Review {}: {} — {}",
                    text(&review["stage_id"]),
                    text(&review["command"]),
                    text(&review["reason"])
                ),
            )?;
        }
    }
    if let Some(assistance) = data.get("assistance") {
        line(writer, &format!("Assistance: {assistance}"))?;
    }
    if let Some(recent) = data["recent"].as_array() {
        for event in recent.iter().take(3) {
            line(writer, &format!("Recent: {event}"))?;
        }
    }
    Ok(())
}

fn render_run(writer: &mut impl Write, run: &Value) -> io::Result<()> {
    if let Some(error) = run.get("error").filter(|value| !value.is_null()) {
        line(
            writer,
            &format!("{}: {}", text(&run["error_code"]), text(error)),
        )?;
        if let Some(causes) = run["causes"].as_array() {
            for cause in causes.iter().skip(1) {
                line(writer, &format!("  caused by: {}", text(cause)))?;
            }
        }
    }
    if let Some(diagnostics) = run["build_diagnostics"].as_array() {
        for diagnostic in diagnostics {
            render_diagnostic(writer, diagnostic)?;
        }
    }
    if let Some(id) = run.get("run_id") {
        line(
            writer,
            &format!("Run {id}; temper logs --run {} --jsonl", text(id)),
        )?;
    }
    let Some(tests) = run["result"]["tests"].as_array() else {
        return Ok(());
    };
    let passed = tests.iter().filter(|test| test["status"] == "pass").count();
    line(
        writer,
        &format!(
            "Testing: {passed}/{} passed — {} ms",
            tests.len(),
            run["result"]["duration_ms"]
        ),
    )?;
    for test in tests.iter().filter(|test| test["status"] != "pass") {
        line(
            writer,
            &format!(
                "{} {}: {}",
                text(&test["status"]),
                text(&test["id"]),
                text(&test["message"])
            ),
        )?;
        if let Some(diagnostics) = test["diagnostics"].as_array() {
            for diagnostic in diagnostics {
                render_diagnostic(writer, diagnostic)?;
            }
        }
    }
    Ok(())
}

fn render_diagnostic(writer: &mut impl Write, diagnostic: &Value) -> io::Result<()> {
    line(
        writer,
        &format!(
            "  {}: {}",
            text(&diagnostic["code"]),
            text(&diagnostic["title"])
        ),
    )?;
    line(writer, &format!("  {}", text(&diagnostic["explanation"])))?;
    if let (Some(labels), Some(sources)) = (
        diagnostic["labels"].as_array(),
        diagnostic["sources"].as_array(),
    ) {
        for label in labels {
            let Some(source) = sources
                .iter()
                .find(|source| source["id"] == label["source_id"])
            else {
                continue;
            };
            line(
                writer,
                &format!(
                    "  --> {} bytes {}..{}: {}",
                    text(&source["name"]),
                    label["start"],
                    label["end"],
                    text(&label["message"])
                ),
            )?;
            let content = text(&source["content"]);
            if source["encoding"] == "base64" {
                use base64::Engine;
                if let Ok(bytes) =
                    base64::engine::general_purpose::STANDARD.decode(content.as_bytes())
                {
                    let start = label["start"]
                        .as_u64()
                        .and_then(|value| usize::try_from(value).ok())
                        .unwrap_or(0)
                        .saturating_sub(8);
                    let end = (start + 48).min(bytes.len());
                    if let Some(excerpt) = bytes.get(start..end) {
                        line(writer, &format!("  {start:08x}: {}", hex::encode(excerpt)))?;
                    }
                }
            } else {
                let start = label["start"]
                    .as_u64()
                    .and_then(|value| usize::try_from(value).ok())
                    .unwrap_or(0);
                let before = content
                    .get(..start)
                    .and_then(|prefix| prefix.rfind('\n'))
                    .map_or(0, |index| index + 1);
                let excerpt: String = content
                    .get(before..)
                    .unwrap_or("")
                    .chars()
                    .take(240)
                    .collect();
                line(writer, &format!("  | {excerpt}"))?;
                let end = label["end"]
                    .as_u64()
                    .and_then(|value| usize::try_from(value).ok())
                    .unwrap_or(start);
                let selected: String = content
                    .get(start..end)
                    .unwrap_or("")
                    .chars()
                    .take(160)
                    .collect();
                let selected = if selected.is_empty() {
                    "<insertion point>".to_owned()
                } else {
                    selected
                };
                line(
                    writer,
                    &format!("  {} labelled bytes: {selected}", text(&label["role"])),
                )?;
            }
        }
    }
    if let Some(help) = diagnostic["help"].as_array() {
        for item in help {
            line(writer, &format!("  help: {}", text(item)))?;
        }
    }
    line(
        writer,
        &format!(
            "  lesson: {}#{}",
            text(&diagnostic["lesson"]["stage_id"]),
            text(&diagnostic["lesson"]["anchor"])
        ),
    )
}

fn text(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}
