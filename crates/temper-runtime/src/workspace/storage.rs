use super::{Workspace, local_dir, reject_symlink};
use crate::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use temper_core::StageId;

pub(crate) fn connection(ws: &Workspace) -> Result<Connection> {
    let local = local_dir(ws)?;
    let path = local.join("state.sqlite");
    reject_symlink(&path)?;
    for name in [
        "state.sqlite-wal",
        "state.sqlite-shm",
        "state.sqlite-journal",
    ] {
        reject_symlink(&local.join(name))?;
    }
    let connection = Connection::open(path)?;
    connection.busy_timeout(std::time::Duration::from_secs(5))?;
    connection.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
        CREATE TABLE IF NOT EXISTS events (id INTEGER PRIMARY KEY, time TEXT NOT NULL, kind TEXT NOT NULL, stage TEXT NOT NULL, value TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS journal (id TEXT PRIMARY KEY, phase TEXT NOT NULL, record TEXT NOT NULL);")?;
    Ok(connection)
}
pub fn record_event(ws: &Workspace, kind: &str, stage: &StageId, value: &Value) -> Result<()> {
    connection(ws)?.execute(
        "INSERT INTO events(time,kind,stage,value) VALUES (?1,?2,?3,?4)",
        params![
            chrono::Utc::now().to_rfc3339(),
            kind,
            stage.as_str(),
            serde_json::to_string(value)?
        ],
    )?;
    Ok(())
}
pub fn events(ws: &Workspace) -> Result<Vec<Value>> {
    let connection = connection(ws)?;
    let mut statement =
        connection.prepare("SELECT id,time,kind,stage,value FROM events ORDER BY id")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    let mut values = Vec::new();
    for row in rows {
        let (id, time, kind, stage, value) = row?;
        values.push(json!({"id":id,"time":time,"kind":kind,"stage":stage,"value":serde_json::from_str::<Value>(&value)?}));
    }
    Ok(values)
}
pub fn note(ws: &Workspace, text: &str) -> Result<()> {
    let stage = ws
        .pack
        .manifest
        .stages
        .get(ws.progress.current)
        .or_else(|| ws.pack.manifest.stages.last())
        .ok_or_else(|| Error::invalid("temper::stage", "pack has no stages"))?;
    record_event(ws, "note", &stage.id, &json!({"text":text}))
}
pub fn last_note(ws: &Workspace) -> Result<Option<String>> {
    let connection = connection(ws)?;
    let text: Option<String> = connection
        .query_row(
            "SELECT value FROM events WHERE kind='note' ORDER BY id DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    text.map(|text| {
        let value: Value = serde_json::from_str(&text)?;
        value
            .get("text")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| Error::invalid("temper::state", "invalid stored note"))
    })
    .transpose()
}
pub fn assistance(ws: &Workspace) -> Result<Value> {
    let Some(stage) = ws.pack.manifest.stages.get(ws.progress.current) else {
        return Ok(json!({"hint_level":0,"solution_revealed":false}));
    };
    let mut hint = 0u64;
    let mut solution = false;
    for event in events(ws)? {
        if event["stage"].as_str() != Some(stage.id.as_str()) {
            continue;
        }
        match event["kind"].as_str() {
            Some("hint") | Some("hint-revealed") => {
                hint = hint.max(event["value"]["level"].as_u64().unwrap_or(1))
            }
            Some("solution") | Some("solution-revealed") => solution = true,
            _ => {}
        }
    }
    Ok(json!({"hint_level":hint,"solution_revealed":solution}))
}
