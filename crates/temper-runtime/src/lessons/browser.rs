use crate::{Error, Result};
use std::{
    env, fs, io,
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn is_wsl() -> bool {
    env::var_os("WSL_INTEROP").is_some()
        || env::var_os("WSL_DISTRO_NAME").is_some()
        || fs::read_to_string("/proc/sys/kernel/osrelease")
            .is_ok_and(|value| value.to_ascii_lowercase().contains("microsoft"))
}

fn configured(value: &str) -> Result<Vec<std::ffi::OsString>> {
    use std::os::unix::ffi::OsStrExt;
    #[derive(serde::Deserialize)]
    #[serde(transparent)]
    struct Arguments(#[serde(with = "temper_protocol::native::argv")] Vec<std::ffi::OsString>);
    let Arguments(argv) = serde_json::from_str(value).map_err(|error| {
        Error::context(
            "temper::browser",
            "TEMPER_BROWSER must be a native JSON argv array",
            error,
        )
    })?;
    if argv.is_empty() || argv[0].is_empty() || argv.iter().any(|arg| arg.as_bytes().contains(&0)) {
        return Err(Error::invalid(
            "temper::browser",
            "TEMPER_BROWSER must contain an executable and valid argv",
        ));
    }
    Ok(argv)
}

fn launch(argv: &[std::ffi::OsString], url: &str) -> io::Result<()> {
    let Some(program) = argv.first() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty browser argv",
        ));
    };
    let mut child = Command::new(program)
        .args(&argv[1..])
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    // Detect immediate opener failure, but never wait for a browser window to
    // close. No shell parsing: configured arguments and the URL remain literal.
    let deadline = Instant::now() + Duration::from_millis(250);
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!(
                    "browser opener exited with {status}"
                )))
            };
        }
        thread::sleep(Duration::from_millis(10));
    }
    let program = program.to_owned();
    thread::spawn(move || match child.wait() {
        Ok(status) if !status.success() => crate::observability::event(
            "browser.open_failed",
            serde_json::json!({"program": temper_protocol::native::value(&program), "pid": child.id(), "error": format!("opener exited with {status}")}),
        ),
        Err(error) => crate::observability::event(
            "browser.cleanup_failed",
            serde_json::json!({"program": temper_protocol::native::value(&program), "pid": child.id(), "error": error.to_string()}),
        ),
        Ok(_) => {}
    });
    Ok(())
}

/// Open a loopback lesson URL without invoking a shell or blocking on a browser.
/// WSL-aware openers take precedence; `TEMPER_BROWSER` is a JSON argv array with
/// the URL appended as its final argument. The CLI must always print that URL.
pub fn open(url: &str) -> Result<()> {
    let Some(local) = url.strip_prefix("http://127.0.0.1:") else {
        return Err(Error::invalid(
            "temper::browser",
            "only local lesson URLs can be opened",
        ));
    };
    let valid_port = local
        .split_once('/')
        .and_then(|(port, _)| port.parse::<u16>().ok())
        .is_some_and(|port| port != 0);
    if !valid_port
        || url
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(Error::invalid("temper::browser", "invalid lesson URL"));
    }
    let mut failures = Vec::new();
    if is_wsl() {
        for program in ["wslview", "wsl-open"] {
            match launch(&[program.into()], url) {
                Ok(()) => return Ok(()),
                Err(error) => failures.push(format!("{program}: {error}")),
            }
        }
    }
    if let Some(value) = env::var_os("TEMPER_BROWSER") {
        let value = value
            .to_str()
            .ok_or_else(|| Error::invalid("temper::browser", "TEMPER_BROWSER is not UTF-8"))?;
        launch(&configured(value)?, url).map_err(|error| {
            Error::context(
                "temper::browser",
                "configured browser failed; open the printed URL manually",
                error,
            )
        })?;
        return Ok(());
    }
    for argv in [vec!["xdg-open".into()], vec!["gio".into(), "open".into()]] {
        match launch(&argv, url) {
            Ok(()) => return Ok(()),
            Err(error) => failures.push(format!("{:?}: {error}", argv[0])),
        }
    }
    Err(Error::invalid(
        "temper::browser",
        format!(
            "no browser opener succeeded ({}); set TEMPER_BROWSER to a JSON argv array or open the printed URL manually",
            failures.join("; ")
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_configuration_is_literal_argv() -> Result<()> {
        assert_eq!(
            configured(r#"["browser", "--profile", "a path;not shell"]"#)?,
            vec!["browser", "--profile", "a path;not shell"]
        );
        for value in [
            "browser --profile x",
            "[]",
            r#"[""]"#,
            r#"["browser", "\u0000"]"#,
        ] {
            assert!(configured(value).is_err());
        }
        Ok(())
    }
}
