//! Thermal + fan sensors via /sys/class/thermal and /sys/class/hwmon.

use std::fs;
use std::path::Path;

use anyhow::Result;
use itad_core::{FanReading, SensorInfo, ThermalZone};

pub fn probe_from_sys() -> Result<SensorInfo> {
    probe_at(Path::new("/sys/class/thermal"), Path::new("/sys/class/hwmon"))
}

pub fn probe_at(thermal_root: &Path, hwmon_root: &Path) -> Result<SensorInfo> {
    let thermal_zones = read_thermal_zones(thermal_root);
    let fans = read_fans(hwmon_root);
    Ok(SensorInfo { thermal_zones, fans })
}

fn read_thermal_zones(root: &Path) -> Vec<ThermalZone> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(root) else { return out };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("thermal_zone") {
            continue;
        }
        let p = entry.path();
        let zone_type = read_trim(&p.join("type")).unwrap_or_else(|| name.to_string());
        let temp_milli_c = read_trim(&p.join("temp")).and_then(|s| s.parse::<i64>().ok());
        let critical_milli_c = read_critical_temp(&p);
        if let Some(t) = temp_milli_c {
            out.push(ThermalZone {
                name: zone_type,
                temperature_c: t as f32 / 1000.0,
                critical_c: critical_milli_c.map(|c| c as f32 / 1000.0),
            });
        }
    }
    out
}

fn read_critical_temp(zone: &Path) -> Option<i64> {
    let Ok(entries) = fs::read_dir(zone) else { return None };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if let Some(idx) = name.strip_prefix("trip_point_").and_then(|s| s.strip_suffix("_type")) {
            if let Ok(kind) = fs::read_to_string(entry.path()) {
                if kind.trim() == "critical" {
                    let temp_path = zone.join(format!("trip_point_{idx}_temp"));
                    if let Ok(raw) = fs::read_to_string(&temp_path) {
                        if let Ok(t) = raw.trim().parse::<i64>() {
                            return Some(t);
                        }
                    }
                }
            }
        }
    }
    None
}

fn read_fans(hwmon_root: &Path) -> Vec<FanReading> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(hwmon_root) else { return out };
    for entry in entries.flatten() {
        let hwmon_dir = entry.path();
        let chip = read_trim(&hwmon_dir.join("name")).unwrap_or_else(|| "hwmon".into());
        let Ok(files) = fs::read_dir(&hwmon_dir) else { continue };
        for f in files.flatten() {
            let fname = f.file_name();
            let fname = fname.to_string_lossy();
            if let Some(idx) = fname.strip_prefix("fan").and_then(|s| s.strip_suffix("_input")) {
                let label = read_trim(&hwmon_dir.join(format!("fan{idx}_label")))
                    .unwrap_or_else(|| format!("{chip} fan{idx}"));
                if let Some(rpm) = read_trim(&f.path()).and_then(|s| s.parse::<u32>().ok()) {
                    out.push(FanReading { name: label, rpm });
                }
            }
        }
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write(p: &Path, s: &str) {
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(p, s).unwrap();
    }

    #[test]
    fn reads_thermal_zone_with_critical_point() {
        let thermal = TempDir::new().unwrap();
        let hwmon = TempDir::new().unwrap();
        let zone = thermal.path().join("thermal_zone0");
        write(&zone.join("type"), "x86_pkg_temp\n");
        write(&zone.join("temp"), "42000\n");
        write(&zone.join("trip_point_0_type"), "critical\n");
        write(&zone.join("trip_point_0_temp"), "100000\n");
        let info = probe_at(thermal.path(), hwmon.path()).unwrap();
        assert_eq!(info.thermal_zones.len(), 1);
        let z = &info.thermal_zones[0];
        assert_eq!(z.name, "x86_pkg_temp");
        assert!((z.temperature_c - 42.0).abs() < 0.001);
        assert_eq!(z.critical_c, Some(100.0));
    }

    #[test]
    fn reads_fan_with_label() {
        let thermal = TempDir::new().unwrap();
        let hwmon = TempDir::new().unwrap();
        let chip = hwmon.path().join("hwmon0");
        write(&chip.join("name"), "thinkpad\n");
        write(&chip.join("fan1_input"), "3200\n");
        write(&chip.join("fan1_label"), "CPU fan\n");
        let info = probe_at(thermal.path(), hwmon.path()).unwrap();
        assert_eq!(info.fans.len(), 1);
        assert_eq!(info.fans[0].name, "CPU fan");
        assert_eq!(info.fans[0].rpm, 3200);
    }

    #[test]
    fn missing_dirs_return_empty() {
        let info = probe_at(Path::new("/nonexistent/a"), Path::new("/nonexistent/b")).unwrap();
        assert!(info.thermal_zones.is_empty());
        assert!(info.fans.is_empty());
    }
}
