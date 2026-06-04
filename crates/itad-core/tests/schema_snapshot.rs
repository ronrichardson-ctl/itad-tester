//! Schema-stability guardrail.
//!
//! Serializes a fully-populated `ResultDocument` (the "sentinel") and snapshots
//! the resulting JSON. The sentinel sets every `Option` to `Some`, every `Vec`
//! to at least one element, and exercises representative enum variants, so the
//! snapshot captures the full wire/disk shape consumed by downstream importers.
//!
//! A field rename, removal, retag, or `serde` attribute change shifts the JSON
//! and fails this test — which is the point. In CI (`CI=true`) `insta` fails on
//! any diff instead of rewriting the snapshot.
//!
//! When a schema change is **intentional**:
//!   1. Make the change.
//!   2. Regenerate the snapshot: `INSTA_UPDATE=always cargo test -p itad-core --test schema_snapshot`
//!      (or `cargo insta review` if you have cargo-insta installed).
//!   3. Bump `SCHEMA_VERSION` in the same commit — minor for additive, major for
//!      breaking. The snapshot embeds `schema_version`, so forgetting to bump it
//!      shows up directly in the snapshot diff under review.
//!
//! All values here are FIXED (timestamps, UUID, agent version) so the snapshot
//! is deterministic. In particular `agent.version` is a sentinel string, NOT
//! `CARGO_PKG_VERSION` — bumping the app version must not churn this snapshot.

use chrono::{DateTime, Utc};
use uuid::Uuid;

use itad_core::id::{IdConfidence, IdKind, IdSource, UnitId};
use itad_core::inventory::{
    AudioDevice, AudioKind, BaseboardInfo, BatteryInfo, BluetoothAdapter, CameraInfo, ChassisInfo,
    CpuCache, CpuInfo, DiskBus, DiskInfo, DisplayInfo, EdidInfo, FanReading, FirmwareInfo, GpuInfo,
    Inventory, MemInfo, MemModule, NetIface, NetKind, NvmeHealth, PowerInfo, SensorInfo,
    SmartAttribute, ThermalZone, TpmInfo, UsbController,
};
use itad_core::issue::{Issue, Severity};
use itad_core::result::{AgentMeta, ResultDocument, SchemaVersion, Verdict};
use itad_core::test::{TestCategory, TestMode, TestResult, TestStatus};

fn ts(s: &str) -> DateTime<Utc> {
    s.parse().expect("fixed RFC3339 timestamp")
}

fn sentinel_inventory() -> Inventory {
    Inventory {
        cpu: Some(CpuInfo {
            vendor: "GenuineIntel".into(),
            model: "Intel(R) Core(TM) i7-1260P".into(),
            physical_cores: 12,
            logical_cores: 16,
            max_clock_mhz: Some(4700),
            min_clock_mhz: Some(400),
            microcode: Some("0x42c".into()),
            flags: vec!["sse4_2".into(), "avx2".into(), "vmx".into()],
            virtualization: Some(true),
            family: Some(6),
            model_id: Some(154),
            stepping: Some(3),
            socket: Some("BGA1744".into()),
            performance_cores: Some(4),
            efficiency_cores: Some(8),
            cache: Some(CpuCache {
                l1d_bytes: Some(48 * 1024),
                l1i_bytes: Some(32 * 1024),
                l2_bytes: Some(1280 * 1024),
                l3_bytes: Some(18 * 1024 * 1024),
            }),
        }),
        memory: Some(MemInfo {
            total_bytes: 16 * 1024 * 1024 * 1024,
            modules: vec![MemModule {
                slot: "Controller0-ChannelA-DIMM0".into(),
                size_bytes: Some(8 * 1024 * 1024 * 1024),
                speed_mts: Some(4800),
                manufacturer: Some("Samsung".into()),
                part_number: Some("M425R1GB4BB0-CQKOL".into()),
                serial: Some("4231ABCD".into()),
                form_factor: Some("SODIMM".into()),
                memory_type: Some("DDR5".into()),
                populated: true,
            }],
            ecc_capable: Some(false),
        }),
        storage: vec![DiskInfo {
            device: "/dev/nvme0n1".into(),
            model: Some("Samsung SSD 980 PRO 1TB".into()),
            serial: Some("S5GXNX0R12345A".into()),
            firmware: Some("5B2QGXA7".into()),
            size_bytes: Some(1_000_204_886_016),
            bus: Some(DiskBus::Nvme),
            rotational: Some(false),
            smart_supported: Some(true),
            smart_passed: Some(true),
            smart_attributes: vec![SmartAttribute {
                id: 194,
                name: "Temperature_Celsius".into(),
                value: "061".into(),
                worst: Some("055".into()),
                threshold: Some("000".into()),
                raw: Some("39".into()),
            }],
            temperature_celsius: Some(39),
            nvme_health: Some(NvmeHealth {
                critical_warning: 0,
                temperature_celsius: Some(39),
                available_spare_pct: Some(100),
                available_spare_threshold_pct: Some(10),
                percentage_used: Some(2),
                power_on_hours: Some(1234),
                unsafe_shutdowns: Some(7),
                media_errors: Some(0),
            }),
        }],
        gpu: vec![GpuInfo {
            vendor: Some("Intel Corporation".into()),
            model: Some("Iris Xe Graphics".into()),
            pci_id: Some("8086:46a6".into()),
            driver: Some("i915".into()),
            vram_bytes: Some(128 * 1024 * 1024),
            vram_dynamic: Some(true),
            subsystem_id: Some("8D08103C".into()),
            edid: Some(EdidInfo {
                manufacturer: Some("BOE".into()),
                model: Some("0x095F".into()),
                serial: Some("0".into()),
                year: Some(2022),
                native_resolution: Some((1920, 1200)),
            }),
        }],
        displays: vec![DisplayInfo {
            connector: "eDP-1".into(),
            builtin: true,
            manufacturer: Some("BOE".into()),
            model: Some("NE140WUM-N6G".into()),
            serial: Some("0".into()),
            year: Some(2022),
            native_resolution: Some((1920, 1200)),
            current_resolution: Some((1920, 1200)),
            refresh_hz: Some(60),
            size_mm: Some((302, 188)),
        }],
        network: vec![NetIface {
            name: "enp0s31f6".into(),
            mac: Some("a4:bb:6d:00:11:22".into()),
            kind: NetKind::Ethernet,
            speed_mbps: Some(1000),
            link_up: Some(true),
            driver: Some("e1000e".into()),
            vendor: Some("Intel Corporation".into()),
            model: Some("Ethernet Connection (16) I219-LM".into()),
            is_virtual: false,
            internal: false,
            mtu: Some(1500),
            duplex: Some("full".into()),
        }],
        firmware: Some(FirmwareInfo {
            vendor: Some("Dell Inc.".into()),
            version: Some("1.14.0".into()),
            release_date: Some("06/01/2023".into()),
            uefi: true,
            secure_boot: Some(true),
            tpm: Some(TpmInfo {
                present: true,
                version: Some("2.0".into()),
                manufacturer: Some("STMicroelectronics".into()),
            }),
        }),
        baseboard: Some(BaseboardInfo {
            manufacturer: Some("Dell Inc.".into()),
            product: Some("0ABCDE".into()),
            version: Some("A00".into()),
            serial: Some("/5DKL3Q2/CN1234".into()),
            asset_tag: Some("Not Specified".into()),
            mem_max_bytes: Some(64 * 1024 * 1024 * 1024),
            mem_slots: Some(2),
        }),
        power: Some(PowerInfo {
            ac_present: Some(true),
            battery: Some(BatteryInfo {
                present: true,
                manufacturer: Some("SMP".into()),
                model: Some("DELL ABCD123".into()),
                serial: Some("0001".into()),
                design_capacity_mwh: Some(60_000),
                full_capacity_mwh: Some(54_000),
                cycle_count: Some(142),
                health_pct: Some(90),
            }),
        }),
        sensors: Some(SensorInfo {
            thermal_zones: vec![ThermalZone {
                name: "x86_pkg_temp".into(),
                temperature_c: 45.0,
                critical_c: Some(100.0),
            }],
            fans: vec![FanReading {
                name: "Processor Fan".into(),
                rpm: 2400,
            }],
        }),
        chassis: Some(ChassisInfo {
            vendor: Some("Dell Inc.".into()),
            product: Some("Latitude 7430".into()),
            version: Some("Not Specified".into()),
            serial: Some("5DKL3Q2".into()),
            chassis_type: Some("Laptop".into()),
            asset_tag: Some("CTL-00042".into()),
            sku: Some("0ABC".into()),
        }),
        audio: vec![AudioDevice {
            id: Some("sof-hda-dsp".into()),
            vendor: Some("Intel Corporation".into()),
            model: Some("Alder Lake PCH-P High Definition Audio".into()),
            driver: Some("snd_hda_intel".into()),
            kind: Some(AudioKind::Hda),
        }],
        usb_controllers: vec![UsbController {
            vendor: Some("Intel Corporation".into()),
            model: Some("Alder Lake-P Thunderbolt 4 USB Controller".into()),
            pci_id: Some("0000:00:0d.0".into()),
            driver: Some("xhci_hcd".into()),
            usb_version: Some("4.0".into()),
            port_count: Some(2),
        }],
        cameras: vec![CameraInfo {
            device: "/dev/video0".into(),
            name: Some("Integrated Webcam".into()),
            driver: Some("uvcvideo".into()),
        }],
        bluetooth: Some(BluetoothAdapter {
            name: Some("hci0".into()),
            address: Some("a4:bb:6d:00:33:44".into()),
            manufacturer: Some("Intel Corp.".into()),
        }),
    }
}

fn sentinel_document() -> ResultDocument {
    ResultDocument {
        schema_version: SchemaVersion::default(),
        run_uuid: Uuid::parse_str("00000000-0000-4000-8000-00000000abcd").unwrap(),
        agent: AgentMeta {
            name: "itad-tester".into(),
            // Fixed sentinel — NOT CARGO_PKG_VERSION; see module docs.
            version: "0.0.0-sentinel".into(),
            iso_build: Some("00000000".into()),
        },
        technician: Some("Sentinel Tech".into()),
        started_at: ts("2026-01-02T03:04:05Z"),
        finished_at: ts("2026-01-02T03:14:05Z"),
        unit_id: UnitId {
            canonical: "DELL-5DKL3Q2".into(),
            sources: vec![
                IdSource {
                    kind: IdKind::BiosSerial,
                    value: "5DKL3Q2".into(),
                    confidence: IdConfidence::High,
                },
                IdSource {
                    kind: IdKind::Mac,
                    value: "a4:bb:6d:00:11:22".into(),
                    confidence: IdConfidence::Medium,
                },
            ],
            manually_overridden: false,
        },
        inventory: sentinel_inventory(),
        tests: vec![
            TestResult {
                name: "ram_quick".into(),
                category: TestCategory::Ram,
                mode: TestMode::Auto,
                started_at: ts("2026-01-02T03:05:00Z"),
                duration_ms: 47_220,
                status: TestStatus::Pass,
                details: Some(serde_json::json!({ "bytes_tested": 1_073_741_824u64 })),
                issues: vec![],
            },
            TestResult {
                name: "display_visual".into(),
                category: TestCategory::Display,
                mode: TestMode::Interactive,
                started_at: ts("2026-01-02T03:10:00Z"),
                duration_ms: 8_000,
                status: TestStatus::Fail,
                details: Some(serde_json::json!({ "technician_note": "dead pixel column" })),
                issues: vec![Issue {
                    severity: Severity::Fail,
                    category: TestCategory::Display,
                    code: "DISPLAY_DEAD_PIXELS".into(),
                    message: "Technician reported a dead pixel column".into(),
                    context: Some(serde_json::json!({ "connector": "eDP-1" })),
                }],
            },
        ],
        issues: vec![
            Issue {
                severity: Severity::Fail,
                category: TestCategory::Display,
                code: "DISPLAY_DEAD_PIXELS".into(),
                message: "Technician reported a dead pixel column".into(),
                context: Some(serde_json::json!({ "connector": "eDP-1" })),
            },
            Issue {
                severity: Severity::Warn,
                category: TestCategory::Battery,
                code: "BATTERY_WEAR_HIGH".into(),
                message: "Battery health at 90% of design capacity".into(),
                context: Some(serde_json::json!({ "health_pct": 90 })),
            },
            Issue {
                severity: Severity::Info,
                category: TestCategory::Firmware,
                code: "SECURE_BOOT_ENABLED".into(),
                message: "Secure Boot is enabled".into(),
                context: None,
            },
        ],
        verdict: Verdict::Fail,
    }
}

#[test]
fn result_document_schema_snapshot() {
    insta::assert_json_snapshot!("result_document", sentinel_document());
}
