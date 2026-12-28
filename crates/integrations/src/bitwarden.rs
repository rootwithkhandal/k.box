//! Read-only Bitwarden CLI (`bw`) secret handoff.
//!
//! Never shells out through `sh`/`cmd`, rejects flag-like item IDs, passes `BW_SESSION` via
//! environment (never CLI argv), caps output length, and returns secrets wrapped in
//! [`zeroize::Zeroizing`].

use std::io::Read;
use std::process::{Command, Stdio};

use thiserror::Error;
use zeroize::Zeroizing;

const MAX_SECRET_BYTES: u64 = 16 * 1024;

#[derive(Debug, Error)]
pub enum BitwardenError {
    #[error("invalid Bitwarden item ID or name")]
    InvalidItem,
    #[error("invalid Bitwarden session token")]
    InvalidSession,
    #[error("Bitwarden CLI (`bw`) is not installed or failed to start")]
    Unavailable,
    #[error("Bitwarden CLI returned a non-zero exit status")]
    CommandFailed,
    #[error("Bitwarden secret output was empty, invalid UTF-8, or exceeded the size limit")]
    BadOutput,
}

/// Validates a Bitwarden item identifier/UUID (rejects leading `-` flags and shell metachars).
pub fn validate_item_id(raw: &str) -> Result<&str, BitwardenError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || trimmed.starts_with('-')
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(BitwardenError::InvalidItem);
    }
    Ok(trimmed)
}

/// Validates a `BW_SESSION` token (no control chars or whitespace).
pub fn validate_session(session: &str) -> Result<&str, BitwardenError> {
    let trimmed = session.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(BitwardenError::InvalidSession);
    }
    Ok(trimmed)
}

/// Builds a `bw get password -- <id>` command with `BW_SESSION` passed in env only.
pub fn build_password_command(item_id: &str, session: &str) -> Result<Command, BitwardenError> {
    let item = validate_item_id(item_id)?;
    let session = validate_session(session)?;
    let mut cmd = Command::new("bw");
    cmd.args(["get", "password", "--nointeraction", "--", item])
        .env("BW_SESSION", session)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok(cmd)
}

/// Fetches a password from an unlocked Bitwarden CLI session into zeroizing memory.
pub fn get_password(item_id: &str, session: &str) -> Result<Zeroizing<String>, BitwardenError> {
    let mut cmd = build_password_command(item_id, session)?;
    let mut child = cmd.spawn().map_err(|_| BitwardenError::Unavailable)?;
    let mut buf = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        stdout
            .take(MAX_SECRET_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|_| BitwardenError::BadOutput)?;
    }
    let status = child.wait().map_err(|_| BitwardenError::Unavailable)?;
    if !status.success() {
        zeroize::Zeroize::zeroize(&mut buf);
        return Err(BitwardenError::CommandFailed);
    }
    if buf.len() as u64 > MAX_SECRET_BYTES {
        zeroize::Zeroize::zeroize(&mut buf);
        return Err(BitwardenError::BadOutput);
    }
    let text = Zeroizing::new(String::from_utf8(buf).map_err(|err| {
        let mut bytes = err.into_bytes();
        zeroize::Zeroize::zeroize(&mut bytes);
        BitwardenError::BadOutput
    })?);
    let trimmed = Zeroizing::new(text.trim_end_matches(['\r', '\n']).to_owned());
    if trimmed.is_empty() {
        return Err(BitwardenError::BadOutput);
    }
    Ok(trimmed)
}
