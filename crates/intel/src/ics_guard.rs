//! Heuristic security scan for `.ics` / `text/calendar` invitations.
//!
//! Catches common calendar-invite phishing vectors completely offline before a user clicks links
//! or accepts an invitation.

use url::Url;

use crate::ioc::Severity;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcsFinding {
    pub severity: Severity,
    pub message: &'static str,
}

const MAX_ATTENDEES: usize = 50;
const MAX_EVENTS: usize = 200;
const RISKY_ATTACH_EXTS: &[&str] = &[
    ".exe", ".msi", ".bat", ".cmd", ".ps1", ".js", ".vbs", ".hta", ".lnk", ".scr", ".sh", ".jar",
];

fn unfold_lines(raw: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(cont) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(cont);
            }
        } else {
            lines.push(line.to_owned());
        }
    }
    lines
}

fn extract_mailto_domain(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let idx = lower.find("mailto:")?;
    let email = line[idx + 7..]
        .split([';', ',', ' ', '>'])
        .next()?
        .trim();
    let (_, domain) = email.rsplit_once('@')?;
    let domain = domain.trim().to_ascii_lowercase();
    (!domain.is_empty()).then_some(domain)
}

fn scan_url(raw: &str, findings: &mut Vec<IcsFinding>) {
    let trimmed = raw.trim().trim_end_matches([')', '.', ',', ';']);
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("javascript:") || lower.starts_with("data:") {
        findings.push(IcsFinding {
            severity: Severity::High,
            message: "Calendar invite contains a script or data URL.",
        });
        return;
    }
    let Ok(url) = Url::parse(trimmed) else {
        return;
    };
    if url.scheme() == "http" {
        findings.push(IcsFinding {
            severity: Severity::Medium,
            message: "Calendar invite contains an unencrypted http link.",
        });
    }
    if let Some(host) = url.host_str() {
        let host_lower = host.to_ascii_lowercase();
        if host_lower.contains("xn--") {
            findings.push(IcsFinding {
                severity: Severity::High,
                message: "Calendar invite link uses a punycode domain.",
            });
        }
        let ip_candidate = host_lower.trim_start_matches('[').trim_end_matches(']');
        if ip_candidate.parse::<std::net::IpAddr>().is_ok() {
            findings.push(IcsFinding {
                severity: Severity::High,
                message: "Calendar invite link points directly to an IP address.",
            });
        }
    }
}

/// Scans an unfolded iCalendar payload for phishing, spoofing, and resource-abuse heuristics.
pub fn scan_ics(raw: &str, from_email: Option<&str>) -> Vec<IcsFinding> {
    let mut findings = Vec::new();
    let from_domain = from_email
        .and_then(|e| e.rsplit_once('@'))
        .map(|(_, d)| d.trim().to_ascii_lowercase());

    let mut events = 0usize;
    let mut attendees = 0usize;
    let mut organizer_mismatch = false;

    for line in unfold_lines(raw) {
        let upper = line.to_ascii_uppercase();
        if upper == "BEGIN:VEVENT" {
            events += 1;
            continue;
        }
        if upper.starts_with("ATTENDEE") {
            attendees += 1;
            continue;
        }
        if upper.starts_with("ORGANIZER")
            && !organizer_mismatch
            && let (Some(org_domain), Some(from_d)) =
                (extract_mailto_domain(&line), from_domain.as_deref())
            && org_domain != from_d
            && !org_domain.ends_with(&format!(".{from_d}"))
        {
            organizer_mismatch = true;
            findings.push(IcsFinding {
                severity: Severity::Medium,
                message: "Calendar organizer domain differs from the sender From domain.",
            });
        }
        if upper.starts_with("ATTACH") {
            let lower = line.to_ascii_lowercase();
            if RISKY_ATTACH_EXTS.iter().any(|ext| lower.contains(ext)) {
                findings.push(IcsFinding {
                    severity: Severity::High,
                    message: "Calendar invite references an executable or script attachment.",
                });
            }
            if let Some((_, value)) = line.split_once(':')
                && (value.to_ascii_lowercase().starts_with("http://")
                    || value.to_ascii_lowercase().starts_with("https://"))
            {
                scan_url(value, &mut findings);
            }
            continue;
        }
        if upper.starts_with("URL")
            || upper.starts_with("LOCATION")
            || upper.starts_with("DESCRIPTION")
        {
            if let Some((_, value)) = line.split_once(':') {
                for token in value.split(|c: char| c.is_whitespace() || c == '\\' || c == '<' || c == '>') {
                    let lower = token.to_ascii_lowercase();
                    if lower.starts_with("http://")
                        || lower.starts_with("https://")
                        || lower.starts_with("javascript:")
                        || lower.starts_with("data:")
                    {
                        scan_url(token, &mut findings);
                    }
                }
            }
        }
    }

    if events > MAX_EVENTS {
        findings.push(IcsFinding {
            severity: Severity::High,
            message: "Calendar invite contains an unusually large number of events.",
        });
    }
    if attendees > MAX_ATTENDEES {
        findings.push(IcsFinding {
            severity: Severity::Medium,
            message: "Calendar invite lists an unusually large number of attendees.",
        });
    }

    findings.dedup();
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_invite_has_no_findings() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nORGANIZER:mailto:alice@example.com\r\nURL:https://meet.example.com/room\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        assert!(scan_ics(ics, Some("alice@example.com")).is_empty());
    }

    #[test]
    fn flags_spoofed_organizer_ip_link_and_risky_attachment() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nORGANIZER:mailto:boss@evil.example\r\nDESCRIPTION:Join http://198.51.100.5/phish\r\nATTACH:https://evil.example/drop.exe\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let findings = scan_ics(ics, Some("boss@company.example"));
        assert!(findings.iter().any(|f| f.message.contains("organizer domain")));
        assert!(findings.iter().any(|f| f.message.contains("IP address")));
        assert!(findings.iter().any(|f| f.message.contains("executable")));
    }
}
