//! Read-only detector for competing OEM power-management services and
//! drift/conflict event log entries. Never kills thermal/DPTF drivers.

use std::process::Command;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompetingSoftware {
    pub service_name: String,
    pub display_name: String,
    pub vendor: String,
    pub advice: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriftEvent {
    pub timestamp: DateTime<Utc>,
    pub kind: String,
    pub details: String,
    pub reasserted: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConflictsReport {
    pub competing_software: Vec<CompetingSoftware>,
    pub recent_drift: Vec<DriftEvent>,
}

const KNOWN_COMPETITORS: &[(&str, &str, &str, &str)] = &[
    (
        "DellOptimizer",
        "Dell Optimizer",
        "Dell",
        "Disable ExpressResponse/Power optimization in Dell Optimizer if settings conflict.",
    ),
    (
        "DellTechHub",
        "Dell TechHub / Power Manager",
        "Dell",
        "Ensure Dell Power Manager thermal/power mode is not overriding wtlp.",
    ),
    (
        "ImControllerService",
        "Lenovo System Interface / Vantage",
        "Lenovo",
        "Set Lenovo Vantage Intelligent Cooling to Balanced to avoid fighting wtlp.",
    ),
    (
        "ArmouryCrateControlInterface",
        "ASUS Armoury Crate",
        "ASUS",
        "Switch Armoury Crate to Windows mode when using wtlp Exclusive Control.",
    ),
];

/// Checks installed Windows services for known competing OEM power managers (read-only).
pub fn detect_competing_software() -> Vec<CompetingSoftware> {
    let mut found = Vec::new();
    for &(svc, display, vendor, advice) in KNOWN_COMPETITORS {
        let output = Command::new("sc.exe").args(["query", svc]).output();
        if let Ok(out) = output {
            let text = String::from_utf8_lossy(&out.stdout);
            if out.status.success() && text.contains("RUNNING") {
                found.push(CompetingSoftware {
                    service_name: svc.to_string(),
                    display_name: display.to_string(),
                    vendor: vendor.to_string(),
                    advice: advice.to_string(),
                });
            }
        }
    }
    found
}
