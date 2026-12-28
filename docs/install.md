# Install

Supported systems:

- **Linux:** x86_64 (aarch64 beta), glibc 2.35+ (aarch64 needs glibc 2.39+)
- **macOS:** macOS 15+ (Apple silicon and Intel)
- **Windows:** Windows 10 1903+ x64 (Windows 11 ARM64 beta)

Release files include `SHA256SUMS`. Channels are documented in [ADR 0017](adr/0017-distribution-and-updates.md).

> **Fork notice:** Official k.box binaries and release hosting are configured at `https://kbox.khandal.tech`. Some upstream package feeds (AUR/Homebrew/Scoop/GitHub releases) still point at `daedlock/hyperbox` until fork release hosting is published.

## Quick install (Linux and macOS)

```sh
curl -fsSL https://kbox.khandal.tech/install.sh | sh
```

The installer checks `SHA256SUMS`, never runs as root, and installs for your user:

- **Linux:** puts `KBox.AppImage` in `~/Applications`, links `~/.local/bin/kbox`, runs `--register` for desktop integration, and checks FUSE and `gapplication`.
- **macOS:** downloads the DMG, copies `KBox.app` to `/Applications` (or `~/Applications`), and links `~/.local/bin/kbox`.

Common options (after `sh -s --`):

- `--version X.Y.Z`: install a specific release
- `--uninstall`: remove app, link, and desktop files (keeps your mail, settings, and secrets)
- `--help`: show all flags

Optional environment variables: `KBOX_VERSION`, `KBOX_RELEASE_BASE_URL`, `KBOX_INSTALL_DIR`, `KBOX_BIN_DIR`, `NO_COLOR=1`.

Example uninstall:

```sh
curl -fsSL https://kbox.khandal.tech/install.sh | sh -s -- --uninstall
```

## Package managers

| System | Install |
| --- | --- |
| Arch Linux (AUR) | `yay -S kbox-bin` (or `paru -S kbox-bin`). Installed in `/opt/kbox`; pacman updates it. |
| Nix / NixOS | `nix profile install github:daedlock/hyperbox` (upstream flake; see below). |
| macOS (Homebrew) | `brew install --cask daedlock/tap/hyperbox` (upstream tap; auto-updates itself). |
| Windows (Scoop) | `scoop bucket add kbox https://github.com/daedlock/scoop-bucket; scoop install hyperbox/hyperbox` |

### Nix

Add the flake input on NixOS:

```nix
inputs.kbox.url = "github:daedlock/hyperbox";
environment.systemPackages = [ inputs.kbox.packages.${pkgs.system}.default ];
```

- Builds from source with nixpkgs Qt 6.12; update with `nix profile upgrade kbox`.
- On non-NixOS Linux, run through [nixGL](https://github.com/nix-community/nixGL): `nix run --impure github:nix-community/nixGL -- kbox`.
- Gmail one-click OAuth secrets are excluded from source builds; use an app password or your own Google Desktop OAuth JSON.

## Manual installs

### Linux AppImage

1. Download `KBox-X.Y.Z-linux-x86_64.AppImage` (or `linux-aarch64`).
2. Save it as `~/Applications/KBox.AppImage` and run `chmod +x ~/Applications/KBox.AppImage`.
3. Start it once to register the launcher entry, D-Bus service, and icons in `~/.local/share`.

Requires `fuse3` (not `libfuse2`). Updates check every 6 hours, download to `/var/tmp/velopack/KBox`, and apply on quit.

To remove:

```sh
rm ~/Applications/KBox.AppImage
rm -rf /var/tmp/velopack/KBox
rm ~/.local/share/applications/box.k.KBox.desktop ~/.local/share/dbus-1/services/box.k.KBox.service
```

Mail and settings remain in `~/.kbox`.

### macOS

Open `KBox-X.Y.Z-macos-arm64.dmg` (or `x86_64`) and drag `KBox.app` to Applications.

- **First launch:** releases without Apple notarization show a Gatekeeper prompt. Click **Done**, then allow it in **System Settings › Privacy & Security › Open Anyway** (the `curl` installer avoids quarantine).
- **Secrets:** login keychain (`box.k.KBox`).
- **Updates:** checked every 6 hours and applied on quit.
- **Uninstall:** move `KBox.app` to Trash (mail stays in `~/.kbox`).

### Windows

One-line PowerShell installer:

```powershell
irm https://kbox.khandal.tech/install.ps1 | iex
```

Environment options: `$env:KBOX_VERSION`, `$env:KBOX_UNINSTALL = '1'`, `$env:KBOX_FORCE = '1'`, `$env:KBOX_RELEASE_BASE_URL`.

Or download `KBox-X.Y.Z-windows-<arch>-Setup.exe` or `Portable.zip` (`x86_64` or `arm64`). Setup installs per-user into `%LocalAppData%\k.box` with no admin rights.

- **First launch:** releases without a trusted code-signing certificate trigger SmartScreen. Click **More info → Run anyway**.
- **Secrets:** Windows Credential Manager (`box.k.KBox`).
- **Updates:** checked every 6 hours and applied on quit.
- **Uninstall:** **Settings › Apps › Installed apps › k.box › Uninstall** (mail stays in `%USERPROFILE%\.kbox`).

## Linux keyring and tray

k.box stores passwords and tokens in the Secret Service keyring. GNOME and KDE start one automatically. On tiling WMs (Sway, Hyprland, i3, niri), start one first:

- `gnome-keyring-daemon --start --components=secrets`, or
- KeePassXC with **Secret Service integration** enabled.

Tray icons require StatusNotifierItem (Waybar `tray`, KDE, or GNOME AppIndicator). Notifications require a notification daemon (mako, dunst, swaync, or desktop default).

## Install a source build (Linux)

After `cargo build --release -p kbox`:

```sh
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 target/release/kbox "$bin_dir/kbox"
install -Dm644 crates/desktop/data/box.k.KBox.desktop "$data_dir/applications/box.k.KBox.desktop"
sed "s|/usr/bin/kbox|$bin_dir/kbox|" crates/desktop/data/box.k.KBox.service | install -Dm644 /dev/stdin "$data_dir/dbus-1/services/box.k.KBox.service"
mkdir -p "$data_dir/icons" && cp -r crates/desktop/data/icons/hicolor "$data_dir/icons/"
update-desktop-database "$data_dir/applications"
```

This registers:

- **DBusActivatable** launcher integration ([ADR 0009](adr/0009-background-process-and-launcher.md)),
- `mailto:` handler (`xdg-mime default box.k.KBox.desktop x-scheme-handler/mailto`),
- `kbox:` OAuth return handler (`kbox://return`),
- symbolic tray icons and desktop portal identity.

Quit completely from the tray menu or with <kbd>Ctrl</kbd>+<kbd>Q</kbd>.
