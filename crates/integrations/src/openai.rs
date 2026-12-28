//! Opt-in OpenAI / GPT HTTPS client for user-triggered summaries or security triage.
//!
//! Strictly opt-in: never runs automatically on incoming mail, never logs prompts or keys,
//! wraps API keys in [`zeroize::Zeroizing`], and enforces bounded responses over DNS-pinned HTTPS.

use std::sync::Arc;
use std::time::Duration;

use kbox_net::public_http::{PublicResolver, allowed_hop, read_bounded};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use thiserror::Error;
use url::Url;
use zeroize::Zeroizing;

pub const DEFAULT_BASE_URL: &str = "https://api.openai.com";
const MAX_PROMPT_CHARS: usize = 24_000;
const MAX_RESPONSE_BYTES: usize = 512 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Error)]
pub enum OpenAiError {
    #[error("OpenAI base URL must be a public https:// origin without credentials")]
    InvalidBaseUrl,
    #[error("OpenAI API key is empty or contains invalid characters")]
    InvalidKey,
    #[error("invalid model or prompt")]
    InvalidInput(&'static str),
    #[error("OpenAI refused the API key")]
    Unauthorized,
    #[error("OpenAI rate limit reached")]
    RateLimited,
    #[error("OpenAI answered HTTP {0}")]
    Http(u16),
    #[error("OpenAI response was too large or unreadable")]
    BadResponse,
    #[error("could not reach OpenAI")]
    Network,
}

pub fn validate_base_url(raw: &str) -> Result<Url, OpenAiError> {
    let url = Url::parse(raw.trim()).map_err(|_| OpenAiError::InvalidBaseUrl)?;
    if url.scheme() != "https" || !allowed_hop(&url) || url.query().is_some() || url.fragment().is_some() {
        return Err(OpenAiError::InvalidBaseUrl);
    }
    Ok(url)
}

pub fn build_chat_payload(model: &str, system: &str, user_text: &str) -> Result<Value, OpenAiError> {
    let model = model.trim();
    if model.is_empty()
        || model.len() > 80
        || !model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
    {
        return Err(OpenAiError::InvalidInput("invalid model name"));
    }
    let user_text: String = user_text.chars().take(MAX_PROMPT_CHARS).collect();
    if user_text.trim().is_empty() {
        return Err(OpenAiError::InvalidInput("prompt is empty"));
    }
    Ok(json!({
        "model": model,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user_text },
        ],
    }))
}

pub fn parse_chat_reply(bytes: &[u8]) -> Result<String, OpenAiError> {
    #[derive(Deserialize)]
    struct Root {
        choices: Vec<Choice>,
    }
    #[derive(Deserialize)]
    struct Choice {
        message: Msg,
    }
    #[derive(Deserialize)]
    struct Msg {
        content: Option<String>,
    }
    let root: Root = serde_json::from_slice(bytes).map_err(|_| OpenAiError::BadResponse)?;
    root.choices
        .into_iter()
        .next()
        .and_then(|c| c.message.content)
        .ok_or(OpenAiError::BadResponse)
}

pub struct OpenAiClient {
    base: Url,
    key: Zeroizing<String>,
    http: Client,
}

impl std::fmt::Debug for OpenAiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenAiClient")
            .field("base", &self.base.as_str())
            .field("key", &"<redacted>")
            .finish()
    }
}

impl OpenAiClient {
    pub fn new(base_url: &str, api_key: impl Into<String>) -> Result<Self, OpenAiError> {
        let base = validate_base_url(base_url)?;
        let key = Zeroizing::new(api_key.into().trim().to_owned());
        if key.is_empty() || key.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(OpenAiError::InvalidKey);
        }
        let http = Client::builder()
            .dns_resolver(Arc::new(PublicResolver))
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .no_proxy()
            .timeout(TIMEOUT)
            .user_agent("kbox-integrations/openai")
            .build()
            .map_err(|_| OpenAiError::Network)?;
        Ok(Self { base, key, http })
    }

    pub async fn complete(
        &self,
        model: &str,
        system: &str,
        user_text: &str,
    ) -> Result<String, OpenAiError> {
        let payload = serde_json::to_vec(&build_chat_payload(model, system, user_text)?)
            .map_err(|_| OpenAiError::BadResponse)?;
        let url = self
            .base
            .join("/v1/chat/completions")
            .map_err(|_| OpenAiError::InvalidBaseUrl)?;
        if !allowed_hop(&url) {
            return Err(OpenAiError::InvalidBaseUrl);
        }
        let res = self
            .http
            .post(url)
            .header(AUTHORIZATION, format!("Bearer {}", self.key.as_str()))
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .body(payload)
            .send()
            .await
            .map_err(|_| OpenAiError::Network)?;
        match res.status() {
            s if s.is_success() => {
                let bytes = read_bounded(res, MAX_RESPONSE_BYTES)
                    .await
                    .ok_or(OpenAiError::BadResponse)?;
                parse_chat_reply(&bytes)
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(OpenAiError::Unauthorized),
            StatusCode::TOO_MANY_REQUESTS => Err(OpenAiError::RateLimited),
            other => Err(OpenAiError::Http(other.as_u16())),
        }
    }
}
