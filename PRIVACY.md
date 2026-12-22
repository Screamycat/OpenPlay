# OpenPlay Privacy Policy

**Last updated:** December 15, 2026

OpenPlay is an open-source, offline-first game library and launcher. Your privacy and local data ownership come first.

## 1. Local-First Data Storage
- Your game library, playtime records, achievements, settings, and artwork are stored locally on your device in an SQLite database.
- OpenPlay does **not** operate telemetry servers, analytics trackers, crash-reporting beacons, or user accounts.

## 2. Optional Google Drive Cloud Sync
If you choose to sign in with Google to enable Cross-Device Cloud Sync:
- **Scopes requested:**
  - `https://www.googleapis.com/auth/drive.file` — used solely to create and sync OpenPlay's own `OpenPlaySync` folder in your Google Drive (library state, custom artwork, themes, plugins, and opted-in save snapshots). OpenPlay cannot read or modify unrelated files in your Google Drive.
  - `https://www.googleapis.com/auth/userinfo.email` — used solely to display the signed-in account email inside OpenPlay's Cloud Sync settings.
- **Direct device-to-Google communication:** OAuth tokens and synced files stay strictly between your devices and your own Google Drive account. No OpenPlay developer or third-party server ever receives your tokens or Drive data.
- **Revoking access:** You can disconnect Google Drive at any time from **OpenPlay → Library Manager → Cloud Sync**, or revoke OpenPlay's access directly in your [Google Account Permissions](https://myaccount.google.com/permissions).

## 3. Optional Third-Party Metadata & Store Integrations
When you optionally connect storefronts or metadata providers (such as Steam, IGDB, SteamGridDB, HowLongToBeat, or RetroAchievements), requests are made directly from your device to those services using your own credentials or API keys stored locally.

## 4. Contact
Questions or privacy inquiries can be directed to **screamys.cat@gmail.com** or via [GitHub Issues](https://github.com/Screamycat/OpenPlay/issues).
