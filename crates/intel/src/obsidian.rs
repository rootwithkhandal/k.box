//! Safe local Obsidian Markdown export (YAML frontmatter, defanged IOCs, no overwrites).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use thiserror::Error;

use crate::Report;
use crate::ioc::{defang_domain, defang_ip, defang_url};

const MAX_BODY_CHARS: usize = 32_000;
const MAX_COLLISIONS: usize = 1_000;

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("vault directory does not exist or is not a directory")]
    InvalidVault,
    #[error("export path escapes the vault directory")]
    PathEscape,
    #[error("could not find a free note filename after {MAX_COLLISIONS} attempts")]
    TooManyCollisions,
    #[error("I/O error writing note: {0}")]
    Io(#[from] std::io::Error),
}

fn yaml_quote(s: &str) -> String {
    let cleaned = s.replace(['\r', '\n'], " ");
    let escaped = cleaned.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// Sanitizes a single filename component safely for Linux, macOS, and Windows.
pub fn safe_filename(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            ':' | '*' | '?' | '"' | '<' | '>' | '|' | '/' | '\\' => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' '])
        .trim();
    let mut out = String::new();
    for c in trimmed.chars() {
        if out.len() + c.len_utf8() > 120 {
            break;
        }
        out.push(c);
    }
    let stem = out
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if out.is_empty() || reserved {
        "email-note".to_owned()
    } else {
        out
    }
}

fn sanitize_subfolder(subfolder: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in Path::new(subfolder).components() {
        if let Component::Normal(part) = comp {
            let clean = safe_filename(&part.to_string_lossy());
            if !clean.is_empty() {
                out.push(clean);
            }
        }
    }
    out
}

/// Escapes inline Markdown/HTML angle brackets so raw mail text cannot inject active HTML.
fn escape_body(body: &str) -> String {
    let mut sliced = String::new();
    for c in body.chars().take(MAX_BODY_CHARS) {
        sliced.push(c);
    }
    if body.chars().count() > MAX_BODY_CHARS {
        sliced.push_str("\n\n[...truncated...]");
    }
    sliced
}

/// Renders a sanitized Markdown report suitable for an Obsidian vault.
pub fn render_markdown(report: &Report) -> String {
    let title = if report.subject.trim().is_empty() {
        "Untitled Email"
    } else {
        report.subject.trim()
    };
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("title: {}\n", yaml_quote(title)));
    out.push_str(&format!("from: {}\n", yaml_quote(&report.from)));
    if !report.reply_to.is_empty() {
        out.push_str(&format!("reply_to: {}\n", yaml_quote(&report.reply_to)));
    }
    if !report.message_id.is_empty() {
        out.push_str(&format!("message_id: {}\n", yaml_quote(&report.message_id)));
    }
    if let Some(ms) = report.date_ms {
        out.push_str(&format!("date_ms: {ms}\n"));
    }
    out.push_str(&format!(
        "auth_verdict: {}\n",
        yaml_quote(&format!("{:?}", report.auth_verdict))
    ));
    out.push_str(&format!("spf: {}\n", yaml_quote(&report.spf)));
    out.push_str(&format!("dkim: {}\n", yaml_quote(&report.dkim)));
    out.push_str(&format!("dmarc: {}\n", yaml_quote(&report.dmarc)));
    out.push_str("tags:\n  - kbox\n  - email-intel\n");
    if !report.findings.is_empty() {
        out.push_str("flags:\n");
        for f in &report.findings {
            out.push_str(&format!("  - {}\n", yaml_quote(f.code)));
        }
    }
    out.push_str("---\n\n");

    out.push_str(&format!("# {}\n\n", title.replace(['\r', '\n'], " ")));
    out.push_str(&format!(
        "- **From:** {}\n",
        if report.from_name.is_empty() {
            report.from.clone()
        } else {
            format!("{} <{}>", report.from_name, report.from)
        }
    ));
    if !report.reply_to.is_empty() {
        out.push_str(&format!("- **Reply-To:** {}\n", report.reply_to));
    }
    out.push_str(&format!(
        "- **Auth:** `{:?}` (SPF: `{}`, DKIM: `{}`, DMARC: `{}`)\n\n",
        report.auth_verdict, report.spf, report.dkim, report.dmarc
    ));

    if !report.findings.is_empty() {
        out.push_str("## Risk Signals\n\n");
        for f in &report.findings {
            out.push_str(&format!(
                "- **[{}] `{}`:** {}\n",
                f.severity.as_str().to_uppercase(),
                f.code,
                f.detail
            ));
        }
        out.push('\n');
    }

    if !report.iocs.urls.is_empty()
        || !report.iocs.domains.is_empty()
        || !report.iocs.ips.is_empty()
        || !report.iocs.hashes.is_empty()
    {
        out.push_str("## Extracted IOCs (Defanged)\n\n");
        if !report.iocs.urls.is_empty() {
            out.push_str("### URLs\n\n");
            for u in &report.iocs.urls {
                out.push_str(&format!("- `{}`\n", defang_url(u)));
            }
            out.push('\n');
        }
        if !report.iocs.domains.is_empty() {
            out.push_str("### Domains\n\n");
            for d in &report.iocs.domains {
                out.push_str(&format!("- `{}`\n", defang_domain(d)));
            }
            out.push('\n');
        }
        if !report.iocs.ips.is_empty() {
            out.push_str("### IPs\n\n");
            for ip in &report.iocs.ips {
                out.push_str(&format!("- `{}`\n", defang_ip(ip)));
            }
            out.push('\n');
        }
        if !report.iocs.hashes.is_empty() {
            out.push_str("### Hashes\n\n");
            for h in &report.iocs.hashes {
                out.push_str(&format!("- `{h}`\n"));
            }
            out.push('\n');
        }
    }

    if !report.attachments.is_empty() {
        out.push_str("## Attachments\n\n");
        out.push_str("| Name | Type | Size | Risky | SHA-256 |\n");
        out.push_str("| --- | --- | ---: | --- | --- |\n");
        for a in &report.attachments {
            let safe = a.name.replace('|', "\\|").replace(['\r', '\n'], " ");
            let hash = a.sha256.as_deref().unwrap_or("-");
            out.push_str(&format!(
                "| {} | `{}` | {} B | {} | `{}` |\n",
                safe,
                a.mime,
                a.size,
                if a.risky_extension { "yes" } else { "no" },
                hash
            ));
        }
        out.push('\n');
    }

    let body = escape_body(&report.plain_body);
    let max_tildes = body
        .lines()
        .map(|l| l.trim_start().bytes().take_while(|&b| b == b'~').count())
        .max()
        .unwrap_or(0);
    let fence = "~".repeat(max_tildes.max(3) + 1);
    out.push_str("## Body (Plain Text)\n\n");
    out.push_str(&format!("{fence}text\n"));
    out.push_str(&body);
    out.push_str(&format!("\n{fence}\n"));
    out
}

/// Writes `report` as a new `.md` file inside `vault_dir/subfolder` without overwriting files.
pub fn export_report(
    vault_dir: &Path,
    subfolder: &str,
    report: &Report,
) -> Result<PathBuf, ExportError> {
    if !vault_dir.is_dir() {
        return Err(ExportError::InvalidVault);
    }
    let vault_canon = fs::canonicalize(vault_dir)?;
    let rel = sanitize_subfolder(subfolder);
    let target_dir = vault_canon.join(rel);
    fs::create_dir_all(&target_dir)?;
    let target_canon = fs::canonicalize(&target_dir)?;
    if !target_canon.starts_with(&vault_canon) {
        return Err(ExportError::PathEscape);
    }

    let base = safe_filename(if report.subject.trim().is_empty() {
        "email-note"
    } else {
        report.subject.trim()
    });
    let content = render_markdown(report);

    for attempt in 0..MAX_COLLISIONS {
        let name = if attempt == 0 {
            format!("{base}.md")
        } else {
            format!("{base}-{}.md", attempt + 1)
        };
        let path = target_canon.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(content.as_bytes())?;
                file.sync_all()?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(ExportError::Io(e)),
        }
    }
    Err(ExportError::TooManyCollisions)
}
