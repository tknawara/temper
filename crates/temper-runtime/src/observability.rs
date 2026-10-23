//! Stable tracing-to-JSONL adapter. Queue overflow drops newest events and counts
//! losses; finish is a barrier and reports capture loss/storage failures.
mod export;
mod layer;
mod storage;
use crate::{Error, Result};
use serde_json::{Value, json};
use std::{
    fs::File,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, mpsc},
    time::Instant,
};
use temper_core::{CandidateDigest, PackDigest, RunId};
use tracing_subscriber::prelude::*;

pub use export::{bundle, logs};
const EVENT_LIMIT: usize = 64 * 1024;
const QUEUE_LIMIT: usize = 1024;
static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

type Sink = Arc<Mutex<storage::Sink>>;
#[derive(Clone)]
struct RunContext {
    id: String,
    pack: String,
    candidate: String,
    sink: Sink,
}
struct State {
    sequence: u64,
    dropped: u64,
    run: Option<RunContext>,
}
struct Shared {
    session_id: String,
    command_id: String,
    started: Instant,
    sender: mpsc::SyncSender<Message>,
    state: Mutex<State>,
    failures: Arc<Mutex<Vec<String>>>,
}
enum Message {
    Record(Vec<u8>, Option<Sink>),
    Flush(Option<Sink>, mpsc::Sender<()>),
}

pub struct LogGuard {
    path: PathBuf,
    session_id: String,
    shared: Arc<Shared>,
    _active: File,
    span: Option<tracing::span::EnteredSpan>,
    finished: bool,
}
pub struct RunLogGuard {
    shared: Arc<Shared>,
    sink: Sink,
    id: String,
    finished: bool,
}

pub fn init(command: &str) -> Result<LogGuard> {
    let session_id = uuid::Uuid::new_v4().to_string();
    let root = storage::log_root()?;
    std::fs::create_dir_all(&root)?;
    storage::prune(&root)?;
    let directory = root.join(&session_id);
    std::fs::create_dir(&directory)?;
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))?;
    let active = storage::active_lock(&directory)?;
    let path = directory.join("events.jsonl");
    let sink = storage::Sink::new(&path)?;
    let (sender, receiver) = mpsc::sync_channel(QUEUE_LIMIT);
    let failures = Arc::new(Mutex::new(Vec::new()));
    let worker_failures = failures.clone();
    std::thread::Builder::new()
        .name("temper-jsonl".into())
        .spawn(move || storage::writer(receiver, sink, worker_failures))?;
    let shared = Arc::new(Shared {
        session_id: session_id.clone(),
        command_id: uuid::Uuid::new_v4().to_string(),
        started: Instant::now(),
        sender,
        state: Mutex::new(State {
            sequence: 0,
            dropped: 0,
            run: None,
        }),
        failures,
    });
    let filter = match std::env::var("TEMPER_LOG") {
        Ok(value) => tracing_subscriber::EnvFilter::try_new(value)
            .map_err(|error| Error::invalid("temper::log_config", error.to_string()))?,
        Err(std::env::VarError::NotPresent) => {
            tracing_subscriber::EnvFilter::new("off,temper=info,temper_runtime=info")
        }
        Err(error) => return Err(Error::invalid("temper::log_config", error.to_string())),
    };
    tracing_subscriber::registry()
        .with(filter)
        .with(layer::Adapter(shared.clone()))
        .try_init()
        .map_err(|e| Error::invalid("temper::logging", e.to_string()))?;
    SHARED
        .set(shared.clone())
        .map_err(|_| Error::invalid("temper::logging", "logging is already initialized"))?;
    std::fs::write(root.join("last"), format!("{session_id}\n"))?;
    let span = tracing::info_span!("command", command = command).entered();
    event("command.start", json!({"command":command}));
    Ok(LogGuard {
        path,
        session_id,
        shared,
        _active: active,
        span: Some(span),
        finished: false,
    })
}

impl LogGuard {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn session_id(&self) -> &str {
        &self.session_id
    }
    pub fn finish(mut self) -> Result<()> {
        event("command.end", json!({}));
        self.span.take();
        self.finished = true;
        self.shared.flush(None)
    }
}
impl Drop for LogGuard {
    fn drop(&mut self) {
        if !self.finished {
            event(
                "command.incomplete",
                json!({"error_code":"temper::command_incomplete"}),
            );
            if let Err(error) = self.shared.flush(None) {
                eprintln!(
                    "temper logging incomplete: {}",
                    storage::safe(&error.to_string())
                );
            }
        }
    }
}
impl RunLogGuard {
    pub fn finish(mut self) -> Result<()> {
        self.finished = true;
        self.complete()
    }
    fn complete(&self) -> Result<()> {
        {
            let mut state = self
                .shared
                .state
                .lock()
                .map_err(|_| Error::invalid("temper::logging", "logging state poisoned"))?;
            if state.run.as_ref().is_some_and(|run| run.id == self.id) {
                state.run = None;
            }
        }
        self.shared.flush(Some(self.sink.clone()))
    }
}
impl Drop for RunLogGuard {
    fn drop(&mut self) {
        if !self.finished
            && let Err(error) = self.complete()
        {
            eprintln!(
                "temper logging incomplete: {}",
                storage::safe(&error.to_string())
            );
        }
    }
}

pub fn run_log(
    path: &Path,
    run_id: &RunId,
    pack: &PackDigest,
    candidate: &CandidateDigest,
) -> Result<RunLogGuard> {
    let shared = SHARED.get().cloned().ok_or_else(|| {
        Error::invalid(
            "temper::logging",
            "observability::init must precede run_log",
        )
    })?;
    let sink = Arc::new(Mutex::new(storage::Sink::new(path)?));
    {
        let mut state = shared
            .state
            .lock()
            .map_err(|_| Error::invalid("temper::logging", "logging state poisoned"))?;
        if state.run.is_some() {
            return Err(Error::invalid(
                "temper::logging",
                "a run log is already active",
            ));
        }
        state.run = Some(RunContext {
            id: run_id.to_string(),
            pack: pack.to_string(),
            candidate: candidate.to_string(),
            sink: sink.clone(),
        });
    }
    Ok(RunLogGuard {
        shared,
        sink,
        id: run_id.to_string(),
        finished: false,
    })
}

pub fn event(event: &str, fields: Value) {
    tracing::info!(target:"temper", event = event, facts = %fields);
}

impl Shared {
    fn emit(
        &self,
        level: &str,
        target: &str,
        event: &str,
        fields: Value,
        span: Option<u64>,
        parent: Option<u64>,
    ) {
        let Ok(mut state) = self.state.lock() else {
            storage::failure(&self.failures, "logging state poisoned".into());
            return;
        };
        state.sequence += 1;
        let mut envelope = json!({"schema_version":1,"timestamp":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),
            "elapsed_ms":self.started.elapsed().as_millis(),"level":level.to_lowercase(),"target":target,"event":event,
            "session_id":self.session_id,"sequence":state.sequence,"command_id":self.command_id,"fields":fields});
        if let Some(span) = span {
            envelope["span_id"] = json!(span.to_string());
        }
        if let Some(parent) = parent {
            envelope["parent_span_id"] = json!(parent.to_string());
        }
        if let Some(run) = &state.run {
            envelope["run_id"] = json!(run.id);
            envelope["pack_digest"] = json!(run.pack);
            envelope["candidate_digest"] = json!(run.candidate);
        }
        if let Some(code) = envelope["fields"]["error_code"].as_str() {
            let causes: Vec<String> = envelope["fields"]["causes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .take(8)
                .map(|cause| cause.chars().take(4096).collect())
                .collect();
            let evidence: Vec<String> = envelope["fields"]["evidence"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .take(32)
                .map(|reference| reference.chars().take(4096).collect())
                .collect();
            envelope["error"] = json!({"code":code,"causes":causes,"evidence":evidence});
            envelope["level"] = json!("error");
        }
        if state.dropped > 0 {
            envelope["fields"]["dropped_records"] = json!(state.dropped);
        }
        let line = match encode(envelope) {
            Ok(line) => line,
            Err(error) => {
                storage::failure(&self.failures, error.to_string());
                return;
            }
        };
        match self.sender.try_send(Message::Record(
            line,
            state.run.as_ref().map(|run| run.sink.clone()),
        )) {
            Ok(()) => {}
            Err(mpsc::TrySendError::Full(_)) => {
                state.dropped += 1;
            }
            Err(mpsc::TrySendError::Disconnected(_)) => {
                storage::failure(&self.failures, "JSONL writer disconnected".into())
            }
        }
    }
    fn flush(&self, run: Option<Sink>) -> Result<()> {
        let (sender, receiver) = mpsc::channel();
        self.sender
            .send(Message::Flush(run, sender))
            .map_err(|_| Error::invalid("temper::logging", "JSONL writer disconnected"))?;
        receiver
            .recv()
            .map_err(|_| Error::invalid("temper::logging", "JSONL writer failed before flush"))?;
        let state = self
            .state
            .lock()
            .map_err(|_| Error::invalid("temper::logging", "logging state poisoned"))?;
        let failures = self
            .failures
            .lock()
            .map_err(|_| Error::invalid("temper::logging", "logging failures poisoned"))?;
        if state.dropped != 0 || !failures.is_empty() {
            return Err(Error::invalid(
                "temper::logging_incomplete",
                format!("{} records dropped; {}", state.dropped, failures.join("; ")),
            ));
        }
        Ok(())
    }
}

fn encode(mut value: Value) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(&value)?;
    if bytes.len() >= EVENT_LIMIT {
        let original = bytes.len();
        let omitted_fields = value["fields"].as_object().map_or(0, serde_json::Map::len);
        value["fields"] =
            json!({"truncated":true,"original_bytes":original,"omitted_fields":omitted_fields});
        value["error"] = json!({"code":"temper::event_truncated","causes":[],"evidence":[]});
        bytes = serde_json::to_vec(&value)?;
    }
    if bytes.len() >= EVENT_LIMIT {
        return Err(Error::invalid(
            "temper::logging",
            "event identity exceeds event budget",
        ));
    }
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jsonl_escapes_controls_and_preserves_numbers() -> Result<()> {
        let line = encode(json!({"fields":{"text":"line\n\u{1b}\u{0}","count":7,"ok":true}}))?;
        assert_eq!(line.iter().filter(|byte| **byte == b'\n').count(), 1);
        let value: Value = serde_json::from_slice(&line)?;
        assert_eq!(value["fields"]["count"].as_u64(), Some(7));
        assert_eq!(value["fields"]["ok"].as_bool(), Some(true));
        assert_eq!(value["fields"]["text"], "line\n\u{1b}\u{0}");
        Ok(())
    }
    #[test]
    fn oversized_events_are_explicitly_truncated() -> Result<()> {
        let line = encode(json!({"event":"test","fields":{"message":"x".repeat(EVENT_LIMIT)}}))?;
        assert!(line.len() <= EVENT_LIMIT);
        let value: Value = serde_json::from_slice(&line)?;
        assert_eq!(value["fields"]["truncated"], true);
        assert_eq!(value["error"]["code"], "temper::event_truncated");
        Ok(())
    }
    fn test_shared(capacity: usize) -> (Arc<Shared>, mpsc::Receiver<Message>) {
        let (sender, receiver) = mpsc::sync_channel(capacity);
        (
            Arc::new(Shared {
                session_id: uuid::Uuid::new_v4().to_string(),
                command_id: uuid::Uuid::new_v4().to_string(),
                started: Instant::now(),
                sender,
                state: Mutex::new(State {
                    sequence: 0,
                    dropped: 0,
                    run: None,
                }),
                failures: Arc::new(Mutex::new(Vec::new())),
            }),
            receiver,
        )
    }
    #[test]
    fn full_queue_counts_dropped_records() -> Result<()> {
        let (shared, receiver) = test_shared(1);
        shared.emit("info", "temper", "first", json!({}), None, None);
        shared.emit("info", "temper", "second", json!({}), None, None);
        assert_eq!(
            shared
                .state
                .lock()
                .map_err(|_| Error::invalid("test", "poisoned"))?
                .dropped,
            1
        );
        let _ = receiver
            .recv()
            .map_err(|e| Error::invalid("test", e.to_string()))?;
        shared.emit("info", "temper", "third", json!({}), None, None);
        let Message::Record(bytes, _) = receiver
            .recv()
            .map_err(|e| Error::invalid("test", e.to_string()))?
        else {
            return Err(Error::invalid("test", "expected record"));
        };
        let event: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(event["fields"]["dropped_records"], 1);
        assert_eq!(event["sequence"], 3);
        Ok(())
    }
    #[test]
    fn tracing_adapter_preserves_causal_identity() -> Result<()> {
        let (shared, receiver) = test_shared(32);
        let subscriber = tracing_subscriber::registry().with(layer::Adapter(shared));
        tracing::subscriber::with_default(subscriber, || {
            let _command = tracing::info_span!("command").entered();
            let _test = tracing::info_span!("test").entered();
            tracing::info!(target:"temper",event="case.outcome", count=7u64, ok=true, text="line\n\u{1b}");
            event(
                "structured.facts",
                json!({"count":9,"escaped":"line\n\u{1b}"}),
            );
        });
        let records: Vec<Value> = receiver
            .try_iter()
            .filter_map(|message| match message {
                Message::Record(line, _) => serde_json::from_slice(&line).ok(),
                Message::Flush(_, _) => None,
            })
            .collect();
        let event = records
            .iter()
            .find(|item| item["event"] == "case.outcome")
            .ok_or_else(|| Error::invalid("test", "missing tracing event"))?;
        assert_eq!(event["fields"]["count"], 7);
        assert_eq!(event["fields"]["ok"], true);
        assert!(event["span_id"].is_string() && event["parent_span_id"].is_string());
        assert_ne!(event["span_id"], event["parent_span_id"]);
        assert!(
            records
                .windows(2)
                .all(|items| items[0]["sequence"].as_u64() < items[1]["sequence"].as_u64())
        );
        let facts = records
            .iter()
            .find(|item| item["event"] == "structured.facts")
            .ok_or_else(|| Error::invalid("test", "missing structured event"))?;
        assert_eq!(facts["fields"]["count"], 9);
        assert_eq!(facts["fields"]["escaped"], "line\n\u{1b}");
        Ok(())
    }
    #[test]
    fn concurrent_events_have_unique_ordered_session_sequences() -> Result<()> {
        let (shared, receiver) = test_shared(128);
        std::thread::scope(|scope| {
            for worker in 0..4 {
                let shared = shared.clone();
                scope.spawn(move || {
                    for count in 0..16 {
                        shared.emit(
                            "info",
                            "temper",
                            "worker.event",
                            json!({"worker":worker,"count":count}),
                            None,
                            None,
                        );
                    }
                });
            }
        });
        let mut expected = 1u64;
        for message in receiver.try_iter() {
            if let Message::Record(line, _) = message {
                let value: Value = serde_json::from_slice(&line)?;
                assert_eq!(value["sequence"].as_u64(), Some(expected));
                expected += 1;
            }
        }
        assert_eq!(expected, 65);
        Ok(())
    }
}
