//! Disposable Windows Sandbox (`.wsb`) configuration generator for untrusted attachments.
//!
//! Creates a locked-down `.wsb` XML file pointing exclusively to an isolated staging folder:
//! networking, clipboard, audio/video, printer redirection, and vGPU are disabled by default,
//! `ProtectedClient` is enabled, and the mapped folder is mounted read-only.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::obsidian::safe_filename;

const SANDBOX_FOLDER: &str = r"C:\Users\WDAGUtilityAccount\Desktop\Attachment";
static COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Error)]
pub enum WsbError {
    #[error("mapped host folder must be an absolute path without control characters")]
    InvalidHostFolder,
    #[error("refusing to map a k.box profile directory or user root into the sandbox")]
    ForbiddenHostFolder,
    #[error("I/O error staging sandbox attachment: {0}")]
    Io(#[from] std::io::Error),
}

/// Security options for a generated Windows Sandbox `.wsb` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WsbConfig {
    pub networking: bool,
    pub read_only: bool,
    pub clipboard: bool,
    pub vgpu: bool,
    pub audio_input: bool,
    pub video_input: bool,
    pub printer_redirection: bool,
    pub protected_client: bool,
}

impl Default for WsbConfig {
    /// Strictest safe defaults: offline, read-only, no clipboard/device redirection.
    fn default() -> Self {
        Self {
            networking: false,
            read_only: true,
            clipboard: false,
            vgpu: false,
            audio_input: false,
            video_input: false,
            printer_redirection: false,
            protected_client: true,
        }
    }
}

fn enable_disable(on: bool) -> &'static str {
    if on { "Enable" } else { "Disable" }
}

fn escape_xml(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

fn validate_host_folder(folder: &Path) -> Result<String, WsbError> {
    let text = folder.to_str().ok_or(WsbError::InvalidHostFolder)?;
    if text.is_empty() || text.chars().any(char::is_control) {
        return Err(WsbError::InvalidHostFolder);
    }
    // Accept both native absolute paths and Windows drive/UNC paths when generating from any OS.
    let is_windows_abs = {
        let bytes = text.as_bytes();
        (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/'))
            || text.starts_with(r"\\")
    };
    if !folder.is_absolute() && !is_windows_abs {
        return Err(WsbError::InvalidHostFolder);
    }
    if folder.components().any(|c| match c {
        Component::Normal(part) => {
            let lower = part.to_string_lossy().to_ascii_lowercase();
            lower == ".kbox" || lower == ".kbox-devel" || lower == ".ssh" || lower == ".gnupg"
        }
        _ => false,
    }) {
        return Err(WsbError::ForbiddenHostFolder);
    }
    // Refuse mapping bare drive roots like `C:\` or `/`.
    if folder.parent().is_none() || text.len() <= 3 && is_windows_abs {
        return Err(WsbError::ForbiddenHostFolder);
    }
    Ok(text.to_owned())
}

/// Renders a hardened Windows Sandbox `.wsb` XML configuration for `host_folder`.
pub fn render_wsb(host_folder: &Path, config: &WsbConfig) -> Result<String, WsbError> {
    let host = validate_host_folder(host_folder)?;
    Ok(format!(
        "<Configuration>\n\
         \x20 <VGpu>{vgpu}</VGpu>\n\
         \x20 <Networking>{net}</Networking>\n\
         \x20 <MappedFolders>\n\
         \x20   <MappedFolder>\n\
         \x20     <HostFolder>{host}</HostFolder>\n\
         \x20     <SandboxFolder>{sandbox}</SandboxFolder>\n\
         \x20     <ReadOnly>{ro}</ReadOnly>\n\
         \x20   </MappedFolder>\n\
         \x20 </MappedFolders>\n\
         \x20 <AudioInput>{audio}</AudioInput>\n\
         \x20 <VideoInput>{video}</VideoInput>\n\
         \x20 <ProtectedClient>{protected}</ProtectedClient>\n\
         \x20 <PrinterRedirection>{printer}</PrinterRedirection>\n\
         \x20 <ClipboardRedirection>{clip}</ClipboardRedirection>\n\
         </Configuration>\n",
        vgpu = enable_disable(config.vgpu),
        net = enable_disable(config.networking),
        host = escape_xml(&host),
        sandbox = SANDBOX_FOLDER,
        ro = if config.read_only { "true" } else { "false" },
        audio = enable_disable(config.audio_input),
        video = enable_disable(config.video_input),
        protected = enable_disable(config.protected_client),
        printer = enable_disable(config.printer_redirection),
        clip = enable_disable(config.clipboard),
    ))
}

/// Writes `bytes` into a fresh isolated folder under `staging_root` and writes the `.wsb`
/// launcher file alongside (not inside) the mapped folder. Returns `(wsb_path, mapped_dir)`.
pub fn stage_attachment(
    staging_root: &Path,
    file_name: &str,
    bytes: &[u8],
    config: &WsbConfig,
) -> Result<(PathBuf, PathBuf), WsbError> {
    fs::create_dir_all(staging_root)?;
    let root = fs::canonicalize(staging_root)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let session_dir = root.join(format!("kbox-wsb-{stamp}-{}-{id}", std::process::id()));
    let mapped_dir = session_dir.join("payload");
    fs::create_dir_all(&mapped_dir)?;

    let safe = safe_filename(file_name);
    let payload_path = mapped_dir.join(safe);
    let mut payload_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&payload_path)?;
    payload_file.write_all(bytes)?;
    payload_file.sync_all()?;

    let xml = render_wsb(&mapped_dir, config)?;
    let wsb_path = session_dir.join("open-attachment.wsb");
    let mut wsb_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&wsb_path)?;
    wsb_file.write_all(xml.as_bytes())?;
    wsb_file.sync_all()?;

    Ok((wsb_path, mapped_dir))
}
