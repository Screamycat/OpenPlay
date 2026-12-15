A quality-of-life and bugfix release for **OpenPlay** addressing community feedback (#1) — fixing broken Theme Manager images on Windows, eliminating Split View layout clipping on 1440×900 and smaller monitors, and introducing theme-bound **Interface Scale** and **Game Details Panel Width** customization under **Settings → Appearance**.

## What's Changed Since `v1.2.0`

### Added
- **Theme-Bound Interface Scale (`Auto` / Manual Zoom)**: Automatically scales desktop UI density on smaller monitors (`< 1680px`, e.g. 1440×900, 1366×768) while keeping 1080p+ at native 100%, or lets you pick a manual scale (`80%`, `90%`, `100%`, `110%`, `125%`) under **Settings → Appearance → Layout & Sizing**. Automatically suspends to `100%` inside Console Mode.
- **Theme-Bound Game Details Panel Width (%)**: Adjust the Split View details pane width (`35%`–`68%`) directly from **Settings → Appearance → Layout & Sizing** or **Themes Manager → Theme Settings**.

### Improved
- **Container-Aware Responsive Game Details & HowLongToBeat**: Converted `GameDetails` and `HowLongToBeatWidget` from viewport media queries to CSS Container Queries (`@container`), eliminating left-edge clipping, multi-line bottom-bar wrapping, and `"Completionist"` card overflow on 1440×900 displays and arbitrary custom split widths.

### Fixed
- **Theme Manager Broken Images on Windows (#1)**:
  - Fixed bundled theme discovery in Electron `extraResources` (`resources/themes/`) so built-in theme icons and preview screenshots always resolve to absolute paths instead of relative paths.
  - Scoped Windows drive-path rejection in `resolveImageSrc` / `resolveStaticImageSrc` strictly to non-Windows hosts so local Windows artwork and custom themes load properly.
  - Enforced `image/svg+xml` MIME headers in the `openplay://file/` protocol handler to guard against Windows SVG registry MIME quirks, and added graceful fallback icons on image load failure.

## Downloads

| Platform | Recommended Download | Other Formats |
| :--- | :--- | :--- |
| **Windows (x64)** | `OpenPlay-Setup-1.2.1-win-x64.exe` | `OpenPlay-Update-1.2.1-win-x64.zip` *(portable / updater)* |
| **Linux (x64)** | `OpenPlay-Setup-1.2.1-linux-x64.bin` | `OpenPlay-1.2.1-linux-x64.AppImage` · `OpenPlay-1.2.1-linux-x64.deb` · `OpenPlay-Update-1.2.1-linux-x64.zip` |
| **Android (arm64)** | `OpenPlay-1.2.1-android-arm64.apk` | Android 10 (API 29) and newer |

> **Linux `.bin` quick start:** `chmod +x OpenPlay-Setup-1.2.1-linux-x64.bin && ./OpenPlay-Setup-1.2.1-linux-x64.bin`

**Full Changelog**: https://github.com/Screamycat/OpenPlay/compare/v1.2.0...v1.2.1
