use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::id::UnitId;
use crate::inventory::Inventory;
use crate::issue::Issue;
use crate::test::TestResult;

/// Current schema version. Bump the major component for any backward-incompatible change;
/// the minor component for purely additive changes (new optional fields, new typed
/// records). 1.1 added: `Inventory.{baseboard,displays,audio,usb_controllers,cameras,
/// bluetooth}`, hybrid-core / cache / family-stepping on `CpuInfo`, `MemModule.memory_type`,
/// `DiskInfo.temperature_celsius`, `GpuInfo.{vram_dynamic,subsystem_id}`, asset_tag/sku
/// on `ChassisInfo`, virtual/internal/mtu/duplex on `NetIface`.
pub const SCHEMA_VERSION: &str = "1.1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SchemaVersion(pub String);

impl Default for SchemaVersion {
    fn default() -> Self {
        Self(SCHEMA_VERSION.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentMeta {
    pub name: String,
    pub version: String,
    pub iso_build: Option<String>,
}

impl AgentMeta {
    pub fn current() -> Self {
        Self {
            name: "itad-tester".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            iso_build: option_env!("ITAD_ISO_BUILD").map(str::to_string),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Pass,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultDocument {
    pub schema_version: SchemaVersion,
    pub run_uuid: Uuid,
    pub agent: AgentMeta,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub technician: Option<String>,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub unit_id: UnitId,
    pub inventory: Inventory,
    #[serde(default)]
    pub tests: Vec<TestResult>,
    /// Aggregated issues across all tests. Each `TestResult` carries its own subset;
    /// this list is the union for downstream consumers that don't want to walk every test.
    #[serde(default)]
    pub issues: Vec<Issue>,
    pub verdict: Verdict,
}

impl ResultDocument {
    /// Compute the verdict from the test results: pass iff no test contributed a failure.
    pub fn compute_verdict(tests: &[TestResult]) -> Verdict {
        if tests.iter().any(|t| t.status.is_failure()) {
            Verdict::Fail
        } else {
            Verdict::Pass
        }
    }

    /// Aggregate every issue across the test list (preserves order).
    pub fn aggregate_issues(tests: &[TestResult]) -> Vec<Issue> {
        tests.iter().flat_map(|t| t.issues.iter().cloned()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::{IdConfidence, IdKind, IdSource};
    use crate::issue::{IssueCode, Severity};
    use crate::test::{TestCategory, TestMode, TestStatus};

    fn sample_doc() -> ResultDocument {
        let started = Utc::now();
        let finished = started + chrono::Duration::seconds(180);
        ResultDocument {
            schema_version: SchemaVersion::default(),
            run_uuid: Uuid::new_v4(),
            agent: AgentMeta::current(),
            technician: Some("alice".into()),
            started_at: started,
            finished_at: finished,
            unit_id: UnitId {
                canonical: "DELL-5DKL3Q2".into(),
                sources: vec![IdSource {
                    kind: IdKind::BiosSerial,
                    value: "5DKL3Q2".into(),
                    confidence: IdConfidence::High,
                }],
                manually_overridden: false,
            },
            inventory: Inventory::default(),
            tests: vec![TestResult {
                name: "ram_quick".into(),
                category: TestCategory::Ram,
                mode: TestMode::Auto,
                started_at: started,
                duration_ms: 47220,
                status: TestStatus::Pass,
                details: None,
                issues: vec![],
            }],
            issues: vec![],
            verdict: Verdict::Pass,
        }
    }

    #[test]
    fn document_round_trips() {
        let doc = sample_doc();
        let json = serde_json::to_string(&doc).unwrap();
        let back: ResultDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(doc, back);
    }

    #[test]
    fn schema_version_serializes_transparently() {
        let v = SchemaVersion::default();
        let json = serde_json::to_string(&v).unwrap();
        assert_eq!(json, "\"1.1\"");
    }

    #[test]
    fn compute_verdict_pass_when_all_pass() {
        let tests = vec![TestResult {
            name: "t".into(),
            category: TestCategory::Cpu,
            mode: TestMode::Auto,
            started_at: Utc::now(),
            duration_ms: 1,
            status: TestStatus::Pass,
            details: None,
            issues: vec![],
        }];
        assert_eq!(ResultDocument::compute_verdict(&tests), Verdict::Pass);
    }

    #[test]
    fn compute_verdict_fail_on_any_failure() {
        let tests = vec![
            TestResult {
                name: "ok".into(),
                category: TestCategory::Cpu,
                mode: TestMode::Auto,
                started_at: Utc::now(),
                duration_ms: 1,
                status: TestStatus::Pass,
                details: None,
                issues: vec![],
            },
            TestResult {
                name: "smart".into(),
                category: TestCategory::Storage,
                mode: TestMode::Auto,
                started_at: Utc::now(),
                duration_ms: 1,
                status: TestStatus::Fail,
                details: None,
                issues: vec![],
            },
        ];
        assert_eq!(ResultDocument::compute_verdict(&tests), Verdict::Fail);
    }

    #[test]
    fn skipped_does_not_fail() {
        let tests = vec![TestResult {
            name: "mic".into(),
            category: TestCategory::Audio,
            mode: TestMode::Interactive,
            started_at: Utc::now(),
            duration_ms: 0,
            status: TestStatus::Skipped,
            details: None,
            issues: vec![],
        }];
        assert_eq!(ResultDocument::compute_verdict(&tests), Verdict::Pass);
    }

    #[test]
    fn aggregate_issues_flattens_across_tests() {
        let issue_a = Issue {
            severity: Severity::Warn,
            category: TestCategory::Storage,
            code: IssueCode::new("SMART_OFFLINE_UNCORRECTABLE"),
            message: "value above threshold".into(),
            context: None,
        };
        let issue_b = Issue {
            severity: Severity::Fail,
            category: TestCategory::Ram,
            code: IssueCode::new("MEMTEST_ERROR"),
            message: "bit flip at address 0x...".into(),
            context: None,
        };
        let tests = vec![
            TestResult {
                name: "smart".into(),
                category: TestCategory::Storage,
                mode: TestMode::Auto,
                started_at: Utc::now(),
                duration_ms: 1,
                status: TestStatus::Pass,
                details: None,
                issues: vec![issue_a.clone()],
            },
            TestResult {
                name: "ram_quick".into(),
                category: TestCategory::Ram,
                mode: TestMode::Auto,
                started_at: Utc::now(),
                duration_ms: 1,
                status: TestStatus::Fail,
                details: None,
                issues: vec![issue_b.clone()],
            },
        ];
        let aggregated = ResultDocument::aggregate_issues(&tests);
        assert_eq!(aggregated, vec![issue_a, issue_b]);
    }
}
