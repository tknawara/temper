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

fn hash_object() -> Result<()> {
    let mut payload = Vec::new();
    io::stdin().lock().read_to_end(&mut payload)?;
    let mut raw = format!("blob {}\0", payload.len()).into_bytes();
    raw.extend_from_slice(&payload);
    let oid = format!("{:x}", Sha1::digest(&payload));
    println!("{oid}");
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
        [command, flag] if command == "hash-object" && flag == "--stdin" => hash_object(),
        _ => Err("unsupported command".into()),
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
