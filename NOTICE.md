# Notice of Modification (GPL-3.0-or-later)

k.box is a modified derivative work of **Hyperbox** (originally created by **daedlock** at `https://github.com/daedlock/hyperbox`), distributed under the **GNU General Public License v3.0 or later** ([LICENSE](LICENSE)).

All existing copyright notices and the full GPL-3.0-or-later license text remain intact.

- **Original project:** Hyperbox by daedlock (`https://github.com/daedlock/hyperbox`)
- **Fork point:** commit `76453d3b` (`Merge pull request #892 from daedlock/feat/signature-remote-images`)
- **Date of modifications:** 2026-12-28
- **Maintainer / Developer:** rootwithkhandal (`https://khandal.tech`, `https://github.com/rootwithkhandal`, `contact@khandal.tech`)
- **Documentation:** `https://kbox.khandal.tech`

## Summary of Changes

1. **Rebranding & Trademark Separation:** Renamed product display name, reverse-DNS app ID (`box.k.KBox`), Rust workspace crate/binary names (`kbox-*` / `kbox`), QML modules (`KBox`, `KBox.Ui`, `KBox.Render`), environment variables (`KBOX_*`), custom headers (`X-KBOX-*`), desktop/packaging files, and file extensions (`.kbox`, `.kbox-theme`) away from Hyperbox.
2. **Documentation & Contact Metadata:** Updated `README.md`, `SECURITY.md`, `SUPPORT.md`, `CODE_OF_CONDUCT.md`, `box.k.KBox.metainfo.xml`, and Settings About links to `kbox.khandal.tech`, `khandal.tech`, `github.com/rootwithkhandal`, and `contact@khandal.tech`. Removed upstream PayPal and Discord links from `README.md` and the Settings About page.
3. **Security Hardening & Restructuring:**
   - Moved shared DNS-pinned SSRF and bounded HTTP streaming helpers into `kbox-net` (`crates/net/src/public_http.rs`) and fixed missing `kbox-net` dependency in `crates/app/Cargo.toml`.
   - Hardened AI signature tooling (`crates/ai/`, `crates/signature/`), MCP undo checks and env-var key lookup (`crates/mcp/`), Windows DACL/pipe/filename handling (`crates/app/`, `crates/migrate/`, `crates/sync/`), `.ics` fan-out and iTIP delegate checks (`crates/ical/`), SMTP envelope validation (`crates/imap/`), and C++ render null/pixel/recursion bounds (`crates/render/cpp/`).
   - Split `services/booking/src/routes/desktop.ts` into 6 modules under `routes/desktop/`, added `0005_unique_host_email.sql`, exempted host-side mail from `RECIPIENT_CAP_OTHERS`, capped `slotsAnswer` scanning, blocked private/metadata URLs, switched Workers to streaming `readBounded()`, added `HostLock` serialization and `updated_at` CAS guards, masked webhook secrets on `GET`, defanged free-text `place` in emails, added `Object.hasOwn` guards in `services/telemetry`, added public/HTML/desktop/R2 rate limits, and tightened Turnstile checks with timeout + hostname matching.
   - Switched usage analytics default to **off (opt-in)** (`crates/analytics`), disabled silent Google Favicon fallback under `companyLogos` (`crates/avatars`), gated `insecure_for_tests` behind `#[cfg(test)]`, capped concurrent OAuth loopback (`16`) and MCP (`32`) connections, switched `Object::components` in `crates/ical` to `Arc<Tree>`, fixed `X-KBOX-` prefix slice length (`..7`) in `crates/ical/src/itip.rs`, moved Claude/`mcp.json` MCP keys to `KBOX_MCP_KEY`, and zeroized `Archive::password` / `SignIn::secret` on drop (`crates/migrate`).
   - Added standalone `kbox-intel` (offline IOC/phishing, triage/VIP rules, SHA-256 attachment archive, Obsidian Markdown export, Windows Sandbox `.wsb` staging) and `kbox-integrations` (opt-in DNS-pinned HTTPS/CLI clients and honest plugin catalog).
   - Fixed Windows MSVC builds (`/utf-8` for `qmlcachegen` & `litehtml`, `/permissive-`, `/EHsc`, `#[cfg(unix)]` gates, `kbox` binary names in `build.rs` and `packaging/` scripts).
4. **Docs & Fork Record:** Added `docs/adr/0031-kbox-fork.md`, simplified 10 user/ops docs under `docs/`, and removed leftover upstream Discord workflow references.
