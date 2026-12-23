use serde::Deserialize;
use std::fs;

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
        for path in ["config.toml", "config.example.toml"] {
            if let Ok(text) = fs::read_to_string(path) {
                match toml::from_str::<Config>(&text) {
                    Ok(mut config) => {
                        config.normalize(log_messages);
                        if log_messages {
                            println!("Loaded configuration from {path}");
                        }
                        return config;
                    }
                    Err(error) if log_messages => {
                        eprintln!("Invalid configuration in {path}: {error}")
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
        if self.warning_threshold_percent < 1.0 || self.warning_threshold_percent > 100.0 {
            if log_messages {
                eprintln!("Invalid warning threshold; using default");
            }
            self.warning_threshold_percent = config.warning_threshold_percent;
        }
        if self.critical_threshold_percent < self.warning_threshold_percent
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
        if self.protected_processes.is_empty() {
            self.protected_processes = config.protected_processes;
        }
    }
}

fn default_warning() -> f32 {
    80.0
}

fn default_critical() -> f32 {
    92.0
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
