use super::{Message, Sink as SharedSink};
use crate::{Error, Result};
use fs2::FileExt;
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, SystemTime},
};

const SEGMENT_LIMIT: u64 = 10 * 1024 * 1024;
const TOTAL_LIMIT: u64 = 100 * 1024 * 1024;
const MAX_AGE: Duration = Duration::from_secs(14 * 24 * 60 * 60);

pub(super) struct Sink {
    path: PathBuf,
    file: File,
    bytes: u64,
    total: u64,
    segment: u32,
    segment_limit: u64,
    budget: u64,
}
impl Sink {
    pub(super) fn new(path: &Path) -> Result<Self> {
        let segment_limit = setting(
            "TEMPER_LOG_SEGMENT_BYTES",
            SEGMENT_LIMIT,
            64 * 1024,
            1024 * 1024 * 1024,
        )?;
        let budget = setting(
            "TEMPER_LOG_TOTAL_BYTES",
            TOTAL_LIMIT,
            segment_limit,
            10 * 1024 * 1024 * 1024,
        )?;
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        Ok(Self {
            path: path.to_path_buf(),
            file,
            bytes: 0,
            total: 0,
            segment: 0,
            segment_limit,
            budget,
        })
    }
    fn append(&mut self, bytes: &[u8]) -> Result<()> {
        if self.total.saturating_add(bytes.len() as u64) > self.budget {
            return Err(Error::invalid(
                "temper::log_budget",
                "active log exhausted its evidence budget",
            ));
        }
        if self.bytes + bytes.len() as u64 > self.segment_limit {
            self.flush()?;
            self.segment += 1;
            let rotated = self
                .path
                .with_extension(format!("{:03}.jsonl", self.segment));
            fs::rename(&self.path, rotated)?;
            self.file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&self.path)?;
            self.bytes = 0;
        }
        self.file.write_all(bytes)?;
        self.bytes += bytes.len() as u64;
        self.total += bytes.len() as u64;
        Ok(())
    }
    pub(super) fn flush(&mut self) -> Result<()> {
        self.file.flush()?;
        self.file.sync_data()?;
        Ok(())
    }
}

pub(super) fn failure(failures: &Mutex<Vec<String>>, message: String) {
    if let Ok(mut failures) = failures.lock() {
        if failures.len() < 16 {
            eprintln!("temper logging incomplete: {}", safe(&message));
            failures.push(message);
        }
    } else {
        eprintln!("temper logging incomplete: failure registry poisoned");
    }
}
fn with_run(run: SharedSink, operation: impl FnOnce(&mut Sink) -> Result<()>) -> Result<()> {
    let mut sink = run
        .lock()
        .map_err(|_| Error::invalid("temper::logging", "run sink poisoned"))?;
    operation(&mut sink)
}
pub(super) fn writer(
    receiver: mpsc::Receiver<Message>,
    mut sink: Sink,
    failures: Arc<Mutex<Vec<String>>>,
) {
    for message in receiver {
        match message {
            Message::Record(line, run) => {
                if let Err(error) = sink.append(&line) {
                    failure(&failures, error.to_string());
                }
                if let Some(run) = run
                    && let Err(error) = with_run(run, |sink| sink.append(&line))
                {
                    failure(&failures, error.to_string());
                }
            }
            Message::Flush(run, ack) => {
                if let Err(error) = sink.flush() {
                    failure(&failures, error.to_string());
                }
                if let Some(run) = run
                    && let Err(error) = with_run(run, Sink::flush)
                {
                    failure(&failures, error.to_string());
                }
                let _ = ack.send(());
            }
        }
    }
    if let Err(error) = sink.flush() {
        failure(&failures, error.to_string());
    }
}

pub(super) fn safe(text: &str) -> String {
    text.chars().flat_map(char::escape_default).collect()
}
pub(super) fn log_root() -> Result<PathBuf> {
    let state = match std::env::var_os("XDG_STATE_HOME") {
        Some(path) if Path::new(&path).is_absolute() => PathBuf::from(path),
        _ => PathBuf::from(
            std::env::var_os("HOME")
                .ok_or_else(|| Error::invalid("temper::home", "HOME is not set"))?,
        )
        .join(".local/state"),
    };
    Ok(state.join("temper/logs"))
}
pub(super) fn active_lock(directory: &Path) -> Result<File> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(directory.join("active.lock"))?;
    lock.try_lock_exclusive()?;
    Ok(lock)
}
fn setting(name: &str, default: u64, minimum: u64, maximum: u64) -> Result<u64> {
    match std::env::var(name) {
        Err(std::env::VarError::NotPresent) => Ok(default.max(minimum)),
        Ok(value) => match value.parse::<u64>() {
            Ok(value) if (minimum..=maximum).contains(&value) => Ok(value),
            _ => Err(Error::invalid(
                "temper::log_config",
                format!("{name} must be an integer from {minimum} to {maximum}"),
            )),
        },
        Err(error) => Err(Error::invalid("temper::log_config", error.to_string())),
    }
}
pub(super) fn prune(root: &Path) -> Result<()> {
    let limit = setting(
        "TEMPER_LOG_TOTAL_BYTES",
        TOTAL_LIMIT,
        64 * 1024,
        10 * 1024 * 1024 * 1024,
    )?;
    let age = Duration::from_secs(setting(
        "TEMPER_LOG_RETENTION_SECONDS",
        MAX_AGE.as_secs(),
        1,
        365 * 24 * 60 * 60,
    )?);
    let mut sessions = Vec::new();
    let mut total = 0u64;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let mut bytes = 0u64;
        for child in fs::read_dir(entry.path())? {
            let child = child?;
            if child.file_type()?.is_file() {
                bytes = bytes.saturating_add(child.metadata()?.len());
            }
        }
        total = total.saturating_add(bytes);
        sessions.push((metadata.modified()?, entry.path(), bytes));
    }
    sessions.sort_by_key(|(modified, _, _)| *modified);
    for (modified, path, bytes) in sessions {
        let old = SystemTime::now()
            .duration_since(modified)
            .unwrap_or_default()
            > age;
        if !old && total <= limit {
            continue;
        }
        let lock_path = path.join("active.lock");
        if !fs::symlink_metadata(&lock_path)
            .is_ok_and(|meta| meta.is_file() && !meta.file_type().is_symlink())
        {
            continue;
        }
        let lock = OpenOptions::new().read(true).write(true).open(lock_path)?;
        if lock.try_lock_exclusive().is_err() {
            continue;
        }
        // Workspace recovery evidence is never in this disposable session root.
        fs::remove_dir_all(path)?;
        total = total.saturating_sub(bytes);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotates_without_splitting_records() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("events.jsonl");
        let mut sink = Sink::new(&path)?;
        sink.bytes = sink.segment_limit - 2;
        sink.append(b"{}\n")?;
        sink.flush()?;
        assert!(path.with_extension("001.jsonl").is_file());
        assert_eq!(fs::read(path)?, b"{}\n");
        Ok(())
    }
    #[test]
    fn write_failures_remain_visible_at_flush() -> Result<()> {
        let file = OpenOptions::new().write(true).open("/dev/full")?;
        let sink = Sink {
            path: PathBuf::from("/dev/full"),
            file,
            bytes: 0,
            total: 0,
            segment: 0,
            segment_limit: SEGMENT_LIMIT,
            budget: TOTAL_LIMIT,
        };
        let failures = Arc::new(Mutex::new(Vec::new()));
        let worker_failures = failures.clone();
        let (sender, receiver) = mpsc::sync_channel(2);
        let worker = std::thread::spawn(move || writer(receiver, sink, worker_failures));
        sender
            .send(Message::Record(b"{}\n".to_vec(), None))
            .map_err(|error| Error::invalid("test", error.to_string()))?;
        let (ack, done) = mpsc::channel();
        sender
            .send(Message::Flush(None, ack))
            .map_err(|error| Error::invalid("test", error.to_string()))?;
        done.recv()
            .map_err(|error| Error::invalid("test", error.to_string()))?;
        assert!(
            !failures
                .lock()
                .map_err(|_| Error::invalid("test", "poisoned"))?
                .is_empty()
        );
        drop(sender);
        worker
            .join()
            .map_err(|_| Error::invalid("test", "writer panicked"))?;
        Ok(())
    }
    #[test]
    fn missing_log_directory_is_not_silently_ignored() -> Result<()> {
        let directory = tempfile::tempdir()?;
        assert!(Sink::new(&directory.path().join("missing/events.jsonl")).is_err());
        Ok(())
    }
}
