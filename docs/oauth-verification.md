# Google and Microsoft OAuth verification

> **Fork notice:** The Google project, Microsoft Entra app ID, and publisher details below document the original upstream `daedlock/hyperbox` apps (published individually by Hossam Saraya as of 2026-12-02). A k.box release must register its own OAuth apps, domain verification, privacy policy, and terms.

## Google OAuth

To build your own desktop OAuth client, create an **External** OAuth consent screen with the **Gmail API** and **Google Calendar API** enabled, verify your domain in Search Console, and save credentials locally in `~/.kbox/google.env` (mode `600`). Copy them to the booking Worker with `services/booking/deploy.sh secrets`.

### Required scopes

Keep console scopes identical to `crates/auth/src/config.rs` and `crates/app/src/service/gmail.rs`.

| Scope | Class | Purpose |
| --- | --- | --- |
| `https://mail.google.com/` | Restricted | Full mail access over IMAP/SMTP (XOAUTH2) and Gmail API. Narrower scopes cannot use IMAP or delete permanently. |
| `calendar.readonly` | Sensitive | Show calendars and events, and check free/busy times for booking. |
| `calendar.events` | Sensitive | Create, edit, delete, and answer calendar events (requested on first write). |
| `openid`, `userinfo.email` | Non-sensitive | Confirm which Google account signed in. |

### CASA security assessment

Google requires an annual CASA assessment when restricted data passes through a server:

- Mail data (restricted scope) stays strictly between Google and the user's computer; tokens live in the system keyring.
- The booking Worker only receives the separate **calendar** refresh token ([ADR 0011](adr/0011-calendar-sources-and-sync.md)), never the mail grant.
- Optional analytics ([ADR 0026](adr/0026-usage-analytics.md)) send allow-listed metadata only, never mail content, addresses, or tokens.

While a Google app is unverified, users see an "unverified app" warning and Google caps OAuth sign-ins at **100 users**. After that, users can connect with a Gmail app password or their own Google Desktop OAuth client.

### Demo video checklist (for Google review)

Record at 1080p in English using a test account with sample mail:

1. Add account → Google. Show the browser URL (`client_id=`), app name, and every requested scope.
2. Mail (`mail.google.com`): read inbox, reply, send, archive, move to Trash, and delete permanently.
3. Calendar (`calendar.readonly`): enable calendar and show week view.
4. Calendar (`calendar.events`): create, edit, and answer an event.
5. Identity (`openid`, `userinfo.email`): show the confirmed address in the account row.
6. Remove the account in **Settings → Accounts**, then show your privacy policy URL.

Submit a 120 × 120 app logo (from `crates/desktop/data/icons/hicolor/128x128/apps/box.k.KBox.png`), switch the app to **In production**, and submit scope justifications, the unlisted YouTube link, and the CASA note in Verification centre.

*Historical upstream values (do not reuse):* Google project `kbox-email` (old `hushbox-514416`), upstream privacy/terms on `daedlock/hushbox-site`, publisher Hossam Saraya.

## Microsoft Entra

Register a public client (`Mobile and desktop applications`) with audience **any Entra directory + personal Microsoft accounts**.

| Item | Requirement |
| --- | --- |
| Home, privacy, terms | Your domain URLs (`/`, `/privacy`, `/terms`, e.g., `https://kbox.khandal.tech`) |
| Logo | App icon, 215 × 215 |
| Publisher domain | Verified with `/.well-known/microsoft-identity-association.json` |
| Publisher verification | Requires a company verified in Microsoft Partner Center and a work account registration |

Without Microsoft publisher verification, personal Outlook.com and Hotmail accounts sign in normally, while most work and school tenants show "unverified" and require an IT admin to approve mail scopes. The app shows an admin-consent link for that case.

*Historical upstream value (do not reuse):* Entra client ID `68589adb-2028-4f73-8ea5-a3f38cf4715e`.
