//! Private, read-only loopback lesson publication.
//!
//! `ensure` serializes launches and returns immediately after an authenticated
//! readiness handshake. `serve` is the CLI's hidden background entry point. A
//! server's PID is never used to signal it: reuse and shutdown require the full
//! process-start, workspace, pack, session and authenticated HTTP identities.
//! `TEMPER_SERVER_IDLE_SECONDS` sets the inactivity timeout (default: 1800).
//! Browser fallback configuration is a JSON argv array in `TEMPER_BROWSER`.
mod browser;
mod http;
mod publication;
mod session;
#[cfg(test)]
mod tests;

use crate::{
    Error, Result,
    workspace::{self, Workspace},
};
use session::Session;
use std::{
    net::{Ipv4Addr, TcpListener},
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub use browser::open;

fn lesson_url(ws: &Workspace, session: &Session) -> Result<String> {
    let stage = ws
        .pack
        .manifest
        .stages
        .get(ws.progress.current)
        .ok_or_else(|| Error::invalid("temper::complete", "all stages are complete"))?;
    if !publication::safe_path(stage.page.as_str()) || !stage.page.as_str().starts_with("pages/") {
        return Err(Error::invalid(
            "temper::server",
            "lesson is outside the public pages",
        ));
    }
    Ok(format!(
        "http://127.0.0.1:{}/{}/{}",
        session.port, session.token, stage.page
    ))
}

/// Start or reuse this workspace's private server, returning its current page.
pub fn ensure(ws: &Workspace) -> Result<String> {
    if ws.progress.current >= ws.pack.manifest.stages.len() {
        return Err(Error::invalid(
            "temper::complete",
            "all stages are complete",
        ));
    }
    workspace::local_dir(ws)?;
    let root = ws.root.canonicalize()?;
    let _launch = session::lock(&root, "server-launch.lock", true)?;
    if let Some(session) = session::read(&root)?
        && session::belongs(&session, ws)?
        && http::owned(&session)
    {
        return lesson_url(ws, &session);
    }
    let id = uuid::Uuid::new_v4().to_string();
    let mut child = Command::new(std::env::current_exe()?)
        .arg("__serve")
        .arg("--workspace")
        .arg(&root)
        .arg("--session")
        .arg(&id)
        .current_dir(&root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if let Some(session) = session::read(&root)?
            && session.session == id
            && session::belongs(&session, ws)?
            && http::owned(&session)
        {
            return lesson_url(ws, &session);
        }
        if let Some(status) = child.try_wait()? {
            if let Some(existing) = session::read(&root)?
                && session::belongs(&existing, ws)?
                && http::owned(&existing)
            {
                return lesson_url(ws, &existing);
            }
            return Err(Error::invalid(
                "temper::server",
                format!("lesson server exited during startup ({status}); inspect temper logs"),
            ));
        }
        thread::sleep(Duration::from_millis(25));
    }
    // This is the child we just spawned and have not reaped, never a saved PID.
    let _ = child.kill();
    let _ = child.wait();
    Err(Error::invalid(
        "temper::server",
        "lesson server did not become ready within 15 seconds",
    ))
}

fn idle_seconds() -> Result<u64> {
    match std::env::var("TEMPER_SERVER_IDLE_SECONDS") {
        Ok(value) => value
            .parse::<u64>()
            .ok()
            .filter(|value| (1..=604_800).contains(value))
            .ok_or_else(|| {
                Error::invalid(
                    "temper::server",
                    "TEMPER_SERVER_IDLE_SECONDS must be an integer from 1 through 604800",
                )
            }),
        Err(std::env::VarError::NotPresent) => Ok(1800),
        Err(error) => Err(Error::invalid("temper::server", error.to_string())),
    }
}

/// Run the hidden background mode; callers must not invoke it on a foreground
/// resume path. Publications are snapshotted before the ready identity is saved.
pub fn serve(workspace: &Path, id: &str) -> Result<()> {
    uuid::Uuid::parse_str(id)
        .map_err(|_| Error::invalid("temper::server", "invalid server session UUID"))?;
    let root = workspace.canonicalize()?;
    let ws = workspace::load(&root)?;
    workspace::local_dir(&ws)?;
    let _owner = session::lock(&root, "server-owner.lock", false)?;
    let assets = publication::load(&ws.pack.root)?;
    for stage in &ws.pack.manifest.stages {
        if !stage.page.as_str().starts_with("pages/")
            || !assets.contains_key(stage.page.as_str())
            || !stage.diagram.as_str().starts_with("diagrams/")
            || !assets.contains_key(stage.diagram.as_str())
        {
            return Err(Error::invalid(
                "temper::server",
                "stage publication is missing its page or diagram",
            ));
        }
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let idle_seconds = idle_seconds()?;
    let mut session = Session {
        schema_version: 1,
        session: id.to_owned(),
        token: session::secret(),
        control_token: session::secret(),
        pid: std::process::id(),
        process_start: session::process_start(std::process::id())?,
        workspace_digest: session::workspace_digest(&root)?,
        workspace: root,
        pack_digest: ws.project.pack_digest,
        port: listener.local_addr()?.port(),
        idle_seconds,
        idle_deadline: session::now()?.saturating_add(idle_seconds),
    };
    session::save(&session)?;
    tracing::info!(event = "server.started", server_session = %session.session, port = session.port, "private lesson server ready");
    let result = serve_loop(listener, &mut session, &assets);
    let cleanup = session::remove(&session);
    tracing::info!(event = "server.stopped", server_session = %session.session, "private lesson server stopped");
    result.and(cleanup)
}

fn serve_loop(
    listener: TcpListener,
    session: &mut Session,
    assets: &publication::Publication,
) -> Result<()> {
    let timeout = Duration::from_secs(session.idle_seconds);
    let mut deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match listener.accept() {
            Ok((stream, peer)) => {
                if !peer.ip().is_loopback() {
                    continue;
                }
                // Malformed requests, disconnected browsers and slow clients do
                // not bring down the server or extend its inactivity deadline.
                if let Ok(activity) = http::handle(stream, session, assets) {
                    if activity.stop {
                        return Ok(());
                    }
                    if activity.active {
                        deadline = Instant::now() + timeout;
                        let next = session::now()?.saturating_add(session.idle_seconds);
                        if next != session.idle_deadline {
                            session.idle_deadline = next;
                            session::save(session)?;
                        }
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(25))
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// Stop only an authenticated server with matching workspace and process start.
/// A stale PID or unrelated listener is never signalled or otherwise controlled.
pub fn stop(ws: &Workspace) -> Result<()> {
    workspace::local_dir(ws)?;
    let root = ws.root.canonicalize()?;
    let _launch = session::lock(&root, "server-launch.lock", true)?;
    let Some(session) = session::read(&root)? else {
        return Ok(());
    };
    if !session::belongs(&session, ws)? || !http::owned(&session) {
        return Err(Error::invalid(
            "temper::server-ownership",
            "saved lesson server is stale or its ownership cannot be verified; no process was stopped",
        ));
    }
    http::shutdown(&session)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if session::read(&root)?.is_none_or(|current| current.session != session.session) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(25));
    }
    Err(Error::invalid(
        "temper::server",
        "authenticated server did not finish shutdown",
    ))
}

pub fn status(ws: &Workspace) -> Result<serde_json::Value> {
    workspace::local_dir(ws)?;
    let Some(session) = session::read(&ws.root)? else {
        return Ok(serde_json::json!({"running": false, "owned": false}));
    };
    let owned = session::belongs(&session, ws)? && http::owned(&session);
    let url = if owned && ws.progress.current < ws.pack.manifest.stages.len() {
        Some(lesson_url(ws, &session)?)
    } else {
        None
    };
    Ok(
        serde_json::json!({"running": owned, "owned": owned, "pid": session.pid,
        "session": session.session, "port": session.port, "url": url,
        "idle_seconds": session.idle_seconds, "idle_deadline": session.idle_deadline}),
    )
}
