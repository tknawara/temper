use std::io::{self, IsTerminal, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::args::{Cli, Policy};

pub struct Progress {
    stop: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<JoinHandle<io::Result<()>>>,
}

impl Progress {
    pub fn start(cli: &Cli) -> Self {
        let enabled = !cli.json
            && !cli.jsonl
            && cli.progress != Policy::Never
            && io::stderr().is_terminal()
            && std::env::var("TERM").is_ok_and(|term| term != "dumb")
            && matches!(cli.command_name(), "test" | "submit" | "pack" | "start");
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let thread = if enabled {
            let signal = Arc::clone(&stop);
            let operation = match cli.command_name() {
                "submit" => "Checking snapshot for submission",
                "start" => "Preparing exercise",
                "pack" => "Checking exercise pack",
                _ => "Building and testing snapshot",
            };
            Some(thread::spawn(move || animate(&signal, operation)))
        } else {
            None
        };
        Self { stop, thread }
    }

    pub fn finish(mut self) -> io::Result<()> {
        self.stop_thread()
    }

    fn stop_thread(&mut self) -> io::Result<()> {
        let (lock, wake) = &*self.stop;
        *lock
            .lock()
            .map_err(|_| io::Error::other("progress lock poisoned"))? = true;
        wake.notify_all();
        if let Some(thread) = self.thread.take() {
            thread
                .join()
                .map_err(|_| io::Error::other("progress renderer thread failed"))??;
        }
        Ok(())
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        if let Err(error) = self.stop_thread() {
            eprintln!("temper::progress: {error}");
        }
    }
}

fn animate(signal: &(Mutex<bool>, Condvar), operation: &str) -> io::Result<()> {
    let (lock, wake) = signal;
    let mut frame = 0;
    loop {
        let stop = lock
            .lock()
            .map_err(|_| io::Error::other("progress lock poisoned"))?;
        if *stop {
            break;
        }
        {
            let mut writer = io::stderr().lock();
            write!(
                writer,
                "\r\x1b[2K{} {operation}",
                ["|", "/", "-", "\\"][frame % 4]
            )?;
            writer.flush()?;
        }
        let (stop, _) = wake
            .wait_timeout(stop, Duration::from_millis(150))
            .map_err(|_| io::Error::other("progress condition poisoned"))?;
        if *stop {
            break;
        }
        frame += 1;
    }
    let mut writer = io::stderr().lock();
    write!(writer, "\r\x1b[2K")?;
    writer.flush()
}
