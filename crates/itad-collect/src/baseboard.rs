//! Baseboard / motherboard probe. Reads SMBIOS Type 2 fields from
//! `/sys/class/dmi/id/board_*` (no root required) and augments with
//! `dmidecode --type 16` for Maximum Capacity / Number Of Devices — the
//! refurb-relevant "how much RAM does this board take?" answer.

use std::fs;
use std::path::Path;

use anyhow::Result;
use itad_core::BaseboardInfo;

const DMI_BASE: &str = "/sys/class/dmi/id";

pub fn probe_from_sys() -> Result<Option<BaseboardInfo>> {
    let from_dmi = probe_from_path(Path::new(DMI_BASE))?;
    let mut bb = from_dmi.unwrap_or_default();

    // dmidecode -t 16 is root-only on most systems; treat as optional.
    if let Ok(Some(out)) = crate::cmd::run_optional("dmidecode", &["--type", "16"]) {
        let (mem_max, mem_slots) = parse_type16(&out);
        bb.mem_max_bytes = mem_max.or(bb.mem_max_bytes);
        bb.mem_slots = mem_slots.or(bb.mem_slots);
    }

    if bb_is_empty(&bb) {
        Ok(None)
    } else {
        Ok(Some(bb))
    }
}

pub fn probe_from_path(base: &Path) -> Result<Option<BaseboardInfo>> {
    if !base.exists() {
        return Ok(None);
    }
    let manufacturer = read_clean(&base.join("board_vendor"));
    let product = read_clean(&base.join("board_name"));
    let version = read_clean(&base.join("board_version"));
    let serial = read_clean(&base.join("board_serial"));
    let asset_tag = read_clean(&base.join("board_asset_tag"));
    let bb = BaseboardInfo {
        manufacturer,
        product,
        version,
        serial,
        asset_tag,
        mem_max_bytes: None,
        mem_slots: None,
    };
    if bb_is_empty(&bb) {
        Ok(None)
    } else {
        Ok(Some(bb))
    }
}

/// Parse `dmidecode --type 16` (Physical Memory Array). Returns
/// (mem_max_bytes, mem_slots). Both Option — missing fields stay None.
pub fn parse_type16(text: &str) -> (Option<u64>, Option<u32>) {
    let mut mem_max: Option<u64> = None;
    let mut mem_slots: Option<u32> = None;
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Maximum Capacity:") {
            mem_max = parse_capacity(rest.trim());
        } else if let Some(rest) = t.strip_prefix("Number Of Devices:") {
            mem_slots = rest.trim().parse().ok();
        }
    }
    (mem_max, mem_slots)
}

fn parse_capacity(s: &str) -> Option<u64> {
    let s = s.trim();
    let mut parts = s.split_whitespace();
    let num: u64 = parts.next()?.parse().ok()?;
    let unit = parts.next().unwrap_or("MB");
    let bytes = match unit {
        "kB" | "KB" => num.saturating_mul(1024),
        "MB" => num.saturating_mul(1024 * 1024),
        "GB" => num.saturating_mul(1024 * 1024 * 1024),
        "TB" => num.saturating_mul(1024 * 1024 * 1024 * 1024),
        _ => return None,
    };
    Some(bytes)
}

fn bb_is_empty(b: &BaseboardInfo) -> bool {
    b.manufacturer.is_none()
        && b.product.is_none()
        && b.version.is_none()
        && b.serial.is_none()
        && b.asset_tag.is_none()
        && b.mem_max_bytes.is_none()
        && b.mem_slots.is_none()
}

fn read_clean(path: &Path) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed == "Default string"
        || trimmed == "To Be Filled By O.E.M."
        || trimmed.eq_ignore_ascii_case("not specified")
        || trimmed.eq_ignore_ascii_case("none")
    {
        return None;
    }
    Some(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn reads_board_dmi_layout() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("board_vendor"), "HP\n").unwrap();
        fs::write(dir.path().join("board_name"), "8D08\n").unwrap();
        fs::write(dir.path().join("board_serial"), "PUPLE00WBKJ01W\n").unwrap();
        fs::write(dir.path().join("board_asset_tag"), "ASSET-42\n").unwrap();
        let bb = probe_from_path(dir.path()).unwrap().unwrap();
        assert_eq!(bb.manufacturer.as_deref(), Some("HP"));
        assert_eq!(bb.product.as_deref(), Some("8D08"));
        assert_eq!(bb.serial.as_deref(), Some("PUPLE00WBKJ01W"));
        assert_eq!(bb.asset_tag.as_deref(), Some("ASSET-42"));
    }

    #[test]
    fn parses_type16_capacity_and_slots() {
        let dmi = "\
Handle 0x0008, DMI type 16, 23 bytes
Physical Memory Array
\tLocation: System Board Or Motherboard
\tUse: System Memory
\tError Correction Type: None
\tMaximum Capacity: 32 GB
\tError Information Handle: Not Provided
\tNumber Of Devices: 4
";
        let (max, slots) = parse_type16(dmi);
        assert_eq!(max, Some(32 * 1024 * 1024 * 1024));
        assert_eq!(slots, Some(4));
    }

    #[test]
    fn parses_type16_with_tb_capacity() {
        let dmi = "Maximum Capacity: 2 TB\nNumber Of Devices: 16\n";
        let (max, slots) = parse_type16(dmi);
        assert_eq!(max, Some(2 * 1024_u64.pow(4)));
        assert_eq!(slots, Some(16));
    }

    #[test]
    fn empty_path_returns_none() {
        let bb = probe_from_path(Path::new("/no/such/dmi")).unwrap();
        assert!(bb.is_none());
    }

    #[test]
    fn skips_placeholder_strings() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("board_vendor"), "Default string\n").unwrap();
        fs::write(dir.path().join("board_serial"), "To Be Filled By O.E.M.\n").unwrap();
        let bb = probe_from_path(dir.path()).unwrap();
        assert!(bb.is_none());
    }
}
