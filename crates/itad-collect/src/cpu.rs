//! CPU probe. Parses `/proc/cpuinfo` for vendor/model/flags/microcode and reads
//! `/sys/devices/system/cpu` for physical-core counts; this avoids `lscpu`/`dmidecode`
//! dependencies for the most common information.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use itad_core::{CpuCache, CpuInfo};

/// Pure parser: takes the contents of /proc/cpuinfo and returns the inventory shape.
/// Tested directly with checked-in fixtures.
pub fn parse_cpuinfo(text: &str) -> Result<CpuInfo> {
    let mut vendor = String::new();
    let mut model = String::new();
    let mut microcode: Option<String> = None;
    let mut max_clock_mhz: Option<u32> = None;
    let mut flags: Vec<String> = Vec::new();
    let mut logical_cores: u32 = 0;
    let mut family: Option<u32> = None;
    let mut model_id: Option<u32> = None;
    let mut stepping: Option<u32> = None;
    // (physical_id, core_id) tuples — counted as a set for physical-core estimation.
    let mut core_keys: BTreeSet<(String, String)> = BTreeSet::new();
    let mut current_phys: Option<String> = None;
    let mut current_core: Option<String> = None;

    for line in text.lines() {
        if line.trim().is_empty() {
            // End of a processor block — record (phys, core) if we got both.
            if let (Some(p), Some(c)) = (current_phys.take(), current_core.take()) {
                core_keys.insert((p, c));
            }
            continue;
        }
        let Some((k, v)) = split_kv(line) else { continue };
        match k {
            "processor" => logical_cores += 1,
            "vendor_id" if vendor.is_empty() => vendor = v.to_string(),
            "model name" if model.is_empty() => model = v.to_string(),
            "microcode" if microcode.is_none() => microcode = Some(v.to_string()),
            "cpu MHz" => {
                if let Ok(f) = v.parse::<f64>() {
                    let mhz = f.round() as u32;
                    max_clock_mhz = Some(max_clock_mhz.map(|m| m.max(mhz)).unwrap_or(mhz));
                }
            }
            "cpu family" if family.is_none() => family = v.parse().ok(),
            "model" if model_id.is_none() => model_id = v.parse().ok(),
            "stepping" if stepping.is_none() => stepping = v.parse().ok(),
            "flags" if flags.is_empty() => {
                flags = v.split_whitespace().map(str::to_string).collect();
            }
            "physical id" => current_phys = Some(v.to_string()),
            "core id" => current_core = Some(v.to_string()),
            _ => {}
        }
    }
    // Handle file not ending in blank line.
    if let (Some(p), Some(c)) = (current_phys.take(), current_core.take()) {
        core_keys.insert((p, c));
    }

    let virtualization = Some(
        flags
            .iter()
            .any(|f| f == "vmx" || f == "svm"),
    );

    let physical_cores: u32 = if core_keys.is_empty() {
        logical_cores
    } else {
        core_keys.len() as u32
    };

    if vendor.is_empty() && model.is_empty() && logical_cores == 0 {
        anyhow::bail!("unrecognised /proc/cpuinfo (no processor blocks parsed)");
    }

    Ok(CpuInfo {
        vendor,
        model,
        physical_cores,
        logical_cores,
        max_clock_mhz,
        min_clock_mhz: None,
        microcode,
        flags,
        virtualization,
        family,
        model_id,
        stepping,
        socket: None,
        performance_cores: None,
        efficiency_cores: None,
        cache: None,
    })
}

/// Read L1d / L1i / L2 / L3 cache sizes from sysfs. Returns None if cpu0's cache
/// hierarchy isn't exposed (some virtualised hosts strip it). Sizes are in bytes.
pub fn read_cache_at(sys_cpu0_cache: &Path) -> Option<CpuCache> {
    let mut cache = CpuCache::default();
    let mut any = false;
    let Ok(entries) = fs::read_dir(sys_cpu0_cache) else { return None };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("index") { continue; }
        let level = read_str(&entry.path().join("level")).and_then(|s| s.parse::<u8>().ok());
        let kind = read_str(&entry.path().join("type")); // "Data" / "Instruction" / "Unified"
        let size = read_str(&entry.path().join("size")).and_then(|s| parse_cache_size(&s));
        let (Some(level), Some(kind), Some(size)) = (level, kind, size) else { continue };
        any = true;
        match (level, kind.as_str()) {
            (1, "Data") => cache.l1d_bytes = Some(size),
            (1, "Instruction") => cache.l1i_bytes = Some(size),
            (2, _) => cache.l2_bytes = Some(size),
            (3, _) => cache.l3_bytes = Some(size),
            _ => {}
        }
    }
    if any { Some(cache) } else { None }
}

fn parse_cache_size(s: &str) -> Option<u64> {
    let s = s.trim();
    let (num, unit) = s
        .find(|c: char| !c.is_ascii_digit())
        .map(|i| (&s[..i], s[i..].trim()))
        .unwrap_or((s, ""));
    let n: u64 = num.parse().ok()?;
    let bytes = match unit {
        "K" | "k" | "KB" | "kB" => n.saturating_mul(1024),
        "M" | "MB" => n.saturating_mul(1024 * 1024),
        "" => n,
        _ => return None,
    };
    Some(bytes)
}

/// Read the cpufreq-reported minimum frequency on cpu0, in MHz. The file holds kHz.
pub fn read_min_clock_mhz_at(sys_cpufreq_min: &Path) -> Option<u32> {
    let raw = read_str(sys_cpufreq_min)?;
    let khz: u64 = raw.trim().parse().ok()?;
    Some((khz / 1000) as u32)
}

/// Count hybrid-core split via Intel's `cpu_core` / `cpu_atom` directories.
/// Returns (performance_cores, efficiency_cores). Both None if the kernel
/// doesn't expose a split (homogeneous CPU, AMD non-Zen-c, virtualised host).
pub fn read_hybrid_split_at(sys_devices: &Path) -> (Option<u32>, Option<u32>) {
    let p = count_cpus(&sys_devices.join("cpu_core/cpus"));
    let e = count_cpus(&sys_devices.join("cpu_atom/cpus"));
    (p, e)
}

fn count_cpus(cpus_file: &Path) -> Option<u32> {
    let raw = fs::read_to_string(cpus_file).ok()?;
    Some(parse_cpu_list(raw.trim()))
}

/// Parse a Linux CPU range list: "0-3,8-11" → 8.
fn parse_cpu_list(s: &str) -> u32 {
    let mut n: u32 = 0;
    for part in s.split(',') {
        if let Some((a, b)) = part.split_once('-') {
            if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
                if b >= a { n += b - a + 1; }
            }
        } else if part.parse::<u32>().is_ok() {
            n += 1;
        }
    }
    n
}

/// Pull the socket designation (e.g. "AM5", "LGA1700") from dmidecode Type 4 output.
/// We accept the "Upgrade" line as the source — it's more standardised than
/// "Socket Designation" which vendors fill freely.
pub fn parse_socket_from_dmidecode_type4(text: &str) -> Option<String> {
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Upgrade:") {
            let v = rest.trim();
            if !v.is_empty() && !v.eq_ignore_ascii_case("Other") && !v.eq_ignore_ascii_case("Unknown") {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// Read `/proc/cpuinfo` and parse it. Errors propagate from I/O or unrecognised content.
pub fn probe_from_proc() -> Result<CpuInfo> {
    probe_from_proc_at(Path::new("/proc/cpuinfo"))
}

pub fn probe_from_proc_at(path: &Path) -> Result<CpuInfo> {
    let text = fs::read_to_string(path)
        .with_context(|| format!("read {}", path.display()))?;
    parse_cpuinfo(&text)
}

/// Full Linux CPU probe: parse `/proc/cpuinfo`, augment with sysfs (cache,
/// min-clock, hybrid split) and optionally with dmidecode (socket designation).
/// All augmentations are best-effort — base parse failures still propagate.
pub fn probe_full() -> Result<CpuInfo> {
    let mut info = probe_from_proc()?;
    info.cache = read_cache_at(Path::new("/sys/devices/system/cpu/cpu0/cache"));
    info.min_clock_mhz =
        read_min_clock_mhz_at(Path::new("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_min_freq"));
    let (p, e) = read_hybrid_split_at(Path::new("/sys/devices/system/cpu"));
    info.performance_cores = p;
    info.efficiency_cores = e;
    if let Ok(Some(dmi)) = crate::cmd::run_optional("dmidecode", &["--type", "4"]) {
        info.socket = parse_socket_from_dmidecode_type4(&dmi);
    }
    Ok(info)
}

fn read_str(p: &Path) -> Option<String> {
    let s = fs::read_to_string(p).ok()?;
    let t = s.trim();
    if t.is_empty() { None } else { Some(t.to_string()) }
}

fn split_kv(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.split_once(':')?;
    Some((k.trim(), v.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/cpuinfo.txt");

    #[test]
    fn parses_amd_ryzen_fixture() {
        let info = parse_cpuinfo(FIXTURE).unwrap();
        assert_eq!(info.vendor, "AuthenticAMD");
        assert!(info.model.starts_with("AMD Ryzen"));
        assert_eq!(info.logical_cores, 2);
        assert!(info.flags.contains(&"sse2".to_string()));
        // svm = AMD virtualization
        assert_eq!(info.virtualization, Some(true));
    }

    #[test]
    fn split_kv_handles_tabs_and_colons() {
        assert_eq!(
            split_kv("vendor_id\t: AuthenticAMD"),
            Some(("vendor_id", "AuthenticAMD"))
        );
        assert_eq!(split_kv("no colon"), None);
    }

    #[test]
    fn empty_input_errors() {
        assert!(parse_cpuinfo("").is_err());
    }

    #[test]
    fn parses_family_model_stepping() {
        let text = "\
processor\t: 0
vendor_id\t: GenuineIntel
cpu family\t: 6
model\t\t: 158
model name\t: Intel(R) Core(TM) i5-7500 CPU @ 3.40GHz
stepping\t: 9
cpu MHz\t\t: 3400.000
flags\t\t: vmx sse4_2
";
        let info = parse_cpuinfo(text).unwrap();
        assert_eq!(info.family, Some(6));
        assert_eq!(info.model_id, Some(158));
        assert_eq!(info.stepping, Some(9));
    }

    #[test]
    fn parse_cpu_list_handles_ranges_and_commas() {
        assert_eq!(super::parse_cpu_list("0-3"), 4);
        assert_eq!(super::parse_cpu_list("0-3,8-11"), 8);
        assert_eq!(super::parse_cpu_list("0,2,4,6"), 4);
        assert_eq!(super::parse_cpu_list(""), 0);
    }

    #[test]
    fn parse_cache_size_handles_units() {
        assert_eq!(super::parse_cache_size("32K"), Some(32 * 1024));
        assert_eq!(super::parse_cache_size("256K"), Some(256 * 1024));
        assert_eq!(super::parse_cache_size("12M"), Some(12 * 1024 * 1024));
        assert_eq!(super::parse_cache_size("garbage"), None);
    }

    #[test]
    fn read_cache_at_walks_indexed_dirs() {
        use std::fs;
        use tempfile::TempDir;
        let dir = TempDir::new().unwrap();
        for (idx, level, kind, size) in [
            (0, "1", "Data", "32K"),
            (1, "1", "Instruction", "32K"),
            (2, "2", "Unified", "256K"),
            (3, "3", "Unified", "12M"),
        ] {
            let p = dir.path().join(format!("index{idx}"));
            fs::create_dir_all(&p).unwrap();
            fs::write(p.join("level"), level).unwrap();
            fs::write(p.join("type"), kind).unwrap();
            fs::write(p.join("size"), size).unwrap();
        }
        let cache = read_cache_at(dir.path()).unwrap();
        assert_eq!(cache.l1d_bytes, Some(32 * 1024));
        assert_eq!(cache.l1i_bytes, Some(32 * 1024));
        assert_eq!(cache.l2_bytes, Some(256 * 1024));
        assert_eq!(cache.l3_bytes, Some(12 * 1024 * 1024));
    }

    #[test]
    fn read_hybrid_split_counts_p_and_e_cpus() {
        use std::fs;
        use tempfile::TempDir;
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("cpu_core")).unwrap();
        fs::create_dir_all(dir.path().join("cpu_atom")).unwrap();
        fs::write(dir.path().join("cpu_core/cpus"), "0-7").unwrap();
        fs::write(dir.path().join("cpu_atom/cpus"), "8-15").unwrap();
        let (p, e) = read_hybrid_split_at(dir.path());
        assert_eq!(p, Some(8));
        assert_eq!(e, Some(8));
    }

    #[test]
    fn parses_socket_from_dmidecode() {
        let dmi = "\
Processor Information
\tSocket Designation: AM5
\tType: Central Processor
\tFamily: Zen 5
\tManufacturer: Advanced Micro Devices, Inc.
\tUpgrade: Socket AM5
\tVersion: AMD Ryzen 9 7950X
";
        assert_eq!(
            parse_socket_from_dmidecode_type4(dmi).as_deref(),
            Some("Socket AM5")
        );
    }
}
