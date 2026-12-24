//! Safe user-mode battery telemetry via Windows Battery Class IOCTLs
//! (`SetupDiGetClassDevsW` + `IOCTL_BATTERY_QUERY_TAG` +
//! `IOCTL_BATTERY_QUERY_INFORMATION` + `IOCTL_BATTERY_QUERY_STATUS`).
//! Falls back to `CallNtPowerInformation(SystemBatteryState)` if device open fails.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use serde::{Deserialize, Serialize};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Power::{
    CallNtPowerInformation, BATTERY_INFORMATION, BATTERY_QUERY_INFORMATION,
    BATTERY_QUERY_INFORMATION_LEVEL, BATTERY_STATUS, BATTERY_WAIT_STATUS,
    IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_STATUS, IOCTL_BATTERY_QUERY_TAG,
    SYSTEM_BATTERY_STATE,
};

const SYSTEM_BATTERY_STATE_LEVEL: i32 = 5;
const BATTERY_INFORMATION_LEVEL_VALUE: BATTERY_QUERY_INFORMATION_LEVEL = 0; // BatteryInformation
const BATTERY_POWER_ON_LINE: u32 = 0x0000_0001;
const BATTERY_DISCHARGING: u32 = 0x0000_0002;
const BATTERY_CHARGING: u32 = 0x0000_0004;
const BATTERY_UNKNOWN_VOLTAGE: u32 = 0xFFFF_FFFF;
const BATTERY_UNKNOWN_RATE: u32 = 0x8000_0000;

/// GUID_DEVCLASS_BATTERY: {72631e54-78a4-11d0-bcf7-00aa00b7b32a}
const GUID_DEVCLASS_BATTERY: GUID = GUID {
    data1: 0x7263_1e54,
    data2: 0x78a4,
    data3: 0x11d0,
    data4: [0xbc, 0xf7, 0x00, 0xaa, 0x00, 0xb7, 0xb3, 0x2a],
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatteryTelemetry {
    pub present: bool,
    pub charging: bool,
    pub discharging: bool,
    /// Instantaneous rate in milliwatts (negative = discharging, positive = charging).
    pub rate_mw: Option<i32>,
    /// Remaining capacity in milliwatt-hours.
    pub remaining_mwh: Option<u32>,
    /// Full-charged capacity in milliwatt-hours.
    pub full_charge_mwh: Option<u32>,
    /// Factory design capacity in milliwatt-hours.
    pub design_capacity_mwh: Option<u32>,
    /// Computed wear percentage: `100 * (1 - full / design)`, clamped `0..=100`.
    pub wear_percent: Option<f64>,
    pub voltage_mv: Option<u32>,
    /// Telemetry source (`"ioctl"` or `"power_info"`).
    pub source: Option<String>,
}

pub fn read_battery_telemetry() -> BatteryTelemetry {
    if let Some(t) = read_via_ioctl() {
        return t;
    }
    read_via_power_info()
}

fn compute_wear_percent(full: Option<u32>, design: Option<u32>) -> Option<f64> {
    match (full, design) {
        (Some(f), Some(d)) if d > 0 => {
            let ratio = (f as f64 / d as f64).clamp(0.0, 1.0);
            Some(((1.0 - ratio) * 100.0 * 10.0).round() / 10.0)
        }
        _ => None,
    }
}

fn read_via_ioctl() -> Option<BatteryTelemetry> {
    unsafe {
        let hdev = SetupDiGetClassDevsW(
            &GUID_DEVCLASS_BATTERY,
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if hdev == 0 || hdev == -1 {
            return None;
        }

        let mut iface = SP_DEVICE_INTERFACE_DATA {
            cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            InterfaceClassGuid: GUID {
                data1: 0,
                data2: 0,
                data3: 0,
                data4: [0; 8],
            },
            Flags: 0,
            Reserved: 0,
        };

        let mut result: Option<BatteryTelemetry> = None;

        for idx in 0..8u32 {
            let ok = SetupDiEnumDeviceInterfaces(
                hdev,
                ptr::null(),
                &GUID_DEVCLASS_BATTERY,
                idx,
                &mut iface,
            );
            if ok == 0 {
                break;
            }

            let mut required: u32 = 0;
            SetupDiGetDeviceInterfaceDetailW(
                hdev,
                &iface,
                ptr::null_mut(),
                0,
                &mut required,
                ptr::null_mut(),
            );
            if required == 0 {
                continue;
            }

            let mut buf = vec![0u8; required as usize];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;

            let got = SetupDiGetDeviceInterfaceDetailW(
                hdev,
                &iface,
                detail,
                required,
                &mut required,
                ptr::null_mut(),
            );
            if got == 0 {
                continue;
            }

            let path_ptr = (*detail).DevicePath.as_ptr();
            let handle = CreateFileW(
                path_ptr,
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE || handle.is_null() {
                continue;
            }

            let mut wait_timeout: u32 = 0;
            let mut battery_tag: u32 = 0;
            let mut bytes_returned: u32 = 0;

            let tag_ok = DeviceIoControl(
                handle,
                IOCTL_BATTERY_QUERY_TAG,
                (&mut wait_timeout as *mut u32).cast::<c_void>(),
                size_of::<u32>() as u32,
                (&mut battery_tag as *mut u32).cast::<c_void>(),
                size_of::<u32>() as u32,
                &mut bytes_returned,
                ptr::null_mut(),
            );

            if tag_ok != 0 && battery_tag != 0 {
                let bqi = BATTERY_QUERY_INFORMATION {
                    BatteryTag: battery_tag,
                    InformationLevel: BATTERY_INFORMATION_LEVEL_VALUE,
                    AtRate: 0,
                };
                let mut bi: BATTERY_INFORMATION = std::mem::zeroed();
                let info_ok = DeviceIoControl(
                    handle,
                    IOCTL_BATTERY_QUERY_INFORMATION,
                    (&bqi as *const BATTERY_QUERY_INFORMATION).cast::<c_void>(),
                    size_of::<BATTERY_QUERY_INFORMATION>() as u32,
                    (&mut bi as *mut BATTERY_INFORMATION).cast::<c_void>(),
                    size_of::<BATTERY_INFORMATION>() as u32,
                    &mut bytes_returned,
                    ptr::null_mut(),
                );

                let bws = BATTERY_WAIT_STATUS {
                    BatteryTag: battery_tag,
                    Timeout: 0,
                    PowerState: 0,
                    LowCapacity: 0,
                    HighCapacity: 0,
                };
                let mut bs: BATTERY_STATUS = std::mem::zeroed();
                let status_ok = DeviceIoControl(
                    handle,
                    IOCTL_BATTERY_QUERY_STATUS,
                    (&bws as *const BATTERY_WAIT_STATUS).cast::<c_void>(),
                    size_of::<BATTERY_WAIT_STATUS>() as u32,
                    (&mut bs as *mut BATTERY_STATUS).cast::<c_void>(),
                    size_of::<BATTERY_STATUS>() as u32,
                    &mut bytes_returned,
                    ptr::null_mut(),
                );

                if info_ok != 0 || status_ok != 0 {
                    let design = if info_ok != 0 && bi.DesignedCapacity > 0 {
                        Some(bi.DesignedCapacity)
                    } else {
                        None
                    };
                    let full = if info_ok != 0 && bi.FullChargedCapacity > 0 {
                        Some(bi.FullChargedCapacity)
                    } else {
                        None
                    };
                    let (charging, discharging, remaining, rate_mw, voltage_mv) = if status_ok != 0
                    {
                        let r = if bs.Rate as u32 != BATTERY_UNKNOWN_RATE && bs.Rate != 0 {
                            Some(bs.Rate)
                        } else {
                            None
                        };
                        let v = if bs.Voltage != BATTERY_UNKNOWN_VOLTAGE && bs.Voltage > 0 {
                            Some(bs.Voltage)
                        } else {
                            None
                        };
                        let rem = if bs.Capacity > 0 {
                            Some(bs.Capacity)
                        } else {
                            None
                        };
                        let chg = (bs.PowerState & BATTERY_CHARGING) != 0;
                        let dis = (bs.PowerState & BATTERY_DISCHARGING) != 0
                            && (bs.PowerState & BATTERY_POWER_ON_LINE) == 0;
                        (chg, dis, rem, r, v)
                    } else {
                        (false, false, None, None, None)
                    };

                    result = Some(BatteryTelemetry {
                        present: true,
                        charging,
                        discharging,
                        rate_mw,
                        remaining_mwh: remaining,
                        full_charge_mwh: full,
                        design_capacity_mwh: design,
                        wear_percent: compute_wear_percent(full, design),
                        voltage_mv,
                        source: Some("ioctl".to_string()),
                    });
                }
            }

            CloseHandle(handle);
            if result.is_some() {
                break;
            }
        }

        SetupDiDestroyDeviceInfoList(hdev);
        result
    }
}

fn read_via_power_info() -> BatteryTelemetry {
    let mut state: SYSTEM_BATTERY_STATE = unsafe { std::mem::zeroed() };
    let status = unsafe {
        CallNtPowerInformation(
            SYSTEM_BATTERY_STATE_LEVEL,
            ptr::null(),
            0,
            (&mut state as *mut SYSTEM_BATTERY_STATE).cast(),
            size_of::<SYSTEM_BATTERY_STATE>() as u32,
        )
    };

    if status != 0 || state.BatteryPresent == 0 {
        return BatteryTelemetry::default();
    }

    BatteryTelemetry {
        present: true,
        charging: state.Charging != 0,
        discharging: state.Discharging != 0,
        rate_mw: if state.Rate != 0 {
            Some(state.Rate as i32)
        } else {
            None
        },
        remaining_mwh: if state.RemainingCapacity > 0 {
            Some(state.RemainingCapacity)
        } else {
            None
        },
        full_charge_mwh: if state.MaxCapacity > 0 {
            Some(state.MaxCapacity)
        } else {
            None
        },
        design_capacity_mwh: None,
        wear_percent: None,
        voltage_mv: None,
        source: Some("power_info".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wear_calculation_clamps_properly() {
        assert_eq!(compute_wear_percent(Some(42_000), Some(50_000)), Some(16.0));
        assert_eq!(compute_wear_percent(Some(52_000), Some(50_000)), Some(0.0));
        assert_eq!(compute_wear_percent(None, Some(50_000)), None);
        assert_eq!(compute_wear_percent(Some(40_000), Some(0)), None);
    }
}
