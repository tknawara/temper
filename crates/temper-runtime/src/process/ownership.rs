//! Linux subreaper ownership. Pre-existing child trees are never claimed; adopted
//! children require an inherited attempt token or a private run-directory cwd.
//! Every signal checks kernel process-start identity to prevent PID reuse.
use crate::{Error, Result};
use nix::{
    errno::Errno,
    sys::{
        signal::{Signal, kill, killpg},
        wait::{WaitPidFlag, waitpid},
    },
    unistd::Pid,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_PROCESSES: usize = 4096;
#[derive(Clone, Copy, Eq, PartialEq)]
struct Identity {
    start: u64,
    group: i32,
}
pub(super) struct Tree {
    baseline: BTreeMap<i32, Identity>,
    owned: BTreeMap<i32, Identity>,
    token: String,
    scope: PathBuf,
}

fn small_file(path: &str) -> Result<String> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(65537).read_to_end(&mut bytes)?;
    if bytes.len() > 65536 {
        return Err(Error::invalid(
            "temper::cleanup",
            "process metadata exceeds ownership budget",
        ));
    }
    String::from_utf8(bytes).map_err(|error| {
        Error::context(
            "temper::cleanup",
            "invalid process metadata encoding",
            error,
        )
    })
}
fn identity(pid: i32) -> Result<Option<Identity>> {
    let stat = match small_file(&format!("/proc/{pid}/stat")) {
        Ok(stat) => stat,
        Err(crate::Error::Io(error))
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
            ) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let fields = stat
        .rsplit_once(')')
        .ok_or_else(|| Error::invalid("temper::cleanup", "invalid process identity"))?
        .1;
    let mut fields = fields.split_whitespace();
    let group = fields.nth(2).and_then(|value| value.parse::<i32>().ok());
    let start = fields.nth(16).and_then(|value| value.parse::<u64>().ok());
    match (start, group) {
        (Some(start), Some(group)) => Ok(Some(Identity { start, group })),
        _ => Err(Error::invalid(
            "temper::cleanup",
            "missing process-start identity",
        )),
    }
}
fn children(pid: i32) -> Result<Vec<i32>> {
    let tasks = match fs::read_dir(format!("/proc/{pid}/task")) {
        Ok(tasks) => tasks,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut children = BTreeSet::new();
    for task in tasks.take(MAX_PROCESSES) {
        let task = task?;
        let path = task.path().join("children");
        let Some(path) = path.to_str() else {
            continue;
        };
        let contents = match small_file(path) {
            Ok(contents) => contents,
            Err(crate::Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                continue;
            }
            Err(error) => return Err(error),
        };
        for child in contents
            .split_whitespace()
            .filter_map(|pid| pid.parse::<i32>().ok())
        {
            children.insert(child);
            if children.len() > MAX_PROCESSES {
                return Err(Error::invalid(
                    "temper::cleanup",
                    "child ownership budget exceeded",
                ));
            }
        }
    }
    Ok(children.into_iter().collect())
}
fn same_process(pid: i32, expected: Identity) -> Result<bool> {
    Ok(identity(pid)?.is_some_and(|current| current.start == expected.start))
}
fn signal(pid: i32, expected: Identity, signal: Signal) -> Result<()> {
    let Some(current) = identity(pid)?.filter(|current| current.start == expected.start) else {
        return Ok(());
    };
    // The live member proves this process-group identity is still owned. The
    // trainer's own group is explicitly excluded, including inherited groups.
    if current.group > 0 && current.group != nix::unistd::getpgrp().as_raw() {
        match killpg(Pid::from_raw(current.group), signal) {
            Ok(()) | Err(Errno::ESRCH) => {}
            Err(error) => {
                return Err(Error::context(
                    "temper::cleanup",
                    "could not signal owned process group",
                    error,
                ));
            }
        }
    }
    match kill(Pid::from_raw(pid), signal) {
        Ok(()) | Err(Errno::ESRCH) => Ok(()),
        Err(error) => Err(Error::context(
            "temper::cleanup",
            "could not signal owned process",
            error,
        )),
    }
}

fn freeze(pid: i32, expected: Identity) -> Result<()> {
    signal(pid, expected, Signal::SIGSTOP)?;
    let deadline = Instant::now() + Duration::from_millis(200);
    loop {
        if !same_process(pid, expected)? {
            return Ok(());
        }
        let stat = match small_file(&format!("/proc/{pid}/stat")) {
            Ok(stat) => stat,
            Err(crate::Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        let state = stat
            .rsplit_once(')')
            .and_then(|(_, fields)| fields.split_whitespace().next());
        if matches!(state, Some("T" | "t" | "Z" | "X")) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(Error::invalid(
                "temper::cleanup",
                "owned process did not stop for descendant capture",
            ));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
impl Tree {
    pub(super) fn begin(cwd: &Path) -> Result<Self> {
        let mut baseline = BTreeMap::new();
        for pid in children(std::process::id() as i32)? {
            if let Some(identity) = identity(pid)? {
                baseline.insert(pid, identity);
            }
        }
        Ok(Self {
            baseline,
            owned: BTreeMap::new(),
            token: uuid::Uuid::new_v4().to_string(),
            scope: cwd.canonicalize()?,
        })
    }
    pub(super) fn token(&self) -> &str {
        &self.token
    }
    pub(super) fn attach(&mut self, pid: i32) -> Result<()> {
        if let Some(identity) = identity(pid)? {
            self.owned.insert(pid, identity);
        }
        Ok(())
    }
    fn adoption_matches(&self, pid: i32) -> Result<bool> {
        if fs::read_link(format!("/proc/{pid}/cwd")).is_ok_and(|cwd| cwd.starts_with(&self.scope)) {
            return Ok(true);
        }
        let mut bytes = Vec::new();
        let Ok(file) = fs::File::open(format!("/proc/{pid}/environ")) else {
            return Ok(false);
        };
        file.take(65536).read_to_end(&mut bytes)?;
        let marker = format!("TEMPER_PROCESS_OWNER={}", self.token);
        Ok(bytes
            .split(|byte| *byte == 0)
            .any(|item| item == marker.as_bytes()))
    }
    pub(super) fn discover(&mut self, freeze: bool) -> Result<()> {
        let mut pending: Vec<_> = children(std::process::id() as i32)?
            .into_iter()
            .map(|pid| (pid, false))
            .collect();
        pending.extend(self.owned.keys().map(|pid| (*pid, true)));
        let mut seen = BTreeSet::new();
        while let Some((pid, descendant)) = pending.pop() {
            if !seen.insert(pid) {
                continue;
            }
            let Some(current) = identity(pid)? else {
                continue;
            };
            if self
                .baseline
                .get(&pid)
                .is_some_and(|previous| previous.start == current.start)
            {
                continue;
            }
            if self
                .owned
                .get(&pid)
                .is_some_and(|previous| previous.start != current.start)
            {
                continue;
            }
            if !descendant && !self.owned.contains_key(&pid) && !self.adoption_matches(pid)? {
                continue;
            }
            if self.owned.len() >= MAX_PROCESSES && !self.owned.contains_key(&pid) {
                return Err(Error::invalid(
                    "temper::cleanup",
                    "descendant ownership budget exceeded",
                ));
            }
            self.owned.insert(pid, current);
            if freeze {
                self::freeze(pid, current)?;
            }
            pending.extend(children(pid)?.into_iter().map(|pid| (pid, true)));
        }
        Ok(())
    }
    pub(super) fn terminate(&mut self) -> Result<()> {
        // Freeze before walking children: a stopped parent cannot race cleanup
        // by spawning a new session between the ownership walk and termination.
        let discovery = self.discover(true);
        let mut failure = discovery.err();
        for (&pid, &identity) in &self.owned {
            if let Err(error) = signal(pid, identity, Signal::SIGKILL) {
                failure.get_or_insert(error);
            }
        }
        if let Some(error) = failure {
            return Err(error);
        }
        Ok(())
    }
    pub(super) fn reap(&mut self) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let mut living = false;
            for (&pid, &expected) in &self.owned {
                if !same_process(pid, expected)? {
                    continue;
                }
                match waitpid(Pid::from_raw(pid), Some(WaitPidFlag::WNOHANG)) {
                    Ok(_) | Err(Errno::ECHILD) | Err(Errno::EINTR) => {}
                    Err(error) => {
                        return Err(Error::context(
                            "temper::cleanup",
                            "could not reap owned process",
                            error,
                        ));
                    }
                }
                living |= same_process(pid, expected)?;
            }
            if !living {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(Error::invalid(
                    "temper::cleanup",
                    "owned descendants did not terminate within cleanup deadline",
                ));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_process_start_identity_never_receives_signal() -> Result<()> {
        let _supervisor = super::super::SUPERVISOR
            .lock()
            .map_err(|_| Error::invalid("test", "supervisor poisoned"))?;
        let mut child = std::process::Command::new("sleep").arg("5").spawn()?;
        let pid = child.id() as i32;
        let captured = identity(pid);
        let checked = match captured {
            Ok(Some(mut stale)) => {
                stale.start = stale.start.wrapping_add(1);
                signal(pid, stale, Signal::SIGKILL)
            }
            Ok(None) => Err(Error::invalid("test", "child disappeared")),
            Err(error) => Err(error),
        };
        let alive = child.try_wait()?.is_none();
        child.kill()?;
        child.wait()?;
        checked?;
        assert!(alive);
        Ok(())
    }
}
