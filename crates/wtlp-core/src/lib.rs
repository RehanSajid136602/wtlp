pub mod config;
pub mod conflicts;
pub mod devices;
pub mod ecoqos;
pub mod error;
pub mod guids;
pub mod ipc;
pub mod logging;
pub mod oem;
pub mod power;
pub mod presets;
pub mod rules;
pub mod snapshot;
pub mod telemetry;

pub use config::{
    default_config_path, default_logs_dir, default_snapshots_dir, default_state_dir, Config,
    GeneralConfig, ProfileKind, ProfileSettings,
};
pub use conflicts::{detect_competing_software, CompetingSoftware, ConflictsReport, DriftEvent};
pub use devices::DeviceTuningConfig;
pub use ecoqos::{list_processes, set_process_ecoqos, EcoQosConfig, EcoQosTracker};
pub use error::{Result, WtlpError};
pub use ipc::{IpcRequest, IpcResponse, ServiceStatus, PIPE_NAME};
pub use logging::{
    append_jsonl, current_process_ws_mb, prune_jsonl_older_than, AuditEntry, RotatingFileWriter,
    TelemetryEntry,
};
pub use oem::{detect_oem, DellCctkAdapter, OemBatteryAdapter, OemCapabilities, OemVendor};
pub use power::{
    apply_profile, get_active_scheme, get_power_status, neutralize_power_overlay,
    read_scheme_snapshot, revert_to_snapshot, ApplyReport, PowerPlanBackend, SystemPowerBackend,
    SystemPowerStatus,
};
pub use presets::{load_preset, PRESET_NAMES};
pub use rules::{AppRule, SmartRulesConfig};
pub use snapshot::{SchemeSnapshot, SettingRecord, SnapshotStore};
pub use telemetry::{read_battery_telemetry, BatteryTelemetry};
