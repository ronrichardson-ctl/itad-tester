//! Power probe: AC adapter presence + battery design vs full capacity + cycle count.
//! Reads /sys/class/power_supply/* — same data ACPI exposes, no extra dependencies.

use std::fs;
use std::path::Path;

use anyhow::Result;
use itad_core::{BatteryInfo, PowerInfo};

const POWER_BASE: &str = "/sys/class/power_supply";

pub fn probe_from_sys() -> Result<PowerInfo> {
    probe_at(Path::new(POWER_BASE))
}

pub fn probe_at(base: &Path) -> Result<PowerInfo> {
    let mut ac_present = None;
    let mut battery: Option<BatteryInfo> = None;
    let Ok(entries) = fs::read_dir(base) else {
        return Ok(PowerInfo { ac_present: None, battery: None });
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let kind = read_trim(&path.join("type")).unwrap_or_default();
        match kind.as_str() {
            "Mains" => {
                if let Some(v) = read_trim(&path.join("online")) {
                    ac_present = Some(v == "1");
                }
            }
            "Battery" => {
                battery = Some(read_battery(&path));
            }
            _ => {}
        }
    }
    Ok(PowerInfo { ac_present, battery })
}

fn read_battery(path: &Path) -> BatteryInfo {
    let manufacturer = read_trim(&path.join("manufacturer"));
    let model = read_trim(&path.join("model_name"));
    let serial = read_trim(&path.join("serial_number"));
    let cycle_count = read_trim(&path.join("cycle_count")).and_then(|s| s.parse::<u32>().ok());
    // Some machines expose mWh (energy_full_design / energy_full), others mAh (charge_*).
    // Read both and prefer energy_* if present (mWh).
    let design = read_uwh(&path.join("energy_full_design"))
        .or_else(|| read_uah_to_uwh(&path.join("charge_full_design"), &path.join("voltage_min_design")));
    let full = read_uwh(&path.join("energy_full"))
        .or_else(|| read_uah_to_uwh(&path.join("charge_full"), &path.join("voltage_min_design")));
    // Convert micro-Wh -> milli-Wh
    let design_mwh = design.map(|uwh| uwh / 1000);
    let full_mwh = full.map(|uwh| uwh / 1000);
    let health_pct = match (design_mwh, full_mwh) {
        (Some(d), Some(f)) if d > 0 => Some(((f * 100) / d).min(100) as u8),
        _ => None,
    };
    BatteryInfo {
        present: true,
        manufacturer,
        model,
        serial,
        design_capacity_mwh: design_mwh,
        full_capacity_mwh: full_mwh,
        cycle_count,
        health_pct,
    }
}

fn read_uwh(p: &Path) -> Option<u64> {
    read_trim(p)?.parse().ok()
}

fn read_uah_to_uwh(charge_p: &Path, voltage_p: &Path) -> Option<u64> {
    let charge_uah: u64 = read_trim(charge_p)?.parse().ok()?;
    let voltage_uv: u64 = read_trim(voltage_p)?.parse().ok()?;
    // uWh = uAh * uV / 1_000_000
    Some(charge_uah.saturating_mul(voltage_uv) / 1_000_000)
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

    fn write(path: &Path, s: &str) {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(path, s).unwrap();
    }

    #[test]
    fn ac_only_no_battery() {
        let dir = TempDir::new().unwrap();
        let ac = dir.path().join("AC");
        write(&ac.join("type"), "Mains\n");
        write(&ac.join("online"), "1\n");
        let info = probe_at(dir.path()).unwrap();
        assert_eq!(info.ac_present, Some(true));
        assert!(info.battery.is_none());
    }

    #[test]
    fn battery_health_pct_computed_from_energy() {
        let dir = TempDir::new().unwrap();
        let bat = dir.path().join("BAT0");
        write(&bat.join("type"), "Battery\n");
        // 50_000_000 µWh full, 100_000_000 µWh design -> 50% health
        write(&bat.join("energy_full_design"), "100000000\n");
        write(&bat.join("energy_full"), "50000000\n");
        write(&bat.join("cycle_count"), "412\n");
        write(&bat.join("manufacturer"), "Samsung SDI\n");
        let info = probe_at(dir.path()).unwrap();
        let b = info.battery.unwrap();
        assert_eq!(b.health_pct, Some(50));
        assert_eq!(b.design_capacity_mwh, Some(100_000));
        assert_eq!(b.full_capacity_mwh, Some(50_000));
        assert_eq!(b.cycle_count, Some(412));
        assert_eq!(b.manufacturer.as_deref(), Some("Samsung SDI"));
    }

    #[test]
    fn battery_health_pct_from_charge_when_no_energy() {
        let dir = TempDir::new().unwrap();
        let bat = dir.path().join("BAT0");
        write(&bat.join("type"), "Battery\n");
        // 5000 mAh design, 4000 mAh full, at 11.4 V -> design = 57 Wh, full = 45.6 Wh -> 80%
        write(&bat.join("charge_full_design"), "5000000\n"); // µAh
        write(&bat.join("charge_full"), "4000000\n"); // µAh
        write(&bat.join("voltage_min_design"), "11400000\n"); // µV
        let info = probe_at(dir.path()).unwrap();
        let b = info.battery.unwrap();
        assert_eq!(b.health_pct, Some(80));
    }

    #[test]
    fn missing_battery_means_none() {
        let dir = TempDir::new().unwrap();
        let info = probe_at(dir.path()).unwrap();
        assert!(info.battery.is_none());
        assert!(info.ac_present.is_none());
    }
}
