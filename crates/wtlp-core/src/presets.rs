//! Built-in tested power presets selectable via CLI (`--preset`) or `config.toml`.

use crate::config::{Config, GeneralConfig, ProfileSettings, ProfilesConfig};
use crate::error::{Result, WtlpError};

pub const PRESET_NAMES: &[&str] = &[
    "battery-max",
    "balanced-dev",
    "quiet-docked",
    "full-performance",
];

pub fn load_preset(name: &str) -> Result<Config> {
    let normalized = name.trim().to_ascii_lowercase();
    let cfg = match normalized.as_str() {
        "battery-max" => Config {
            general: GeneralConfig {
                low_battery_percent: 25,
                debounce_ms: 2000,
                preset: Some("battery-max".to_string()),
                ..GeneralConfig::default()
            },
            profiles: ProfilesConfig {
                ac: ProfileSettings {
                    cpu_epp: Some(40),
                    cpu_min_percent: Some(5),
                    cpu_max_percent: Some(100),
                    turbo_boost_mode: Some(3),
                    cooling_policy: Some(0),
                    pcie_aspm: Some(1),
                    usb_selective_suspend: Some(true),
                    display_idle_seconds: Some(300),
                    sleep_idle_seconds: Some(900),
                    wifi_power_saving: Some(1),
                },
                bat: ProfileSettings {
                    cpu_epp: Some(85),
                    cpu_min_percent: Some(5),
                    cpu_max_percent: Some(70),
                    turbo_boost_mode: Some(0),
                    cooling_policy: Some(0),
                    pcie_aspm: Some(2),
                    usb_selective_suspend: Some(true),
                    display_idle_seconds: Some(120),
                    sleep_idle_seconds: Some(300),
                    wifi_power_saving: Some(3),
                },
                low_battery: ProfileSettings {
                    cpu_epp: Some(100),
                    cpu_min_percent: Some(5),
                    cpu_max_percent: Some(50),
                    turbo_boost_mode: Some(0),
                    cooling_policy: Some(0),
                    pcie_aspm: Some(2),
                    usb_selective_suspend: Some(true),
                    display_idle_seconds: Some(60),
                    sleep_idle_seconds: Some(120),
                    wifi_power_saving: Some(3),
                },
            },
            ..Config::default()
        },
        "balanced-dev" => Config {
            general: GeneralConfig {
                preset: Some("balanced-dev".to_string()),
                ..GeneralConfig::default()
            },
            ..Config::default()
        },
        "quiet-docked" => Config {
            general: GeneralConfig {
                preset: Some("quiet-docked".to_string()),
                ..GeneralConfig::default()
            },
            profiles: ProfilesConfig {
                ac: ProfileSettings {
                    cpu_epp: Some(55),
                    cpu_min_percent: Some(5),
                    cpu_max_percent: Some(90),
                    turbo_boost_mode: Some(3),
                    cooling_policy: Some(0),
                    pcie_aspm: Some(1),
                    usb_selective_suspend: Some(false),
                    display_idle_seconds: Some(900),
                    sleep_idle_seconds: Some(3600),
                    wifi_power_saving: Some(0),
                },
                bat: ProfileSettings::default_bat(),
                low_battery: ProfileSettings::default_low_battery(),
            },
            ..Config::default()
        },
        "full-performance" => Config {
            general: GeneralConfig {
                preset: Some("full-performance".to_string()),
                ..GeneralConfig::default()
            },
            profiles: ProfilesConfig {
                ac: ProfileSettings {
                    cpu_epp: Some(0),
                    cpu_min_percent: Some(100),
                    cpu_max_percent: Some(100),
                    turbo_boost_mode: Some(2),
                    cooling_policy: Some(1),
                    pcie_aspm: Some(0),
                    usb_selective_suspend: Some(false),
                    display_idle_seconds: Some(1800),
                    sleep_idle_seconds: Some(0),
                    wifi_power_saving: Some(0),
                },
                bat: ProfileSettings {
                    cpu_epp: Some(35),
                    cpu_min_percent: Some(5),
                    cpu_max_percent: Some(100),
                    turbo_boost_mode: Some(1),
                    cooling_policy: Some(1),
                    pcie_aspm: Some(1),
                    usb_selective_suspend: Some(false),
                    display_idle_seconds: Some(300),
                    sleep_idle_seconds: Some(900),
                    wifi_power_saving: Some(0),
                },
                low_battery: ProfileSettings::default_low_battery(),
            },
            ..Config::default()
        },
        other => {
            return Err(WtlpError::Config(format!(
                "unknown preset `{other}`; available: {}",
                PRESET_NAMES.join(", ")
            )));
        }
    };
    cfg.validate()?;
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_builtin_presets_are_valid() {
        for name in PRESET_NAMES {
            let cfg = load_preset(name).expect("preset must load and validate");
            assert_eq!(cfg.general.preset.as_deref(), Some(*name));
        }
        assert!(load_preset("nonexistent").is_err());
    }
}
