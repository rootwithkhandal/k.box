//! Opt-in external integrations for k.box.
//!
//! Every network client in this crate enforces HTTPS, disables redirects, uses DNS-pinned
//! [`kbox_net::public_http::PublicResolver`], streams bounded response bodies via
//! [`kbox_net::public_http::read_bounded`], and wraps API tokens in [`zeroize::Zeroizing`].

pub mod addy;
pub mod bitwarden;
pub mod messaging;
pub mod notion;
pub mod openai;
pub mod registry;
pub mod reputation;
pub mod storage;
pub mod todoist;
pub mod webhooks;
