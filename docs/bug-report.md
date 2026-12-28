# Report a bug

Thank you for reporting a bug. Issues are public, so remove personal data before you attach files.

Open a report in the project issue tracker, or use **Settings → About → Report a problem** to prefill your version, install type, and system. (The upstream tracker is [daedlock/hyperbox](https://github.com/daedlock/hyperbox/issues/new?template=bug_report.yml); for k.box fork issues, contact `contact@khandal.tech`.)

## Include in your report

- **Version:** from **Settings → About** or the first line of the log.
- **Install type:** AppImage, AUR (`kbox-bin`), macOS DMG, Windows installer, or source build.
- **System:** OS version and desktop (for example, Fedora 43 with GNOME on Wayland, macOS version, or Windows version).
- **Account type:** Gmail, Microsoft, Fastmail, iCloud, Yahoo, Proton Mail Bridge, or another IMAP server. Do not include the email address.
- **Steps:** what you did, what you expected, and what happened.

## Log and crash files

| Profile | Folder |
| --- | --- |
| Release app | `~/.kbox/logs/` (Windows: `%USERPROFILE%\.kbox\logs\`) |
| Debug build (Devel) | `~/.kbox-devel/logs/` |
| Custom `KBOX_HOME` | `$KBOX_HOME/logs/` |

Files in that folder:

- `kbox.log`: current and recent runs (rotates at 1 MiB; keeps `kbox.log.1` to `kbox.log.3`).
- `crash-<date>-<time>.txt`: Rust panic reports with backtrace (keeps 5 newest).
- `hang-<date>-<time>.txt`: UI freeze reports after 5 seconds without a response (keeps 5 newest).
- `native-<number>.txt`: C++/Qt crash reports (signals on Unix, unhandled exceptions on Windows).
- `.stack` and `modules-<number>.txt`: raw stack addresses and loaded library names (no mail data).

Qt, QML, and mail reader messages appear with `qt:`. Lines also go to stderr; on Linux desktops, run `journalctl --user -b | grep -i kbox`.

## Enable debug logging

1. Quit k.box completely (<kbd>Ctrl</kbd>+<kbd>Q</kbd> or **Quit k.box** in the tray menu). Closing the window leaves it running.
2. Start it from a terminal:

   ```sh
   RUST_LOG=debug kbox
   ```

   - AppImage: `RUST_LOG=debug ~/Applications/KBox.AppImage`
   - Windows (PowerShell): `$env:RUST_LOG="debug"; & "$env:LOCALAPPDATA\k.box\current\kbox.exe"`
   - Source build: `RUST_LOG=debug python3 tools/hb.py run`
3. Reproduce the bug, quit k.box, and attach `kbox.log`.

Useful filters:

- One crate: `RUST_LOG=info,kbox_sync=debug`
- Qt debug lines: `RUST_LOG=info,qt=debug`
- Notification decisions: `KBOX_DEBUG_NOTIFY=1`

## Remove personal data first

k.box automatically strips email addresses, URL paths and queries, passwords/tokens after key names, long server IDs, and your home folder (`~`). Still read every file before uploading and replace anything sensitive with `<removed>`:

- people, folder, label, and calendar names;
- message subjects or bodies shown in errors;
- private or company mail server hostnames.
