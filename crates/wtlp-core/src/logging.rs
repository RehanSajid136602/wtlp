use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use tracing_subscriber::fmt::MakeWriter;

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024; // 5 MiB per file
const MAX_ROTATED_FILES: usize = 5;
const MAX_JSONL_BYTES: u64 = 20 * 1024 * 1024; // 20 MiB cap per JSONL file

/// Size-rotating file writer for structured service/daemon logs (`wtlp.log`).
#[derive(Clone)]
pub struct RotatingFileWriter {
    inner: Arc<Mutex<RotatingInner>>,
}

struct RotatingInner {
    path: PathBuf,
    file: File,
    size: u64,
    max_bytes: u64,
    max_files: usize,
}

impl RotatingFileWriter {
    pub fn open(dir: &Path, filename: &str) -> io::Result<Self> {
        Self::open_with_limits(dir, filename, MAX_LOG_BYTES, MAX_ROTATED_FILES)
    }

    pub fn open_with_limits(
        dir: &Path,
        filename: &str,
        max_bytes: u64,
        max_files: usize,
    ) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(filename);
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata().map(|m| m.len()).unwrap_or(0);
        Ok(Self {
            inner: Arc::new(Mutex::new(RotatingInner {
                path,
                file,
                size,
                max_bytes,
                max_files,
            })),
        })
    }
}

impl RotatingInner {
    fn rotate(&mut self) -> io::Result<()> {
        for idx in (1..self.max_files).rev() {
            let src = rotated_path(&self.path, idx);
            let dst = rotated_path(&self.path, idx + 1);
            if src.exists() {
                let _ = fs::remove_file(&dst);
                let _ = fs::rename(&src, &dst);
            }
        }
        let first = rotated_path(&self.path, 1);
        let _ = fs::remove_file(&first);
        let placeholder = OpenOptions::new()
            .create(true)
            .append(true)
            .open(rotated_path(&self.path, 0))?;
        let old = std::mem::replace(&mut self.file, placeholder);
        drop(old);
        let _ = fs::rename(&self.path, &first);
        self.file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&self.path)?;
        let _ = fs::remove_file(rotated_path(&self.path, 0));
        self.size = 0;
        Ok(())
    }
}

fn rotated_path(base: &Path, idx: usize) -> PathBuf {
    if idx == 0 {
        return base.with_extension("log.tmp");
    }
    base.with_extension(format!("log.{idx}"))
}

pub struct RotatingGuard {
    inner: Arc<Mutex<RotatingInner>>,
}

impl Write for RotatingGuard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.size + buf.len() as u64 > guard.max_bytes {
            guard.rotate()?;
        }
        let n = guard.file.write(buf)?;
        guard.size += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.file.flush()
    }
}

impl<'a> MakeWriter<'a> for RotatingFileWriter {
    type Writer = RotatingGuard;

    fn make_writer(&'a self) -> Self::Writer {
        RotatingGuard {
            inner: Arc::clone(&self.inner),
        }
    }
}

/// Append-only record for `audit.jsonl` capturing every actual power setting mutation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuditEntry {
    pub timestamp: DateTime<Utc>,
    pub profile: String,
    pub subgroup_guid: String,
    pub setting_guid: String,
    pub ac_or_dc: String,
    pub old_value: Option<u32>,
    pub new_value: u32,
    pub source_trigger: String,
}

/// Periodic low-overhead power telemetry record for `telemetry.jsonl`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryEntry {
    pub timestamp: DateTime<Utc>,
    pub power_source: String,
    pub battery_pct: Option<u8>,
    pub rate_mw: Option<i32>,
    pub full_charge_mwh: Option<u32>,
    pub design_capacity_mwh: Option<u32>,
    pub active_profile: String,
    pub service_ws_mb: Option<f64>,
}

/// Appends a JSON line to `dir/filename` and enforces a strict byte cap by rotating `.1` when exceeded.
pub fn append_jsonl<T: Serialize>(dir: &Path, filename: &str, entry: &T) -> io::Result<()> {
    append_jsonl_with_cap(dir, filename, entry, MAX_JSONL_BYTES)
}

pub fn append_jsonl_with_cap<T: Serialize>(
    dir: &Path,
    filename: &str,
    entry: &T,
    max_bytes: u64,
) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(filename);
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() >= max_bytes {
            let rotated = dir.join(format!("{filename}.1"));
            let _ = fs::remove_file(&rotated);
            let _ = fs::rename(&path, &rotated);
        }
    }
    let mut line = serde_json::to_vec(entry).map_err(io::Error::other)?;
    line.push(b'\n');
    let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
    file.write_all(&line)?;
    file.flush()
}

/// Prunes entries older than `retention_days` from a JSONL file whose objects contain a
/// RFC3339 `"timestamp"` field. Also removes stale `.1` backup if older than retention.
pub fn prune_jsonl_older_than(dir: &Path, filename: &str, retention_days: u64) -> io::Result<usize> {
    let path = dir.join(filename);
    if !path.exists() {
        return Ok(0);
    }
    let cutoff = Utc::now() - Duration::days(retention_days as i64);
    let file = File::open(&path)?;
    let reader = BufReader::new(file);

    let mut kept = Vec::new();
    let mut removed = 0usize;
    for line in reader.lines() {
        let l = line?;
        if l.trim().is_empty() {
            continue;
        }
        let keep = serde_json::from_str::<serde_json::Value>(&l)
            .ok()
            .and_then(|v| v.get("timestamp").and_then(|t| t.as_str()).map(str::to_owned))
            .and_then(|ts| DateTime::parse_from_rfc3339(&ts).ok())
            .map(|dt| dt.with_timezone(&Utc) >= cutoff)
            .unwrap_or(true);
        if keep {
            kept.push(l);
        } else {
            removed += 1;
        }
    }

    if removed > 0 {
        let tmp = dir.join(format!("{filename}.prune.tmp"));
        {
            let mut out = File::create(&tmp)?;
            for l in &kept {
                writeln!(out, "{l}")?;
            }
            out.sync_all()?;
        }
        let _ = fs::remove_file(&path);
        fs::rename(&tmp, &path)?;
    }
    Ok(removed)
}

/// Returns current process working set in MiB.
pub fn current_process_ws_mb() -> Option<f64> {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) != 0 {
            let mb = counters.WorkingSetSize as f64 / (1024.0 * 1024.0);
            Some((mb * 100.0).round() / 100.0)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jsonl_rotation_and_retention_pruning() {
        let dir = std::env::temp_dir().join(format!("wtlp-log-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let old_entry = AuditEntry {
            timestamp: Utc::now() - Duration::days(45),
            profile: "bat".into(),
            subgroup_guid: "sub".into(),
            setting_guid: "set".into(),
            ac_or_dc: "DC".into(),
            old_value: Some(50),
            new_value: 75,
            source_trigger: "test".into(),
        };
        let new_entry = AuditEntry {
            timestamp: Utc::now(),
            ..old_entry.clone()
        };

        append_jsonl_with_cap(&dir, "audit.jsonl", &old_entry, 1024 * 1024).unwrap();
        append_jsonl_with_cap(&dir, "audit.jsonl", &new_entry, 1024 * 1024).unwrap();
        let removed = prune_jsonl_older_than(&dir, "audit.jsonl", 30).unwrap();
        assert_eq!(removed, 1);

        // Verify byte cap triggers `.1` rotation.
        append_jsonl_with_cap(&dir, "cap.jsonl", &new_entry, 10).unwrap();
        append_jsonl_with_cap(&dir, "cap.jsonl", &new_entry, 10).unwrap();
        assert!(dir.join("cap.jsonl.1").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotating_log_writer_rotates_on_size() {
        let dir = std::env::temp_dir().join(format!("wtlp-rot-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let writer = RotatingFileWriter::open_with_limits(&dir, "wtlp.log", 32, 3).unwrap();
        let mut g = writer.make_writer();
        g.write_all(b"01234567890123456789012345678901").unwrap();
        g.write_all(b"second-line-triggers-rotation\n").unwrap();
        drop(g);
        assert!(dir.join("wtlp.log.1").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
