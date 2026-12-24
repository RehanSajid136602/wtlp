use serde::{Deserialize, Serialize};

use crate::config::{Config, ProfileKind};
use crate::power::SystemPowerStatus;

/// Local-only Named Pipe endpoint for `wtlp-service`.
pub const PIPE_NAME: &str = r"\\.\pipe\wtlp";

/// Protected DACL allowing:
/// - `SY` (LocalSystem): Generic All
/// - `BA` (Built-in Administrators): Generic All
/// - `IU` (Interactive Users): Generic Read + Generic Write (no WRITE_DAC / WRITE_OWNER / CREATE_PIPE_INSTANCE)
pub const PIPE_SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;IU)";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcRequest {
    Status,
    Stat,
    GetConfig,
    SaveConfig { config: Box<Config> },
    SetProfile { profile: ProfileKind },
    SetPreset { name: String },
    SetAutoSwitch { enabled: bool },
    SetExclusiveMode { enabled: bool },
    SetPaused { paused: bool },
    GetConflicts,
    GetLogs {
        #[serde(default = "default_tail")]
        tail: usize,
        #[serde(default)]
        errors_only: bool,
    },
    GetReport {
        #[serde(default = "default_since")]
        since: String,
    },
    ExportLogs {
        #[serde(default)]
        output: Option<String>,
    },
    Reload,
    Revert,
}

fn default_tail() -> usize {
    100
}

fn default_since() -> String {
    "24h".to_string()
}

impl IpcRequest {
    /// Whether this command requires an elevated/admin client on the named pipe.
    /// Unprivileged interactive users may query status/stat/config/logs and switch allowed
    /// profiles, while privileged writes (`save_config`, `reload`, `revert`) require Admin.
    pub fn requires_admin(&self) -> bool {
        matches!(
            self,
            IpcRequest::SaveConfig { .. } | IpcRequest::Reload | IpcRequest::Revert
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceStatus {
    pub version: String,
    pub active_profile: ProfileKind,
    pub manual_override: bool,
    #[serde(default = "default_true")]
    pub auto_switch_enabled: bool,
    #[serde(default = "default_true")]
    pub exclusive_mode: bool,
    #[serde(default)]
    pub paused: bool,
    pub power_status: SystemPowerStatus,
    pub active_scheme_guid: String,
    pub original_scheme_guid: Option<String>,
    pub lid_open: Option<bool>,
    pub last_switch_reason: String,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IpcResponse {
    Ok {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        data: Option<serde_json::Value>,
    },
    Error {
        message: String,
    },
}

impl IpcResponse {
    pub fn ok(message: impl Into<String>) -> Self {
        Self::Ok {
            message: message.into(),
            data: None,
        }
    }

    pub fn ok_data<T: Serialize>(message: impl Into<String>, value: &T) -> Self {
        Self::Ok {
            message: message.into(),
            data: serde_json::to_value(value).ok(),
        }
    }

    pub fn err(message: impl Into<String>) -> Self {
        Self::Error {
            message: message.into(),
        }
    }
}
