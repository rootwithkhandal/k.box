//! Opt-in `ntfy` push alerts and `n8n` event webhooks (metadata-minimal, DNS-pinned HTTPS).

use std::sync::Arc;
use std::time::Duration;

use kbox_net::public_http::{PublicResolver, allowed_hop, read_bounded};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, StatusCode};
use serde::Serialize;
use thiserror::Error;
use url::Url;
use zeroize::Zeroizing;

const MAX_PAYLOAD_BYTES: usize = 32 * 1024;
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Error)]
pub enum WebhookError {
    #[error("webhook URL must be a public https:// URL without credentials")]
    InvalidUrl,
    #[error("invalid topic or token")]
    InvalidInput,
    #[error("payload exceeds {MAX_PAYLOAD_BYTES} bytes")]
    PayloadTooLarge,
    #[error("webhook endpoint refused credentials")]
    Unauthorized,
    #[error("webhook rate limit reached")]
    RateLimited,
    #[error("webhook answered HTTP {0}")]
    Http(u16),
    #[error("could not reach webhook endpoint")]
    Network,
}

/// Metadata-minimal alert payload for `ntfy` or `n8n` (no full mail body or attachments).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlertEvent {
    pub event: String,
    pub account_label: String,
    pub sender_domain: String,
    pub risk_level: String,
    pub flags: Vec<String>,
}

pub fn validate_webhook_url(raw: &str) -> Result<Url, WebhookError> {
    let url = Url::parse(raw.trim()).map_err(|_| WebhookError::InvalidUrl)?;
    if url.scheme() != "https" || !allowed_hop(&url) || url.fragment().is_some() {
        return Err(WebhookError::InvalidUrl);
    }
    Ok(url)
}

pub fn validate_ntfy_topic(topic: &str) -> Result<&str, WebhookError> {
    let t = topic.trim();
    if t.is_empty()
        || t.len() > 64
        || !t
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(WebhookError::InvalidInput);
    }
    Ok(t)
}

fn clean_header_value(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Builds an `ntfy` URL (`https://<host>/<topic>`) without exposing path traversal.
pub fn build_ntfy_url(base_url: &str, topic: &str) -> Result<Url, WebhookError> {
    let base = validate_webhook_url(base_url)?;
    let topic = validate_ntfy_topic(topic)?;
    let url = base
        .join(&format!("/{topic}"))
        .map_err(|_| WebhookError::InvalidUrl)?;
    if !allowed_hop(&url) {
        return Err(WebhookError::InvalidUrl);
    }
    Ok(url)
}

pub struct WebhookClient {
    token: Option<Zeroizing<String>>,
    http: Client,
}

impl std::fmt::Debug for WebhookClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebhookClient")
            .field("token", &self.token.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

impl WebhookClient {
    pub fn new(token: Option<String>) -> Result<Self, WebhookError> {
        let token = match token {
            Some(t) => {
                let z = Zeroizing::new(t.trim().to_owned());
                if z.is_empty() || z.chars().any(|c| c.is_control() || c.is_whitespace()) {
                    return Err(WebhookError::InvalidInput);
                }
                Some(z)
            }
            None => None,
        };
        let http = Client::builder()
            .dns_resolver(Arc::new(PublicResolver))
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .no_proxy()
            .timeout(TIMEOUT)
            .user_agent("kbox-integrations/webhooks")
            .build()
            .map_err(|_| WebhookError::Network)?;
        Ok(Self { token, http })
    }

    async fn post_bytes(
        &self,
        url: Url,
        content_type: &'static str,
        title: Option<&str>,
        body: Vec<u8>,
    ) -> Result<(), WebhookError> {
        if body.len() > MAX_PAYLOAD_BYTES {
            return Err(WebhookError::PayloadTooLarge);
        }
        let mut req = self
            .http
            .post(url)
            .header(CONTENT_TYPE, content_type)
            .body(body);
        if let Some(tok) = &self.token {
            req = req.header(AUTHORIZATION, format!("Bearer {}", tok.as_str()));
        }
        if let Some(t) = title {
            let safe = clean_header_value(t, 120);
            if !safe.is_empty() {
                req = req.header("Title", safe);
            }
        }
        let res = req.send().await.map_err(|_| WebhookError::Network)?;
        match res.status() {
            s if s.is_success() => {
                let _ = read_bounded(res, MAX_RESPONSE_BYTES).await;
                Ok(())
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(WebhookError::Unauthorized),
            StatusCode::TOO_MANY_REQUESTS => Err(WebhookError::RateLimited),
            other => Err(WebhookError::Http(other.as_u16())),
        }
    }

    /// Sends a minimal `ntfy` push notification.
    pub async fn send_ntfy(
        &self,
        base_url: &str,
        topic: &str,
        title: &str,
        message: &str,
    ) -> Result<(), WebhookError> {
        let url = build_ntfy_url(base_url, topic)?;
        let safe_msg = clean_header_value(message, 500);
        self.post_bytes(url, "text/plain; charset=utf-8", Some(title), safe_msg.into_bytes())
            .await
    }

    /// Sends a metadata-minimal JSON alert event to an `n8n` webhook endpoint.
    pub async fn send_n8n(&self, webhook_url: &str, event: &AlertEvent) -> Result<(), WebhookError> {
        let url = validate_webhook_url(webhook_url)?;
        let body = serde_json::to_vec(event).map_err(|_| WebhookError::InvalidInput)?;
        self.post_bytes(url, "application/json", None, body).await
    }
}
