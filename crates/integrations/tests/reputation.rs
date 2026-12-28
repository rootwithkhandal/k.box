use kbox_integrations::reputation::{
    AbuseIpDbClient, ReputationError, UrlScanClient, VirusTotalClient, parse_abuseipdb_ip,
    parse_urlscan_receipt, parse_virustotal_hash, validate_hash, validate_public_ip,
    validate_scan_url,
};

#[test]
fn validates_hashes_urls_and_refuses_non_public_ips() {
    let sha256 = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    assert_eq!(validate_hash(&sha256.to_ascii_uppercase()).unwrap(), sha256);
    assert!(matches!(validate_hash("not-a-hash"), Err(ReputationError::InvalidIoc(_))));

    assert!(validate_scan_url("https://example.com/login").is_ok());
    assert!(matches!(
        validate_scan_url("file:///etc/passwd"),
        Err(ReputationError::InvalidIoc(_))
    ));

    assert!(validate_public_ip("8.8.8.8").is_ok());
    for private in ["127.0.0.1", "10.0.0.1", "192.168.1.5", "169.254.169.254", "::1"] {
        assert!(
            matches!(validate_public_ip(private), Err(ReputationError::NonPublicIp)),
            "should block {private}"
        );
    }
}

#[test]
fn parses_all_three_verdicts_and_redacts_api_keys() {
    let vt = br#"{"data":{"attributes":{"last_analysis_stats":{"malicious":4,"suspicious":1,"harmless":10,"undetected":50}}}}"#;
    let verdict = parse_virustotal_hash("abc", vt).unwrap();
    assert_eq!((verdict.malicious, verdict.suspicious, verdict.harmless, verdict.undetected), (4, 1, 10, 50));

    let us = br#"{"uuid":"u-1","result":"https://urlscan.io/result/u-1/"}"#;
    let receipt = parse_urlscan_receipt(us).unwrap();
    assert_eq!(receipt.uuid, "u-1");

    let ab = br#"{"data":{"abuseConfidenceScore":87,"totalReports":42,"countryCode":"NL"}}"#;
    let ip = parse_abuseipdb_ip("93.184.216.34", ab).unwrap();
    assert_eq!((ip.abuse_confidence, ip.total_reports), (87, 42));
    assert_eq!(ip.country_code.as_deref(), Some("NL"));

    let key = "secret_api_key_999";
    assert!(!format!("{:?}", VirusTotalClient::new(key).unwrap()).contains(key));
    assert!(!format!("{:?}", UrlScanClient::new(key).unwrap()).contains(key));
    assert!(!format!("{:?}", AbuseIpDbClient::new(key).unwrap()).contains(key));
}
