# Development (Rust + Slint)

## Requirements

- Rust stable / cargo (tested with Rust 1.100.1, Windows 11 x64, MSVC).
- Windows (platform layer is `cfg(windows)`).

## Commands

```powershell
cargo check -j 4
cargo build -j 4
cargo build --release -j 4
cargo fmt --all
```

Always keep CPU usage low: use `-j 4` and BelowNormal priority for long builds.

## Data isolation

Never point tests at `%APPDATA%\Arpeggio`. Copy it to a root under `.meta` and set:

```powershell
$env:ARPEGGIO_DATA_DIR = 'D:\Projects\.meta\crequency\arpeggio\testdata-rs'
$env:ARPEGGIO_NO_AUTOHIDE = '1'
.\target\debug\arpeggio.exe
```

The Windows DEK is read from Credential Manager target `arpeggio:dek` (the key used by the old Go version); the app never overwrites it.

## Self-test

```powershell
$env:ARPEGGIO_DATA_DIR = '...\testdata-rs'
& .\target\release\arpeggio.exe --selftest
```

Expected tail: `content_ok=200 content_fail=0` and `total=1075 listed=200` on the copied production DB.

## Development/visual hooks

- `ARPEGGIO_START_PAGE=emoji|settings|menu|detail-image|detail-code|export-diagnostics`
- `ARPEGGIO_SETTINGS_TAB=0..5`
- `ARPEGGIO_CHECK_UPDATE=1` with settings page to trigger the update check
- `ARPEGGIO_NO_THUMBS=1` disables thumbnails

Screenshot helper lives outside the repo in `.meta/crequency/arpeggio/capture_window.ps1` (Windows `PrintWindow` can be flaky; use flag 0 or a fresh capture if black).

## What is implemented

Content: `clipboard`, `hotkey`, `platform`, `tray`, settings, i18n, syntax highlight, image detail, file thumbnail, emoji skin tones, diagnostics ZIP, update check, single instance, window drag / position.

## Removed in this branch

Old Go/Wails sources (`app.go`, `main.go`, `internal/`, `frontend/`, `wails.json`, `assets/`, `scripts/`, `build/`), replaced by `src/` + `ui/` and Rust Windows CI (`.github/workflows/build.yml`). Historical release notes stay under `changelog/`.

## Limitations / next

Windows-only. CI builds a NSIS installer; no download/replace update; no macOS/Linux platform layer.

## NSIS installer

```powershell
Set-Location installer
makensis /DAPP_VERSION=0.1.2 arpeggio.nsi
```

Output: `..\Arpeggio_0.1.2_windows_x64-setup.exe`. `TEST_MODE` compiles without shortcuts/registry writes; `OUTFILE` overrides the output path.
