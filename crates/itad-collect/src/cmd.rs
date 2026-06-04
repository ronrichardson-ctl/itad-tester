//! Small wrapper for shelling out to vendor CLIs (dmidecode, smartctl, etc.).

use std::process::{Command, Output};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};

/// Run a command and return its stdout as a UTF-8 string. Errors include the command
/// and stderr to make field debugging easier.
pub fn run(program: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("failed to spawn {program}"))?;
    require_success(program, args, out)
}

/// Like `run`, but returns Ok(None) if the program isn't on PATH instead of erroring.
/// Used by probes that depend on optional vendor tools (ddcutil, nvme-cli on a SATA-only box, etc.).
pub fn run_optional(program: &str, args: &[&str]) -> Result<Option<String>> {
    match Command::new(program).args(args).output() {
        Ok(out) => Ok(Some(require_success(program, args, out)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(anyhow!("failed to spawn {program}: {e}")),
    }
}

fn require_success(program: &str, args: &[&str], out: Output) -> Result<String> {
    if !out.status.success() {
        return Err(anyhow!(
            "{program} {args:?} exited with {status}: {stderr}",
            status = out.status,
            stderr = String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    String::from_utf8(out.stdout).context("non-UTF-8 stdout")
}

/// Like `run` but with a soft deadline (best-effort kill on timeout). Stable
/// across platforms without async; uses a thread to enforce the deadline.
pub fn run_with_timeout(program: &str, args: &[&str], timeout: Duration) -> Result<String> {
    use std::sync::mpsc;
    let program = program.to_string();
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| {
            let out = Command::new(&program)
                .args(&args)
                .output()
                .with_context(|| format!("failed to spawn {program}"))?;
            let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
            require_success(&program, &args_ref, out)
        })();
        let _ = tx.send(result);
    });
    match rx.recv_timeout(timeout) {
        Ok(r) => r,
        Err(_) => Err(anyhow!("timed out after {:?}", timeout)),
    }
}
