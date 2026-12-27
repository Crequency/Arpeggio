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

Never point tests at `%APPDATA%\Arpeggio`. Copy it to an isolated temporary directory and set:

```powershell
$env:ARPEGGIO_DATA_DIR = (Join-Path $env:TEMP 'arpeggio-testdata')
$env:ARPEGGIO_NO_AUTOHIDE = '1'
.\target\debug\arpeggio.exe
```

The Windows DEK is read from Credential Manager target `arpeggio:dek` (the key used by the old Go version); the app never overwrites it.

## Self-test

```powershell
$env:ARPEGGIO_DATA_DIR = (Join-Path $env:TEMP 'arpeggio-testdata')
& .\target\release\arpeggio.exe --selftest
```

Expected tail: `content_ok=200 content_fail=0` when run against a populated test database; listed counts depend on the data.

## Development/visual hooks

- `ARPEGGIO_START_PAGE=emoji|settings|menu|detail-image|detail-code|export-diagnostics`
- `ARPEGGIO_SETTINGS_TAB=0..5`
- `ARPEGGIO_CHECK_UPDATE=1` with settings page to trigger the update check
- `ARPEGGIO_NO_THUMBS=1` disables thumbnails
- `ARPEGGIO_PERF=1` writes an opt-in timing trace to `perf.csv` in the selected data directory. Use an isolated directory. Each launch replaces the previous trace.

Trace rows contain the event name, monotonic start time and duration in microseconds. The bounded writer can drop events under load. Sort by start time for parallel work. The `render` event spans Slint rendering callbacks and does not measure compositor presentation. A `snapshot_hit` marks reuse of the loaded query on a warm show. Compare with tracing disabled for idle CPU and memory measurements.

## Windows rendering and latency checks

The default requests FemtoVG via WGPU and Direct3D 12 for transparent composition. For comparisons set `SLINT_BACKEND=winit-femtovg` (OpenGL) or `SLINT_BACKEND=winit-software` before launch. Unset the variable to restore automatic selection. Device or backend selection errors trigger a fallback attempt. A later surface or window creation failure can still require an explicit override.

`src/gpu.rs` supplies the same instance and device to Slint through `unstable-wgpu-30`. Keep Slint on the 1.19 line until the WGPU API and transparent swapchain defaults have been checked on a newer version. The `dx12_init` span covers instance, adapter and device setup through backend selection. Window creation and first pipeline compilation follow separately. DX12 reserves space for 8,192 simultaneous non-sampler bindings. The manual WGPU allocation hint sets 2–4 MiB block sizes for small resources. This is not a limit on total GPU memory. This budget is independent of the thumbnail byte budget. Exercise image-heavy pages when changing it.

During silent DX12 startup, immediately before the offscreen pass, a single out-of-client WM_MOUSEMOVE on the hidden app window primes winit 0.30's lazy keyboard-layout cache through update_modifiers. This does not reposition the pointer or send a keystroke. Check this path against winit's Windows keyboard implementation after upgrades. Compare warm_modifiers and wm_setfocus with show_map in the trace. WM_ACTIVATE includes WM_SETFOCUS, and show_map can include both the synchronous initial render and activation. Do not sum nested spans.

The client surface translates 12 logical pixels and fades over 80 ms. The selection outline follows content geometry over 95 ms. Both respect the Windows client-area animation preference at show time. A second toggle reverses dismissal. Paste bypasses the exit delay so the target can receive focus immediately. Verify grouped text, mixed heights, image columns, key repeat, quick reversal and focus loss when changing the transition.

On the first show request Slint sets logical focus on the search field just before window mapping. Later opens rely on the post-map focus call. The prepare_search span measures this step inside show_prepare. Input method resources stay out of the silent startup path. The shared emoji catalog is initialized on first use. Verify that the native window remains hidden during warmup, typing triggers a query after the first and subsequent shows, and idle CPU remains low. Image cards use the same geometry as the selection ring and share a cached surface per grid row. Subsequent thumbnail completions update only the corresponding card in the detached window model. Compact text rows use their fixed 52 px logical height for positioning and never participate in thumbnail scheduling. Measure the cost of rebuilding a chunk when thumbnails arrive as well as steady scrolling.

Silent startup schedules one empty offscreen render after 40 ms. The UI thread performs this work and drops the pixel buffer. It skips the warmup if the panel has already opened or a backend was specified explicitly. The trace records this as `gpu_warmup`, including a nested `render`. Measure an immediate hotkey and a hotkey after warmup separately. Also time direct launch from process creation.

For a scroll trace, compare intervals between consecutive `render` starts over the same input window and count `model` events. Each nested `model_reset` indicates a full replacement. An overlapping scroll can preserve the existing rows, but a layout or flag refresh still needs a replacement. On DX12 the next wheel step is queued after rendering. The timer also covers occlusion. Check that wheel events stop after hiding and that the fallback software path works without a notifier.

Sample window message latency separately to include driver stalls outside the callbacks. Keep the display refresh rate, data mix and window size fixed.

### Hidden resource lifetime

A one-shot timer runs after two seconds continuously hidden. Showing the window stops it. The timer releases the Slint list model, detail text and extra thumbnails. It retains the query and geometry, up to 2 MiB of thumbnails prioritized for the expected reopening viewport and the initialized DX12 device. A single offscreen draw on the default DX12 path resolves lazy layer changes. Device polling does not wait on a fence. A snapshot can still require a readback. The timer never runs continuously.

Check `hidden_release` in the timing trace and `gpu_memory` in the diagnostic log with tracing enabled. WGPU reports live allocations and reserved blocks in bytes. These exclude driver and compositor allocations. Measure process working set, private commit and Windows GPU Process Memory counters separately. Check short toggles, a hide longer than two seconds and a show after the 30-second query cache expires.

### Desktop pacing

The default DX12 wheel path invalidates the client area after moving the viewport so a normal WM_PAINT can run without another Slint timer interval. The swapchain still uses vertical sync. Compare timestamp gaps between distinct lists captured from the same test window via Windows Graphics Capture, with the same refresh rate, DPI, input sequence and data. Use an isolated database. Record the capture rate and inter-frame gaps separately from render callback durations.

Use a separate `PrintWindow` helper for screenshots (not shipped in this repository; Windows `PrintWindow` can be flaky, so use flag 0 or a fresh capture if black).

## What is implemented

Content: `clipboard`, `hotkey`, `platform`, `tray`, settings, i18n, syntax highlight, image detail, file thumbnail, emoji skin tones, diagnostics ZIP, update check, single instance, window drag / position.

## Removed in this branch

Old Go/Wails sources (`app.go`, `main.go`, `internal/`, `frontend/`, `wails.json`, `assets/`, `scripts/`, `build/`), replaced by `src/` + `ui/` and Rust Windows CI (`.github/workflows/build.yml`). Historical release notes stay under `changelog/`.

## Limitations / next

Windows-only. CI builds a NSIS installer; no download/replace update; no macOS/Linux platform layer.

## NSIS installer

NSIS 3.x (tested with 3.13, Unicode makensis) is required. `MultiUser.nsh` is not used; elevation is handled explicitly (see below).

```powershell
Set-Location installer
makensis /V3 /DAPP_VERSION=0.4.1 arpeggio.nsi
# -> ..\Arpeggio_0.4.1_windows_x64-setup.exe
```

CI (`.github/workflows/build.yml`) runs the same `makensis /DAPP_VERSION=$env:VERSION arpeggio.nsi` from `installer/`, so the artifact name stays `Arpeggio_<version>_windows_x64-setup.exe`. `APP_VERSION` is the tag version (Cargo.toml / Cargo.lock); the script default is `0.4.1`. `OUTFILE` overrides the path. The non-test 0.2.1 build measured 10,313,134 bytes (~9.83 MiB with the 22.7 MB release exe), 6 installer pages + 2 uninstall pages, 7 language tables.

### Flow and localization

1. `.onInit` shows the standard MUI language dialog (`MUI_LANGDLL_DISPLAY` with `MUI_LANGDLL_ALWAYSSHOW`) before any page. The LangDLL list is overridden once to show 简体中文, English, 日本語, 한국어, Français, Deutsch, Español in that order; all seven are inserted with `MUI_LANGUAGE`. `English` is inserted first: when no dialog is shown (silent install) NSIS matches the system language against the seven and falls back to the first inserted language (English) when the system language is not among them. The last choice is stored in `HKCU\Software\Arpeggio\Installer\Language` and used to preselect the dialog next time (MUI's `MUI_LANGDLL_SAVELANGUAGE` writes it on install). Because no language exists before the choice, the LangDLL dialog title/prompt itself stays MUI's default English ("Installer Language" / "Please select a language."); the list shows native language names.
2. **Installation Type** (`Page custom`): `User Installation` or `Global Installation`. Both NSIS registry scopes are checked at `.onInit` (HKCU and HKLM; under `SetRegView 64` on x64), reading `InstallMode` plus `InstallLocation` / `UninstallString` and key presence as fallbacks:
   - one existing scope → `$InstallMode` is forced to that scope, both radio buttons are disabled (the existing one stays selected) and the page shows the localized "already installed here" text with the installed path(s);
   - both scopes already installed → both radios are disabled, the page lists both paths, and continuing uses the user scope (global is left in place); **Change installation type…** removes both before unlocking;
   - while locked, `InstallTypePageLeave` deliberately does not read the disabled radios. After a successful Change the lock is cleared, the radio controls are enabled, the button is hidden, and the leave callback reads the newly selected radio as usual;
   - **Change installation type…** is shown only while an existing NSIS installation is detected. It asks a localized Yes/No confirmation, closes a running instance if needed, runs the existing `Uninstall.exe /S` and waits while polling the uninstall registry until it is gone (plus the scope's exe/uninstaller files, 60 s timeout). A Global uninstaller started by a non-elevated installer raises its own UAC prompt; that path is handled by the same polling loop. On success the installer stays open, shows "removed — choose a type" and lets the user pick a scope and continue. Missing uninstaller, a failed/timed-out uninstall or a cancelled UAC prompt leaves the lock in place and lets the user retry. User data in `%APPDATA%\Arpeggio` is not touched by the uninstaller.
   - Uninstall file removal is retried: the uninstaller deletes the three known files and calls RMDir, then if any of them still exists sleeps 250 ms and retries up to 40 times (10 s). This covers a scanner/indexer briefly holding a just-written exe (observed during review: a `Delete` of `Uninstall.exe` intermittently failed, leaving the folder and making Change wait for a file that would never disappear). Once the uninstall registry value, `Arpeggio.exe` and `install-scope.txt` are gone, `WaitForUninstallGone` also checks whether only `Uninstall.exe` remains; it then tries to delete that leftover itself and RMDir before reporting success (the uninstaller has already passed its delete stage at that point).
3. **Running Arpeggio**: before leaving Installation Type and again at the start of the install section (the latter also covers the elevated relaunch, which skips the type page) the installer looks for the app's main window through `FindWindow("Window Class", "Arpeggio")` — the same class/title the app's own single-instance code uses. If found, a localized Yes/No prompt (`AppRunningPrompt`) says it must be closed: Yes terminates exactly the PID that owns that window (`OpenProcess` + `TerminateProcess`) and waits up to 5 s for the window to disappear; No aborts the page leave / install. Failure to close shows `AppRunningCloseFailed`. In silent mode (`/S`) there is no MessageBox: the instance is closed automatically and a failure aborts with a non-zero exit code instead. The uninstaller runs the same check in `un.onInit` **after** its elevation logic, so Change-triggered uninstalls, direct `Uninstall.exe` runs and silent uninstalls behave the same way.
4. **Welcome** (skipped only in the elevated relaunch), **Additional options** (three checkboxes: Start menu default ON, desktop default OFF, auto-start default OFF), Directory, InstFiles, Finish. Uninstaller: confirm, instfiles.
5. Optional-section state lives in `$OptStartMenu` / `$OptDesktop` / `$OptAutoStart`; defaults are set in `.onInit` before the dialog, the options page only writes the checkbox state back on leave. The main section is `SectionIn RO`, so unticking options can never cancel the install.

All custom UI strings are `LangString` definitions: 26 names × 7 languages = 182 lines (InstallType*, InstalledHere, InstallTypeChange*, AppRunning*, Legacy*, Options*, Option*, ElevationFailed*). Built-in page/button text comes from NSIS's own translated language files (`MUI_LANGUAGE`). Add a string in one language → add all seven; English must always exist. A quick sanity check:

```js
// paste into a JS REPL with the .nsi text in t
const ids = new Map();
for (const m of t.matchAll(/^LangString\s+(\S+)\s+${LANG_(\w+)\}/gm)) (ids.get(m[1]) ?? ids.set(m[1], new Set()).get(m[1])).add(m[2]);
for (const [id, langs] of ids) if (langs.size !== 7) console.log('incomplete', id, [...langs]);
```

### Scope, elevation, registry

- `RequestExecutionLevel user` — the installer never auto-elevates. On leaving Installation Type, `Global Installation` checks `shell32::IsUserAnAdmin`; if not elevated it runs `ExecShell "runas" "$EXEPATH" "/arpeggio-elevated=1 /arpeggio-lang=$LANGUAGE"` and `Quit`. The elevated instance parses those switches, skips the language dialog and the type page (`$RelaunchFromUser`), keeps `$InstallMode=global`, skips **Welcome** via `MUI_PAGE_CUSTOMFUNCTION_PRE`, and continues at the options page. `ExecShell` errors (e.g. UAC cancelled) show `$(ElevationFailed)` and `Abort` on the page leave so the installer stays open. User installs never relaunch. If the process is already elevated, Global simply continues.
- Defaults: User `$LOCALAPPDATA\Programs\Arpeggio`; Global `$PROGRAMFILES64\Arpeggio` on x64 (`${RunningX64}`) else `$PROGRAMFILES\Arpeggio`. Same-scope upgrades read the previous `InstallLocation` from that scope's uninstall key and reuse it. After a successful Change the old install keys are gone, so `ApplyInstallMode` falls back to the default path for the newly chosen scope.
- `$INSTDIR\install-scope.txt` contains `user` or `global`. The uninstaller reads it in `un.onInit` to pick `SetShellVarContext current|all`, the registry root and shortcuts. Fallback if missing: `HKLM ...\Uninstall\Arpeggio\InstallLocation == $INSTDIR` → global, else user.
- Registry (64-bit view via `SetRegView 64` on x64): User → `HKCU\Software\Arpeggio` (InstallDir, InstallMode) and `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio` (DisplayName, DisplayVersion, Publisher, InstallLocation, DisplayIcon, UninstallString, QuietUninstallString, InstallMode, NoModify, NoRepair). Global → the same values under `HKLM\Software\Arpeggio` and `HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\Arpeggio`.
- Shortcuts: User → current-user `$SMPROGRAMS\Arpeggio\{Arpeggio,Uninstall Arpeggio}.lnk` and `$DESKTOP\Arpeggio.lnk`; Global → the all-users equivalents. Unchecked options delete only this scope's shortcuts (desktop deletion is skipped while the other scope still has an installation, because the desktop is shared).
- Uninstaller elevation: the uninstaller inherits `RequestExecutionLevel user`. For Global, `un.onInit` reads the scope and, when not elevated, runs `ExecShell "runas" "$INSTDIR\Uninstall.exe" "/arpeggio-elevated=1"` (plus ` /S` when started with `/S`) then `Quit`; a process that already has `/arpeggio-elevated=1` but is still not elevated shows `$(ElevationFailedUninstall)` and quits instead of looping. User uninstall needs no rights.
- Existing-install lock replaces the old other-scope warning. A legacy Go/Wails install (`HKLM\...\Uninstall\DynesshelyArpeggio`, fallback WOW6432Node/HKCU, fallback `$PROGRAMFILES64\Dynesshely\Arpeggio\Arpeggio.exe`) still gets a warning only (`WarnLegacyInstall`). Upgrading from an older NSIS script may leave a shortcut file at `$SMPROGRAMS\Arpeggio.lnk`; the install section deletes that file before creating our `Arpeggio\` folder.

### Startup entry (shared with the app)

- The app's `apply_auto_start` writes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `Arpeggio` = `"<current exe>"`; `settings.autoStart` defaults to false.
- Since this change the app also reads that value back at startup (`app.rs::auto_start_state_for_current_exe`): it updates `settings.auto_start` only when `RegGetValueW` succeeds or returns `ERROR_FILE_NOT_FOUND` (i.e. a definite yes/no) and the quoted path matches the current exe case-insensitively (ASCII); other registry errors leave the old settings untouched and do not save.
- Installer: ticked → `WriteRegStr HKCU ...Run "Arpeggio" '"$INSTDIR\Arpeggio.exe"'` — the same quoted form, in **both** scopes. Unticked → remove only when the current value equals the quoted current exe, or (same-scope upgrade that moved the directory) the quoted exe under the previous `InstallLocation`. Never touches a value pointing at another installation. Uninstall removes the value only when it equals `"$INSTDIR\Arpeggio.exe"`.
- Global deliberately writes HKCU Run, not HKLM: the app's own toggle only handles HKCU, and `InstallMode` Global autostart then means the Windows account that approved/ran the installer (with normal same-account UAC consent this is the installing user). HKLM Run would require app-side elevation-aware writing and would strand an entry the app cannot remove. This is the documented, minimal compatible choice.

### Testing in isolation (no real install)

`TEST_MODE` is compile-time only. It maps registry writes to `HKCU\Software\ArpeggioInstallerTest\{User,Global}\...` (`Shared\Run`, `Shared\InstallerLanguage`), `$INSTDIR` to `<TEST_ROOT>\user\Programs\Arpeggio` or `<TEST_ROOT>\global\Program Files\Arpeggio`, shortcuts to `<TEST_ROOT>\<mode>\Desktop` / `Start Menu\Programs` through `$DesktopDir` / `$StartMenuDir` (the builtin `$DESKTOP`/`$SMPROGRAMS` are read-only, hence the variables), disables the elevation relaunch and legacy detection, and enables the silent switches `/mode=user|global`, `/startmenu=0|1`, `/desktop=0|1`, `/autostart=0|1` (plus `/lang=<LCID>`). `TEST_MODE` also uses a distinct window class/title (`ArpeggioInstallerTest Window Class` / `ArpeggioInstallerTest`) for the running-instance check, instead of the production `Window Class` / `Arpeggio`, so a test run can never detect or terminate a real running Arpeggio instance. TEST_MODE-only switches: `/test-ignore-lock=1` (allows seeding a dual-scope state by ignoring the lock), `/test-change-to=user|global` (drives the same Change core silently: uninstall existing scope(s), then install the chosen one), `/test-wait-ms=<ms>` (shorten the uninstall wait for timeout tests). Evidence files written into `TEST_ROOT`: `last-install.txt` (now also `existing_user/global`, `existing_mode`, `locked`, recorded `InstallMode` values, `ui_radios_enabled`, `ui_change_visible`), `last-uninstall.txt`, `lang-probe-<LCID>.txt` (two lines: the existing fields plus a second line for the new strings, UTF-16LE via `FileWriteUTF16LE`) and `last-change.txt`.

```powershell
$meta = Join-Path $env:TEMP 'arpeggio-installer-test'
Set-Location installer
makensis /V3 /DAPP_VERSION=0.4.1 /DTEST_MODE=1 /DOUTFILE="$meta\Arpeggio_0.4.1_test-setup.exe" arpeggio.nsi
& "$meta\test-installer.ps1"   # 283 checks, exit 0 = all passed
```

NSIS runs the uninstaller from a temp copy (`%TEMP%\~nsuN.tmp\Un.exe`), so the launched `Uninstall.exe` exits before deletion finishes; the harness waits for the scope's uninstall registry key and directory to disappear (and logs `POLLTIMEOUT` with leftovers on timeout). Change invocations in the harness use a 90 s watchdog because the product's internal wait is 60 s; other installs keep 30 s.

The harness only touches `TEST_ROOT` and `HKCU\Software\ArpeggioInstallerTest`; it never runs the non-test installer or the legacy uninstaller. Besides the previous coverage (three default flags, all options on, upgrade to defaults, Start menu off, Global test scope, dual-scope ordering, all seven languages resolving their LangStrings at runtime, uninstall cleanup), it checks: user/global/both lock detection (including that `/mode=` cannot override a lock and that both radios would be disabled with Change visible), Change user→global, global→user, both→user, Change failure with a missing uninstaller then a successful retry, Change timeout via a no-op uninstaller and `/test-wait-ms=1500`, and silent auto-close of a fake main window during install, uninstaller and Change (a watchdog fails the check instead of hanging if a MessageBox appeared in silent mode). Before/after snapshots of the real HKCU/HKLM Arpeggio keys, the Run value, the real install directories, the legacy paths and the real main-window state must be unchanged. The test window helper (`fake-arpeggio-window.exe`) and no-op uninstaller (`fake-noop-uninstaller.exe`) are compiled from their `.cs` files in the local test harness. Clean up test state afterwards with `Remove-Item -Recurse 'HKCU:\Software\ArpeggioInstallerTest'` and delete `TEST_ROOT\sandbox` (and `TEST_ROOT\evidence` for the copied logs). `TEST_MODE` builds warn that `CheckAdmin`/`un.CheckAdmin` are unreferenced (expected). The normal build compiles without warnings.

Not covered by automated tests (manual acceptance; this repo does not simulate mouse/keyboard input): visually inspecting the language dialog order/preselect, actual page layout/disabled-radio rendering for all 7 languages, human click-through of the Yes/No confirmations and UAC consent/cancel paths, and the real Start menu/desktop/auto-start results on a real account. The real installer was not run against the existing installation.
