mod foreground;
mod ipc_server;
mod service;
mod watchdog;

use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::Parser;
use tracing_subscriber::EnvFilter;
use wtlp_core::logging::RotatingFileWriter;
use wtlp_core::{default_config_path, default_logs_dir, default_snapshots_dir};

#[derive(Debug, Parser)]
#[command(name = "wtlp-service", about = "Event-driven Windows power-management service")]
struct Args {
    /// Run in foreground console mode instead of under Windows SCM.
    #[arg(long)]
    console: bool,

    /// Path to config.toml (defaults to %ProgramData%\wtlp\config.toml).
    #[arg(long)]
    config: Option<PathBuf>,

    /// Path to snapshot directory (defaults to %ProgramData%\wtlp\snapshots).
    #[arg(long)]
    snapshots_dir: Option<PathBuf>,

    /// Path to log directory (defaults to %ProgramData%\wtlp\logs).
    #[arg(long)]
    logs_dir: Option<PathBuf>,
}

fn init_logging(logs_dir: &Path, console: bool) -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    if console {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(false)
            .init();
    } else {
        let writer = RotatingFileWriter::open(logs_dir, "wtlp.log")?;
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_ansi(false)
            .with_writer(writer)
            .init();
    }
    Ok(())
}

fn main() -> Result<()> {
    let args = Args::parse();
    let config_path = args.config.unwrap_or_else(default_config_path);
    let snapshots_dir = args.snapshots_dir.unwrap_or_else(default_snapshots_dir);
    let logs_dir = args.logs_dir.unwrap_or_else(default_logs_dir);

    init_logging(&logs_dir, args.console)?;

    if args.console {
        tracing::info!(config = %config_path.display(), "starting wtlp-service in console mode");
        service::run_console(config_path, snapshots_dir, logs_dir)?;
    } else {
        service::dispatch_service(config_path, snapshots_dir, logs_dir)?;
    }
    Ok(())
}
