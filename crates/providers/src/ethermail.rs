//! EtherMail (`ethermail.io`), over standard IMAP and SMTP with TLS.
//!
//! Sources (checked 2026-12-28):
//! - IMAP and SMTP host: `mail.ethermail.io` (https://ethermail.io/)
//! - Password setup: users must disable default encryption in EtherMail
//!   (Settings -> Email Preferences -> Email Encryption) to set a personal IMAP/SMTP password.

use kbox_core::contract::model::{CredentialRef, ProfileId, Security};

use crate::{FOLDERS, Help, Login, NO_LIMITS, Profile, Server};

pub const ETHERMAIL: Profile = Profile {
    key: "ethermail",
    id: ProfileId::Generic,
    name: "EtherMail",
    domains: &["ethermail.io"],
    mx_suffixes: &[],
    mail: Some(Server {
        host: "mail.ethermail.io",
        port: 993,
        security: Security::Tls,
    }),
    submit: Some(Server {
        host: "mail.ethermail.io",
        port: 465,
        security: Security::Tls,
    }),
    login: Login::Address,
    smtp_saves_sent: true,
    send_limit_mb: None,
    credentials: &[CredentialRef::Password],
    semantics: FOLDERS,
    imap_limits: NO_LIMITS,
    calendar: None,
    authserv_id: None,
    help: Help {
        app_password: Some("https://ethermail.io"),
        settings: Some("https://ethermail.io"),
        plans: None,
    },
};
