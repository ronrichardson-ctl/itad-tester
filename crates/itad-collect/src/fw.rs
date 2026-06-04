//! Firmware probe: BIOS vendor/version/date, UEFI vs Legacy, Secure Boot state,
//! TPM presence/version. All read from `/sys` so it works without root.

use std::fs;
use std::path::Path;

use anyhow::Result;
use itad_core::{FirmwareInfo, TpmInfo};

const DMI: &str = "/sys/class/dmi/id";
const EFI: &str = "/sys/firmware/efi";
const TPM_BASE: &str = "/sys/class/tpm";

pub fn probe_from_sys() -> Result<FirmwareInfo> {
    probe_with_paths(Path::new(DMI), Path::new(EFI), Path::new(TPM_BASE))
}

pub fn probe_with_paths(dmi: &Path, efi: &Path, tpm: &Path) -> Result<FirmwareInfo> {
    let vendor = read_trim(&dmi.join("bios_vendor"));
    let version = read_trim(&dmi.join("bios_version"));
    let release_date = read_trim(&dmi.join("bios_date"));
    let uefi = efi.exists();
    let secure_boot = read_secure_boot(efi);
    let tpm = probe_tpm(tpm);
    Ok(FirmwareInfo {
        vendor,
        version,
        release_date,
        uefi,
        secure_boot,
        tpm,
    })
}

fn read_secure_boot(efi: &Path) -> Option<bool> {
    // Standard EFI variable name (with namespace GUID suffix) lives under efivars.
    let efivars = efi.join("efivars");
    if !efivars.exists() {
        return None;
    }
    let target_prefix = "SecureBoot-";
    let entries = fs::read_dir(&efivars).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(target_prefix) {
            // The first 4 bytes are EFI attributes, byte 5 is the value (0 = off, 1 = on).
            if let Ok(bytes) = fs::read(entry.path()) {
                if let Some(&value) = bytes.get(4) {
                    return Some(value == 1);
                }
            }
        }
    }
    None
}

fn probe_tpm(tpm_base: &Path) -> Option<TpmInfo> {
    let entries = fs::read_dir(tpm_base).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("tpm") {
            continue;
        }
        let p = entry.path();
        let version = if p.join("tpm_version_major").exists() {
            read_trim(&p.join("tpm_version_major")).map(|v| format!("{}.0", v))
        } else {
            Some("1.2".into())
        };
        let manufacturer = read_trim(&p.join("manufacturer"))
            .or_else(|| read_trim(&p.join("device/manufacturer")));
        return Some(TpmInfo {
            present: true,
            version,
            manufacturer,
        });
    }
    None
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

    #[test]
    fn legacy_bios_machine_has_no_uefi_or_tpm() {
        let dmi = TempDir::new().unwrap();
        fs::write(dmi.path().join("bios_vendor"), "Phoenix Technologies\n").unwrap();
        fs::write(dmi.path().join("bios_version"), "1.2.3\n").unwrap();
        let efi = TempDir::new().unwrap();
        let efi_missing = efi.path().join("doesnotexist");
        let tpm = TempDir::new().unwrap();

        let info = probe_with_paths(dmi.path(), &efi_missing, tpm.path()).unwrap();
        assert_eq!(info.vendor.as_deref(), Some("Phoenix Technologies"));
        assert!(!info.uefi);
        assert!(info.secure_boot.is_none());
        assert!(info.tpm.is_none());
    }

    #[test]
    fn uefi_with_secure_boot_off() {
        let dmi = TempDir::new().unwrap();
        let efi = TempDir::new().unwrap();
        let efivars = efi.path().join("efivars");
        fs::create_dir_all(&efivars).unwrap();
        // attrs (4 bytes) + value (1 byte: 0 = off)
        fs::write(
            efivars.join("SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c"),
            [0x07, 0x00, 0x00, 0x00, 0x00],
        )
        .unwrap();
        let tpm = TempDir::new().unwrap();
        let info = probe_with_paths(dmi.path(), efi.path(), tpm.path()).unwrap();
        assert!(info.uefi);
        assert_eq!(info.secure_boot, Some(false));
    }

    #[test]
    fn tpm_2_0_detected() {
        let dmi = TempDir::new().unwrap();
        let efi = TempDir::new().unwrap();
        let tpm = TempDir::new().unwrap();
        let tpm0 = tpm.path().join("tpm0");
        fs::create_dir_all(&tpm0).unwrap();
        fs::write(tpm0.join("tpm_version_major"), "2\n").unwrap();
        let info = probe_with_paths(dmi.path(), efi.path(), tpm.path()).unwrap();
        let tpm_info = info.tpm.unwrap();
        assert!(tpm_info.present);
        assert_eq!(tpm_info.version.as_deref(), Some("2.0"));
    }
}
