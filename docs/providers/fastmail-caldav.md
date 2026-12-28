# Non-Google mail and calendar notes (late 2026)

## Fastmail

- **Hosts:**
  - IMAP: `imap.fastmail.com:993` (TLS) | SMTP: `smtp.fastmail.com:465` (TLS) or `587` (STARTTLS)
  - POP: `pop.fastmail.com:995`
  - CalDAV: `https://caldav.fastmail.com/` | CardDAV: `https://carddav.fastmail.com/`
  - Proxy hosts (any port): `imaps-proxy`, `smtps-proxy`
  - Username: full email address (`#`, `/`, or `=` can replace `@` if needed).
  - Basic plan has **no** IMAP, SMTP, or DAV access. Show a clear setup error.
- **Auth:** requires an **app password** (with DAV scope for calendars). JMAP uses API tokens or OAuth. Native desktop OAuth uses loopback or private-use redirects per `draft-ietf-mailmaint-oauth-public-06` (standard scopes: `urn:ietf:params:oauth:scope:mail`, `:calendars`, `:contacts`).
- **JMAP:** mail session at `https://api.fastmail.com/jmap/session` (RFC 8620/8621) with `eventSourceUrl` push (`StateChange` → `*/changes`). JMAP Calendars (`draft-ietf-jmap-calendars-34`) is not yet an RFC; **use CalDAV**.
- **IMAP (Cyrus):** supports `CONDSTORE`, `QRESYNC`, and `IDLE`, but not `NOTIFY`.

## CalDAV essentials

- **RFC 4791:** `calendar-query` and `calendar-multiget` REPORTs; `PUT` with `If-Match` (or `If-None-Match: *` on create); `DELETE` with `If-Match`. Use `getctag` only as a fallback when no `sync-token` exists.
- **RFC 6578 (`sync-collection`, `sync-level: 1`):**
  - Expired token returns `DAV:valid-sync-token` → map to `CursorExpired` and run a full resync with an empty token.
  - Truncated result returns `207` with `507` and `DAV:number-of-matches-within-limits` → loop with the new token.
- **RFC 6764 discovery order:**
  1. SRV `_caldavs._tcp.<domain>` (optional TXT `path=`; use validating DNS).
  2. Fallback `https://<domain>/.well-known/caldav` (follow cross-host redirects).
  3. `PROPFIND DAV:current-user-principal`.
  4. `PROPFIND CALDAV:calendar-home-set` (+ `schedule-inbox-URL` / `schedule-outbox-URL`).
  5. `PROPFIND Depth:1` on home set (`resourcetype`, `displayname`, `calendar-color`, `supported-calendar-component-set`, `sync-token`, `getctag`).
- **RFC 6638 scheduling:** check `calendar-auto-schedule`; if absent, send iMIP emails from the client.

### Provider quirks

- **iCloud:** start at `caldav.icloud.com` and persist the assigned partition host (`pNN-caldav.icloud.com`). App-specific password only. UID search returns `412`; events without `DTEND` return `403`/`404`; missing resources can return an auth error.
- **Nextcloud:** older versions omit deletions in `sync-token` responses (fixed in PR #44130); recreated objects can appear only as removed; checkpoint initial truncated sync carefully.
- **Google CalDAV:** `https://apidata.googleusercontent.com/caldav/v2/{calId}/events` (OAuth only; no `MKCALENDAR`, free-busy, or `VTODO`). Not needed while the Google API path exists.
- **Yahoo / Fastmail (Cyrus):** Yahoo uses `https://caldav.calendar.yahoo.com` (app password). `calendar-multiget` omits missing hrefs instead of returning `404`; `PARTICIPANT` components get `403`.

## Recommended Rust crates (GPL-3.0 compatible)

| Crate | Version (late 2026) | License | Role |
| --- | --- | --- | --- |
| `libdav` | 0.11.2 | ISC | Async CalDAV/CardDAV transport, RFC 6764 discovery, `sync-collection`, ETags (wrap its error types) |
| `calcard` | 0.3.14 | Apache-2.0 OR MIT | iCalendar/vCard parsing and JSCalendar/JSContact conversion |
| `icalendar` | 0.17.17 | MIT/Apache-2.0 | Builder + nom parser (RFC 5545/7986) |
| `rrule` | 0.14.0 | MIT/Apache-2.0 | `RRULE`/`EXDATE` expansion with `chrono-tz` |
| `ical` | 0.11.0 | Non-standard | **Avoid** (old, parser only) |

Recommendation: `libdav` + `calcard` + `rrule`.

## Other IMAP providers and autoconfig

- **iCloud:** `imap.mail.me.com:993` (TLS), `smtp.mail.me.com:587` (STARTTLS), app-specific password. Advertises `QRESYNC` but may omit `ENABLED` response; no `UTF8=ACCEPT`.
- **Yahoo / AOL:** app password required (basic password disabled). Supports `CONDSTORE`, `QRESYNC`, and `OAUTHBEARER` (requires Yahoo app review).
- **ISPDB lookup order:** local files → `autoconfig.<domain>` / `.well-known/autoconfig` → `https://autoconfig.thunderbird.net/v1.1/<domain>` → MX domain lookup in ISPDB → probe `imap.`/`mail.`/`smtp.` → manual entry.

## Implementation notes

- Start with Fastmail IMAP/SMTP + CalDAV (app password); add loopback OAuth and JMAP mail push later.
- Error mapping: `valid-sync-token` → `CursorExpired`; HTTP `401` → `Auth`; `412` ETag conflict → re-fetch and merge; `507` truncated → loop with new token.
- Test against fake servers covering Nextcloud deletion gaps, Cyrus missing `multiget` hrefs, and iCloud's missing `ENABLED` reply.
- UX lessons from Thunderbird and Geary: ask email first, run discovery visibly, use system browser OAuth, link directly to app-password pages, and keep manual setup as a prefilled fallback.
