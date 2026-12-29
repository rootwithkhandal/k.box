//! Offline `List-Unsubscribe` header sanity check (RFC 2369 / RFC 8058).
//!
//! Never fetches or follows the unsubscribe URL: checks scheme, host, credentials, IP literals,
//! punycode homographs, suspicious redirect parameters, and domain alignment with the sender.

use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsubscribeVerdict {
    Safe,
    Caution,
    Suspicious,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsubscribeReport {
    pub target: String,
    pub verdict: UnsubscribeVerdict,
    pub reasons: Vec<&'static str>,
}

const REDIRECT_PARAMS: &[&str] = &["redirect", "redirect_uri", "redirect_url", "url", "next", "goto", "dest", "target"];

/// Parses `<https://...>, <mailto:...>` entries from a `List-Unsubscribe` header value.
pub fn parse_targets(header: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = header;
    while let Some(start) = rest.find('<') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('>') else {
            break;
        };
        let target = after[..end].trim();
        if !target.is_empty() {
            out.push(target.to_owned());
        }
        rest = &after[end + 1..];
    }
    out
}

fn host_matches_domain(host: &str, domain: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || domain.is_empty() {
        return false;
    }
    host == domain
        || host
            .strip_suffix(&domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

fn is_ip_host(host: &str) -> bool {
    let stripped = host.trim_start_matches('[').trim_end_matches(']');
    stripped.parse::<std::net::IpAddr>().is_ok()
}

/// Checks one `List-Unsubscribe` header against the message's `From` address domain.
pub fn check_header(header: &str, from_email: &str) -> Vec<UnsubscribeReport> {
    let from_domain = from_email
        .rsplit_once('@')
        .map(|(_, d)| d.trim().to_ascii_lowercase())
        .unwrap_or_default();
    parse_targets(header)
        .into_iter()
        .map(|target| check_target(&target, &from_domain))
        .collect()
}

fn check_target(target: &str, from_domain: &str) -> UnsubscribeReport {
    let mut reasons = Vec::new();
    let mut suspicious = false;
    let mut caution = false;

    if target.to_ascii_lowercase().starts_with("mailto:") {
        let mail = target[7..].split('?').next().unwrap_or("");
        if let Some((_, d)) = mail.rsplit_once('@')
            && !from_domain.is_empty()
            && !host_matches_domain(d, from_domain)
        {
            caution = true;
            reasons.push("mailto unsubscribe domain differs from sender domain");
        }
        let verdict = if caution {
            UnsubscribeVerdict::Caution
        } else {
            UnsubscribeVerdict::Safe
        };
        return UnsubscribeReport {
            target: target.to_owned(),
            verdict,
            reasons,
        };
    }

    let Ok(url) = Url::parse(target) else {
        return UnsubscribeReport {
            target: target.to_owned(),
            verdict: UnsubscribeVerdict::Suspicious,
            reasons: vec!["unsubscribe link is not a valid URL"],
        };
    };

    if url.scheme() != "https" {
        suspicious = true;
        reasons.push("unsubscribe link does not use https");
    }
    if !url.username().is_empty() || url.password().is_some() {
        suspicious = true;
        reasons.push("unsubscribe link contains embedded credentials");
    }
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    if host.is_empty() {
        suspicious = true;
        reasons.push("unsubscribe link is missing a host");
    } else {
        if is_ip_host(&host) {
            suspicious = true;
            reasons.push("unsubscribe link points directly to an IP address");
        }
        if host.contains("xn--") {
            suspicious = true;
            reasons.push("unsubscribe host uses punycode");
        }
        if !from_domain.is_empty() && !host_matches_domain(&host, from_domain) {
            caution = true;
            reasons.push("unsubscribe host differs from sender domain");
        }
    }
    for (key, value) in url.query_pairs() {
        let key_lower = key.to_ascii_lowercase();
        let val_lower = value.to_ascii_lowercase();
        if REDIRECT_PARAMS.contains(&key_lower.as_str())
            && (val_lower.starts_with("http://")
                || val_lower.starts_with("https://")
                || val_lower.starts_with("//"))
        {
            suspicious = true;
            reasons.push("unsubscribe link carries an open-redirect parameter");
            break;
        }
    }

    let verdict = if suspicious {
        UnsubscribeVerdict::Suspicious
    } else if caution {
        UnsubscribeVerdict::Caution
    } else {
        UnsubscribeVerdict::Safe
    };
    UnsubscribeReport {
        target: target.to_owned(),
        verdict,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_aligned_https_unsubscribe() {
        let reports = check_header(
            "<https://mail.example.com/unsub?token=abc>",
            "news@example.com",
        );
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].verdict, UnsubscribeVerdict::Safe);
    }

    #[test]
    fn flags_http_ip_redirect_and_punycode() {
        let http_ip = check_header("<http://192.0.2.1/u>", "news@example.com");
        assert_eq!(http_ip[0].verdict, UnsubscribeVerdict::Suspicious);

        let redirect = check_header(
            "<https://example.com/unsub?redirect=https://evil.test/steal>",
            "news@example.com",
        );
        assert_eq!(redirect[0].verdict, UnsubscribeVerdict::Suspicious);

        let puny = check_header("<https://xn--exmple-cua.com/u>", "news@example.com");
        assert_eq!(puny[0].verdict, UnsubscribeVerdict::Suspicious);
    }

    #[test]
    fn marks_cross_domain_https_as_caution() {
        let reports = check_header("<https://esp.other.example/unsub>", "news@example.com");
        assert_eq!(reports[0].verdict, UnsubscribeVerdict::Caution);
    }
}
