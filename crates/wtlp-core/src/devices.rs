//! Optional per-device and display tuning hooks (brightness, refresh rate,
//! audio/Bluetooth idle hints). All actions are strictly user-mode and opt-in.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceTuningConfig {
    /// Optional display brightness percentage (0..=100) when switching to battery.
    pub battery_brightness_percent: Option<u8>,
    /// Optional display refresh rate (Hz) when switching to battery (e.g., 60).
    pub battery_refresh_rate_hz: Option<u32>,
    /// Optional Bluetooth radio power-saving hint on battery.
    pub bluetooth_power_save_on_battery: bool,
    /// Optional audio idle power-down hint on battery.
    pub audio_idle_power_save_on_battery: bool,
}
