use std::collections::HashMap;
use std::io::{self, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

struct Value {
    bytes: Vec<u8>,
    deadline: Option<Instant>,
}

type Store = HashMap<Vec<u8>, Value>;

const EXPIRY_ERROR: &[u8] = b"-ERR invalid expire time\r\n";

fn expire(state: &mut Store, key: &[u8], now: Instant) {
    let expired = state
        .get(key)
        .and_then(|value| value.deadline)
        // Negative control: deadlines are stored but never expire a value.
        .is_some_and(|deadline| {
            let _ = (now, deadline);
            false
        });
    if expired {
        state.remove(key);
    }
}

fn milliseconds(raw: &[u8]) -> Option<u64> {
    if raw.len() > 8
        || !matches!(raw.first(), Some(b'1'..=b'9'))
        || !raw.iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let value: u64 = std::str::from_utf8(raw).ok()?.parse().ok()?;
    if value <= 86_400_000 {
        Some(value)
    } else {
        None
    }
}

const PROTOCOL_ERROR: &[u8] = b"-ERR protocol error\r\n";
const ARITY_ERROR: &[u8] = b"-ERR wrong number of arguments\r\n";

#[derive(Debug)]
enum FrameError {
    Protocol,
    Disconnected,
}

fn exact(reader: &mut impl Read, output: &mut [u8]) -> Result<(), FrameError> {
    reader
        .read_exact(output)
        .map_err(|_| FrameError::Disconnected)
}

fn byte(reader: &mut impl Read) -> Result<u8, FrameError> {
    let mut output = [0];
    exact(reader, &mut output)?;
    Ok(output[0])
}

fn length(reader: &mut impl Read, maximum: usize) -> Result<usize, FrameError> {
    let first = byte(reader)?;
    if !first.is_ascii_digit() {
        return Err(FrameError::Protocol);
    }
    let mut value = usize::from(first - b'0');
    let mut digits = 1;
    loop {
        let next = byte(reader)?;
        if next == b'\r' {
            if byte(reader)? != b'\n' || value > maximum {
                return Err(FrameError::Protocol);
            }
            return Ok(value);
        }
        // Five digits suffice for every allowed length. Bound arithmetic and
        // reading before accepting more digits, including malicious long lines.
        if !next.is_ascii_digit() || first == b'0' || digits == 5 {
            return Err(FrameError::Protocol);
        }
        value = value * 10 + usize::from(next - b'0');
        digits += 1;
        if value > maximum {
            return Err(FrameError::Protocol);
        }
    }
}

fn frame(reader: &mut impl Read) -> Result<Vec<Vec<u8>>, FrameError> {
    if byte(reader)? != b'*' {
        return Err(FrameError::Protocol);
    }
    let count = length(reader, 16)?;
    if count == 0 {
        return Err(FrameError::Protocol);
    }
    let mut args = Vec::with_capacity(count);
    for _ in 0..count {
        if byte(reader)? != b'$' {
            return Err(FrameError::Protocol);
        }
        let size = length(reader, 65_536)?;
        let mut argument = vec![0; size];
        exact(reader, &mut argument)?;
        let mut ending = [0; 2];
        exact(reader, &mut ending)?;
        if ending != *b"\r\n" {
            return Err(FrameError::Protocol);
        }
        args.push(argument);
    }
    Ok(args)
}

enum Reply {
    Static(&'static [u8]),
    Bulk(Vec<u8>),
    Integer(i64),
}

impl Reply {
    fn write(self, stream: &mut TcpStream) -> io::Result<()> {
        match self {
            Self::Static(bytes) => stream.write_all(bytes),
            Self::Bulk(bytes) => {
                write!(stream, "${}\r\n", bytes.len())?;
                stream.write_all(&bytes)?;
                stream.write_all(b"\r\n")
            }
            Self::Integer(number) => write!(stream, ":{number}\r\n"),
        }
    }
}

const INTEGER_ERROR: &[u8] = b"-ERR value is not an integer or out of range\r\n";

fn integer(value: &[u8]) -> Option<i64> {
    if value == b"0" {
        return Some(0);
    }
    let digits = value.strip_prefix(b"-").unwrap_or(value);
    if !matches!(digits.first(), Some(b'1'..=b'9')) || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(value).ok()?.parse().ok()
}

fn execute(mut args: Vec<Vec<u8>>, state: &mut Store) -> Reply {
    if args[0].eq_ignore_ascii_case(b"PING") {
        return if args.len() == 1 {
            Reply::Static(b"+PONG\r\n")
        } else {
            Reply::Static(ARITY_ERROR)
        };
    }
    if args[0].eq_ignore_ascii_case(b"ECHO") {
        return if args.len() == 2 {
            Reply::Bulk(args.remove(1))
        } else {
            Reply::Static(ARITY_ERROR)
        };
    }
    let now = Instant::now();
    if args[0].eq_ignore_ascii_case(b"SET") {
        if args.len() != 3 && args.len() != 5 {
            return Reply::Static(ARITY_ERROR);
        }
        let deadline = if args.len() == 5 {
            if !args[3].eq_ignore_ascii_case(b"PX") {
                return Reply::Static(ARITY_ERROR);
            }
            let duration = match milliseconds(&args[4]) {
                Some(value) => Duration::from_millis(value),
                None => return Reply::Static(EXPIRY_ERROR),
            };
            match now.checked_add(duration) {
                Some(deadline) => Some(deadline),
                None => return Reply::Static(EXPIRY_ERROR),
            }
        } else {
            None
        };
        // Validate every option before touching the existing value or its TTL.
        let bytes = args.remove(2);
        let key = args.remove(1);
        state.insert(key, Value { bytes, deadline });
        return Reply::Static(b"+OK\r\n");
    }
    if args[0].eq_ignore_ascii_case(b"GET") {
        if args.len() != 2 {
            return Reply::Static(ARITY_ERROR);
        }
        expire(state, &args[1], now);
        return match state.get(args[1].as_slice()) {
            Some(value) => Reply::Bulk(value.bytes.clone()),
            None => Reply::Static(b"$-1\r\n"),
        };
    }
    if args[0].eq_ignore_ascii_case(b"DEL") {
        if args.len() < 2 {
            return Reply::Static(ARITY_ERROR);
        }
        let mut removed = 0;
        for key in &args[1..] {
            expire(state, key, now);
            if state.remove(key.as_slice()).is_some() {
                removed += 1;
            }
        }
        return Reply::Integer(removed);
    }
    if args[0].eq_ignore_ascii_case(b"EXISTS") {
        if args.len() < 2 {
            return Reply::Static(ARITY_ERROR);
        }
        let mut count = 0;
        for key in &args[1..] {
            expire(state, key, now);
            if state.contains_key(key.as_slice()) {
                count += 1;
            }
        }
        return Reply::Integer(count);
    }
    if args[0].eq_ignore_ascii_case(b"INCR") {
        if args.len() != 2 {
            return Reply::Static(ARITY_ERROR);
        }
        expire(state, &args[1], now);
        let (current, deadline) = match state.get(args[1].as_slice()) {
            Some(value) => match integer(&value.bytes) {
                Some(number) => (number, value.deadline),
                None => return Reply::Static(INTEGER_ERROR),
            },
            None => (0, None),
        };
        let next = match current.checked_add(1) {
            Some(number) => number,
            None => return Reply::Static(INTEGER_ERROR),
        };
        state.insert(
            args.remove(1),
            Value {
                bytes: next.to_string().into_bytes(),
                deadline,
            },
        );
        return Reply::Integer(next);
    }
    if args[0].eq_ignore_ascii_case(b"PTTL") {
        if args.len() != 2 {
            return Reply::Static(ARITY_ERROR);
        }
        expire(state, &args[1], now);
        let remaining = match state.get(args[1].as_slice()) {
            None => -2,
            Some(value) => match value.deadline {
                None => -1,
                Some(deadline) => deadline.saturating_duration_since(now).as_millis() as i64,
            },
        };
        return Reply::Integer(remaining);
    }
    Reply::Static(b"-ERR unknown command\r\n")
}

fn serve(mut stream: TcpStream, state: Arc<Mutex<Store>>) -> io::Result<()> {
    // BufReader retains bytes beyond the current frame for pipelined requests.
    // No socket read occurs while shared state is locked.
    let mut reader = BufReader::new(stream.try_clone()?);
    loop {
        let args = match frame(&mut reader) {
            Ok(args) => args,
            Err(FrameError::Disconnected) => return Ok(()),
            Err(FrameError::Protocol) => {
                stream.write_all(PROTOCOL_ERROR)?;
                return Ok(());
            }
        };
        let reply = {
            let mut guard = state
                .lock()
                .map_err(|_| io::Error::other("state lock poisoned"))?;
            execute(args, &mut guard)
        };
        // Snapshot the reply, release the lock, then perform potentially slow I/O.
        reply.write(&mut stream)?;
    }
}

fn run() -> io::Result<u8> {
    let listener = match listen()? {
        Some(listener) => listener,
        None => return Ok(2),
    };
    let state = Arc::new(Mutex::new(Store::new()));
    for connection in listener.incoming() {
        let stream = connection?;
        let state = Arc::clone(&state);
        thread::Builder::new().spawn(move || {
            let _ = serve(stream, state);
        })?;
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
