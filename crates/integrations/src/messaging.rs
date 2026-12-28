//! Opt-in messaging and log alert clients: Discord webhook, Slack log webhook, and Telegram Bot API.
//!
//! All payloads are metadata-minimal by default and capped in size. Secrets/tokens are wrapped
//! in [`zeroize::Zeroizing`] and redacted in `Debug`.

use std::sync::Arc;
use std::time::Duration;

use kbox_net::public_http::{PublicResolver, allowed_hop, read_bounded};
use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, StatusCode};
use serde_json::json;
use thiserror::Error;
use url::Url;
use zeroize::Zeroizing;

pub const TELEGRAM_BASE_URL: &str = "https://api.telegram.org";
const MAX_MESSAGE_CHARS: usize = 1_800;
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Error)]
pub enum MessagingError {
    #[error("endpoint URL must be a valid public https:// URL for this provider")]
    InvalidUrl,
    #[error("token or chat ID is empty or contains invalid characters")]
    InvalidInput(&'static str),
    #[error("provider refused credentials")]
    Unauthorized,
    #[error("provider rate limit reached")]
    RateLimited,
    #[error("provider answered HTTP {0}")]
    Http(u16),
    #[error("could not reach messaging provider")]
    Network,
}

fn clamp_text(raw: &str) -> String {
    raw.chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(MAX_MESSAGE_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub fn validate_discord_webhook(raw: &str) -> Result<Url, MessagingError> {
    let url = Url::parse(raw.trim()).map_err(|_| MessagingError::InvalidUrl)?;
    if url.scheme() != "https" || !allowed_hop(&url) {
        return Err(MessagingError::InvalidUrl);
    }
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    if !matches!(host.as_str(), "discord.com" | "discordapp.com" | "ptb.discord.com" | "canary.discord.com")
        || !url.path().starts_with("/api/webhooks/")
    {
        return Err(MessagingError::InvalidUrl);
    }
    Ok(url)
}

pub fn validate_slack_webhook(raw: &str) -> Result<Url, MessagingError> {
    let url = Url::parse(raw.trim()).map_err(|_| MessagingError::InvalidUrl)?;
    if url.scheme() != "https" || !allowed_hop(&url) {
        return Err(MessagingError::InvalidUrl);
    }
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    if host != "hooks.slack.com" || !url.path().starts_with("/services/") {
        return Err(MessagingError::InvalidUrl);
    }
    Ok(url)
}

pub fn validate_telegram_token(raw: &str) -> Result<Zeroizing<String>, MessagingError> {
    let token = Zeroizing::new(raw.trim().to_owned());
    let Some((id, secret)) = token.split_once(':') else {
        return Err(MessagingError::InvalidInput("expected <digits>:<token>"));
    };
    if id.is_empty()
        || !id.bytes().all(|b| b.is_ascii_digit())
        || secret.len() < 16
        || !secret
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(MessagingError::InvalidInput("invalid bot token format"));
    }
    Ok(token)
}

pub fn validate_telegram_chat_id(raw: &str) -> Result<&str, MessagingError> {
    let id = raw.trim();
    let rest = id.strip_prefix('-').unwrap_or(id);
    if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(id);
    }
    if let Some(handle) = id.strip_prefix('@')
        && handle.len() >= 3
        && handle.len() <= 32
        && handle.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Ok(id);
    }
    Err(MessagingError::InvalidInput("invalid chat_id"))
}

fn build_client(ua: &'static str) -> Result<Client, MessagingError> {
    Client::builder()
        .dns_resolver(Arc::new(PublicResolver))
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .no_proxy()
        .timeout(TIMEOUT)
        .user_agent(ua)
        .build()
        .map_err(|_| MessagingError::Network)
}

async fn finish(res: reqwest::Response) -> Result<(), MessagingError> {
    match res.status() {
        s if s.is_success() => {
            let _ = read_bounded(res, MAX_RESPONSE_BYTES).await;
            Ok(())
        }
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(MessagingError::Unauthorized),
        StatusCode::TOO_MANY_REQUESTS => Err(MessagingError::RateLimited),
        other => Err(MessagingError::Http(other.as_u16())),
    }
}

/// Sends a plain-text alert to a validated Discord webhook (disables mentions by default).
pub async fn send_discord(webhook_url: &str, content: &str) -> Result<(), MessagingError> {
    let url = validate_discord_webhook(webhook_url)?;
    let msg = clamp_text(content);
    if msg.is_empty() {
        return Err(MessagingError::InvalidInput("message is empty"));
    }
    let body = serde_json::to_vec(&json!({
        "content": msg,
        "allowed_mentions": { "parse": [] },
    }))
    .map_err(|_| MessagingError::InvalidInput("serialization failed"))?;
    let res = build_client("kbox-integrations/discord")?
        .post(url)
        .header(CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .await
        .map_err(|_| MessagingError::Network)?;
    finish(res).await
}

/// Sends a structured log line to a validated Slack incoming webhook.
pub async fn send_slack_log(webhook_url: &str, text: &str) -> Result<(), MessagingError> {
    let url = validate_slack_webhook(webhook_url)?;
    let msg = clamp_text(text);
    if msg.is_empty() {
        return Err(MessagingError::InvalidInput("log text is empty"));
    }
    let body = serde_json::to_vec(&json!({ "text": msg }))
        .map_err(|_| MessagingError::InvalidInput("serialization failed"))?;
    let res = build_client("kbox-integrations/slack")?
        .post(url)
        .header(CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .await
        .map_err(|_| MessagingError::Network)?;
    finish(res).await
}

/// Telegram Bot API client (redacts bot token in `Debug`).
pub struct TelegramClient {
    token: Zeroizing<String>,
    http: Client,
}

impl std::fmt::Debug for TelegramClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TelegramClient")
            .field("token", &"<redacted>")
            .finish()
    }
}

impl TelegramClient {
    pub fn new(bot_token: impl Into<String>) -> Result<Self, MessagingError> {
        Ok(Self {
            token: validate_telegram_token(&bot_token.into())?,
            http: build_client("kbox-integrations/telegram")?,
        })
    }

    pub async fn send_message(&self, chat_id: &str, text: &str) -> Result<(), MessagingError> {
        let chat_id = validate_telegram_chat_id(chat_id)?;
        let msg = clamp_text(text);
        if msg.is_empty() {
            return Err(MessagingError::InvalidInput("message is empty"));
        }
        let url = Url::parse(&format!(
            "{TELEGRAM_BASE_URL}/bot{}/sendMessage",
            self.token.as_str()
        ))
        .map_err(|_| MessagingError::InvalidUrl)?;
        if !allowed_hop(&url) {
            return Err(MessagingError::InvalidUrl);
        }
        let body = serde_json::to_vec(&json!({
            "chat_id": chat_id,
            "text": msg,
            "disable_web_page_preview": true,
        }))
        .map_err(|_| MessagingError::InvalidInput("serialization failed"))?;
        let res = self
            .http
            .post(url)
            .header(CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|_| MessagingError::Network)?;
        finish(res).await
    }
}
