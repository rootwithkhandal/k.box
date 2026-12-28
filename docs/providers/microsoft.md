# Microsoft (Outlook.com and Microsoft 365) notes (Nov 2026)

## Entra app registration

- **Type:** public desktop client (`Mobile and desktop applications`), audience `AzureADandPersonalMicrosoftAccount`, `/common` authority, auth code + PKCE (no client secret).
- **Redirect URI:** `http://localhost` (or `http://localhost/path`; port ignored). Prefer `127.0.0.1` via manifest `replyUrlsWithType` if needed. No IPv6 `[::1]`, no query parameters.
- **Refresh tokens:** 90-day lifetime, rotated on every use (save new, discard old). Revocation maps to `Auth`.
- **Admin consent risk:** since late 2025, Microsoft's default policy blocks user consent in work/school tenants for `IMAP.AccessAsUser.All`, `POP.*`, `EWS.*`, `EAS.*`, and Graph `Mail.*`, `Calendars.*`, `MailboxFolder.*`, `MailboxSettings.*`, `Contacts.ReadWrite`, `Tasks.*`, `People.Read`. (`SMTP.Send` is allowed.) Personal Outlook.com accounts are unaffected. Show an admin-consent link (`https://login.microsoftonline.com/{tenant}/adminconsent?client_id=…`) when blocked.

## IMAP and SMTP with OAuth

- **Scopes:** `https://outlook.office.com/IMAP.AccessAsUser.All`, `https://outlook.office.com/SMTP.Send`, `offline_access`.
- **SASL XOAUTH2:** `base64("user=" + email + "\x01auth=Bearer " + token + "\x01\x01")`. Failure returns `NO AUTHENTICATE failed` (IMAP) or `535 5.7.3` (SMTP).
- **Hosts:**
  - IMAP: `outlook.office365.com:993` (TLS) for both account types.
  - SMTP: `smtp-mail.outlook.com:587` (Outlook.com) or `smtp.office365.com:587` (M365), STARTTLS.
- **Basic auth:** disabled on Outlook.com (app passwords do not work). Outlook.com also has IMAP **off by default** (Settings > Mail > Forwarding and IMAP). Basic SMTP AUTH in Exchange Online ends by default at end of Dec 2026.
- **SMTP AUTH disabled by tenant:** many M365 tenants disable SMTP AUTH even with OAuth. Use Graph `sendMail` as fallback.
- **Limits:** keep 2–4 concurrent IMAP connections (server cap ~8–20) and `IDLE` on INBOX only.

## Dual-resource tokens

A single access token cannot cover both `outlook.office.com` and `graph.microsoft.com`. Consent once with all scopes + `offline_access`, then exchange the **same refresh token** separately for each resource and cache two access tokens.

## Graph calendar

- **Scope:** `Calendars.ReadWrite`.
- **Delta:** `GET /me/calendarView/delta?startDateTime=…&endDateTime=…` (no `$select`, `$filter`, `$expand`, `$orderby`, or `$search`). Use `Prefer: odata.maxpagesize`, `Prefer: outlook.timezone`, and always `Prefer: IdType="ImmutableId"`.
- **Removed items:** `@removed` can include events outside the requested window; filter them before deleting locally.
- **Expiry:** `syncStateNotFound` or `410 Gone` maps to `CursorExpired` (full resync).
- **Recurrence & invites:** instances use `seriesMasterId`; use `transactionId` for idempotent POST retries. POST/PATCH with attendees always sends invites. Use `cancel`, `accept`, `tentativelyAccept`, `decline`. Max 500 attendees.
- **Online meetings:** `isOnlineMeeting=true` + `onlineMeetingProvider` (cannot be unset after creation). Join URL is in `onlineMeeting.joinUrl`.
- **Throttling:** 10,000 requests / 10 min and 4 concurrent requests per app per mailbox. Respect `Retry-After` on `429`.

## Push and EWS deprecation

- Graph change notifications require public HTTPS webhooks, Event Hubs, or Event Grid. Desktop clients should **poll delta** (1–5 min in foreground) and use IMAP `IDLE` for mail.
- **EWS deprecation:** off by default in Exchange Online on **1 Oct 2026**; permanently removed **1 Apr 2027**. Do not build on EWS.

## Implementation recommendation

1. Mail over **IMAP + XOAUTH2** (reuses generic IMAP engine).
2. Calendar over **Microsoft Graph**.
3. **Graph `sendMail`** fallback when SMTP AUTH is disabled.
4. Full Graph mail (`/me/mailFolders/{id}/messages/delta`) only as a later backend.

## Unconfirmed items (verify before coding contracts)

- Whether `/me/calendars/{id}/calendarView/delta` works on v1.0 for every secondary calendar.
- Which `onlineMeetingProvider` values personal accounts allow.
- Current official Microsoft page for the concurrent IMAP connection limit.
