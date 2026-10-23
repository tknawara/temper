use super::*;
use std::{collections::BTreeMap, fs, sync::mpsc};

fn start(root: &Path, idle_seconds: u64) -> Result<(Session, mpsc::Receiver<Result<()>>)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let session = Session {
        schema_version: 1,
        session: uuid::Uuid::new_v4().to_string(),
        token: session::secret(),
        control_token: session::secret(),
        pid: std::process::id(),
        process_start: session::process_start(std::process::id())?,
        workspace: root.to_owned(),
        workspace_digest: session::workspace_digest(root)?,
        pack_digest: format!("sha256:{}", "0".repeat(64)).parse().map_err(
            |error: temper_core::Error| Error::invalid("temper::test", error.to_string()),
        )?,
        port: listener.local_addr()?.port(),
        idle_seconds,
        idle_deadline: session::now()?.saturating_add(idle_seconds),
    };
    session::save(&session)?;
    let mut running = session.clone();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let assets = BTreeMap::from([(
            "pages/stage.html".to_owned(),
            publication::Asset {
                bytes: b"public lesson".to_vec(),
                content_type: "text/html",
            },
        )]);
        let result = serve_loop(listener, &mut running, &assets);
        let cleanup = session::remove(&running);
        let _ = sender.send(result.and(cleanup));
    });
    Ok((session, receiver))
}

fn finished(receiver: mpsc::Receiver<Result<()>>) -> Result<()> {
    receiver
        .recv_timeout(Duration::from_secs(3))
        .map_err(|error| Error::invalid("temper::test", format!("server did not exit: {error}")))?
}

#[test]
fn ownership_requires_session_process_and_control_secret() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::create_dir_all(root.path().join(".temper/local"))?;
    let (session, receiver) = start(root.path(), 2)?;
    assert!(http::owned(&session));
    let mut stale = session.clone();
    stale.session = uuid::Uuid::new_v4().to_string();
    assert!(!http::owned(&stale));
    stale = session.clone();
    stale.pid = session.pid.saturating_add(1);
    assert!(!http::owned(&stale));
    stale = session.clone();
    stale.process_start.push_str("-reused-pid");
    assert!(!http::owned(&stale));
    stale = session.clone();
    stale.control_token = session::secret();
    assert!(!http::owned(&stale));
    assert!(http::shutdown(&stale).is_err());
    assert!(http::owned(&session));
    http::shutdown(&session)?;
    finished(receiver)?;
    assert!(session::read(root.path())?.is_none());
    Ok(())
}

#[test]
fn idle_exit_removes_identity_and_allows_a_fresh_session() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::create_dir_all(root.path().join(".temper/local"))?;
    let (first, receiver) = start(root.path(), 1)?;
    assert!(http::owned(&first));
    finished(receiver)?;
    assert!(session::read(root.path())?.is_none());
    assert!(!http::owned(&first));
    let (second, receiver) = start(root.path(), 1)?;
    assert_ne!(first.session, second.session);
    assert_ne!(first.token, second.token);
    assert!(http::owned(&second));
    http::shutdown(&second)?;
    finished(receiver)?;
    Ok(())
}

#[test]
fn exclusive_owner_lock_deduplicates_launches() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::create_dir_all(root.path().join(".temper/local"))?;
    let first = session::lock(root.path(), "server-owner.lock", false)?;
    assert!(session::lock(root.path(), "server-owner.lock", false).is_err());
    drop(first);
    let _next = session::lock(root.path(), "server-owner.lock", false)?;
    Ok(())
}
