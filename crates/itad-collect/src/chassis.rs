//! Chassis info from `/sys/class/dmi/id`. Doesn't need root and works on
//! any modern Linux system with SMBIOS-aware firmware (virtually everything
//! x86_64 we'd ITAD).

use std::fs;
use std::path::Path;

use anyhow::Result;
use itad_core::ChassisInfo;

const DMI_BASE: &str = "/sys/class/dmi/id";

pub fn probe_from_sys() -> Result<Option<ChassisInfo>> {
    probe_from_path(Path::new(DMI_BASE))
}

pub fn probe_from_path(base: &Path) -> Result<Option<ChassisInfo>> {
    if !base.exists() {
        return Ok(None);
    }
    let vendor = read_clean(&base.join("sys_vendor"));
    let product = read_clean(&base.join("product_name"));
    let version = read_clean(&base.join("product_version"));
    let serial = read_clean(&base.join("product_serial"));
    let chassis_type_raw = read_clean(&base.join("chassis_type"));
    let chassis_type = chassis_type_raw.and_then(|n| n.parse::<u8>().ok().map(chassis_type_name));
    // SMBIOS Type 3 asset tag is owner-applied (the sticker on the chassis).
    // Type 1 product_sku is the OEM configuration code (e.g. HP "B69YSUA#ABA").
    let asset_tag = read_clean(&base.join("chassis_asset_tag"));
    let sku = read_clean(&base.join("product_sku"));

    if vendor.is_none() && product.is_none() && serial.is_none() {
        return Ok(None);
    }

    Ok(Some(ChassisInfo {
        vendor,
        product,
        version,
        serial,
        chassis_type: chassis_type.map(str::to_string),
        asset_tag,
        sku,
    }))
}

fn read_clean(path: &Path) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed == "Default string"
        || trimmed == "To Be Filled By O.E.M."
        || trimmed.eq_ignore_ascii_case("system serial number")
        || trimmed.eq_ignore_ascii_case("not specified")
        || trimmed.eq_ignore_ascii_case("none")
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// SMBIOS spec chassis-type codes — common ones only.
pub fn chassis_type_name(code: u8) -> &'static str {
    match code {
        1 => "Other",
        2 => "Unknown",
        3 => "Desktop",
        4 => "Low Profile Desktop",
        5 => "Pizza Box",
        6 => "Mini Tower",
        7 => "Tower",
        8 => "Portable",
        9 => "Laptop",
        10 => "Notebook",
        11 => "Hand Held",
        12 => "Docking Station",
        13 => "All in One",
        14 => "Sub Notebook",
        15 => "Space-saving",
        16 => "Lunch Box",
        17 => "Main Server Chassis",
        18 => "Expansion Chassis",
        23 => "Rack Mount Chassis",
        30 => "Tablet",
        31 => "Convertible",
        32 => "Detachable",
        _ => "Unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write(dir: &TempDir, name: &str, contents: &str) {
        fs::write(dir.path().join(name), contents).unwrap();
    }

    #[test]
    fn reads_basic_dmi_layout() {
        let dir = TempDir::new().unwrap();
        write(&dir, "sys_vendor", "Dell Inc.\n");
        write(&dir, "product_name", "OptiPlex 7050\n");
        write(&dir, "product_serial", "5DKL3Q2\n");
        write(&dir, "chassis_type", "3\n");
        let info = probe_from_path(dir.path()).unwrap().unwrap();
        assert_eq!(info.vendor.as_deref(), Some("Dell Inc."));
        assert_eq!(info.product.as_deref(), Some("OptiPlex 7050"));
        assert_eq!(info.serial.as_deref(), Some("5DKL3Q2"));
        assert_eq!(info.chassis_type.as_deref(), Some("Desktop"));
        assert!(info.asset_tag.is_none());
        assert!(info.sku.is_none());
    }

    #[test]
    fn picks_up_asset_tag_and_sku() {
        let dir = TempDir::new().unwrap();
        write(&dir, "sys_vendor", "HP\n");
        write(&dir, "product_name", "HP EliteBook X G1a 14 inch Notebook\n");
        write(&dir, "chassis_asset_tag", "CTL-LAPTOP-0042\n");
        write(&dir, "product_sku", "B69YSUA#ABA\n");
        write(&dir, "chassis_type", "10\n");
        let info = probe_from_path(dir.path()).unwrap().unwrap();
        assert_eq!(info.asset_tag.as_deref(), Some("CTL-LAPTOP-0042"));
        assert_eq!(info.sku.as_deref(), Some("B69YSUA#ABA"));
        assert_eq!(info.chassis_type.as_deref(), Some("Notebook"));
    }

    #[test]
    fn skips_default_oem_strings() {
        let dir = TempDir::new().unwrap();
        write(&dir, "sys_vendor", "Default string\n");
        write(&dir, "product_serial", "To Be Filled By O.E.M.\n");
        let info = probe_from_path(dir.path()).unwrap();
        assert!(info.is_none());
    }

    #[test]
    fn missing_base_returns_none() {
        let info = probe_from_path(Path::new("/nonexistent/dmi/path")).unwrap();
        assert!(info.is_none());
    }

    #[test]
    fn chassis_type_name_known_codes() {
        assert_eq!(chassis_type_name(3), "Desktop");
        assert_eq!(chassis_type_name(9), "Laptop");
        assert_eq!(chassis_type_name(10), "Notebook");
        assert_eq!(chassis_type_name(99), "Unknown");
    }
}
