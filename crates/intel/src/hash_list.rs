//! Offline attachment SHA-256 hash lookup against a local MalwareBazaar / blocklist file.
//!
//! Zero network calls: loads plain SHA-256 lines or MalwareBazaar-style CSV exports into memory so
//! k.box can flag known-malicious attachments **before** the user opens them.

use std::collections::HashSet;
use std::path::Path;

/// A normalized local blocklist of lowercase 64-character SHA-256 digests.
#[derive(Debug, Default, Clone)]
pub struct HashBlocklist {
    digests: HashSet<String>,
}

/// Validates and lowercases a 64-character hexadecimal SHA-256 digest.
pub fn normalize_sha256(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(trimmed.to_ascii_lowercase())
    } else {
        None
    }
}

impl HashBlocklist {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses plain newline-delimited SHA-256 digests and MalwareBazaar CSV rows.
    /// Comments (`#`), blank lines, and invalid values are ignored safely.
    pub fn from_text(text: &str) -> Self {
        let mut digests = HashSet::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(hex) = normalize_sha256(line) {
                digests.insert(hex);
                continue;
            }
            // MalwareBazaar CSV exports quote fields; SHA-256 is typically column 1 or 2.
            for field in line.split(',').take(4) {
                if let Some(hex) = normalize_sha256(field) {
                    digests.insert(hex);
                    break;
                }
            }
        }
        Self { digests }
    }

    /// Loads a local blocklist file (bounded to 32 MiB to prevent accidental OOM).
    pub fn from_file(path: &Path) -> std::io::Result<Self> {
        const MAX_BYTES: u64 = 32 * 1024 * 1024;
        let meta = std::fs::symlink_metadata(path)?;
        if !meta.is_file() || meta.len() > MAX_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "hash blocklist must be a regular file under 32 MiB",
            ));
        }
        let text = std::fs::read_to_string(path)?;
        Ok(Self::from_text(&text))
    }

    pub fn insert(&mut self, sha256: &str) -> bool {
        match normalize_sha256(sha256) {
            Some(hex) => self.digests.insert(hex),
            None => false,
        }
    }

    pub fn len(&self) -> usize {
        self.digests.len()
    }

    pub fn is_empty(&self) -> bool {
        self.digests.is_empty()
    }

    /// Returns `true` when `sha256` matches a known-bad digest in this local blocklist.
    pub fn is_blocked(&self, sha256: &str) -> bool {
        normalize_sha256(sha256).is_some_and(|hex| self.digests.contains(&hex))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_malwarebazaar_csv_lines() {
        let sample = r#"
# MalwareBazaar SHA-256 export
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855
"2026-12-01","0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF","payload.exe"
not-a-hash
"#;
        let list = HashBlocklist::from_text(sample);
        assert_eq!(list.len(), 2);
        assert!(list.is_blocked("E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855"));
        assert!(list.is_blocked("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"));
        assert!(!list.is_blocked("ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"));
        assert!(!list.is_blocked("short"));
    }
}
