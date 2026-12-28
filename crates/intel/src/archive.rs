//! Unified deduplicated attachment archive (SHA-256 indexed, traversal-safe, no overwrites).

use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::obsidian::safe_filename;

const INDEX_FILE: &str = "index.jsonl";

#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("archive directory does not exist or is not a directory")]
    InvalidArchiveDir,
    #[error("archive path escapes the root directory")]
    PathEscape,
    #[error("I/O error writing archive: {0}")]
    Io(#[from] std::io::Error),
    #[error("index serialization failed: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveEntry {
    pub sha256: String,
    pub original_name: String,
    pub stored_rel: String,
    pub size: usize,
    pub message_id: String,
    pub from: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredOutcome {
    pub entry: ArchiveEntry,
    pub deduplicated: bool,
    pub path: PathBuf,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest {
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// Archives `bytes` under `<archive_root>/blobs/<2-hex>/<sha256>-<safe_name>`.
/// Deduplicates identical content (same SHA-256) and appends provenance metadata to `index.jsonl`.
pub fn store_attachment(
    archive_root: &Path,
    file_name: &str,
    bytes: &[u8],
    message_id: &str,
    from: &str,
) -> Result<StoredOutcome, ArchiveError> {
    if !archive_root.is_dir() {
        return Err(ArchiveError::InvalidArchiveDir);
    }
    let root = fs::canonicalize(archive_root)?;
    let hash = sha256_hex(bytes);
    let shard = &hash[..2];
    let safe = safe_filename(file_name);
    let blobs_dir = root.join("blobs").join(shard);
    fs::create_dir_all(&blobs_dir)?;
    let blobs_canon = fs::canonicalize(&blobs_dir)?;
    if !blobs_canon.starts_with(&root) {
        return Err(ArchiveError::PathEscape);
    }

    let stored_name = format!("{hash}-{safe}");
    let blob_path = blobs_canon.join(&stored_name);
    let stored_rel = format!("blobs/{shard}/{stored_name}");

    // Deduplicate if an identical SHA-256 blob already exists in this shard.
    let existing = fs::read_dir(&blobs_canon)?.filter_map(Result::ok).find(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        name.starts_with(&format!("{hash}-")) && e.path().is_file()
    });

    let (final_path, final_rel, deduplicated) = if let Some(found) = existing {
        let name = found.file_name().to_string_lossy().into_owned();
        (found.path(), format!("blobs/{shard}/{name}"), true)
    } else {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&blob_path)
        {
            Ok(mut file) => {
                file.write_all(bytes)?;
                file.sync_all()?;
                (blob_path, stored_rel, false)
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                (blob_path, stored_rel, true)
            }
            Err(e) => return Err(ArchiveError::Io(e)),
        }
    };

    let entry = ArchiveEntry {
        sha256: hash,
        original_name: safe,
        stored_rel: final_rel,
        size: bytes.len(),
        message_id: message_id.trim().replace(['\r', '\n'], " "),
        from: from.trim().replace(['\r', '\n'], " "),
    };
    let mut index = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join(INDEX_FILE))?;
    writeln!(index, "{}", serde_json::to_string(&entry)?)?;
    index.sync_all()?;

    Ok(StoredOutcome {
        entry,
        deduplicated,
        path: final_path,
    })
}
