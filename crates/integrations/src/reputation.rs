//! Opt-in IOC reputation clients: VirusTotal (hash only), URLScan.io (URL), and AbuseIPDB (IP).
//!
//! Never uploads raw attachments and never fetches untrusted URLs directly from the host.
//! Refuses non-public IPs before querying AbuseIPDB.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use kbox_net::public_http::{PublicResolver, allowed_hop, is_public, read_bounded};
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use thiserror::Error;
use url::Url;
use zeroize::Zeroizing;

pub const VIRUSTOTAL_BASE: &str = "https://www.virustotal.com";
pub const URLSCAN_BASE: &str = "https://urlscan.io";
pub const ABUSEIPDB_BASE: &str = "https://api.abuseipdb.com";

const MAX_BODY_BYTES: usize = 512 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Error)]
pub enum ReputationError {
    #[error("API key is empty or contains invalid characters")]
    InvalidKey,
    #[error("invalid IOC value: {0}")]
    InvalidIoc(&'static str),
    #[error("refusing to query a non-public IP address")]
    NonPublicIp,
    #[error("service refused the API key")]
    Unauthorized,
    #[error("indicator not found")]
    NotFound,
    #[error("service rate limit reached")]
    RateLimited,
    #[error("service answered HTTP {0}")]
    Http(u16),
    #[error("service response was too large or unreadable")]
    BadResponse,
    #[error("could not reach reputation service")]
    Network,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashVerdict {
    pub sha256_or_hash: String,
    pub malicious: u64,
    pub suspicious: u64,
    pub harmless: u64,
    pub undetected: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlScanReceipt {
    pub uuid: String,
    pub result_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpVerdict {
    pub ip: String,
    pub abuse_confidence: u8,
    pub total_reports: u64,
    pub country_code: Option<String>,
}

pub fn validate_hash(raw: &str) -> Result<String, ReputationError> {
    let lower = raw.trim().to_ascii_lowercase();
    if matches!(lower.len(), 32 | 40 | 64) && lower.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(lower)
    } else {
        Err(ReputationError::InvalidIoc("expected MD5, SHA-1, or SHA-256 hex"))
    }
}

pub fn validate_public_ip(raw: &str) -> Result<IpAddr, ReputationError> {
    let ip: IpAddr = raw
        .trim()
        .parse()
        .map_err(|_| ReputationError::InvalidIoc("invalid IP address"))?;
    if !is_public(ip) {
        return Err(ReputationError::NonPublicIp);
    }
    Ok(ip)
}

pub fn validate_scan_url(raw: &str) -> Result<Url, ReputationError> {
    let url = Url::parse(raw.trim()).map_err(|_| ReputationError::InvalidIoc("invalid URL"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(ReputationError::InvalidIoc("only http/https URLs are supported"));
    }
    Ok(url)
}

fn build_client(ua: &'static str) -> Result<Client, ReputationError> {
    Client::builder()
        .dns_resolver(Arc::new(PublicResolver))
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .no_proxy()
        .timeout(TIMEOUT)
        .user_agent(ua)
        .build()
        .map_err(|_| ReputationError::Network)
}

fn normalize_key(key: String) -> Result<Zeroizing<String>, ReputationError> {
    let k = Zeroizing::new(key.trim().to_owned());
    if k.is_empty() || k.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ReputationError::InvalidKey);
    }
    Ok(k)
}

async fn finish_bounded(res: reqwest::Response) -> Result<Vec<u8>, ReputationError> {
    match res.status() {
        s if s.is_success() => read_bounded(res, MAX_BODY_BYTES)
            .await
            .ok_or(ReputationError::BadResponse),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(ReputationError::Unauthorized),
        StatusCode::NOT_FOUND => Err(ReputationError::NotFound),
        StatusCode::TOO_MANY_REQUESTS => Err(ReputationError::RateLimited),
        other => Err(ReputationError::Http(other.as_u16())),
    }
}

pub fn parse_virustotal_hash(hash: &str, bytes: &[u8]) -> Result<HashVerdict, ReputationError> {
    #[derive(Deserialize)]
    struct Root {
        data: Data,
    }
    #[derive(Deserialize)]
    struct Data {
        attributes: Attrs,
    }
    #[derive(Deserialize)]
    struct Attrs {
        last_analysis_stats: Stats,
    }
    #[derive(Deserialize)]
    struct Stats {
        #[serde(default)]
        malicious: u64,
        #[serde(default)]
        suspicious: u64,
        #[serde(default)]
        harmless: u64,
        #[serde(default)]
        undetected: u64,
    }
    let root: Root = serde_json::from_slice(bytes).map_err(|_| ReputationError::BadResponse)?;
    let s = root.data.attributes.last_analysis_stats;
    Ok(HashVerdict {
        sha256_or_hash: hash.to_owned(),
        malicious: s.malicious,
        suspicious: s.suspicious,
        harmless: s.harmless,
        undetected: s.undetected,
    })
}

pub fn parse_urlscan_receipt(bytes: &[u8]) -> Result<UrlScanReceipt, ReputationError> {
    #[derive(Deserialize)]
    struct Raw {
        uuid: String,
        result: String,
    }
    let raw: Raw = serde_json::from_slice(bytes).map_err(|_| ReputationError::BadResponse)?;
    Ok(UrlScanReceipt {
        uuid: raw.uuid,
        result_url: raw.result,
    })
}

pub fn parse_abuseipdb_ip(ip: &str, bytes: &[u8]) -> Result<IpVerdict, ReputationError> {
    #[derive(Deserialize)]
    struct Root {
        data: Data,
    }
    #[derive(Deserialize)]
    struct Data {
        #[serde(rename = "abuseConfidenceScore")]
        score: u8,
        #[serde(rename = "totalReports", default)]
        total_reports: u64,
        #[serde(rename = "countryCode", default)]
        country_code: Option<String>,
    }
    let root: Root = serde_json::from_slice(bytes).map_err(|_| ReputationError::BadResponse)?;
    Ok(IpVerdict {
        ip: ip.to_owned(),
        abuse_confidence: root.data.score,
        total_reports: root.data.total_reports,
        country_code: root.data.country_code,
    })
}

/// VirusTotal hash-only reputation client (never uploads files).
pub struct VirusTotalClient {
    key: Zeroizing<String>,
    http: Client,
}

impl std::fmt::Debug for VirusTotalClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VirusTotalClient")
            .field("key", &"<redacted>")
            .finish()
    }
}

impl VirusTotalClient {
    pub fn new(api_key: impl Into<String>) -> Result<Self, ReputationError> {
        Ok(Self {
            key: normalize_key(api_key.into())?,
            http: build_client("kbox-integrations/virustotal")?,
        })
    }

    pub async fn check_hash(&self, hash: &str) -> Result<HashVerdict, ReputationError> {
        let hash = validate_hash(hash)?;
        let url = Url::parse(&format!("{VIRUSTOTAL_BASE}/api/v3/files/{hash}"))
            .map_err(|_| ReputationError::Network)?;
        if !allowed_hop(&url) {
            return Err(ReputationError::Network);
        }
        let res = self
            .http
            .get(url)
            .header("x-apikey", self.key.as_str())
            .header(ACCEPT, "application/json")
            .send()
            .await
            .map_err(|_| ReputationError::Network)?;
        let bytes = finish_bounded(res).await?;
        parse_virustotal_hash(&hash, &bytes)
    }
}

/// URLScan.io submission client (defaults to `private` visibility to limit metadata exposure).
pub struct UrlScanClient {
    key: Zeroizing<String>,
    http: Client,
}

impl std::fmt::Debug for UrlScanClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UrlScanClient")
            .field("key", &"<redacted>")
            .finish()
    }
}

impl UrlScanClient {
    pub fn new(api_key: impl Into<String>) -> Result<Self, ReputationError> {
        Ok(Self {
            key: normalize_key(api_key.into())?,
            http: build_client("kbox-integrations/urlscan")?,
        })
    }

    pub async fn submit_url(
        &self,
        target: &str,
        visibility: &str,
    ) -> Result<UrlScanReceipt, ReputationError> {
        let target = validate_scan_url(target)?;
        let vis = match visibility {
            "public" | "unlisted" | "private" => visibility,
            _ => "private",
        };
        let url = Url::parse(&format!("{URLSCAN_BASE}/api/v1/scan/"))
            .map_err(|_| ReputationError::Network)?;
        if !allowed_hop(&url) {
            return Err(ReputationError::Network);
        }
        let payload = serde_json::to_vec(&serde_json::json!({
            "url": target.as_str(),
            "visibility": vis,
        }))
        .map_err(|_| ReputationError::BadResponse)?;
        let res = self
            .http
            .post(url)
            .header("API-Key", self.key.as_str())
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .body(payload)
            .send()
            .await
            .map_err(|_| ReputationError::Network)?;
        let bytes = finish_bounded(res).await?;
        parse_urlscan_receipt(&bytes)
    }
}

/// AbuseIPDB client for public relay IPs from `Received:` headers.
pub struct AbuseIpDbClient {
    key: Zeroizing<String>,
    http: Client,
}

impl std::fmt::Debug for AbuseIpDbClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AbuseIpDbClient")
            .field("key", &"<redacted>")
            .finish()
    }
}

impl AbuseIpDbClient {
    pub fn new(api_key: impl Into<String>) -> Result<Self, ReputationError> {
        Ok(Self {
            key: normalize_key(api_key.into())?,
            http: build_client("kbox-integrations/abuseipdb")?,
        })
    }

    pub async fn check_ip(&self, ip: &str) -> Result<IpVerdict, ReputationError> {
        let ip = validate_public_ip(ip)?;
        let mut url = Url::parse(&format!("{ABUSEIPDB_BASE}/api/v2/check"))
            .map_err(|_| ReputationError::Network)?;
        url.query_pairs_mut()
            .append_pair("ipAddress", &ip.to_string())
            .append_pair("maxAgeInDays", "90");
        if !allowed_hop(&url) {
            return Err(ReputationError::Network);
        }
        let res = self
            .http
            .get(url)
            .header("Key", self.key.as_str())
            .header(ACCEPT, "application/json")
            .send()
            .await
            .map_err(|_| ReputationError::Network)?;
        let bytes = finish_bounded(res).await?;
        parse_abuseipdb_ip(&ip.to_string(), &bytes)
    }
}
