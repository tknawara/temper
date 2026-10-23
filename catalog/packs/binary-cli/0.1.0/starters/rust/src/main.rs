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
    if args.len() != 1 || !["copy"].contains(&args[0].as_str()) {
        io::stderr().lock().write_all(b"bytepipe: usage\n")?;
        return Ok(2);
    }
    let mut raw = Vec::new();
    io::stdin().lock().read_to_end(&mut raw)?;

    io::stdout().lock().write_all(&raw)?;
    // Stage 1 asks for exact bytes, without this output decoration.
    io::stdout().lock().write_all(b"\n")?;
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
