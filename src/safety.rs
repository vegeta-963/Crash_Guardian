use std::time::{Duration, Instant};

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

const SUSTAINED_WARNING_POLLS: u8 = 5;
pub const ALERT_COOLDOWN: Duration = Duration::from_secs(600);

pub struct AlertTracker {
    consecutive_warning_polls: u8,
    warning_armed: bool,
    last_alerted: Option<AlertLevel>,
    last_notification: Option<Instant>,
}

impl Default for AlertTracker {
    fn default() -> Self {
        Self {
            consecutive_warning_polls: 0,
            warning_armed: true,
            last_alerted: None,
            last_notification: None,
        }
    }
}

impl AlertTracker {
    pub fn reset_poll_streak(&mut self) {
        self.consecutive_warning_polls = 0;
    }

    pub fn observe(
        &mut self,
        usage_percent: f32,
        warning_threshold: f32,
        critical_threshold: f32,
        poll_stalled: bool,
        now: Instant,
    ) -> Option<AlertLevel> {
        let alert = evaluate_threshold(usage_percent, warning_threshold, critical_threshold);
        if usage_percent <= warning_threshold - 5.0 {
            self.consecutive_warning_polls = 0;
            self.warning_armed = true;
            self.last_alerted = None;
        } else if alert == AlertLevel::Warning {
            self.consecutive_warning_polls = self
                .consecutive_warning_polls
                .saturating_add(1)
                .min(SUSTAINED_WARNING_POLLS);
        } else {
            self.consecutive_warning_polls = 0;
        }

        let cooldown_expired = self
            .last_notification
            .map(|last| now.saturating_duration_since(last) >= ALERT_COOLDOWN)
            .unwrap_or(true);
        let should_notify = match alert {
            AlertLevel::Normal => false,
            AlertLevel::Warning => {
                (self.consecutive_warning_polls >= SUSTAINED_WARNING_POLLS || poll_stalled)
                    && (self.warning_armed || cooldown_expired)
            }
            AlertLevel::Critical => {
                self.last_alerted != Some(AlertLevel::Critical) || cooldown_expired
            }
        };

        if !should_notify {
            return None;
        }

        self.warning_armed = false;
        self.last_alerted = Some(alert);
        self.last_notification = Some(now);
        Some(alert)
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
        assert_eq!(evaluate_threshold(95.0, 90.0, 95.0), AlertLevel::Critical);
        assert_eq!(evaluate_threshold(90.0, 90.0, 95.0), AlertLevel::Warning);
        assert_eq!(evaluate_threshold(89.9, 90.0, 95.0), AlertLevel::Normal);
    }

    #[test]
    fn warning_requires_five_consecutive_polls() {
        let start = Instant::now();
        let mut tracker = AlertTracker::default();

        for poll in 0..4 {
            assert_eq!(
                tracker.observe(
                    91.0,
                    90.0,
                    95.0,
                    false,
                    start + Duration::from_secs(poll * 2)
                ),
                None
            );
        }
        assert_eq!(
            tracker.observe(91.0, 90.0, 95.0, false, start + Duration::from_secs(8)),
            Some(AlertLevel::Warning)
        );
    }

    #[test]
    fn safe_zone_rearms_warning_after_hysteresis() {
        let start = Instant::now();
        let mut tracker = AlertTracker::default();
        for poll in 0..5 {
            tracker.observe(
                91.0,
                90.0,
                95.0,
                false,
                start + Duration::from_secs(poll * 2),
            );
        }

        assert_eq!(
            tracker.observe(85.0, 90.0, 95.0, false, start + Duration::from_secs(10)),
            None
        );
        for poll in 0..4 {
            assert_eq!(
                tracker.observe(
                    91.0,
                    90.0,
                    95.0,
                    false,
                    start + Duration::from_secs(12 + poll * 2)
                ),
                None
            );
        }
        assert_eq!(
            tracker.observe(91.0, 90.0, 95.0, false, start + Duration::from_secs(20)),
            Some(AlertLevel::Warning)
        );
    }

    #[test]
    fn critical_alert_immediately_escalates_warning() {
        let start = Instant::now();
        let mut tracker = AlertTracker::default();
        for poll in 0..5 {
            tracker.observe(
                91.0,
                90.0,
                95.0,
                false,
                start + Duration::from_secs(poll * 2),
            );
        }

        assert_eq!(
            tracker.observe(95.0, 90.0, 95.0, false, start + Duration::from_secs(10)),
            Some(AlertLevel::Critical)
        );
    }

    #[test]
    fn warning_can_repeat_after_cooldown_while_pressure_persists() {
        let start = Instant::now();
        let mut tracker = AlertTracker::default();
        for poll in 0..5 {
            tracker.observe(
                91.0,
                90.0,
                95.0,
                false,
                start + Duration::from_secs(poll * 2),
            );
        }

        assert_eq!(
            tracker.observe(
                91.0,
                90.0,
                95.0,
                false,
                start + Duration::from_secs(8) + ALERT_COOLDOWN - Duration::from_secs(1)
            ),
            None
        );
        assert_eq!(
            tracker.observe(
                91.0,
                90.0,
                95.0,
                false,
                start + Duration::from_secs(8) + ALERT_COOLDOWN
            ),
            Some(AlertLevel::Warning)
        );
    }

    #[test]
    fn stalled_poll_triggers_warning_without_five_samples() {
        let mut tracker = AlertTracker::default();

        assert_eq!(
            tracker.observe(91.0, 90.0, 95.0, true, Instant::now()),
            Some(AlertLevel::Warning)
        );
    }
}
