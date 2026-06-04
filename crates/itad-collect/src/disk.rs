//! Disk probe. Enumerates block devices from `/sys/block`, reads model/serial/size
//! from sysfs, and (optionally) augments with `smartctl --info -j` or
//! `nvme smart-log-add <dev> -o json`. Strictly read-only.

use std::fs;
use std::path::Path;

use anyhow::Result;
use itad_core::{DiskBus, DiskInfo, NvmeHealth, SmartAttribute};
use tracing::warn;

/// Enumerate disks from /sys/block, filtering out loop / ram / zram / dm devices.
pub fn enumerate_disks_at(sys_block: &Path) -> Result<Vec<DiskInfo>> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(sys_block) else {
        return Ok(out);
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !is_real_disk_name(&name) {
            continue;
        }
        let dev_path = entry.path();
        let disk = read_disk_attrs(&dev_path, &name);
        out.push(disk);
    }
    out.sort_by(|a, b| a.device.cmp(&b.device));
    Ok(out)
}

pub fn enumerate_disks() -> Result<Vec<DiskInfo>> {
    enumerate_disks_at(Path::new("/sys/block"))
}

fn is_real_disk_name(name: &str) -> bool {
    !(name.starts_with("loop")
        || name.starts_with("ram")
        || name.starts_with("zram")
        || name.starts_with("dm-")
        || name.starts_with("sr")
        || name.starts_with("md")
        || name.starts_with("zd"))
}

fn read_disk_attrs(sys_path: &Path, name: &str) -> DiskInfo {
    let device = format!("/dev/{name}");
    let model = read_trim(&sys_path.join("device/model"))
        .or_else(|| read_trim(&sys_path.join("device/name")));
    let serial = read_trim(&sys_path.join("device/serial"))
        .or_else(|| read_trim(&sys_path.join("device/wwid")));
    let firmware = read_trim(&sys_path.join("device/firmware_rev"))
        .or_else(|| read_trim(&sys_path.join("device/rev")));
    // size = sectors * 512
    let size_bytes = read_trim(&sys_path.join("size"))
        .and_then(|s| s.parse::<u64>().ok())
        .map(|sectors| sectors.saturating_mul(512));
    let rotational = read_trim(&sys_path.join("queue/rotational"))
        .and_then(|s| s.parse::<u8>().ok())
        .map(|n| n == 1);
    let bus = classify_bus(name);
    DiskInfo {
        device,
        model,
        serial,
        firmware,
        size_bytes,
        bus: Some(bus),
        rotational,
        smart_supported: None,
        smart_passed: None,
        smart_attributes: Vec::new(),
        temperature_celsius: None,
        nvme_health: None,
    }
}

fn classify_bus(name: &str) -> DiskBus {
    if name.starts_with("nvme") {
        DiskBus::Nvme
    } else if name.starts_with("sd") {
        DiskBus::Sata
    } else if name.starts_with("mmcblk") {
        DiskBus::Mmc
    } else {
        DiskBus::Unknown
    }
}

fn read_trim(p: &Path) -> Option<String> {
    let raw = fs::read_to_string(p).ok()?;
    let t = raw.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

/// Parse `smartctl --info -j` JSON output. Tolerant of missing fields — different
/// drives report different attribute sets.
pub fn parse_smartctl_json(json: &str) -> Result<SmartctlSummary> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let smart_supported = v
        .pointer("/smart_support/available")
        .and_then(serde_json::Value::as_bool);
    let smart_passed = v
        .pointer("/smart_status/passed")
        .and_then(serde_json::Value::as_bool);
    let mut attributes = Vec::new();
    if let Some(table) = v.pointer("/ata_smart_attributes/table").and_then(|x| x.as_array()) {
        for row in table {
            let id = row.get("id").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32;
            let name = row
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("UNKNOWN")
                .to_string();
            let value = row
                .get("value")
                .map(|v| v.to_string().trim_matches('"').to_string())
                .unwrap_or_default();
            let worst = row.get("worst").map(|v| v.to_string().trim_matches('"').to_string());
            let threshold = row.get("thresh").map(|v| v.to_string().trim_matches('"').to_string());
            let raw_value = row
                .pointer("/raw/string")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
                .or_else(|| row.pointer("/raw/value").map(|v| v.to_string()));
            attributes.push(SmartAttribute {
                id,
                name,
                value,
                worst,
                threshold,
                raw: raw_value,
            });
        }
    }
    Ok(SmartctlSummary {
        smart_supported,
        smart_passed,
        attributes,
    })
}

#[derive(Debug, Clone, Default)]
pub struct SmartctlSummary {
    pub smart_supported: Option<bool>,
    pub smart_passed: Option<bool>,
    pub attributes: Vec<SmartAttribute>,
}

/// Parse `nvme smart-log <dev> -o json` output.
pub fn parse_nvme_smart_log(json: &str) -> Result<NvmeHealth> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let f = |key: &str| v.get(key).and_then(serde_json::Value::as_u64);
    Ok(NvmeHealth {
        critical_warning: f("critical_warning").unwrap_or(0) as u32,
        temperature_celsius: v
            .get("temperature")
            .and_then(serde_json::Value::as_u64)
            .map(|kelvin_or_c| {
                // smart-log reports Kelvin for raw; nvme-cli converts to C in newer versions.
                // Heuristic: if value > 200, assume Kelvin.
                if kelvin_or_c > 200 {
                    (kelvin_or_c as i64 - 273) as i32
                } else {
                    kelvin_or_c as i32
                }
            }),
        available_spare_pct: f("avail_spare").map(|x| x as u8),
        available_spare_threshold_pct: f("spare_thresh").map(|x| x as u8),
        percentage_used: f("percent_used").map(|x| x.min(255) as u8),
        power_on_hours: f("power_on_hours"),
        unsafe_shutdowns: f("unsafe_shutdowns"),
        media_errors: f("media_errors"),
    })
}

/// Augment a disk's SMART/NVMe info by shelling out to smartctl / nvme.
/// Failures are logged but don't abort the inventory.
pub fn augment_with_smart(disk: &mut DiskInfo) {
    use crate::cmd;

    let dev = &disk.device;
    match cmd::run_optional("smartctl", &["-i", "-A", "-H", "-j", dev]) {
        Ok(Some(output)) => match parse_smartctl_json(&output) {
            Ok(s) => {
                disk.smart_supported = s.smart_supported;
                disk.smart_passed = s.smart_passed;
                disk.smart_attributes = s.attributes;
                disk.temperature_celsius = extract_sata_temperature(&disk.smart_attributes);
            }
            Err(e) => warn!("smartctl parse failed for {dev}: {e}"),
        },
        Ok(None) => warn!("smartctl not installed; SMART unavailable"),
        Err(e) => warn!("smartctl failed for {dev}: {e}"),
    }
    if matches!(disk.bus, Some(DiskBus::Nvme)) {
        match cmd::run_optional("nvme", &["smart-log", dev, "-o", "json"]) {
            Ok(Some(output)) => match parse_nvme_smart_log(&output) {
                Ok(h) => {
                    disk.temperature_celsius = h.temperature_celsius;
                    disk.nvme_health = Some(h);
                }
                Err(e) => warn!("nvme smart-log parse failed for {dev}: {e}"),
            },
            Ok(None) => warn!("nvme-cli not installed; NVMe health unavailable"),
            Err(e) => warn!("nvme smart-log failed for {dev}: {e}"),
        }
    }
}

/// SMART attribute 194 = Temperature_Celsius. Raw is usually "35" or "35 (Min/Max 22/42)".
/// Attribute 190 = Airflow_Temperature_Cel — fall back to that if 194 isn't reported.
pub fn extract_sata_temperature(attrs: &[SmartAttribute]) -> Option<i32> {
    let candidates = [194u32, 190];
    for id in candidates {
        if let Some(attr) = attrs.iter().find(|a| a.id == id) {
            let raw = attr.raw.as_deref()?;
            if let Some(first) = raw.split_whitespace().next() {
                if let Ok(n) = first.parse::<i32>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn filters_pseudo_devices() {
        assert!(is_real_disk_name("sda"));
        assert!(is_real_disk_name("nvme0n1"));
        assert!(is_real_disk_name("mmcblk0"));
        assert!(!is_real_disk_name("loop0"));
        assert!(!is_real_disk_name("ram0"));
        assert!(!is_real_disk_name("dm-0"));
        assert!(!is_real_disk_name("sr0"));
    }

    #[test]
    fn classify_bus_recognises_common_prefixes() {
        assert_eq!(classify_bus("nvme0n1"), DiskBus::Nvme);
        assert_eq!(classify_bus("sda"), DiskBus::Sata);
        assert_eq!(classify_bus("mmcblk0"), DiskBus::Mmc);
        assert_eq!(classify_bus("xvda"), DiskBus::Unknown);
    }

    #[test]
    fn enumerate_reads_fake_sys_block() {
        let dir = TempDir::new().unwrap();
        let sda = dir.path().join("sda");
        fs::create_dir_all(sda.join("device")).unwrap();
        fs::create_dir_all(sda.join("queue")).unwrap();
        fs::write(sda.join("size"), "1953525168\n").unwrap(); // ~1TB
        fs::write(sda.join("device/model"), "Samsung SSD 850 EVO\n").unwrap();
        fs::write(sda.join("device/serial"), "S2RBNX0J123456\n").unwrap();
        fs::write(sda.join("queue/rotational"), "0\n").unwrap();

        let loop0 = dir.path().join("loop0");
        fs::create_dir_all(&loop0).unwrap();

        let disks = enumerate_disks_at(dir.path()).unwrap();
        assert_eq!(disks.len(), 1);
        assert_eq!(disks[0].device, "/dev/sda");
        assert_eq!(disks[0].model.as_deref(), Some("Samsung SSD 850 EVO"));
        assert_eq!(disks[0].rotational, Some(false));
        assert_eq!(disks[0].bus, Some(DiskBus::Sata));
        assert_eq!(disks[0].size_bytes, Some(1_953_525_168_u64 * 512));
    }

    #[test]
    fn smartctl_json_parses_minimal() {
        let json = r#"{
            "smart_support":{"available":true,"enabled":true},
            "smart_status":{"passed":true},
            "ata_smart_attributes":{"table":[
                {"id":5,"name":"Reallocated_Sector_Ct","value":100,"worst":100,"thresh":10,"raw":{"value":0,"string":"0"}},
                {"id":9,"name":"Power_On_Hours","value":80,"worst":80,"thresh":0,"raw":{"value":18432,"string":"18432h"}}
            ]}
        }"#;
        let s = parse_smartctl_json(json).unwrap();
        assert_eq!(s.smart_supported, Some(true));
        assert_eq!(s.smart_passed, Some(true));
        assert_eq!(s.attributes.len(), 2);
        assert_eq!(s.attributes[0].id, 5);
        assert_eq!(s.attributes[0].name, "Reallocated_Sector_Ct");
        assert_eq!(s.attributes[1].raw.as_deref(), Some("18432h"));
    }

    #[test]
    fn extracts_sata_temperature_from_attr_194() {
        let attrs = vec![
            SmartAttribute { id: 5, name: "Reallocated_Sector_Ct".into(), value: "100".into(), worst: None, threshold: None, raw: Some("0".into()) },
            SmartAttribute { id: 194, name: "Temperature_Celsius".into(), value: "65".into(), worst: None, threshold: None, raw: Some("35 (Min/Max 22/42)".into()) },
        ];
        assert_eq!(extract_sata_temperature(&attrs), Some(35));
    }

    #[test]
    fn falls_back_to_attr_190_airflow_temp() {
        let attrs = vec![
            SmartAttribute { id: 190, name: "Airflow_Temperature_Cel".into(), value: "60".into(), worst: None, threshold: None, raw: Some("40".into()) },
        ];
        assert_eq!(extract_sata_temperature(&attrs), Some(40));
    }

    #[test]
    fn no_temperature_when_neither_attr_present() {
        let attrs = vec![
            SmartAttribute { id: 5, name: "Reallocated_Sector_Ct".into(), value: "100".into(), worst: None, threshold: None, raw: Some("0".into()) },
        ];
        assert_eq!(extract_sata_temperature(&attrs), None);
    }

    #[test]
    fn nvme_smart_log_parses() {
        let json = r#"{
            "critical_warning":0,"temperature":311,"avail_spare":100,"spare_thresh":10,
            "percent_used":4,"power_on_hours":1234,"unsafe_shutdowns":5,"media_errors":0
        }"#;
        let h = parse_nvme_smart_log(json).unwrap();
        assert_eq!(h.critical_warning, 0);
        // 311 K -> 38 C
        assert_eq!(h.temperature_celsius, Some(38));
        assert_eq!(h.available_spare_pct, Some(100));
        assert_eq!(h.percentage_used, Some(4));
        assert_eq!(h.power_on_hours, Some(1234));
    }
}
