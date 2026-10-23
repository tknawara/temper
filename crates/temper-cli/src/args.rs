use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(
    name = "temper",
    version,
    about = "Daily programming practice, local lessons and snapshot-bound Git submissions"
)]
pub struct Cli {
    #[arg(long, global = true, conflicts_with = "jsonl")]
    pub json: bool,
    #[arg(
        long,
        global = true,
        help = "Emit correlated event records instead of the final report"
    )]
    pub jsonl: bool,
    #[arg(long, global = true)]
    pub no_open: bool,
    #[arg(long, global = true, value_enum, default_value = "auto")]
    pub color: Policy,
    #[arg(long, global = true, value_enum, default_value = "auto")]
    pub progress: Policy,
    #[arg(long, global = true, default_value_t = 30, value_parser = clap::value_parser!(u16).range(1..=240))]
    pub minutes: u16,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Policy {
    Auto,
    Always,
    Never,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Register and discover versioned local exercise packs.
    Catalog {
        #[command(subcommand)]
        command: CatalogCommand,
    },
    /// Create a dedicated exercise repository from a pinned starter.
    Start {
        exercise: String,
        #[arg(long, default_value = "rust")]
        profile: String,
        #[arg(long)]
        version: Option<String>,
        #[arg(long)]
        dir: PathBuf,
    },
    /// Return to the current lesson and breadcrumb.
    Resume,
    /// Run cumulative tests on a captured source snapshot; never advance.
    Test {
        #[arg(long)]
        stage: Option<String>,
    },
    /// Retest, commit the exact passing snapshot and advance once.
    Submit {
        #[arg(long)]
        open: bool,
    },
    /// Commit incomplete work without recording stage completion.
    Checkpoint {
        #[arg(short, long)]
        message: String,
    },
    /// Reveal and record a progressive hint.
    Hint {
        #[arg(long, default_value_t = 1)]
        level: usize,
        #[arg(long)]
        stage: Option<String>,
    },
    /// Reveal a complete stage solution without overwriting your work.
    Solution {
        #[command(subcommand)]
        command: SolutionCommand,
    },
    /// Show progress, assistance, recent attempts and review suggestions.
    Status,
    /// Save a resumption breadcrumb.
    Note { text: String },
    /// Diagnose platform, tools, workspace pins and browser capability.
    Doctor,
    Server {
        #[command(subcommand)]
        command: ServerCommand,
    },
    Pack {
        #[command(subcommand)]
        command: PackCommand,
    },
    /// Read the latest command or a workspace run's bounded event log.
    Logs {
        #[arg(long, conflicts_with = "run")]
        last: bool,
        #[arg(long)]
        run: Option<String>,
    },
    Debug {
        #[command(subcommand)]
        command: DebugCommand,
    },
    #[command(name = "__serve", hide = true)]
    Serve {
        #[arg(long)]
        workspace: PathBuf,
        #[arg(long)]
        session: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum CatalogCommand {
    Add { path: PathBuf },
    List,
}

#[derive(Debug, Subcommand)]
pub enum SolutionCommand {
    Show {
        #[arg(long)]
        stage: Option<String>,
        #[arg(long)]
        profile: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ServerCommand {
    Stop,
    Status,
}

#[derive(Debug, Subcommand)]
pub enum PackCommand {
    Lint { path: PathBuf },
    Verify(VerifyArgs),
}

#[derive(Debug, Args)]
pub struct VerifyArgs {
    pub path: PathBuf,
    #[arg(
        long,
        help = "Fresh evidence directory; defaults to the XDG state directory"
    )]
    pub out: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
pub enum DebugCommand {
    Bundle {
        #[arg(long)]
        run: String,
        #[arg(long)]
        output: PathBuf,
    },
}

impl Cli {
    pub fn command_name(&self) -> &'static str {
        match self.command.as_ref() {
            None | Some(Command::Resume) => "resume",
            Some(Command::Catalog { .. }) => "catalog",
            Some(Command::Start { .. }) => "start",
            Some(Command::Test { .. }) => "test",
            Some(Command::Submit { .. }) => "submit",
            Some(Command::Checkpoint { .. }) => "checkpoint",
            Some(Command::Hint { .. }) => "hint",
            Some(Command::Solution { .. }) => "solution",
            Some(Command::Status) => "status",
            Some(Command::Note { .. }) => "note",
            Some(Command::Doctor) => "doctor",
            Some(Command::Server { .. }) => "server",
            Some(Command::Pack { .. }) => "pack",
            Some(Command::Logs { .. }) => "logs",
            Some(Command::Debug { .. }) => "debug",
            Some(Command::Serve { .. }) => "__serve",
        }
    }
}
