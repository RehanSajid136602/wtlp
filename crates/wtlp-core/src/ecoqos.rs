//! EcoQoS background process throttling via `SetProcessInformation`
//! (`ProcessPowerThrottling` / `PROCESS_POWER_THROTTLING_STATE`).
//! Pure user-mode, reversible, allow/deny list driven.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{CloseHandle, FALSE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, ProcessPowerThrottling, SetProcessInformation,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_STATE, PROCESS_SET_INFORMATION,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EcoQosConfig {
    /// Enable EcoQoS throttling when running on battery.
    pub enabled_on_battery: bool,
    /// Process executable names (case-insensitive) to throttle on battery.
    pub throttle_processes: Vec<String>,
    /// Process executable names (case-insensitive) never to throttle.
    pub allowlist: Vec<String>,
}

impl EcoQosConfig {
    pub fn should_throttle(&self, exe_name: &str) -> bool {
        let lower = exe_name.to_ascii_lowercase();
        if self
            .allowlist
            .iter()
            .any(|a| a.to_ascii_lowercase() == lower)
        {
            return false;
        }
        self.throttle_processes
            .iter()
            .any(|t| t.to_ascii_lowercase() == lower)
    }
}

/// Tracks PIDs throttled by `wtlp` so every change can be cleanly reverted on AC / `wtlp revert`.
#[derive(Debug, Default)]
pub struct EcoQosTracker {
    throttled_pids: HashSet<u32>,
}

impl EcoQosTracker {
    pub fn throttled_count(&self) -> usize {
        self.throttled_pids.len()
    }

    /// Scans running processes and enables EcoQoS for matching targets. Returns count newly throttled.
    pub fn apply(&mut self, cfg: &EcoQosConfig) -> usize {
        if !cfg.enabled_on_battery || cfg.throttle_processes.is_empty() {
            return 0;
        }
        let mut applied = 0usize;
        for (pid, name) in list_processes() {
            if cfg.should_throttle(&name)
                && set_process_ecoqos(pid, true).is_ok()
                && self.throttled_pids.insert(pid)
            {
                applied += 1;
            }
        }
        applied
    }

    /// Clears EcoQoS on every PID previously throttled by this tracker.
    pub fn restore_all(&mut self) -> usize {
        let mut restored = 0usize;
        for pid in self.throttled_pids.drain() {
            if set_process_ecoqos(pid, false).is_ok() {
                restored += 1;
            }
        }
        restored
    }
}

/// Enumerates `(pid, exe_name)` via `CreateToolhelp32Snapshot`.
pub fn list_processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                out.push((entry.th32ProcessID, name));
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out
}

/// Applies or clears `PROCESS_POWER_THROTTLING_EXECUTION_SPEED` (EcoQoS) for a single PID.
pub fn set_process_ecoqos(pid: u32, enable: bool) -> crate::error::Result<()> {
    let handle = unsafe { OpenProcess(PROCESS_SET_INFORMATION, FALSE, pid) };
    if handle.is_null() {
        let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
        return Err(crate::error::WtlpError::win32("OpenProcess", code));
    }

    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if enable {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };

    let ok = unsafe {
        SetProcessInformation(
            handle,
            ProcessPowerThrottling,
            (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    };
    let code = if ok == FALSE {
        unsafe { windows_sys::Win32::Foundation::GetLastError() }
    } else {
        0
    };
    unsafe {
        CloseHandle(handle);
    }
    if ok == FALSE {
        return Err(crate::error::WtlpError::win32("SetProcessInformation", code));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_takes_precedence_over_throttle_list() {
        let cfg = EcoQosConfig {
            enabled_on_battery: true,
            throttle_processes: vec!["OneDrive.exe".into(), "cargo.exe".into()],
            allowlist: vec!["cargo.exe".into()],
        };
        assert!(cfg.should_throttle("onedrive.exe"));
        assert!(!cfg.should_throttle("cargo.exe"));
        assert!(!cfg.should_throttle("explorer.exe"));
    }
}
