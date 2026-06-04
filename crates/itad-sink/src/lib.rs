//! itad-sink: write a `ResultDocument` to local disk and best-effort POST to
//! the configured API. Local write is atomic (tempfile + rename + fsync) so a
//! technician pulling the USB mid-write never sees a partial file. Network is
//! a single attempt with a short timeout; no retry — the USB is the durable
//! record and a separate importer handles re-uploads.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod config;
pub mod local;
pub mod network;
pub mod remote;

pub use config::{ApiAuth, ApiConfig, Config, ConfigError, NetworkConfig, TestTuning, WifiConfig};
pub use local::{write_local, LocalWriteError};
pub use network::{bring_up_wifi, is_connected, NetworkError};
pub use remote::{post_remote, RemoteError};

use itad_core::ResultDocument;
use std::path::{Path, PathBuf};

/// Submit a result document: write locally first (must succeed), then attempt
/// the network POST (best-effort). The local path and the POST outcome are
/// returned for the TUI to render on the submit screen.
#[derive(Debug)]
pub struct SubmitOutcome {
    pub local_path: PathBuf,
    pub remote: Result<(), RemoteError>,
}

pub fn submit(
    doc: &ResultDocument,
    results_dir: &Path,
    api: Option<&ApiConfig>,
) -> Result<SubmitOutcome, LocalWriteError> {
    let local_path = write_local(doc, results_dir)?;
    // Always write the local JSON; only attempt the POST when (a) an API is
    // configured and (b) we have a non-loopback link. Skipping when offline
    // avoids burning the API timeout on USB-only deployments.
    let remote = match api {
        None => Err(RemoteError::NoApiConfigured),
        Some(_) if !network::is_connected() => Err(RemoteError::NotConnected),
        Some(api) => post_remote(doc, api),
    };
    Ok(SubmitOutcome { local_path, remote })
}
