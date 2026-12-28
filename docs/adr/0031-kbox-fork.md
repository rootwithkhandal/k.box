# ADR 0031: k.box fork from Hyperbox

- **Date:** 2026-12-28
- **Status:** Accepted
- **Base commit:** `daedlock/hyperbox` at `76453d3b` (`Merge pull request #892 from daedlock/feat/signature-remote-images`)

## Context

Earlier ADRs (`0001`–`0030`) describe the original Hyperbox design created by daedlock. They stay in `docs/adr/` as the historical record of why the codebase is structured as it is.

k.box continues from commit `76453d3b` under the terms of the GNU General Public License v3.0 or later.

## Decision

1. **License compliance:** Keep `LICENSE` (GPL-3.0-or-later) and all original copyright notices unchanged. Record all modifications, dates, and credit to daedlock in `NOTICE.md`, `README.md`, and the About page.
2. **Brand and trademark separation:** Rename the app, app ID (`box.k.KBox`), Cargo crates/binaries (`kbox-*` / `kbox`), QML modules (`KBox`, `KBox.Ui`, `KBox.Render`), environment variables (`KBOX_*`), and packaging outputs away from Hyperbox. Replace original binary icon/banner artwork with original k.box artwork before public redistribution.
3. **Independent infrastructure:** Point docs (`https://kbox.khandal.tech`), developer info (`https://khandal.tech`, `https://github.com/rootwithkhandal`), and contact/security email (`contact@khandal.tech`) to the fork owner. Release feeds, update servers, booking Worker (`book.*`), image host (`r2.*`), and telemetry collector (`t.*`) must run on k.box-owned accounts and domains before shipping binaries.
4. **Security baseline:** Maintain the hardening fixes recorded in `NOTICE.md`, including completing OS-level sandboxing for workspace AI runs before enabling untrusted inputs in production.

## Consequences

- Historical ADRs (`0001`–`0030`) may refer to earlier architecture decisions and commit-era context.
- Renaming internal `hyperbox-*` crates diverges from upstream; future upstream patches require manual adaptation rather than clean cherry-picks.
- Binary releases require k.box-owned artwork, signing identities (Windows/macOS), release hosting, AUR/Nix publishing, and Cloudflare accounts.
