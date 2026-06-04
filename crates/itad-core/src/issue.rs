use serde::{Deserialize, Serialize};

use crate::test::TestCategory;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Contributes to a "fail" verdict for the unit.
    Fail,
    /// Notable but does not fail the unit.
    Warn,
    /// Informational; recorded but never affects verdict.
    Info,
}

/// Stable, short code identifying an issue type. New codes are appended; existing codes are
/// never repurposed. Downstream importers key off this. Codes are SCREAMING_SNAKE_CASE.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IssueCode(pub String);

impl IssueCode {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }
}

impl<T: Into<String>> From<T> for IssueCode {
    fn from(value: T) -> Self {
        Self(value.into())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub severity: Severity,
    pub category: TestCategory,
    pub code: IssueCode,
    pub message: String,
    /// Free-form context (device path, raw values, etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<serde_json::Value>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_serializes_lowercase() {
        assert_eq!(serde_json::to_string(&Severity::Fail).unwrap(), "\"fail\"");
        assert_eq!(serde_json::to_string(&Severity::Warn).unwrap(), "\"warn\"");
        assert_eq!(serde_json::to_string(&Severity::Info).unwrap(), "\"info\"");
    }

    #[test]
    fn issue_round_trips() {
        let i = Issue {
            severity: Severity::Fail,
            category: TestCategory::Storage,
            code: "SMART_REALLOCATED_SECTORS".into(),
            message: "Reallocated sector count above threshold".into(),
            context: Some(serde_json::json!({"device": "/dev/sda", "raw": 412})),
        };
        let json = serde_json::to_string(&i).unwrap();
        let back: Issue = serde_json::from_str(&json).unwrap();
        assert_eq!(i, back);
    }
}
