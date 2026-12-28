use kbox_intel::analyze_raw;
use kbox_intel::archive::{ArchiveEntry, ArchiveError, store_attachment};
use kbox_intel::triage::{Category, Priority, VipRule, classify};

fn mail(from: &str, subject: &str, body: &str) -> Vec<u8> {
    format!(
        "From: {from}\r\nSubject: {subject}\r\nMessage-ID: <id@example.com>\r\nDate: Mon, 28 Dec 2026 10:00:00 +0000\r\n\r\n{body}\r\n"
    )
    .into_bytes()
}

#[test]
fn classifies_categories_and_vip_priority() {
    let vip = [VipRule {
        pattern: "@important.example".into(),
        label: "Boss".into(),
    }];

    let fin = analyze_raw(&mail("billing@vendor.example", "Invoice #42", "Payment due"), None);
    let r = classify(&fin, &vip);
    assert_eq!(r.category, Category::Finance);
    assert_eq!(r.priority, Priority::Normal);

    let res = analyze_raw(&mail("lead@important.example", "New arXiv paper", "Check dataset"), None);
    let r = classify(&res, &vip);
    assert_eq!(r.category, Category::Research);
    assert_eq!(r.priority, Priority::Vip);
    assert_eq!(r.matched_vip.as_deref(), Some("Boss"));

    let sec = analyze_raw(&mail("a@example.com", "Security Alert", "CVE-2026-0001 advisory"), None);
    let r = classify(&sec, &vip);
    assert_eq!(r.category, Category::Security);
    assert_eq!(r.priority, Priority::Elevated);
}

#[test]
fn archive_deduplicates_by_sha256_and_records_provenance() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("archive");
    std::fs::create_dir(&dir).unwrap();

    let first = store_attachment(&dir, "../CON.pdf", b"%PDF-1.4", "<m1@ex>", "a@ex").unwrap();
    let second = store_attachment(&dir, "copy.pdf", b"%PDF-1.4", "<m2@ex>", "b@ex").unwrap();
    assert!(!first.deduplicated);
    assert!(second.deduplicated);
    assert_eq!(first.entry.sha256, second.entry.sha256);
    assert_eq!(first.path, second.path);

    let lines: Vec<ArchiveEntry> = std::fs::read_to_string(dir.join("index.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].message_id, "<m1@ex>");
    assert_eq!(lines[1].message_id, "<m2@ex>");

    let err = store_attachment(&tmp.path().join("missing"), "a.bin", b"x", "", "").unwrap_err();
    assert!(matches!(err, ArchiveError::InvalidArchiveDir));
}
