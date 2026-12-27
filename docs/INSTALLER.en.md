[中文](./INSTALLER.md) | English

# Arpeggio installer guide

Arpeggio uses an NSIS installer on Windows (script: [installer/arpeggio.nsi](../installer/arpeggio.nsi)). The `Arpeggio_<version>_windows_x64-setup.exe` on [Releases](https://github.com/Crequency/Arpeggio/releases/latest) is built and uploaded by CI for `v*` tags; the same build also produces `Arpeggio_<version>_windows_x64-portable.zip`.

Back to [README](../README.en.md) · For development and local builds see [DEV.md](../DEV.md).

## Getting the installer and the flow

- Download the installer or the portable ZIP from [Releases](https://github.com/Crequency/Arpeggio/releases/latest).
- The portable ZIP runs directly after unzipping `Arpeggio.exe`; it uses the same `%APPDATA%\Arpeggio` data directory.
- Installer flow: language selection → **Installation Type** → Welcome → **Additional options** → install directory → install → finish.
- The finish page ticks Launch Arpeggio by default. A silent install (`/S`) shows no finish page and does not launch the app.

A local build needs NSIS 3.x (Unicode `makensis`):

```powershell
Set-Location installer
makensis /V3 /DAPP_VERSION=0.4.1 arpeggio.nsi
# -> ..\Arpeggio_0.4.1_windows_x64-setup.exe
```

`OUTFILE` overrides the output path; CI runs `makensis /DAPP_VERSION=$env:VERSION arpeggio.nsi`. For the installer internals and isolated tests see the “NSIS installer” section of [DEV.md](../DEV.md).

## Languages

- Before any page, the standard MUI language dialog offers 简体中文 / English / 日本語 / 한국어 / Français / Deutsch / Español (seven languages); English is the fallback.
- The last choice is remembered and preselected next time, and the dialog is still shown every time.
- Before a language is chosen, the dialog title and prompt are in English; the list entries use each language's own name.
- Silent installs show no language dialog; a system language outside the seven falls back to English.

## Installation scope

- **User Installation (default)**: installs for the current user only, needs no administrator rights and never prompts for elevation. Files go to `%LOCALAPPDATA%\Programs\Arpeggio`; Start menu / desktop shortcuts, the uninstall registry key (HKCU) and auto-start all use the current-user scope.
- **Global Installation**: installs for all users. It requires administrator approval, so the installer relaunches itself elevated via `runas`; files go to `Program Files\Arpeggio` (the 64-bit Program Files when available); the Start menu and uninstall registry key (HKLM) use the all-users scope. Uninstalling also asks for elevation again.

### Existing installations

- If an NSIS installation is detected (both HKCU and HKLM uninstall keys are checked), the installation type is locked to the existing scope and both radio buttons are disabled, with the installed scope and path shown.
- If both scopes are installed, both entries are disabled and both paths are listed. Continuing upgrades the user scope and keeps the global one; to change the scope, use **Change installation type…** first.
- **Change installation type…** is shown only while an existing installation is detected: after a localized confirmation it runs the existing `Uninstall.exe /S` and waits for completion (if both scopes are installed, both are removed; `%APPDATA%\Arpeggio` configuration and clipboard data are kept). On success the lock is cleared, the button is hidden and the installer stays on the page so a new scope can be chosen. A failed, UAC-cancelled or timed-out (60 s) uninstall keeps the lock and lets the user retry.
- A legacy Go/Wails installation (`C:\Program Files\Dynesshely\Arpeggio`, managed by its own uninstaller) is only reported with a warning and never removed automatically; uninstall it from Settings > Apps first.

## Running Arpeggio

- Before leaving the Installation Type page, before files are written (this also covers the elevated relaunch), and at uninstaller startup, the installer looks for the Arpeggio main window.
- If it is running, a localized Yes/No prompt explains that it must be closed: Yes closes that instance and continues; No stays on the page without installing.
- Silent `/S` installs and uninstalls close it automatically without a MessageBox; a failure shows a localized error and aborts with a non-zero exit code.

## Additional options

- `Create a Start menu shortcut`: **checked** by default.
- `Create a desktop shortcut`: **unchecked** by default.
- `Start Arpeggio automatically when I sign in`: **unchecked** by default.

Unticking an option never cancels the installation.

## Auto-start

- Aligned with the app's `apply_auto_start`: both scopes write the current user's `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `Arpeggio` (the quoted full path of `Arpeggio.exe`); no HKLM Run value is written.
- At startup the app reads this value back and syncs `settings.autoStart` when the value exactly matches the quoted current-exe path, so the installer and the app's settings toggle agree.
- When unchecked, the installer only removes a Run value that still points at this installation (or the previous installation of the same scope).

## Uninstall

- The scope recorded in `$INSTDIR\install-scope.txt` at install time selects which scope's program files, shortcuts, uninstall registry key and Run value (still pointing at this installation) are removed; `%APPDATA%\Arpeggio` user data is kept.
- The desktop shortcut is kept while the other scope still has an installation.

## Upgrade / reinstall

- Same-scope installs overwrite in place and keep the previous directory; unticked shortcuts and auto-start are removed on reinstall.
- An existing installation locks the scope; to switch between User and Global, use **Change installation type…** in the installer, or uninstall the existing version first.

## Related docs

- [README](../README.en.md)
- [Development guide DEV.md](../DEV.md): installer internals, localization, test mode and manual acceptance scope
- [v0.4.1 release notes](../changelog/release_notes_v0.4.1.md)
