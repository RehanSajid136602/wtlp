use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use wtlp_core::{default_config_path, default_snapshots_dir, AuditEntry, TelemetryEntry};

pub fn parse_since(since: &str) -> Result<DateTime<Utc>> {
    let s = since.trim().to_ascii_lowercase();
    let (num_str, unit) = s.split_at(s.len().saturating_sub(1));
    let n: i64 = num_str
        .parse()
        .with_context(|| format!("invalid --since value `{since}` (expected e.g. 24h, 7d, 30m)"))?;
    let dur = match unit {
        "m" => Duration::minutes(n),
        "h" => Duration::hours(n),
        "d" => Duration::days(n),
        _ => anyhow::bail!("invalid --since unit `{unit}` (use m, h, or d)"),
    };
    Ok(Utc::now() - dur)
}

pub fn cmd_logs(
    logs_dir: &Path,
    tail: usize,
    errors_only: bool,
    since: Option<&str>,
) -> Result<()> {
    let log_path = logs_dir.join("wtlp.log");
    if !log_path.exists() {
        println!("No log file found at {}", log_path.display());
        return Ok(());
    }
    let cutoff = match since {
        Some(s) => Some(parse_since(s)?),
        None => None,
    };

    let file = File::open(&log_path)?;
    let reader = BufReader::new(file);
    let mut matched = Vec::new();

    for line in reader.lines() {
        let l = line?;
        if errors_only && !l.contains(" ERROR ") && !l.contains(" WARN ") {
            continue;
        }
        if let Some(cut) = cutoff {
            if let Some(ts_token) = l.split_whitespace().next() {
                if let Ok(dt) = DateTime::parse_from_rfc3339(ts_token) {
                    if dt.with_timezone(&Utc) < cut {
                        continue;
                    }
                }
            }
        }
        matched.push(l);
    }

    let start = matched.len().saturating_sub(tail);
    for l in &matched[start..] {
        println!("{l}");
    }
    if matched.is_empty() {
        println!("(no matching log entries)");
    }
    Ok(())
}

#[derive(Debug, Serialize)]
struct ProfileRateStats {
    samples: usize,
    avg_mw: f64,
    min_mw: i32,
    max_mw: i32,
}

#[derive(Debug, Serialize)]
struct HistoryReport {
    since: String,
    telemetry_samples: usize,
    ac_samples: usize,
    battery_samples: usize,
    battery_min_pct: Option<u8>,
    battery_max_pct: Option<u8>,
    discharge_rate_by_profile: HashMap<String, ProfileRateStats>,
    audit_mutations: usize,
    log_errors: usize,
    log_warnings: usize,
}

pub fn cmd_report(logs_dir: &Path, since: &str, json: bool) -> Result<()> {
    let cutoff = parse_since(since)?;

    let mut telemetry_samples = 0usize;
    let mut ac_samples = 0usize;
    let mut battery_samples = 0usize;
    let mut battery_min_pct: Option<u8> = None;
    let mut battery_max_pct: Option<u8> = None;
    let mut rates_by_profile: HashMap<String, Vec<i32>> = HashMap::new();

    let tel_path = logs_dir.join("telemetry.jsonl");
    if tel_path.exists() {
        for line in BufReader::new(File::open(&tel_path)?).lines() {
            let l = line?;
            if l.trim().is_empty() {
                continue;
            }
            let Ok(entry) = serde_json::from_str::<TelemetryEntry>(&l) else {
                continue;
            };
            if entry.timestamp < cutoff {
                continue;
            }
            telemetry_samples += 1;
            if entry.power_source == "AC" {
                ac_samples += 1;
            } else if entry.power_source == "Battery" {
                battery_samples += 1;
            }
            if let Some(pct) = entry.battery_pct {
                battery_min_pct = Some(battery_min_pct.map_or(pct, |m| m.min(pct)));
                battery_max_pct = Some(battery_max_pct.map_or(pct, |m| m.max(pct)));
            }
            if let Some(r) = entry.rate_mw {
                rates_by_profile
                    .entry(entry.active_profile.clone())
                    .or_default()
                    .push(r.abs());
            }
        }
    }

    let mut discharge_rate_by_profile = HashMap::new();
    for (profile, vals) in rates_by_profile {
        if vals.is_empty() {
            continue;
        }
        let min_mw = *vals.iter().min().unwrap_or(&0);
        let max_mw = *vals.iter().max().unwrap_or(&0);
        let sum: i64 = vals.iter().map(|&v| v as i64).sum();
        let avg_mw = ((sum as f64 / vals.len() as f64) * 10.0).round() / 10.0;
        discharge_rate_by_profile.insert(
            profile,
            ProfileRateStats {
                samples: vals.len(),
                avg_mw,
                min_mw,
                max_mw,
            },
        );
    }

    let mut audit_mutations = 0usize;
    let audit_path = logs_dir.join("audit.jsonl");
    if audit_path.exists() {
        for line in BufReader::new(File::open(&audit_path)?).lines() {
            let l = line?;
            if let Ok(entry) = serde_json::from_str::<AuditEntry>(&l) {
                if entry.timestamp >= cutoff {
                    audit_mutations += 1;
                }
            }
        }
    }

    let mut log_errors = 0usize;
    let mut log_warnings = 0usize;
    let log_path = logs_dir.join("wtlp.log");
    if log_path.exists() {
        for line in BufReader::new(File::open(&log_path)?).lines() {
            let l = line?;
            if l.contains(" ERROR ") {
                log_errors += 1;
            } else if l.contains(" WARN ") {
                log_warnings += 1;
            }
        }
    }

    let report = HistoryReport {
        since: since.to_string(),
        telemetry_samples,
        ac_samples,
        battery_samples,
        battery_min_pct,
        battery_max_pct,
        discharge_rate_by_profile,
        audit_mutations,
        log_errors,
        log_warnings,
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    println!("--- wtlp report (since {since}) ---");
    println!(
        "Telemetry Samples : {} (AC: {}, Battery: {})",
        report.telemetry_samples, report.ac_samples, report.battery_samples
    );
    if let (Some(min_p), Some(max_p)) = (report.battery_min_pct, report.battery_max_pct) {
        println!("Battery Range     : {min_p}% – {max_p}%");
    }
    println!("Audit Mutations   : {}", report.audit_mutations);
    println!(
        "Log Health        : {} errors, {} warnings",
        report.log_errors, report.log_warnings
    );
    if !report.discharge_rate_by_profile.is_empty() {
        println!();
        println!("Power Rate by Profile (mW):");
        for (p, s) in &report.discharge_rate_by_profile {
            println!(
                "  {:<12} avg {:>7.1} | min {:>6} | max {:>6} ({} samples)",
                p, s.avg_mw, s.min_mw, s.max_mw, s.samples
            );
        }
    }
    Ok(())
}

pub fn cmd_export_logs(logs_dir: &Path, output: Option<PathBuf>) -> Result<()> {
    let ts = Utc::now().format("%Y%m%d-%H%M%S");
    let target = output.unwrap_or_else(|| PathBuf::from(format!("wtlp-diag-{ts}")));
    let want_zip = target
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("zip"))
        .unwrap_or(false);

    let bundle_dir = if want_zip {
        std::env::temp_dir().join(format!("wtlp-diag-{ts}"))
    } else {
        target.clone()
    };
    fs::create_dir_all(&bundle_dir)?;

    // Copy logs, audit, telemetry.
    if logs_dir.exists() {
        for entry in fs::read_dir(logs_dir)? {
            let entry = entry?;
            if entry.path().is_file() {
                let _ = fs::copy(entry.path(), bundle_dir.join(entry.file_name()));
            }
        }
    }

    // Copy config.toml and original snapshot metadata if present.
    let cfg = default_config_path();
    if cfg.exists() {
        let _ = fs::copy(&cfg, bundle_dir.join("config.toml"));
    }
    let snap = default_snapshots_dir().join("original.json");
    if snap.exists() {
        let _ = fs::copy(&snap, bundle_dir.join("snapshot-original.json"));
    }

    // Capture `powercfg /getactivescheme` and `/list`.
    if let Ok(out) = Command::new("powercfg").args(["/getactivescheme"]).output() {
        let mut f = File::create(bundle_dir.join("powercfg-active.txt"))?;
        f.write_all(&out.stdout)?;
    }
    if let Ok(out) = Command::new("powercfg").args(["/list"]).output() {
        let mut f = File::create(bundle_dir.join("powercfg-list.txt"))?;
        f.write_all(&out.stdout)?;
    }

    if want_zip {
        let status = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!(
                    "Compress-Archive -Path '{}' -DestinationPath '{}' -Force",
                    bundle_dir.join("*").display(),
                    target.display()
                ),
            ])
            .status()?;
        let _ = fs::remove_dir_all(&bundle_dir);
        if !status.success() {
            anyhow::bail!("Compress-Archive failed");
        }
    }

    println!("Exported diagnostic bundle to {}", target.display());
    Ok(())
}
