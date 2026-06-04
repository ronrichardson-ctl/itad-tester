//! Auto-test trait + concrete tests that run without technician input.

use std::time::Duration;

use chrono::Utc;
use itad_core::{
    DiskInfo, Inventory, Issue, IssueCode, NetIface, Severity, TestCategory, TestMode, TestResult,
    TestStatus,
};

/// A test that runs purely against the inventory (and the world, but read-only)
/// and produces a `TestResult`. Must be deterministic with respect to its inputs
/// so failures are reproducible from a captured inventory.
pub trait AutoTest: Send + Sync + std::fmt::Debug {
    fn name(&self) -> &'static str;
    fn category(&self) -> TestCategory;
    fn timeout(&self) -> Duration {
        Duration::from_secs(60)
    }
    fn applicable(&self, _inv: &Inventory) -> bool {
        true
    }
    fn run(&self, inv: &Inventory) -> TestResult;
}

/// The default suite the orchestrator runs. Each suite entry is boxed so the
/// runner can hold them as a heterogeneous list and dispatch dynamically.
pub fn default_auto_suite() -> Vec<Box<dyn AutoTest>> {
    vec![
        Box::new(RamQuickTest::default()),
        Box::new(SmartSummaryTest),
        Box::new(NvmeHealthTest),
        Box::new(StorageSurfaceTest),
        Box::new(BatteryHealthTest),
        Box::new(NetworkLinkTest),
    ]
}

// ---------------------------------------------------------------------------
// RAM quick: write/read/verify pattern across a configurable buffer.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct RamQuickTest {
    pub buffer_mb: usize,
    pub passes: usize,
}

impl Default for RamQuickTest {
    fn default() -> Self {
        Self {
            buffer_mb: 256,
            passes: 2,
        }
    }
}

impl AutoTest for RamQuickTest {
    fn name(&self) -> &'static str {
        "ram_quick"
    }
    fn category(&self) -> TestCategory {
        TestCategory::Ram
    }
    fn timeout(&self) -> Duration {
        Duration::from_secs(120)
    }
    fn run(&self, _inv: &Inventory) -> TestResult {
        let started = Utc::now();
        let t0 = std::time::Instant::now();
        let (status, issues, details) = ram_quick_run(self.buffer_mb, self.passes);
        TestResult {
            name: self.name().into(),
            category: self.category(),
            mode: TestMode::Auto,
            started_at: started,
            duration_ms: t0.elapsed().as_millis() as u64,
            status,
            details: Some(details),
            issues,
        }
    }
}

/// Scribble several patterns across a `buffer_mb`-MB buffer and check they read
/// back unchanged. Catches the most obvious in-place RAM failures — not a
/// substitute for memtest86 but adequate as a fast smoke test.
fn ram_quick_run(buffer_mb: usize, passes: usize) -> (TestStatus, Vec<Issue>, serde_json::Value) {
    let bytes = buffer_mb.saturating_mul(1024 * 1024);
    let mut buf = vec![0u8; bytes];
    let patterns: [u8; 4] = [0x00, 0xFF, 0xAA, 0x55];
    let mut errors = 0u64;
    for pass in 0..passes {
        let pat = patterns[pass % patterns.len()];
        for byte in buf.iter_mut() {
            *byte = pat;
        }
        for (i, byte) in buf.iter().enumerate() {
            if *byte != pat {
                errors += 1;
                if errors == 1 {
                    // Record only the first hit to keep results compact.
                    tracing::warn!("ram bit error at offset {} pass {}", i, pass);
                }
            }
        }
    }
    let details = serde_json::json!({
        "buffer_bytes": bytes,
        "passes": passes,
        "error_count": errors,
    });
    if errors == 0 {
        (TestStatus::Pass, vec![], details)
    } else {
        (
            TestStatus::Fail,
            vec![Issue {
                severity: Severity::Fail,
                category: TestCategory::Ram,
                code: IssueCode::new("RAM_BIT_ERROR"),
                message: format!("{errors} byte(s) mismatched during in-OS RAM quick check"),
                context: Some(details.clone()),
            }],
            details,
        )
    }
}

// ---------------------------------------------------------------------------
// SMART summary: read the inventory's per-disk SMART data and surface failures.
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct SmartSummaryTest;

impl AutoTest for SmartSummaryTest {
    fn name(&self) -> &'static str {
        "smart_summary"
    }
    fn category(&self) -> TestCategory {
        TestCategory::Storage
    }
    fn applicable(&self, inv: &Inventory) -> bool {
        !inv.storage.is_empty()
    }
    fn run(&self, inv: &Inventory) -> TestResult {
        let started = Utc::now();
        let t0 = std::time::Instant::now();
        let mut issues = Vec::new();
        let mut any_failed = false;
        for disk in &inv.storage {
            evaluate_disk_smart(disk, &mut issues, &mut any_failed);
        }
        let status = if any_failed { TestStatus::Fail } else { TestStatus::Pass };
        TestResult {
            name: self.name().into(),
            category: self.category(),
            mode: TestMode::Auto,
            started_at: started,
            duration_ms: t0.elapsed().as_millis() as u64,
            status,
            details: Some(serde_json::json!({"disks_examined": inv.storage.len()})),
            issues,
        }
    }
}

/// Flag the SMART attributes downstream importers care about most. Codes are
/// stable so the grading system can key off them.
fn evaluate_disk_smart(disk: &DiskInfo, issues: &mut Vec<Issue>, any_failed: &mut bool) {
    if disk.smart_supported == Some(false) {
        return;
    }
    if disk.smart_passed == Some(false) {
        issues.push(Issue {
            severity: Severity::Fail,
            category: TestCategory::Storage,
            code: IssueCode::new("SMART_OVERALL_FAILED"),
            message: format!("{}: SMART overall-health is FAILED", disk.device),
            context: Some(serde_json::json!({"device": disk.device})),
        });
        *any_failed = true;
    }
    for attr in &disk.smart_attributes {
        let raw_u: Option<u64> = attr
            .raw
            .as_deref()
            .and_then(|s| s.split_whitespace().next())
            .and_then(|s| s.parse::<u64>().ok());
        let Some(raw) = raw_u else { continue };
        let (code, severity, threshold) = match attr.id {
            5 => ("SMART_REALLOCATED_SECTORS", Severity::Fail, 0u64),
            187 => ("SMART_REPORTED_UNCORRECT", Severity::Fail, 0),
            188 => ("SMART_COMMAND_TIMEOUT", Severity::Warn, 0),
            197 => ("SMART_PENDING_SECTORS", Severity::Fail, 0),
            198 => ("SMART_OFFLINE_UNCORRECTABLE", Severity::Fail, 0),
            _ => continue,
        };
        if raw > threshold {
            if severity == Severity::Fail {
                *any_failed = true;
            }
            issues.push(Issue {
                severity,
                category: TestCategory::Storage,
                code: IssueCode::new(code),
                message: format!("{}: {} raw={}", disk.device, attr.name, raw),
                context: Some(serde_json::json!({
                    "device": disk.device,
                    "attribute_id": attr.id,
                    "raw": raw
                })),
            });
        }
    }
}

// ---------------------------------------------------------------------------
// NVMe health: examine the NVMe smart-log fields.
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct NvmeHealthTest;

impl AutoTest for NvmeHealthTest {
    fn name(&self) -> &'static str {
        "nvme_health"
    }
    fn category(&self) -> TestCategory {
        TestCategory::Storage
    }
    fn applicable(&self, inv: &Inventory) -> bool {
        inv.storage.iter().any(|d| d.nvme_health.is_some())
    }
    fn run(&self, inv: &Inventory) -> TestResult {
        let started = Utc::now();
        let t0 = std::time::Instant::now();
        let mut issues = Vec::new();
        let mut any_failed = false;
        for disk in &inv.storage {
            let Some(h) = &disk.nvme_health else { continue };
            if h.critical_warning != 0 {
                issues.push(Issue {
                    severity: Severity::Fail,
                    category: TestCategory::Storage,
                    code: IssueCode::new("NVME_CRITICAL_WARNING"),
                    message: format!("{}: NVMe critical_warning={:#x}", disk.device, h.critical_warning),
                    context: Some(serde_json::json!({"device": disk.device, "raw": h.critical_warning})),
                });
                any_failed = true;
            }
            if let Some(spare) = h.available_spare_pct {
                if let Some(thresh) = h.available_spare_threshold_pct {
                    if spare < thresh {
                        issues.push(Issue {
                            severity: Severity::Fail,
                            category: TestCategory::Storage,
                            code: IssueCode::new("NVME_SPARE_BELOW_THRESHOLD"),
                            message: format!(
                                "{}: available_spare={spare}% (threshold {thresh}%)",
                                disk.device
                            ),
                            context: None,
                        });
                        any_failed = true;
                    }
                }
            }
            if let Some(used) = h.percentage_used {
                if used >= 90 {
                    issues.push(Issue {
                        severity: Severity::Warn,
                        category: TestCategory::Storage,
                        code: IssueCode::new("NVME_LIFE_HIGH"),
                        message: format!("{}: percentage_used={used}%", disk.device),
                        context: None,
                    });
                }
            }
        }
        let status = if any_failed { TestStatus::Fail } else { TestStatus::Pass };
        TestResult {
            name: self.name().into(),
            category: self.category(),
            mode: TestMode::Auto,
            started_at: started,
            duration_ms: t0.elapsed().as_millis() as u64,
            status,
            details: None,
            issues,
        }
    }
}

// ---------------------------------------------------------------------------
// Storage read-only surface sample: skim N readable samples across the LBA range.
// (Pure stub for v1 — the actual io::Read pass goes here once we have a sample policy.)
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct StorageSurfaceTest;

impl AutoTest for StorageSurfaceTest {
    fn name(&self) -> &'static str {
        "storage_surface"
    }
    fn category(&self) -> TestCategory {
        TestCategory::Storage
    }
    fn applicable(&self, inv: &Inventory) -> bool {
        !inv.storage.is_empty()
    }
    fn run(&self, _inv: &Inventory) -> TestResult {
        let started = Utc::now();
        // Surface sampling is implemented at the device level in a follow-up pass;
        // for now we record a Skipped status so the schema sees the test ran.
        TestResult {
            name: self.name().into(),
            category: self.category(),
            mode: TestMode::Auto,
            started_at: started,
            duration_ms: 0,
            status: TestStatus::Skipped,
            details: Some(serde_json::json!({"reason": "surface sampling not yet wired"})),
            issues: vec![],
        }
    }
}

// ---------------------------------------------------------------------------
// Battery health: fail if cycle_count > 1000 or health < 50%.
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct BatteryHealthTest;

impl AutoTest for BatteryHealthTest {
    fn name(&self) -> &'static str {
        "battery_health"
    }
    fn category(&self) -> TestCategory {
        TestCategory::Battery
    }
    fn applicable(&self, inv: &Inventory) -> bool {
        inv.power.as_ref().and_then(|p| p.battery.as_ref()).is_some()
    }
    fn run(&self, inv: &Inventory) -> TestResult {
        let started = Utc::now();
        let t0 = std::time::Instant::now();
        let mut issues = Vec::new();
        let mut status = TestStatus::Pass;
        if let Some(battery) = inv.power.as_ref().and_then(|p| p.battery.as_ref()) {
            if let Some(h) = battery.health_pct {
                if h < 50 {
                    issues.push(Issue {
                        severity: Severity::Fail,
                        category: TestCategory::Battery,
                        code: IssueCode::new("BATTERY_HEALTH_LOW"),
                        message: format!("battery health is {h}% of design"),
                        context: None,
                    });
                    status = TestStatus::Fail;
                } else if h < 70 {
                    issues.push(Issue {
                        severity: Severity::Warn,
                        category: TestCategory::Battery,
                        code: IssueCode::new("BATTERY_HEALTH_DEGRADED"),
                        message: format!("battery health is {h}% of design"),
                        context: None,
                    });
                }
            }
            if let Some(cc) = battery.cycle_count {
                if cc > 1000 {
                    issues.push(Issue {
                        severity: Severity::Warn,
                        category: TestCategory::Battery,
                        code: IssueCode::new("BATTERY_HIGH_CYCLES"),
                        message: format!("battery cycle count {cc} exceeds 1000"),
                        context: None,
                    });
                }
            }
        }
        TestResult {
            name: self.name().into(),
            category: self.category(),
            mode: TestMode::Auto,
            started_at: started,
            duration_ms: t0.elapsed().as_millis() as u64,
            status,
            details: None,
            issues,
        }
    }
}

// ---------------------------------------------------------------------------
// Network link: at least one ethernet/wifi interface with a MAC and link state.
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct NetworkLinkTest;

impl AutoTest for NetworkLinkTest {
    fn name(&self) -> &'static str {
        "network_link"
    }
    fn category(&self) -> TestCategory {
        TestCategory::Network
    }
    fn applicable(&self, inv: &Inventory) -> bool {
        !inv.network.is_empty()
    }
    fn run(&self, inv: &Inventory) -> TestResult {
        let started = Utc::now();
        let mut issues = Vec::new();
        let mut status = TestStatus::Pass;

        let has_mac = inv.network.iter().any(|i| i.mac.is_some());
        if !has_mac {
            issues.push(Issue {
                severity: Severity::Warn,
                category: TestCategory::Network,
                code: IssueCode::new("NET_NO_MAC"),
                message: "no network interface reported a MAC address".into(),
                context: None,
            });
        }
        if inv.network.iter().all(NetIface::looks_dead) {
            issues.push(Issue {
                severity: Severity::Fail,
                category: TestCategory::Network,
                code: IssueCode::new("NET_NO_LINK"),
                message: "no network interface reports link-up".into(),
                context: None,
            });
            status = TestStatus::Fail;
        }
        TestResult {
            name: self.name().into(),
            category: self.category(),
            mode: TestMode::Auto,
            started_at: started,
            duration_ms: 0,
            status,
            details: None,
            issues,
        }
    }
}

trait NetIfaceExt {
    fn looks_dead(&self) -> bool;
}

impl NetIfaceExt for NetIface {
    fn looks_dead(&self) -> bool {
        // We treat "Wi-Fi with no link" as expected (Wi-Fi needs association); only
        // gate the failure on ethernet interfaces.
        matches!(self.kind, itad_core::NetKind::Ethernet) && self.link_up != Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use itad_core::{
        BatteryInfo, DiskInfo, MemInfo, NetIface, NetKind, NvmeHealth, PowerInfo, SmartAttribute,
    };

    fn inv() -> Inventory {
        Inventory {
            memory: Some(MemInfo {
                total_bytes: 4 * 1024 * 1024 * 1024,
                modules: vec![],
                ecc_capable: None,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn ram_quick_passes_on_healthy_memory() {
        let r = RamQuickTest { buffer_mb: 1, passes: 1 }.run(&inv());
        assert_eq!(r.status, TestStatus::Pass);
        assert!(r.issues.is_empty());
    }

    #[test]
    fn smart_flag_reallocated_sectors_fails() {
        let mut i = inv();
        i.storage.push(DiskInfo {
            device: "/dev/sda".into(),
            smart_supported: Some(true),
            smart_passed: Some(true),
            smart_attributes: vec![SmartAttribute {
                id: 5,
                name: "Reallocated_Sector_Ct".into(),
                value: "100".into(),
                worst: None,
                threshold: None,
                raw: Some("412".into()),
            }],
            ..Default::default()
        });
        let r = SmartSummaryTest.run(&i);
        assert_eq!(r.status, TestStatus::Fail);
        assert!(
            r.issues.iter().any(|x| x.code.0 == "SMART_REALLOCATED_SECTORS"),
            "got {:?}",
            r.issues
        );
    }

    #[test]
    fn smart_passes_when_attrs_clean() {
        let mut i = inv();
        i.storage.push(DiskInfo {
            device: "/dev/sda".into(),
            smart_supported: Some(true),
            smart_passed: Some(true),
            smart_attributes: vec![SmartAttribute {
                id: 5,
                name: "Reallocated_Sector_Ct".into(),
                value: "100".into(),
                worst: None,
                threshold: None,
                raw: Some("0".into()),
            }],
            ..Default::default()
        });
        let r = SmartSummaryTest.run(&i);
        assert_eq!(r.status, TestStatus::Pass);
        assert!(r.issues.is_empty());
    }

    #[test]
    fn nvme_critical_warning_fails() {
        let mut i = inv();
        i.storage.push(DiskInfo {
            device: "/dev/nvme0n1".into(),
            bus: Some(itad_core::DiskBus::Nvme),
            rotational: Some(false),
            nvme_health: Some(NvmeHealth {
                critical_warning: 1,
                temperature_celsius: Some(50),
                available_spare_pct: Some(80),
                available_spare_threshold_pct: Some(10),
                percentage_used: Some(10),
                power_on_hours: None,
                unsafe_shutdowns: None,
                media_errors: None,
            }),
            ..Default::default()
        });
        let r = NvmeHealthTest.run(&i);
        assert_eq!(r.status, TestStatus::Fail);
        assert!(r.issues.iter().any(|x| x.code.0 == "NVME_CRITICAL_WARNING"));
    }

    #[test]
    fn battery_low_health_fails() {
        let mut i = inv();
        i.power = Some(PowerInfo {
            ac_present: Some(true),
            battery: Some(BatteryInfo {
                present: true,
                manufacturer: None,
                model: None,
                serial: None,
                design_capacity_mwh: Some(50_000),
                full_capacity_mwh: Some(15_000),
                cycle_count: Some(1200),
                health_pct: Some(30),
            }),
        });
        let r = BatteryHealthTest.run(&i);
        assert_eq!(r.status, TestStatus::Fail);
        let codes: Vec<_> = r.issues.iter().map(|x| x.code.0.as_str()).collect();
        assert!(codes.contains(&"BATTERY_HEALTH_LOW"));
        assert!(codes.contains(&"BATTERY_HIGH_CYCLES"));
    }

    #[test]
    fn network_link_fails_only_when_all_ethernet_down() {
        let mut i = inv();
        i.network.push(NetIface {
            name: "eth0".into(),
            mac: Some("aa:bb:cc:dd:ee:ff".into()),
            kind: NetKind::Ethernet,
            link_up: Some(false),
            ..Default::default()
        });
        let r = NetworkLinkTest.run(&i);
        assert_eq!(r.status, TestStatus::Fail);
    }

    #[test]
    fn network_link_passes_with_active_ethernet() {
        let mut i = inv();
        i.network.push(NetIface {
            name: "eth0".into(),
            mac: Some("aa:bb:cc:dd:ee:ff".into()),
            kind: NetKind::Ethernet,
            speed_mbps: Some(1000),
            link_up: Some(true),
            ..Default::default()
        });
        let r = NetworkLinkTest.run(&i);
        assert_eq!(r.status, TestStatus::Pass);
    }

    #[test]
    fn applicable_filters() {
        let empty = Inventory::default();
        assert!(!SmartSummaryTest.applicable(&empty));
        assert!(!BatteryHealthTest.applicable(&empty));
        assert!(!NvmeHealthTest.applicable(&empty));
    }
}
