mod logs_cmd;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::ClientOptions;
use windows_service::service::{
    ServiceAccess, ServiceAction, ServiceActionType, ServiceErrorControl, ServiceFailureActions,
    ServiceFailureResetPeriod, ServiceInfo, ServiceStartType, ServiceType,
};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use wtlp_core::guids;
use wtlp_core::ipc::{IpcRequest, IpcResponse, ServiceStatus as IpcServiceStatus, PIPE_NAME};
use wtlp_core::{
    apply_profile, default_config_path, default_logs_dir, default_snapshots_dir, detect_oem,
    get_active_scheme, get_power_status, load_preset, read_battery_telemetry,
    read_scheme_snapshot, revert_to_snapshot, Config, ProfileKind, SnapshotStore,
    SystemPowerBackend, PRESET_NAMES,
};

const SERVICE_NAME: &str = "wtlp";
const DEFAULT_INSTALL_DIR: &str = r"C:\Program Files\wtlp";
const SERVICE_DISPLAY_NAME: &str = "wtlp Power Management Service";
const SERVICE_DESCRIPTION: &str =
    "Event-driven Windows power management daemon mirroring Linux TLP.";

#[derive(Debug, Parser)]
#[command(
    name = "wtlp",
    version,
    about = "Lightweight event-driven TLP-style power manager for Windows 11"
)]
struct Cli {
    /// Path to config.toml (defaults to %ProgramData%\wtlp\config.toml).
    #[arg(long, global = true)]
    config: Option<PathBuf>,

    /// Path to snapshot directory (defaults to %ProgramData%\wtlp\snapshots).
    #[arg(long, global = true)]
    snapshots_dir: Option<PathBuf>,

    /// Simulate changes without writing to Windows power schemes or snapshots.
    #[arg(long, global = true)]
    dry_run: bool,

    /// Emit machine-readable JSON output.
    #[arg(long, global = true)]
    json: bool,

    /// Optional built-in preset override (battery-max, balanced-dev, quiet-docked, full-performance).
    #[arg(long, global = true)]
    preset: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Show concise service and power status.
    Status,
    /// Show detailed power state, active scheme, and managed GUID values.
    Stat,
    /// Auto-detect AC/battery state and apply the matching profile.
    Apply,
    /// Apply the AC profile.
    Ac,
    /// Apply the battery (BAT) profile.
    Bat,
    /// Apply the low-battery profile.
    LowBattery,
    /// Ask the running service to reload config.toml and re-apply.
    Reload,
    /// Restore the original Windows power scheme from snapshot and remove the managed plan.
    Revert,
    /// Register and start the wtlp Windows Service (requires Administrator).
    Install {
        /// Optional path to wtlp-service.exe (defaults to sibling of wtlp.exe).
        #[arg(long)]
        service_exe: Option<PathBuf>,
        /// Stable install directory (defaults to C:\Program Files\wtlp).
        #[arg(long)]
        install_dir: Option<PathBuf>,
        /// Skip adding install directory to machine PATH.
        #[arg(long)]
        no_path: bool,
    },
    /// View recent structured log entries from wtlp.log.
    Logs {
        /// Number of trailing entries to show.
        #[arg(long, default_value_t = 50)]
        tail: usize,
        /// Show only WARN and ERROR entries.
        #[arg(long)]
        errors: bool,
        /// Filter to entries since duration (e.g. 30m, 24h, 7d).
        #[arg(long)]
        since: Option<String>,
    },
    /// Summarize recorded battery/power history and audit mutations.
    Report {
        /// Time window to summarize (e.g. 24h, 7d).
        #[arg(long, default_value = "24h")]
        since: String,
    },
    /// Bundle logs, audit.jsonl, telemetry.jsonl, config, and powercfg output.
    ExportLogs {
        /// Output directory or .zip path.
        output: Option<PathBuf>,
    },
    /// List available built-in presets.
    Presets,
    /// Preview or apply a built-in preset (battery-max, balanced-dev, quiet-docked, full-performance).
    Preset { name: String },
    /// Stop, uninstall the wtlp Windows Service, and revert power settings (requires Administrator).
    Uninstall {
        /// Also delete C:\ProgramData\wtlp\logs\.
        #[arg(long)]
        purge_logs: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let config_path = cli.config.unwrap_or_else(default_config_path);
    let snapshots_dir = cli.snapshots_dir.unwrap_or_else(default_snapshots_dir);
    let store = SnapshotStore::new(snapshots_dir);

    match cli.command {
        Commands::Status => cmd_status(&store, cli.json).await?,
        Commands::Stat => cmd_stat(&store, cli.json).await?,
        Commands::Apply => {
            cmd_apply(
                &config_path,
                &store,
                None,
                cli.preset.as_deref(),
                cli.dry_run,
                cli.json,
            )
            .await?
        }
        Commands::Ac => {
            cmd_apply(
                &config_path,
                &store,
                Some(ProfileKind::Ac),
                cli.preset.as_deref(),
                cli.dry_run,
                cli.json,
            )
            .await?
        }
        Commands::Bat => {
            cmd_apply(
                &config_path,
                &store,
                Some(ProfileKind::Bat),
                cli.preset.as_deref(),
                cli.dry_run,
                cli.json,
            )
            .await?
        }
        Commands::LowBattery => {
            cmd_apply(
                &config_path,
                &store,
                Some(ProfileKind::LowBattery),
                cli.preset.as_deref(),
                cli.dry_run,
                cli.json,
            )
            .await?
        }
        Commands::Reload => cmd_reload(cli.dry_run, cli.json).await?,
        Commands::Revert => cmd_revert(&store, cli.dry_run, cli.json).await?,
        Commands::Install {
            service_exe,
            install_dir,
            no_path,
        } => cmd_install(service_exe, install_dir, no_path, cli.dry_run)?,
        Commands::Logs {
            tail,
            errors,
            since,
        } => logs_cmd::cmd_logs(&default_logs_dir(), tail, errors, since.as_deref())?,
        Commands::Report { since } => logs_cmd::cmd_report(&default_logs_dir(), &since, cli.json)?,
        Commands::ExportLogs { output } => logs_cmd::cmd_export_logs(&default_logs_dir(), output)?,
        Commands::Presets => {
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&PRESET_NAMES)?);
            } else {
                println!("Available built-in presets:");
                for p in PRESET_NAMES {
                    println!("  - {p}");
                }
            }
        }
        Commands::Preset { name } => {
            cmd_apply(
                &config_path,
                &store,
                None,
                Some(name.as_str()),
                cli.dry_run,
                cli.json,
            )
            .await?
        }
        Commands::Uninstall { purge_logs } => cmd_uninstall(&store, purge_logs, cli.dry_run)?,
    }

    Ok(())
}

async fn send_ipc(req: &IpcRequest) -> Result<IpcResponse> {
    let client = ClientOptions::new()
        .open(PIPE_NAME)
        .with_context(|| format!("could not connect to wtlp service at {PIPE_NAME}"))?;
    let (reader, mut writer) = tokio::io::split(client);
    let mut bytes = serde_json::to_vec(req)?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await?;

    let mut lines = BufReader::new(reader).lines();
    let line = lines
        .next_line()
        .await?
        .context("wtlp service closed IPC pipe without responding")?;
    let resp: IpcResponse = serde_json::from_str(&line)?;
    Ok(resp)
}

async fn cmd_status(store: &SnapshotStore, json: bool) -> Result<()> {
    if let Ok(IpcResponse::Ok { data: Some(val), .. }) = send_ipc(&IpcRequest::Status).await {
        if json {
            println!("{}", serde_json::to_string_pretty(&val)?);
            return Ok(());
        }
        let st: IpcServiceStatus = serde_json::from_value(val)?;
        println!("wtlp service      : running (v{})", st.version);
        println!(
            "active profile    : {}{}",
            st.active_profile,
            if st.manual_override {
                " (manual override)"
            } else {
                ""
            }
        );
        println!(
            "power source      : {}",
            match st.power_status.on_ac {
                Some(true) => "AC",
                Some(false) => "Battery",
                None => "Unknown",
            }
        );
        if let Some(pct) = st.power_status.battery_percent {
            println!(
                "battery           : {pct}%{}",
                if st.power_status.charging {
                    " (charging)"
                } else {
                    ""
                }
            );
        }
        println!("active scheme     : {}", st.active_scheme_guid);
        if let Some(orig) = st.original_scheme_guid {
            println!("original snapshot : {orig}");
        }
        println!("last reason       : {}", st.last_switch_reason);
        return Ok(());
    }

    // Fallback when service is not running.
    let pstatus = get_power_status()?;
    let active_guid = guids::guid_to_string(&get_active_scheme()?);
    let snap = store.load()?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "service_running": false,
                "power_status": pstatus,
                "active_scheme_guid": active_guid,
                "snapshot_present": snap.is_some(),
                "original_scheme_guid": snap.map(|s| s.original_scheme_guid),
            }))?
        );
        return Ok(());
    }
    println!("wtlp service      : stopped");
    println!(
        "power source      : {}",
        match pstatus.on_ac {
            Some(true) => "AC",
            Some(false) => "Battery",
            None => "Unknown",
        }
    );
    if let Some(pct) = pstatus.battery_percent {
        println!(
            "battery           : {pct}%{}",
            if pstatus.charging { " (charging)" } else { "" }
        );
    }
    println!("active scheme     : {active_guid}");
    if let Some(s) = snap {
        println!("original snapshot : {}", s.original_scheme_guid);
    } else {
        println!("original snapshot : none");
    }
    Ok(())
}

async fn cmd_stat(store: &SnapshotStore, json: bool) -> Result<()> {
    let pstatus = get_power_status()?;
    let telemetry = read_battery_telemetry();
    let oem = detect_oem();
    let active_guid = get_active_scheme()?;
    let active_guid_str = guids::guid_to_string(&active_guid);
    let records = read_scheme_snapshot(&SystemPowerBackend, &active_guid)?;
    let snap = store.load()?;

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "power_status": pstatus,
                "battery_telemetry": telemetry,
                "oem": oem,
                "active_scheme_guid": active_guid_str,
                "original_scheme_guid": snap.map(|s| s.original_scheme_guid),
                "settings": records,
            }))?
        );
        return Ok(());
    }

    println!("--- wtlp-stat ---");
    println!(
        "Power Source  : {}",
        match pstatus.on_ac {
            Some(true) => "AC",
            Some(false) => "Battery (DC)",
            None => "Unknown",
        }
    );
    if let Some(pct) = pstatus.battery_percent {
        println!(
            "Battery Level : {pct}%{} {}",
            if pstatus.charging { " (charging)" } else { "" },
            if pstatus.battery_saver {
                "[Battery Saver ON]"
            } else {
                ""
            }
        );
    }
    if telemetry.present {
        if let Some(rate) = telemetry.rate_mw {
            let label = if telemetry.discharging {
                "discharging"
            } else if telemetry.charging {
                "charging"
            } else {
                "idle"
            };
            println!("Power Rate    : {} mW ({label})", rate.abs());
        }
        if let (Some(full), Some(design)) =
            (telemetry.full_charge_mwh, telemetry.design_capacity_mwh)
        {
            let wear = telemetry
                .wear_percent
                .map(|w| format!("{w:.1}%"))
                .unwrap_or_else(|| "n/a".to_string());
            let src = telemetry.source.as_deref().unwrap_or("unknown");
            println!("Battery Cap   : {full} mWh / {design} mWh design (wear: {wear}, src: {src})");
        } else if let Some(full) = telemetry.full_charge_mwh {
            println!("Battery Cap   : {full} mWh full charge");
        }
    }
    println!(
        "Hardware/OEM  : {:?} {} (charge-threshold adapter: {})",
        oem.vendor,
        oem.model.as_deref().unwrap_or(""),
        if oem.adapter_available {
            "available"
        } else {
            "none"
        }
    );
    println!("Active Scheme : {active_guid_str}");
    if let Some(s) = snap {
        println!("Saved Backup  : {}", s.original_scheme_guid);
    }
    println!();
    println!("{:<32} {:>8} {:>8}  GUID", "Setting", "AC", "DC");
    println!("{}", "-".repeat(90));
    for r in records {
        let ac = r.ac_value.map_or("-".to_string(), |v| v.to_string());
        let dc = r.dc_value.map_or("-".to_string(), |v| v.to_string());
        println!("{:<32} {:>8} {:>8}  {}", r.label, ac, dc, r.setting_guid);
    }
    Ok(())
}

async fn cmd_apply(
    config_path: &Path,
    store: &SnapshotStore,
    explicit_profile: Option<ProfileKind>,
    preset: Option<&str>,
    dry_run: bool,
    json: bool,
) -> Result<()> {
    let cfg = match preset {
        Some(name) => load_preset(name)?,
        None => Config::load_or_default(config_path)?,
    };
    let profile = match explicit_profile {
        Some(p) => p,
        None => {
            let pstatus = get_power_status()?;
            cfg.select_profile(pstatus.on_ac.unwrap_or(true), pstatus.battery_percent)
        }
    };

    // If not dry-run and the service is running, ask it via IPC for explicit profile switches.
    if !dry_run {
        if let Some(p) = explicit_profile {
            if let Ok(resp) = send_ipc(&IpcRequest::SetProfile { profile: p }).await {
                if json {
                    println!("{}", serde_json::to_string_pretty(&resp)?);
                } else {
                    match resp {
                        IpcResponse::Ok { message, .. } => println!("[ipc] {message}"),
                        IpcResponse::Error { message } => bail!("service error: {message}"),
                    }
                }
                return Ok(());
            }
        }
    }

    let report = apply_profile(&SystemPowerBackend, store, &cfg, profile, dry_run)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    println!(
        "{} profile `{}` -> scheme {} (original: {})",
        if report.dry_run {
            "[dry-run] Would apply"
        } else {
            "Applied"
        },
        report.profile,
        report.target_scheme_guid,
        report.original_scheme_guid
    );
    if report.created_managed_scheme {
        println!(
            "  {}",
            if report.dry_run {
                "Would duplicate base plan into dedicated managed plan."
            } else {
                "Created dedicated managed power plan and saved original snapshot."
            }
        );
    }
    for c in report.changes {
        let prev = c.previous_value.map_or("-".to_string(), |v| v.to_string());
        println!(
            "  [{:>2}] {:<32}: {} -> {}",
            c.rail, c.label, prev, c.new_value
        );
    }
    Ok(())
}

async fn cmd_reload(dry_run: bool, json: bool) -> Result<()> {
    if dry_run {
        println!("[dry-run] Would send reload command to {PIPE_NAME}");
        return Ok(());
    }
    let resp = send_ipc(&IpcRequest::Reload).await?;
    if json {
        println!("{}", serde_json::to_string_pretty(&resp)?);
        return Ok(());
    }
    match resp {
        IpcResponse::Ok { message, .. } => println!("{message}"),
        IpcResponse::Error { message } => bail!("service error: {message}"),
    }
    Ok(())
}

async fn cmd_revert(store: &SnapshotStore, dry_run: bool, json: bool) -> Result<()> {
    if !dry_run {
        if let Ok(resp) = send_ipc(&IpcRequest::Revert).await {
            if json {
                println!("{}", serde_json::to_string_pretty(&resp)?);
                return Ok(());
            }
            match resp {
                IpcResponse::Ok { message, .. } => {
                    println!("[ipc] {message}");
                    return Ok(());
                }
                IpcResponse::Error { message } => bail!("service error: {message}"),
            }
        }
    }

    match revert_to_snapshot(&SystemPowerBackend, store, dry_run)? {
        Some(snap) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "dry_run": dry_run,
                        "reverted": true,
                        "original_scheme_guid": snap.original_scheme_guid,
                        "managed_scheme_guid": snap.managed_scheme_guid,
                    }))?
                );
            } else {
                println!(
                    "{} original scheme {}",
                    if dry_run {
                        "[dry-run] Would revert to"
                    } else {
                        "Reverted to"
                    },
                    snap.original_scheme_guid
                );
            }
        }
        None => {
            if json {
                println!(r#"{{"reverted":false,"message":"no snapshot found"}}"#);
            } else {
                println!("No active snapshot found; nothing to revert.");
            }
        }
    }
    Ok(())
}

fn cmd_install(
    service_exe: Option<PathBuf>,
    install_dir: Option<PathBuf>,
    no_path: bool,
    dry_run: bool,
) -> Result<()> {
    let current_exe = std::env::current_exe()?;
    let src_service = match service_exe {
        Some(p) => p,
        None => current_exe
            .parent()
            .context("cannot resolve exe parent dir")?
            .join("wtlp-service.exe"),
    };

    let dest_dir = install_dir.unwrap_or_else(|| PathBuf::from(DEFAULT_INSTALL_DIR));
    let dest_cli = dest_dir.join("wtlp.exe");
    let dest_service = dest_dir.join("wtlp-service.exe");

    if dry_run {
        println!(
            "[dry-run] Would copy binaries to `{}` and register auto-start service `{SERVICE_NAME}` with 5s/15s/60s restart recovery",
            dest_dir.display()
        );
        return Ok(());
    }

    if !src_service.exists() {
        bail!(
            "service binary not found at `{}` (build workspace or pass --service-exe)",
            src_service.display()
        );
    }

    // Stop/remove any previous installation cleanly so upgrades replace locked binaries.
    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )?;
    if let Ok(old_svc) = manager.open_service(
        SERVICE_NAME,
        ServiceAccess::STOP | ServiceAccess::DELETE | ServiceAccess::QUERY_STATUS,
    ) {
        let _ = old_svc.stop();
        let _ = old_svc.delete();
        drop(old_svc);
        std::thread::sleep(Duration::from_millis(1200));
    }

    fs::create_dir_all(&dest_dir)?;
    if current_exe != dest_cli {
        fs::copy(&current_exe, &dest_cli).with_context(|| {
            format!(
                "failed to copy `{}` to `{}`",
                current_exe.display(),
                dest_cli.display()
            )
        })?;
    }
    if src_service != dest_service {
        fs::copy(&src_service, &dest_service).with_context(|| {
            format!(
                "failed to copy `{}` to `{}`",
                src_service.display(),
                dest_service.display()
            )
        })?;
    }

    if !no_path {
        let ps = format!(
            "$d = '{}'; $p = [Environment]::GetEnvironmentVariable('Path', 'Machine'); if ($p -notlike \"*$d*\") {{ [Environment]::SetEnvironmentVariable('Path', \"$p;$d\", 'Machine') }}",
            dest_dir.display()
        );
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .status();
    }

    let service_info = ServiceInfo {
        name: OsString::from(SERVICE_NAME),
        display_name: OsString::from(SERVICE_DISPLAY_NAME),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: dest_service.clone(),
        launch_arguments: vec![],
        dependencies: vec![],
        account_name: None, // LocalSystem
        account_password: None,
    };

    let service = manager.create_service(
        &service_info,
        ServiceAccess::CHANGE_CONFIG | ServiceAccess::START,
    )?;
    service.set_description(SERVICE_DESCRIPTION)?;
    service.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(86_400)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(5),
            },
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(15),
            },
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(60),
            },
        ]),
    })?;
    service.start(&[] as &[&str])?;

    println!(
        "Installed and started Windows service `{SERVICE_NAME}` ({})",
        dest_service.display()
    );
    println!("  Start type : AutoStart (runs at boot before login)");
    println!("  Recovery   : restart after 5s, 15s, 60s (reset after 24h)");
    if !no_path {
        println!("  PATH       : added {}", dest_dir.display());
    }
    Ok(())
}

fn cmd_uninstall(store: &SnapshotStore, purge_logs: bool, dry_run: bool) -> Result<()> {
    if dry_run {
        println!(
            "[dry-run] Would stop & delete service `{SERVICE_NAME}`, revert power snapshot, and {}",
            if purge_logs {
                "purge logs"
            } else {
                "preserve logs"
            }
        );
        return Ok(());
    }

    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    match manager.open_service(
        SERVICE_NAME,
        ServiceAccess::STOP | ServiceAccess::DELETE | ServiceAccess::QUERY_STATUS,
    ) {
        Ok(service) => {
            let _ = service.stop();
            service.delete()?;
            println!("Stopped and deleted Windows service `{SERVICE_NAME}`.");
        }
        Err(e) => {
            println!("Service `{SERVICE_NAME}` not opened ({e}); continuing with revert.");
        }
    }

    match revert_to_snapshot(&SystemPowerBackend, store, false)? {
        Some(snap) => println!("Reverted to original scheme {}.", snap.original_scheme_guid),
        None => println!("No active snapshot to revert."),
    }

    let logs_dir = default_logs_dir();
    if purge_logs {
        if logs_dir.exists() {
            fs::remove_dir_all(&logs_dir)?;
            println!("Purged logs directory `{}`.", logs_dir.display());
        }
    } else {
        println!("Preserved logs directory `{}`.", logs_dir.display());
    }
    Ok(())
}
