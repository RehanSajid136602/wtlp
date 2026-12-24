use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::devices::DeviceTuningConfig;
use crate::ecoqos::EcoQosConfig;
use crate::error::{Result, WtlpError};
use crate::guids;
use crate::rules::SmartRulesConfig;

pub fn default_state_dir() -> PathBuf {
    if let Ok(program_data) = std::env::var("ProgramData") {
        if !program_data.is_empty() {
            return PathBuf::from(program_data).join("wtlp");
        }
    }
    PathBuf::from(r"C:\ProgramData\wtlp")
}

pub fn default_config_path() -> PathBuf {
    default_state_dir().join("config.toml")
}

pub fn default_snapshots_dir() -> PathBuf {
    default_state_dir().join("snapshots")
}

pub fn default_logs_dir() -> PathBuf {
    default_state_dir().join("logs")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileKind {
    Ac,
    Bat,
    LowBattery,
}

impl ProfileKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProfileKind::Ac => "ac",
            ProfileKind::Bat => "bat",
            ProfileKind::LowBattery => "low_battery",
        }
    }

    /// True if applying this profile writes DC (battery) indices; false for AC indices.
    pub fn is_dc(self) -> bool {
        matches!(self, ProfileKind::Bat | ProfileKind::LowBattery)
    }
}

impl fmt::Display for ProfileKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OverridesConfig {
    /// Executable names that temporarily trigger a boost profile when focused.
    pub boost_apps: Vec<String>,
    /// Seconds to hold boost after the app loses focus.
    pub cooldown_secs: Option<u64>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub general: GeneralConfig,
    #[serde(default)]
    pub profiles: ProfilesConfig,
    #[serde(default)]
    pub devices: DeviceTuningConfig,
    #[serde(default)]
    pub ecoqos: EcoQosConfig,
    #[serde(default)]
    pub smart_rules: SmartRulesConfig,
    #[serde(default)]
    pub overrides: OverridesConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    /// Percentage at or below which `bat` switches to `low_battery`.
    #[serde(alias = "low_battery_pct")]
    pub low_battery_percent: u8,
    /// Debounce window (ms) against rapid AC/battery flicker.
    pub debounce_ms: u64,
    /// Optional debounce window in seconds (overrides `debounce_ms` if provided).
    pub debounce_secs: Option<u64>,
    /// Optional source scheme GUID to clone when creating the managed scheme.
    pub base_scheme_guid: Option<String>,
    /// Friendly name of the dedicated managed Windows power plan.
    pub managed_scheme_name: String,
    /// Optional built-in preset name (`battery-max`, `balanced-dev`, `quiet-docked`, `full-performance`).
    pub preset: Option<String>,
    /// Periodic battery/power history sampling interval in seconds (`0` disables).
    pub telemetry_interval_secs: u64,
    /// Log/telemetry retention window in days (pruned automatically).
    pub log_retention_days: u64,
    /// Exclusive control mode: re-assert wtlp Managed plan on external drift and neutralize overlay.
    #[serde(default = "default_true")]
    pub exclusive_mode: bool,
}

fn default_true() -> bool {
    true
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            low_battery_percent: 20,
            debounce_ms: 1500,
            debounce_secs: None,
            base_scheme_guid: None,
            managed_scheme_name: "wtlp Managed".to_string(),
            preset: None,
            telemetry_interval_secs: 120,
            log_retention_days: 30,
            exclusive_mode: true,
        }
    }
}

impl GeneralConfig {
    pub fn effective_debounce_ms(&self) -> u64 {
        self.debounce_secs
            .map(|s| s.saturating_mul(1000))
            .unwrap_or(self.debounce_ms)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfilesConfig {
    pub ac: ProfileSettings,
    pub bat: ProfileSettings,
    pub low_battery: ProfileSettings,
}

impl Default for ProfilesConfig {
    fn default() -> Self {
        Self {
            ac: ProfileSettings::default_ac(),
            bat: ProfileSettings::default_bat(),
            low_battery: ProfileSettings::default_low_battery(),
        }
    }
}

fn de_opt_boost<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<u32>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum BoostVal {
        Num(u32),
        Str(String),
    }
    let opt = Option::<BoostVal>::deserialize(d)?;
    match opt {
        None => Ok(None),
        Some(BoostVal::Num(n)) => Ok(Some(n)),
        Some(BoostVal::Str(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "disabled" | "off" => Ok(Some(0)),
            "enabled" | "on" => Ok(Some(1)),
            "aggressive" => Ok(Some(2)),
            "efficient" | "efficient_enabled" => Ok(Some(3)),
            "efficient_aggressive" => Ok(Some(4)),
            other => Err(serde::de::Error::custom(format!(
                "unknown cpu_boost `{other}`"
            ))),
        },
    }
}

fn de_opt_aspm<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<u32>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum AspmVal {
        Num(u32),
        Str(String),
    }
    let opt = Option::<AspmVal>::deserialize(d)?;
    match opt {
        None => Ok(None),
        Some(AspmVal::Num(n)) => Ok(Some(n)),
        Some(AspmVal::Str(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "off" | "disabled" => Ok(Some(0)),
            "moderate" | "medium" => Ok(Some(1)),
            "max" | "max_savings" | "maximum" => Ok(Some(2)),
            other => Err(serde::de::Error::custom(format!(
                "unknown pcie_aspm `{other}`"
            ))),
        },
    }
}

fn de_opt_wifi<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<u32>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum WifiVal {
        Num(u32),
        Str(String),
    }
    let opt = Option::<WifiVal>::deserialize(d)?;
    match opt {
        None => Ok(None),
        Some(WifiVal::Num(n)) => Ok(Some(n)),
        Some(WifiVal::Str(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "max_perf" | "max_performance" | "off" => Ok(Some(0)),
            "low" | "low_saving" => Ok(Some(1)),
            "medium" | "medium_saving" => Ok(Some(2)),
            "max_saving" | "max_savings" | "maximum" => Ok(Some(3)),
            other => Err(serde::de::Error::custom(format!(
                "unknown wifi_mode `{other}`"
            ))),
        },
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ProfileSettings {
    /// Energy Performance Preference (0 = max perf, 100 = max efficiency).
    pub cpu_epp: Option<u32>,
    /// Minimum processor state (0..=100 %).
    #[serde(alias = "cpu_min_pct")]
    pub cpu_min_percent: Option<u32>,
    /// Maximum processor state (0..=100 %).
    #[serde(alias = "cpu_max_pct")]
    pub cpu_max_percent: Option<u32>,
    /// Processor performance boost mode (0..=6, or string alias).
    #[serde(alias = "cpu_boost", deserialize_with = "de_opt_boost")]
    pub turbo_boost_mode: Option<u32>,
    /// System cooling policy (0 = Passive, 1 = Active).
    pub cooling_policy: Option<u32>,
    /// PCIe ASPM (0 = Off, 1 = Moderate, 2 = Maximum, or string alias).
    #[serde(deserialize_with = "de_opt_aspm")]
    pub pcie_aspm: Option<u32>,
    /// USB selective suspend (false = 0, true = 1).
    #[serde(alias = "usb_suspend")]
    pub usb_selective_suspend: Option<bool>,
    /// Turn off display after N seconds (0 = never).
    pub display_idle_seconds: Option<u32>,
    /// Sleep after N seconds (0 = never).
    pub sleep_idle_seconds: Option<u32>,
    /// Wireless adapter power-saving mode (0..=3, or string alias).
    #[serde(alias = "wifi_mode", deserialize_with = "de_opt_wifi")]
    pub wifi_power_saving: Option<u32>,
}

impl ProfileSettings {
    pub fn default_ac() -> Self {
        Self {
            cpu_epp: Some(20),
            cpu_min_percent: Some(5),
            cpu_max_percent: Some(100),
            turbo_boost_mode: Some(2),
            cooling_policy: Some(1),
            pcie_aspm: Some(0),
            usb_selective_suspend: Some(false),
            display_idle_seconds: Some(600),
            sleep_idle_seconds: Some(1800),
            wifi_power_saving: Some(0),
        }
    }

    pub fn default_bat() -> Self {
        Self {
            cpu_epp: Some(70),
            cpu_min_percent: Some(5),
            cpu_max_percent: Some(85),
            turbo_boost_mode: Some(3),
            cooling_policy: Some(0),
            pcie_aspm: Some(2),
            usb_selective_suspend: Some(true),
            display_idle_seconds: Some(180),
            sleep_idle_seconds: Some(600),
            wifi_power_saving: Some(2),
        }
    }

    pub fn default_low_battery() -> Self {
        Self {
            cpu_epp: Some(95),
            cpu_min_percent: Some(5),
            cpu_max_percent: Some(60),
            turbo_boost_mode: Some(0),
            cooling_policy: Some(0),
            pcie_aspm: Some(2),
            usb_selective_suspend: Some(true),
            display_idle_seconds: Some(60),
            sleep_idle_seconds: Some(180),
            wifi_power_saving: Some(3),
        }
    }

    /// Returns the list of `(key, value)` pairs configured in this profile.
    pub fn configured_pairs(&self) -> Vec<(&'static str, u32)> {
        let mut out = Vec::with_capacity(9);
        if let Some(v) = self.cpu_epp {
            out.push(("cpu_epp", v));
        }
        if let Some(v) = self.cpu_min_percent {
            out.push(("cpu_min_percent", v));
        }
        if let Some(v) = self.cpu_max_percent {
            out.push(("cpu_max_percent", v));
        }
        if let Some(v) = self.turbo_boost_mode {
            out.push(("turbo_boost_mode", v));
        }
        if let Some(v) = self.cooling_policy {
            out.push(("cooling_policy", v));
        }
        if let Some(v) = self.pcie_aspm {
            out.push(("pcie_aspm", v));
        }
        if let Some(v) = self.usb_selective_suspend {
            out.push(("usb_selective_suspend", u32::from(v)));
        }
        if let Some(v) = self.display_idle_seconds {
            out.push(("display_idle_seconds", v));
        }
        if let Some(v) = self.sleep_idle_seconds {
            out.push(("sleep_idle_seconds", v));
        }
        if let Some(v) = self.wifi_power_saving {
            out.push(("wifi_power_saving", v));
        }
        out
    }

    pub fn validate(&self, name: &str) -> Result<()> {
        if let Some(v) = self.cpu_epp {
            if v > 100 {
                return Err(WtlpError::Config(format!(
                    "{name}.cpu_epp must be 0..=100, got {v}"
                )));
            }
        }
        if let Some(v) = self.cpu_min_percent {
            if v > 100 {
                return Err(WtlpError::Config(format!(
                    "{name}.cpu_min_percent must be 0..=100, got {v}"
                )));
            }
        }
        if let Some(v) = self.cpu_max_percent {
            if v > 100 {
                return Err(WtlpError::Config(format!(
                    "{name}.cpu_max_percent must be 0..=100, got {v}"
                )));
            }
        }
        if let (Some(min_p), Some(max_p)) = (self.cpu_min_percent, self.cpu_max_percent) {
            if min_p > max_p {
                return Err(WtlpError::Config(format!(
                    "{name}.cpu_min_percent ({min_p}) cannot exceed cpu_max_percent ({max_p})"
                )));
            }
        }
        if let Some(v) = self.turbo_boost_mode {
            if v > 6 {
                return Err(WtlpError::Config(format!(
                    "{name}.turbo_boost_mode must be 0..=6, got {v}"
                )));
            }
        }
        if let Some(v) = self.cooling_policy {
            if v > 1 {
                return Err(WtlpError::Config(format!(
                    "{name}.cooling_policy must be 0 (Passive) or 1 (Active), got {v}"
                )));
            }
        }
        if let Some(v) = self.pcie_aspm {
            if v > 2 {
                return Err(WtlpError::Config(format!(
                    "{name}.pcie_aspm must be 0..=2, got {v}"
                )));
            }
        }
        if let Some(v) = self.wifi_power_saving {
            if v > 3 {
                return Err(WtlpError::Config(format!(
                    "{name}.wifi_power_saving must be 0..=3, got {v}"
                )));
            }
        }
        Ok(())
    }
}

impl Config {
    pub fn load_from_path(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path).map_err(|e| {
            WtlpError::Config(format!("failed to read config `{}`: {e}", path.display()))
        })?;
        let cfg: Config = toml::from_str(&raw)?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn load_or_default(path: &Path) -> Result<Self> {
        if path.exists() {
            Self::load_from_path(path)
        } else {
            Ok(Self::default())
        }
    }

    pub fn profile(&self, kind: ProfileKind) -> &ProfileSettings {
        match kind {
            ProfileKind::Ac => &self.profiles.ac,
            ProfileKind::Bat => &self.profiles.bat,
            ProfileKind::LowBattery => &self.profiles.low_battery,
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.general.low_battery_percent > 100 {
            return Err(WtlpError::Config(format!(
                "general.low_battery_percent must be 0..=100, got {}",
                self.general.low_battery_percent
            )));
        }
        if self.general.managed_scheme_name.trim().is_empty() {
            return Err(WtlpError::Config(
                "general.managed_scheme_name cannot be empty".to_string(),
            ));
        }
        if let Some(ref g) = self.general.base_scheme_guid {
            guids::parse_guid(g)?;
        }
        self.profiles.ac.validate("profiles.ac")?;
        self.profiles.bat.validate("profiles.bat")?;
        self.profiles
            .low_battery
            .validate("profiles.low_battery")?;
        Ok(())
    }

    /// Selects the appropriate profile for the current power source and battery level.
    pub fn select_profile(&self, on_ac: bool, battery_percent: Option<u8>) -> ProfileKind {
        if on_ac {
            return ProfileKind::Ac;
        }
        if let Some(pct) = battery_percent {
            if pct <= self.general.low_battery_percent {
                return ProfileKind::LowBattery;
            }
        }
        ProfileKind::Bat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid() {
        let cfg = Config::default();
        cfg.validate().expect("default config valid");
        let serialized = toml::to_string_pretty(&cfg).expect("serialize");
        let parsed: Config = toml::from_str(&serialized).expect("deserialize");
        parsed.validate().expect("round-trip valid");
    }

    #[test]
    fn profile_selection_respects_threshold() {
        let cfg = Config::default();
        assert_eq!(cfg.select_profile(true, Some(5)), ProfileKind::Ac);
        assert_eq!(cfg.select_profile(false, Some(80)), ProfileKind::Bat);
        assert_eq!(cfg.select_profile(false, Some(20)), ProfileKind::LowBattery);
        assert_eq!(cfg.select_profile(false, Some(10)), ProfileKind::LowBattery);
        assert_eq!(cfg.select_profile(false, None), ProfileKind::Bat);
    }

    #[test]
    fn rejects_invalid_ranges() {
        let mut cfg = Config::default();
        cfg.profiles.ac.cpu_epp = Some(101);
        assert!(cfg.validate().is_err());

        let mut cfg2 = Config::default();
        cfg2.profiles.bat.cpu_min_percent = Some(90);
        cfg2.profiles.bat.cpu_max_percent = Some(50);
        assert!(cfg2.validate().is_err());
    }

    #[test]
    fn parses_friendly_starter_toml_aliases() {
        let raw = r#"
[general]
debounce_secs = 3
low_battery_pct = 20

[profiles.ac]
cpu_min_pct = 5
cpu_max_pct = 100
cpu_epp = 25
cpu_boost = "aggressive"
pcie_aspm = "off"
usb_suspend = false
wifi_mode = "max_perf"

[profiles.bat]
cpu_min_pct = 5
cpu_max_pct = 90
cpu_epp = 75
cpu_boost = "efficient"
pcie_aspm = "max_savings"
usb_suspend = true
wifi_mode = "max_saving"

[overrides]
boost_apps = ["g++.exe", "cargo.exe", "rustc.exe", "cl.exe"]
cooldown_secs = 10
"#;
        let cfg: Config = toml::from_str(raw).expect("parse starter toml");
        cfg.validate().expect("starter toml valid");
        assert_eq!(cfg.general.effective_debounce_ms(), 3000);
        assert_eq!(cfg.general.low_battery_percent, 20);
        assert_eq!(cfg.profiles.ac.turbo_boost_mode, Some(2));
        assert_eq!(cfg.profiles.ac.pcie_aspm, Some(0));
        assert_eq!(cfg.profiles.ac.wifi_power_saving, Some(0));
        assert_eq!(cfg.profiles.bat.turbo_boost_mode, Some(3));
        assert_eq!(cfg.profiles.bat.pcie_aspm, Some(2));
        assert_eq!(cfg.profiles.bat.wifi_power_saving, Some(3));
        assert_eq!(cfg.overrides.boost_apps.len(), 4);
        assert_eq!(cfg.overrides.cooldown_secs, Some(10));
    }
}
