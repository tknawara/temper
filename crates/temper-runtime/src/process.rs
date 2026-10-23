//! Owned Unix process groups and bounded, separate raw child-output evidence.
mod ownership;
use crate::{Error, Result, observability};
use nix::{
    errno::Errno,
    fcntl::{FcntlArg, OFlag, fcntl},
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    ffi::{OsStr, OsString},
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::unix::{
        fs::PermissionsExt,
        process::{CommandExt, ExitStatusExt},
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub const OUTPUT_LIMIT: u64 = 1024 * 1024;
static CANCELLED: AtomicBool = AtomicBool::new(false);
static HANDLER: LazyLock<std::result::Result<(), Arc<ctrlc::Error>>> = LazyLock::new(|| {
    ctrlc::set_handler(|| CANCELLED.store(true, Ordering::SeqCst)).map_err(Arc::new)
});
static SUBREAPER: LazyLock<std::result::Result<(), Errno>> =
    LazyLock::new(|| nix::sys::prctl::set_child_subreaper(true));
static SUPERVISOR: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Termination {
    Exited,
    TimedOut,
    Cancelled,
}

#[derive(Debug, Serialize)]
pub struct ProcessOutcome {
    pub termination: Termination,
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub truncated: bool,
}
impl ProcessOutcome {
    pub fn succeeded(&self) -> bool {
        self.termination == Termination::Exited && self.code == Some(0)
    }
}

pub fn install_ctrlc() -> Result<()> {
    match &*HANDLER {
        Ok(()) => Ok(()),
        Err(error) => Err(Error::context(
            "temper::signal",
            "could not install cancellation handler",
            error.clone(),
        )),
    }
}

pub(crate) fn is_cancelled() -> bool {
    CANCELLED.load(Ordering::SeqCst)
}

/// The supervisor, not its killable child, owns compiler scratch lifetime.
/// The Rust toolchain requires a UTF-8 source/target/environment boundary.
struct BuildScratch(Option<tempfile::TempDir>);
impl BuildScratch {
    fn create() -> Result<Self> {
        let root = std::fs::canonicalize("/tmp")?;
        if root.to_str().is_none() {
            return Err(Error::invalid(
                "temper::build_scratch",
                "compiler scratch /tmp must resolve to a UTF-8 path",
            ));
        }
        Ok(Self(Some(
            tempfile::Builder::new()
                .prefix("temper-build-")
                .tempdir_in(root)?,
        )))
    }
    fn path(&self) -> Result<&Path> {
        self.0.as_ref().map(tempfile::TempDir::path).ok_or_else(|| {
            Error::invalid("temper::build_scratch", "compiler scratch already closed")
        })
    }
    fn close(&mut self) -> Result<()> {
        let Some(directory) = self.0.take() else {
            return Ok(());
        };
        writable_directories(directory.path())?;
        directory.close().map_err(|error| {
            Error::context(
                "temper::build_scratch",
                "could not remove compiler scratch",
                error,
            )
        })
    }
}
impl Drop for BuildScratch {
    fn drop(&mut self) {
        if let Err(error) = self.close() {
            observability::event(
                "cleanup.failure",
                serde_json::json!({"error_code":error.code(),"message":error.to_string()}),
            );
        }
    }
}

fn writable_directories(path: &Path) -> Result<()> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    // Children have already been terminated; never follow their symlinks.
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        std::fs::set_permissions(
            path,
            std::fs::Permissions::from_mode(metadata.permissions().mode() | 0o700),
        )?;
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                writable_directories(&entry.path())?;
            }
        }
    }
    Ok(())
}

struct OwnedChild {
    child: Child,
    group: Pid,
    cleaned: bool,
    tree: ownership::Tree,
}
impl OwnedChild {
    fn spawn(
        executable: &OsStr,
        args: &[OsString],
        cwd: &Path,
        tree: ownership::Tree,
        scratch: &Path,
    ) -> Result<Self> {
        let child = Command::new(executable)
            .args(args)
            .current_dir(cwd)
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("TEMPER_PROCESS_OWNER", tree.token())
            .env("TEMPER_BUILD_SCRATCH", scratch)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(|error| {
                Error::context("temper::spawn", "could not spawn child process", error)
            })?;
        let group =
            Pid::from_raw(i32::try_from(child.id()).map_err(|_| {
                Error::invalid("temper::process", "child PID exceeds platform range")
            })?);
        let mut owned = Self {
            child,
            group,
            cleaned: false,
            tree,
        };
        owned.tree.attach(group.as_raw())?;
        Ok(owned)
    }

    fn wait_bounded(
        &mut self,
        started: Instant,
        timeout: Duration,
        cancelled: &AtomicBool,
    ) -> Result<ProcessOutcome> {
        let mut discover_after = Instant::now();
        let (status, termination) = loop {
            if Instant::now() >= discover_after {
                self.tree.discover(false)?;
                discover_after = Instant::now() + Duration::from_millis(50);
            }
            let was_cancelled = cancelled.load(Ordering::SeqCst);
            let timed_out = started.elapsed() >= timeout;
            if was_cancelled || timed_out {
                // Discover and freeze descendants before their leader dies;
                // adopted zombies no longer expose cwd/environment ownership.
                self.tree.terminate()?;
                break (
                    self.child.wait()?,
                    if was_cancelled {
                        Termination::Cancelled
                    } else {
                        Termination::TimedOut
                    },
                );
            }
            if let Some(status) = self.child.try_wait()? {
                break (status, Termination::Exited);
            }
            thread::sleep(Duration::from_millis(10));
        };
        Ok(ProcessOutcome {
            termination,
            code: status.code(),
            signal: status.signal(),
            truncated: false,
        })
    }

    fn signal(&self, signal: Signal) -> Result<()> {
        match killpg(self.group, signal) {
            Ok(()) | Err(Errno::ESRCH) => Ok(()),
            Err(error) => Err(Error::context(
                "temper::cleanup",
                "could not signal child process group",
                error,
            )),
        }
    }
    fn cleanup(&mut self) -> Result<()> {
        if self.cleaned {
            return Ok(());
        }
        let terminated = self.tree.terminate();
        if terminated.is_err() && self.child.try_wait()?.is_none() {
            // An unreaped live leader still owns this group ID; never wait on
            // an unsignalled leader when descendant discovery itself failed.
            self.signal(Signal::SIGKILL)?;
        }
        let waited = self.child.wait();
        terminated?;
        waited?;
        self.tree.reap()?;
        self.cleaned = true;
        Ok(())
    }
}
impl Drop for OwnedChild {
    fn drop(&mut self) {
        if let Err(error) = self.cleanup() {
            observability::event(
                "cleanup.failure",
                serde_json::json!({"error_code":error.code(),"message":error.to_string()}),
            );
        }
    }
}

#[derive(Serialize)]
struct Capture {
    #[serde(with = "temper_protocol::native::path")]
    path: PathBuf,
    bytes_seen: u64,
    bytes_stored: u64,
    sha256: String,
    incomplete: bool,
}
fn capture(
    mut input: impl Read,
    mut output: File,
    path: PathBuf,
    limit: u64,
    finished: Arc<AtomicBool>,
) -> Result<Capture> {
    let mut bytes_seen = 0u64;
    let mut bytes_stored = 0u64;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 16 * 1024];
    let mut failure = None;
    let mut drain_deadline = None;
    let mut incomplete = false;
    loop {
        if finished.load(Ordering::Acquire) {
            let deadline =
                drain_deadline.get_or_insert_with(|| Instant::now() + Duration::from_millis(200));
            if Instant::now() >= *deadline {
                incomplete = true;
                break;
            }
        }
        let count = match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        bytes_seen = bytes_seen.saturating_add(count as u64);
        let keep = count.min(limit.saturating_sub(bytes_stored) as usize);
        if keep > 0 && failure.is_none() {
            match output.write_all(&buffer[..keep]) {
                Ok(()) => {
                    hash.update(&buffer[..keep]);
                    bytes_stored += keep as u64;
                }
                Err(error) => failure = Some(error),
            }
        }
        // Drain even after a storage error: the child must never deadlock on its pipe.
    }
    if let Some(error) = failure {
        return Err(error.into());
    }
    output.sync_all()?;
    Ok(Capture {
        path,
        bytes_seen,
        bytes_stored,
        sha256: format!("sha256:{:x}", hash.finalize()),
        incomplete,
    })
}

pub fn run(argv: &[OsString], cwd: &Path, log: &Path, timeout: Duration) -> Result<ProcessOutcome> {
    run_with_cancel(argv, cwd, log, timeout, &CANCELLED, OUTPUT_LIMIT)
}

fn run_with_cancel(
    argv: &[OsString],
    cwd: &Path,
    log: &Path,
    timeout: Duration,
    cancelled: &AtomicBool,
    limit: u64,
) -> Result<ProcessOutcome> {
    let _supervisor = SUPERVISOR
        .lock()
        .map_err(|_| Error::invalid("temper::process", "process supervisor poisoned"))?;
    if let Err(error) = &*SUBREAPER {
        return Err(Error::context(
            "temper::process",
            "could not become process subreaper",
            *error,
        ));
    }
    let tree = ownership::Tree::begin(cwd)?;
    let executable = argv
        .first()
        .ok_or_else(|| Error::invalid("temper::argv", "empty process argv"))?;
    let stdout_path = log.with_extension("stdout.log");
    let stderr_path = log.with_extension("stderr.log");
    let stdout_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&stdout_path)?;
    let stderr_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&stderr_path)?;
    if cancelled.load(Ordering::SeqCst) {
        observability::event("child.cancellation", serde_json::json!({"spawned":false}));
        return Ok(ProcessOutcome {
            termination: Termination::Cancelled,
            code: None,
            signal: None,
            truncated: false,
        });
    }
    let mut scratch = BuildScratch::create()?;
    let started = Instant::now();
    let mut owned = OwnedChild::spawn(executable, &argv[1..], cwd, tree, scratch.path()?)?;
    let stdout = owned
        .child
        .stdout
        .take()
        .ok_or_else(|| Error::invalid("temper::process", "missing stdout pipe"))?;
    let stderr = owned
        .child
        .stderr
        .take()
        .ok_or_else(|| Error::invalid("temper::process", "missing stderr pipe"))?;
    fcntl(&stdout, FcntlArg::F_SETFL(OFlag::O_NONBLOCK)).map_err(|error| {
        Error::context(
            "temper::capture",
            "could not configure stdout capture",
            error,
        )
    })?;
    fcntl(&stderr, FcntlArg::F_SETFL(OFlag::O_NONBLOCK)).map_err(|error| {
        Error::context(
            "temper::capture",
            "could not configure stderr capture",
            error,
        )
    })?;
    let finished = Arc::new(AtomicBool::new(false));
    let out_finished = finished.clone();
    let err_finished = finished.clone();
    let out = thread::spawn(move || capture(stdout, stdout_file, stdout_path, limit, out_finished));
    let err = thread::spawn(move || capture(stderr, stderr_file, stderr_path, limit, err_finished));
    let waited = owned.wait_bounded(started, timeout, cancelled);
    // Kill remaining descendants even when their leader exited successfully.
    let cleanup = owned.cleanup();
    finished.store(true, Ordering::Release);
    let stdout = out
        .join()
        .map_err(|_| Error::invalid("temper::capture", "stdout capture worker terminated"));
    let stderr = err
        .join()
        .map_err(|_| Error::invalid("temper::capture", "stderr capture worker terminated"));
    cleanup?;
    let outcome = finish_output(log, started, waited?, stdout??, stderr??)?;
    scratch.close()?;
    Ok(outcome)
}

fn finish_output(
    log: &Path,
    started: Instant,
    mut outcome: ProcessOutcome,
    stdout: Capture,
    stderr: Capture,
) -> Result<ProcessOutcome> {
    if stdout.incomplete || stderr.incomplete {
        return Err(Error::invalid(
            "temper::cleanup",
            "a process outside the owned group retained a child output pipe",
        ));
    }
    outcome.truncated =
        stdout.bytes_seen > stdout.bytes_stored || stderr.bytes_seen > stderr.bytes_stored;
    let kind = match outcome.termination {
        Termination::Cancelled => "child.cancellation",
        Termination::TimedOut => "child.timeout",
        Termination::Exited => "child.exit",
    };
    observability::event(
        kind,
        serde_json::json!({"outcome":outcome,"duration_ms":started.elapsed().as_millis(),"stdout":stdout,"stderr":stderr}),
    );
    if outcome.truncated {
        observability::event(
            "output.truncation",
            serde_json::json!({"stdout":stdout,"stderr":stderr}),
        );
    }
    let file = OpenOptions::new().write(true).create_new(true).open(log)?;
    serde_json::to_writer_pretty(
        file,
        &serde_json::json!({"outcome":outcome,"stdout":stdout,"stderr":stderr}),
    )?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_removes_supervisor_owned_readonly_build_scratch() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let marker = directory.path().join("scratch-path");
        let cancellation = AtomicBool::new(false);
        thread::scope(|scope| -> Result<()> {
            scope.spawn(|| {
                let deadline = Instant::now() + Duration::from_secs(4);
                while !marker.exists() && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(5));
                }
                cancellation.store(true, Ordering::SeqCst);
            });
            let command = vec!["python3".into(), "-c".into(),
                "import os,pathlib,time; root=pathlib.Path(os.environ['TEMPER_BUILD_SCRATCH']); source=root/'build'/'workspace'; source.mkdir(parents=True); (source/'main.rs').write_text('captured source'); source.chmod(0o500); pathlib.Path('scratch-path').write_text(str(root)); time.sleep(60)".into()];
            let outcome = run_with_cancel(
                &command,
                directory.path(),
                &directory.path().join("scratch.log"),
                Duration::from_secs(5),
                &cancellation,
                128,
            )?;
            assert_eq!(outcome.termination, Termination::Cancelled);
            Ok(())
        })?;
        let scratch = PathBuf::from(std::fs::read_to_string(marker)?);
        assert!(scratch.is_absolute());
        assert!(scratch.to_str().is_some());
        assert!(
            !scratch.exists(),
            "cancelled child left compiler scratch behind"
        );
        Ok(())
    }

    #[test]
    fn native_arguments_and_capture_paths_remain_lossless() -> Result<()> {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        let temporary = tempfile::tempdir()?;
        let directory = temporary
            .path()
            .join(OsString::from_vec(b"opaque-\xff".to_vec()));
        std::fs::create_dir(&directory)?;
        let argument = OsString::from_vec(b"value-\xfe".to_vec());
        let command = vec![
            "sh".into(),
            "-c".into(),
            "printf '%s' \"$1\"".into(),
            "sh".into(),
            argument.clone(),
        ];
        let log = directory.join("native.log");
        let outcome = run_with_cancel(
            &command,
            &directory,
            &log,
            Duration::from_secs(2),
            &AtomicBool::new(false),
            128,
        )?;
        assert!(outcome.succeeded());
        assert_eq!(
            std::fs::read(log.with_extension("stdout.log"))?,
            argument.as_bytes()
        );
        let report: serde_json::Value = serde_json::from_slice(&std::fs::read(log)?)?;
        assert_eq!(
            report["stdout"]["path"],
            temper_protocol::native::value(directory.join("native.stdout.log").as_os_str())
        );
        Ok(())
    }

    #[test]
    fn spawn_failure_retains_io_source() -> Result<()> {
        use std::error::Error as _;
        let directory = tempfile::tempdir()?;
        let command = vec![directory.path().join("missing-executable").into_os_string()];
        let Err(error) = run_with_cancel(
            &command,
            directory.path(),
            &directory.path().join("missing.log"),
            Duration::from_secs(1),
            &AtomicBool::new(false),
            128,
        ) else {
            return Err(Error::invalid("test", "missing executable was accepted"));
        };
        assert_eq!(error.code(), "temper::spawn");
        assert_eq!(
            error
                .source()
                .and_then(|source| source.downcast_ref::<std::io::Error>())
                .map(std::io::Error::kind),
            Some(std::io::ErrorKind::NotFound)
        );
        Ok(())
    }

    #[test]
    fn raw_output_is_bounded_and_binary_preserved() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let command = vec![
            "sh".into(),
            "-c".into(),
            "printf '\\000\\377\\033'; yes x | head -c 65536; printf err >&2".into(),
        ];
        let result = run_with_cancel(
            &command,
            directory.path(),
            &directory.path().join("child.log"),
            Duration::from_secs(5),
            &AtomicBool::new(false),
            128,
        )?;
        assert!(result.succeeded() && result.truncated);
        let bytes = std::fs::read(directory.path().join("child.stdout.log"))?;
        assert_eq!(bytes.len(), 128);
        assert_eq!(&bytes[..3], &[0, 255, 27]);
        assert_eq!(
            std::fs::read(directory.path().join("child.stderr.log"))?,
            b"err"
        );
        Ok(())
    }
    #[test]
    fn cancellation_kills_descendants() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let cancellation = AtomicBool::new(false);
        thread::scope(|scope| -> Result<()> {
            scope.spawn(|| {
                let deadline = Instant::now() + Duration::from_secs(4);
                while !directory.path().join("child.pid").exists() && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(5));
                }
                cancellation.store(true, Ordering::SeqCst);
            });
            let command = vec![
                "sh".into(),
                "-c".into(),
                "(sleep 1; touch orphan) & echo $! > child.pid; wait".into(),
            ];
            let result = run_with_cancel(
                &command,
                directory.path(),
                &directory.path().join("child.log"),
                Duration::from_secs(5),
                &cancellation,
                128,
            )?;
            assert_eq!(result.termination, Termination::Cancelled);
            Ok(())
        })?;
        let pid = std::fs::read_to_string(directory.path().join("child.pid"))?
            .trim()
            .parse::<i32>()
            .map_err(|error| Error::invalid("test", error.to_string()))?;
        assert!(matches!(
            nix::sys::signal::kill(Pid::from_raw(pid), None),
            Err(Errno::ESRCH)
        ));
        thread::sleep(Duration::from_millis(1100));
        assert!(!directory.path().join("orphan").exists());
        Ok(())
    }
    #[test]
    fn timeout_terminates_group() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let command = vec![
            "sh".into(),
            "-c".into(),
            "(sleep 1; touch orphan) & sleep 3".into(),
        ];
        let result = run_with_cancel(
            &command,
            directory.path(),
            &directory.path().join("child.log"),
            Duration::from_millis(100),
            &AtomicBool::new(false),
            128,
        )?;
        assert_eq!(result.termination, Termination::TimedOut);
        thread::sleep(Duration::from_millis(1100));
        assert!(!directory.path().join("orphan").exists());
        Ok(())
    }
    #[test]
    fn successful_leader_cannot_leave_background_child() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let command = vec![
            "sh".into(),
            "-c".into(),
            "(sleep 10) & echo $! > child.pid".into(),
        ];
        let result = run_with_cancel(
            &command,
            directory.path(),
            &directory.path().join("child.log"),
            Duration::from_secs(2),
            &AtomicBool::new(false),
            128,
        )?;
        assert!(result.succeeded());
        let pid = std::fs::read_to_string(directory.path().join("child.pid"))?
            .trim()
            .parse::<i32>()
            .map_err(|error| Error::invalid("test", error.to_string()))?;
        assert!(matches!(
            nix::sys::signal::kill(Pid::from_raw(pid), None),
            Err(Errno::ESRCH)
        ));
        Ok(())
    }
    #[test]
    fn detached_child_is_reaped_after_tester_exit() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let command = vec!["python3".into(),"-c".into(),
            "import subprocess,pathlib; p=subprocess.Popen(['sleep','10'],start_new_session=True,env={'PATH':'/usr/bin:/bin'}); pathlib.Path('child.pid').write_text(str(p.pid))".into()];
        let result = run_with_cancel(
            &command,
            directory.path(),
            &directory.path().join("child.log"),
            Duration::from_secs(2),
            &AtomicBool::new(false),
            128,
        )?;
        assert!(result.succeeded());
        let pid = std::fs::read_to_string(directory.path().join("child.pid"))?
            .parse::<i32>()
            .map_err(|error| Error::invalid("test", error.to_string()))?;
        assert!(matches!(
            nix::sys::signal::kill(Pid::from_raw(pid), None),
            Err(Errno::ESRCH)
        ));
        Ok(())
    }
    #[test]
    fn cancellation_reaps_detached_child() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let cancellation = AtomicBool::new(false);
        thread::scope(|scope| -> Result<()> {
            scope.spawn(|| {
                let deadline = Instant::now() + Duration::from_secs(4);
                while !directory.path().join("child.pid").exists() && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(5));
                }
                cancellation.store(true, Ordering::SeqCst);
            });
            let command = vec!["python3".into(),"-c".into(),
                "import subprocess,pathlib; p=subprocess.Popen(['sleep','10'],start_new_session=True,env={'PATH':'/usr/bin:/bin'}); pathlib.Path('child.pid').write_text(str(p.pid)); p.wait()".into()];
            let result = run_with_cancel(
                &command,
                directory.path(),
                &directory.path().join("child.log"),
                Duration::from_secs(5),
                &cancellation,
                128,
            )?;
            assert_eq!(result.termination, Termination::Cancelled);
            Ok(())
        })?;
        let pid = std::fs::read_to_string(directory.path().join("child.pid"))?
            .parse::<i32>()
            .map_err(|error| Error::invalid("test", error.to_string()))?;
        assert!(matches!(
            nix::sys::signal::kill(Pid::from_raw(pid), None),
            Err(Errno::ESRCH)
        ));
        Ok(())
    }
    #[test]
    fn preexisting_children_are_not_claimed_by_cleanup() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut unrelated = Command::new("sleep")
            .arg("10")
            .current_dir(directory.path())
            .spawn()?;
        let command = vec!["sh".into(), "-c".into(), "exit 0".into()];
        let outcome = run_with_cancel(
            &command,
            directory.path(),
            &directory.path().join("child.log"),
            Duration::from_secs(2),
            &AtomicBool::new(false),
            128,
        );
        let alive = unrelated.try_wait()?.is_none();
        if alive {
            unrelated.kill()?;
        }
        unrelated.wait()?;
        assert!(outcome?.succeeded());
        assert!(alive);
        Ok(())
    }
}
