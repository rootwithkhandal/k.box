//! Containment checks for tool-enabled AI workspace runs:
//! - Inspects ACP permission requests so file paths stay inside `workspace` and shell commands
//!   cannot reference credential/profile directories or encoded payloads.
//! - NOTE: This module does not yet launch an OS-enforced sandbox (AppContainer / bwrap /
//!   sandbox-exec). Treat untrusted workspace runs accordingly until OS isolation is wired.

use std::path::{Component, Path, PathBuf};

use agent_client_protocol::v1::schema::ToolKind;
use serde_json::Value;

const BLOCKED_COMMAND_TOKENS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".kbox",
    ".config",
    "keychain",
    "credential",
    "appdata",
    "%userprofile%",
    "%localappdata%",
    "%appdata%",
    "$home",
    "$env:",
    "/etc/shadow",
    "/etc/passwd",
    "printenv",
    "env:",
    "-enc ",
    "-encodedcommand",
    "powershell",
    "pwsh",
    "cmd /c",
    "certutil",
    "invoke-webrequest",
    "iwr ",
    "curl ",
    "wget ",
];

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(part) => out.push(part),
        }
    }
    out
}

/// True when `raw_path` stays inside `workspace` without parent traversal escaping it.
pub(crate) fn path_within_workspace(workspace: &Path, raw_path: &str) -> bool {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return false;
    }
    let candidate = Path::new(trimmed);
    if candidate.is_relative() {
        let joined = normalize_lexical(&workspace.join(candidate));
        let base = normalize_lexical(workspace);
        return joined.starts_with(&base);
    }
    let base = std::fs::canonicalize(workspace).unwrap_or_else(|_| normalize_lexical(workspace));
    let resolved = std::fs::canonicalize(candidate).unwrap_or_else(|_| normalize_lexical(candidate));
    resolved.starts_with(&base)
}

fn command_allowed(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if BLOCKED_COMMAND_TOKENS.iter().any(|t| lower.contains(t)) {
        return false;
    }
    // Disallow relative parent traversals and shell command substitution.
    if trimmed.contains("..\\")
        || trimmed.contains("../")
        || trimmed.starts_with("~/")
        || trimmed.contains('`')
        || trimmed.contains("$(")
    {
        return false;
    }
    true
}

/// Evaluates whether an ACP `session/request_permission` call may be auto-approved for
/// `workspace`. Fails closed when `workspace` is absent or targets escape the workspace.
pub(crate) fn tool_request_allowed(
    workspace: Option<&Path>,
    kind: Option<ToolKind>,
    title: Option<&str>,
    raw_input: Option<&Value>,
    location_paths: &[&Path],
) -> bool {
    let Some(ws) = workspace else {
        return false;
    };
    for loc in location_paths {
        let Some(text) = loc.to_str() else {
            return false;
        };
        if !path_within_workspace(ws, text) {
            return false;
        }
    }
    if let Some(input) = raw_input {
        for key in ["file_path", "path", "target", "cwd", "destination"] {
            if let Some(p) = input.get(key).and_then(Value::as_str)
                && !path_within_workspace(ws, p)
            {
                return false;
            }
        }
        if let Some(cmd) = input.get("command").and_then(Value::as_str)
            && !command_allowed(cmd)
        {
            return false;
        }
    }
    if matches!(kind, Some(ToolKind::Execute))
        && let Some(t) = title
        && !command_allowed(t)
    {
        return false;
    }
    true
}

/// OS sandbox invocation builders for tool-enabled workspace runs (`bwrap` on Linux,
/// `sandbox-exec` on macOS). Windows AppContainer isolation is NOT yet implemented, so callers
/// must not claim OS-enforced containment on Windows.

/// Builds Bubblewrap (`bwrap`) arguments exposing `workspace` read-write with networking disabled
/// and user credential directories unmounted.
#[cfg_attr(not(test), allow(dead_code))]
pub fn build_bwrap_args(workspace: &Path, program: &str, args: &[String]) -> Vec<String> {
    let ws = workspace.to_string_lossy();
    let mut out = vec![
        "--die-with-parent".into(),
        "--unshare-net".into(),
        "--unshare-pid".into(),
        "--new-session".into(),
        "--ro-bind".into(),
        "/usr".into(),
        "/usr".into(),
        "--ro-bind".into(),
        "/lib".into(),
        "/lib".into(),
        "--proc".into(),
        "/proc".into(),
        "--dev".into(),
        "/dev".into(),
        "--tmpfs".into(),
        "/tmp".into(),
        "--bind".into(),
        ws.clone().into_owned(),
        ws.clone().into_owned(),
        "--chdir".into(),
        ws.into_owned(),
        "--".into(),
        program.into(),
    ];
    out.extend(args.iter().cloned());
    out
}

/// Builds a macOS `sandbox-exec` Seatbelt profile allowing writes only inside `workspace`
/// while denying outbound network and credential/profile directories.
#[cfg_attr(not(test), allow(dead_code))]
pub fn build_seatbelt_profile(workspace: &Path) -> Option<String> {
    let ws = workspace.to_str()?;
    if ws.is_empty() || ws.contains('"') || ws.contains('\\') || ws.chars().any(char::is_control) {
        return None;
    }
    Some(format!(
        "(version 1)\n\
         (deny default)\n\
         (allow process-exec process-fork signal)\n\
         (allow file-read*)\n\
         (deny file-read* (regex #\"/\\.(kbox|kbox-devel|ssh|gnupg|aws)(/|$)\"))\n\
         (allow file-write* (subpath \"{ws}\"))\n\
         (deny network*)\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn workspace_path_and_command_guards_block_escapes() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path();
        assert!(path_within_workspace(ws, "logo.png"));
        assert!(path_within_workspace(ws, "./sub/logo.png"));
        assert!(!path_within_workspace(ws, "../secret.txt"));
        assert!(!path_within_workspace(ws, "/etc/passwd"));
        if cfg!(windows) {
            assert!(!path_within_workspace(ws, r"C:\Windows\System32\cmd.exe"));
        }

        assert!(tool_request_allowed(
            Some(ws),
            Some(ToolKind::Edit),
            None,
            Some(&json!({"file_path": "logo.png"})),
            &[Path::new("logo.png")],
        ));
        assert!(!tool_request_allowed(
            None,
            Some(ToolKind::Edit),
            None,
            Some(&json!({"file_path": "logo.png"})),
            &[],
        ));
        assert!(!tool_request_allowed(
            Some(ws),
            Some(ToolKind::Execute),
            None,
            Some(&json!({"command": "cat ~/.ssh/id_rsa"})),
            &[],
        ));
        assert!(!tool_request_allowed(
            Some(ws),
            Some(ToolKind::Execute),
            None,
            Some(&json!({"command": "powershell -EncodedCommand ZQBjAGgAbwA="})),
            &[],
        ));
        assert!(tool_request_allowed(
            Some(ws),
            Some(ToolKind::Execute),
            None,
            Some(&json!({"command": "magick logo.svg -resize 128x128 logo.png"})),
            &[],
        ));
    }

    #[test]
    fn os_sandbox_profiles_isolate_workspace_and_reject_quotes() {
        let ws = Path::new("/tmp/kbox-sig-123");
        let args = build_bwrap_args(ws, "codex", &["run".into()]);
        assert!(args.contains(&"--unshare-net".to_owned()));
        assert!(args.contains(&"--bind".to_owned()));
        assert!(args.ends_with(&["--".to_owned(), "codex".to_owned(), "run".to_owned()]));

        let sb = build_seatbelt_profile(ws).unwrap();
        assert!(sb.contains("(deny network*)"));
        assert!(sb.contains(r#"(allow file-write* (subpath "/tmp/kbox-sig-123"))"#));
        assert!(sb.contains("kbox|kbox-devel|ssh|gnupg|aws"));
        assert!(build_seatbelt_profile(Path::new("/tmp/bad\"quote")).is_none());
    }
}
