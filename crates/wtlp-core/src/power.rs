use std::ptr;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, LocalFree};
use windows_sys::Win32::System::Power::{
    GetSystemPowerStatus, PowerDeleteScheme, PowerDuplicateScheme, PowerGetActiveScheme,
    PowerReadACValueIndex, PowerReadDCValueIndex, PowerSetActiveScheme, PowerWriteACValueIndex,
    PowerWriteDCValueIndex, PowerWriteFriendlyName, SYSTEM_POWER_STATUS,
};

use crate::config::{Config, ProfileKind};
use crate::error::{Result, WtlpError};
use crate::guids::{self, PowerSettingSpec, MANAGED_SETTINGS};
use crate::snapshot::{SchemeSnapshot, SettingRecord, SnapshotStore};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct SystemPowerStatus {
    /// `Some(true)` = AC online, `Some(false)` = on battery, `None` = unknown.
    pub on_ac: Option<bool>,
    /// Battery charge percentage `0..=100` if present.
    pub battery_percent: Option<u8>,
    /// True if the system is actively charging.
    pub charging: bool,
    /// Estimated remaining battery life in seconds, if known.
    pub battery_life_seconds: Option<u32>,
    /// Windows battery saver flag.
    pub battery_saver: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedChange {
    pub key: String,
    pub label: String,
    pub subgroup_guid: String,
    pub setting_guid: String,
    pub rail: String,
    pub previous_value: Option<u32>,
    pub new_value: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyReport {
    pub dry_run: bool,
    pub profile: ProfileKind,
    pub original_scheme_guid: String,
    pub target_scheme_guid: String,
    pub created_managed_scheme: bool,
    pub snapshot_created: bool,
    pub changes: Vec<PlannedChange>,
}

/// Abstraction over `powrprof.dll` so snapshot/apply/revert logic is unit-testable
/// without mutating host power plans.
pub trait PowerPlanBackend {
    fn get_active_scheme(&self) -> Result<GUID>;
    fn duplicate_scheme(&self, source: &GUID) -> Result<GUID>;
    fn set_friendly_name(&self, scheme: &GUID, name: &str) -> Result<()>;
    fn set_active_scheme(&self, scheme: &GUID) -> Result<()>;
    fn delete_scheme(&self, scheme: &GUID) -> Result<()>;
    fn read_ac_value(&self, scheme: &GUID, subgroup: &GUID, setting: &GUID) -> Result<Option<u32>>;
    fn read_dc_value(&self, scheme: &GUID, subgroup: &GUID, setting: &GUID) -> Result<Option<u32>>;
    fn write_ac_value(
        &self,
        scheme: &GUID,
        subgroup: &GUID,
        setting: &GUID,
        value: u32,
    ) -> Result<()>;
    fn write_dc_value(
        &self,
        scheme: &GUID,
        subgroup: &GUID,
        setting: &GUID,
        value: u32,
    ) -> Result<()>;
}

/// Real `powrprof.dll` backend.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemPowerBackend;

/// RAII guard for `LocalFree`-allocated pointers returned by Win32 power APIs.
struct LocalAllocGuard<T>(*mut T);

impl<T> Drop for LocalAllocGuard<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                LocalFree(self.0.cast());
            }
        }
    }
}

impl PowerPlanBackend for SystemPowerBackend {
    fn get_active_scheme(&self) -> Result<GUID> {
        let mut raw: *mut GUID = ptr::null_mut();
        let rc = unsafe { PowerGetActiveScheme(ptr::null_mut(), &mut raw) };
        if rc != ERROR_SUCCESS {
            return Err(WtlpError::win32("PowerGetActiveScheme", rc));
        }
        let _guard = LocalAllocGuard(raw);
        if raw.is_null() {
            return Err(WtlpError::Win32 {
                api: "PowerGetActiveScheme",
                code: rc,
                message: "returned null GUID pointer".to_string(),
            });
        }
        Ok(unsafe { *raw })
    }

    fn duplicate_scheme(&self, source: &GUID) -> Result<GUID> {
        let mut raw: *mut GUID = ptr::null_mut();
        let rc = unsafe { PowerDuplicateScheme(ptr::null_mut(), source, &mut raw) };
        if rc != ERROR_SUCCESS {
            return Err(WtlpError::win32("PowerDuplicateScheme", rc));
        }
        let _guard = LocalAllocGuard(raw);
        if raw.is_null() {
            return Err(WtlpError::Win32 {
                api: "PowerDuplicateScheme",
                code: rc,
                message: "returned null GUID pointer".to_string(),
            });
        }
        Ok(unsafe { *raw })
    }

    fn set_friendly_name(&self, scheme: &GUID, name: &str) -> Result<()> {
        let mut wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let byte_len = (wide.len() * std::mem::size_of::<u16>()) as u32;
        let rc = unsafe {
            PowerWriteFriendlyName(
                ptr::null_mut(),
                scheme,
                ptr::null(),
                ptr::null(),
                wide.as_mut_ptr().cast(),
                byte_len,
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(WtlpError::win32("PowerWriteFriendlyName", rc));
        }
        Ok(())
    }

    fn set_active_scheme(&self, scheme: &GUID) -> Result<()> {
        let rc = unsafe { PowerSetActiveScheme(ptr::null_mut(), scheme) };
        if rc != ERROR_SUCCESS {
            return Err(WtlpError::win32("PowerSetActiveScheme", rc));
        }
        Ok(())
    }

    fn delete_scheme(&self, scheme: &GUID) -> Result<()> {
        let rc = unsafe { PowerDeleteScheme(ptr::null_mut(), scheme) };
        if rc != ERROR_SUCCESS && rc != ERROR_FILE_NOT_FOUND {
            return Err(WtlpError::win32("PowerDeleteScheme", rc));
        }
        Ok(())
    }

    fn read_ac_value(&self, scheme: &GUID, subgroup: &GUID, setting: &GUID) -> Result<Option<u32>> {
        let mut value: u32 = 0;
        let rc = unsafe { PowerReadACValueIndex(ptr::null_mut(), scheme, subgroup, setting, &mut value) };
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if rc != ERROR_SUCCESS {
            return Err(WtlpError::win32("PowerReadACValueIndex", rc));
        }
        Ok(Some(value))
    }

    fn read_dc_value(&self, scheme: &GUID, subgroup: &GUID, setting: &GUID) -> Result<Option<u32>> {
        let mut value: u32 = 0;
        let rc = unsafe { PowerReadDCValueIndex(ptr::null_mut(), scheme, subgroup, setting, &mut value) };
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if rc != ERROR_SUCCESS {
            return Err(WtlpError::win32("PowerReadDCValueIndex", rc));
        }
        Ok(Some(value))
    }

    fn write_ac_value(
        &self,
        scheme: &GUID,
        subgroup: &GUID,
        setting: &GUID,
        value: u32,
    ) -> Result<()> {
        let rc =
            unsafe { PowerWriteACValueIndex(ptr::null_mut(), scheme, subgroup, setting, value) };
        if rc != ERROR_SUCCESS {
            return Err(WtlpError::win32("PowerWriteACValueIndex", rc));
        }
        Ok(())
    }

    fn write_dc_value(
        &self,
        scheme: &GUID,
        subgroup: &GUID,
        setting: &GUID,
        value: u32,
    ) -> Result<()> {
        let rc =
            unsafe { PowerWriteDCValueIndex(ptr::null_mut(), scheme, subgroup, setting, value) };
        if rc != ERROR_SUCCESS {
            return Err(WtlpError::win32("PowerWriteDCValueIndex", rc));
        }
        Ok(())
    }
}

pub fn get_active_scheme() -> Result<GUID> {
    SystemPowerBackend.get_active_scheme()
}

/// Neutralizes the Windows 11 Power Mode overlay slider to Balanced (`00000000-...`)
/// via runtime `GetProcAddress("PowerSetActiveOverlayScheme")` in `powrprof.dll`.
/// Never fails at link time or hard-crashes if unavailable on a Windows build.
pub fn neutralize_power_overlay() -> Result<()> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress, LoadLibraryA};

    type PowerSetActiveOverlaySchemeFn = unsafe extern "system" fn(*const GUID) -> u32;

    let dll = b"powrprof.dll\0";
    let sym = b"PowerSetActiveOverlayScheme\0";
    unsafe {
        let module = {
            let h = GetModuleHandleA(dll.as_ptr());
            if h.is_null() {
                LoadLibraryA(dll.as_ptr())
            } else {
                h
            }
        };
        if module.is_null() {
            return Err(WtlpError::Unsupported("powrprof.dll could not be loaded".to_string()));
        }
        let Some(proc_addr) = GetProcAddress(module, sym.as_ptr()) else {
            return Err(WtlpError::Unsupported(
                "PowerSetActiveOverlayScheme export not found in powrprof.dll".to_string(),
            ));
        };
        let func: PowerSetActiveOverlaySchemeFn = std::mem::transmute(proc_addr);
        let rc = func(&guids::OVERLAY_BALANCED);
        if rc != ERROR_SUCCESS {
            return Err(WtlpError::win32("PowerSetActiveOverlayScheme", rc));
        }
    }
    Ok(())
}

pub fn get_power_status() -> Result<SystemPowerStatus> {
    let mut sps: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetSystemPowerStatus(&mut sps) };
    if ok == 0 {
        let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
        return Err(WtlpError::win32("GetSystemPowerStatus", code));
    }
    let on_ac = match sps.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let battery_percent = if sps.BatteryLifePercent <= 100 {
        Some(sps.BatteryLifePercent)
    } else {
        None
    };
    let charging = (sps.BatteryFlag & 8) != 0;
    let battery_life_seconds = if sps.BatteryLifeTime != u32::MAX {
        Some(sps.BatteryLifeTime)
    } else {
        None
    };
    let battery_saver = sps.SystemStatusFlag != 0;

    Ok(SystemPowerStatus {
        on_ac,
        battery_percent,
        charging,
        battery_life_seconds,
        battery_saver,
    })
}

pub fn read_scheme_snapshot(
    backend: &dyn PowerPlanBackend,
    scheme: &GUID,
) -> Result<Vec<SettingRecord>> {
    let mut records = Vec::with_capacity(MANAGED_SETTINGS.len());
    for spec in MANAGED_SETTINGS {
        let ac_value = backend.read_ac_value(scheme, &spec.subgroup, &spec.setting)?;
        let dc_value = backend.read_dc_value(scheme, &spec.subgroup, &spec.setting)?;
        records.push(SettingRecord {
            key: spec.key.to_string(),
            label: spec.label.to_string(),
            subgroup_guid: guids::guid_to_string(&spec.subgroup),
            setting_guid: guids::guid_to_string(&spec.setting),
            ac_value,
            dc_value,
        });
    }
    Ok(records)
}

fn find_spec(key: &str) -> Option<&'static PowerSettingSpec> {
    MANAGED_SETTINGS.iter().find(|s| s.key == key)
}

/// Applies a profile to the dedicated `wtlp Managed` Windows power plan.
///
/// Safety guarantees:
/// 1. Never overwrites the stock Balanced (or original user) scheme directly.
/// 2. Persists an atomic snapshot of the original active scheme **before** writing any value.
/// 3. In `dry_run` mode, performs reads only and makes zero mutations.
pub fn apply_profile(
    backend: &dyn PowerPlanBackend,
    store: &SnapshotStore,
    config: &Config,
    profile: ProfileKind,
    dry_run: bool,
) -> Result<ApplyReport> {
    config.validate()?;
    let active_guid = backend.get_active_scheme()?;
    let existing_snap = store.load()?;

    let original_scheme_guid = existing_snap
        .as_ref()
        .map(|s| s.original_scheme_guid.clone())
        .unwrap_or_else(|| guids::guid_to_string(&active_guid));

    let base_scheme = match config.general.base_scheme_guid.as_deref() {
        Some(s) => guids::parse_guid(s)?,
        None => guids::SCHEME_BALANCED,
    };

    let (target_guid, created_managed_scheme, snapshot_created) = match existing_snap {
        Some(ref snap) => {
            if let Some(ref managed_str) = snap.managed_scheme_guid {
                (guids::parse_guid(managed_str)?, false, false)
            } else if dry_run {
                (base_scheme, true, true)
            } else {
                let new_guid = backend.duplicate_scheme(&base_scheme)?;
                backend.set_friendly_name(&new_guid, &config.general.managed_scheme_name)?;
                let mut updated = snap.clone();
                updated.managed_scheme_guid = Some(guids::guid_to_string(&new_guid));
                store.save_atomic(&updated)?;
                (new_guid, true, false)
            }
        }
        None => {
            if dry_run {
                (base_scheme, true, true)
            } else {
                // Capture atomic backup BEFORE creating or modifying any scheme.
                let original_records = read_scheme_snapshot(backend, &active_guid)?;
                let new_guid = backend.duplicate_scheme(&base_scheme)?;
                backend.set_friendly_name(&new_guid, &config.general.managed_scheme_name)?;
                let snap = SchemeSnapshot {
                    version: SchemeSnapshot::CURRENT_VERSION,
                    captured_at: Utc::now(),
                    original_scheme_guid: original_scheme_guid.clone(),
                    managed_scheme_guid: Some(guids::guid_to_string(&new_guid)),
                    settings: original_records,
                };
                store.save_atomic(&snap)?;
                (new_guid, true, true)
            }
        }
    };

    let settings = config.profile(profile);
    let pairs = settings.configured_pairs();
    let is_dc = profile.is_dc();
    let rail = if is_dc { "DC" } else { "AC" }.to_string();
    let mut changes = Vec::with_capacity(pairs.len());

    for (key, new_value) in pairs {
        let Some(spec) = find_spec(key) else {
            continue;
        };
        let previous_value = if is_dc {
            backend.read_dc_value(&target_guid, &spec.subgroup, &spec.setting)?
        } else {
            backend.read_ac_value(&target_guid, &spec.subgroup, &spec.setting)?
        };
        changes.push(PlannedChange {
            key: spec.key.to_string(),
            label: spec.label.to_string(),
            subgroup_guid: guids::guid_to_string(&spec.subgroup),
            setting_guid: guids::guid_to_string(&spec.setting),
            rail: rail.clone(),
            previous_value,
            new_value,
        });

        if !dry_run {
            if is_dc {
                backend.write_dc_value(&target_guid, &spec.subgroup, &spec.setting, new_value)?;
            } else {
                backend.write_ac_value(&target_guid, &spec.subgroup, &spec.setting, new_value)?;
            }
        }
    }

    if !dry_run {
        backend.set_active_scheme(&target_guid)?;
    }

    Ok(ApplyReport {
        dry_run,
        profile,
        original_scheme_guid,
        target_scheme_guid: guids::guid_to_string(&target_guid),
        created_managed_scheme,
        snapshot_created,
        changes,
    })
}

/// Restores the original active Windows power scheme from the saved snapshot and
/// removes the dedicated `wtlp Managed` plan (if one was created and is distinct).
pub fn revert_to_snapshot(
    backend: &dyn PowerPlanBackend,
    store: &SnapshotStore,
    dry_run: bool,
) -> Result<Option<SchemeSnapshot>> {
    let Some(snap) = store.load()? else {
        return Ok(None);
    };

    let original_guid = guids::parse_guid(&snap.original_scheme_guid)?;
    if !dry_run {
        backend.set_active_scheme(&original_guid)?;
        if let Some(ref managed_str) = snap.managed_scheme_guid {
            let managed_guid = guids::parse_guid(managed_str)?;
            if !guids::guids_equal(&managed_guid, &original_guid) {
                backend.delete_scheme(&managed_guid)?;
            }
        }
        store.archive_and_clear()?;
    }

    Ok(Some(snap))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct MockBackend {
        active: Mutex<GUID>,
        names: Mutex<HashMap<String, String>>,
        values: Mutex<HashMap<(String, String, String, bool), u32>>,
        next_id: Mutex<u32>,
        deleted: Mutex<Vec<String>>,
    }

    impl MockBackend {
        fn new(initial: GUID) -> Self {
            Self {
                active: Mutex::new(initial),
                names: Mutex::new(HashMap::new()),
                values: Mutex::new(HashMap::new()),
                next_id: Mutex::new(1),
                deleted: Mutex::new(Vec::new()),
            }
        }
    }

    impl PowerPlanBackend for MockBackend {
        fn get_active_scheme(&self) -> Result<GUID> {
            Ok(*self.active.lock().unwrap())
        }

        fn duplicate_scheme(&self, _source: &GUID) -> Result<GUID> {
            let mut n = self.next_id.lock().unwrap();
            let id = *n;
            *n += 1;
            Ok(GUID {
                data1: 0xdead_0000 + id,
                data2: 0,
                data3: 0,
                data4: [0, 0, 0, 0, 0, 0, 0, id as u8],
            })
        }

        fn set_friendly_name(&self, scheme: &GUID, name: &str) -> Result<()> {
            self.names
                .lock()
                .unwrap()
                .insert(guids::guid_to_string(scheme), name.to_string());
            Ok(())
        }

        fn set_active_scheme(&self, scheme: &GUID) -> Result<()> {
            *self.active.lock().unwrap() = *scheme;
            Ok(())
        }

        fn delete_scheme(&self, scheme: &GUID) -> Result<()> {
            self.deleted
                .lock()
                .unwrap()
                .push(guids::guid_to_string(scheme));
            Ok(())
        }

        fn read_ac_value(
            &self,
            scheme: &GUID,
            subgroup: &GUID,
            setting: &GUID,
        ) -> Result<Option<u32>> {
            Ok(self
                .values
                .lock()
                .unwrap()
                .get(&(
                    guids::guid_to_string(scheme),
                    guids::guid_to_string(subgroup),
                    guids::guid_to_string(setting),
                    false,
                ))
                .copied())
        }

        fn read_dc_value(
            &self,
            scheme: &GUID,
            subgroup: &GUID,
            setting: &GUID,
        ) -> Result<Option<u32>> {
            Ok(self
                .values
                .lock()
                .unwrap()
                .get(&(
                    guids::guid_to_string(scheme),
                    guids::guid_to_string(subgroup),
                    guids::guid_to_string(setting),
                    true,
                ))
                .copied())
        }

        fn write_ac_value(
            &self,
            scheme: &GUID,
            subgroup: &GUID,
            setting: &GUID,
            value: u32,
        ) -> Result<()> {
            self.values.lock().unwrap().insert(
                (
                    guids::guid_to_string(scheme),
                    guids::guid_to_string(subgroup),
                    guids::guid_to_string(setting),
                    false,
                ),
                value,
            );
            Ok(())
        }

        fn write_dc_value(
            &self,
            scheme: &GUID,
            subgroup: &GUID,
            setting: &GUID,
            value: u32,
        ) -> Result<()> {
            self.values.lock().unwrap().insert(
                (
                    guids::guid_to_string(scheme),
                    guids::guid_to_string(subgroup),
                    guids::guid_to_string(setting),
                    true,
                ),
                value,
            );
            Ok(())
        }
    }

    #[test]
    fn apply_dry_run_does_not_mutate_or_create_snapshot() {
        let dir = std::env::temp_dir().join(format!("wtlp-apply-dry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = SnapshotStore::new(dir.clone());
        let backend = MockBackend::new(guids::SCHEME_BALANCED);
        let cfg = Config::default();

        let report = apply_profile(&backend, &store, &cfg, ProfileKind::Bat, true).unwrap();
        assert!(report.dry_run);
        assert!(report.created_managed_scheme);
        assert!(!store.exists());
        assert!(guids::guids_equal(
            &backend.get_active_scheme().unwrap(),
            &guids::SCHEME_BALANCED
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_then_revert_preserves_original_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!("wtlp-apply-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = SnapshotStore::new(dir.clone());
        let backend = MockBackend::new(guids::SCHEME_BALANCED);
        let cfg = Config::default();

        // Seed an original value on Balanced.
        backend
            .write_ac_value(
                &guids::SCHEME_BALANCED,
                &guids::SUB_PROCESSOR,
                &guids::SETTING_PERFEPP,
                50,
            )
            .unwrap();

        let report = apply_profile(&backend, &store, &cfg, ProfileKind::Ac, false).unwrap();
        assert!(!report.dry_run);
        assert!(store.exists());
        assert_ne!(
            guids::guid_to_string(&backend.get_active_scheme().unwrap()),
            guids::guid_to_string(&guids::SCHEME_BALANCED)
        );
        // Stock Balanced must remain untouched.
        assert_eq!(
            backend
                .read_ac_value(
                    &guids::SCHEME_BALANCED,
                    &guids::SUB_PROCESSOR,
                    &guids::SETTING_PERFEPP
                )
                .unwrap(),
            Some(50)
        );

        let reverted = revert_to_snapshot(&backend, &store, false)
            .unwrap()
            .expect("snapshot reverted");
        assert_eq!(
            reverted.original_scheme_guid,
            guids::guid_to_string(&guids::SCHEME_BALANCED)
        );
        assert!(guids::guids_equal(
            &backend.get_active_scheme().unwrap(),
            &guids::SCHEME_BALANCED
        ));
        assert!(!store.exists());
        assert_eq!(backend.deleted.lock().unwrap().len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
