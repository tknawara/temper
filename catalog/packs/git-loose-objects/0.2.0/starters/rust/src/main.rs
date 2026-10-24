// Start with command dispatch; complete the repository layout from stage 1.
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if matches!(args.as_slice(), [command] if command.to_str() == Some("init")) {
        if let Err(error) = std::fs::create_dir_all(".git") {
            eprintln!("{error}");
            std::process::exit(1);
        }
    } else {
        eprintln!("unsupported command");
        std::process::exit(2);
    }
}
