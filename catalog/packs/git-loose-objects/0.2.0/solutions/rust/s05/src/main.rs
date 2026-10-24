use flate2::write::ZlibEncoder;
use flate2::Compression;
use flate2::{Decompress, FlushDecompress, Status};
use sha1::{Digest, Sha1};
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

fn init_repo() -> Result<()> {
    fs::create_dir_all(".git/objects")?;
    fs::create_dir_all(".git/refs/heads")?;
    if !Path::new(".git/HEAD").exists() {
        fs::write(".git/HEAD", b"ref: refs/heads/main\n")?;
    }
    Ok(())
}

fn hash_object(write: bool) -> Result<()> {
    let mut payload = Vec::new();
    io::stdin().lock().read_to_end(&mut payload)?;
    let mut raw = format!("blob {}\0", payload.len()).into_bytes();
    raw.extend_from_slice(&payload);
    let oid = format!("{:x}", Sha1::digest(&raw));
    if write {
        write_object(&oid, &raw)?;
    }
    println!("{oid}");
    Ok(())
}

fn write_object(oid: &str, raw: &[u8]) -> Result<()> {
    let root = Path::new(".git/objects");
    if !root.is_dir() {
        return Err("repository not initialized".into());
    }
    let directory = root.join(&oid[..2]);
    fs::create_dir_all(&directory)?;
    let target = directory.join(&oid[2..]);
    if !target.exists() {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(raw)?;
        fs::write(target, encoder.finish()?)?;
    }
    Ok(())
}

fn cat_object(oid: &str) -> Result<()> {
    if oid.len() != 40
        || !oid
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("invalid object identifier".into());
    }
    let encoded = fs::read(Path::new(".git/objects").join(&oid[..2]).join(&oid[2..]))?;
    let mut decoder = Decompress::new(true);
    let mut raw = Vec::new();
    // A fixed output buffer lets the decoder report completion and consumed input.
    loop {
        let mut chunk = [0u8; 8192];
        let before_in = decoder.total_in();
        let before_out = decoder.total_out();
        let status = decoder.decompress(
            &encoded[before_in as usize..],
            &mut chunk,
            FlushDecompress::None,
        )?;
        let produced = (decoder.total_out() - before_out) as usize;
        raw.extend_from_slice(&chunk[..produced]);
        if status == Status::StreamEnd {
            if decoder.total_in() as usize != encoded.len() {
                return Err("trailing compressed bytes".into());
            }
            break;
        }
        if before_in == decoder.total_in() && produced == 0 {
            return Err("incomplete compressed object".into());
        }
    }
    let delimiter = raw
        .iter()
        .position(|&b| b == 0)
        .ok_or("missing object header")?;
    let payload = &raw[delimiter + 1..];
    let header = &raw[..delimiter];
    let length = header.strip_prefix(b"blob ").ok_or("invalid object type")?;
    if length.is_empty()
        || !length.iter().all(u8::is_ascii_digit)
        || (length.len() > 1 && length[0] == b'0')
    {
        return Err("invalid blob length".into());
    }
    let declared: usize = std::str::from_utf8(length)?.parse()?;
    if declared != payload.len() {
        return Err("blob length mismatch".into());
    }
    if format!("{:x}", Sha1::digest(&raw)) != oid {
        return Err("object hash mismatch".into());
    }
    io::stdout().lock().write_all(payload)?;
    Ok(())
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.into_string())
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| "command and object ID arguments must be UTF-8")?;
    match args.as_slice() {
        [command] if command == "init" => init_repo(),
        [command, flag] if command == "hash-object" && flag == "--stdin" => hash_object(false),
        [command, write, stdin]
            if command == "hash-object" && write == "-w" && stdin == "--stdin" =>
        {
            hash_object(true)
        }
        [command, flag, oid] if command == "cat-file" && flag == "-p" => cat_object(oid),
        _ => Err("unsupported command".into()),
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
