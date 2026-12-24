//! Crash-safe rollback watchdog and charger-flicker debounce guard.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Tracks clean vs. unclean shutdown using a marker file in the snapshot directory.
pub struct CrashWatchdog {
    marker_path: PathBuf,
    unclean_previous_run: bool,
}

impl CrashWatchdog {
    pub fn enter(snapshots_dir: &Path) -> Self {
        let marker_path = snapshots_dir.join("service.running");
        let unclean_previous_run = marker_path.exists();
        if let Err(e) = fs::create_dir_all(snapshots_dir) {
            tracing::warn!(error = %e, "could not create snapshots dir for watchdog marker");
        }
        let _ = fs::write(&marker_path, std::process::id().to_string());
        Self {
            marker_path,
            unclean_previous_run,
        }
    }

    pub fn had_unclean_previous_run(&self) -> bool {
        self.unclean_previous_run
    }

    pub fn mark_clean_shutdown(&self) {
        let _ = fs::remove_file(&self.marker_path);
    }
}

/// Guards against rapid AC/battery charger-flicker flapping.
pub struct FlickerGuard {
    min_interval: Duration,
    last_switch: Option<Instant>,
    suppressed_count: u64,
}

impl FlickerGuard {
    pub fn new(min_interval: Duration) -> Self {
        Self {
            min_interval,
            last_switch: None,
            suppressed_count: 0,
        }
    }

    pub fn allow_switch(&mut self, now: Instant) -> bool {
        if let Some(prev) = self.last_switch {
            if now.duration_since(prev) < self.min_interval {
                self.suppressed_count += 1;
                return false;
            }
        }
        self.last_switch = Some(now);
        true
    }

    pub fn suppressed_count(&self) -> u64 {
        self.suppressed_count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flicker_guard_suppresses_rapid_flaps() {
        let mut guard = FlickerGuard::new(Duration::from_secs(2));
        let t0 = Instant::now();
        assert!(guard.allow_switch(t0));
        assert!(!guard.allow_switch(t0 + Duration::from_millis(500)));
        assert_eq!(guard.suppressed_count(), 1);
        assert!(guard.allow_switch(t0 + Duration::from_secs(3)));
    }

    #[test]
    fn watchdog_detects_stale_marker() {
        let dir = std::env::temp_dir().join(format!("wtlp-watchdog-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        let w1 = CrashWatchdog::enter(&dir);
        assert!(!w1.had_unclean_previous_run());
        // Simulate crash: drop without calling mark_clean_shutdown().
        drop(w1);

        let w2 = CrashWatchdog::enter(&dir);
        assert!(w2.had_unclean_previous_run());
        w2.mark_clean_shutdown();

        let w3 = CrashWatchdog::enter(&dir);
        assert!(!w3.had_unclean_previous_run());
        w3.mark_clean_shutdown();

        let _ = fs::remove_dir_all(&dir);
    }
}
