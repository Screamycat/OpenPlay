A major cross-platform milestone for **OpenPlay** — introducing native **Android (`arm64-v8a`)** support, **Google Drive Cloud Sync**, **Multi-Runner & OS-Aware Play Actions**, **Nintendo Switch 2 (Experimental)** emulation presets, **Editable Console Profiles**, and sweeping Console Mode & performance improvements across Windows, Linux, and Android.

## What's Changed Since `v1.1.0`

### Added
- **Native Android App (`arm64-v8a`, Android 10 / API 29+)**:
  - Shared Rust core compiled via JNI (`libopenplay_lib.so`) with full local SQLite database, ROM scanner, artwork caching, and playtime tracking.
  - **Dual-Screen Handheld Companion Display**: Live companion art & animated title showcase on secondary handheld screens (e.g., AYN Thor), with automatic Console Mode entry and handheld dimming when docked to an external TV/HDMI display.
  - **Controller Guide-Button System Overlay**: Optional Accessibility overlay service for quick-switching apps, virtual pointer control, returning to Console Mode without replaying boot animations, and closing background apps.
  - **Android App & Steam Runner Integration**: Launch native Android games, DroidDeck / GameHub Steam & custom PC titles, and Android standalone emulators directly from your unified library.
- **Direct Google Drive Cloud Sync**: Native OAuth 2.0 + PKCE Google Drive sync backend alongside existing folder-based Multi-Leader CRDT sync, keeping playtime, completion status, custom artwork, themes, and saves in sync across Windows, Linux, and Android.
- **OS-Aware Multi-Runner Play Actions**: Configure multiple emulators or native runners for the same console/game (e.g., Eden + Peanuts Native for Switch) under one unified game entry & shared playtime counter, with OS-scoped actions (`Windows` / `Linux` / `Android`) and 1-tap Android app picking.
- **Nintendo Switch 2 Support (Experimental)**: Dedicated Switch 2 platform badge, `.nup` base-game scanning, experimental emulator presets (including BananaNative), and native port binary launch support under `Emulation`.
- **Edit Console & ROMs Path**: Pencil **Edit** button on every configured console card in **Library Manager → Emulators & Consoles** (Desktop & Android) that jumps straight to the ROMs Directory step and automatically updates linked Play Action paths in-place on rescan.
- **Default Console Home Layout Setting**: Choose whether Console Mode opens directly into **Carousel** or **Grid** view first.

### Improved
- **Console Mode Performance & Thermals**: Memoized cards with progressive batch rendering on Android, single-card animated video playback, hardware-decoded `.webm` hero transitions without black flashes, and clean audio/WebView suspension when backgrounded.
- **ROM Relinker & Platform Attribution**: Tightened emulator ROM matching and added automatic database repair so emulated retro titles stay cleanly separated from PC/Xbox releases of the same name without losing playtime history.
- **In-App Updater**: Added Android `.apk` release asset detection alongside Windows and Linux payloads.

### Fixed
- **Android Controller Focus & Audio**: Suppressed washed-out system focus highlights and stray Chromium focus rings in controller mode, boosted Console Mode UI audio volume, and cut off background audio immediately when closing or switching away from OpenPlay.
- **Edit Game Modal Freshness**: Always loads fresh game records from SQLite when opening Edit Game so newly attached Play Actions appear immediately.

## Downloads

| Platform | Recommended Download | Other Formats |
| :--- | :--- | :--- |
| **Windows (x64)** | `OpenPlay-Setup-1.2.0-win-x64.exe` | `OpenPlay-Update-1.2.0-win-x64.zip` *(portable / updater)* |
| **Linux (x64)** | `OpenPlay-Setup-1.2.0-linux-x64.bin` | `OpenPlay-1.2.0-linux-x64.AppImage` · `OpenPlay-1.2.0-linux-x64.deb` · `OpenPlay-Update-1.2.0-linux-x64.zip` |
| **Android (arm64)** | `OpenPlay-1.2.0-android-arm64.apk` | Android 10 (API 29) and newer |

> **Linux `.bin` quick start:** `chmod +x OpenPlay-Setup-1.2.0-linux-x64.bin && ./OpenPlay-Setup-1.2.0-linux-x64.bin`

**Full Changelog**: https://github.com/Screamycat/OpenPlay/compare/v1.1.0...v1.2.0
