//! Offline IOC extraction, defanging, and phishing signal detection.

use std::collections::BTreeSet;
use std::net::IpAddr;

use kbox_mime::original::checks::{Checks, Outcome, ReplyTo, Verdict};

const MAX_ITEMS: usize = 200;

/// Risk severity for an offline heuristic finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Medium,
    High,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// One heuristic finding produced without contacting any external service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub severity: Severity,
    pub code: &'static str,
    pub detail: String,
}

/// Extracted indicators of compromise (stored raw + defanged helpers).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Iocs {
    pub urls: Vec<String>,
    pub domains: Vec<String>,
    pub ips: Vec<String>,
    pub hashes: Vec<String>,
}

/// Defangs a URL so Markdown viewers never auto-link or prefetch it.
pub fn defang_url(url: &str) -> String {
    let scheme_fixed = if let Some(rest) = url.strip_prefix("https://") {
        format!("hxxps://{rest}")
    } else if let Some(rest) = url.strip_prefix("http://") {
        format!("hxxp://{rest}")
    } else if let Some(rest) = url.strip_prefix("HTTPS://") {
        format!("hxxps://{rest}")
    } else if let Some(rest) = url.strip_prefix("HTTP://") {
        format!("hxxp://{rest}")
    } else {
        url.to_owned()
    };
    if let Some((head, rest)) = scheme_fixed.split_once("://") {
        let (host, tail) = split_host_tail(rest);
        format!("{head}://{}{tail}", host.replace('.', "[.]"))
    } else {
        scheme_fixed.replace('.', "[.]")
    }
}

/// Defangs a domain name (`example.com` -> `example[.]com`).
pub fn defang_domain(domain: &str) -> String {
    domain.replace('.', "[.]")
}

/// Defangs an IPv4 or IPv6 address.
pub fn defang_ip(ip: &str) -> String {
    if ip.contains(':') {
        ip.replace(':', "[:]")
    } else {
        ip.replace('.', "[.]")
    }
}

fn split_host_tail(after_scheme: &str) -> (&str, &str) {
    let idx = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    after_scheme.split_at(idx)
}

fn host_from_url(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("://")?;
    let (authority, _) = split_host_tail(rest);
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    if host_port.starts_with('[') {
        let end = host_port.find(']')?;
        return Some(&host_port[1..end]);
    }
    let host = host_port.split(':').next()?;
    (!host.is_empty()).then_some(host)
}

fn trim_trailing_punct(s: &str) -> &str {
    s.trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ':' | ')' | ']' | '>' | '"' | '\''))
}

fn is_hex_hash(token: &str) -> bool {
    matches!(token.len(), 32 | 40 | 64) && token.bytes().all(|b| b.is_ascii_hexdigit())
}

fn push_bounded(set: &mut BTreeSet<String>, value: String) {
    if set.len() < MAX_ITEMS && !value.is_empty() {
        set.insert(value);
    }
}

/// Extracts URLs, domains, IP addresses, and MD5/SHA-1/SHA-256 hashes from text and metadata.
pub fn extract(text: &str, relay_ips: &[IpAddr], extra_hashes: &[String]) -> Iocs {
    let mut urls = BTreeSet::new();
    let mut domains = BTreeSet::new();
    let mut ips = BTreeSet::new();
    let mut hashes = BTreeSet::new();

    for ip in relay_ips {
        push_bounded(&mut ips, ip.to_string());
    }
    for h in extra_hashes {
        let lower = h.trim().to_ascii_lowercase();
        if is_hex_hash(&lower) {
            push_bounded(&mut hashes, lower);
        }
    }

    for raw_tok in text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'')) {
        let tok = trim_trailing_punct(raw_tok.trim_start_matches(['(', '[']));
        if tok.is_empty() {
            continue;
        }
        let lower = tok.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            push_bounded(&mut urls, tok.to_owned());
            if let Some(host) = host_from_url(tok) {
                if host.parse::<IpAddr>().is_ok() {
                    push_bounded(&mut ips, host.to_owned());
                } else {
                    push_bounded(&mut domains, host.to_ascii_lowercase());
                }
            }
            continue;
        }
        if let Ok(ip) = tok.parse::<IpAddr>() {
            push_bounded(&mut ips, ip.to_string());
            continue;
        }
        if is_hex_hash(&lower) {
            push_bounded(&mut hashes, lower);
        }
    }

    Iocs {
        urls: urls.into_iter().collect(),
        domains: domains.into_iter().collect(),
        ips: ips.into_iter().collect(),
        hashes: hashes.into_iter().collect(),
    }
}

fn email_domain(addr: &str) -> &str {
    addr.trim()
        .rsplit_once('@')
        .map_or("", |(_, d)| d.trim_end_matches('>'))
}

fn looks_like_idn_or_punycode(host: &str) -> bool {
    host.to_ascii_lowercase()
        .split('.')
        .any(|label| label.starts_with("xn--"))
        || !host.is_ascii()
}

/// Evaluates offline phishing heuristics against trusted server checks and extracted IOCs.
pub fn phishing_signals(checks: &Checks, iocs: &Iocs) -> Vec<Finding> {
    let mut out = Vec::new();
    let from_domain = checks.from_domain().to_ascii_lowercase();

    if checks.verdict == Verdict::Failed
        || checks.dmarc.outcome == Outcome::Fail
        || checks.spf.outcome == Outcome::Fail
        || checks.dkim.outcome == Outcome::Fail
    {
        out.push(Finding {
            severity: Severity::High,
            code: "auth_failure",
            detail: format!(
                "Server auth failure (verdict: {:?}, spf: {}, dkim: {}, dmarc: {}).",
                checks.verdict, checks.spf.result, checks.dkim.result, checks.dmarc.result
            ),
        });
    }

    if checks.reply == ReplyTo::OtherDomain && !checks.reply_to.is_empty() {
        out.push(Finding {
            severity: Severity::Medium,
            code: "reply_to_mismatch",
            detail: format!(
                "Reply-To domain ({}) differs from From domain ({}).",
                defang_domain(email_domain(&checks.reply_to)),
                defang_domain(&from_domain)
            ),
        });
    }

    // Display-name spoofing: display name embeds a different email address than From.
    let display = checks.from_name.trim().to_ascii_lowercase();
    if let Some((_, embedded)) = display.rsplit_once('@') {
        let embedded_domain = embedded
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-')
            .next()
            .unwrap_or_default();
        if !embedded_domain.is_empty() && !from_domain.is_empty() && embedded_domain != from_domain
        {
            out.push(Finding {
                severity: Severity::High,
                code: "display_name_spoof",
                detail: format!(
                    "Display name references '{}' while From domain is '{}'.",
                    defang_domain(embedded_domain),
                    defang_domain(&from_domain)
                ),
            });
        }
    }

    if !from_domain.is_empty() && looks_like_idn_or_punycode(&from_domain) {
        out.push(Finding {
            severity: Severity::Medium,
            code: "from_idn_homograph",
            detail: format!(
                "From domain uses punycode or non-ASCII characters: '{}'.",
                defang_domain(&from_domain)
            ),
        });
    }

    for url in &iocs.urls {
        let Some(host) = host_from_url(url) else {
            continue;
        };
        if host.parse::<IpAddr>().is_ok() {
            out.push(Finding {
                severity: Severity::Medium,
                code: "ip_literal_url",
                detail: format!("URL points directly to an IP address: {}", defang_url(url)),
            });
        } else if looks_like_idn_or_punycode(host) {
            out.push(Finding {
                severity: Severity::Medium,
                code: "url_idn_homograph",
                detail: format!(
                    "URL host uses punycode or non-ASCII characters: '{}'.",
                    defang_domain(host)
                ),
            });
        }
    }

    out
}
