//! Local result writer. Writes to `<results_dir>/<unit-id>_<timestamp>.json`
//! atomically: serialize to a `.tmp` file in the same directory, fsync, rename
//! into place. Same-directory rename is atomic on every relevant filesystem,
//! including the FAT32 we use for `ITAD-DATA`.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use itad_core::ResultDocument;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LocalWriteError {
    #[error("results dir does not exist: {0}")]
    DirMissing(PathBuf),
    #[error("serialize error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Write the document to `<results_dir>/<sanitized-canonical>_<ISO8601>.json`.
/// Returns the final path on success.
pub fn write_local(doc: &ResultDocument, results_dir: &Path) -> Result<PathBuf, LocalWriteError> {
    if !results_dir.exists() {
        return Err(LocalWriteError::DirMissing(results_dir.to_path_buf()));
    }
    let filename = build_filename(doc, Utc::now());
    let final_path = results_dir.join(&filename);
    let tmp_path = results_dir.join(format!(".{filename}.tmp"));

    let json = serde_json::to_vec_pretty(doc)?;
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp_path)?;
        f.write_all(&json)?;
        f.sync_all()?;
    }
    fs::rename(&tmp_path, &final_path)?;
    // Best-effort dir fsync — ignore if unsupported (FAT32 returns EINVAL on some kernels).
    if let Ok(dir) = File::open(results_dir) {
        let _ = dir.sync_all();
    }
    Ok(final_path)
}

fn build_filename(doc: &ResultDocument, now: chrono::DateTime<Utc>) -> String {
    let safe_id = sanitize(&doc.unit_id.canonical);
    let ts = now.format("%Y%m%dT%H%M%SZ");
    format!("{safe_id}_{ts}.json")
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use itad_core::{
        AgentMeta, IdConfidence, IdKind, IdSource, Inventory, SchemaVersion, UnitId, Verdict,
    };
    use tempfile::TempDir;
    use uuid::Uuid;

    fn doc(canonical: &str) -> ResultDocument {
        ResultDocument {
            schema_version: SchemaVersion::default(),
            run_uuid: Uuid::new_v4(),
            agent: AgentMeta {
                name: "itad-tester".into(),
                version: "0.1.0".into(),
                iso_build: None,
            },
            technician: None,
            started_at: Utc::now(),
            finished_at: Utc::now(),
            unit_id: UnitId {
                canonical: canonical.into(),
                sources: vec![IdSource {
                    kind: IdKind::BiosSerial,
                    value: "X1".into(),
                    confidence: IdConfidence::High,
                }],
                manually_overridden: false,
            },
            inventory: Inventory::default(),
            tests: vec![],
            issues: vec![],
            verdict: Verdict::Pass,
        }
    }

    #[test]
    fn write_local_creates_well_named_file() {
        let dir = TempDir::new().unwrap();
        let d = doc("DELL-5DKL3Q2");
        let path = write_local(&d, dir.path()).unwrap();
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("DELL-5DKL3Q2_"));
        assert!(name.ends_with(".json"));
    }

    #[test]
    fn written_file_round_trips() {
        let dir = TempDir::new().unwrap();
        let d = doc("ABC-123");
        let path = write_local(&d, dir.path()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let back: ResultDocument = serde_json::from_str(&text).unwrap();
        assert_eq!(back.unit_id.canonical, "ABC-123");
        assert_eq!(back.verdict, Verdict::Pass);
    }

    #[test]
    fn sanitize_strips_path_chars() {
        assert_eq!(sanitize("DELL-5DKL3Q2"), "DELL-5DKL3Q2");
        assert_eq!(sanitize("HP/x"), "HP_x");
        assert_eq!(sanitize("../etc/passwd"), "___etc_passwd");
    }

    #[test]
    fn missing_dir_errors() {
        let err = write_local(&doc("X"), Path::new("/no/such/dir")).unwrap_err();
        assert!(matches!(err, LocalWriteError::DirMissing(_)));
    }

    #[test]
    fn temp_file_does_not_leak() {
        let dir = TempDir::new().unwrap();
        let d = doc("ABC");
        write_local(&d, dir.path()).unwrap();
        // After a successful write the only file should be the final one.
        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .ends_with(".json")
                    || e.file_name().to_string_lossy().ends_with(".tmp")
            })
            .collect();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].file_name().to_string_lossy().ends_with(".json"));
    }
}
