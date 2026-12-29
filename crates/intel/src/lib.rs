//! Offline email intelligence and safe local Obsidian Markdown export.
//!
//! Strictly opt-in and local-only: this crate makes zero network requests and never opens,
//! resolves, or executes any extracted URL, IP, or attachment.

pub mod archive;
pub mod hash_list;
pub mod ics_guard;
pub mod ioc;
pub mod obsidian;
pub mod triage;
pub mod unsubscribe;
pub mod wsb;

use kbox_core::contract::model::AccountId;
use kbox_mime::Original;
use kbox_mime::original::checks::{Outcome, ReplyTo, Verdict};
use sha2::{Digest, Sha256};

pub use ioc::{Finding, Iocs, Severity, defang_domain, defang_ip, defang_url};
pub use obsidian::{ExportError, export_report};

/// An attachment summarized without executing or writing it to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentInfo {
    pub name: String,
    pub mime: String,
    pub size: usize,
    pub sha256: Option<String>,
    pub risky_extension: bool,
}

/// Complete offline intelligence report for one RFC 5322 message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub subject: String,
    pub from_name: String,
    pub from: String,
    pub reply_to: String,
    pub message_id: String,
    pub date_ms: Option<i64>,
    pub auth_verdict: Verdict,
    pub spf: String,
    pub dkim: String,
    pub dmarc: String,
    pub iocs: Iocs,
    pub findings: Vec<Finding>,
    pub attachments: Vec<AttachmentInfo>,
    pub plain_body: String,
}

impl Report {
    /// Renders this report as a sanitized Obsidian Markdown note with YAML frontmatter.
    pub fn to_obsidian_markdown(&self) -> String {
        obsidian::render_markdown(self)
    }
}

const RISKY_EXTS: &[&str] = &[
    "appimage", "bat", "bin", "cmd", "com", "command", "deb", "desktop", "dmg", "exe", "fish",
    "hta", "jar", "jnlp", "js", "jse", "lnk", "msi", "php", "pkg", "pl", "ps1", "py", "rb", "rpm",
    "scr", "sh", "url", "vbe", "vbs", "wsf", "wsh",
];

fn is_risky_extension(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    let Some((_, ext)) = lower.rsplit_once('.') else {
        return false;
    };
    RISKY_EXTS.contains(&ext)
}

fn outcome_label(outcome: Outcome, raw: &str) -> String {
    if !raw.is_empty() {
        return raw.to_owned();
    }
    match outcome {
        Outcome::Pass => "pass",
        Outcome::Fail => "fail",
        Outcome::Missing => "none",
        Outcome::Unsure => "unsure",
        Outcome::Unchecked => "unchecked",
    }
    .to_owned()
}

/// Analyzes raw RFC 5322 message bytes completely offline.
/// `authserv` is the receiving server's documented authserv-id when known.
pub fn analyze_raw(raw: &[u8], authserv: Option<&str>) -> Report {
    let original = Original::read(raw.to_vec(), authserv);
    let checks = &original.checks;

    let (subject, message_id, date_ms, plain_body) =
        match kbox_mime::parse(raw, AccountId(0), "intel", None) {
            Ok((meta, body)) => {
                let text = if let Some(t) = body.text.filter(|s| !s.trim().is_empty()) {
                    t
                } else if let Some(html) = body.html.as_deref() {
                    kbox_mime::html_text(html)
                } else {
                    String::new()
                };
                (
                    meta.subject,
                    meta.message_id.unwrap_or_default(),
                    Some(meta.date),
                    text,
                )
            }
            Err(_) => (String::new(), String::new(), None, String::new()),
        };

    let mut attachments = Vec::new();
    for (idx, p) in original.parts.iter().enumerate() {
        if p.name.is_empty() && p.mime.starts_with("text/") {
            continue;
        }
        if p.name.is_empty() && p.mime.starts_with("multipart/") {
            continue;
        }
        let sha256 = original.part_bytes(idx).map(|bytes| {
            let digest = Sha256::digest(bytes);
            let mut hex = String::with_capacity(64);
            for b in digest {
                use std::fmt::Write;
                let _ = write!(&mut hex, "{b:02x}");
            }
            hex
        });
        let name = if p.name.is_empty() {
            format!("part-{idx}")
        } else {
            p.name.clone()
        };
        let risky_extension = is_risky_extension(&name);
        attachments.push(AttachmentInfo {
            name,
            mime: p.mime.clone(),
            size: p.size,
            sha256,
            risky_extension,
        });
    }

    let relay_ips: Vec<std::net::IpAddr> = original.path.hops.iter().filter_map(|h| h.ip).collect();
    let attachment_hashes: Vec<String> = attachments
        .iter()
        .filter_map(|a| a.sha256.clone())
        .collect();
    let iocs = ioc::extract(&plain_body, &relay_ips, &attachment_hashes);

    let mut findings = ioc::phishing_signals(checks, &iocs);
    for att in &attachments {
        if att.risky_extension {
            findings.push(Finding {
                severity: Severity::High,
                code: "risky_attachment",
                detail: format!("Attachment '{}' has an executable or script extension.", att.name),
            });
        }
    }
    if checks.reply == ReplyTo::OtherDomain && !checks.reply_to.is_empty() {
        // Already emitted in phishing_signals; keep Report clean.
    }

    Report {
        subject,
        from_name: checks.from_name.clone(),
        from: checks.from.clone(),
        reply_to: checks.reply_to.clone(),
        message_id,
        date_ms,
        auth_verdict: checks.verdict,
        spf: outcome_label(checks.spf.outcome, &checks.spf.result),
        dkim: outcome_label(checks.dkim.outcome, &checks.dkim.result),
        dmarc: outcome_label(checks.dmarc.outcome, &checks.dmarc.result),
        iocs,
        findings,
        attachments,
        plain_body,
    }
}
