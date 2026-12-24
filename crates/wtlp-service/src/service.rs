use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::Result;
use tokio::sync::{mpsc, Notify};
use windows_service::service::{
    LidSwitchStateChange, PowerBroadcastSetting, PowerEventParam, PowerSource, ServiceControl,
    ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{
    self, ServiceControlHandlerResult, ServiceStatusHandle,
};
use windows_service::{define_windows_service, service_dispatcher};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Power::{
    RegisterPowerSettingNotification, UnregisterPowerSettingNotification, HPOWERNOTIFY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_SERVICE_HANDLE;
use wtlp_core::guids;
use wtlp_core::ipc::{IpcRequest, IpcResponse, ServiceStatus as IpcServiceStatus};
use wtlp_core::{
    append_jsonl, apply_profile, current_process_ws_mb, detect_competing_software, detect_oem,
    get_active_scheme, get_power_status, load_preset, neutralize_power_overlay,
    prune_jsonl_older_than, read_battery_telemetry, read_scheme_snapshot, revert_to_snapshot,
    ApplyReport, AuditEntry, CompetingSoftware, Config, ConflictsReport, DriftEvent,
    EcoQosTracker, ProfileKind, SnapshotStore, SystemPowerBackend, TelemetryEntry,
};

use crate::foreground::ForegroundWatcher;
use crate::ipc_server;
use crate::watchdog::{CrashWatchdog, FlickerGuard};

pub const SERVICE_NAME: &str = "wtlp";

static INIT_PATHS: OnceLock<(PathBuf, PathBuf, PathBuf)> = OnceLock::new();

#[derive(Debug, Clone)]
pub enum PowerSignal {
    AcDcChanged(bool),
    BatteryPercent(u8),
    LidChanged(bool),
    Stop,
}

struct EngineState {
    config: Config,
    active_profile: ProfileKind,
    manual_override: bool,
    auto_switch_enabled: bool,
    exclusive_mode: bool,
    paused: bool,
    boost_override_active: bool,
    lid_open: Option<bool>,
    last_battery_percent: Option<u8>,
    last_on_ac: Option<bool>,
    last_switch_reason: String,
    ecoqos_tracker: EcoQosTracker,
    competing_software: Vec<CompetingSoftware>,
    recent_drift: VecDeque<DriftEvent>,
}

pub struct ServiceEngine {
    config_path: PathBuf,
    logs_dir: PathBuf,
    store: SnapshotStore,
    state: Mutex<EngineState>,
}

impl ServiceEngine {
    pub fn new(config_path: PathBuf, snapshots_dir: PathBuf, logs_dir: PathBuf) -> Result<Self> {
        let config = Config::load_or_default(&config_path)?;
        let pstatus = get_power_status().ok();
        let on_ac = pstatus.and_then(|p| p.on_ac);
        let pct = pstatus.and_then(|p| p.battery_percent);
        let initial_profile = config.select_profile(on_ac.unwrap_or(true), pct);

        if config.general.log_retention_days > 0 {
            let _ = prune_jsonl_older_than(
                &logs_dir,
                "telemetry.jsonl",
                config.general.log_retention_days,
            );
            let _ = prune_jsonl_older_than(
                &logs_dir,
                "audit.jsonl",
                config.general.log_retention_days,
            );
        }

        let oem = detect_oem();
        let competing_software = detect_competing_software();
        let exclusive_mode = config.general.exclusive_mode;
        if !competing_software.is_empty() {
            tracing::warn!(
                count = competing_software.len(),
                "detected competing OEM power manager services"
            );
        }
        tracing::info!(
            version = env!("CARGO_PKG_VERSION"),
            os = "Windows",
            vendor = ?oem.vendor,
            model = oem.model.as_deref().unwrap_or("unknown"),
            on_ac = ?on_ac,
            battery_pct = ?pct,
            initial_profile = %initial_profile,
            exclusive_mode,
            "wtlp service engine initialized"
        );

        Ok(Self {
            config_path,
            logs_dir,
            store: SnapshotStore::new(snapshots_dir),
            state: Mutex::new(EngineState {
                config,
                active_profile: initial_profile,
                manual_override: false,
                auto_switch_enabled: true,
                exclusive_mode,
                paused: false,
                boost_override_active: false,
                lid_open: None,
                last_battery_percent: pct,
                last_on_ac: on_ac,
                last_switch_reason: "startup".to_string(),
                ecoqos_tracker: EcoQosTracker::default(),
                competing_software,
                recent_drift: VecDeque::with_capacity(50),
            }),
        })
    }

    pub fn telemetry_interval(&self) -> Option<Duration> {
        let secs = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .config
            .general
            .telemetry_interval_secs;
        if secs == 0 {
            None
        } else {
            Some(Duration::from_secs(secs))
        }
    }

    fn record_audit(&self, report: &ApplyReport, trigger: &str) {
        let now = chrono::Utc::now();
        for c in &report.changes {
            if c.previous_value == Some(c.new_value) {
                continue;
            }
            let entry = AuditEntry {
                timestamp: now,
                profile: report.profile.as_str().to_string(),
                subgroup_guid: c.subgroup_guid.clone(),
                setting_guid: c.setting_guid.clone(),
                ac_or_dc: c.rail.clone(),
                old_value: c.previous_value,
                new_value: c.new_value,
                source_trigger: trigger.to_string(),
            };
            if let Err(e) = append_jsonl(&self.logs_dir, "audit.jsonl", &entry) {
                tracing::warn!(error = %e, "failed to write audit.jsonl entry");
            }
        }
    }

    pub fn record_telemetry_sample(&self) {
        let active_profile = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active_profile
            .as_str()
            .to_string();
        let pstatus = get_power_status().ok();
        let tel = read_battery_telemetry();
        let power_source = match pstatus.and_then(|p| p.on_ac) {
            Some(true) => "AC",
            Some(false) => "Battery",
            None => "Unknown",
        }
        .to_string();
        let entry = TelemetryEntry {
            timestamp: chrono::Utc::now(),
            power_source,
            battery_pct: pstatus.and_then(|p| p.battery_percent),
            rate_mw: tel.rate_mw,
            full_charge_mwh: tel.full_charge_mwh,
            design_capacity_mwh: tel.design_capacity_mwh,
            active_profile,
            service_ws_mb: current_process_ws_mb(),
        };
        if let Err(e) = append_jsonl(&self.logs_dir, "telemetry.jsonl", &entry) {
            tracing::warn!(error = %e, "failed to write telemetry.jsonl entry");
        }
    }

    pub fn debounce_duration(&self) -> Duration {
        let ms = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .config
            .general
            .effective_debounce_ms();
        Duration::from_millis(ms)
    }

    pub fn boost_cooldown(&self) -> Duration {
        let secs = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .config
            .overrides
            .cooldown_secs
            .unwrap_or(10);
        Duration::from_secs(secs)
    }

    pub fn is_boost_app(&self, exe_name: &str) -> bool {
        let lower = exe_name.to_ascii_lowercase();
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.config
            .overrides
            .boost_apps
            .iter()
            .any(|a| a.to_ascii_lowercase() == lower)
    }

    pub fn set_boost_override(&self, active: bool, exe_name: &str) {
        let (cfg, profile) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if !st.auto_switch_enabled || st.manual_override || st.boost_override_active == active {
                return;
            }
            st.boost_override_active = active;
            let target = if active {
                st.last_switch_reason = format!("boost_app:{exe_name}");
                ProfileKind::Ac
            } else {
                st.last_switch_reason = "boost_cooldown_expired".to_string();
                st.config
                    .select_profile(st.last_on_ac.unwrap_or(true), st.last_battery_percent)
            };
            (st.config.clone(), target)
        };
        if let Ok(report) = apply_profile(&SystemPowerBackend, &self.store, &cfg, profile, false) {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.active_profile = report.profile;
            tracing::info!(profile = %report.profile, boost_active = active, app = exe_name, "foreground boost override updated");
        }
    }

    pub fn sync_ecoqos(&self, profile: ProfileKind) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if profile.is_dc() {
            let eco_cfg = st.config.ecoqos.clone();
            let count = st.ecoqos_tracker.apply(&eco_cfg);
            if count > 0 {
                tracing::info!(count, "applied EcoQoS throttling on battery");
            }
        } else {
            let count = st.ecoqos_tracker.restore_all();
            if count > 0 {
                tracing::info!(count, "cleared EcoQoS throttling on AC");
            }
        }
    }

    pub fn check_and_reassert_exclusive(&self) {
        let (exclusive, paused, cfg, profile) = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            (
                st.exclusive_mode,
                st.paused,
                st.config.clone(),
                st.active_profile,
            )
        };
        if !exclusive || paused {
            return;
        }
        let Ok(Some(snap)) = self.store.load() else {
            return;
        };
        let Some(managed_str) = snap.managed_scheme_guid else {
            return;
        };
        let Ok(active_guid) = get_active_scheme() else {
            return;
        };
        let active_str = guids::guid_to_string(&active_guid);
        if !active_str.eq_ignore_ascii_case(&managed_str) {
            let details = format!(
                "active scheme drifted to {active_str} (expected wtlp Managed {managed_str})"
            );
            tracing::warn!(%details, "exclusive control drift detected; re-asserting profile");
            let reasserted =
                apply_profile(&SystemPowerBackend, &self.store, &cfg, profile, false).is_ok();
            let _ = neutralize_power_overlay();
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.recent_drift.len() >= 50 {
                st.recent_drift.pop_front();
            }
            st.recent_drift.push_back(DriftEvent {
                timestamp: chrono::Utc::now(),
                kind: "scheme_override".to_string(),
                details,
                reasserted,
            });
        }
    }

    pub fn apply_initial(&self) {
        let (cfg, profile, exclusive) = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            (st.config.clone(), st.active_profile, st.exclusive_mode)
        };
        if exclusive {
            if let Err(e) = neutralize_power_overlay() {
                tracing::debug!(error = %e, "PowerSetActiveOverlayScheme returned non-zero");
            }
        }
        match apply_profile(&SystemPowerBackend, &self.store, &cfg, profile, false) {
            Ok(report) => {
                self.record_audit(&report, "startup");
                self.sync_ecoqos(report.profile);
                self.record_telemetry_sample();
                tracing::info!(
                    profile = %report.profile,
                    target = %report.target_scheme_guid,
                    changes = report.changes.len(),
                    "applied initial power profile"
                );
            }
            Err(e) => {
                tracing::error!(error = %e, profile = %profile, "failed to apply initial profile");
            }
        }
    }

    pub fn apply_for_signal(&self, reason: &str) {
        let (cfg, target_profile) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.paused || !st.auto_switch_enabled || st.manual_override {
                tracing::debug!(reason, "ignoring auto switch (paused, disabled, or manual override)");
                return;
            }
            if st.boost_override_active {
                tracing::debug!(reason, "ignoring auto switch while foreground boost is active");
                return;
            }
            let on_ac = st.last_on_ac.unwrap_or(true);
            let pct = st.last_battery_percent;
            let next = st.config.select_profile(on_ac, pct);
            if next == st.active_profile {
                return;
            }
            st.last_switch_reason = reason.to_string();
            (st.config.clone(), next)
        };

        match apply_profile(&SystemPowerBackend, &self.store, &cfg, target_profile, false) {
            Ok(report) => {
                {
                    let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    st.active_profile = report.profile;
                }
                self.record_audit(&report, reason);
                self.sync_ecoqos(report.profile);
                tracing::info!(
                    profile = %report.profile,
                    reason,
                    changes = report.changes.len(),
                    "switched power profile"
                );
            }
            Err(e) => {
                tracing::error!(error = %e, profile = %target_profile, reason, "profile switch failed");
            }
        }
    }

    pub fn record_signal(&self, sig: &PowerSignal) -> Option<&'static str> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match *sig {
            PowerSignal::AcDcChanged(on_ac) => {
                st.last_on_ac = Some(on_ac);
                // Clear manual override on physical AC/battery transition.
                st.manual_override = false;
                Some(if on_ac { "ac_plugged_in" } else { "battery_unplugged" })
            }
            PowerSignal::BatteryPercent(pct) => {
                st.last_battery_percent = Some(pct);
                Some("battery_percent_change")
            }
            PowerSignal::LidChanged(open) => {
                st.lid_open = Some(open);
                tracing::info!(lid_open = open, "lid state changed");
                None
            }
            PowerSignal::Stop => None,
        }
    }

    pub fn handle_request(&self, req: IpcRequest) -> IpcResponse {
        match req {
            IpcRequest::Status => {
                let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let pstatus = match get_power_status() {
                    Ok(p) => p,
                    Err(e) => return IpcResponse::err(e.to_string()),
                };
                let active_scheme_guid = get_active_scheme()
                    .map(|g| guids::guid_to_string(&g))
                    .unwrap_or_else(|_| "unknown".to_string());
                let original_scheme_guid = self
                    .store
                    .load()
                    .ok()
                    .flatten()
                    .map(|s| s.original_scheme_guid);

                let status = IpcServiceStatus {
                    version: env!("CARGO_PKG_VERSION").to_string(),
                    active_profile: st.active_profile,
                    manual_override: st.manual_override,
                    auto_switch_enabled: st.auto_switch_enabled,
                    exclusive_mode: st.exclusive_mode,
                    paused: st.paused,
                    power_status: pstatus,
                    active_scheme_guid,
                    original_scheme_guid,
                    lid_open: st.lid_open,
                    last_switch_reason: st.last_switch_reason.clone(),
                };
                IpcResponse::ok_data("ok", &status)
            }
            IpcRequest::Stat => {
                let pstatus = match get_power_status() {
                    Ok(p) => p,
                    Err(e) => return IpcResponse::err(e.to_string()),
                };
                let tel = read_battery_telemetry();
                let oem = detect_oem();
                let active_guid = get_active_scheme().ok();
                let active_scheme_guid = active_guid
                    .map(|g| guids::guid_to_string(&g))
                    .unwrap_or_else(|| "unknown".to_string());
                let settings = active_guid
                    .and_then(|g| read_scheme_snapshot(&SystemPowerBackend, &g).ok())
                    .unwrap_or_default();
                let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let payload = serde_json::json!({
                    "active_profile": st.active_profile,
                    "exclusive_mode": st.exclusive_mode,
                    "paused": st.paused,
                    "power_status": pstatus,
                    "battery_telemetry": tel,
                    "oem": oem,
                    "active_scheme_guid": active_scheme_guid,
                    "settings": settings,
                });
                IpcResponse::ok_data("ok", &payload)
            }
            IpcRequest::GetConfig => {
                let cfg = self
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .config
                    .clone();
                IpcResponse::ok_data("ok", &cfg)
            }
            IpcRequest::SaveConfig { config } => {
                if let Err(e) = config.validate() {
                    return IpcResponse::err(e.to_string());
                }
                let serialized = match toml::to_string_pretty(&*config) {
                    Ok(s) => s,
                    Err(e) => return IpcResponse::err(e.to_string()),
                };
                if let Some(parent) = self.config_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if self.config_path.exists() {
                    let _ = fs::copy(&self.config_path, self.config_path.with_extension("toml.bak"));
                }
                let tmp = self.config_path.with_extension("toml.tmp");
                if let Err(e) = fs::write(&tmp, serialized.as_bytes()) {
                    return IpcResponse::err(format!("failed to write temp config: {e}"));
                }
                let _ = fs::remove_file(&self.config_path);
                if let Err(e) = fs::rename(&tmp, &self.config_path) {
                    return IpcResponse::err(format!("failed to commit config: {e}"));
                }
                let profile = {
                    let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    st.exclusive_mode = config.general.exclusive_mode;
                    let p = config.select_profile(
                        st.last_on_ac.unwrap_or(true),
                        st.last_battery_percent,
                    );
                    st.config = (*config).clone();
                    st.active_profile = p;
                    st.manual_override = false;
                    st.last_switch_reason = "ipc_save_config".to_string();
                    p
                };
                match apply_profile(&SystemPowerBackend, &self.store, &config, profile, false) {
                    Ok(report) => {
                        self.record_audit(&report, "ipc_save_config");
                        IpcResponse::ok_data("saved config and applied", &report)
                    }
                    Err(e) => IpcResponse::err(e.to_string()),
                }
            }
            IpcRequest::SetPreset { name } => match load_preset(&name) {
                Ok(preset_cfg) => {
                    let profile = {
                        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                        let p = preset_cfg.select_profile(
                            st.last_on_ac.unwrap_or(true),
                            st.last_battery_percent,
                        );
                        st.config = preset_cfg.clone();
                        st.active_profile = p;
                        st.manual_override = false;
                        st.last_switch_reason = format!("ipc_preset:{name}");
                        p
                    };
                    match apply_profile(
                        &SystemPowerBackend,
                        &self.store,
                        &preset_cfg,
                        profile,
                        false,
                    ) {
                        Ok(report) => {
                            self.record_audit(&report, &format!("preset:{name}"));
                            IpcResponse::ok_data(format!("applied preset `{name}`"), &report)
                        }
                        Err(e) => IpcResponse::err(e.to_string()),
                    }
                }
                Err(e) => IpcResponse::err(e.to_string()),
            },
            IpcRequest::SetExclusiveMode { enabled } => {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                st.exclusive_mode = enabled;
                st.config.general.exclusive_mode = enabled;
                if enabled && !st.paused {
                    let _ = neutralize_power_overlay();
                }
                IpcResponse::ok(format!(
                    "exclusive control {}",
                    if enabled { "enabled" } else { "disabled" }
                ))
            }
            IpcRequest::SetPaused { paused } => {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                st.paused = paused;
                st.last_switch_reason = if paused {
                    "ipc_paused:on".to_string()
                } else {
                    "ipc_paused:off".to_string()
                };
                IpcResponse::ok(if paused {
                    "wtlp enforcement paused (Windows controls power scheme)"
                } else {
                    "wtlp enforcement resumed"
                })
            }
            IpcRequest::GetConflicts => {
                let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let report = ConflictsReport {
                    competing_software: st.competing_software.clone(),
                    recent_drift: st.recent_drift.iter().cloned().collect(),
                };
                IpcResponse::ok_data("ok", &report)
            }
            IpcRequest::GetLogs { tail, errors_only } => {
                let path = self.logs_dir.join("wtlp.log");
                let mut lines_out = Vec::new();
                if let Ok(f) = File::open(&path) {
                    for l in BufReader::new(f).lines().map_while(std::result::Result::ok) {
                        if errors_only && !l.contains(" ERROR ") && !l.contains(" WARN ") {
                            continue;
                        }
                        lines_out.push(l);
                    }
                }
                let start = lines_out.len().saturating_sub(tail);
                IpcResponse::ok_data("ok", &lines_out[start..].to_vec())
            }
            IpcRequest::GetReport { since } => {
                let mut samples = Vec::new();
                let path = self.logs_dir.join("telemetry.jsonl");
                if let Ok(f) = File::open(&path) {
                    for l in BufReader::new(f).lines().map_while(std::result::Result::ok) {
                        if let Ok(entry) = serde_json::from_str::<TelemetryEntry>(&l) {
                            samples.push(entry);
                        }
                    }
                }
                let start = samples.len().saturating_sub(120);
                let payload = serde_json::json!({
                    "since": since,
                    "sample_count": samples.len(),
                    "samples": &samples[start..],
                });
                IpcResponse::ok_data("ok", &payload)
            }
            IpcRequest::ExportLogs { output } => {
                let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S");
                let dest = output
                    .map(PathBuf::from)
                    .unwrap_or_else(|| self.logs_dir.join(format!("wtlp-diag-{ts}")));
                let _ = fs::create_dir_all(&dest);
                if let Ok(entries) = fs::read_dir(&self.logs_dir) {
                    for entry in entries.flatten() {
                        if entry.path().is_file() {
                            let _ = fs::copy(entry.path(), dest.join(entry.file_name()));
                        }
                    }
                }
                if self.config_path.exists() {
                    let _ = fs::copy(&self.config_path, dest.join("config.toml"));
                }
                if let Ok(out) = Command::new("powercfg").args(["/getactivescheme"]).output() {
                    if let Ok(mut f) = File::create(dest.join("powercfg-active.txt")) {
                        let _ = f.write_all(&out.stdout);
                    }
                }
                IpcResponse::ok_data(
                    format!("exported logs to {}", dest.display()),
                    &serde_json::json!({ "path": dest.display().to_string() }),
                )
            }
            IpcRequest::SetAutoSwitch { enabled } => {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                st.auto_switch_enabled = enabled;
                if enabled {
                    st.manual_override = false;
                }
                st.last_switch_reason = if enabled {
                    "ipc_auto_switch:on".to_string()
                } else {
                    "ipc_auto_switch:off".to_string()
                };
                IpcResponse::ok(format!(
                    "auto-switching {}",
                    if enabled { "enabled" } else { "paused" }
                ))
            }
            IpcRequest::SetProfile { profile } => {
                let cfg = self
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .config
                    .clone();
                match apply_profile(&SystemPowerBackend, &self.store, &cfg, profile, false) {
                    Ok(report) => {
                        self.record_audit(&report, "ipc_set_profile");
                        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                        st.active_profile = profile;
                        st.manual_override = true;
                        st.last_switch_reason = format!("ipc_set_profile:{profile}");
                        IpcResponse::ok_data(format!("applied profile `{profile}`"), &report)
                    }
                    Err(e) => IpcResponse::err(e.to_string()),
                }
            }
            IpcRequest::Reload => match Config::load_from_path(&self.config_path) {
                Ok(new_cfg) => {
                    let profile = {
                        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                        let p = new_cfg.select_profile(
                            st.last_on_ac.unwrap_or(true),
                            st.last_battery_percent,
                        );
                        st.config = new_cfg.clone();
                        st.manual_override = false;
                        st.active_profile = p;
                        st.last_switch_reason = "ipc_reload".to_string();
                        p
                    };
                    match apply_profile(&SystemPowerBackend, &self.store, &new_cfg, profile, false)
                    {
                        Ok(report) => IpcResponse::ok_data("reloaded config and applied", &report),
                        Err(e) => IpcResponse::err(e.to_string()),
                    }
                }
                Err(e) => IpcResponse::err(e.to_string()),
            },
            IpcRequest::Revert => {
                {
                    let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    st.ecoqos_tracker.restore_all();
                }
                match revert_to_snapshot(&SystemPowerBackend, &self.store, false) {
                    Ok(Some(snap)) => IpcResponse::ok(format!(
                        "reverted to original scheme {}",
                        snap.original_scheme_guid
                    )),
                    Ok(None) => IpcResponse::ok("no active snapshot to revert"),
                    Err(e) => IpcResponse::err(e.to_string()),
                }
            }
        }
    }
}

struct NotificationHandles(Vec<HPOWERNOTIFY>);

impl NotificationHandles {
    fn register(status_handle: &ServiceStatusHandle) -> Self {
        let raw_handle = status_handle.as_raw_handle() as HANDLE;
        let guids_to_watch = [
            guids::GUID_ACDC_POWER_SOURCE,
            guids::GUID_BATTERY_PERCENTAGE_REMAINING,
            guids::GUID_LIDSWITCH_STATE_CHANGE,
        ];
        let mut handles = Vec::with_capacity(guids_to_watch.len());
        for g in guids_to_watch {
            let h = unsafe {
                RegisterPowerSettingNotification(raw_handle, &g, DEVICE_NOTIFY_SERVICE_HANDLE)
            };
            if h == 0 {
                let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
                tracing::warn!(
                    guid = %guids::guid_to_string(&g),
                    error_code = code,
                    "RegisterPowerSettingNotification failed"
                );
            } else {
                handles.push(h);
            }
        }
        Self(handles)
    }
}

impl Drop for NotificationHandles {
    fn drop(&mut self) {
        for h in self.0.drain(..) {
            unsafe {
                UnregisterPowerSettingNotification(h);
            }
        }
    }
}

define_windows_service!(ffi_service_main, windows_service_main);

pub fn dispatch_service(
    config_path: PathBuf,
    snapshots_dir: PathBuf,
    logs_dir: PathBuf,
) -> Result<()> {
    let _ = INIT_PATHS.set((config_path, snapshots_dir, logs_dir));
    service_dispatcher::start(SERVICE_NAME, ffi_service_main)?;
    Ok(())
}

fn windows_service_main(_args: Vec<OsString>) {
    if let Err(e) = run_service_inner() {
        tracing::error!(error = %e, "wtlp-service exited with error");
    }
}

fn run_service_inner() -> Result<()> {
    let (config_path, snapshots_dir, logs_dir) = INIT_PATHS.get().cloned().unwrap_or_else(|| {
        (
            wtlp_core::default_config_path(),
            wtlp_core::default_snapshots_dir(),
            wtlp_core::default_logs_dir(),
        )
    });

    let watchdog = CrashWatchdog::enter(&snapshots_dir);
    if watchdog.had_unclean_previous_run() {
        tracing::warn!(
            snapshots_dir = %snapshots_dir.display(),
            "detected unclean previous shutdown; checking backup snapshot for recovery"
        );
        let recovery_store = SnapshotStore::new(snapshots_dir.clone());
        match revert_to_snapshot(&SystemPowerBackend, &recovery_store, false) {
            Ok(Some(snap)) => tracing::info!(
                restored = %snap.original_scheme_guid,
                "recovered original power scheme after unclean shutdown"
            ),
            Ok(None) => {}
            Err(e) => tracing::error!(error = %e, "boot-time snapshot recovery failed"),
        }
    }

    let (tx, rx) = mpsc::unbounded_channel::<PowerSignal>();

    let event_handler = move |control_event| -> ServiceControlHandlerResult {
        match control_event {
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            ServiceControl::Stop | ServiceControl::Shutdown => {
                let _ = tx.send(PowerSignal::Stop);
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::PowerEvent(param) => {
                if let PowerEventParam::PowerSettingChange(setting) = param {
                    if let Some(sig) = map_power_setting_change(setting) {
                        let _ = tx.send(sig);
                    }
                }
                ServiceControlHandlerResult::NoError
            }
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    };

    let status_handle = service_control_handler::register(SERVICE_NAME, event_handler)?;
    let _power_notifications = NotificationHandles::register(&status_handle);

    status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP
            | ServiceControlAccept::SHUTDOWN
            | ServiceControlAccept::POWER_EVENT,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    })?;

    let engine = Arc::new(ServiceEngine::new(config_path, snapshots_dir, logs_dir.clone())?);
    engine.apply_initial();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;

    rt.block_on(event_loop(engine, rx));

    watchdog.mark_clean_shutdown();

    status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Stopped,
        controls_accepted: ServiceControlAccept::empty(),
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    })?;

    Ok(())
}

pub fn run_console(
    config_path: PathBuf,
    snapshots_dir: PathBuf,
    logs_dir: PathBuf,
) -> Result<()> {
    let watchdog = CrashWatchdog::enter(&snapshots_dir);
    let engine = Arc::new(ServiceEngine::new(config_path, snapshots_dir, logs_dir)?);
    engine.apply_initial();

    let (tx, rx) = mpsc::unbounded_channel::<PowerSignal>();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;

    rt.block_on(async move {
        let ctrl_c_tx = tx.clone();
        tokio::spawn(async move {
            let _ = tokio::signal::ctrl_c().await;
            let _ = ctrl_c_tx.send(PowerSignal::Stop);
        });
        event_loop(engine, rx).await;
    });
    watchdog.mark_clean_shutdown();
    Ok(())
}

/// Zero-busy-wait async event loop combining debounced power events and IPC server.
async fn event_loop(engine: Arc<ServiceEngine>, mut rx: mpsc::UnboundedReceiver<PowerSignal>) {
    let shutdown = Arc::new(Notify::new());
    let ipc_task = tokio::spawn(ipc_server::run_ipc_server(
        Arc::clone(&engine),
        Arc::clone(&shutdown),
    ));

    let (fg_tx, mut fg_rx) = mpsc::unbounded_channel::<String>();
    let _fg_watcher = ForegroundWatcher::spawn(fg_tx);

    let mut pending_reason: Option<&'static str> = None;
    let debounce_sleep = tokio::time::sleep(Duration::from_secs(86400));
    tokio::pin!(debounce_sleep);
    let mut timer_active = false;

    let boost_cooldown = tokio::time::sleep(Duration::from_secs(86400));
    tokio::pin!(boost_cooldown);
    let mut boost_timer_active = false;

    let mut flicker_guard = FlickerGuard::new(engine.debounce_duration());

    let tel_interval = engine.telemetry_interval();
    let telemetry_sleep = tokio::time::sleep(
        tel_interval.unwrap_or_else(|| Duration::from_secs(86400)),
    );
    tokio::pin!(telemetry_sleep);

    let conflict_sleep = tokio::time::sleep(Duration::from_secs(15));
    tokio::pin!(conflict_sleep);

    loop {
        tokio::select! {
            Some(sig) = rx.recv() => {
                if matches!(sig, PowerSignal::Stop) {
                    tracing::info!("stop signal received, shutting down");
                    break;
                }
                if let Some(reason) = engine.record_signal(&sig) {
                    pending_reason = Some(reason);
                    debounce_sleep.as_mut().reset(tokio::time::Instant::now() + engine.debounce_duration());
                    timer_active = true;
                }
            }
            Some(exe) = fg_rx.recv() => {
                if engine.is_boost_app(&exe) {
                    boost_timer_active = false;
                    engine.set_boost_override(true, &exe);
                } else {
                    boost_cooldown.as_mut().reset(tokio::time::Instant::now() + engine.boost_cooldown());
                    boost_timer_active = true;
                }
            }
            () = &mut boost_cooldown, if boost_timer_active => {
                boost_timer_active = false;
                engine.set_boost_override(false, "");
            }
            () = &mut debounce_sleep, if timer_active => {
                timer_active = false;
                if let Some(reason) = pending_reason.take() {
                    if flicker_guard.allow_switch(tokio::time::Instant::now().into_std()) {
                        engine.apply_for_signal(reason);
                    } else {
                        tracing::debug!(
                            reason,
                            suppressed = flicker_guard.suppressed_count(),
                            "suppressed rapid charger-flicker switch"
                        );
                    }
                }
            }
            () = &mut telemetry_sleep, if tel_interval.is_some() => {
                if let Some(interval) = tel_interval {
                    engine.record_telemetry_sample();
                    telemetry_sleep.as_mut().reset(tokio::time::Instant::now() + interval);
                }
            }
            () = &mut conflict_sleep => {
                engine.check_and_reassert_exclusive();
                conflict_sleep.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(15));
            }
        }
    }

    shutdown.notify_waiters();
    let _ = ipc_task.await;
}

fn map_power_setting_change(setting: PowerBroadcastSetting) -> Option<PowerSignal> {
    match setting {
        PowerBroadcastSetting::AcdcPowerSource(src) => {
            Some(PowerSignal::AcDcChanged(matches!(src, PowerSource::Ac)))
        }
        PowerBroadcastSetting::BatteryPercentageRemaining(pct) => {
            Some(PowerSignal::BatteryPercent(pct.min(100) as u8))
        }
        PowerBroadcastSetting::LidSwitchStateChange(lid) => {
            Some(PowerSignal::LidChanged(matches!(
                lid,
                LidSwitchStateChange::Open
            )))
        }
        _ => None,
    }
}
