use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::issue::Issue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestCategory {
    Cpu,
    Ram,
    Storage,
    Display,
    Audio,
    Input,
    Camera,
    Battery,
    Network,
    Firmware,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestMode {
    /// Runs without technician interaction.
    Auto,
    /// Requires the technician to confirm pass/skip/fail.
    Interactive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestStatus {
    /// Test ran and the unit-under-test passed.
    Pass,
    /// Test ran and the unit-under-test failed.
    Fail,
    /// Test was skipped (peripheral missing, technician declined, etc.).
    Skipped,
    /// Test was unable to run (probe error, unsupported, timeout).
    Errored,
    /// Test exceeded its timeout budget.
    TimedOut,
}

impl TestStatus {
    /// True if the result contributes to a "fail" verdict.
    pub fn is_failure(self) -> bool {
        matches!(self, TestStatus::Fail | TestStatus::Errored | TestStatus::TimedOut)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestResult {
    pub name: String,
    pub category: TestCategory,
    pub mode: TestMode,
    pub started_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub status: TestStatus,
    /// Free-form test-specific details (typed downstream by category if needed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
    /// Issues this specific test contributed.
    #[serde(default)]
    pub issues: Vec<Issue>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_failure_classification() {
        assert!(TestStatus::Fail.is_failure());
        assert!(TestStatus::Errored.is_failure());
        assert!(TestStatus::TimedOut.is_failure());
        assert!(!TestStatus::Pass.is_failure());
        assert!(!TestStatus::Skipped.is_failure());
    }

    #[test]
    fn test_result_round_trips() {
        let r = TestResult {
            name: "ram_quick".into(),
            category: TestCategory::Ram,
            mode: TestMode::Auto,
            started_at: Utc::now(),
            duration_ms: 47220,
            status: TestStatus::Pass,
            details: Some(serde_json::json!({"bytes_tested": 1_073_741_824u64})),
            issues: vec![],
        };
        let json = serde_json::to_string(&r).unwrap();
        let back: TestResult = serde_json::from_str(&json).unwrap();
        assert_eq!(r, back);
    }

    #[test]
    fn category_serializes_snake_case() {
        let json = serde_json::to_string(&TestCategory::Ram).unwrap();
        assert_eq!(json, "\"ram\"");
    }
}
