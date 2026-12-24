//! Pluggable, opt-in OEM battery charge-threshold adapters.
//! Strictly delegates to documented vendor user-mode CLIs/WMI interfaces
//! (never ships unsigned kernel drivers or raw EC/MSR access).

use std::path::PathBuf;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::error::{Result, WtlpError};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OemVendor {
    Dell,
    Lenovo,
    Asus,
    Generic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OemCapabilities {
    pub vendor: OemVendor,
    pub model: Option<String>,
    pub adapter_available: bool,
    pub adapter_name: Option<String>,
    pub supports_charge_threshold: bool,
    pub note: String,
}

/// Trait implemented by vendor-specific user-mode battery charge-limit adapters.
pub trait OemBatteryAdapter: Send + Sync {
    fn vendor(&self) -> OemVendor;
    fn is_available(&self) -> bool;
    fn describe(&self) -> String;
    /// Sets battery charge start/stop percentages via documented vendor interface.
    fn set_charge_limits(&self, start_pct: u8, stop_pct: u8) -> Result<()>;
}

/// Dell Command | Configure (`cctk.exe`) adapter.
#[derive(Debug, Clone)]
pub struct DellCctkAdapter {
    exe_path: Option<PathBuf>,
}

impl DellCctkAdapter {
    pub fn discover() -> Self {
        Self {
            exe_path: find_dell_cctk(),
        }
    }
}

impl OemBatteryAdapter for DellCctkAdapter {
    fn vendor(&self) -> OemVendor {
        OemVendor::Dell
    }

    fn is_available(&self) -> bool {
        self.exe_path.is_some()
    }

    fn describe(&self) -> String {
        match &self.exe_path {
            Some(p) => format!("Dell Command | Configure ({})", p.display()),
            None => "Dell Command | Configure (cctk.exe) not found".to_string(),
        }
    }

    fn set_charge_limits(&self, start_pct: u8, stop_pct: u8) -> Result<()> {
        let Some(ref exe) = self.exe_path else {
            return Err(WtlpError::Unsupported(
                "Dell Command | Configure (cctk.exe) is not installed".to_string(),
            ));
        };
        if start_pct >= stop_pct || stop_pct > 100 || start_pct < 50 {
            return Err(WtlpError::Config(format!(
                "invalid Dell charge thresholds start={start_pct}% stop={stop_pct}% (expected 50 <= start < stop <= 100)"
            )));
        }
        let arg = format!("--PrimaryBattChargeCfg=Custom:{start_pct}-{stop_pct}");
        let output = Command::new(exe).arg(&arg).output()?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(WtlpError::Unsupported(format!(
                "cctk.exe failed: {}",
                stderr.trim()
            )));
        }
        Ok(())
    }
}

/// Detects OEM hardware via WMI `Win32_ComputerSystem` and checks for documented vendor tooling.
pub fn detect_oem() -> OemCapabilities {
    let (manufacturer, model) = query_system_identity();
    let mfg_lower = manufacturer.to_ascii_lowercase();

    if mfg_lower.contains("dell") {
        let adapter = DellCctkAdapter::discover();
        let avail = adapter.is_available();
        return OemCapabilities {
            vendor: OemVendor::Dell,
            model,
            adapter_available: avail,
            adapter_name: if avail {
                Some(adapter.describe())
            } else {
                None
            },
            supports_charge_threshold: avail,
            note: if avail {
                "Dell Command | Configure (cctk.exe) detected; opt-in charge thresholds available."
                    .to_string()
            } else {
                "unsupported / tool not found: install Dell Command | Configure (cctk.exe) for charge thresholds."
                    .to_string()
            },
        };
    }

    if mfg_lower.contains("lenovo") {
        return OemCapabilities {
            vendor: OemVendor::Lenovo,
            model,
            adapter_available: false,
            adapter_name: Some("Lenovo WMI / Vantage interface".to_string()),
            supports_charge_threshold: false,
            note: "unsupported / tool not found: Lenovo WMI charge-threshold adapter is opt-in."
                .to_string(),
        };
    }

    if mfg_lower.contains("asus") {
        return OemCapabilities {
            vendor: OemVendor::Asus,
            model,
            adapter_available: false,
            adapter_name: Some("ASUS ATK/WMI interface".to_string()),
            supports_charge_threshold: false,
            note: "unsupported / tool not found: ASUS WMI charge-threshold adapter is opt-in."
                .to_string(),
        };
    }

    OemCapabilities {
        vendor: OemVendor::Generic,
        model,
        adapter_available: false,
        adapter_name: None,
        supports_charge_threshold: false,
        note: "Generic hardware: no vendor charge-threshold adapter detected.".to_string(),
    }
}

fn find_dell_cctk() -> Option<PathBuf> {
    let candidates = [
        r"C:\Program Files (x86)\Dell\Command Configure\X86_64\cctk.exe",
        r"C:\Program Files\Dell\Command Configure\X86_64\cctk.exe",
    ];
    candidates.iter().map(PathBuf::from).find(|p| p.exists())
}

fn query_system_identity() -> (String, Option<String>) {
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$cs = Get-CimInstance Win32_ComputerSystem -ErrorAction SilentlyContinue; if ($cs) { \"$($cs.Manufacturer)|$($cs.Model)\" }",
        ])
        .output();

    let Ok(out) = output else {
        return ("Unknown".to_string(), None);
    };
    if !out.status.success() {
        return ("Unknown".to_string(), None);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let trimmed = text.trim();
    if let Some((mfg, mdl)) = trimmed.split_once('|') {
        (mfg.trim().to_string(), Some(mdl.trim().to_string()))
    } else {
        (trimmed.to_string(), None)
    }
}
