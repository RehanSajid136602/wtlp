use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::{Result, WtlpError};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SettingRecord {
    pub key: String,
    pub label: String,
    pub subgroup_guid: String,
    pub setting_guid: String,
    pub ac_value: Option<u32>,
    pub dc_value: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SchemeSnapshot {
    pub version: u32,
    pub captured_at: DateTime<Utc>,
    /// Original active Windows power scheme GUID prior to `wtlp` making changes.
    pub original_scheme_guid: String,
    /// Dedicated managed power scheme GUID created by `wtlp` (if created).
    pub managed_scheme_guid: Option<String>,
    /// Captured values from the original scheme for complete restore capability.
    pub settings: Vec<SettingRecord>,
}

impl SchemeSnapshot {
    pub const CURRENT_VERSION: u32 = 1;
}

/// Manages atomic persistence of original Windows power scheme snapshots.
#[derive(Debug, Clone)]
pub struct SnapshotStore {
    dir: PathBuf,
}

impl SnapshotStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn active_snapshot_path(&self) -> PathBuf {
        self.dir.join("original.json")
    }

    pub fn exists(&self) -> bool {
        self.active_snapshot_path().exists()
    }

    pub fn load(&self) -> Result<Option<SchemeSnapshot>> {
        let path = self.active_snapshot_path();
        if !path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&path).map_err(|e| {
            WtlpError::Snapshot(format!("failed to read snapshot `{}`: {e}", path.display()))
        })?;
        let snap: SchemeSnapshot = serde_json::from_str(&raw)?;
        Ok(Some(snap))
    }

    /// Atomically writes a snapshot by writing to a temp file, syncing, and renaming.
    pub fn save_atomic(&self, snapshot: &SchemeSnapshot) -> Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let target = self.active_snapshot_path();
        let tmp = self.dir.join(format!("original.json.tmp.{}", std::process::id()));
        let bytes = serde_json::to_vec_pretty(snapshot)?;

        {
            let mut f = File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
        }

        // Replace target atomically on Windows (rename over existing file can fail, so remove backup path or use temp swap).
        let backup = self.dir.join("original.json.bak");
        if target.exists() {
            let _ = fs::remove_file(&backup);
            fs::rename(&target, &backup)?;
        }
        match fs::rename(&tmp, &target) {
            Ok(()) => {
                let _ = fs::remove_file(&backup);
                Ok(target)
            }
            Err(e) => {
                // Attempt rollback of previous snapshot on failure.
                if backup.exists() {
                    let _ = fs::rename(&backup, &target);
                }
                let _ = fs::remove_file(&tmp);
                Err(WtlpError::Snapshot(format!(
                    "atomic snapshot commit failed: {e}"
                )))
            }
        }
    }

    /// Saves a timestamped archive copy before removing the active snapshot.
    pub fn archive_and_clear(&self) -> Result<Option<PathBuf>> {
        let target = self.active_snapshot_path();
        if !target.exists() {
            return Ok(None);
        }
        let ts = Utc::now().format("%Y%m%dT%H%M%SZ");
        let archived = self.dir.join(format!("reverted-{ts}.json"));
        fs::rename(&target, &archived)?;
        Ok(Some(archived))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_save_load_and_archive() {
        let dir = std::env::temp_dir().join(format!("wtlp-snap-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let store = SnapshotStore::new(dir.clone());
        assert!(!store.exists());
        assert!(store.load().unwrap().is_none());

        let snap = SchemeSnapshot {
            version: SchemeSnapshot::CURRENT_VERSION,
            captured_at: Utc::now(),
            original_scheme_guid: "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
            managed_scheme_guid: Some("11111111-2222-3333-4444-555555555555".to_string()),
            settings: vec![SettingRecord {
                key: "cpu_epp".to_string(),
                label: "CPU EPP (PERFEPP)".to_string(),
                subgroup_guid: "54533251-82be-4824-96c1-47b60b740d00".to_string(),
                setting_guid: "36687f9e-e3a5-4dbf-b1dc-15eb381c6863".to_string(),
                ac_value: Some(50),
                dc_value: Some(60),
            }],
        };

        store.save_atomic(&snap).expect("save atomic");
        assert!(store.exists());
        let loaded = store.load().unwrap().expect("snapshot present");
        assert_eq!(loaded.original_scheme_guid, snap.original_scheme_guid);
        assert_eq!(loaded.managed_scheme_guid, snap.managed_scheme_guid);
        assert_eq!(loaded.settings, snap.settings);

        let archived = store.archive_and_clear().unwrap().expect("archived");
        assert!(archived.exists());
        assert!(!store.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
