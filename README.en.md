# Arpeggio

A lightweight Windows clipboard history manager built natively with **Rust + Slint**.

> Branch `rust-slint-rewrite`: the current Rust + Slint build is a Windows x64 desktop app. The old Go/Wails/frontend sources were removed in this rewrite (they remain in git history).

## Features

- Clipboard listener for text, images, links, code and files; SQLite storage compatible with legacy AES-256-GCM data.
- Global hotkey, Alt+1..6 group hotkeys, tray icon, hide-on-blur and single instance.
- Search, 7 filter groups, grouped image/text rows, 20-item paging, back-to-top.
- Context menu (paste, copy, details, note, favorite, pin, browser/Explorer, save image, delete), Ctrl multi-select and bulk delete.
- Details overlay with original image preview and code syntax highlighting via Slint StyledText.
- Emoji picker: 1870 emoji, 9 categories, search, 12-column grid and 6 skin tones.
- Six settings tabs: theme, language (zh / zh-TW / en), hotkey recording, clipboard behavior, data, extensions, about.
- JSON export, diagnostic ZIP export and GitHub Releases update check.
- Draggable frameless window; windowPosition center / follow cursor / remember.

## Build

Requires a stable Rust toolchain (MSVC) and Windows 10/11. Windows-only for now (`platform.rs` is `cfg(windows)`).

```powershell
cargo check -j 4
cargo build --release -j 4
.\target\release\arpeggio.exe
```

Default data directory: `%APPDATA%\Arpeggio` (compatible with the old build). For development always isolate data:

```powershell
$env:ARPEGGIO_DATA_DIR = 'D:\some\testdata'
$env:ARPEGGIO_NO_AUTOHIDE = '1'
.\target\debug\arpeggio.exe
```

Self-test: `& .\target\release\arpeggio.exe --selftest` (decrypts the first 200 items in the configured data directory).

### Windows installer (NSIS)

On `v*` tags CI uploads `Arpeggio_<version>_windows_x64-setup.exe` to the Release (see [DEV.md](./DEV.md) for local builds). The installer flow is: language selection → **Installation Type** → Welcome → **Additional options** → install directory → install → finish.

- **Languages**: before any page, the standard MUI language dialog offers 简体中文 / English / 日本語 / 한국어 / Français / Deutsch / Español; English is the fallback. The last choice is remembered and preselected next time, and the dialog is still shown every time.
- **Installation scope**:
  - `User Installation` (default): current user only, no administrator rights and no elevation prompt; files go to `%LOCALAPPDATA%\Programs\Arpeggio`, and shortcuts, the uninstall registry key (HKCU) and auto-start all use the current-user scope.
  - `Global Installation`: all users. Requires administrator approval, so the installer relaunches itself elevated via `runas`; files go to `Program Files\Arpeggio` (64-bit `Program Files` when available); the Start menu and uninstall registry key (HKLM) use the all-users scope. Uninstalling also asks for elevation again.
  - If an NSIS installation is found (both HKCU and HKLM uninstall keys are checked), the installation type is locked to the existing scope and both radio buttons are disabled, with the installed scope and path shown. If both scopes are installed, both are listed and disabled; continuing upgrades the user scope and keeps the global one, or use **Change installation type…** to remove both first. **Change installation type…** is shown only while an installation is detected: after a localized confirmation it runs the existing `Uninstall.exe /S` and waits for completion (keeping `%APPDATA%\Arpeggio` configuration and clipboard data). On success the lock is cleared, the button is hidden and the installer stays on the page so a new scope can be chosen. A failed, UAC-cancelled or timed-out (60 s) uninstall keeps the lock and lets the user retry. A legacy Go/Wails installation (`C:\Program Files\Dynesshely\Arpeggio`, managed by its own uninstaller) is still only reported with a warning; uninstall it from Settings > Apps first.
- **Running Arpeggio**: before leaving Installation Type, before files are written (also covering the elevated relaunch), and at uninstaller startup, the installer looks for the Arpeggio main window. If it is running, a localized Yes/No prompt explains that it must be closed; Yes closes that instance and continues, No stays on the page without installing. Silent `/S` installs/uninstalls close it automatically without a MessageBox; a failure shows a localized error and aborts with a non-zero exit code.
- **Additional options**: `Create a Start menu shortcut` is **checked** by default; `Create a desktop shortcut` is **unchecked** by default; `Start Arpeggio automatically when I sign in` is **unchecked** by default. Unticking an option never cancels the installation.
- **Auto-start**: aligned with the app’s `apply_auto_start`. Both scopes use the current user’s `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `Arpeggio` (the quoted full path of `Arpeggio.exe`); no HKLM Run value is written. At startup the app reads this value back and syncs `settings.autoStart` when the value exactly matches the quoted current-exe path, so the installer and the app’s settings toggle agree. When unchecked, the installer only removes a Run value that still points at this installation (or the previous installation of the same scope).
- **Uninstall**: uses the scope recorded in `$INSTDIR\install-scope.txt` to remove that scope’s files, shortcuts, uninstall registry key and a Run value still pointing at this installation. `%APPDATA%\Arpeggio` user data is kept. The desktop shortcut is kept while the other scope still has an installation.
- **Upgrade/reinstall**: same-scope installs overwrite in place and keep the previous directory; unticked shortcuts/auto-start are removed on reinstall.

## Layout

- `src/`: `app.rs` state/Slint bridge, `storage.rs` SQLite, `crypto.rs` AES-GCM + Windows credential, `clipboard.rs`, `hotkey.rs`, `platform.rs`, `highlight.rs`, `i18n.rs`, `diagnostics.rs`, `config.rs`.
- `ui/`: `app.slint`, `icons/*.svg`, `emoji-data.json`, `i18n/{zh,zh-TW,en}/LC_MESSAGES/arpeggio.po`, `assets/appicon.png`.
- `.github/workflows/build.yml`: Windows x64 build, portable ZIP and tag Release upload.
- `changelog/`: historical release notes (old Wails releases).

## Known limitations

- Windows x64 only; CI builds an NSIS installer (requires makensis locally). No in-app download yet (update check opens the Release page); no macOS/Linux platform layer.
- Unknown interactive paths (auto paste, hotkey recording, dragging) still need manual verification; simulated input is not used for validation.

## License

Apache-2.0.
