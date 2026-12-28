# Make a release

The release workflow (`.github/workflows/release.yml`, [ADR 0017](adr/0017-distribution-and-updates.md)) tags a version and builds Linux (`x86_64`, `aarch64` beta), macOS (`arm64`, `x86_64`), and Windows (`x64`, `ARM64` beta) artifacts in one run, then publishes them with `SHA256SUMS` and `install.sh`.

> **Fork notice:** `crates/app/src/updater.rs` and `packaging/appimage/build.sh` still reference upstream `daedlock/hyperbox` for feeds and pack IDs. Update them to your own release repository before publishing k.box builds.

## Release outputs

| Platform | Artifacts |
| --- | --- |
| Linux | `KBox-X.Y.Z-linux-<arch>.AppImage`, `.zsync`, Velopack `.nupkg` + `releases.linux-<arch>.json` + `assets.linux-<arch>.json`, `kbox-X.Y.Z-<arch>.tar.gz` (AUR, no updater) |
| macOS | `KBox-X.Y.Z-macos-<arch>.dmg`, Velopack `.nupkg` + `releases.macos-<arch>.json` + `assets.macos-<arch>.json` |
| Windows | `KBox-X.Y.Z-windows-<arch>-Setup.exe`, `Portable.zip`, Velopack `.nupkg` + `releases.windows-<arch>.json`, `dist/symbols/kbox.pdb` |
| Common | `SHA256SUMS`, `install.sh` |

All user downloads include the version in the filename. Only `install.sh`, `SHA256SUMS`, and Velopack feed JSON files keep fixed names.

## Version and triggering a release

Versions live in **git tags** (`vX.Y.Z`). `Cargo.toml` keeps `0.0.0-dev` to avoid full rebuilds on every release. `KBOX_VERSION` passes the tag to `crates/app/src/main.rs` (`option_env!`).

1. Open **Actions → Release → Run workflow** on `main`.
2. Pick `bump` (`patch`, `minor`, `major`) or an exact `version`.
3. Keep `dry_run` off for a real release (turn it on from any branch to build artifacts without tagging or secrets).

Jobs: `prepare` (tag + draft release) → platform builds → `publish` (`SHA256SUMS`, `install.sh`, publish) → `aur`, `manifests` (Homebrew/Scoop), `winget`. Pushing a `vX.Y.Z` tag manually also starts a release.

## Updates (Velopack)

- Channels: `linux-x86_64`, `linux-aarch64`, `macos-arm64`, `macos-x86_64`, `windows-x86_64`, `windows-arm64`.
- Never change the pack ID or channel names after shipping to users.
- Test an update safely with a private `/var/tmp`:

```sh
unshare -Urm sh -c 'mount -t tmpfs tmpfs /var/tmp && KBOX_HOME=/tmp/hb-test KBOX_UPDATE_FEED=/path/to/feed APPIMAGE_EXTRACT_AND_RUN=1 ./KBox-0.1.20-linux-x86_64.AppImage --demo'
```

- AppImage managers read `X-AppImage-*` keys and embedded `gh-releases-zsync` metadata (`packaging/appimage/update-info.py`).

## Distribution packagers

Packaged builds must disable self-updates (`crates/app/src/install.rs`). Build-time options:

- `--no-default-features`: removes the `updater` feature and Velopack code.
- `KBOX_DISABLE_AUTOUPDATE=1`: disables the updater while keeping default features.
- `KBOX_UPDATE_EXPLANATION="text"`: disables the updater and displays your short update instruction in **Settings → About**.
- `/opt/kbox/package.json`: marker file for packaged release builds in `/opt/kbox` (optional keys: `manager`, `label`, `source`, `update`, `version`).

Detection order: `KBOX_UPDATE_EXPLANATION` → `/opt/kbox/package.json` (when running from `/opt/kbox`) → Velopack install context → source build.

Package installs still check GitHub for newer versions (every 6 hours, toggleable in **Settings → About**), but never download or replace files.

Example (Fedora RPM `%build`):

```sh
export KBOX_DISABLE_AUTOUPDATE=1
export KBOX_UPDATE_EXPLANATION="Update k.box with your package manager: sudo dnf upgrade kbox"
cargo build --release --locked -p kbox
```

## Secrets (`release` environment)

Only `main` and `v*` tags access the `release` environment (never PRs or forks).

| Secret | Purpose |
| --- | --- |
| `KBOX_GOOGLE_CLIENT_ID`, `KBOX_GOOGLE_CLIENT_SECRET` | Google Desktop OAuth client |
| `KBOX_MICROSOFT_CLIENT_ID` | Microsoft Entra public client ID |
| `KBOX_LOGO_DEV_TOKEN` | Optional publishable Logo.dev key (`pk_…`) |
| `AUR_SSH_PRIVATE_KEY` (+ var `AUR_KNOWN_HOSTS`) | AUR push key |
| `HOMEBREW_TAP_DEPLOY_KEY`, `SCOOP_BUCKET_DEPLOY_KEY` | Deploy keys for tap/bucket repos |
| `WINGET_TOKEN` | Classic GitHub token (`public_repo`) for winget-pkgs PRs |
| `APPLE_CERTIFICATE_P12`, `APPLE_CERTIFICATE_PASSWORD` | macOS signing cert (add `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD` for notarization) |
| `WINDOWS_CERTIFICATE_PFX`, `WINDOWS_CERTIFICATE_PASSWORD` | Windows Authenticode cert (`osslsigncode`) |
| `DISCORD_RELEASES_WEBHOOK` | Optional webhook for `packaging/discord-release.py` |

Runtime environment variables or `~/.kbox/*.env` always override built-in OAuth clients.

## Manual builds

- **Linux (Docker):** `packaging/appimage/docker.sh`
- **AUR:** `packaging/aur/publish.sh <version> <aur-clone>`
- **Homebrew / Scoop:** `packaging/publish-manifest.sh <homebrew|scoop> <version> <clone>`
- **Nix:** `nix build .#kbox -L` (`flake.nix`, `nix/package.nix`; no Google secret, no updater)
- **macOS:** `QMAKE=~/Qt/6.12.0/macos/bin/qmake KBOX_VERSION=0.0.1-dev packaging/macos/build.sh` (requires `icu4c`, `dmgbuild`, .NET 10, `vpk 1.3.39-g8d2844f`; set `KBOX_MAC_ARCH=x86_64` for Intel using `packaging/macos/icu.sh` under Rosetta). Note: `vpk` requires version >= `0.0.1`.
- **Windows (cross-built on Linux):** run `packaging/windows/cross-setup.sh ~/Qt/6.12.0/gcc_64` once (needs `clang`, `lld`, `llvm`, `7z`, `cargo-xwin`, .NET 10, `vpk`), then `KBOX_VERSION=0.0.1-dev packaging/windows/build.sh`. Set `KBOX_WIN_ARCH=arm64` for ARM64 beta. For internal test telemetry, set `setx KBOX_ANALYTICS_INTERNAL 1`.

## Signing notes

- **macOS:** signed with a self-signed certificate keeps keychain/notification permissions across updates, though first launch requires **Open Anyway**. Sign the DMG only when notarized (`smoke.sh` rejects signed un-notarized DMGs). `packaging/macos/codesign-shim/codesign` retries timestamp timeouts.
- **Windows:** self-signed certificates still trigger SmartScreen until replaced with a trusted cert (e.g., SignPath or Certum).
- **Linux build image:** GHCR `ghcr.io/daedlock/hyperbox-build:<qt-version>-<arch>-<hash>` (`packaging/appimage/Dockerfile`), cached with `sccache` and `Swatinem/rust-cache`.
- **Runners:** default GitHub runners (`ubuntu-latest`, `ubuntu-22.04-arm`, `macos-15`). Optional repo vars: `RUNNER_X64`, `RUNNER_ARM64`, `RUNNER_MACOS_ARM64`, `RUNNER_WINDOWS`.
