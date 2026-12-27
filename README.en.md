<p align="center">
  <img src="./assets/brand/banner-en.png" width="100%" alt="Arpeggio banner: a dark blue-violet glass stack of clipboard cards under a glowing cyan-blue-violet three-note motif, with the Arpeggio wordmark and the line “Everything you copy, in tune.”">
</p>

<h1 align="center">Arpeggio</h1>

<p align="center">A lightweight Windows clipboard history manager, built natively with Rust + Slint.</p>

<!-- languages:start · node scripts/gen-readme-assets.mjs -->
<p align="center">
  <a href="./README.md"><picture><source media="(prefers-color-scheme: dark)" srcset="./assets/readme/languages/zh-inactive-dark.svg"><img src="./assets/readme/languages/zh-inactive-light.svg" alt="简体中文" height="32"></picture></a>
  <a href="#arpeggio"><picture><source media="(prefers-color-scheme: dark)" srcset="./assets/readme/languages/en-active-dark.svg"><img src="./assets/readme/languages/en-active-light.svg" alt="English" height="32"></picture></a>
</p>
<!-- languages:end -->

<!-- badges:start · node scripts/gen-readme-assets.mjs -->
<p align="center">
  <a href="https://github.com/Crequency/Arpeggio/releases/latest"><img src="./assets/readme/badges/version.svg" alt="Version v0.4.1" height="22"></a>
  <img src="./assets/readme/badges/rust.svg" alt="Rust stable" height="22">
  <img src="./assets/readme/badges/slint.svg" alt="Slint 1.19.1" height="22">
  <img src="./assets/readme/badges/windows.svg" alt="Windows 10/11 x64" height="22">
  <img src="./assets/readme/badges/license.svg" alt="License Apache-2.0" height="22">
</p>
<!-- badges:end -->

<p align="center">Copy it, find it, paste it: text, images, links, code and files — all kept in one encrypted history on your own PC.</p>

<p align="center">
  <a href="https://github.com/Crequency/Arpeggio/releases/latest"><b>Download latest</b></a> ·
  <a href="#core-features">Features</a> ·
  <a href="#build-and-run">Build</a> ·
  <a href="./docs/INSTALLER.en.md">Installer guide</a> ·
  <a href="./DEV.md">Development</a>
</p>

## Why Arpeggio

- **Native, not a runtime wrapper.** A Windows desktop app built with Rust + Slint; no Electron or WebView shell.
- **Copied — then actually found again.** One global hotkey opens a single panel for search, filters, groups and emoji.
- **Local by default.** History is stored in local SQLite, content is encrypted with AES-256-GCM, and the key lives in Windows Credential Manager. No account and no cloud sync.

## Core features

### 📋 Capture · Copy, kept

- Watches the clipboard and stores text, images, links, code and files in SQLite, compatible with the legacy AES-256-GCM data.
- Consecutive images and text are grouped compactly; the list loads 20 items per page on scroll and has a back-to-top action.

### 🔎 Find · Quick recall

- Global hotkey (default <kbd>Alt</kbd> + <kbd>`</kbd>, rebindable in Settings); <kbd>Alt</kbd> + <kbd>1</kbd>…<kbd>6</kbd> switches groups.
- Search and 7 filter groups; tray icon, hide-on-blur and single instance.
- The main window is draggable; position can be centered, follow the cursor, or remembered.

### ⚡ Act · Act on it

- Context menu: paste, copy, details, note, favorite, pin, open in browser / Explorer, save image, delete; <kbd>Ctrl</kbd> multi-select and bulk delete.
- Auto-paste sends a simulated <kbd>Ctrl</kbd> + <kbd>V</kbd> to the target window, which must accept input.
- The details pane previews text and original images, and highlights code with Slint StyledText.

### 🎨 Personalize · Make it yours

- Six settings tabs covering theme, language (简体中文 / 繁體中文 / English), hotkey recording, clipboard behavior, data management, extensions and about.
- Optional Mica material on Windows 11 (off by default).
- Emoji picker: 1870 emoji, 9 categories, search, a 12-column grid and 6 skin tones.

## Install and first run

[Releases](https://github.com/Crequency/Arpeggio/releases/latest) ships two Windows x64 artifacts:

| File | What it is |
| --- | --- |
| `Arpeggio_<version>_windows_x64-setup.exe` | NSIS installer (recommended): program files, Start menu / desktop shortcuts, uninstall entry and auto-start |
| `Arpeggio_<version>_windows_x64-portable.zip` | Portable ZIP: unzip and run `Arpeggio.exe`; it uses the same `%APPDATA%\Arpeggio` data directory |

The wizard walks through: language selection → **Installation Type** → Welcome → **Additional options** → install directory → install → finish. The finish page ticks **Launch Arpeggio** by default.

**Installation scope in one line:** User Installation (default) installs for the current user only and needs no administrator rights; Global Installation installs for all users and requires administrator approval.

For language selection, changing the installation type, handling a running instance, additional options, auto-start, uninstall, upgrade/reinstall and the legacy Go/Wails notice, see the **[installer guide](./docs/INSTALLER.en.md)**.

After the first launch, press <kbd>Alt</kbd> + <kbd>`</kbd> to open the panel; type to search and use <kbd>Alt</kbd> + <kbd>1</kbd>…<kbd>6</kbd> to switch groups. The hotkey can be re-recorded in Settings.

## Build and run

Requirements: Windows 10/11 x64 and a stable Rust toolchain (MSVC). Windows only for now (`platform.rs` is `cfg(windows)`).

```powershell
git clone https://github.com/Crequency/Arpeggio.git
cd Arpeggio
cargo check -j 4
cargo build --release -j 4
.\target\release\arpeggio.exe
```

During development, isolate the data directory with environment variables instead of pointing at your real `%APPDATA%\Arpeggio`:

```powershell
$env:ARPEGGIO_DATA_DIR = 'D:\some\testdata'
$env:ARPEGGIO_NO_AUTOHIDE = '1'
.\target\debug\arpeggio.exe
```

The self-test reads the configured test data directory and decrypts the first 200 items:

```powershell
& .\target\release\arpeggio.exe --selftest
```

CI builds the NSIS installer on `v*` tags and uploads it to the Release; a local build needs `makensis`. See [DEV.md](./DEV.md) for the installer build command, development conventions, data isolation and rendering / performance checks.

## Data and privacy

- **Local storage.** Clipboard history lives in a SQLite database under `%APPDATA%\Arpeggio`; images and thumbnails use the same data directory. Set `ARPEGGIO_DATA_DIR` to override it.
- **Encryption at rest.** History content is encrypted with AES-256-GCM; the data key is kept in Windows Credential Manager (`arpeggio:dek`, shared with the legacy version).
- **No cloud.** No account, sync or telemetry; clipboard content is not uploaded. The update check only queries the GitHub Releases API: when a newer version exists it shows a notice and opens the Release page, with no automatic download or install.
- **Export and diagnostics.** History can be exported as JSON, or as a diagnostic ZIP. The diagnostic archive contains `settings.json`, runtime logs and system information (hostname, paths, etc.) — review it before sharing.
- **Uninstall keeps your data.** The uninstaller removes only program files, shortcuts, the uninstall entry and an auto-start value that still points at this installation; `%APPDATA%\Arpeggio` is kept.

## Tech stack and layout

| Part | Implementation |
| --- | --- |
| UI | [Slint](./ui/app.slint) 1.19.1; FemtoVG / WGPU over Direct3D 12 by default, with a software fallback |
| App logic | Rust 2021; `src/app.rs` holds state and the Slint bridge |
| Storage and crypto | SQLite (`rusqlite`); AES-256-GCM (`aes-gcm`); the key is stored via `keyring` in Windows Credential Manager |
| System integration | `arboard` clipboard; `windows-sys` for global hotkeys / tray / single instance / window behavior |

- `src/`: `app.rs`, `storage.rs`, `crypto.rs`, `clipboard.rs`, `hotkey.rs`, `platform.rs`, `highlight.rs`, `i18n.rs`, `diagnostics.rs`, `config.rs`, and more.
- `ui/`: `app.slint`, `icons/*.svg`, `emoji-data.json`, `i18n/{zh,zh-TW,en}/LC_MESSAGES/arpeggio.po`, `assets/` app icons.
- `installer/`: NSIS script `arpeggio.nsi`; `.github/workflows/build.yml`: Windows x64 build, portable ZIP and tag Release upload.
- `assets/brand/`: README banner SVG sources, PNGs and the generator (see the [brand README](./assets/brand/README.md)); `assets/readme/`: local language-switch buttons and status badges (see [README assets](./assets/readme/README.md)); `changelog/`: historical release notes (including the old Wails releases).

`main` is the Rust + Slint edition. The old Go/Wails sources were removed; they remain available in git history and the early `changelog/` entries.

## Known limitations

- Windows 10/11 x64 only; `platform.rs` is `cfg(windows)` and there is no macOS / Linux platform layer.
- A local NSIS build needs `makensis`; CI builds the installer and portable ZIP with GitHub Actions on `v*` tags.
- No in-app automatic download yet: the update check only notifies and opens the Release page.
- Auto-paste sends a simulated `Ctrl+V`, so the target window must accept input. Interactive paths such as auto-paste, hotkey recording and window dragging still need manual verification; this repository does not use simulated mouse or keyboard input for validation.

## Contributing and license

There is no standalone `CONTRIBUTING` document yet. Use the repository's Issues / Pull Requests for bug reports and changes; before starting development, read [DEV.md](./DEV.md) — it covers the build, data isolation, rendering and performance checks, and installer testing conventions.

Released under the [Apache License 2.0](./LICENSE).

**More docs:** [Installer guide](./docs/INSTALLER.en.md) · [Development guide](./DEV.md) · [Release notes index](./RELEASE_NOTES.md) · [v0.4.1 release notes](./changelog/release_notes_v0.4.1.md)
