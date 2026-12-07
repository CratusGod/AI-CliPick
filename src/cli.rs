use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "ai-clipick",
    version,
    about = "Choose and launch Claude Code, Antigravity, Hermes, or custom AI CLIs"
)]
pub struct Cli {
    /// Mark invocation as coming from a desktop entry (uses Settings default starting directory)
    #[arg(long)]
    pub desktop: bool,

    /// Override starting directory for this session
    #[arg(long, value_name = "PATH")]
    pub dir: Option<PathBuf>,

    /// Run headless GUI widget & launch self-test (used in isolated Wayland test)
    #[arg(long, hide = true)]
    pub self_test: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Open the clickable GTK4 launcher window (default)
    Gui {
        #[arg(long)]
        desktop: bool,
        #[arg(long, value_name = "PATH")]
        dir: Option<PathBuf>,
    },
    /// List detected (or all) AI CLI tools
    List {
        /// Include uninstalled and hidden tools
        #[arg(long)]
        all: bool,
        /// Output JSON
        #[arg(long)]
        json: bool,
    },
    /// Launch an AI CLI directly from the terminal
    Run {
        /// Tool ID (e.g. claude, agy, hermes, rashin)
        id: String,
        /// Override working directory
        #[arg(long, value_name = "PATH")]
        dir: Option<PathBuf>,
        /// Print resolved launch plan without spawning a terminal
        #[arg(long)]
        dry_run: bool,
        /// Extra trailing arguments forwarded to the AI CLI
        #[arg(last = true)]
        extra_args: Vec<String>,
    },
    /// Add or update a custom AI CLI entry
    Add {
        /// Unique identifier (e.g. my-agent)
        id: String,
        /// Display name
        #[arg(long)]
        name: String,
        /// Base command or binary (e.g. my-cli)
        #[arg(long)]
        cmd: String,
        /// Short subtitle shown under the name
        #[arg(long, default_value = "Custom AI CLI")]
        desc: String,
        /// Steam-style launch options (trailing flags or %command% wrapper)
        #[arg(long, default_value = "")]
        launch_options: String,
        /// Optional per-AI starting directory override
        #[arg(long)]
        dir: Option<String>,
    },
    /// Remove a custom AI CLI entry
    Remove {
        /// Tool ID to remove
        id: String,
    },
    /// Config helpers
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Check for updates or reinstall the latest version from GitHub
    Update {
        /// Only check if a newer commit is available on GitHub
        #[arg(long)]
        check: bool,
        /// Print the update command without executing it
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    /// Print the path to config.json
    Path,
}
