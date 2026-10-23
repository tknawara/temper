//! Ignored durable transaction state; a commit object alone is never completion.
use crate::{
    Error, Result,
    workspace::{self, Workspace},
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use temper_core::{GitObjectId, SubmissionId};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SubmissionKind {
    Submit,
    Checkpoint,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    Prepared,
    CommitCreated,
    RefUpdated,
    StateFinalized,
}
impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::CommitCreated => "commit-created",
            Self::RefUpdated => "ref-updated",
            Self::StateFinalized => "state-finalized",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub id: SubmissionId,
    pub phase: Phase,
    pub kind: SubmissionKind,
    pub parent: GitObjectId,
    pub reference: String,
    pub commit: Option<GitObjectId>,
    pub stage_index: usize,
    pub receipt_path: String,
    pub before_progress: Vec<u8>,
    pub after_progress: Vec<u8>,
    pub receipt: Vec<u8>,
    pub index_fingerprint: String,
}
pub fn save(ws: &Workspace, record: &Record) -> Result<()> {
    workspace::connection(ws)?.execute("INSERT INTO journal(id,phase,record) VALUES (?1,?2,?3) ON CONFLICT(id) DO UPDATE SET phase=excluded.phase,record=excluded.record", params![record.id.as_str(), record.phase.as_str(), serde_json::to_string(record)?])?;
    crate::observability::event(
        "submission.journal",
        serde_json::json!({"submission_id":record.id,"phase":record.phase.as_str(),"commit":record.commit,"parent":record.parent}),
    );
    Ok(())
}
pub fn pending(ws: &Workspace) -> Result<Vec<Record>> {
    let connection = workspace::connection(ws)?;
    let mut statement = connection
        .prepare("SELECT record FROM journal WHERE phase != 'state-finalized' ORDER BY rowid")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let mut records = Vec::new();
    for row in rows {
        records.push(serde_json::from_str(&row?)?);
    }
    Ok(records)
}
pub fn boundary(ws: &Workspace, record: &mut Record, phase: Phase) -> Result<()> {
    record.phase = phase;
    save(ws, record)?;
    if std::env::var("TEMPER_FAILPOINT").ok().as_deref() == Some(phase.as_str()) {
        if std::env::var("TEMPER_FAILPOINT_ACTION").ok().as_deref() == Some("kill") {
            nix::sys::signal::kill(nix::unistd::getpid(), nix::sys::signal::Signal::SIGKILL)
                .map_err(|error| {
                    Error::context(
                        "temper::failpoint",
                        "cannot inject process termination",
                        error,
                    )
                })?;
        }
        return Err(Error::invalid(
            "temper::interrupted",
            format!("injected interruption after {}", phase.as_str()),
        ));
    }
    Ok(())
}
