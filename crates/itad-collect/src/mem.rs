//! Memory probe. `/proc/meminfo` gives total bytes; module-level detail (slot,
//! manufacturer, part number, speed) requires `dmidecode --type 17` and is parsed
//! separately so the basic total works even without root / dmidecode.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use itad_core::{MemInfo, MemModule};

pub fn parse_meminfo_total(text: &str) -> Result<u64> {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kib: u64 = rest
                .trim()
                .trim_end_matches("kB")
                .trim()
                .parse()
                .context("parse MemTotal")?;
            return Ok(kib.saturating_mul(1024));
        }
    }
    anyhow::bail!("MemTotal not found in /proc/meminfo")
}

/// Parse `dmidecode --type 17` output into a list of memory modules. Tolerant of
/// missing fields — DIMMs frequently report "Unknown" for serial, part number,
/// or manufacturer on refurbed machines.
pub fn parse_dmidecode_type17(text: &str) -> Vec<MemModule> {
    let mut out = Vec::new();
    let mut current: Option<ParsedModule> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        // "Memory Device" appears once per Type-17 block as the section header.
        if trimmed == "Memory Device" {
            if let Some(prev) = current.take() {
                out.push(prev.into_module());
            }
            current = Some(ParsedModule::default());
            continue;
        }
        // The "Handle ... DMI type 17" line precedes "Memory Device"; ignore it.
        if line.starts_with("Handle ") {
            continue;
        }
        let Some(module) = current.as_mut() else { continue };
        let Some((k, v)) = trimmed.split_once(':') else { continue };
        let k = k.trim();
        let v = v.trim().to_string();
        match k {
            "Locator" => module.slot = Some(v),
            "Bank Locator" if module.slot.is_none() => module.slot = Some(v),
            "Size" => {
                module.size_bytes = parse_dmi_size(&v);
                if v == "No Module Installed" || v == "Not Installed" || v == "0 MB" {
                    module.populated = Some(false);
                } else {
                    module.populated = Some(true);
                }
            }
            "Speed" => module.speed_mts = parse_speed_mts(&v),
            "Manufacturer" => module.manufacturer = clean_optional(v),
            "Part Number" => module.part_number = clean_optional(v),
            "Serial Number" => module.serial = clean_optional(v),
            "Form Factor" => module.form_factor = clean_optional(v),
            // SMBIOS Type 17 byte 0x12 — memory technology ("DDR4", "LPDDR5",
            // "DDR5"). Distinct from "Form Factor" which is physical shape.
            "Type" => module.memory_type = clean_optional(v),
            _ => {}
        }
    }
    if let Some(prev) = current {
        out.push(prev.into_module());
    }
    out
}

#[derive(Default)]
struct ParsedModule {
    slot: Option<String>,
    size_bytes: Option<u64>,
    speed_mts: Option<u32>,
    manufacturer: Option<String>,
    part_number: Option<String>,
    serial: Option<String>,
    form_factor: Option<String>,
    memory_type: Option<String>,
    populated: Option<bool>,
}

impl ParsedModule {
    fn into_module(self) -> MemModule {
        let populated = self.populated.unwrap_or_else(|| self.size_bytes.unwrap_or(0) > 0);
        // For empty slots the manufacturer/part/serial fields are placeholder strings
        // ("NO DIMM", "0000", etc.) that don't refer to a real module — drop them so
        // downstream consumers can rely on `populated` to gate display.
        let (manufacturer, part_number, serial, memory_type) = if populated {
            (self.manufacturer, self.part_number, self.serial, self.memory_type)
        } else {
            (None, None, None, None)
        };
        MemModule {
            slot: self.slot.unwrap_or_else(|| "Unknown".into()),
            size_bytes: self.size_bytes,
            speed_mts: self.speed_mts,
            manufacturer,
            part_number,
            serial,
            form_factor: self.form_factor,
            memory_type,
            populated,
        }
    }
}

fn parse_dmi_size(s: &str) -> Option<u64> {
    // Examples: "8192 MB", "16 GB", "No Module Installed"
    let mut parts = s.split_whitespace();
    let num: u64 = parts.next()?.parse().ok()?;
    let unit = parts.next().unwrap_or("MB");
    let bytes = match unit {
        "MB" => num.saturating_mul(1024 * 1024),
        "GB" => num.saturating_mul(1024 * 1024 * 1024),
        "TB" => num.saturating_mul(1024 * 1024 * 1024 * 1024),
        "kB" | "KB" => num.saturating_mul(1024),
        _ => return None,
    };
    Some(bytes)
}

fn parse_speed_mts(s: &str) -> Option<u32> {
    // "2400 MT/s", "2400 MHz", "Unknown"
    let n: u32 = s.split_whitespace().next()?.parse().ok()?;
    Some(n)
}

fn clean_optional(s: String) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("unknown")
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed.eq_ignore_ascii_case("not specified")
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Read `/proc/meminfo` for the total, optionally augmenting with dmidecode data.
/// Caller may pass `None` for `dmidecode_output` if not available / not root.
pub fn probe(meminfo_text: &str, dmidecode_output: Option<&str>) -> Result<MemInfo> {
    let total = parse_meminfo_total(meminfo_text)?;
    let modules = dmidecode_output
        .map(parse_dmidecode_type17)
        .unwrap_or_default();
    Ok(MemInfo {
        total_bytes: total,
        modules,
        ecc_capable: None,
    })
}

pub fn probe_from_proc() -> Result<MemInfo> {
    let text = fs::read_to_string(Path::new("/proc/meminfo")).context("read /proc/meminfo")?;
    probe(&text, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEMINFO: &str = include_str!("../tests/fixtures/meminfo.txt");

    #[test]
    fn parse_meminfo_total_works() {
        let bytes = parse_meminfo_total(MEMINFO).unwrap();
        // The fixture is from a 32GB machine.
        let gb = bytes as f64 / 1024.0 / 1024.0 / 1024.0;
        assert!((30.0..=33.0).contains(&gb), "got {gb} GB");
    }

    #[test]
    fn dmidecode_type17_parses_two_modules() {
        let dmi = "\
Handle 0x0010, DMI type 17, 40 bytes
Memory Device
\tLocator: DIMM A0
\tSize: 8192 MB
\tSpeed: 2400 MT/s
\tManufacturer: Crucial
\tPart Number: CT8G4DFS824A.C8FE
\tSerial Number: E0123456
\tForm Factor: DIMM
\tType: DDR4

Handle 0x0011, DMI type 17, 40 bytes
Memory Device
\tLocator: DIMM A1
\tSize: No Module Installed
\tSpeed: Unknown
\tManufacturer: NO DIMM
\tPart Number: Not Specified
\tForm Factor: DIMM
\tType: Unknown
";
        let mods = parse_dmidecode_type17(dmi);
        assert_eq!(mods.len(), 2);
        assert_eq!(mods[0].slot, "DIMM A0");
        assert_eq!(mods[0].size_bytes, Some(8 * 1024 * 1024 * 1024));
        assert_eq!(mods[0].speed_mts, Some(2400));
        assert_eq!(mods[0].manufacturer.as_deref(), Some("Crucial"));
        assert_eq!(mods[0].memory_type.as_deref(), Some("DDR4"));
        assert!(mods[0].populated);

        assert_eq!(mods[1].slot, "DIMM A1");
        assert!(!mods[1].populated);
        assert!(mods[1].manufacturer.is_none());
        assert!(mods[1].part_number.is_none());
        assert!(mods[1].memory_type.is_none());
    }

    #[test]
    fn dmidecode_type17_parses_lpddr5() {
        let dmi = "\
Handle 0x0010, DMI type 17, 40 bytes
Memory Device
\tLocator: ChannelA0/0
\tSize: 16 GB
\tSpeed: 8000 MT/s
\tManufacturer: Samsung Electronics Inc.
\tPart Number: K3KLALA0DM-MGCU
\tForm Factor: Other
\tType: LPDDR5
";
        let mods = parse_dmidecode_type17(dmi);
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].memory_type.as_deref(), Some("LPDDR5"));
        assert_eq!(mods[0].speed_mts, Some(8000));
        assert_eq!(mods[0].size_bytes, Some(16 * 1024 * 1024 * 1024));
    }

    #[test]
    fn missing_total_errors() {
        assert!(parse_meminfo_total("Nope: 1 kB\n").is_err());
    }
}
