use kbox_intel::{analyze_raw, defang_domain, defang_ip, defang_url, export_report, ExportError};

const PHISH_MAIL: &[u8] = concat!(
    "Authentication-Results: mx.example.net; spf=fail smtp.mailfrom=evil.example; dkim=fail; dmarc=fail\r\n",
    "Received: from mail.evil.example ([203.0.113.42]) by mx.example.net with ESMTPS; Mon, 28 Dec 2026 10:00:00 +0000\r\n",
    "From: \"support@bank.example\" <alert@xn--bcher-kva.example>\r\n",
    "Reply-To: help@other-domain.example\r\n",
    "Subject: CON\r\n",
    "Message-ID: <phish-1@evil.example>\r\n",
    "Date: Mon, 28 Dec 2026 10:00:00 +0000\r\n",
    "MIME-Version: 1.0\r\n",
    "Content-Type: multipart/mixed; boundary=\"bnd\"\r\n",
    "\r\n",
    "--bnd\r\n",
    "Content-Type: text/plain; charset=\"utf-8\"\r\n",
    "\r\n",
    "Verify at https://198.51.100.7/login and http://login.evil.example/reset.\r\n",
    "Known bad sha256: e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\r\n",
    "~~~~\r\n",
    "<script>alert(1)</script>\r\n",
    "--bnd\r\n",
    "Content-Type: application/octet-stream; name=\"invoice.lnk\"\r\n",
    "Content-Disposition: attachment; filename=\"invoice.lnk\"\r\n",
    "Content-Transfer-Encoding: base64\r\n",
    "\r\n",
    "aGVsbG8=\r\n",
    "--bnd--\r\n",
)
.as_bytes();

#[test]
fn defanging_covers_urls_domains_and_ips() {
    assert_eq!(
        defang_url("https://evil.example.com/a.b?x=1"),
        "hxxps://evil[.]example[.]com/a.b?x=1"
    );
    assert_eq!(
        defang_url("HTTP://198.51.100.7:8080/login"),
        "hxxp://198[.]51[.]100[.]7:8080/login"
    );
    assert_eq!(defang_domain("evil.example"), "evil[.]example");
    assert_eq!(defang_ip("203.0.113.42"), "203[.]0[.]113[.]42");
    assert_eq!(defang_ip("2001:db8::1"), "2001[:]db8[:][:]1");
}

#[test]
fn analyzes_iocs_phishing_signals_and_attachment_hash() {
    let report = analyze_raw(PHISH_MAIL, Some("mx.example.net"));
    assert!(report.iocs.urls.contains(&"https://198.51.100.7/login".to_owned()));
    assert!(report.iocs.urls.contains(&"http://login.evil.example/reset".to_owned()));
    assert!(report.iocs.domains.contains(&"login.evil.example".to_owned()));
    assert!(report.iocs.ips.contains(&"203.0.113.42".to_owned()));
    assert!(report.iocs.ips.contains(&"198.51.100.7".to_owned()));
    assert!(
        report
            .iocs
            .hashes
            .contains(&"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".to_owned())
    );
    // SHA-256 of decoded "hello" attachment bytes.
    assert!(
        report
            .iocs
            .hashes
            .contains(&"2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824".to_owned())
    );

    let codes: Vec<&str> = report.findings.iter().map(|f| f.code).collect();
    for expected in [
        "auth_failure",
        "reply_to_mismatch",
        "display_name_spoof",
        "from_idn_homograph",
        "ip_literal_url",
        "risky_attachment",
    ] {
        assert!(codes.contains(&expected), "missing {expected} in {codes:?}");
    }
    assert_eq!(report.attachments.len(), 1);
    assert!(report.attachments[0].risky_extension);
}

#[test]
fn markdown_defangs_iocs_and_prevents_fence_breakout() {
    let report = analyze_raw(PHISH_MAIL, Some("mx.example.net"));
    let md = report.to_obsidian_markdown();
    assert!(md.contains("hxxps://198[.]51[.]100[.]7/login"));
    assert!(md.contains("hxxp://login[.]evil[.]example/reset"));
    assert!(md.contains("203[.]0[.]113[.]42"));
    assert!(md.contains("tags:\n  - kbox\n  - email-intel"));
    // Body contains "~~~~", so outer fence must be at least 5 tildes.
    assert!(md.contains("~~~~~text\n"), "{md}");
    assert!(md.ends_with("\n~~~~~\n"), "{md}");
}

#[test]
fn exports_safely_without_traversal_reserved_names_or_overwrite() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path().join("vault");
    std::fs::create_dir(&vault).unwrap();

    let report = analyze_raw(PHISH_MAIL, Some("mx.example.net"));
    // Subject is "CON" (Windows reserved) and subfolder tries traversal.
    let first = export_report(&vault, "../../outside/intel", &report).unwrap();
    let second = export_report(&vault, "../../outside/intel", &report).unwrap();

    assert!(first.starts_with(std::fs::canonicalize(&vault).unwrap()));
    assert!(second.starts_with(std::fs::canonicalize(&vault).unwrap()));
    assert_ne!(first, second);
    assert!(first.file_name().unwrap().to_string_lossy() == "email-note.md");
    assert!(second.file_name().unwrap().to_string_lossy() == "email-note-2.md");

    let err = export_report(&tmp.path().join("missing"), "intel", &report).unwrap_err();
    assert!(matches!(err, ExportError::InvalidVault));
}
