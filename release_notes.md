A feature update for **OpenPlay**, expanding the plugin runtime with launch-hook interception, manifest-enforced permissions, richer plugin settings, and Linux controller detection fixes.

## What's Changed Since `v1.0.1`

### Added
- **Plugin Launch Interception & `GameLaunchContext`**: Plugins can now hook into game launches across both Desktop Mode and Console Mode with full resolved launch context (executable, arguments, emulator type, resolved RetroArch core, Flatpak status, and artwork).
- **Manifest-Enforced Plugin Permissions**: Backend permission verification (`plugin_has_permission_in`) ensures plugins only access privileged capabilities explicitly declared in their manifest and enabled by the user.
- **File & Directory Plugin Settings**: Added `file` and `directory` picker setting types (with optional extension filters and descriptions) to the Plugins Manager UI and [`docs/PLUGINS.md`](https://github.com/Screamycat/OpenPlay/blob/main/docs/PLUGINS.md).

### Improved
- **Desktop & Console Launch Flow Parity**: Unified game launch handling across `GameDetails`, `ConsoleGameDetails`, and `App.tsx`.
- **Plugin Runtime API**: Expanded `src/utils/pluginRuntime.ts` and `src/types/plugins.ts` for safer hook execution and setting persistence.

### Fixed
- **Linux Gamepad Detection**: Added `BTN_GAMEPAD` / `BTN_SOUTH` / `BTN_JOYSTICK` capability checks on `/dev/input/js*` and `event*` so mice and virtual pointer devices are no longer misdetected as controllers.

## Downloads

| Platform | Recommended Installer | Other Formats |
| :--- | :--- | :--- |
| **Windows (x64)** | `OpenPlay-Setup-1.1.0-win-x64.exe` | `OpenPlay-Update-1.1.0-win-x64.zip` *(portable / updater)* |
| **Linux (x64)** | `OpenPlay-Setup-1.1.0-linux-x64.bin` | `OpenPlay-1.1.0-linux-x64.AppImage` · `OpenPlay-1.1.0-linux-x64.deb` · `OpenPlay-Update-1.1.0-linux-x64.zip` |

> **Linux `.bin` quick start:** `chmod +x OpenPlay-Setup-1.1.0-linux-x64.bin && ./OpenPlay-Setup-1.1.0-linux-x64.bin`

**Full Changelog**: https://github.com/Screamycat/OpenPlay/compare/v1.0.1...v1.1.0
