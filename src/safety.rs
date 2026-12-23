#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertLevel {
    Normal,
    Warning,
    Critical,
}

const ALWAYS_PROTECTED: &[&str] = &[
    "Memory Compression",
    "MsMpEng.exe",
    "System",
    "svchost.exe",
    "wininit.exe",
    "lsass.exe",
    "services.exe",
];

pub fn is_protected(process_name: &str, whitelist: &[String]) -> bool {
    let process_name = process_name.to_ascii_lowercase();
    ALWAYS_PROTECTED
        .iter()
        .any(|name| name.to_ascii_lowercase() == process_name)
        || whitelist
            .iter()
            .any(|name| name.to_ascii_lowercase() == process_name)
}

pub fn evaluate_threshold(
    usage_percent: f32,
    warning_threshold: f32,
    critical_threshold: f32,
) -> AlertLevel {
    if usage_percent >= critical_threshold {
        AlertLevel::Critical
    } else if usage_percent >= warning_threshold {
        AlertLevel::Warning
    } else {
        AlertLevel::Normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical_processes_are_always_protected_case_insensitively() {
        for name in [
            "Memory Compression",
            "MsMpEng.exe",
            "System",
            "svchost.exe",
            "wininit.exe",
            "lsass.exe",
            "services.exe",
        ] {
            assert!(is_protected(&name.to_ascii_uppercase(), &[]));
        }
    }

    #[test]
    fn configured_processes_remain_case_insensitive() {
        assert!(is_protected("CODE.EXE", &["Code.exe".to_owned()]));
        assert!(!is_protected("chrome.exe", &[]));
    }

    #[test]
    fn threshold_evaluation_prefers_critical_level() {
        assert_eq!(evaluate_threshold(92.0, 80.0, 92.0), AlertLevel::Critical);
        assert_eq!(evaluate_threshold(80.0, 80.0, 92.0), AlertLevel::Warning);
        assert_eq!(evaluate_threshold(79.9, 80.0, 92.0), AlertLevel::Normal);
    }
}
