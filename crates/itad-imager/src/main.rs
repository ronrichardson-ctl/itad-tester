//! itad-imager: write an ITAD Tester USB stick.
//!
//! Lays out two partitions:
//!   1. ITAD-BOOT (FAT32, bootable)  — copy of the live ISO contents.
//!   2. ITAD-DATA (FAT32)            — config/, results/, logs/.
//!
//! This binary intentionally just wraps `sfdisk`, `mkfs.vfat`, and a few `cp -r`
//! steps; it does NOT include its own partitioning code. The blast radius is
//! "wrong device argument wipes the wrong disk" — every command goes through a
//! big confirmation prompt before any write.

use std::path::PathBuf;
use std::process::{Command, ExitCode};

use anyhow::{bail, Context, Result};
use clap::Parser;
use tracing::info;

#[derive(Debug, Parser)]
#[command(
    name = "itad-imager",
    version,
    about = "Write an ITAD Tester USB stick (boot + data partitions)"
)]
struct Cli {
    /// Target device, e.g. /dev/sdc. Must be the whole device, not a partition.
    #[arg(long)]
    device: PathBuf,

    /// Hybrid ISO produced by `make iso`.
    #[arg(long)]
    iso: PathBuf,

    /// Optional config.json to seed onto ITAD-DATA.
    #[arg(long)]
    config: Option<PathBuf>,

    /// Skip the interactive confirmation prompt. NEVER use without sanity-checking
    /// the device argument first; this is here for scripted bulk imaging benches.
    #[arg(long)]
    yes: bool,
}

fn main() -> ExitCode {
    init_tracing();
    let args = Cli::parse();
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("itad-imager: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn run(args: Cli) -> Result<()> {
    sanity_check_device(&args.device)?;
    if !args.iso.exists() {
        bail!("ISO not found: {}", args.iso.display());
    }
    if let Some(c) = &args.config {
        if !c.exists() {
            bail!("config not found: {}", c.display());
        }
    }

    let device_str = args.device.to_string_lossy().to_string();
    print_summary(&device_str, &args)?;
    if !args.yes && !confirm_irreversible(&device_str)? {
        bail!("aborted by user");
    }

    info!("partitioning {device_str}");
    // Partition layout: 600MB boot + remainder as data, MBR table, hybrid for UEFI.
    let sfdisk_input = "label: dos\n\
                        ,600M,c,*\n\
                        ,,c,\n";
    run_with_input("sfdisk", &[&device_str], sfdisk_input)?;

    let p1 = partition_path(&device_str, 1);
    let p2 = partition_path(&device_str, 2);

    info!("formatting {p1} as ITAD-BOOT (FAT32)");
    run_cmd("mkfs.vfat", &["-F", "32", "-n", "ITAD-BOOT", &p1])?;
    info!("formatting {p2} as ITAD-DATA (FAT32)");
    run_cmd("mkfs.vfat", &["-F", "32", "-n", "ITAD-DATA", &p2])?;

    // Write the ISO contents to the boot partition. We use dd over the partition
    // for simplicity — the hybrid ISO is a valid FAT image and copies cleanly.
    info!("writing ISO to {p1}");
    run_cmd(
        "dd",
        &[
            &format!("if={}", args.iso.display()),
            &format!("of={p1}"),
            "bs=4M",
            "status=progress",
            "conv=fsync",
        ],
    )?;

    // Optionally seed config + results dirs on the data partition.
    let data_mount = tempfile::tempdir().context("create temp mount point")?;
    let mount_path = data_mount.path().display().to_string();
    info!("mounting {p2} at {mount_path}");
    run_cmd("mount", &[&p2, &mount_path])?;
    let result = (|| -> Result<()> {
        std::fs::create_dir_all(format!("{mount_path}/config"))?;
        std::fs::create_dir_all(format!("{mount_path}/results"))?;
        std::fs::create_dir_all(format!("{mount_path}/logs"))?;
        if let Some(cfg) = &args.config {
            std::fs::copy(cfg, format!("{mount_path}/config/config.json"))?;
        }
        Ok(())
    })();
    let _ = run_cmd("umount", &[&mount_path]);
    result?;

    info!("syncing");
    let _ = run_cmd("sync", &[]);
    println!("\nDone. ITAD-BOOT and ITAD-DATA written to {device_str}.");
    Ok(())
}

fn sanity_check_device(p: &std::path::Path) -> Result<()> {
    let path = p.to_string_lossy();
    if !path.starts_with("/dev/") {
        bail!("--device must be an absolute /dev/ path (got {path})");
    }
    // Reject obvious partition names like /dev/sda1 — they're a slice of the disk,
    // and partitioning a partition is a footgun we don't need to support.
    let basename = p.file_name().context("device has no name")?.to_string_lossy().to_string();
    let last_char = basename.chars().last().unwrap_or(' ');
    if basename.starts_with("sd") && last_char.is_ascii_digit() {
        bail!("device looks like a partition ({basename}); pass the whole disk like /dev/sdc");
    }
    if basename.starts_with("nvme") && basename.contains('p') {
        bail!("device looks like an NVMe namespace partition; pass /dev/nvmeXnY instead");
    }
    Ok(())
}

fn partition_path(device: &str, n: u32) -> String {
    // /dev/sdX -> /dev/sdX1; /dev/nvme0n1 -> /dev/nvme0n1p1; /dev/mmcblk0 -> /dev/mmcblk0p1
    if device.contains("nvme") || device.contains("mmcblk") {
        format!("{device}p{n}")
    } else {
        format!("{device}{n}")
    }
}

fn print_summary(device: &str, args: &Cli) -> Result<()> {
    println!("Will write the ITAD Tester USB layout to:");
    println!("  Device : {device}");
    println!("  ISO    : {}", args.iso.display());
    if let Some(c) = &args.config {
        println!("  Config : {}", c.display());
    } else {
        println!("  Config : (none — agent will run USB-only)");
    }
    println!();
    println!("This will DESTROY all existing data on {device}.");
    Ok(())
}

fn confirm_irreversible(device: &str) -> Result<bool> {
    use std::io::{self, Write};
    print!("Type 'WIPE {device}' to confirm: ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim() == format!("WIPE {device}"))
}

fn run_cmd(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program)
        .args(args)
        .status()
        .with_context(|| format!("spawn {program}"))?;
    if !status.success() {
        bail!("{program} exited with {status}");
    }
    Ok(())
}

fn run_with_input(program: &str, args: &[&str], stdin_text: &str) -> Result<()> {
    use std::io::Write;
    let mut child = Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .with_context(|| format!("spawn {program}"))?;
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(stdin_text.as_bytes())?;
    let status = child.wait()?;
    if !status.success() {
        bail!("{program} exited with {status}");
    }
    Ok(())
}

fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    let _ = tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with_writer(std::io::stderr)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn rejects_partition_path() {
        assert!(sanity_check_device(Path::new("/dev/sda1")).is_err());
        assert!(sanity_check_device(Path::new("/dev/nvme0n1p1")).is_err());
    }

    #[test]
    fn accepts_whole_disk() {
        // We only check the path shape, not the existence of the device.
        assert!(sanity_check_device(Path::new("/dev/sdc")).is_ok());
        assert!(sanity_check_device(Path::new("/dev/nvme0n1")).is_ok());
        assert!(sanity_check_device(Path::new("/dev/mmcblk0")).is_ok());
    }

    #[test]
    fn rejects_non_dev_path() {
        assert!(sanity_check_device(Path::new("/tmp/sdc")).is_err());
        assert!(sanity_check_device(Path::new("sdc")).is_err());
    }

    #[test]
    fn partition_path_for_various_buses() {
        assert_eq!(partition_path("/dev/sdc", 1), "/dev/sdc1");
        assert_eq!(partition_path("/dev/sdc", 2), "/dev/sdc2");
        assert_eq!(partition_path("/dev/nvme0n1", 1), "/dev/nvme0n1p1");
        assert_eq!(partition_path("/dev/mmcblk0", 2), "/dev/mmcblk0p2");
    }
}
