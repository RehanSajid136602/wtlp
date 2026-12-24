//! Foreground / running-process smart rules (e.g., temporary AC/boost override
//! while compiling with `cargo`/`g++` or running a listed game).

use serde::{Deserialize, Serialize};

use crate::config::ProfileKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppRule {
    pub name: String,
    /// Case-insensitive executable names (e.g., `["cargo.exe", "g++.exe"]`).
    pub executables: Vec<String>,
    /// Profile to temporarily activate when any matching process is running.
    pub override_profile: ProfileKind,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SmartRulesConfig {
    pub enabled: bool,
    pub rules: Vec<AppRule>,
}

impl SmartRulesConfig {
    /// Returns the first matching rule override for the provided running process list.
    pub fn evaluate(&self, running_exes: &[String]) -> Option<(&AppRule, ProfileKind)> {
        if !self.enabled {
            return None;
        }
        for rule in &self.rules {
            let matched = running_exes.iter().any(|proc_name| {
                let lower = proc_name.to_ascii_lowercase();
                rule.executables
                    .iter()
                    .any(|target| target.to_ascii_lowercase() == lower)
            });
            if matched {
                return Some((rule, rule.override_profile));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_compiler_rule_case_insensitively() {
        let cfg = SmartRulesConfig {
            enabled: true,
            rules: vec![AppRule {
                name: "Build boost".into(),
                executables: vec!["cargo.exe".into(), "g++.exe".into()],
                override_profile: ProfileKind::Ac,
            }],
        };
        let procs = vec!["explorer.exe".into(), "CARGO.EXE".into()];
        let (rule, profile) = cfg.evaluate(&procs).expect("should match");
        assert_eq!(rule.name, "Build boost");
        assert_eq!(profile, ProfileKind::Ac);
    }
}
