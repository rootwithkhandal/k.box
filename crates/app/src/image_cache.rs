//! Local disk cache for already-allowed remote images fetched by `thread_reader::remote_image`.
//!
//! Stores image bytes under `<data_home>/cache/remote-images/<sha256>.img` so reopening messages
//! (or exporting PDFs / previewing signatures) reads from local storage instead of hitting the
//! remote host again. Remote image blocking still runs before `remote_image` is called.
//!
//! Demo mode never writes to the real profile cache.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

/// Maximum single cached image size (matches `thread_reader::remote_image`).
const MAX_ENTRY_BYTES: usize = 8 * 1024 * 1024;
/// Maximum total disk budget for cached remote images.
const MAX_CACHE_BYTES: u64 = 128 * 1024 * 1024;
/// Maximum age of a cached entry before re-fetching.
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Counter for unique temporary filenames during atomic writes.
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Returns the profile's remote-image cache folder when running in real mode.
pub(crate) fn cache_dir() -> Option<PathBuf> {
    let svc = crate::service::started()?;
    if svc.is_demo() {
        return None;
    }
    Some(crate::service::data_home().join("cache").join("remote-images"))
}

/// Computes a safe filename stem from a normalized image URL (never leaks the URL on disk).
fn cache_key(url: &str) -> String {
    let digest = Sha256::digest(url.as_bytes());
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

fn entry_path(dir: &Path, url: &str) -> PathBuf {
    dir.join(format!("{}.img", cache_key(url)))
}

/// Reads a fresh cached image from `dir`, or returns `None` on miss/expiry/error.
pub(crate) fn get_in(dir: &Path, url: &str) -> Option<Vec<u8>> {
    let path = entry_path(dir, url);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ENTRY_BYTES as u64 {
        return None;
    }
    let modified = meta.modified().ok()?;
    if SystemTime::now().duration_since(modified).unwrap_or_default() > MAX_AGE {
        let _ = fs::remove_file(&path);
        return None;
    }
    let bytes = fs::read(&path).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_ENTRY_BYTES {
        return None;
    }
    Some(bytes)
}

/// Atomically writes `bytes` to `dir` and prunes oldest files if the cache exceeds `MAX_CACHE_BYTES`.
pub(crate) fn put_in(dir: &Path, url: &str, bytes: &[u8]) {
    if bytes.is_empty() || bytes.len() > MAX_ENTRY_BYTES {
        return;
    }
    if let Err(e) = crate::service::private::private_folder(dir) {
        log::debug!("remote image cache folder unavailable: {e}");
        return;
    }
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".tmp-{}-{seq}", std::process::id()));
    let dst = entry_path(dir, url);
    let written = (|| -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if let Ok(meta) = fs::symlink_metadata(&dst)
            && meta.file_type().is_symlink()
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "refusing to overwrite symlink in remote image cache",
            ));
        }
        fs::rename(&tmp, &dst)?;
        Ok(())
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        log::debug!("remote image cache write skipped: {e}");
        return;
    }
    evict_if_over_budget(dir, MAX_CACHE_BYTES);
}

/// Removes expired files and oldest `.img` entries until total size fits within `budget`.
fn evict_if_over_budget(dir: &Path, budget: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("img") {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        if now.duration_since(modified).unwrap_or_default() > MAX_AGE {
            let _ = fs::remove_file(&path);
            continue;
        }
        let len = meta.len();
        total = total.saturating_add(len);
        files.push((modified, len, path));
    }
    if total <= budget {
        return;
    }
    files.sort_by_key(|(modified, _, _)| *modified);
    for (_, len, path) in files {
        if total <= budget {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_bytes_and_hides_url_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let url = "https://cdn.example.com/secret-token/banner.png";
        let payload = b"\x89PNG\r\n\x1a\nfake-image";
        put_in(dir.path(), url, payload);
        assert_eq!(get_in(dir.path(), url).as_deref(), Some(payload.as_slice()));
        for entry in fs::read_dir(dir.path()).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(!name.contains("example"), "url leaked into filename: {name}");
            assert!(!name.contains("secret"), "url leaked into filename: {name}");
            assert!(name.ends_with(".img"), "unexpected cache file: {name}");
        }
    }

    #[test]
    fn rejects_empty_and_oversized_entries() {
        let dir = tempfile::tempdir().unwrap();
        let url = "https://cdn.example.com/empty.png";
        put_in(dir.path(), url, b"");
        assert!(get_in(dir.path(), url).is_none());
        let huge = vec![1u8; MAX_ENTRY_BYTES + 1];
        put_in(dir.path(), "https://cdn.example.com/huge.png", &huge);
        assert!(get_in(dir.path(), "https://cdn.example.com/huge.png").is_none());
    }

    #[test]
    fn evicts_oldest_entries_when_over_budget() {
        let dir = tempfile::tempdir().unwrap();
        put_in(dir.path(), "https://cdn.example.com/1.png", &[1u8; 64]);
        std::thread::sleep(Duration::from_millis(20));
        put_in(dir.path(), "https://cdn.example.com/2.png", &[2u8; 64]);
        evict_if_over_budget(dir.path(), 64);
        assert!(get_in(dir.path(), "https://cdn.example.com/1.png").is_none());
        assert_eq!(
            get_in(dir.path(), "https://cdn.example.com/2.png").as_deref(),
            Some([2u8; 64].as_slice())
        );
    }
}
