use super::{
    publication::{Publication, safe_path},
    session::Session,
};
use crate::{Error, Result};
use std::{
    collections::BTreeSet,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::{Duration, Instant},
};

const CSP: &str = "default-src 'none'; style-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; object-src 'none'; sandbox allow-same-origin";
const IO_TIMEOUT: Duration = Duration::from_millis(500);
// Control probes must outlast a bounded request already being served.
const CONTROL_TIMEOUT: Duration = Duration::from_secs(5);

struct Request {
    method: String,
    target: String,
    authorization: Option<String>,
    origin: Option<String>,
}

#[derive(Default)]
pub(super) struct Activity {
    pub active: bool,
    pub stop: bool,
}

fn request(stream: &mut TcpStream, port: u16) -> Result<Request> {
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut bytes = Vec::with_capacity(1024);
    let mut chunk = [0; 1024];
    while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
        if bytes.len() >= 8192 || Instant::now() >= deadline {
            return Err(Error::invalid(
                "temper::server",
                "HTTP request exceeds limits",
            ));
        }
        let length = stream.read(&mut chunk)?;
        if length == 0 {
            return Err(Error::invalid("temper::server", "incomplete HTTP request"));
        }
        bytes.extend_from_slice(&chunk[..length]);
        if bytes.len() > 8192 {
            return Err(Error::invalid(
                "temper::server",
                "HTTP request exceeds limits",
            ));
        }
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| Error::invalid("temper::server", "invalid HTTP encoding"))?;
    if !text.ends_with("\r\n\r\n") || text[..text.len() - 4].contains("\r\n\r\n") {
        return Err(Error::invalid(
            "temper::server",
            "HTTP bodies and pipelining are prohibited",
        ));
    }
    let mut lines = text[..text.len() - 4].split("\r\n");
    let first = lines
        .next()
        .ok_or_else(|| Error::invalid("temper::server", "missing HTTP request"))?;
    let words: Vec<_> = first.split(' ').collect();
    if words.len() != 3 || words[2] != "HTTP/1.1" || !matches!(words[0], "GET" | "HEAD" | "POST") {
        return Err(Error::invalid("temper::server", "unsupported HTTP request"));
    }
    let mut headers = BTreeSet::new();
    let mut host = None;
    let mut authorization = None;
    let mut origin = None;
    for line in lines {
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| Error::invalid("temper::server", "malformed HTTP header"))?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            || value
                .bytes()
                .any(|byte| byte < 32 && byte != b'\t' || byte == 127)
        {
            return Err(Error::invalid("temper::server", "invalid HTTP header"));
        }
        let name = name.to_ascii_lowercase();
        if !headers.insert(name.clone()) {
            return Err(Error::invalid("temper::server", "duplicate HTTP header"));
        }
        let value = value.trim();
        match name.as_str() {
            "host" => host = Some(value.to_owned()),
            "authorization" => authorization = Some(value.to_owned()),
            "origin" => origin = Some(value.to_owned()),
            "transfer-encoding" => {
                return Err(Error::invalid(
                    "temper::server",
                    "request bodies prohibited",
                ));
            }
            "content-length" if value != "0" => {
                return Err(Error::invalid(
                    "temper::server",
                    "request bodies prohibited",
                ));
            }
            _ => {}
        }
    }
    if host.as_deref() != Some(format!("127.0.0.1:{port}").as_str()) {
        return Err(Error::invalid("temper::server", "untrusted HTTP Host"));
    }
    if origin
        .as_deref()
        .is_some_and(|value| value != format!("http://127.0.0.1:{port}"))
    {
        return Err(Error::invalid("temper::server", "untrusted HTTP Origin"));
    }
    Ok(Request {
        method: words[0].to_owned(),
        target: words[1].to_owned(),
        authorization,
        origin,
    })
}

fn response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    head: bool,
) -> Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: {content_type}\r\nConnection: close\r\nCache-Control: no-store\r\nContent-Security-Policy: {CSP}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\nX-Frame-Options: DENY\r\n\r\n",
        body.len()
    )?;
    if !head {
        let deadline = Instant::now() + Duration::from_secs(2);
        for chunk in body.chunks(16_384) {
            if Instant::now() >= deadline {
                return Err(Error::invalid(
                    "temper::server",
                    "HTTP response deadline exceeded",
                ));
            }
            stream.write_all(chunk)?;
        }
    }
    Ok(())
}

pub(super) fn handle(
    mut stream: TcpStream,
    session: &Session,
    assets: &Publication,
) -> Result<Activity> {
    let request = match request(&mut stream, session.port) {
        Ok(request) => request,
        Err(_) => {
            response(
                &mut stream,
                "400 Bad Request",
                "text/plain",
                b"Bad request\n",
                false,
            )?;
            return Ok(Activity::default());
        }
    };
    let prefix = format!("/{}/", session.token);
    let Some(path) = request.target.strip_prefix(&prefix) else {
        response(
            &mut stream,
            "404 Not Found",
            "text/plain",
            b"Not found\n",
            request.method == "HEAD",
        )?;
        return Ok(Activity::default());
    };
    if matches!(path, "__identity" | "__stop") {
        let authenticated = request.authorization.as_deref()
            == Some(format!("Bearer {}", session.control_token).as_str())
            && request.origin.is_none();
        let method_allowed = (path == "__identity" && request.method == "GET")
            || (path == "__stop" && request.method == "POST");
        if !authenticated || !method_allowed {
            response(
                &mut stream,
                "403 Forbidden",
                "text/plain",
                b"Forbidden\n",
                request.method == "HEAD",
            )?;
            return Ok(Activity::default());
        }
        response(
            &mut stream,
            "200 OK",
            "application/json",
            &serde_json::to_vec(session)?,
            false,
        )?;
        return Ok(Activity {
            active: true,
            stop: path == "__stop",
        });
    }
    if matches!(request.method.as_str(), "GET" | "HEAD")
        && safe_path(path)
        && let Some(asset) = assets.get(path)
    {
        response(
            &mut stream,
            "200 OK",
            asset.content_type,
            &asset.bytes,
            request.method == "HEAD",
        )?;
        return Ok(Activity {
            active: true,
            stop: false,
        });
    }
    response(
        &mut stream,
        "404 Not Found",
        "text/plain",
        b"Not found\n",
        request.method == "HEAD",
    )?;
    Ok(Activity::default())
}

fn exchange(session: &Session, stop: bool) -> Result<Session> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, session.port));
    let mut stream = TcpStream::connect_timeout(&address, IO_TIMEOUT)?;
    stream.set_read_timeout(Some(CONTROL_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let (method, route) = if stop {
        ("POST", "__stop")
    } else {
        ("GET", "__identity")
    };
    write!(
        stream,
        "{method} /{}/{route} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
        session.token, session.port, session.control_token
    )?;
    let mut bytes = Vec::new();
    let deadline = Instant::now() + CONTROL_TIMEOUT;
    let mut chunk = [0; 4096];
    loop {
        if Instant::now() >= deadline || bytes.len() > 32_768 {
            return Err(Error::invalid(
                "temper::server",
                "ownership response exceeds limits",
            ));
        }
        let length = stream.read(&mut chunk)?;
        if length == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..length]);
    }
    if bytes.len() > 32_768 || !bytes.starts_with(b"HTTP/1.1 200 OK\r\n") {
        return Err(Error::invalid(
            "temper::server",
            "server ownership request failed",
        ));
    }
    let boundary = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| Error::invalid("temper::server", "invalid ownership response"))?;
    Ok(serde_json::from_slice(&bytes[boundary + 4..])?)
}

pub(super) fn owned(session: &Session) -> bool {
    exchange(session, false).is_ok_and(|mut remote| {
        remote.idle_deadline = session.idle_deadline;
        remote == *session
    })
}

pub(super) fn shutdown(session: &Session) -> Result<()> {
    let mut remote = exchange(session, true)?;
    remote.idle_deadline = session.idle_deadline;
    if remote != *session {
        return Err(Error::invalid(
            "temper::server",
            "shutdown ownership response did not match",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{publication::Asset, session};
    use super::*;
    use std::{collections::BTreeMap, net::TcpListener, thread};

    fn fixture(port: u16) -> Result<Session> {
        Ok(Session {
            schema_version: 1,
            session: uuid::Uuid::new_v4().to_string(),
            token: session::secret(),
            control_token: session::secret(),
            pid: std::process::id(),
            process_start: "test".into(),
            workspace: "/test".into(),
            workspace_digest: "test".into(),
            pack_digest: format!("sha256:{}", "0".repeat(64)).parse().map_err(
                |error: temper_core::Error| Error::invalid("temper::test", error.to_string()),
            )?,
            port,
            idle_seconds: 10,
            idle_deadline: 10,
        })
    }

    fn roundtrip(
        target: &str,
        host: &str,
        authorization: bool,
        method: &str,
    ) -> Result<(String, Activity)> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let session = fixture(port)?;
        let token = session.token.clone();
        let auth = if authorization {
            format!("Authorization: Bearer {}\r\n", session.control_token)
        } else {
            String::new()
        };
        let thread = thread::spawn(move || {
            let assets = BTreeMap::from([(
                "pages/stage.html".into(),
                Asset {
                    bytes: b"public lesson".to_vec(),
                    content_type: "text/html",
                },
            )]);
            let (stream, _) = listener.accept()?;
            handle(stream, &session, &assets)
        });
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let host = if host == "valid" {
            format!("127.0.0.1:{port}")
        } else {
            host.to_owned()
        };
        let target = target.replace("TOKEN", &token);
        write!(
            stream,
            "{method} {target} HTTP/1.1\r\nHost: {host}\r\n{auth}\r\n"
        )?;
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        let activity = thread
            .join()
            .map_err(|_| Error::invalid("temper::test", "server thread failed"))??;
        Ok((response, activity))
    }

    #[test]
    fn real_http_rejects_hostile_paths_and_hosts() -> Result<()> {
        let (response, activity) = roundtrip("/TOKEN/pages/stage.html", "valid", false, "GET")?;
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("Content-Security-Policy: default-src 'none'"));
        assert!(activity.active);
        for target in [
            "/wrong/pages/stage.html",
            "/TOKEN/pages/../secret",
            "/TOKEN/pages/%2e%2e/secret",
            "/TOKEN/solutions/s01.html",
            "/TOKEN/.temper/project.json",
            "/TOKEN/pages//stage.html",
            "/TOKEN/pages/stage.html?x=1",
        ] {
            let (response, activity) = roundtrip(target, "valid", false, "GET")?;
            assert!(response.starts_with("HTTP/1.1 404 Not Found"), "{target}");
            assert!(!activity.active);
        }
        for host in [
            "evil.example",
            "localhost",
            "127.0.0.1",
            "127.0.0.1:1",
            "127.0.0.1:1\r\nHost: evil",
        ] {
            assert!(
                roundtrip("/TOKEN/pages/stage.html", host, false, "GET")?
                    .0
                    .starts_with("HTTP/1.1 400")
            );
        }
        Ok(())
    }

    #[test]
    fn shutdown_requires_private_authorization_and_method() -> Result<()> {
        assert!(!roundtrip("/TOKEN/__stop", "valid", false, "POST")?.1.stop);
        assert!(!roundtrip("/TOKEN/__stop", "valid", true, "GET")?.1.stop);
        assert!(roundtrip("/TOKEN/__stop", "valid", true, "POST")?.1.stop);
        Ok(())
    }
}
