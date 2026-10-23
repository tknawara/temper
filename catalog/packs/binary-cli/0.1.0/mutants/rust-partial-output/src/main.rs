use std::io::{self, Read, Write};
use std::process::ExitCode;

fn run() -> io::Result<u8> {
    let args: Vec<String> = match std::env::args_os()
        .skip(1)
        .map(|argument| argument.into_string())
        .collect::<std::result::Result<_, _>>()
    {
        Ok(args) => args,
        Err(_) => {
            io::stderr().lock().write_all(b"bytepipe: usage\n")?;
            return Ok(2);
        }
    };
    if args.len() != 1 || !["copy", "unframe"].contains(&args[0].as_str()) {
        io::stderr().lock().write_all(b"bytepipe: usage\n")?;
        return Ok(2);
    }
    let mut raw = Vec::new();
    io::stdin().lock().read_to_end(&mut raw)?;
    if args[0] == "unframe" {
        if raw.len() < 2 {
            io::stderr()
                .lock()
                .write_all(b"bytepipe: invalid frame\n")?;
            return Ok(1);
        }
        let size = u16::from_be_bytes([raw[0], raw[1]]) as usize;
        if raw.len() != size + 2 {
            io::stdout().lock().write_all(&raw[2..])?;
            io::stderr()
                .lock()
                .write_all(b"bytepipe: invalid frame\n")?;
            return Ok(1);
        }
        io::stdout().lock().write_all(&raw[2..])?;
        return Ok(0);
    }
    io::stdout().lock().write_all(&raw)?;

    Ok(0)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("bytepipe: {error}");
            ExitCode::FAILURE
        }
    }
}
