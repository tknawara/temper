use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;

// The listener, readiness handshake and one-frame transport are provided.
// Implement the PING response here, then grow the stream parser in stage two.
fn serve(mut stream: TcpStream) -> io::Result<()> {
    let mut frame = [0u8; 14];
    stream.read_exact(&mut frame)?;
    if &frame[..8] == b"*1\r\n$4\r\n"
        && frame[8..12].eq_ignore_ascii_case(b"PING")
        && &frame[12..] == b"\r\n"
    {
        stream.write_all(b"-ERR unknown command\r\n")?;
    } else {
        stream.write_all(b"-ERR protocol error\r\n")?;
    }
    Ok(())
}

fn run() -> io::Result<u8> {
    let listener = match listen()? {
        Some(listener) => listener,
        None => return Ok(2),
    };
    for connection in listener.incoming() {
        // A disconnected client is not a server failure.
        let _ = serve(connection?);
    }
    Ok(0)
}

fn port_argument() -> Option<u16> {
    // Skip argv[0] before decoding: executable paths may contain native bytes.
    let mut args = std::env::args_os().skip(1);
    if args.next()?.as_os_str() != "--port" {
        return None;
    }
    let port = args.next()?.into_string().ok()?;
    if args.next().is_some() || port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    port.parse().ok()
}

fn listen() -> io::Result<Option<TcpListener>> {
    let port = match port_argument() {
        Some(port) => port,
        None => {
            eprintln!("tinyredis: usage: tinyredis --port PORT (0..65535)");
            return Ok(None);
        }
    };
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let mut output = io::stdout().lock();
    writeln!(
        output,
        "LISTENING 127.0.0.1:{}",
        listener.local_addr()?.port()
    )?;
    output.flush()?;
    Ok(Some(listener))
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("tinyredis: {error}");
            ExitCode::FAILURE
        }
    }
}
