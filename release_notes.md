A polish and bugfix release for **OpenPlay** across Windows, Linux, and Android — adding built-in **Activity & Error Logs**, **Vertical Phone Portrait Mode**, improved **Steam local library detection** via `packageinfo.vdf`, and fixes for **Local PC vs. Android/Console platform badges** and **YouTube trailer playback (Error 153)**.

## What's Changed Since `v1.2.1`

### Added
- **Built-in Activity & Error Logs (`app_log.rs`)**: Rolling 300-entry JSONL activity & error log (`logs/activity.jsonl`) with automatic redaction of OAuth tokens and secrets. Viewable in a collapsible **Activity & Error Logs** section under **Settings → About OpenPlay** (with All/Errors filter, Copy, and Clear), plus 1-click access from errored tasks in the background task pill.
- **Vertical Phone Portrait Mode (`< 640px`)**: Full-screen 3-column Cover Grid with tap-to-open Game Details drill-down (`← Library` back bar + Android back-gesture support), streamlined single-row Top Bar, Achievements Hub in the slide-out drawer, and horizontal scrollable tab bars in Settings, Library Manager, and Edit Game modals.
- **Privacy Policy (`PRIVACY.md`)**: Documented OpenPlay's offline-first design and Google Drive `drive.file` scope handling for Google Cloud OAuth Production compliance.

### Improved
- **Steam Local Library Scanner (`packageinfo.vdf` + Batch Store Resolution)**: Now reads owned Steam App IDs directly from `appcache/packageinfo.vdf` alongside `localconfig.vdf` play history so newly purchased games appear immediately (even with 0 playtime or private profiles), and batch-resolves game titles via `IStoreBrowseService/GetItems/v1` while excluding demos, DLCs, and tools.

### Fixed
- **Local PC vs. Android / Console Platform Badges**: Prevented sibling merging (`merger.ts`) from overwriting a Local PC game's `platforms` array with `"Android"` or `"Nintendo Switch"`, and tightened `createBadgeForGame` (`GameDetails.tsx`) so Local PC games (e.g., *Hollow Knight*, *Silksong*, *Cuphead*) keep their **`LOCAL PC`** badge alongside separate **`ANDROID`**, **`SWITCH`**, **`STEAM`**, and **`XBOX`** sibling badges.
- **YouTube Embedded Trailer Playback (Error 153)**: Added Electron `webRequest` Referer header (`https://openplay.app/`), `strict-origin-when-cross-origin` referrer policies across trailer iframes, and `youtube-nocookie.com` embeds in Console Mode.

## Downloads

| Platform | Recommended Download | Other Formats |
| :--- | :--- | :--- |
| **Windows (x64)** | `OpenPlay-Setup-1.2.2-win-x64.exe` | `OpenPlay-Update-1.2.2-win-x64.zip` *(portable / updater)* |
| **Linux (x64)** | `OpenPlay-Setup-1.2.2-linux-x64.bin` | `OpenPlay-1.2.2-linux-x64.AppImage` · `OpenPlay-1.2.2-linux-x64.deb` · `OpenPlay-Update-1.2.2-linux-x64.zip` |
| **Android (arm64)** | `OpenPlay-1.2.2-android-arm64.apk` | Android 10 (API 29) and newer |

> **Linux `.bin` quick start:** `chmod +x OpenPlay-Setup-1.2.2-linux-x64.bin && ./OpenPlay-Setup-1.2.2-linux-x64.bin`

**Full Changelog**: https://github.com/Screamycat/OpenPlay/compare/v1.2.1...v1.2.2
