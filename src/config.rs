use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    #[serde(default = "default_warning")]
    pub warning_threshold_percent: f32,
    #[serde(default = "default_critical")]
    pub critical_threshold_percent: f32,
    #[serde(default = "default_poll_interval")]
    pub poll_interval_ms: u64,
    #[serde(default = "default_whitelist")]
    pub protected_processes: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            warning_threshold_percent: default_warning(),
            critical_threshold_percent: default_critical(),
            poll_interval_ms: default_poll_interval(),
            protected_processes: default_whitelist(),
        }
    }
}

impl Config {
    pub fn load() -> Self {
        Self::load_with_logging(false)
    }

    pub fn load_with_logging(log_messages: bool) -> Self {
        for path in configuration_paths() {
            if let Ok(text) = fs::read_to_string(&path) {
                match toml::from_str::<Config>(&text) {
                    Ok(mut config) => {
                        config.normalize(log_messages);
                        if log_messages {
                            println!("Loaded configuration from {}", path.display());
                        }
                        return config;
                    }
                    Err(error) if log_messages => {
                        eprintln!("Invalid configuration in {}: {error}", path.display())
                    }
                    Err(_) => {}
                }
            }
        }

        if log_messages {
            println!("Using safe built-in defaults");
        }
        Config::default()
    }

    fn normalize(&mut self, log_messages: bool) {
        let config = Config::default();
        if !self.warning_threshold_percent.is_finite()
            || self.warning_threshold_percent < 1.0
            || self.warning_threshold_percent > 100.0
        {
            if log_messages {
                eprintln!("Invalid warning threshold; using default");
            }
            self.warning_threshold_percent = config.warning_threshold_percent;
        }
        if !self.critical_threshold_percent.is_finite()
            || self.critical_threshold_percent < self.warning_threshold_percent
            || self.critical_threshold_percent > 100.0
        {
            if log_messages {
                eprintln!("Invalid critical threshold; using default");
            }
            self.critical_threshold_percent = config.critical_threshold_percent;
        }
        if self.poll_interval_ms < 250 {
            if log_messages {
                eprintln!("Polling interval is too short; using default");
            }
            self.poll_interval_ms = config.poll_interval_ms;
        }
        let configured_processes = std::mem::take(&mut self.protected_processes);
        self.protected_processes = config.protected_processes;
        for process in configured_processes {
            if !self
                .protected_processes
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&process))
            {
                self.protected_processes.push(process);
            }
        }
    }
}

fn configuration_paths() -> Vec<PathBuf> {
    let executable_directory = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    let working_directory = std::env::current_dir().ok();
    let mut directories = Vec::new();

    if let Some(directory) = executable_directory {
        directories.push(directory);
    }
    if let Some(directory) = working_directory {
        if !directories.contains(&directory) {
            directories.push(directory);
        }
    }

    directories
        .into_iter()
        .flat_map(|directory| {
            ["config.toml", "config.example.toml"]
                .into_iter()
                .map(move |filename| directory.join(filename))
        })
        .collect()
}

fn default_warning() -> f32 {
    90.0
}

fn default_critical() -> f32 {
    95.0
}

fn default_poll_interval() -> u64 {
    2000
}

fn default_whitelist() -> Vec<String> {
    vec![
        "explorer.exe".to_owned(),
        "dwm.exe".to_owned(),
        "csrss.exe".to_owned(),
        "Code.exe".to_owned(),
        "Memory Compression".to_owned(),
        "MsMpEng.exe".to_owned(),
        "System".to_owned(),
        "svchost.exe".to_owned(),
        "wininit.exe".to_owned(),
        "lsass.exe".to_owned(),
        "services.exe".to_owned(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_rejects_non_finite_thresholds() {
        let mut config = Config {
            warning_threshold_percent: f32::NAN,
            critical_threshold_percent: f32::INFINITY,
            ..Config::default()
        };

        config.normalize(false);

        assert_eq!(config.warning_threshold_percent, default_warning());
        assert_eq!(config.critical_threshold_percent, default_critical());
    }

    #[test]
    fn normalize_merges_configured_processes_with_defaults() {
        let mut config = Config {
            protected_processes: vec!["custom.exe".to_owned(), "EXPLORER.EXE".to_owned()],
            ..Config::default()
        };

        config.normalize(false);

        assert!(
            config
                .protected_processes
                .iter()
                .any(|process| process == "explorer.exe")
        );
        assert!(
            config
                .protected_processes
                .iter()
                .any(|process| process == "custom.exe")
        );
        assert_eq!(
            config
                .protected_processes
                .iter()
                .filter(|process| process.eq_ignore_ascii_case("explorer.exe"))
                .count(),
            1
        );
    }
}
