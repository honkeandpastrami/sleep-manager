mod api;
mod auth;
mod commands;
mod config;
mod heartbeat;
mod host;
mod listener;
mod peer;
mod serve;
mod state;
mod tls;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

/// This build's version. Releases set `SLEEP_MANAGER_VERSION` from the release
/// tag (packaging/version). Other builds report Cargo.toml's 0.0.0.
pub const VERSION: &str = match option_env!("SLEEP_MANAGER_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// Two-machine sleep/wake control over HTTP. Runs as the waker or the sleeper,
/// whichever this machine's name matches in the configuration.
#[derive(Debug, Parser)]
#[command(version = VERSION)]
struct Cli {
    /// Configuration file
    #[arg(long, value_name = "PATH", env = "SLEEP_MANAGER_CONFIG_PATH", default_value = config::DEFAULT_PATH)]
    config: PathBuf,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    init_logging();
    match serve::run(&cli.config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Logs go to stdout. Under systemd, journald adds timestamps, so they are
/// omitted when `JOURNAL_STREAM` says stdout is the journal.
fn init_logging() {
    use tracing_subscriber::EnvFilter;

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    if std::env::var_os("JOURNAL_STREAM").is_some() {
        builder.without_time().with_ansi(false).init();
    } else {
        builder.init();
    }
}
