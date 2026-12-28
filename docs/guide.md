# User guide

Quick reference for features that need a few steps. To try the app with sample data, run `cargo run -- --demo`.

## Google Calendar

1. Open **Calendar** and select your Gmail or Google Workspace account.
2. Click **Connect** and approve read-only calendar access in your browser. This works with IMAP app passwords too. Each account has its own calendar permission.

Use **Day**, **Week**, or **Month** to view primary and shared calendars. Click or drag an empty slot in Day or Week to create an event, add guests, or turn on **Add Google Meet**. The first edit asks for write access.

- Guest changes send invitation updates through Google.
- Previously fetched dates work offline; saving requires a connection.
- Use **Does not repeat** in the new-event card for recurring events.
- Open an event card, right-click it, or press <kbd>Shift</kbd>+<kbd>F10</kbd> to respond (Yes, Maybe, No) or delete one, this and following, or all occurrences.
- For future-only responses on an open-ended series that already started, use **Open in Google Calendar**. Finite invitations support up to 730 outstanding changes.

**Source builds:** enable the **Google Calendar API** in the Google Cloud project that owns your desktop OAuth client (see [CONTRIBUTING.md](../CONTRIBUTING.md#sign-in-clients-for-source-builds)). If the OAuth app is in Testing mode, add your account as a test user. [Google Calendar API setup](https://developers.google.com/workspace/calendar/api/quickstart/python#enable_the_api)

## View original

Open a message's **More actions** menu and choose **View original** (<kbd>Ctrl</kbd>+<kbd>U</kbd>). Four tabs appear:

- **Source:** full headers and body with syntax colors, <kbd>Ctrl</kbd>+<kbd>F</kbd> search, **Copy source**, and **Save as .eml**.
- **Parts:** MIME parts with type, size, encoding, preview, and save.
- **Authentication:** SPF, DKIM, and DMARC results written by your own server.
- **Delivery path:** mail server hops and timing, marking hops written by your own server.

## AI agents (MCP)

k.box includes a local MCP server for tools such as Claude Code, Codex, and Cursor.

1. Open **Settings → AI** and turn on **Allow agents to connect** (off by default).
2. Choose **Connect an agent**, then choose Claude Code, Codex, or Other.
3. Set per-account access. Start with Read only, because the agent's AI provider sees what it reads.
4. Click **Make command** and run it once in a terminal (or **Show as MCP settings** for `mcp.json`). The key is shown only once.

Allowed agents can search and read mail, read text/PDF attachments, save non-executable attachments to `Downloads/KBox` (without overwriting files), organize threads, write drafts, and view or add calendar events according to their permissions. Sending mail and answering or sending invitations are blocked in this version.

Each agent page keeps 30 days of activity with **Undo**. **Make a new key** revokes the old one, and **Remove agent** cuts access immediately. See [ADR 0023](adr/0023-mcp-server-and-agent-access.md).

## Move k.box to another computer

1. Open **Settings → Import and export** on the old computer.
2. Select accounts, settings, and (optionally) passwords and sign-ins. Exporting secrets always requires a password that k.box cannot recover.
3. Click **Export…** and copy the `.kbox` file to the new computer.
4. On the new computer, choose **Import a k.box file** on startup, or **Settings → Import and export → Choose file…**.

Importing is safe on an active setup: it only adds missing items, keeps existing accounts unchanged, and deletes nothing. Mail and events resync from your servers. Google and Microsoft may ask you to sign in again. Unencrypted `.kbox` files are plain SQLite databases. See [ADR 0030](adr/0030-kbox-file.md).

## Sender photos

Avatars are cached in `cache/avatars/avatars.sqlite3`. k.box checks local Evolution address books first (Linux builds with `libebook-1.2`). Initials appear while lookups run or when no photo exists.

In **Settings → General**, **Company logos** (Logo.dev only; silent Google Favicon fallback is disabled) and **Gravatar photos** both start off. Usage analytics also start off (opt-in). **Senders with no photo** selects initials (default) or a generated [DiceBear](https://www.dicebear.com) picture (salted per computer, different from the Gravatar hash). Builds read the publishable `KBOX_LOGO_DEV_TOKEN` (`pk_…`) from `.env` or CI. [Logos provided by Logo.dev](https://www.logo.dev).

## Desktop notifications

k.box uses the native notification service on Linux (freedesktop), macOS (Notification Center), and Windows. Pick which accounts send alerts in **Settings → Notifications**. Linux needs the desktop entry; macOS asks on first start; Windows uses **Settings › System › Notifications › k.box**. See [Install](install.md).

## Theme

**Settings → Appearance → Theme → System** follows your desktop light/dark mode and accent color. Linux reads the XDG portal, KDE `kdeglobals`, and an optional [matugen](https://github.com/InioX/matugen) palette (`crates/desktop/matugen/`). See [ADR 0005](adr/0005-system-theme-from-the-desktop.md).
