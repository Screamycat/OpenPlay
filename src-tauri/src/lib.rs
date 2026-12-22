pub mod app_log;
pub mod autostart;
pub mod cloud_sync;
pub mod daemon;
pub mod db;
pub mod emulator;
pub mod gamepad;
pub mod http;
pub mod launcher;
pub mod metadata;
pub mod models;
pub mod paths;
pub mod plugins;
pub mod saves;
pub mod scanner;
pub mod themes;
#[cfg(target_os = "android")]
pub mod android_jni;

use autostart::AutostartManager;
use db::Database;
use emulator::EmulatorService;
use gamepad::{FsDirectoryListing, FsRootEntry, NativeGamepadSnapshot};
use launcher::GameLauncher;
use metadata::hltb::{HltbData, HltbFetcher};
use metadata::steam::{SteamMetadataFetcher, SteamNewsItem};
use metadata::steamgriddb::{SteamGridDBAsset, SteamGridDBClient, SteamGridDBGameMatch};
use metadata::epic::EpicMetadataFetcher;
use metadata::retroachievements::RetroAchievementsClient;
use metadata::scores::ScoreEnrichmentEngine;
use models::{
    Achievement, AppConfig, BackupInfo, CloudSaveActionResult, CloudSavesOverview, CloudSyncStatus,
    ConfiguredConsole, ConnectedLibraryItem, DiscoveredRom, EmulatorProfile, Game,
    GameAchievementSummary, GameSaveState, GameTrailer, HunterProfile, ImportBackupSummary,
    LibraryIntegration, PeerDeviceInfo, PreLaunchSaveCheck, SyncSummary,
};
use scanner::steam::SteamScanner;
use scanner::epic::EpicScanner;
use scanner::providers::{
    AmazonScanner, BattleNetScanner, EaScanner, GogScanner, GooglePlayScanner, RiotScanner,
    RobloxScanner, UbisoftScanner, XboxScanner,
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
#[cfg(not(target_os = "android"))]
use tauri::{AppHandle, Emitter, Manager, State, Url, WebviewUrl, WebviewWindowBuilder};

#[cfg(target_os = "android")]
#[derive(Clone)]
pub struct AppHandle;

#[cfg(target_os = "android")]
impl AppHandle {
    pub fn emit<S: serde::Serialize + Clone>(&self, _event: &str, _payload: S) -> Result<(), ()> {
        Ok(())
    }
}

#[cfg(not(target_os = "android"))]
struct AppState {
    db: Arc<Database>,
    native_gamepad: Arc<std::sync::Mutex<NativeGamepadSnapshot>>,
}

pub fn is_local_filesystem_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == r"\\" || trimmed == "//" {
        return false;
    }
    let bytes = trimmed.as_bytes();
    let is_windows_drive = bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes.len() == 2 || bytes[2] == b'\\' || bytes[2] == b'/');
    let is_unc = (trimmed.starts_with(r"\\") || trimmed.starts_with("//")) && trimmed.len() > 3;
    let is_unix_abs = trimmed.starts_with('/') && !trimmed.starts_with("//");

    (is_windows_drive || is_unc || is_unix_abs) && !trimmed.contains("://")
}

pub fn check_game_installation_status(game: &Game) -> bool {
    let src = game.source.trim().to_lowercase();
    let gid = &game.id;

    let is_riot = src == "riot games" || src == "riot" || gid.starts_with("riot_");
    let is_local_manual = src == "manual" || src == "local" || gid.starts_with("local_") || gid.starts_with("manual_");
    let is_emulation = src == "emulation" || gid.starts_with("rom_");

    if is_riot {
        if let Some(ref dir) = game.install_directory {
            if is_local_filesystem_path(dir) && Path::new(dir).exists() {
                if let Ok(mut read) = std::fs::read_dir(dir) {
                    if read.next().is_some() {
                        return true;
                    }
                }
            }
        }
        if gid.contains("teamfighttactics") {
            let lol_dir = Path::new(r"C:\Riot Games\League of Legends");
            if lol_dir.exists() {
                return true;
            }
        }
        return false;
    }

    if is_local_manual {
        // If executable is a protocol or shell app, treat as installed
        if let Some(ref exe) = game.executable_path {
            let trimmed = exe.trim();
            if trimmed.contains("://") || trimmed.to_lowercase().starts_with("shell:appsfolder\\") {
                return true;
            }
            if is_local_filesystem_path(trimmed) && Path::new(trimmed).exists() {
                return true;
            }
            if crate::launcher::resolve_executable_command(trimmed).is_some() {
                return true;
            }
        }

        // Check install_directory
        if let Some(ref dir) = game.install_directory {
            let trimmed = dir.trim();
            if is_local_filesystem_path(trimmed) && Path::new(trimmed).exists() {
                return true;
            }
        }

        return false;
    }

    if is_emulation {
        if let Some(ref rom_path) = game.executable_path {
            let trimmed = rom_path.trim();
            if is_local_filesystem_path(trimmed) {
                return Path::new(trimmed).exists();
            }
        }
        return false;
    }

    // For other storefront/installed games, if marked installed, check if local directory was deleted
    if game.is_installed {
        if let Some(ref dir) = game.install_directory {
            let trimmed = dir.trim();
            if is_local_filesystem_path(trimmed) && !Path::new(trimmed).exists() {
                // If executable exists elsewhere on disk, keep installed
                if let Some(ref exe) = game.executable_path {
                    let trimmed_exe = exe.trim();
                    if (is_local_filesystem_path(trimmed_exe) && Path::new(trimmed_exe).exists())
                        || crate::launcher::resolve_executable_command(trimmed_exe).is_some()
                    {
                        return true;
                    }
                }
                return false;
            }
        } else if let Some(ref exe) = game.executable_path {
            let trimmed_exe = exe.trim();
            if is_local_filesystem_path(trimmed_exe)
                && !Path::new(trimmed_exe).exists()
                && crate::launcher::resolve_executable_command(trimmed_exe).is_none()
            {
                return false;
            }
        }
    } else if let Some(ref exe) = game.executable_path {
        let trimmed_exe = exe.trim();
        if !trimmed_exe.is_empty()
            && ((is_local_filesystem_path(trimmed_exe) && Path::new(trimmed_exe).exists())
                || crate::launcher::resolve_executable_command(trimmed_exe).is_some())
        {
            return true;
        }
    }

    game.is_installed
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GamesPageResponse {
    pub games: Vec<Game>,
    pub total: usize,
    pub has_more: bool,
    pub next_offset: usize,
}

fn repair_games_batch(db: &Database, games: &mut [Game]) {
    let mut updates = Vec::new();
    let mut repaired_count = 0;

    let sync_dir_opt: Option<std::path::PathBuf> = db
        .get_setting("cloud_sync_dir")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .map(std::path::PathBuf::from);

    for game in games.iter_mut() {
        let actual_installed = check_game_installation_status(game);
        if actual_installed != game.is_installed {
            updates.push((game.id.clone(), actual_installed));
            game.is_installed = actual_installed;
        }

        let is_steam = game.source.eq_ignore_ascii_case("Steam");
        let appid = if is_steam { game.source_id.as_deref() } else { None };

        let mut changed_art = false;

        // Resolve or repair cover image if dead Windows path, custom:// scheme, or missing Steam CDN
        let needs_cover_repair = match game.cover_image.as_deref() {
            None => is_steam && appid.is_some(),
            Some(s) => s.starts_with("custom://")
                || (s.len() >= 3 && s.chars().nth(1) == Some(':'))
                || (!s.starts_with("http") && !std::path::Path::new(s).exists()),
        };
        if needs_cover_repair {
            if let Some(ref sdir) = sync_dir_opt {
                if let Some(resolved) = cloud_sync::resolve_peer_artwork(sdir, game.cover_image.as_deref(), appid, "cover") {
                    if game.cover_image.as_deref() != Some(&resolved) {
                        game.cover_image = Some(resolved);
                        changed_art = true;
                    }
                }
            } else if let Some(aid) = appid {
                let cdn = format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900.jpg", aid);
                if game.cover_image.as_deref() != Some(&cdn) {
                    game.cover_image = Some(cdn);
                    changed_art = true;
                }
            }
        }

        // Resolve or repair background image
        let needs_bg_repair = match game.background_image.as_deref() {
            None => is_steam && appid.is_some(),
            Some(s) => s.starts_with("custom://")
                || (s.len() >= 3 && s.chars().nth(1) == Some(':'))
                || (!s.starts_with("http") && !std::path::Path::new(s).exists()),
        };
        if needs_bg_repair {
            if let Some(ref sdir) = sync_dir_opt {
                if let Some(resolved) = cloud_sync::resolve_peer_artwork(sdir, game.background_image.as_deref(), appid, "hero") {
                    if game.background_image.as_deref() != Some(&resolved) {
                        game.background_image = Some(resolved);
                        changed_art = true;
                    }
                }
            } else if let Some(aid) = appid {
                let cdn = format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{}/library_hero.jpg", aid);
                if game.background_image.as_deref() != Some(&cdn) {
                    game.background_image = Some(cdn);
                    changed_art = true;
                }
            }
        }

        // Resolve or repair logo image
        let needs_logo_repair = match game.logo_image.as_deref() {
            None => is_steam && appid.is_some(),
            Some(s) => s.starts_with("custom://")
                || (s.len() >= 3 && s.chars().nth(1) == Some(':'))
                || (!s.starts_with("http") && !std::path::Path::new(s).exists()),
        };
        if needs_logo_repair {
            if let Some(ref sdir) = sync_dir_opt {
                if let Some(resolved) = cloud_sync::resolve_peer_artwork(sdir, game.logo_image.as_deref(), appid, "logo") {
                    if game.logo_image.as_deref() != Some(&resolved) {
                        game.logo_image = Some(resolved);
                        changed_art = true;
                    }
                }
            } else if let Some(aid) = appid {
                let cdn = format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{}/logo.png", aid);
                if game.logo_image.as_deref() != Some(&cdn) {
                    game.logo_image = Some(cdn);
                    changed_art = true;
                }
            }
        }

        // Upgrade heavy animated SteamGridDB WebP/APNG files (up to 49MB compressed / 1.3GB uncompressed RGBA in WebKitGTK)
        // to their lightweight hardware-accelerated .webm streams (~58KB - 2.8MB)
        let upgrade_sgdb_to_webm = |url: &str| -> Option<String> {
            let trimmed = url.trim();
            if !trimmed.contains("steamgriddb.com") {
                return None;
            }
            let file_part = trimmed.rsplit('/').next()?.split('?').next()?;
            let (hash, ext) = file_part.rsplit_once('.')?;
            let ext_lower = ext.to_ascii_lowercase();
            let is_animated_candidate = ext_lower == "webp"
                || matches!(
                    hash,
                    "5164b46830eb9b286b4e6dd514d84d8c"
                        | "1bb6ff4f6f52891ba537ccb13cab09af"
                        | "02b293533a7ab5cb9362b406c8e402fd"
                        | "a14ac55a4f27472c5d894ec1c3c743d2"
                );
            if !is_animated_candidate {
                return None;
            }

            if trimmed.contains("/hero/") {
                Some(format!("https://cdn2.steamgriddb.com/hero_thumb/{}.webm", hash))
            } else if trimmed.contains("/logo/") {
                Some(format!("https://cdn2.steamgriddb.com/logo_thumb/{}.webm", hash))
            } else if trimmed.contains("/grid/") {
                Some(format!("https://cdn2.steamgriddb.com/thumb/{}.webm", hash))
            } else {
                None
            }
        };

        if let Some(ref current) = game.cover_image {
            if let Some(upgraded) = upgrade_sgdb_to_webm(current) {
                game.cover_image = Some(upgraded);
                changed_art = true;
            }
        }
        if let Some(ref current) = game.background_image {
            if let Some(upgraded) = upgrade_sgdb_to_webm(current) {
                game.background_image = Some(upgraded);
                changed_art = true;
            }
        }
        if let Some(ref current) = game.logo_image {
            if let Some(upgraded) = upgrade_sgdb_to_webm(current) {
                game.logo_image = Some(upgraded);
                changed_art = true;
            }
        }

        if changed_art {
            let _ = db.update_game_artwork_paths(
                &game.id,
                game.cover_image.as_deref(),
                game.background_image.as_deref(),
                game.logo_image.as_deref(),
            );
            repaired_count += 1;
        }

        // Repair local games whose size_on_disk was previously recorded as just the executable file size
        if game.is_installed {
            let inst_dir = game
                .install_directory
                .as_deref()
                .map(std::path::Path::new)
                .filter(|p| p.is_dir() && !scanner::local::LocalScanner::is_generic_container_dir(p));
            if let Some(dir) = inst_dir {
                let exe_path = game.executable_path.as_deref().map(std::path::Path::new);
                let exe_bytes = exe_path
                    .filter(|p| p.is_file())
                    .and_then(|p| std::fs::metadata(p).map(|m| m.len()).ok());
                let cur = game.size_on_disk.unwrap_or(0);
                let looks_like_exe_only = cur == 0
                    || (exe_bytes.is_some() && exe_bytes == Some(cur))
                    || cur < 2_000_000;
                if looks_like_exe_only {
                    if let Some(folder_bytes) =
                        scanner::local::LocalScanner::resolve_game_install_size(Some(dir), exe_path)
                    {
                        if folder_bytes > cur {
                            game.size_on_disk = Some(folder_bytes);
                            let _ = db.save_game_exact(game);
                        }
                    }
                }
            }
        }
    }

    if !updates.is_empty() {
        let _ = db.batch_update_game_installed(&updates);
    }

    // Stamp live `needs_update` flag from Steam local manifests (`StateFlags & 2 != 0`)
    let steam_updates = SteamScanner::get_apps_needing_update();
    if !steam_updates.is_empty() {
        for game in games.iter_mut() {
            if game.is_installed && game.source.eq_ignore_ascii_case("steam") {
                let aid = game
                    .source_id
                    .as_deref()
                    .or_else(|| game.id.strip_prefix("steam_"));
                if let Some(id) = aid {
                    game.needs_update = steam_updates.contains(id);
                }
            }
        }
    }

    if repaired_count > 0 {
        eprintln!("[Artwork Engine] Restored and repaired artwork for {} games", repaired_count);
    }
}

pub fn sync_and_get_all_games_core(db: &Database) -> Result<Vec<Game>, String> {
    let mut games = db.get_all_games()?;
    repair_games_batch(db, &mut games);
    Ok(games)
}

pub fn sync_and_get_games_page_core(
    db: &Database,
    limit: usize,
    offset: usize,
    include_heavy_fields: bool,
) -> Result<GamesPageResponse, String> {
    let clamped_limit = limit.clamp(1, 500);
    let total = db.get_games_count()?;
    let mut games = db.get_games_page(clamped_limit, offset, include_heavy_fields)?;
    repair_games_batch(db, &mut games);
    let next_offset = offset.saturating_add(games.len());
    let has_more = next_offset < total;
    Ok(GamesPageResponse {
        games,
        total,
        has_more,
        next_offset,
    })
}

pub fn normalize_title_for_match(title: &str) -> String {
    ScoreEnrichmentEngine::normalize_title(title)
}

/// Checks if two game titles match either by exact alphanumeric normalization or edition-stripped normalization.
pub fn titles_match_for_relink(t1: &str, t2: &str) -> bool {
    let raw1: String = t1.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    let raw2: String = t2.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    if !raw1.is_empty() && raw1 == raw2 {
        return true;
    }
    let norm1 = ScoreEnrichmentEngine::normalize_title(t1);
    let norm2 = ScoreEnrichmentEngine::normalize_title(t2);
    !norm1.is_empty() && norm1 == norm2
}

/// Finds the best existing game candidate to re-link when adding/importing a local executable, manual entry, or ROM.
pub fn find_matching_existing_game_idx(existing_games: &[Game], incoming: &Game) -> Option<usize> {
    // 1. Exact ID match
    if let Some(idx) = existing_games.iter().position(|eg| eg.id == incoming.id) {
        return Some(idx);
    }

    // 2. Exact executable_path match (non-empty) — also verify titles match so an
    //    unrelated entry with a stale/corrupted path isn't hijacked.
    if let Some(ref in_exe) = incoming.executable_path {
        let in_exe_trimmed = in_exe.trim();
        if !in_exe_trimmed.is_empty() {
            if let Some(idx) = existing_games.iter().position(|eg| {
                titles_match_for_relink(&eg.title, &incoming.title)
                    && eg
                        .executable_path
                        .as_deref()
                        .map(|e| !e.trim().is_empty() && e.trim().eq_ignore_ascii_case(in_exe_trimmed))
                        .unwrap_or(false)
            }) {
                return Some(idx);
            }
        }
    }

    // 3. Exact install_directory match (non-empty) — only when titles also match so distinct games
    //    placed in a shared folder (e.g. ~/Games/Windows) are never merged into each other.
    if let Some(ref in_dir) = incoming.install_directory {
        let in_dir_trimmed = in_dir.trim();
        if !in_dir_trimmed.is_empty() {
            if let Some(idx) = existing_games.iter().position(|eg| {
                titles_match_for_relink(&eg.title, &incoming.title)
                    && eg
                        .install_directory
                        .as_deref()
                        .map(|d| !d.trim().is_empty() && d.trim().eq_ignore_ascii_case(in_dir_trimmed))
                        .unwrap_or(false)
            }) {
                return Some(idx);
            }
        }
    }

    let incoming_is_emu = incoming.source.eq_ignore_ascii_case("Emulation")
        || incoming.id.starts_with("rom_")
        || incoming.emulator_id.is_some();

    let is_emu_entry = |g: &Game| -> bool {
        let src = g.source.trim().to_lowercase();
        src == "emulation"
            || src.contains("retro")
            || g.id.starts_with("rom_")
            || g.id.starts_with("ra_")
            || g.emulator_id.is_some()
    };

    // Never allow an emulated console ROM to hijack an unrelated storefront/PC game (e.g. an
    // uninstalled Xbox or Local PC row for Banjo-Tooie / Cuphead / Minecraft Dungeons), and
    // never allow a non-emulated PC game to hijack an emulated ROM row.
    let mut candidates: Vec<usize> = existing_games
        .iter()
        .enumerate()
        .filter(|(_, eg)| {
            if eg.id == incoming.id || !titles_match_for_relink(&eg.title, &incoming.title) {
                return false;
            }
            let eg_is_emu = is_emu_entry(eg);
            if incoming_is_emu {
                if !eg_is_emu {
                    return false;
                }
                // If both specify concrete console platforms (beyond generic "Retro"), require overlap
                let in_plats: Vec<String> = incoming
                    .platforms
                    .iter()
                    .map(|p| p.trim().to_lowercase())
                    .filter(|p| !p.is_empty() && p != "retro")
                    .collect();
                let eg_plats: Vec<String> = eg
                    .platforms
                    .iter()
                    .map(|p| p.trim().to_lowercase())
                    .filter(|p| !p.is_empty() && p != "retro")
                    .collect();
                if !in_plats.is_empty() && !eg_plats.is_empty() {
                    let same_plat = in_plats.iter().any(|ip| {
                        eg_plats.iter().any(|ep| {
                            // Keep Switch 2 and Switch 1 strictly distinct (avoid "nintendo switch 2".contains("nintendo switch"))
                            let ip_s2 = ip.contains("switch 2") || ip.contains("switch2");
                            let ep_s2 = ep.contains("switch 2") || ep.contains("switch2");
                            if ip_s2 != ep_s2 {
                                return false;
                            }
                            ep == ip || ep.contains(ip) || ip.contains(ep)
                        })
                    });
                    if !same_plat {
                        return false;
                    }
                }
                true
            } else {
                !eg_is_emu
            }
        })
        .map(|(idx, _)| idx)
        .collect();

    if candidates.is_empty() {
        return None;
    }

    candidates.sort_by(|&a_idx, &b_idx| {
        let a = &existing_games[a_idx];
        let b = &existing_games[b_idx];

        let score = |g: &Game| -> i64 {
            let mut s: i64 = 0;
            let src = g.source.trim().to_lowercase();
            let is_local_or_manual = src == "local"
                || src == "manual"
                || g.id.starts_with("local_")
                || g.id.starts_with("manual_")
                || g.id.starts_with("playnite_");
            let is_emu = src == "emulation"
                || src.contains("retro")
                || g.id.starts_with("rom_")
                || g.id.starts_with("ra_")
                || g.emulator_id.is_some();

            // Prefer matching source category (Emulation vs Local/Manual)
            if incoming_is_emu && is_emu {
                s += 10_000;
            } else if !incoming_is_emu && is_local_or_manual {
                s += 10_000;
            }

            // Prefer currently uninstalled entries waiting to be re-linked
            if !g.is_installed {
                s += 5_000;
            }

            // Prefer entries with rich metadata, artwork, and user progress
            if g.playtime_seconds > 0 {
                s += 2_000 + (g.playtime_seconds.min(1_000) as i64);
            }
            if g.cover_image.as_deref().map(|c| !c.trim().is_empty()).unwrap_or(false) {
                s += 500;
            }
            if g.background_image.as_deref().map(|c| !c.trim().is_empty()).unwrap_or(false) {
                s += 300;
            }
            if g.description.as_deref().map(|c| !c.trim().is_empty()).unwrap_or(false) {
                s += 300;
            }
            if g.notes.as_deref().map(|c| !c.trim().is_empty()).unwrap_or(false) {
                s += 300;
            }
            if g.user_rating.is_some() || g.is_favorite {
                s += 300;
            }
            s
        };

        score(b).cmp(&score(a))
    });

    candidates.first().copied()
}

/// Non-destructively merges an incoming local/manual/ROM game candidate into an existing database entry.
/// Preserves all existing metadata, artwork, playtime, completion status, ratings, notes, and IDs,
/// while updating installation paths and filling in any missing fields.
pub fn merge_incoming_into_existing_game(existing: &Game, incoming: &Game) -> Game {
    let mut merged = existing.clone();

    if let Some(ref exe) = incoming.executable_path {
        if !exe.trim().is_empty() {
            merged.executable_path = Some(exe.clone());
        }
    }
    if let Some(ref dir) = incoming.install_directory {
        if !dir.trim().is_empty() {
            merged.install_directory = Some(dir.clone());
        }
    }
    if let Some(ref args) = incoming.launch_arguments {
        if !args.trim().is_empty() {
            merged.launch_arguments = Some(args.clone());
        }
    }
    if let Some(size) = incoming.size_on_disk {
        if size > 0 {
            merged.size_on_disk = Some(size);
        }
    }
    if let Some(ref emu_id) = incoming.emulator_id {
        if !emu_id.trim().is_empty() {
            merged.emulator_id = Some(emu_id.clone());
        }
    }
    if incoming.source.eq_ignore_ascii_case("Emulation")
        && merged.source.eq_ignore_ascii_case("RetroAchievements")
    {
        merged.source = "Emulation".to_string();
    }
    for plat in &incoming.platforms {
        if !plat.trim().is_empty() && !merged.platforms.iter().any(|p| p.eq_ignore_ascii_case(plat)) {
            merged.platforms.push(plat.clone());
        }
    }
    if !incoming.play_actions.is_empty() && merged.play_actions.is_empty() {
        merged.play_actions = incoming.play_actions.clone();
    }

    merged.is_installed = true;

    let is_empty_opt = |opt: &Option<String>| opt.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true);

    if is_empty_opt(&merged.cover_image) && !is_empty_opt(&incoming.cover_image) {
        merged.cover_image = incoming.cover_image.clone();
    }
    if is_empty_opt(&merged.background_image) && !is_empty_opt(&incoming.background_image) {
        merged.background_image = incoming.background_image.clone();
    }
    if is_empty_opt(&merged.logo_image) && !is_empty_opt(&incoming.logo_image) {
        merged.logo_image = incoming.logo_image.clone();
    }
    if is_empty_opt(&merged.icon_image) && !is_empty_opt(&incoming.icon_image) {
        merged.icon_image = incoming.icon_image.clone();
    }
    if is_empty_opt(&merged.developer) && !is_empty_opt(&incoming.developer) {
        merged.developer = incoming.developer.clone();
    }
    if is_empty_opt(&merged.publisher) && !is_empty_opt(&incoming.publisher) {
        merged.publisher = incoming.publisher.clone();
    }
    if is_empty_opt(&merged.description) && !is_empty_opt(&incoming.description) {
        merged.description = incoming.description.clone();
    }
    if is_empty_opt(&merged.release_date) && !is_empty_opt(&incoming.release_date) {
        merged.release_date = incoming.release_date.clone();
    }
    if is_empty_opt(&merged.notes) && !is_empty_opt(&incoming.notes) {
        merged.notes = incoming.notes.clone();
    }
    if is_empty_opt(&merged.series) && !is_empty_opt(&incoming.series) {
        merged.series = incoming.series.clone();
    }
    if is_empty_opt(&merged.age_rating) && !is_empty_opt(&incoming.age_rating) {
        merged.age_rating = incoming.age_rating.clone();
    }
    if is_empty_opt(&merged.region) && !is_empty_opt(&incoming.region) {
        merged.region = incoming.region.clone();
    }

    if merged.genres.is_empty() && !incoming.genres.is_empty() {
        merged.genres = incoming.genres.clone();
    }
    if merged.tags.is_empty() && !incoming.tags.is_empty() {
        merged.tags = incoming.tags.clone();
    }
    if merged.categories.is_empty() && !incoming.categories.is_empty() {
        merged.categories = incoming.categories.clone();
    }
    if merged.features.is_empty() && !incoming.features.is_empty() {
        merged.features = incoming.features.clone();
    }
    if merged.links.is_empty() && !incoming.links.is_empty() {
        merged.links = incoming.links.clone();
    }
    if merged.screenshots.is_empty() && !incoming.screenshots.is_empty() {
        merged.screenshots = incoming.screenshots.clone();
    }
    if merged.trailers.is_empty() && !incoming.trailers.is_empty() {
        merged.trailers = incoming.trailers.clone();
    }

    if merged.critic_score.is_none() && incoming.critic_score.is_some() {
        merged.critic_score = incoming.critic_score;
    }
    if merged.community_score.is_none() && incoming.community_score.is_some() {
        merged.community_score = incoming.community_score;
    }
    if merged.user_rating.is_none() && incoming.user_rating.is_some() {
        merged.user_rating = incoming.user_rating;
    }
    if merged.hltb_main.is_none() && incoming.hltb_main.is_some() {
        merged.hltb_main = incoming.hltb_main;
    }
    if merged.hltb_extra.is_none() && incoming.hltb_extra.is_some() {
        merged.hltb_extra = incoming.hltb_extra;
    }
    if merged.hltb_completionist.is_none() && incoming.hltb_completionist.is_some() {
        merged.hltb_completionist = incoming.hltb_completionist;
    }

    if incoming.playtime_seconds > merged.playtime_seconds {
        merged.playtime_seconds = incoming.playtime_seconds;
    }
    if incoming.is_favorite {
        merged.is_favorite = true;
    }

    merged.updated_at = Some(chrono::Utc::now().to_rfc3339());
    merged
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_games(state: State<'_, AppState>) -> Result<Vec<Game>, String> {
    sync_and_get_all_games_core(&state.db)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_all_games(state: State<'_, AppState>) -> Result<Vec<Game>, String> {
    sync_and_get_all_games_core(&state.db)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_games_page(
    limit: Option<usize>,
    offset: Option<usize>,
    include_heavy_fields: Option<bool>,
    state: State<'_, AppState>,
) -> Result<GamesPageResponse, String> {
    sync_and_get_games_page_core(
        &state.db,
        limit.unwrap_or(200),
        offset.unwrap_or(0),
        include_heavy_fields.unwrap_or(false),
    )
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_game_by_id(
    game_id: String,
    state: State<'_, AppState>,
) -> Result<Option<Game>, String> {
    state.db.get_game_by_id(&game_id)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_steam_integration(state: State<'_, AppState>) -> Result<LibraryIntegration, String> {
    state.db.get_integration("steam")
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn save_steam_integration(integration: LibraryIntegration, state: State<'_, AppState>) -> Result<(), String> {
    state.db.save_integration(&integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn authenticate_steam_account(
    id_or_vanity: String,
    state: State<'_, AppState>,
) -> Result<LibraryIntegration, String> {
    let mut integration = state.db.get_integration("steam").unwrap_or_default();
    let (steamid64, username, avatar_url) = SteamScanner::fetch_steam_profile(&id_or_vanity).await?;

    integration.is_authenticated = true;
    integration.account_id = Some(steamid64);
    integration.username = Some(username);
    integration.avatar_url = if avatar_url.is_empty() { None } else { Some(avatar_url) };

    state.db.save_integration(&integration)?;
    Ok(integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn logout_steam(state: State<'_, AppState>) -> Result<LibraryIntegration, String> {
    let mut integration = state.db.get_integration("steam").unwrap_or_default();
    integration.is_authenticated = false;
    integration.account_id = None;
    integration.username = None;
    integration.avatar_url = None;
    state.db.save_integration(&integration)?;
    Ok(integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn open_steam_login_window(app_handle: AppHandle) -> Result<(), String> {
    if let Some(existing) = app_handle.get_webview_window("steam_login") {
        let _ = existing.set_focus();
        return Ok(());
    }

    let url: Url = "https://steamcommunity.com/login/home/?goto=".parse().map_err(|e| format!("{:?}", e))?;
    let app_handle_clone = app_handle.clone();

    WebviewWindowBuilder::new(
        &app_handle,
        "steam_login",
        WebviewUrl::External(url),
    )
    .title("Sign In to Steam")
    .inner_size(800.0, 640.0)
    .center()
    .resizable(true)
    .on_navigation(move |nav_url| {
        let url_str = nav_url.as_str();
        if url_str.contains("steamcommunity.com/id/") || url_str.contains("steamcommunity.com/profiles/") {
            let extracted = if let Some(pos) = url_str.find("steamcommunity.com/profiles/") {
                let rest = &url_str[pos + "steamcommunity.com/profiles/".len()..];
                rest.split('/').next().unwrap_or("").to_string()
            } else if let Some(pos) = url_str.find("steamcommunity.com/id/") {
                let rest = &url_str[pos + "steamcommunity.com/id/".len()..];
                rest.split('/').next().unwrap_or("").to_string()
            } else {
                String::new()
            };

            if !extracted.is_empty() {
                let _ = app_handle_clone.emit("steam-login-detected", extracted);
                if let Some(w) = app_handle_clone.get_webview_window("steam_login") {
                    let _ = w.close();
                }
            }
        }
        true
    })
    .build()
    .map_err(|e| e.to_string())?;

    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_epic_integration(state: State<'_, AppState>) -> Result<LibraryIntegration, String> {
    state.db.get_integration("epic")
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn save_epic_integration(integration: LibraryIntegration, state: State<'_, AppState>) -> Result<(), String> {
    state.db.save_integration(&integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn open_epic_login_window(app_handle: AppHandle) -> Result<(), String> {
    if let Some(existing) = app_handle.get_webview_window("epic_login") {
        let _ = existing.set_focus();
        return Ok(());
    }

    let url: Url = "https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fwww.epicgames.com%2Fid%2Fapi%2Fredirect%3FclientId%3D34a02cf8f4414e29b15921876da36f9a%26responseType%3Dcode"
        .parse()
        .map_err(|e| format!("{:?}", e))?;
    let app_handle_clone = app_handle.clone();

    let init_script = r#"
        (function() {
            function check() {
                try {
                    const text = document.body ? (document.body.innerText || document.body.textContent) : "";
                    if (text && (text.includes("authorizationCode") || text.includes("exchangeCode") || text.includes("sid"))) {
                        const parsed = JSON.parse(text);
                        const code = parsed.authorizationCode || parsed.exchangeCode;
                        if (code && typeof code === 'string' && code.length >= 20) {
                            window.location.href = "https://localhost/openplay_auth?code=" + encodeURIComponent(code);
                        }
                    }
                } catch (e) {}
            }
            setInterval(check, 300);
            window.addEventListener("DOMContentLoaded", check);
        })();
    "#;

    WebviewWindowBuilder::new(
        &app_handle,
        "epic_login",
        WebviewUrl::External(url),
    )
    .title("Sign In to Epic Games")
    .inner_size(800.0, 680.0)
    .center()
    .resizable(true)
    .initialization_script(init_script)
    .on_navigation(move |nav_url| {
        let url_str = nav_url.as_str();
        if url_str.contains("code=") {
            if let Some(pos) = url_str.find("code=") {
                let code_part = &url_str[pos + 5..];
                let code = code_part.split('&').next().unwrap_or("").to_string();
                if !code.is_empty() && code.len() >= 20 {
                    let _ = app_handle_clone.emit("epic-code-detected", code);
                    if let Some(w) = app_handle_clone.get_webview_window("epic_login") {
                        let _ = w.close();
                    }
                    return false;
                }
            }
        }
        true
    })
    .build()
    .map_err(|e| e.to_string())?;

    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn authenticate_epic_code(
    code: String,
    state: State<'_, AppState>,
) -> Result<LibraryIntegration, String> {
    let mut integration = state.db.get_integration("epic").unwrap_or_default();
    let auth = EpicScanner::exchange_code_for_token(code.trim()).await?;

    integration.provider = "epic".to_string();
    integration.account_id = Some(auth.account_id);
    integration.username = Some(auth.display_name);
    integration.is_authenticated = true;
    integration.access_token = Some(auth.access_token);
    integration.refresh_token = auth.refresh_token;

    state.db.save_integration(&integration)?;
    Ok(integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn logout_epic(state: State<'_, AppState>) -> Result<LibraryIntegration, String> {
    let mut integration = state.db.get_integration("epic").unwrap_or_default();
    integration.is_authenticated = false;
    integration.account_id = None;
    integration.username = None;
    integration.avatar_url = None;
    integration.access_token = None;
    integration.refresh_token = None;
    state.db.save_integration(&integration)?;
    Ok(integration)
}

pub fn is_strictly_newer_last_played(existing: Option<&str>, incoming: Option<&str>) -> bool {
    let clean_new = incoming
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("never") && *s != "0");
    let Some(new_str) = clean_new else {
        return false;
    };

    let clean_old = existing
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("never") && *s != "0");
    let Some(old_str) = clean_old else {
        return true;
    };

    match (
        cloud_sync::parse_last_played_epoch(old_str),
        cloud_sync::parse_last_played_epoch(new_str),
    ) {
        (Some(old_e), Some(new_e)) => new_e > old_e,
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (None, None) => new_str > old_str,
    }
}

/// Applies remote/background playtime and `last_played` updates to an existing game record.
/// When `allow_external_flag` is true (e.g., RetroAchievements or uninstalled store games) and a
/// strictly newer session is observed, stamps `last_played_device_id = Some("external")`.
pub fn apply_remote_play_update(
    game: &mut Game,
    new_lp: Option<&str>,
    new_pt: Option<u64>,
    allow_external_flag: bool,
    current_device_id: &str,
) -> bool {
    let mut changed = false;
    let mut remote_activity_detected = false;

    if let Some(pt) = new_pt {
        if pt > game.playtime_seconds && pt > 0 {
            game.playtime_seconds = pt;
            game.play_count = Some(std::cmp::max(game.play_count.unwrap_or(0), 1));
            changed = true;
            if allow_external_flag {
                remote_activity_detected = true;
            }
        }
    }

    let has_verified_playtime = game.playtime_seconds > 0 || new_pt.map(|pt| pt > 0).unwrap_or(false);
    let explicitly_zero_playtime = new_pt == Some(0) && !has_verified_playtime;

    if !explicitly_zero_playtime {
        if let Some(lp_raw) = new_lp {
            let lp_trimmed = lp_raw.trim();
            if !lp_trimmed.is_empty() && !lp_trimmed.eq_ignore_ascii_case("never") && lp_trimmed != "0" {
                let strictly_newer =
                    is_strictly_newer_last_played(game.last_played.as_deref(), Some(lp_trimmed));
                let merged_lp =
                    cloud_sync::merge_last_played(game.last_played.as_deref(), Some(lp_trimmed));
                if merged_lp != game.last_played {
                    game.last_played = merged_lp;
                    changed = true;
                }
                if strictly_newer && allow_external_flag {
                    remote_activity_detected = true;
                }
            }
        }
    }

    if remote_activity_detected && allow_external_flag {
        if game.last_played_device_id.as_deref() != Some("external") {
            game.last_played_device_id = Some("external".to_string());
            changed = true;
        }
        game.played_on_other_device = true;
    } else {
        game.played_on_other_device = Database::is_other_device_id(
            game.last_played_device_id.as_deref(),
            current_device_id,
        );
    }

    changed
}

/// Preserves provenance on full provider scans and flags existing uninstalled games that gained
/// newer remote activity since the previous scan (never flags initial inserts).
fn preserve_and_detect_scanned_provenance(
    incoming: &mut Game,
    existing_map: &std::collections::HashMap<String, Game>,
    current_device_id: &str,
) {
    let Some(existing) = existing_map.get(&incoming.id) else {
        return;
    };

    incoming.last_played_device_id = existing.last_played_device_id.clone();

    let is_remote_uninstalled = !existing.is_installed && !incoming.is_installed;
    let pt_advanced = incoming.playtime_seconds > existing.playtime_seconds;
    let lp_advanced = is_strictly_newer_last_played(
        existing.last_played.as_deref(),
        incoming.last_played.as_deref(),
    );

    if is_remote_uninstalled && (pt_advanced || lp_advanced) {
        incoming.last_played_device_id = Some("external".to_string());
    }

    incoming.last_played = cloud_sync::merge_last_played(
        existing.last_played.as_deref(),
        incoming.last_played.as_deref(),
    );
    incoming.played_on_other_device = Database::is_other_device_id(
        incoming.last_played_device_id.as_deref(),
        current_device_id,
    );
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn scan_epic_library(state: State<'_, AppState>) -> Result<ScanResult, String> {
    scan_epic_library_core(&state.db).await
}

pub async fn scan_epic_library_core(db: &Arc<Database>) -> Result<ScanResult, String> {
    let integration = db.get_integration("epic").unwrap_or_default();

    // 0. Query live playtime map from Epic cloud if authenticated and sync_playtime is enabled
    let playtime_map = if integration.is_authenticated && integration.sync_playtime {
        if let (Some(ref acc_id), Some(ref token)) = (&integration.account_id, &integration.access_token) {
            EpicScanner::fetch_playtime(acc_id, token).await.unwrap_or_default()
        } else {
            std::collections::HashMap::new()
        }
    } else {
        std::collections::HashMap::new()
    };

    // 1. Scan installed games from local disk manifests
    let installed_games = EpicScanner::scan_installed_games()?;
    let existing_map: std::collections::HashMap<String, Game> = db
        .get_all_games()
        .unwrap_or_default()
        .into_iter()
        .map(|g| (g.id.clone(), g))
        .collect();
    let current_device_id = db.get_or_create_device_id().unwrap_or_default();
    let mut installed_app_names = std::collections::HashSet::new();
    let installed_count = installed_games.len();
    let mut uninstalled_count = 0;
    let last_played_map = EpicScanner::get_user_last_played();

    for mut game in installed_games {
        if let Some(ref aname) = game.source_id {
            installed_app_names.insert(aname.clone());
            if let Some(&pt) = playtime_map.get(aname).or_else(|| playtime_map.get(&aname.to_lowercase())) {
                game.playtime_seconds = pt;
            }
            if game.last_played.is_none() {
                game.last_played = last_played_map.get(aname)
                    .or_else(|| last_played_map.get(&aname.to_lowercase()))
                    .cloned();
            }
        }

        // Enrich with metadata if missing cover or description
        if game.cover_image.is_none() || game.description.is_none() {
            if let Ok(meta) = EpicMetadataFetcher::fetch_metadata_by_title(&game.title).await {
                if game.cover_image.is_none() {
                    game.cover_image = meta.cover_image;
                }
                if game.background_image.is_none() {
                    game.background_image = meta.background_image;
                }
                if game.description.is_none() {
                    game.description = meta.description;
                }
                if game.developer.is_none() {
                    game.developer = meta.developer;
                }
                if game.publisher.is_none() {
                    game.publisher = meta.publisher;
                }
                if game.release_date.is_none() {
                    game.release_date = meta.release_date;
                }
                if game.tags.is_empty() {
                    game.tags = meta.tags;
                }
                if game.genres.is_empty() {
                    game.genres = meta.genres;
                }
            }
        }

        let _ = db.upsert_game(&game);
    }

    // 2. If authenticated and import_uninstalled is true, query owned cloud library
    if integration.is_authenticated && integration.import_uninstalled {
        let mut access_token = integration.access_token.clone().unwrap_or_default();

        let owned_result = EpicScanner::fetch_owned_library(&access_token).await;
        let owned_games = match owned_result {
            Ok(list) => list,
            Err(_) => {
                if let Some(ref rtoken) = integration.refresh_token {
                    if let Ok(new_auth) = EpicScanner::refresh_access_token(rtoken).await {
                        let mut updated = integration.clone();
                        updated.access_token = Some(new_auth.access_token.clone());
                        updated.refresh_token = new_auth.refresh_token;
                        let _ = db.save_integration(&updated);
                        access_token = new_auth.access_token;
                        EpicScanner::fetch_owned_library(&access_token).await.unwrap_or_default()
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                }
            }
        };

        for owned in owned_games {
            if !installed_app_names.contains(&owned.app_name) {
                let playtime = playtime_map.get(&owned.app_name)
                    .or_else(|| playtime_map.get(&owned.app_name.to_lowercase()))
                    .copied()
                    .unwrap_or(0);

                let uninstalled_game = Game {
                    id: format!("epic_{}", owned.app_name),
                    title: owned.title.clone(),
                    sorting_title: None,
                    source: "Epic".to_string(),
                    source_id: Some(owned.app_name.clone()),
                    install_directory: None,
                    executable_path: None,
                    launch_arguments: None,
                    is_installed: false,
                    is_favorite: false,
                    cover_image: owned.cover_image,
                    background_image: owned.background_image,
                    logo_image: None,
                    icon_image: None,
                    developer: owned.developer,
                    publisher: None,
                    release_date: owned.release_date,
                    genres: owned.genres,
                    features: Vec::new(),
                    platforms: vec!["Windows".to_string()],
                    community_score: None,
                    user_rating: None,
                    playtime_seconds: playtime,
                    last_played: last_played_map.get(&owned.app_name)
                        .or_else(|| last_played_map.get(&owned.app_name.to_lowercase()))
                        .or_else(|| last_played_map.get(&owned.catalog_item_id))
                        .or_else(|| last_played_map.get(&owned.namespace))
                        .cloned(),
                    date_added: Some(chrono::Local::now().format("%Y-%m-%d").to_string()),
                    completion_status: None,
                    description: owned.description,
                    notes: if !owned.namespace.is_empty() {
                        Some(format!("namespace:{};item_id:{}", owned.namespace, owned.catalog_item_id))
                    } else {
                        None
                    },
                    links: {
                        let slug = owned.title.chars().filter(|c| c.is_alphanumeric() || c.is_whitespace() || *c == '-').collect::<String>().split_whitespace().collect::<Vec<&str>>().join("-").to_lowercase();
                        vec![
                            crate::models::GameLink {
                                title: "Epic Games Store".to_string(),
                                url: format!("https://store.epicgames.com/p/{}", slug),
                            }
                        ]
                    },
                    screenshots: Vec::new(),
                    size_on_disk: None,
                    trailers: Vec::new(),
                    age_rating: None,
                    critic_score: None,
                    series: None,
                    hltb_main: None,
                    hltb_extra: None,
                    hltb_completionist: None,
                    tags: Vec::new(),
                    categories: Vec::new(),
                    region: None,
                    play_count: if playtime > 0 { Some(1) } else { Some(0) },
                    is_hidden: false,
                    play_actions: Vec::new(),
                    ..Default::default()
                };

                let mut uninstalled_game = uninstalled_game;
                preserve_and_detect_scanned_provenance(
                    &mut uninstalled_game,
                    &existing_map,
                    &current_device_id,
                );
                let _ = db.upsert_game(&uninstalled_game);
                uninstalled_count += 1;
            }
        }
    }

    let mut updated_integration = db.get_integration("epic").unwrap_or(integration);
    updated_integration.last_sync = Some(chrono::Local::now().format("%Y-%m-%d %H:%M").to_string());
    let _ = db.save_integration(&updated_integration);

    Ok(ScanResult {
        count: installed_count + uninstalled_count,
        installed: installed_count,
        uninstalled: uninstalled_count,
    })
}

#[derive(serde::Serialize)]
pub struct ScanResult {
    pub count: usize,
    pub installed: usize,
    pub uninstalled: usize,
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn scan_steam_library(state: State<'_, AppState>) -> Result<ScanResult, String> {
    scan_steam_library_core(&state.db).await
}

pub async fn scan_steam_library_core(db: &Arc<Database>) -> Result<ScanResult, String> {
    let integration = db.get_integration("steam").unwrap_or_default();

    let existing_map: std::collections::HashMap<String, Game> = db
        .get_all_games()
        .unwrap_or_default()
        .into_iter()
        .map(|g| (g.id.clone(), g))
        .collect();
    let current_device_id = db.get_or_create_device_id().unwrap_or_default();

    // 1. Scan installed games from local disk
    let installed_games = SteamScanner::scan_installed_games()?;
    let mut installed_ids = std::collections::HashSet::new();
    let installed_count = installed_games.len();
    let mut uninstalled_count = 0;

    for mut game in installed_games {
        if let Some(ref aid) = game.source_id {
            installed_ids.insert(aid.clone());
        }
        preserve_and_detect_scanned_provenance(
            &mut game,
            &existing_map,
            &current_device_id,
        );
        let _ = db.upsert_game(&game);
    }

    // 2. If uninstalled games enabled, scan uninstalled games from localconfig history
    if integration.import_uninstalled {
        if let Some(steam_dir) = SteamScanner::find_steam_install_dir() {
            let uninstalled_games = SteamScanner::scan_uninstalled_from_localconfig(&steam_dir, &installed_ids).await;
            for mut uninstalled in uninstalled_games {
                preserve_and_detect_scanned_provenance(
                    &mut uninstalled,
                    &existing_map,
                    &current_device_id,
                );
                let _ = db.upsert_game(&uninstalled);
                uninstalled_count += 1;
            }
        }
    }

    let mut updated_integration = integration;
    updated_integration.last_sync = Some(chrono::Local::now().format("%Y-%m-%d %H:%M").to_string());
    let _ = db.save_integration(&updated_integration);

    Ok(ScanResult {
        count: installed_count + uninstalled_count,
        installed: installed_count,
        uninstalled: uninstalled_count,
    })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_provider_integration(provider: String, state: State<'_, AppState>) -> Result<LibraryIntegration, String> {
    state.db.get_integration(&provider)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn save_provider_integration(integration: LibraryIntegration, state: State<'_, AppState>) -> Result<(), String> {
    state.db.save_integration(&integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn logout_provider(provider: String, state: State<'_, AppState>) -> Result<LibraryIntegration, String> {
    let mut integration = state.db.get_integration(&provider).unwrap_or_default();
    integration.provider = provider;
    integration.is_authenticated = false;
    integration.account_id = None;
    integration.username = None;
    integration.avatar_url = None;
    integration.access_token = None;
    integration.refresh_token = None;
    state.db.save_integration(&integration)?;
    Ok(integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn open_gog_login_window(app_handle: AppHandle) -> Result<(), String> {
    if let Some(existing) = app_handle.get_webview_window("gog_login") {
        let _ = existing.set_focus();
        return Ok(());
    }

    let url: Url = "https://auth.gog.com/auth?client_id=46899977096215655&redirect_uri=https%3A%2F%2Fembed.gog.com%2Fon_login_success%3Forigin%3Dclient&response_type=code&layout=client2"
        .parse()
        .map_err(|e| format!("{:?}", e))?;
    let app_handle_clone = app_handle.clone();

    WebviewWindowBuilder::new(
        &app_handle,
        "gog_login",
        WebviewUrl::External(url),
    )
    .title("Sign In to GOG Galaxy")
    .inner_size(760.0, 660.0)
    .center()
    .resizable(true)
    .on_navigation(move |nav_url| {
        let url_str = nav_url.as_str();
        if url_str.contains("code=") {
            if let Some(pos) = url_str.find("code=") {
                let code_part = &url_str[pos + 5..];
                let code = code_part.split('&').next().unwrap_or("").to_string();
                if !code.is_empty() {
                    let _ = app_handle_clone.emit("gog-code-detected", code);
                    if let Some(w) = app_handle_clone.get_webview_window("gog_login") {
                        let _ = w.close();
                    }
                    return false;
                }
            }
        }
        true
    })
    .build()
    .map_err(|e| e.to_string())?;

    Ok(())
}

pub async fn authenticate_gog_code_core(
    db: &Database,
    code: &str,
) -> Result<LibraryIntegration, String> {
    let mut integration = db.get_integration("gog").unwrap_or_default();
    let clean_code = if let Some(pos) = code.find("code=") {
        let rest = &code[pos + 5..];
        rest.split('&').next().unwrap_or(code.trim()).to_string()
    } else {
        code.trim().to_string()
    };

    let auth = GogScanner::exchange_code_for_token(&clean_code).await?;

    integration.provider = "gog".to_string();
    integration.account_id = Some(auth.account_id);
    integration.username = Some(auth.display_name);
    integration.avatar_url = auth.avatar_url;
    integration.is_authenticated = true;
    integration.access_token = Some(auth.access_token);
    integration.refresh_token = auth.refresh_token;

    db.save_integration(&integration)?;
    Ok(integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn authenticate_gog_code(
    code: String,
    state: State<'_, AppState>,
) -> Result<LibraryIntegration, String> {
    authenticate_gog_code_core(&state.db, &code).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn open_xbox_login_window(app_handle: AppHandle) -> Result<(), String> {
    if let Some(existing) = app_handle.get_webview_window("xbox_login") {
        let _ = existing.set_focus();
        return Ok(());
    }

    let url: Url = "https://login.live.com/oauth20_authorize.srf?client_id=38cd2fa8-66fd-4760-afb2-405eb65d5b0c&response_type=code&approval_prompt=auto&scope=Xboxlive.signin%20Xboxlive.offline_access&redirect_uri=https://login.live.com/oauth20_desktop.srf"
        .parse()
        .map_err(|e| format!("{:?}", e))?;
    let app_handle_clone = app_handle.clone();

    let init_script = r#"
        (function() {
            function checkUrl() {
                try {
                    const href = window.location.href || "";
                    const hash = window.location.hash || "";
                    const combined = href + "&" + hash;
                    if (combined.includes("code=")) {
                        const match = combined.match(/[?&]code=([^&]+)/);
                        if (match && match[1]) {
                            window.location.href = "https://localhost/openplay_xbox_auth?code=" + match[1];
                        }
                    } else if (combined.includes("access_token=")) {
                        const match = combined.match(/access_token=([^&]+)/);
                        if (match && match[1]) {
                            window.location.href = "https://localhost/openplay_xbox_auth?access_token=" + match[1];
                        }
                    }
                } catch (e) {}
            }
            setInterval(checkUrl, 250);
            window.addEventListener("DOMContentLoaded", checkUrl);
        })();
    "#;

    WebviewWindowBuilder::new(
        &app_handle,
        "xbox_login",
        WebviewUrl::External(url),
    )
    .title("Sign In to Xbox Live")
    .inner_size(760.0, 680.0)
    .center()
    .resizable(true)
    .initialization_script(init_script)
    .on_navigation(move |nav_url| {
        let url_str = nav_url.as_str();
        if url_str.contains("code=") {
            if let Some(pos) = url_str.find("code=") {
                let code_part = &url_str[pos + "code=".len()..];
                let code = code_part.split('&').next().unwrap_or("").to_string();
                if !code.is_empty() {
                    let decoded = scanner::providers::url_decode(&code);
                    let _ = app_handle_clone.emit("xbox-token-detected", decoded);
                    if let Some(w) = app_handle_clone.get_webview_window("xbox_login") {
                        let _ = w.close();
                    }
                    return false;
                }
            }
        } else if url_str.contains("access_token=") {
            if let Some(pos) = url_str.find("access_token=") {
                let token_part = &url_str[pos + "access_token=".len()..];
                let token = token_part.split('&').next().unwrap_or("").to_string();
                if !token.is_empty() {
                    let decoded = scanner::providers::url_decode(&token);
                    let _ = app_handle_clone.emit("xbox-token-detected", decoded);
                    if let Some(w) = app_handle_clone.get_webview_window("xbox_login") {
                        let _ = w.close();
                    }
                    return false;
                }
            }
        }
        true
    })
    .build()
    .map_err(|e| e.to_string())?;

    Ok(())
}

pub async fn authenticate_xbox_token_core(
    db: &Database,
    token: &str,
) -> Result<LibraryIntegration, String> {
    let mut integration = db.get_integration("xbox").unwrap_or_default();
    let clean_token = if let Some(pos) = token.find("code=") {
        let rest = &token[pos + "code=".len()..];
        let raw = rest.split('&').next().unwrap_or(token.trim());
        scanner::providers::url_decode(raw)
    } else if let Some(pos) = token.find("access_token=") {
        let rest = &token[pos + "access_token=".len()..];
        let raw = rest.split('&').next().unwrap_or(token.trim());
        scanner::providers::url_decode(raw)
    } else {
        token.trim().to_string()
    };

    let auth = XboxScanner::authenticate_with_ms_token(&clean_token).await?;

    integration.provider = "xbox".to_string();
    integration.account_id = Some(auth.account_id);
    integration.username = Some(auth.display_name);
    integration.avatar_url = auth.avatar_url;
    integration.is_authenticated = true;
    integration.access_token = Some(auth.access_token);
    integration.refresh_token = auth.refresh_token.or(Some(clean_token));

    db.save_integration(&integration)?;
    Ok(integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn authenticate_xbox_token(
    token: String,
    state: State<'_, AppState>,
) -> Result<LibraryIntegration, String> {
    authenticate_xbox_token_core(&state.db, &token).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn open_battlenet_login_window(app_handle: AppHandle) -> Result<(), String> {
    if let Some(existing) = app_handle.get_webview_window("battlenet_login") {
        let _ = existing.set_focus();
        return Ok(());
    }

    let url: Url = "https://account.battle.net/overview"
        .parse()
        .map_err(|e| format!("{:?}", e))?;
    let app_handle_clone = app_handle.clone();

    let init_script = r#"
        (function() {
            let captured = false;
            async function checkBnet() {
                if (captured) return;
                try {
                    const host = window.location.hostname || "";
                    const path = window.location.pathname || "";
                    if (host.includes("account.battle.net") && !path.includes("login")) {
                        const r1 = await fetch("https://account.battle.net/api/games-and-subs", {
                            headers: { "Accept": "application/json" },
                            credentials: "include"
                        });
                        if (!r1.ok) return;
                        const gamesAndSubs = await r1.json();
                        if (!gamesAndSubs || !Array.isArray(gamesAndSubs.gameAccounts)) return;

                        let classicGames = [];
                        try {
                            const r2 = await fetch("https://account.battle.net/api/classic-games", {
                                headers: { "Accept": "application/json" },
                                credentials: "include"
                            });
                            if (r2.ok) {
                                const cj = await r2.json();
                                if (cj && Array.isArray(cj.classicGames)) {
                                    classicGames = cj.classicGames;
                                }
                            }
                        } catch (e) {}

                        let battleTag = "Battle.net User";
                        try {
                            const r3 = await fetch("https://account.battle.net/api/overview", {
                                headers: { "Accept": "application/json" },
                                credentials: "include"
                            });
                            if (r3.ok) {
                                const oj = await r3.json();
                                battleTag = (oj && oj.accountDetails && (oj.accountDetails.battleTag || oj.accountDetails.email)) || battleTag;
                            }
                        } catch (e) {}

                        captured = true;
                        const payload = JSON.stringify({
                            battleTag: battleTag,
                            gameAccounts: gamesAndSubs.gameAccounts,
                            classicGames: classicGames
                        });
                        window.location.href = "https://localhost/openplay_bnet_auth?payload=" + encodeURIComponent(payload);
                    }
                } catch (e) {}
            }
            setInterval(checkBnet, 600);
            window.addEventListener("DOMContentLoaded", checkBnet);
        })();
    "#;

    WebviewWindowBuilder::new(
        &app_handle,
        "battlenet_login",
        WebviewUrl::External(url),
    )
    .title("Sign In to Battle.net")
    .inner_size(800.0, 680.0)
    .center()
    .resizable(true)
    .initialization_script(init_script)
    .on_navigation(move |nav_url| {
        let url_str = nav_url.as_str();
        if url_str.contains("openplay_bnet_auth?payload=") {
            if let Some(pos) = url_str.find("payload=") {
                let raw = &url_str[pos + "payload=".len()..];
                let encoded = raw.split('&').next().unwrap_or("");
                if !encoded.is_empty() {
                    let decoded = scanner::providers::url_decode(encoded);
                    let _ = app_handle_clone.emit("battlenet-payload-detected", decoded);
                    if let Some(w) = app_handle_clone.get_webview_window("battlenet_login") {
                        let _ = w.close();
                    }
                    return false;
                }
            }
        }
        true
    })
    .build()
    .map_err(|e| e.to_string())?;

    Ok(())
}

pub async fn authenticate_battlenet_payload_core(
    db: &Database,
    payload: &str,
) -> Result<LibraryIntegration, String> {
    let mut integration = db.get_integration("battlenet").unwrap_or_default();
    let val: serde_json::Value = serde_json::from_str(payload)
        .map_err(|e| format!("Invalid Battle.net JSON payload: {}", e))?;

    let battle_tag = val["battleTag"]
        .as_str()
        .unwrap_or("Battle.net Account")
        .to_string();

    integration.provider = "battlenet".to_string();
    integration.account_id = Some(battle_tag.clone());
    integration.username = Some(battle_tag);
    integration.is_authenticated = true;
    integration.access_token = Some(payload.to_string());

    db.save_integration(&integration)?;
    Ok(integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn authenticate_battlenet_payload(
    payload: String,
    state: State<'_, AppState>,
) -> Result<LibraryIntegration, String> {
    authenticate_battlenet_payload_core(&state.db, &payload).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn open_ea_login_window(app_handle: AppHandle) -> Result<(), String> {
    if let Some(existing) = app_handle.get_webview_window("ea_login") {
        let _ = existing.set_focus();
        return Ok(());
    }

    let url: Url = "https://www.ea.com/login"
        .parse()
        .map_err(|e| format!("{:?}", e))?;
    let app_handle_clone = app_handle.clone();

    let init_script = r#"
        (function() {
            let captured = false;
            async function checkEa() {
                if (captured) return;
                try {
                    const href = window.location.href || "";
                    if (href.includes("access_token=")) {
                        const m = href.match(/access_token=([^&]+)/);
                        if (m && m[1]) {
                            captured = true;
                            window.location.href = "https://localhost/openplay_ea_auth?access_token=" + m[1];
                            return;
                        }
                    }
                    const host = window.location.hostname || "";
                    if (host.endsWith("ea.com") && !href.includes("signin.ea.com") && !href.includes("/login")) {
                        const r = await fetch("https://accounts.ea.com/connect/auth?client_id=ORIGIN_JS_SDK&response_type=token&redirect_uri=nucleus:rest&prompt=none", {
                            credentials: "include"
                        });
                        if (r.ok) {
                            const j = await r.json();
                            if (j && j.access_token) {
                                captured = true;
                                window.location.href = "https://localhost/openplay_ea_auth?access_token=" + encodeURIComponent(j.access_token);
                            }
                        }
                    }
                } catch (e) {}
            }
            setInterval(checkEa, 700);
            window.addEventListener("DOMContentLoaded", checkEa);
        })();
    "#;

    WebviewWindowBuilder::new(
        &app_handle,
        "ea_login",
        WebviewUrl::External(url),
    )
    .title("Sign In to EA Account")
    .inner_size(780.0, 680.0)
    .center()
    .resizable(true)
    .initialization_script(init_script)
    .on_navigation(move |nav_url| {
        let url_str = nav_url.as_str();
        if url_str.contains("access_token=") {
            if let Some(pos) = url_str.find("access_token=") {
                let raw = &url_str[pos + "access_token=".len()..];
                let tok = raw.split('&').next().unwrap_or("");
                if !tok.is_empty() {
                    let decoded = scanner::providers::url_decode(tok);
                    let _ = app_handle_clone.emit("ea-token-detected", decoded);
                    if let Some(w) = app_handle_clone.get_webview_window("ea_login") {
                        let _ = w.close();
                    }
                    return false;
                }
            }
        }
        true
    })
    .build()
    .map_err(|e| e.to_string())?;

    Ok(())
}

pub async fn authenticate_ea_token_core(
    db: &Database,
    token: &str,
) -> Result<LibraryIntegration, String> {
    let mut integration = db.get_integration("ea").unwrap_or_default();
    let clean_token = if token.trim().starts_with('{') {
        if let Ok(j) = serde_json::from_str::<serde_json::Value>(token.trim()) {
            j["access_token"].as_str().unwrap_or(token.trim()).to_string()
        } else {
            token.trim().to_string()
        }
    } else if let Some(pos) = token.find("access_token=") {
        let rest = &token[pos + "access_token=".len()..];
        let raw = rest.split('&').next().unwrap_or(token.trim());
        scanner::providers::url_decode(raw)
    } else {
        token.trim().to_string()
    };

    let auth = EaScanner::authenticate_with_token(&clean_token).await?;

    integration.provider = "ea".to_string();
    integration.account_id = Some(auth.account_id);
    integration.username = Some(auth.display_name);
    integration.is_authenticated = true;
    integration.access_token = Some(auth.access_token);

    db.save_integration(&integration)?;
    Ok(integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn authenticate_ea_token(
    token: String,
    state: State<'_, AppState>,
) -> Result<LibraryIntegration, String> {
    authenticate_ea_token_core(&state.db, &token).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn open_ubisoft_login_window(app_handle: AppHandle) -> Result<(), String> {
    if let Some(existing) = app_handle.get_webview_window("ubisoft_login") {
        let _ = existing.set_focus();
        return Ok(());
    }

    // Official Ubisoft Connect WebAuth portal URL with dark theme and redirect callback
    let url: Url = "https://connect.ubisoft.com/login?appId=74e71609-1ddf-47da-9073-71ac3aa8c90c&lang=en-US&nextUrl=https:%2F%2Fconnect.ubisoft.com%2Fready"
        .parse()
        .map_err(|e| format!("{:?}", e))?;
    let app_handle_clone = app_handle.clone();

    let init_script = r#"
        (function() {
            let captured = false;

            function extractAndSend(ticket, userId, name) {
                if (captured || !ticket) return;
                captured = true;
                const payload = JSON.stringify({
                    ticket: ticket,
                    userId: userId || "ubisoft_user",
                    name: name || "Ubisoft User"
                });
                window.location.href = "https://localhost/openplay_ubi_auth?payload=" + encodeURIComponent(payload);
            }

            function checkStorage() {
                if (captured) return;
                try {
                    for (const storage of [window.localStorage, window.sessionStorage]) {
                        if (!storage) continue;
                        const direct = storage.getItem("PRODloginData") || storage.getItem("loginData") || storage.getItem("PRODrememberMeToken");
                        if (direct) {
                            try {
                                const parsed = JSON.parse(direct);
                                const t = parsed.ticket || parsed.rememberMeTicket;
                                if (t) {
                                    extractAndSend(t, parsed.userId || parsed.profileId, parsed.nameOnPlatform || parsed.username);
                                    return;
                                }
                            } catch (_) {}
                        }

                        for (let i = 0; i < storage.length; i++) {
                            const k = storage.key(i);
                            const v = storage.getItem(k);
                            if (v && (v.includes('"ticket"') || v.includes('"rememberMeTicket"'))) {
                                try {
                                    const parsed = JSON.parse(v);
                                    const t = parsed.ticket || parsed.rememberMeTicket;
                                    if (t) {
                                        extractAndSend(t, parsed.userId || parsed.profileId, parsed.nameOnPlatform || parsed.username);
                                        return;
                                    }
                                } catch (_) {}
                            }
                        }
                    }
                } catch (e) {}
            }

            function checkUrl() {
                if (captured) return;
                try {
                    const href = window.location.href;
                    if (href.includes("rememberMeTicket=") || href.includes("ticket=")) {
                        const urlObj = new URL(href);
                        const hashClean = (urlObj.hash || "").replace(/^#/, "");
                        const hashParams = new URLSearchParams(hashClean);
                        const searchParams = urlObj.searchParams;

                        const ticket = searchParams.get("rememberMeTicket")
                            || hashParams.get("rememberMeTicket")
                            || searchParams.get("ticket")
                            || hashParams.get("ticket");

                        if (ticket) {
                            const userId = searchParams.get("userId")
                                || hashParams.get("userId")
                                || searchParams.get("profileId")
                                || hashParams.get("profileId");
                            const name = searchParams.get("username")
                                || hashParams.get("username")
                                || searchParams.get("name")
                                || hashParams.get("name");

                            extractAndSend(ticket, userId, name);
                            return;
                        }
                    }
                } catch (e) {}
            }

            function runChecks() {
                checkUrl();
                checkStorage();
            }

            setInterval(runChecks, 400);
            window.addEventListener("DOMContentLoaded", runChecks);
            window.addEventListener("load", runChecks);
        })();
    "#;

    WebviewWindowBuilder::new(
        &app_handle,
        "ubisoft_login",
        WebviewUrl::External(url),
    )
    .title("Sign In to Ubisoft Connect")
    .inner_size(480.0, 700.0)
    .center()
    .resizable(true)
    .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
    .initialization_script(init_script)
    .on_navigation(move |nav_url| {
        let url_str = nav_url.as_str();

        // 1. Intercepted via local redirect scheme from init_script
        if url_str.contains("openplay_ubi_auth?payload=") {
            if let Some(pos) = url_str.find("payload=") {
                let raw = &url_str[pos + "payload=".len()..];
                let encoded = raw.split('&').next().unwrap_or("");
                if !encoded.is_empty() {
                    let decoded = scanner::providers::url_decode(encoded);
                    let _ = app_handle_clone.emit("ubisoft-ticket-detected", decoded);
                    if let Some(w) = app_handle_clone.get_webview_window("ubisoft_login") {
                        let _ = w.close();
                    }
                    return false;
                }
            }
        }

        // 2. Intercepted directly from URL parameters or hash upon redirect
        if url_str.contains("rememberMeTicket=") || (url_str.contains("/ready") && url_str.contains("ticket=")) {
            let find_val = |key: &str| -> Option<String> {
                let pattern = format!("{}=", key);
                if let Some(idx) = url_str.find(&pattern) {
                    let slice = &url_str[idx + pattern.len()..];
                    let val = slice.split(|c| c == '&' || c == '#' || c == ' ').next().unwrap_or("");
                    if !val.is_empty() {
                        return Some(scanner::providers::url_decode(val));
                    }
                }
                None
            };

            let ticket = find_val("rememberMeTicket").or_else(|| find_val("ticket"));
            if let Some(t) = ticket {
                let user_id = find_val("userId")
                    .or_else(|| find_val("profileId"))
                    .unwrap_or_else(|| "ubisoft_user".to_string());
                let name = find_val("username")
                    .or_else(|| find_val("name"))
                    .unwrap_or_else(|| "Ubisoft User".to_string());
                let payload = serde_json::json!({
                    "ticket": t,
                    "userId": user_id,
                    "name": name,
                }).to_string();
                let _ = app_handle_clone.emit("ubisoft-ticket-detected", payload);
                if let Some(w) = app_handle_clone.get_webview_window("ubisoft_login") {
                    let _ = w.close();
                }
                return false;
            }
        }

        true
    })
    .build()
    .map_err(|e| e.to_string())?;

    Ok(())
}

pub async fn authenticate_ubisoft_ticket_core(
    db: &Database,
    payload: &str,
) -> Result<LibraryIntegration, String> {
    let mut integration = db.get_integration("ubisoft").unwrap_or_default();
    let (ticket, user_id, username) = if payload.trim().starts_with('{') {
        let j: serde_json::Value = serde_json::from_str(payload.trim()).map_err(|e| e.to_string())?;
        (
            j["ticket"]
                .as_str()
                .or_else(|| j["rememberMeTicket"].as_str())
                .unwrap_or("")
                .to_string(),
            j["userId"]
                .as_str()
                .or_else(|| j["profileId"].as_str())
                .unwrap_or("ubisoft_user")
                .to_string(),
            j["name"]
                .as_str()
                .or_else(|| j["username"].as_str())
                .unwrap_or("Ubisoft User")
                .to_string(),
        )
    } else {
        (
            payload.trim().to_string(),
            "ubisoft_user".to_string(),
            "Ubisoft User".to_string(),
        )
    };

    if ticket.is_empty() {
        return Err("Missing Ubisoft authentication ticket".to_string());
    }

    integration.provider = "ubisoft".to_string();
    integration.account_id = Some(user_id);
    integration.username = Some(username);
    integration.is_authenticated = true;
    integration.access_token = Some(ticket);

    db.save_integration(&integration)?;
    Ok(integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn authenticate_ubisoft_ticket(
    payload: String,
    state: State<'_, AppState>,
) -> Result<LibraryIntegration, String> {
    authenticate_ubisoft_ticket_core(&state.db, &payload).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn open_amazon_login_window(app_handle: AppHandle) -> Result<(), String> {
    if let Some(existing) = app_handle.get_webview_window("amazon_login") {
        let _ = existing.set_focus();
        return Ok(());
    }

    let (login_url, _, _, _) = AmazonScanner::build_login_params();
    let url: Url = login_url.parse().map_err(|e| format!("{:?}", e))?;
    let app_handle_clone = app_handle.clone();

    WebviewWindowBuilder::new(
        &app_handle,
        "amazon_login",
        WebviewUrl::External(url),
    )
    .title("Sign In to Amazon Games")
    .inner_size(760.0, 680.0)
    .center()
    .resizable(true)
    .user_agent("Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) @amzn/aga-electron-platform/1.0.0 Chrome/78.0.3904.130 Electron/7.1.9 Safari/537.36")
    .on_navigation(move |nav_url| {
        let url_str = nav_url.as_str();
        if url_str.contains("openid.oa2.authorization_code=") {
            if let Some(pos) = url_str.find("openid.oa2.authorization_code=") {
                let raw = &url_str[pos + "openid.oa2.authorization_code=".len()..];
                let code = raw.split('&').next().unwrap_or("").to_string();
                if !code.is_empty() {
                    let decoded = scanner::providers::url_decode(&code);
                    let _ = app_handle_clone.emit("amazon-code-detected", decoded);
                    if let Some(w) = app_handle_clone.get_webview_window("amazon_login") {
                        let _ = w.close();
                    }
                    return false;
                }
            }
        }
        true
    })
    .build()
    .map_err(|e| e.to_string())?;

    Ok(())
}

pub async fn authenticate_amazon_code_core(
    db: &Database,
    code: &str,
) -> Result<LibraryIntegration, String> {
    let mut integration = db.get_integration("amazon").unwrap_or_default();
    let clean_code = if let Some(pos) = code.find("openid.oa2.authorization_code=") {
        let rest = &code[pos + "openid.oa2.authorization_code=".len()..];
        let raw = rest.split('&').next().unwrap_or(code.trim());
        scanner::providers::url_decode(raw)
    } else {
        code.trim().to_string()
    };

    let auth = AmazonScanner::exchange_code_for_token(&clean_code).await?;

    integration.provider = "amazon".to_string();
    integration.account_id = Some(auth.account_id);
    integration.username = Some(auth.display_name);
    integration.is_authenticated = true;
    integration.access_token = Some(auth.access_token);
    integration.refresh_token = auth.refresh_token;

    db.save_integration(&integration)?;
    Ok(integration)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn authenticate_amazon_code(
    code: String,
    state: State<'_, AppState>,
) -> Result<LibraryIntegration, String> {
    authenticate_amazon_code_core(&state.db, &code).await
}

async fn enrich_scanned_provider_game(
    game: &mut Game,
    igdb_creds: &Option<(String, String)>,
) {
    let current_status = game.completion_status.as_deref().unwrap_or("Auto");
    if game.playtime_seconds > 0 && (current_status == "Auto" || current_status == "Not Played") {
        game.completion_status = Some("Played".to_string());
    }

    if let Some((ref cid, ref csec)) = igdb_creds {
        if game.cover_image.is_none() || game.description.is_none() || game.background_image.is_none() {
            if let Ok(meta) = metadata::igdb::IgdbFetcher::fetch_metadata(
                cid,
                csec,
                &game.title,
                Some(&["PC (Microsoft Windows)".to_string()]),
            )
            .await
            {
                apply_igdb_meta(game, meta);
            }
        }
    }

    if game.cover_image.is_none() || game.description.is_none() {
        if let Ok(meta) = EpicMetadataFetcher::fetch_metadata_by_title(&game.title).await {
            if game.cover_image.is_none() {
                game.cover_image = meta.cover_image;
            }
            if game.background_image.is_none() {
                game.background_image = meta.background_image;
            }
            if game.description.is_none() {
                game.description = meta.description;
            }
            if game.developer.is_none() {
                game.developer = meta.developer;
            }
            if game.publisher.is_none() {
                game.publisher = meta.publisher;
            }
            if game.release_date.is_none() {
                game.release_date = meta.release_date;
            }
            if game.tags.is_empty() {
                game.tags = meta.tags;
            }
            if game.genres.is_empty() {
                game.genres = meta.genres;
            }
        }
    }

    if game.hltb_main.is_none() {
        if let Some(hltb) = HltbFetcher::fetch_hltb(&game.title).await {
            game.hltb_main = Some(hltb.main_story_hours);
            game.hltb_extra = Some(hltb.main_extra_hours);
            game.hltb_completionist = Some(hltb.completionist_hours);
        }
    }

    if game.critic_score.is_none() || game.community_score.is_none() {
        let scores = ScoreEnrichmentEngine::resolve_scores_for_game(
            &game.title,
            &game.source,
            game.source_id.as_deref(),
        )
        .await;

        if game.critic_score.is_none() && scores.critic_score.is_some() {
            game.critic_score = scores.critic_score;
        }
        if game.community_score.is_none() && scores.community_score.is_some() {
            game.community_score = scores.community_score;
        }
    }
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn scan_provider_library(
    provider: String,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<ScanResult, String> {
    scan_provider_library_core(&provider, Some(&app_handle), &state.db).await
}

pub async fn scan_provider_library_core(
    provider: &str,
    app_handle: Option<&AppHandle>,
    db: &Arc<Database>,
) -> Result<ScanResult, String> {
    let prov = provider.to_lowercase();
    if prov == "steam" {
        return scan_steam_library_core(db).await;
    }
    if prov == "epic" {
        return scan_epic_library_core(db).await;
    }

    let integration = db.get_integration(&prov).unwrap_or_default();
    let app_cfg = db.get_app_config().unwrap_or_default();
    let igdb_creds = match (app_cfg.igdb_client_id, app_cfg.igdb_client_secret) {
        (Some(cid), Some(sec)) if !cid.trim().is_empty() && !sec.trim().is_empty() => {
            Some((cid.trim().to_string(), sec.trim().to_string()))
        }
        _ => None,
    };

    let mut installed_games: Vec<Game> = Vec::new();
    let mut uninstalled_games: Vec<Game> = Vec::new();

    match prov.as_str() {
        "gog" => {
            if integration.import_installed {
                installed_games = GogScanner::scan_installed_games()?;
            }
            let installed_ids: std::collections::HashSet<String> = installed_games
                .iter()
                .filter_map(|g| g.source_id.clone())
                .collect();

            if integration.is_authenticated {
                let mut token = integration.access_token.clone().unwrap_or_default();
                let uname = integration.username.as_deref();
                let uid = integration.account_id.as_deref();

                // Also merge cloud stats into installed games if authenticated
                if let (Some(u), Some(id)) = (uname, uid) {
                    let (cloud_pt, cloud_lp) = GogScanner::fetch_cloud_stats(u, id, &token).await;
                    for g in &mut installed_games {
                        if let Some(ref sid) = g.source_id {
                            if let Some(&cpt) = cloud_pt.get(sid) {
                                if cpt > g.playtime_seconds {
                                    g.playtime_seconds = cpt;
                                }
                            }
                            if g.last_played.is_none() {
                                g.last_played = cloud_lp.get(sid).cloned();
                            }
                        }
                    }
                }

                if integration.import_uninstalled {
                    let owned_res = GogScanner::fetch_owned_games(&token, uname, uid).await;
                    let all_owned = match owned_res {
                        Ok(list) => list,
                        Err(_) => {
                            if let Some(ref rtok) = integration.refresh_token {
                                if let Ok(new_auth) = GogScanner::refresh_access_token(rtok).await {
                                    let mut upd = integration.clone();
                                    upd.access_token = Some(new_auth.access_token.clone());
                                    upd.refresh_token = new_auth.refresh_token;
                                    let _ = db.save_integration(&upd);
                                    token = new_auth.access_token;
                                    GogScanner::fetch_owned_games(&token, uname, uid).await.unwrap_or_default()
                                } else {
                                    Vec::new()
                                }
                            } else {
                                Vec::new()
                            }
                        }
                    };
                    uninstalled_games = all_owned
                        .into_iter()
                        .filter(|g| {
                            g.source_id
                                .as_ref()
                                .map(|id| !installed_ids.contains(id))
                                .unwrap_or(true)
                        })
                        .collect();
                }
            }
        }
        "xbox" => {
            if integration.import_installed {
                installed_games = XboxScanner::scan_installed_games()?;
            }
            if integration.is_authenticated {
                let mut xuid = integration.account_id.clone().unwrap_or_default();
                let mut auth_header = integration.access_token.clone().unwrap_or_default();

                let mut cloud_res = XboxScanner::fetch_cloud_library(&xuid, &auth_header).await;
                if cloud_res.is_err() {
                    if let Some(ref rtok) = integration.refresh_token {
                        if let Ok(new_auth) = XboxScanner::refresh_xbox_auth(rtok).await {
                            let mut upd = integration.clone();
                            upd.account_id = Some(new_auth.account_id.clone());
                            upd.access_token = Some(new_auth.access_token.clone());
                            if new_auth.refresh_token.is_some() {
                                upd.refresh_token = new_auth.refresh_token;
                            }
                            let _ = db.save_integration(&upd);
                            xuid = new_auth.account_id;
                            auth_header = new_auth.access_token;
                            cloud_res = XboxScanner::fetch_cloud_library(&xuid, &auth_header).await;
                        }
                    }
                }

                if let Ok(cloud) = cloud_res {
                    // Merge cloud playtime & last_played into installed Xbox games by title match
                    for inst in &mut installed_games {
                        if let Some(cg) = cloud.iter().find(|c| c.title.eq_ignore_ascii_case(&inst.title)) {
                            if cg.playtime_seconds > inst.playtime_seconds {
                                inst.playtime_seconds = cg.playtime_seconds;
                            }
                            if inst.last_played.is_none() && cg.last_played.is_some() {
                                inst.last_played = cg.last_played.clone();
                            }
                            if inst.cover_image.is_none() && cg.cover_image.is_some() {
                                inst.cover_image = cg.cover_image.clone();
                            }
                            if inst.description.is_none() && cg.description.is_some() {
                                inst.description = cg.description.clone();
                            }
                        }
                    }

                    if integration.import_uninstalled {
                        let installed_titles: std::collections::HashSet<String> = installed_games
                            .iter()
                            .map(|g| g.title.to_lowercase())
                            .collect();
                        uninstalled_games = cloud
                            .into_iter()
                            .filter(|g| !installed_titles.contains(&g.title.to_lowercase()))
                            .collect();
                    }
                }
            }
        }
        "battlenet" => {
            if integration.import_installed {
                installed_games = BattleNetScanner::scan_installed_games()?;
            }
            if integration.is_authenticated && integration.import_uninstalled {
                if let Some(ref payload) = integration.access_token {
                    if let Ok(cloud) = BattleNetScanner::parse_cloud_games_json(payload) {
                        let installed_codes: std::collections::HashSet<String> = installed_games
                            .iter()
                            .filter_map(|g| g.source_id.clone())
                            .collect();
                        let installed_titles: std::collections::HashSet<String> = installed_games
                            .iter()
                            .map(|g| g.title.to_lowercase())
                            .collect();
                        uninstalled_games = cloud
                            .into_iter()
                            .filter(|g| {
                                let code_ok = g.source_id.as_ref().map(|c| !installed_codes.contains(c)).unwrap_or(true);
                                code_ok && !installed_titles.contains(&g.title.to_lowercase())
                            })
                            .collect();
                    }
                }
            }
        }
        "ea" => {
            if integration.import_installed {
                installed_games = EaScanner::scan_installed_games()?;
            }
            if integration.is_authenticated {
                if let (Some(ref pid), Some(ref token)) = (&integration.account_id, &integration.access_token) {
                    if let Ok(cloud) = EaScanner::fetch_cloud_library(pid, token).await {
                        // Merge cloud playtime & last_played into installed EA games, or promote cloud games detected as installed via installCheckOverride!
                        for cg in cloud {
                            if let Some(inst) = installed_games.iter_mut().find(|i| {
                                i.source_id == cg.source_id || i.title.eq_ignore_ascii_case(&cg.title)
                            }) {
                                if cg.playtime_seconds > inst.playtime_seconds {
                                    inst.playtime_seconds = cg.playtime_seconds;
                                }
                                if inst.last_played.is_none() && cg.last_played.is_some() {
                                    inst.last_played = cg.last_played.clone();
                                }
                                if inst.cover_image.is_none() && cg.cover_image.is_some() {
                                    inst.cover_image = cg.cover_image.clone();
                                }
                                if cg.source_id.is_some() {
                                    inst.source_id = cg.source_id.clone();
                                }
                            } else if cg.is_installed {
                                if integration.import_installed {
                                    installed_games.push(cg);
                                }
                            } else if integration.import_uninstalled {
                                uninstalled_games.push(cg);
                            }
                        }
                    }
                }
            }
        }
        "ubisoft" => {
            if integration.import_installed {
                installed_games = UbisoftScanner::scan_installed_games()?;
            }
            let installed_ids: std::collections::HashSet<String> = installed_games
                .iter()
                .filter_map(|g| g.source_id.clone())
                .collect();

            if integration.is_authenticated {
                if let Some(ref ticket) = integration.access_token {
                    if let Ok(cloud) = UbisoftScanner::fetch_cloud_library(ticket).await {
                        for inst in &mut installed_games {
                            if let Some(cg) = cloud.iter().find(|c| c.title.eq_ignore_ascii_case(&inst.title)) {
                                if cg.playtime_seconds > inst.playtime_seconds {
                                    inst.playtime_seconds = cg.playtime_seconds;
                                }
                                if inst.last_played.is_none() && cg.last_played.is_some() {
                                    inst.last_played = cg.last_played.clone();
                                }
                                if inst.cover_image.is_none() && cg.cover_image.is_some() {
                                    inst.cover_image = cg.cover_image.clone();
                                }
                            }
                        }

                        if integration.import_uninstalled {
                            let installed_titles: std::collections::HashSet<String> = installed_games
                                .iter()
                                .map(|g| g.title.to_lowercase())
                                .collect();
                            uninstalled_games = cloud
                                .into_iter()
                                .filter(|g| !installed_titles.contains(&g.title.to_lowercase()))
                                .collect();
                        }
                    }
                }
            }

            if integration.import_uninstalled && uninstalled_games.is_empty() {
                uninstalled_games = UbisoftScanner::scan_local_configurations_owned(&installed_ids);
            }
        }
        "riot" => {
            if integration.import_installed {
                installed_games = RiotScanner::scan_installed_games()?;
            }
            let riot_present = !installed_games.is_empty() || RiotScanner::find_riot_client_exe().is_some();
            if integration.import_uninstalled && (integration.is_authenticated || (riot_present && integration.last_sync.is_some())) {
                let installed_ids: std::collections::HashSet<String> = installed_games
                    .iter()
                    .filter_map(|g| g.source_id.clone())
                    .collect();
                uninstalled_games = RiotScanner::get_uninstalled_catalog(&installed_ids);
            }
        }
        "amazon" => {
            let local_all = AmazonScanner::scan_installed_games()?;
            if integration.import_installed {
                installed_games = local_all.iter().filter(|g| g.is_installed).cloned().collect();
            }
            let installed_titles: std::collections::HashSet<String> = installed_games
                .iter()
                .map(|g| g.title.to_lowercase())
                .collect();

            if integration.import_uninstalled {
                if integration.is_authenticated {
                    if let Some(ref token) = integration.access_token {
                        if let Ok(cloud) = AmazonScanner::fetch_cloud_library(token).await {
                            uninstalled_games = cloud
                                .into_iter()
                                .filter(|g| !installed_titles.contains(&g.title.to_lowercase()))
                                .collect();
                        }
                    }
                }
                if uninstalled_games.is_empty() {
                    uninstalled_games = local_all
                        .into_iter()
                        .filter(|g| !g.is_installed && !installed_titles.contains(&g.title.to_lowercase()))
                        .collect();
                }
            }
        }
        "googleplay" => {
            if integration.import_installed {
                installed_games = GooglePlayScanner::scan_installed_games()?;
            }
        }
        "roblox" => {
            if integration.import_installed {
                installed_games = RobloxScanner::scan_installed_games()?;
            }
        }
        _ => return Err(format!("Unsupported provider: {}", provider)),
    }

    let installed_count = installed_games.len();
    let uninstalled_count = uninstalled_games.len();
    let existing_map: std::collections::HashMap<String, Game> = db
        .get_all_games()
        .unwrap_or_default()
        .into_iter()
        .map(|g| (g.id.clone(), g))
        .collect();
    let current_device_id = db.get_or_create_device_id().unwrap_or_default();

    let needs_enrichment = |existing: Option<&Game>| -> bool {
        match existing {
            None => true,
            Some(eg) => {
                eg.cover_image.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true)
                    || eg.description.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true)
                    || eg.background_image.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true)
            }
        }
    };

    for mut game in installed_games {
        if needs_enrichment(existing_map.get(&game.id)) {
            enrich_scanned_provider_game(&mut game, &igdb_creds).await;
        }
        preserve_and_detect_scanned_provenance(
            &mut game,
            &existing_map,
            &current_device_id,
        );
        let _ = db.upsert_game(&game);
        if let Some(app) = app_handle {
            let emitted = db.get_game_by_id(&game.id).ok().flatten().unwrap_or(game);
            let _ = app.emit("game-updated", &emitted);
        }
    }

    for mut game in uninstalled_games {
        if needs_enrichment(existing_map.get(&game.id)) {
            enrich_scanned_provider_game(&mut game, &igdb_creds).await;
        }
        preserve_and_detect_scanned_provenance(
            &mut game,
            &existing_map,
            &current_device_id,
        );
        let _ = db.upsert_game(&game);
        if let Some(app) = app_handle {
            let emitted = db.get_game_by_id(&game.id).ok().flatten().unwrap_or(game);
            let _ = app.emit("game-updated", &emitted);
        }
    }

    let mut updated_integration = db.get_integration(&prov).unwrap_or(integration);
    updated_integration.provider = prov;
    updated_integration.last_sync = Some(chrono::Local::now().format("%Y-%m-%d %H:%M").to_string());
    let _ = db.save_integration(&updated_integration);

    Ok(ScanResult {
        count: installed_count + uninstalled_count,
        installed: installed_count,
        uninstalled: uninstalled_count,
    })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn sync_all_libraries(
    playtime_only: Option<bool>,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<ScanResult, String> {
    sync_all_libraries_core(Some(&app_handle), &state.db, playtime_only.unwrap_or(false)).await
}

pub async fn sync_all_libraries_core(
    app_handle: Option<&AppHandle>,
    db: &Arc<Database>,
    playtime_only: bool,
) -> Result<ScanResult, String> {
    // 1. Gaming-aware guard: if any game launched via OpenPlay is running, pause/defer immediately
    let sink = app_handle.map(|a| crate::launcher::LauncherEventSink::Tauri(a.clone()));
    let running = GameLauncher::get_running_games(sink.as_ref(), Some(db));
    if !running.is_empty() {
        eprintln!("[BackgroundSync] Deferred: active game process running: {:?}", running);
        return Ok(ScanResult { count: 0, installed: 0, uninstalled: 0 });
    }

    if let Some(app) = app_handle {
        let _ = app.emit("library-sync-started", serde_json::json!({ "playtime_only": playtime_only }));
    }

    if playtime_only {
        // Fast periodic playtime/recency sync (only updates timestamps, zero disk/metadata overhead)
        let mut total_updated = 0usize;
        let current_device_id = db.get_or_create_device_id().unwrap_or_default();

        // A. Steam: read localconfig.vdf in milliseconds
        if let Some(steam_dir) = SteamScanner::find_steam_install_dir() {
            let history = SteamScanner::get_user_play_history(&steam_dir);
            if let Ok(mut all_games) = db.get_all_games() {
                for g in &mut all_games {
                    if g.source.eq_ignore_ascii_case("steam") {
                        if let Some(ref sid) = g.source_id {
                            if let Some((pt, lp)) = history.get(sid) {
                                let allow_ext = !g.is_installed;
                                if apply_remote_play_update(
                                    g,
                                    lp.as_deref(),
                                    Some(*pt),
                                    allow_ext,
                                    &current_device_id,
                                ) {
                                    let _ = db.upsert_game(g);
                                    if let Some(app) = app_handle {
                                        let _ = app.emit("game-updated", &g);
                                    }
                                    total_updated += 1;
                                }
                            }
                        }
                    }
                }
            }
        }

        // B. Epic: fetch live cloud playtimes if authenticated
        let epic_int = db.get_integration("epic").unwrap_or_default();
        if epic_int.is_authenticated && epic_int.sync_playtime {
            if let (Some(aid), Some(tok)) = (epic_int.account_id.as_deref(), epic_int.access_token.as_deref()) {
                if let Ok(pts) = EpicScanner::fetch_playtime(aid, tok).await {
                    let last_played_map = EpicScanner::get_user_last_played();
                    if let Ok(mut all_games) = db.get_all_games() {
                        for g in &mut all_games {
                            if g.source.eq_ignore_ascii_case("epic") {
                                if let Some(ref sid) = g.source_id {
                                    let pt_opt = pts.get(sid).or_else(|| pts.get(&sid.to_lowercase())).copied();
                                    let lp_opt = last_played_map
                                        .get(sid)
                                        .or_else(|| last_played_map.get(&sid.to_lowercase()))
                                        .map(|s| s.as_str());
                                    let allow_ext = !g.is_installed;
                                    if apply_remote_play_update(
                                        g,
                                        lp_opt,
                                        pt_opt,
                                        allow_ext,
                                        &current_device_id,
                                    ) {
                                        let _ = db.upsert_game(g);
                                        if let Some(app) = app_handle {
                                            let _ = app.emit("game-updated", &g);
                                        }
                                        total_updated += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // C. GOG: fetch cloud stats if authenticated
        let gog_int = db.get_integration("gog").unwrap_or_default();
        if gog_int.is_authenticated {
            if let (Some(u), Some(id), Some(tok)) = (gog_int.username.as_deref(), gog_int.account_id.as_deref(), gog_int.access_token.as_deref()) {
                let (cloud_pt, cloud_lp) = GogScanner::fetch_cloud_stats(u, id, tok).await;
                if let Ok(mut all_games) = db.get_all_games() {
                    for g in &mut all_games {
                        if g.source.eq_ignore_ascii_case("gog") {
                            if let Some(ref sid) = g.source_id {
                                let pt_opt = cloud_pt.get(sid).copied();
                                let lp_opt = cloud_lp.get(sid).map(|s| s.as_str());
                                let allow_ext = !g.is_installed;
                                if apply_remote_play_update(
                                    g,
                                    lp_opt,
                                    pt_opt,
                                    allow_ext,
                                    &current_device_id,
                                ) {
                                    let _ = db.upsert_game(g);
                                    if let Some(app) = app_handle {
                                        let _ = app.emit("game-updated", &g);
                                    }
                                    total_updated += 1;
                                }
                            }
                        }
                    }
                }
            }
        }

        // D. Xbox: fetch cloud stats if authenticated
        let xbox_int = db.get_integration("xbox").unwrap_or_default();
        if xbox_int.is_authenticated {
            if let (Some(xuid), Some(tok)) = (xbox_int.account_id.as_deref(), xbox_int.access_token.as_deref()) {
                if let Ok(cloud) = XboxScanner::fetch_cloud_library(xuid, tok).await {
                    if let Ok(mut all_games) = db.get_all_games() {
                        for g in &mut all_games {
                            if g.source.eq_ignore_ascii_case("xbox") {
                                if let Some(cg) = cloud.iter().find(|c| c.title.eq_ignore_ascii_case(&g.title)) {
                                    let allow_ext = !g.is_installed;
                                    if apply_remote_play_update(
                                        g,
                                        cg.last_played.as_deref(),
                                        Some(cg.playtime_seconds),
                                        allow_ext,
                                        &current_device_id,
                                    ) {
                                        let _ = db.upsert_game(g);
                                        if let Some(app) = app_handle {
                                            let _ = app.emit("game-updated", &g);
                                        }
                                        total_updated += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // E. RetroAchievements: sync played games, playtime, last played, and achievements if configured
        let ra_creds = db.get_app_config().ok().and_then(|cfg| {
            let u = cfg.retroachievements_username.as_deref().unwrap_or("").trim().to_string();
            let k = cfg.retroachievements_api_key.as_deref().unwrap_or("").trim().to_string();
            if !u.is_empty() && !k.is_empty() { Some((u, k)) } else { None }
        });
        if let Some((ra_user, ra_key)) = ra_creds {
            let sink = app_handle.map(|a| crate::launcher::LauncherEventSink::Tauri(a.clone()));
            let running = GameLauncher::get_running_games(sink.as_ref(), Some(db));
            if running.is_empty() {
                if let Err(e) = sync_retroachievements_core(app_handle, db, &ra_user, &ra_key).await {
                    let msg = format!("Notice while syncing RetroAchievements: {}", e);
                    eprintln!("[BackgroundSync] {}", msg);
                    crate::app_log::record("warn", "BackgroundSync", &msg);
                }
            }
        }

        if let Some(app) = app_handle {
            let _ = app.emit("library-sync-complete", serde_json::json!({
                "playtime_only": true,
                "updated": total_updated
            }));
        }

        return Ok(ScanResult {
            count: total_updated,
            installed: total_updated,
            uninstalled: 0,
        });
    }

    // Full Library Scan (on startup or manual refresh across all providers)
    let providers = ["steam", "epic", "gog", "xbox", "battlenet", "ea", "ubisoft", "riot", "amazon"];
    let mut total_res = ScanResult { count: 0, installed: 0, uninstalled: 0 };

    for p in providers {
        // Gaming guard check before each provider
        let sink = app_handle.map(|a| crate::launcher::LauncherEventSink::Tauri(a.clone()));
        let running = GameLauncher::get_running_games(sink.as_ref(), Some(db));
        if !running.is_empty() {
            eprintln!("[BackgroundSync] Aborting remaining sync: game launched ({:?})", running);
            break;
        }

        match scan_provider_library_core(p, app_handle, db).await {
            Ok(res) => {
                total_res.count += res.count;
                total_res.installed += res.installed;
                total_res.uninstalled += res.uninstalled;
            }
            Err(e) => {
                // Silent logging, never interrupt the user
                let msg = format!("Notice while scanning provider '{}': {}", p, e);
                eprintln!("[BackgroundSync] {}", msg);
                crate::app_log::record("warn", "BackgroundSync", &msg);
            }
        }
    }

    // Sync RetroAchievements if configured (respecting gaming guard)
    let ra_creds = db.get_app_config().ok().and_then(|cfg| {
        let u = cfg.retroachievements_username.as_deref().unwrap_or("").trim().to_string();
        let k = cfg.retroachievements_api_key.as_deref().unwrap_or("").trim().to_string();
        if !u.is_empty() && !k.is_empty() { Some((u, k)) } else { None }
    });
    if let Some((ra_user, ra_key)) = ra_creds {
        let sink = app_handle.map(|a| crate::launcher::LauncherEventSink::Tauri(a.clone()));
        let running = GameLauncher::get_running_games(sink.as_ref(), Some(db));
        if running.is_empty() {
            if let Err(e) = sync_retroachievements_core(app_handle, db, &ra_user, &ra_key).await {
                let msg = format!("Notice while syncing RetroAchievements: {}", e);
                eprintln!("[BackgroundSync] {}", msg);
                crate::app_log::record("warn", "BackgroundSync", &msg);
            }
        }
    }

    // Rescan configured Emulation console ROM folders (respecting gaming guard)
    if let Ok(consoles) = db.get_configured_consoles() {
        for console in consoles {
            let sink = app_handle.map(|a| crate::launcher::LauncherEventSink::Tauri(a.clone()));
            let running = GameLauncher::get_running_games(sink.as_ref(), Some(db));
            if !running.is_empty() {
                eprintln!("[BackgroundSync] Aborting console ROM sync: game launched ({:?})", running);
                break;
            }
            let app_clone = app_handle.cloned();
            match scan_and_import_console_roms_core(db, &console.id, move |g| {
                if let Some(ref app) = app_clone {
                    let _ = app.emit("game-updated", g);
                }
            })
            .await
            {
                Ok(added) => {
                    total_res.count += added as usize;
                    total_res.installed += added as usize;
                }
                Err(e) => {
                    let msg = format!("Notice while scanning console '{}': {}", console.name, e);
                    eprintln!("[BackgroundSync] {}", msg);
                    crate::app_log::record("warn", "BackgroundSync", &msg);
                }
            }
        }
    }

    if let Some(app) = app_handle {
        let _ = app.emit("library-sync-complete", serde_json::json!({
            "playtime_only": false,
            "count": total_res.count,
            "installed": total_res.installed,
            "uninstalled": total_res.uninstalled
        }));
    }

    Ok(total_res)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn clear_all_games(state: State<'_, AppState>) -> Result<(), String> {
    state.db.clear_all_games()
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn fetch_game_metadata(game_id: String, state: State<'_, AppState>) -> Result<Game, String> {
    let mut game = state
        .db
        .get_game_by_id(&game_id)?
        .ok_or_else(|| "Game not found".to_string())?;

    if game.source.to_lowercase() == "steam" {
        if let Some(ref appid) = game.source_id {
            if let Ok(meta) = SteamMetadataFetcher::fetch_metadata_for_appid(appid).await {
                SteamMetadataFetcher::apply_metadata(&mut game, meta);
            }
        }
    } else if game.source.to_lowercase() == "epic" {
        if let Ok(meta) = EpicMetadataFetcher::fetch_metadata_by_title(&game.title).await {
            if game.cover_image.is_none() || game.cover_image.as_deref().unwrap_or("").starts_with("data:") {
                game.cover_image = meta.cover_image;
            }
            if game.background_image.is_none() {
                game.background_image = meta.background_image;
            }
            if game.description.is_none() {
                game.description = meta.description;
            }
            if game.developer.is_none() {
                game.developer = meta.developer;
            }
            if game.publisher.is_none() {
                game.publisher = meta.publisher;
            }
            if game.release_date.is_none() {
                game.release_date = meta.release_date;
            }
            if game.tags.is_empty() {
                game.tags = meta.tags;
            }
            if game.genres.is_empty() {
                game.genres = meta.genres;
            }
        }
    }

    // Also enrich with HowLongToBeat if not already fetched
    if game.hltb_main.is_none() {
        if let Some(hltb) = HltbFetcher::fetch_hltb(&game.title).await {
            game.hltb_main = Some(hltb.main_story_hours);
            game.hltb_extra = Some(hltb.main_extra_hours);
            game.hltb_completionist = Some(hltb.completionist_hours);
        }
    }

    // Also enrich with critic & community scores if missing
    if game.critic_score.is_none() || game.community_score.is_none() {
        let scores = ScoreEnrichmentEngine::resolve_scores_for_game(
            &game.title,
            &game.source,
            game.source_id.as_deref(),
        ).await;

        if game.critic_score.is_none() && scores.critic_score.is_some() {
            game.critic_score = scores.critic_score;
        }
        if game.community_score.is_none() && scores.community_score.is_some() {
            game.community_score = scores.community_score;
        }
    }

    state.db.save_game_exact(&game)?;
    Ok(game)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_steam_current_players(appid: String) -> Result<u32, String> {
    SteamMetadataFetcher::fetch_current_players(&appid).await
}

pub async fn get_game_current_players_core(
    title: Option<String>,
    appid: Option<serde_json::Value>,
) -> Result<u32, String> {
    let resolved_appid = if let Some(ref val) = appid {
        if let Some(s) = val.as_str() {
            let trimmed = s.trim();
            if !trimmed.is_empty() && trimmed.chars().all(|c| c.is_ascii_digit()) {
                Some(trimmed.to_string())
            } else {
                None
            }
        } else if let Some(n) = val.as_u64() {
            Some(n.to_string())
        } else if let Some(n) = val.as_i64() {
            Some(n.to_string())
        } else {
            None
        }
    } else {
        None
    };

    let final_aid = match resolved_appid {
        Some(aid) => Some(aid),
        None => {
            if let Some(ref t) = title {
                SteamMetadataFetcher::search_appid_by_title(t).await
            } else {
                None
            }
        }
    };

    if let Some(aid) = final_aid {
        SteamMetadataFetcher::fetch_current_players(&aid).await
    } else {
        Err("Could not resolve Steam App ID for player count".to_string())
    }
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_game_current_players(
    title: Option<String>,
    appid: Option<serde_json::Value>,
) -> Result<u32, String> {
    get_game_current_players_core(title, appid).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_steam_news(appid: String) -> Result<Vec<SteamNewsItem>, String> {
    SteamMetadataFetcher::fetch_game_news(&appid).await
}

pub async fn get_game_news_core(
    game_id: Option<String>,
    title: Option<String>,
    appid: Option<serde_json::Value>,
) -> Result<Vec<SteamNewsItem>, String> {
    let _ = game_id;
    let resolved_appid = if let Some(ref val) = appid {
        if let Some(s) = val.as_str() {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                Some(trimmed.to_string())
            } else {
                None
            }
        } else if let Some(n) = val.as_u64() {
            Some(n.to_string())
        } else if let Some(n) = val.as_i64() {
            Some(n.to_string())
        } else {
            None
        }
    } else {
        None
    };

    let final_aid = match resolved_appid {
        Some(aid) => Some(aid),
        None => {
            if let Some(ref t) = title {
                SteamMetadataFetcher::search_appid_by_title(t).await
            } else {
                None
            }
        }
    };

    if let Some(aid) = final_aid {
        SteamMetadataFetcher::fetch_game_news(&aid).await
    } else {
        Ok(Vec::new())
    }
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_game_news(
    game_id: Option<String>,
    title: Option<String>,
    appid: Option<serde_json::Value>,
) -> Result<Vec<SteamNewsItem>, String> {
    get_game_news_core(game_id, title, appid).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_store_trailers(title: String, appid: Option<String>) -> Result<Vec<GameTrailer>, String> {
    SteamMetadataFetcher::fetch_store_trailers(&title, appid.as_deref()).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_game_hltb(
    game_id: Option<String>,
    title: String,
    state: State<'_, AppState>,
) -> Result<Option<HltbData>, String> {
    if let Some(hltb) = HltbFetcher::fetch_hltb(&title).await {
        if let Some(ref gid) = game_id {
            if let Ok(all) = state.db.get_all_games() {
                if let Some(mut game) = all.into_iter().find(|g| g.id == *gid) {
                    game.hltb_main = Some(hltb.main_story_hours);
                    game.hltb_extra = Some(hltb.main_extra_hours);
                    game.hltb_completionist = Some(hltb.completionist_hours);
                    let _ = state.db.upsert_game(&game);
                }
            }
        }
        Ok(Some(hltb))
    } else {
        Ok(None)
    }
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn search_steamgriddb(
    appid: Option<String>,
    source: Option<String>,
    title: Option<String>,
    asset_type: String,
    sgdb_game_id: Option<u64>,
    state: State<'_, AppState>,
) -> Result<Vec<SteamGridDBAsset>, String> {
    let key = state.db.get_setting("steamgriddb_key")?
        .ok_or_else(|| "Please configure your SteamGridDB API key in Settings -> APIs & Services".to_string())?;

    if key.trim().is_empty() {
        return Err("SteamGridDB API key is empty. Configure it in Settings -> APIs & Services.".to_string());
    }

    let config = state.db.get_app_config().unwrap_or_default();
    let nsfw = config.steamgriddb_nsfw.unwrap_or(false);

    let game_id = match sgdb_game_id {
        Some(id) if id > 0 => id,
        _ => {
            SteamGridDBClient::resolve_game_id(
                &key,
                source.as_deref(),
                appid.as_deref(),
                title.as_deref(),
            )
            .await?
        }
    };
    SteamGridDBClient::fetch_assets(&key, game_id, &asset_type, nsfw).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn search_steamgriddb_games(
    title: String,
    state: State<'_, AppState>,
) -> Result<Vec<SteamGridDBGameMatch>, String> {
    let key = state.db.get_setting("steamgriddb_key")?
        .ok_or_else(|| "Please configure your SteamGridDB API key in Settings -> APIs & Services".to_string())?;

    if key.trim().is_empty() {
        return Err("SteamGridDB API key is empty. Configure it in Settings -> APIs & Services.".to_string());
    }

    SteamGridDBClient::search_games(&key, &title).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_app_config(state: State<'_, AppState>) -> Result<AppConfig, String> {
    state.db.get_app_config()
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn save_app_config(config: AppConfig, state: State<'_, AppState>) -> Result<(), String> {
    state.db.save_app_config(&config)?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn save_steamgriddb_key(key: String, state: State<'_, AppState>) -> Result<(), String> {
    let trimmed = key.trim();
    state.db.set_setting("steamgriddb_key", trimmed)?;
    state.db.set_setting("ui_updated_at", &chrono::Utc::now().to_rfc3339())?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_steamgriddb_key(state: State<'_, AppState>) -> Result<Option<String>, String> {
    state.db.get_setting("steamgriddb_key")
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn save_igdb_keys(client_id: String, client_secret: String, state: State<'_, AppState>) -> Result<(), String> {
    state.db.set_setting("igdb_client_id", client_id.trim())?;
    state.db.set_setting("igdb_client_secret", client_secret.trim())?;
    state.db.set_setting("ui_updated_at", &chrono::Utc::now().to_rfc3339())?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_igdb_keys(state: State<'_, AppState>) -> Result<(Option<String>, Option<String>), String> {
    let cid = state.db.get_setting("igdb_client_id")?;
    let csec = state.db.get_setting("igdb_client_secret")?;
    Ok((cid, csec))
}

pub async fn fetch_metadata_from_source_core(
    title: &str,
    provider: &str,
    game_id: Option<&str>,
    db: &Database,
) -> Result<metadata::igdb::MetadataComparison, String> {
    let p_lower = provider.to_lowercase();
    match p_lower.as_str() {
        "steam" => {
            // Check if existing game in DB already has a valid numeric Steam AppID
            let mut resolved_appid: Option<String> = None;
            if let Some(gid) = game_id {
                if let Ok(all) = db.get_all_games() {
                    if let Some(g) = all.iter().find(|g| g.id == gid) {
                        if g.source.eq_ignore_ascii_case("steam") {
                            if let Some(ref sid) = g.source_id {
                                if sid.chars().all(|c| c.is_ascii_digit()) && !sid.is_empty() {
                                    resolved_appid = Some(sid.clone());
                                }
                            }
                        }
                    }
                }
            }

            let appid = match resolved_appid {
                Some(id) if title.trim().is_empty() => id,
                _ => SteamMetadataFetcher::search_appid_by_title(title)
                    .await
                    .or(resolved_appid)
                    .ok_or_else(|| format!("Could not find game '{}' on Steam Store", title))?,
            };
            let meta = SteamMetadataFetcher::fetch_metadata_for_appid(&appid).await?;

            let cover_image = meta.cover_image.clone().or_else(|| {
                Some(format!(
                    "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900_2x.jpg",
                    appid
                ))
            });
            let background_image = meta.background_image.clone().or_else(|| {
                Some(format!(
                    "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{}/library_hero.jpg",
                    appid
                ))
            });

            let links = vec![
                crate::models::GameLink {
                    title: "Steam Store".to_string(),
                    url: format!("https://store.steampowered.com/app/{}", appid),
                },
                crate::models::GameLink {
                    title: "Community Discussions".to_string(),
                    url: format!("https://steamcommunity.com/app/{}/discussions/", appid),
                },
            ];

            Ok(metadata::igdb::MetadataComparison {
                provider: "Steam".to_string(),
                title: Some(title.to_string()),
                description: meta.description,
                developer: meta.developer,
                publisher: meta.publisher,
                release_date: meta.release_date,
                genres: meta.genres.clone(),
                tags: meta.genres,
                features: meta.features,
                critic_score: meta.critic_score,
                community_score: meta.community_score,
                age_rating: meta.age_rating,
                series: None,
                cover_image,
                background_image,
                links,
            })
        }
        "epic" => {
            let meta = EpicMetadataFetcher::fetch_metadata_by_title(title).await?;
            let slug = EpicMetadataFetcher::make_slug(title);
            let links = vec![crate::models::GameLink {
                title: "Epic Games Store".to_string(),
                url: format!("https://store.epicgames.com/p/{}", slug),
            }];

            let scores = ScoreEnrichmentEngine::resolve_scores_for_game(title, "epic", None).await;

            Ok(metadata::igdb::MetadataComparison {
                provider: "Epic Games".to_string(),
                title: Some(title.to_string()),
                description: meta.description,
                developer: meta.developer,
                publisher: meta.publisher,
                release_date: meta.release_date,
                genres: meta.genres.clone(),
                tags: meta.tags,
                features: Vec::new(),
                critic_score: scores.critic_score,
                community_score: scores.community_score,
                age_rating: None,
                series: None,
                cover_image: meta.cover_image,
                background_image: meta.background_image,
                links,
            })
        }
        "igdb" => {
            let config = db.get_app_config().unwrap_or_default();
            let client_id = config
                .igdb_client_id
                .or_else(|| db.get_setting("igdb_client_id").ok().flatten())
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "IGDB Client ID not configured. Please enter your Twitch Client ID in Settings -> APIs & Services."
                        .to_string()
                })?;

            let client_secret = config
                .igdb_client_secret
                .or_else(|| db.get_setting("igdb_client_secret").ok().flatten())
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "IGDB Client Secret not configured. Please enter your Twitch Client Secret in Settings -> APIs & Services."
                        .to_string()
                })?;

            let platform_hint = if let Some(gid) = game_id {
                db.get_all_games().ok().and_then(|all| {
                    all.into_iter().find(|g| g.id == gid).map(|g| g.platforms)
                })
            } else {
                None
            };

            metadata::igdb::IgdbFetcher::fetch_metadata(
                &client_id,
                &client_secret,
                title,
                platform_hint.as_deref(),
            ).await
        }
        _ => Err(format!("Unsupported metadata provider: {}", provider)),
    }
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn fetch_metadata_from_source(
    title: String,
    provider: String,
    game_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<metadata::igdb::MetadataComparison, String> {
    fetch_metadata_from_source_core(&title, &provider, game_id.as_deref(), &state.db).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn apply_custom_artwork(
    game_id: String,
    cover_image: Option<String>,
    background_image: Option<String>,
    logo_image: Option<String>,
    icon_image: Option<String>,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<Game, String> {
    let mut game = state
        .db
        .get_game_by_id(&game_id)?
        .ok_or_else(|| "Game not found".to_string())?;

    if let Some(c) = cover_image {
        if !c.trim().is_empty() {
            game.cover_image = Some(c);
        }
    }
    if let Some(b) = background_image {
        if !b.trim().is_empty() {
            game.background_image = Some(b);
        }
    }
    if let Some(l) = logo_image {
        if !l.trim().is_empty() {
            game.logo_image = Some(l);
        }
    }
    if let Some(i) = icon_image {
        if !i.trim().is_empty() {
            game.icon_image = Some(i);
        }
    }

    game.updated_at = Some(chrono::Utc::now().to_rfc3339());
    state.db.save_game_exact(&game)?;
    let _ = app_handle.emit("game-updated", &game);
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(game)
}

pub async fn sync_all_metadata_core(
    db: &Database,
    installed_only: Option<bool>,
    on_update: impl Fn(&Game),
) -> Result<usize, String> {
    let only_installed = installed_only.unwrap_or(false);
    let all = db.get_all_games()?;
    let mut count = 0;
    for mut game in all {
        if only_installed && !game.is_installed {
            continue;
        }
        let needs_meta = game.description.is_none()
            || game.cover_image.is_none()
            || game.background_image.is_none()
            || game.genres.is_empty();
        let needs_hltb = game.hltb_main.is_none();

        let mut changed = false;
        if needs_meta {
            if game.source.to_lowercase() == "steam" {
                if let Some(ref appid) = game.source_id {
                    if let Ok(meta) = SteamMetadataFetcher::fetch_metadata_for_appid(appid).await {
                        if game.description.is_none() && meta.description.is_some() { game.description = meta.description; changed = true; }
                        if game.developer.is_none() && meta.developer.is_some() { game.developer = meta.developer; changed = true; }
                        if game.publisher.is_none() && meta.publisher.is_some() { game.publisher = meta.publisher; changed = true; }
                        if game.release_date.is_none() && meta.release_date.is_some() { game.release_date = meta.release_date; changed = true; }
                        if game.genres.is_empty() && !meta.genres.is_empty() { game.genres = meta.genres; changed = true; }
                        if game.features.is_empty() && !meta.features.is_empty() { game.features = meta.features; changed = true; }
                        if game.community_score.is_none() && meta.community_score.is_some() { game.community_score = meta.community_score; changed = true; }
                        if game.critic_score.is_none() && meta.critic_score.is_some() { game.critic_score = meta.critic_score; changed = true; }
                        if (game.cover_image.is_none() || game.cover_image.as_deref().unwrap_or("").starts_with("data:")) && meta.cover_image.is_some() { game.cover_image = meta.cover_image; changed = true; }
                        if game.background_image.is_none() && meta.background_image.is_some() { game.background_image = meta.background_image; changed = true; }
                    }
                }
            } else if game.source.to_lowercase() == "epic" {
                if let Ok(meta) = EpicMetadataFetcher::fetch_metadata_by_title(&game.title).await {
                    if game.cover_image.is_none() && meta.cover_image.is_some() { game.cover_image = meta.cover_image; changed = true; }
                    if game.background_image.is_none() && meta.background_image.is_some() { game.background_image = meta.background_image; changed = true; }
                    if game.description.is_none() && meta.description.is_some() { game.description = meta.description; changed = true; }
                    if game.developer.is_none() && meta.developer.is_some() { game.developer = meta.developer; changed = true; }
                    if game.publisher.is_none() && meta.publisher.is_some() { game.publisher = meta.publisher; changed = true; }
                    if game.release_date.is_none() && meta.release_date.is_some() { game.release_date = meta.release_date; changed = true; }
                    if game.tags.is_empty() && !meta.tags.is_empty() { game.tags = meta.tags; changed = true; }
                    if game.genres.is_empty() && !meta.genres.is_empty() { game.genres = meta.genres; changed = true; }
                }
            } else if game.source.to_lowercase() == "emulation" || game.source.to_lowercase() == "local" || game.source.to_lowercase().contains("retro") {
                let config = db.get_app_config().unwrap_or_default();
                if let (Some(ref client_id), Some(ref client_secret)) = (&config.igdb_client_id, &config.igdb_client_secret) {
                    if !client_id.trim().is_empty() && !client_secret.trim().is_empty() {
                        let hint = if !game.platforms.is_empty() { Some(game.platforms.as_slice()) } else { None };
                        if let Ok(meta) = metadata::igdb::IgdbFetcher::fetch_metadata(client_id, client_secret, &game.title, hint).await {
                            apply_igdb_meta(&mut game, meta);
                            changed = true;
                        }
                    }
                }
            }
        }

        if needs_hltb {
            if let Some(hltb) = HltbFetcher::fetch_hltb(&game.title).await {
                game.hltb_main = Some(hltb.main_story_hours);
                game.hltb_extra = Some(hltb.main_extra_hours);
                game.hltb_completionist = Some(hltb.completionist_hours);
                changed = true;
            }
        }

        if changed {
            let _ = db.upsert_game(&game);
            on_update(&game);
            count += 1;
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
    Ok(count)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn sync_all_metadata(
    installed_only: Option<bool>,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let handle = app_handle.clone();
    sync_all_metadata_core(&state.db, installed_only, move |g| {
        let _ = handle.emit("game-updated", g);
    }).await
}

pub fn save_game_core(mut game: Game, db: &Database) -> Result<Game, String> {
    let now_utc = chrono::Utc::now().to_rfc3339();
    let is_temp_id = game.id.starts_with("manual_")
        || game.id.starts_with("local_")
        || game.id.starts_with("rom_");

    let existing_games = db.get_all_games().unwrap_or_default();
    let existing_opt = existing_games.iter().find(|eg| eg.id == game.id);

    if is_temp_id && existing_opt.is_none() {
        if let Some(idx) = find_matching_existing_game_idx(&existing_games, &game) {
            let existing = &existing_games[idx];
            let mut merged = merge_incoming_into_existing_game(existing, &game);
            db.populate_other_device_flag(&mut merged);
            db.save_game_exact(&merged)?;
            return Ok(merged);
        }
    }

    let current_device_id = db.get_or_create_device_id().unwrap_or_default();
    if let Some(existing) = existing_opt {
        if game.last_played_device_id.is_none() {
            game.last_played_device_id = existing.last_played_device_id.clone();
        }
    }

    if !game.played_on_other_device
        && Database::is_other_device_id(game.last_played_device_id.as_deref(), &current_device_id)
    {
        game.last_played_device_id = Some(current_device_id.clone());
    }
    game.played_on_other_device = Database::is_other_device_id(
        game.last_played_device_id.as_deref(),
        &current_device_id,
    );

    game.updated_at = Some(now_utc);
    db.populate_other_device_flag(&mut game);
    db.save_game_exact(&game)?;
    Ok(game)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn save_game(game: Game, app_handle: AppHandle, state: State<'_, AppState>) -> Result<Game, String> {
    let saved = save_game_core(game, &state.db)?;
    let _ = app_handle.emit("game-updated", &saved);
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(saved)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn delete_game(app_handle: AppHandle, game_id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.db.delete_game(&game_id)?;
    let _ = app_handle.emit("game-deleted", &game_id);
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn toggle_favorite(game_id: String, state: State<'_, AppState>) -> Result<bool, String> {
    let res = state.db.toggle_favorite(&game_id)?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(res)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn set_game_favorite(game_id: String, is_favorite: bool, state: State<'_, AppState>) -> Result<bool, String> {
    let res = state.db.set_favorite(&game_id, is_favorite)?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(res)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn launch_game(
    game_id: String,
    action_id: Option<String>,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    GameLauncher::launch_game_by_id(
        crate::launcher::LauncherEventSink::Tauri(app_handle),
        state.db.clone(),
        &game_id,
        action_id.as_deref(),
    )
}

pub fn open_system_uri(uri: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", uri])
            .spawn()
            .map_err(|e| format!("Failed to open URI '{}': {}", uri, e))?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("xdg-open")
            .arg(uri)
            .spawn()
            .map_err(|e| format!("Failed to open URI '{}': {}", uri, e))?;
    }
    Ok(())
}

pub fn install_game_core(db: &Database, game_id: &str) -> Result<(), String> {
    let all = db.get_all_games()?;
    let game = all
        .into_iter()
        .find(|g| g.id == game_id)
        .ok_or_else(|| "Game not found".to_string())?;

    let src = game.source.to_lowercase();

    // 1. Steam: steam://install/<appid>
    if src == "steam" {
        let appid = game.source_id.as_deref().or_else(|| {
            if game.id.starts_with("steam_") {
                Some(&game.id[6..])
            } else {
                None
            }
        });
        if let Some(aid) = appid {
            let url = format!("steam://install/{}", aid);
            return open_system_uri(&url);
        }
    }

    // 2. Epic Games: com.epicgames.launcher://apps/<app_name>?action=install
    if src == "epic" {
        let app_name = game.source_id.as_deref().or_else(|| {
            if game.id.starts_with("epic_") {
                Some(&game.id[5..])
            } else {
                None
            }
        });
        if let Some(an) = app_name {
            let url = format!("com.epicgames.launcher://apps/{}?action=install", an);
            return open_system_uri(&url);
        }
    }

    // 3. GOG Galaxy: goggalaxy://openGameView/<source_id>
    if src.contains("gog") {
        if let Some(ref sid) = game.source_id {
            let url = format!("goggalaxy://openGameView/{}", sid);
            return open_system_uri(&url);
        }
        return open_system_uri("goggalaxy://");
    }

    // 4. Xbox / Windows Store / Game Pass
    if src.contains("xbox") || src.contains("game pass") || src.contains("microsoft") {
        if let Some(ref sid) = game.source_id {
            let url = format!("ms-windows-store://pdp/?productid={}", sid);
            return open_system_uri(&url);
        }
        return open_system_uri("xbox:");
    }

    // 5. EA App / Origin
    if src.contains("ea") || src.contains("origin") {
        if let Some(ref sid) = game.source_id {
            let url = format!("origin2://game/launch?offerIds={}", sid);
            return open_system_uri(&url);
        }
        return open_system_uri("origin://");
    }

    // 6. Battle.net
    if src.contains("battle") || src.contains("bnet") {
        if let Some(ref sid) = game.source_id {
            let url = format!("battlenet://{}", sid);
            return open_system_uri(&url);
        }
        return open_system_uri("battlenet://");
    }

    // 7. Ubisoft Connect
    if src.contains("ubisoft") || src.contains("uplay") {
        if let Some(ref sid) = game.source_id {
            let url = format!("uplay://launch/{}/0", sid);
            return open_system_uri(&url);
        }
        return open_system_uri("uplay://");
    }

    // 8. Riot Games
    if src.contains("riot") {
        return open_system_uri("riotclient://");
    }

    // 9. Amazon Games
    if src.contains("amazon") {
        return open_system_uri("amazon-games://");
    }

    // 10. Store or download link fallback
    if let Some(link) = game.links.iter().find(|l| {
        let t = l.title.to_lowercase();
        let u = l.url.to_lowercase();
        t.contains("store")
            || t.contains("download")
            || u.contains("steampowered.com")
            || u.contains("epicgames.com")
            || u.contains("gog.com")
            || u.contains("xbox.com")
            || u.contains("ea.com")
            || u.contains("ubisoft.com")
    }) {
        if !link.url.trim().is_empty() {
            return open_system_uri(link.url.trim());
        }
    }

    // 11. Local setup / installer executable
    if let Some(ref exe) = game.executable_path {
        let p = std::path::Path::new(exe);
        if p.exists() && p.is_file() {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
            if name.contains("setup") || name.contains("install") {
                return open_system_uri(exe);
            }
        }
    }

    Err(format!(
        "Automatic installation is not supported for '{}' ({}). Please install the game via its native client or configure its installation path in Game Properties.",
        game.title, game.source
    ))
}

/// Lightweight, local-only check to determine if a specific game has finished installing on disk.
/// Returns `Some((install_directory, executable_path, size_on_disk, needs_update))` once genuinely playable.
pub fn check_single_game_install_complete(
    game: &Game,
) -> Option<(Option<String>, Option<String>, Option<u64>, bool)> {
    let src = game.source.to_lowercase();

    if src == "steam" {
        let appid = game.source_id.as_deref().or_else(|| game.id.strip_prefix("steam_"))?;
        let (inst_dir, size, needs_update) = SteamScanner::check_app_installed(appid)?;
        return Some((inst_dir, None, size, needs_update));
    }

    let match_from_list = |list: Vec<Game>| -> Option<(Option<String>, Option<String>, Option<u64>, bool)> {
        let found = list.into_iter().find(|cand| {
            cand.is_installed
                && (cand.id.eq_ignore_ascii_case(&game.id)
                    || (game.source_id.is_some()
                        && cand
                            .source_id
                            .as_deref()
                            .map(|s| s.eq_ignore_ascii_case(game.source_id.as_deref().unwrap_or("")))
                            .unwrap_or(false)))
        })?;
        Some((found.install_directory, found.executable_path, found.size_on_disk, found.needs_update))
    };

    if src == "epic" {
        return EpicScanner::scan_installed_games().ok().and_then(match_from_list);
    }
    if src.contains("gog") {
        return GogScanner::scan_installed_games().ok().and_then(match_from_list);
    }
    if src.contains("xbox") || src.contains("game pass") || src.contains("microsoft") {
        return XboxScanner::scan_installed_games().ok().and_then(match_from_list);
    }
    if src.contains("ea") || src.contains("origin") {
        return EaScanner::scan_installed_games().ok().and_then(match_from_list);
    }
    if src.contains("battle") || src.contains("bnet") {
        return BattleNetScanner::scan_installed_games().ok().and_then(match_from_list);
    }
    if src.contains("ubisoft") || src.contains("uplay") {
        return UbisoftScanner::scan_installed_games().ok().and_then(match_from_list);
    }
    if src.contains("riot") {
        return RiotScanner::scan_installed_games().ok().and_then(match_from_list);
    }
    if src.contains("amazon") {
        return AmazonScanner::scan_installed_games().ok().and_then(match_from_list);
    }

    None
}

/// Spawns a lightweight, deduplicated background task that watches only the specified game's
/// local manifest every 5s (up to 2 hours) and flips it to installed as soon as the download completes.
pub fn spawn_post_install_watcher<F>(db: Arc<Database>, game_id: String, on_updated: F)
where
    F: Fn(&Game) + Send + 'static,
{
    static ACTIVE_WATCHERS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    let set = ACTIVE_WATCHERS.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));
    {
        let mut guard = set.lock().unwrap();
        if !guard.insert(game_id.clone()) {
            return;
        }
    }

    tokio::spawn(async move {
        // Poll every 5 seconds for up to 2 hours (1440 checks), zero network calls
        for _ in 0..1440 {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;

            let Ok(Some(mut game)) = db.get_game_by_id(&game_id) else {
                break;
            };
            if game.is_installed {
                break;
            }

            if let Some((inst_dir, exe_path, size, needs_update)) = check_single_game_install_complete(&game) {
                game.is_installed = true;
                game.needs_update = needs_update;
                if let Some(d) = inst_dir {
                    if !d.trim().is_empty() {
                        game.install_directory = Some(d);
                    }
                }
                if let Some(e) = exe_path {
                    if !e.trim().is_empty() {
                        game.executable_path = Some(e);
                    }
                }
                if let Some(s) = size {
                    if s > 0 {
                        game.size_on_disk = Some(s);
                    }
                }
                game.updated_at = Some(chrono::Utc::now().to_rfc3339());
                if db.save_game_exact(&game).is_ok() {
                    eprintln!("[InstallWatcher] Detected completed install for '{}' ({})", game.title, game.id);
                    on_updated(&game);
                }
                break;
            }
        }

        if let Some(set) = ACTIVE_WATCHERS.get() {
            if let Ok(mut guard) = set.lock() {
                guard.remove(&game_id);
            }
        }
    });
}

/// Fast, 100% local-only manifest check (Steam/Epic/GOG) that reconciles `is_installed` state
/// for games installed or uninstalled externally without hitting any network APIs.
pub fn sync_local_install_status_core<F>(db: &Database, mut on_updated: F) -> Result<usize, String>
where
    F: FnMut(&Game),
{
    let mut all_games = db.get_all_games()?;
    let mut changed_count = 0usize;

    // 1. Steam local manifests (only StateFlags == 4)
    let steam_installed_map: Option<std::collections::HashMap<String, Game>> =
        SteamScanner::scan_installed_games().ok().map(|list| {
            list.into_iter()
                .filter_map(|g| g.source_id.clone().map(|sid| (sid, g)))
                .collect()
        });

    // 2. Epic local manifests
    #[cfg(not(target_os = "android"))]
    let epic_installed_map: Option<std::collections::HashMap<String, Game>> =
        if EpicScanner::find_epic_data_dir().is_some() {
            EpicScanner::scan_installed_games().ok().map(|list| {
                list.into_iter()
                    .filter_map(|g| g.source_id.clone().map(|sid| (sid.to_lowercase(), g)))
                    .collect()
            })
        } else {
            None
        };

    // 3. GOG local manifests
    #[cfg(not(target_os = "android"))]
    let gog_installed_map: Option<std::collections::HashMap<String, Game>> =
        GogScanner::scan_installed_games().ok().map(|list| {
            list.into_iter()
                .filter_map(|g| g.source_id.clone().map(|sid| (sid.to_lowercase(), g)))
                .collect()
        });

    // On Android, detect GOG / Epic / Amazon games installed inside DroidDeck / PC runners
    #[cfg(target_os = "android")]
    let android_runner_store_games = SteamScanner::scan_android_runner_store_games();
    #[cfg(target_os = "android")]
    let epic_installed_map: Option<std::collections::HashMap<String, Game>> = {
        let map: std::collections::HashMap<String, Game> = android_runner_store_games
            .iter()
            .filter(|g| g.source.eq_ignore_ascii_case("Epic"))
            .filter_map(|g| g.source_id.clone().map(|sid| (sid.to_lowercase(), g.clone())))
            .collect();
        Some(map)
    };
    #[cfg(target_os = "android")]
    let gog_installed_map: Option<std::collections::HashMap<String, Game>> = {
        let map: std::collections::HashMap<String, Game> = android_runner_store_games
            .iter()
            .filter(|g| g.source.eq_ignore_ascii_case("GOG"))
            .filter_map(|g| g.source_id.clone().map(|sid| (sid.to_lowercase(), g.clone())))
            .collect();
        Some(map)
    };

    for game in &mut all_games {
        let src = game.source.to_lowercase();
        let matched: Option<Option<&Game>> = if src == "steam" {
            steam_installed_map.as_ref().map(|map| {
                let aid = game.source_id.as_deref().or_else(|| game.id.strip_prefix("steam_"));
                aid.and_then(|id| map.get(id))
            })
        } else if src == "epic" {
            epic_installed_map.as_ref().map(|map| {
                let aid = game.source_id.as_deref().or_else(|| game.id.strip_prefix("epic_"));
                aid.and_then(|id| map.get(&id.to_lowercase()))
            })
        } else if src.contains("gog") {
            gog_installed_map.as_ref().map(|map| {
                let aid = game.source_id.as_deref().or_else(|| game.id.strip_prefix("gog_"));
                aid.and_then(|id| map.get(&id.to_lowercase()))
            })
        } else {
            None
        };

        let Some(found_opt) = matched else {
            continue;
        };

        match found_opt {
            Some(scanned) if !game.is_installed => {
                game.is_installed = true;
                game.needs_update = scanned.needs_update;
                if let Some(ref d) = scanned.install_directory {
                    if !d.trim().is_empty() {
                        game.install_directory = Some(d.clone());
                    }
                }
                if let Some(ref e) = scanned.executable_path {
                    if !e.trim().is_empty() {
                        game.executable_path = Some(e.clone());
                    }
                }
                if let Some(s) = scanned.size_on_disk {
                    if s > 0 {
                        game.size_on_disk = Some(s);
                    }
                }
                game.updated_at = Some(chrono::Utc::now().to_rfc3339());
                if db.save_game_exact(game).is_ok() {
                    on_updated(game);
                    changed_count += 1;
                }
            }
            Some(scanned) if game.is_installed => {
                // Propagate live `needs_update` status changes for already-installed Steam games
                if src == "steam" {
                    game.needs_update = scanned.needs_update;
                    on_updated(game);
                }
            }
            None if game.is_installed => {
                // Only flip to uninstalled for Steam/Epic (GOG on Linux may be installed via Heroic/custom paths)
                if src == "steam" || src == "epic" {
                    game.is_installed = false;
                    game.needs_update = false;
                    game.updated_at = Some(chrono::Utc::now().to_rfc3339());
                    if db.save_game_exact(game).is_ok() {
                        on_updated(game);
                        changed_count += 1;
                    }
                }
            }
            _ => {}
        }
    }

    Ok(changed_count)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn install_game(game_id: String, app_handle: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    install_game_core(&state.db, &game_id)?;
    let handle = app_handle.clone();
    spawn_post_install_watcher(state.db.clone(), game_id, move |g| {
        let _ = handle.emit("game-updated", g);
    });
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn sync_local_install_status(app_handle: AppHandle, state: State<'_, AppState>) -> Result<usize, String> {
    sync_local_install_status_core(&state.db, |g| {
        let _ = app_handle.emit("game-updated", g);
    })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_emulator_profiles(state: State<'_, AppState>) -> Result<Vec<EmulatorProfile>, String> {
    state.db.get_emulator_profiles()
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn save_emulator_profile(profile: EmulatorProfile, state: State<'_, AppState>) -> Result<(), String> {
    state.db.save_emulator_profile(&profile)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn delete_emulator_profile(id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.db.delete_emulator_profile(&id)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_configured_consoles(state: State<'_, AppState>) -> Result<Vec<ConfiguredConsole>, String> {
    state.db.get_configured_consoles()
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn save_configured_console(console: ConfiguredConsole, state: State<'_, AppState>) -> Result<(), String> {
    state.db.save_configured_console(&console)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn delete_configured_console(id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.db.delete_configured_console(&id)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn scan_console_roms(
    dir_path: String,
    console_id: String,
    console_name: String,
    extensions: Vec<String>,
) -> Result<Vec<DiscoveredRom>, String> {
    EmulatorService::scan_console_roms(&dir_path, &console_id, &console_name, &extensions)
}

fn apply_igdb_meta(game: &mut Game, meta: metadata::igdb::MetadataComparison) {
    if (game.cover_image.is_none() || game.cover_image.as_deref().unwrap_or("").is_empty()) && meta.cover_image.is_some() {
        game.cover_image = meta.cover_image;
    }
    if (game.background_image.is_none() || game.background_image.as_deref().unwrap_or("").is_empty()) && meta.background_image.is_some() {
        game.background_image = meta.background_image;
    }
    if (game.description.is_none() || game.description.as_deref().unwrap_or("").is_empty()) && meta.description.is_some() {
        game.description = meta.description;
    }
    if (game.developer.is_none() || game.developer.as_deref().unwrap_or("").is_empty()) && meta.developer.is_some() {
        game.developer = meta.developer;
    }
    if (game.publisher.is_none() || game.publisher.as_deref().unwrap_or("").is_empty()) && meta.publisher.is_some() {
        game.publisher = meta.publisher;
    }
    if game.release_date.is_none() && meta.release_date.is_some() {
        game.release_date = meta.release_date;
    }
    if game.genres.is_empty() && !meta.genres.is_empty() {
        game.genres = meta.genres;
    }
    if game.tags.is_empty() && !meta.tags.is_empty() {
        game.tags = meta.tags;
    }
    if game.features.is_empty() && !meta.features.is_empty() {
        game.features = meta.features;
    }
    if game.critic_score.is_none() && meta.critic_score.is_some() {
        game.critic_score = meta.critic_score;
    }
    if game.community_score.is_none() && meta.community_score.is_some() {
        game.community_score = meta.community_score;
    }
    if game.age_rating.is_none() && meta.age_rating.is_some() {
        game.age_rating = meta.age_rating;
    }
    if game.series.is_none() && meta.series.is_some() {
        game.series = meta.series;
    }
    if game.links.is_empty() && !meta.links.is_empty() {
        game.links = meta.links;
    }
}

/// Preserves a game's existing emulator runner as Play Action #1 (if not already recorded) and
/// appends a newly scanned alternate emulator/native runner (`conf` + `rom_file_path`) as an
/// OS-scoped Play Action so both runners share one unified game entry & playtime counter.
fn attach_alternate_runner_play_action(
    game: &mut Game,
    all_consoles: &[ConfiguredConsole],
    conf: &ConfiguredConsole,
    rom_file_path: &str,
) -> bool {
    let mut changed = false;
    let current_os = if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    };

    let existing_emu_label = game
        .emulator_id
        .as_deref()
        .and_then(|eid| all_consoles.iter().find(|c| c.id == eid))
        .map(|c| c.emulator_name.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Default Emulator".to_string());

    // 1. Seed the original runner as Play Action #1 if not already present
    if let Some(orig_exe) = game.executable_path.clone() {
        let already_has_orig = game.play_actions.iter().any(|a| {
            a.path.trim().eq_ignore_ascii_case(orig_exe.trim())
                && a.emulator_id == game.emulator_id
        });
        if !already_has_orig {
            let has_primary_for_os = game.play_actions.iter().any(|a| {
                a.is_primary
                    && (a.platform.is_none() || a.platform.as_deref() == Some(current_os))
            });
            game.play_actions.push(crate::models::GameAction {
                id: format!("runner_{}", game.emulator_id.as_deref().unwrap_or("default")),
                name: format!("Play via {}", existing_emu_label),
                path: orig_exe,
                arguments: game.launch_arguments.clone(),
                working_dir: game.install_directory.clone(),
                is_primary: !has_primary_for_os,
                platform: Some(current_os.to_string()),
                emulator_id: game.emulator_id.clone(),
            });
            changed = true;
        }
    }

    // 2. Append (or update in-place if this console's ROM directory was edited) the runner Play Action
    if let Some(existing_act) = game
        .play_actions
        .iter_mut()
        .find(|a| a.emulator_id.as_deref() == Some(conf.id.as_str()))
    {
        if !existing_act.path.trim().eq_ignore_ascii_case(rom_file_path.trim()) {
            existing_act.path = rom_file_path.to_string();
            changed = true;
        }
        let new_label = if !conf.emulator_name.trim().is_empty() {
            format!("Play via {}", conf.emulator_name)
        } else {
            format!("Play via {}", conf.name)
        };
        if existing_act.name != new_label && existing_act.name.starts_with("Play via ") {
            existing_act.name = new_label;
            changed = true;
        }
    } else {
        let new_label = if !conf.emulator_name.trim().is_empty() {
            conf.emulator_name.clone()
        } else {
            conf.name.clone()
        };
        game.play_actions.push(crate::models::GameAction {
            id: format!("runner_{}", conf.id),
            name: format!("Play via {}", new_label),
            path: rom_file_path.to_string(),
            arguments: None,
            working_dir: None,
            is_primary: false,
            platform: Some(current_os.to_string()),
            emulator_id: Some(conf.id.clone()),
        });
        changed = true;
    }

    if !game.platforms.iter().any(|p| p.eq_ignore_ascii_case(&conf.name)) {
        game.platforms.push(conf.name.clone());
        changed = true;
    }
    changed
}

pub async fn scan_and_import_console_roms_core(
    db: &Database,
    console_id: &str,
    on_update: impl Fn(&Game),
) -> Result<u32, String> {
    let conf = db.get_configured_console(console_id)?
        .ok_or_else(|| format!("Console '{}' not found", console_id))?;
    let all_consoles = db.get_configured_consoles().unwrap_or_default();

    let discovered = EmulatorService::scan_console_roms(
        &conf.rom_directory,
        &conf.id,
        &conf.name,
        &conf.extensions,
    )?;

    let mut existing_games = db.get_all_games().unwrap_or_default();
    let now_date = chrono::Local::now().format("%Y-%m-%d").to_string();

    let app_cfg = db.get_app_config().unwrap_or_default();
    let igdb_creds = match (app_cfg.igdb_client_id, app_cfg.igdb_client_secret) {
        (Some(cid), Some(sec)) if !cid.trim().is_empty() && !sec.trim().is_empty() => {
            Some((cid.trim().to_string(), sec.trim().to_string()))
        }
        _ => None,
    };

    let mut added_count: u32 = 0;

    for rom in discovered {
        let existing_by_path_idx = existing_games.iter().position(|g| {
            g.executable_path
                .as_deref()
                .map(|p| !p.trim().is_empty() && p.trim().eq_ignore_ascii_case(&rom.file_path))
                .unwrap_or(false)
        });

        let existing_by_title_idx = if existing_by_path_idx.is_none() {
            let temp_rom_game = Game {
                id: String::new(),
                title: rom.clean_title.clone(),
                source: "Emulation".to_string(),
                executable_path: Some(rom.file_path.clone()),
                emulator_id: Some(conf.id.clone()),
                platforms: vec![conf.name.clone()],
                ..Default::default()
            };
            find_matching_existing_game_idx(&existing_games, &temp_rom_game)
        } else {
            None
        };

        if let Some(idx) = existing_by_path_idx {
            // Already in DB with this exact file path; if scanned by a DIFFERENT configured console/runner
            // (e.g., both Eden and Peanuts Native pointing at the same Switch folder), attach it as a Play Action!
            let game = &mut existing_games[idx];
            let mut modified = false;
            if game.emulator_id.is_none() {
                game.emulator_id = Some(conf.id.clone());
                modified = true;
            } else if game.emulator_id.as_deref() != Some(conf.id.as_str()) {
                if attach_alternate_runner_play_action(game, &all_consoles, &conf, &rom.file_path) {
                    modified = true;
                    added_count += 1;
                }
            }
            if !game.platforms.iter().any(|p| p.eq_ignore_ascii_case(&conf.name)) {
                game.platforms.push(conf.name.clone());
                modified = true;
            }
            if !game.is_installed {
                game.is_installed = true;
                modified = true;
            }
            if let Some((ref cid, ref csec)) = igdb_creds {
                if game.description.is_none() || game.cover_image.is_none() || game.background_image.is_none() {
                    if let Ok(meta) = metadata::igdb::IgdbFetcher::fetch_metadata(
                        cid,
                        csec,
                        &rom.clean_title,
                        Some(&[conf.name.clone()]),
                    ).await {
                        apply_igdb_meta(game, meta);
                        modified = true;
                    }
                }
            }
            if modified {
                let _ = db.save_game_exact(game);
                on_update(game);
            }
        } else if let Some(idx) = existing_by_title_idx {
            let existing_game = &existing_games[idx];
            let has_different_installed_runner = existing_game.is_installed
                && existing_game
                    .executable_path
                    .as_deref()
                    .map(|p| !p.trim().is_empty())
                    .unwrap_or(false)
                && existing_game.emulator_id.as_deref() != Some(conf.id.as_str());

            let mut merged = if has_different_installed_runner {
                let mut g = existing_game.clone();
                attach_alternate_runner_play_action(&mut g, &all_consoles, &conf, &rom.file_path);
                g
            } else {
                // Merging local ROM into existing matching title (e.g. from Playnite backup or RetroAchievements cloud sync)
                let incoming_rom = Game {
                    id: String::new(),
                    title: rom.clean_title.clone(),
                    source: "Emulation".to_string(),
                    executable_path: Some(rom.file_path.clone()),
                    emulator_id: Some(conf.id.clone()),
                    platforms: vec![conf.name.clone()],
                    is_installed: true,
                    size_on_disk: Some(rom.file_size_bytes),
                    cover_image: rom.local_cover_path.clone(),
                    ..Default::default()
                };
                let mut merged_primary = merge_incoming_into_existing_game(existing_game, &incoming_rom);
                // If this primary console also has a recorded Play Action, keep its path & label in sync
                for act in &mut merged_primary.play_actions {
                    if act.emulator_id.as_deref() == Some(conf.id.as_str()) {
                        if !act.path.trim().eq_ignore_ascii_case(rom.file_path.trim()) {
                            act.path = rom.file_path.clone();
                        }
                        if !conf.emulator_name.trim().is_empty() && act.name.starts_with("Play via ") {
                            act.name = format!("Play via {}", conf.emulator_name);
                        }
                    }
                }
                merged_primary
            };

            if let Some((ref cid, ref csec)) = igdb_creds {
                if merged.description.is_none() || merged.cover_image.is_none() || merged.background_image.is_none() {
                    if let Ok(meta) = metadata::igdb::IgdbFetcher::fetch_metadata(
                        cid,
                        csec,
                        &rom.clean_title,
                        Some(&[conf.name.clone()]),
                    ).await {
                        apply_igdb_meta(&mut merged, meta);
                    }
                }
            }

            let _ = db.save_game_exact(&merged);
            on_update(&merged);
            existing_games[idx] = merged;
            added_count += 1;
        } else {
            // New local ROM title
            let mut new_game = Game {
                id: format!("rom_{}_{}", chrono::Utc::now().timestamp_millis(), &rom.clean_title.chars().filter(|c| c.is_alphanumeric()).take(8).collect::<String>()),
                title: rom.clean_title.clone(),
                source: "Emulation".to_string(),
                executable_path: Some(rom.file_path.clone()),
                emulator_id: Some(conf.id.clone()),
                platforms: vec![conf.name.clone()],
                is_installed: true,
                is_favorite: false,
                size_on_disk: Some(rom.file_size_bytes),
                date_added: Some(now_date.clone()),
                cover_image: rom.local_cover_path.clone(),
                completion_status: Some("Auto".to_string()),
                ..Default::default()
            };

            // Fetch rich IGDB store metadata if credentials are configured
            if let Some((ref cid, ref csec)) = igdb_creds {
                if let Ok(meta) = metadata::igdb::IgdbFetcher::fetch_metadata(
                    cid,
                    csec,
                    &rom.clean_title,
                    Some(&[conf.name.clone()]),
                ).await {
                    apply_igdb_meta(&mut new_game, meta);
                }
            }

            // Also check HowLongToBeat
            if let Some(hltb) = HltbFetcher::fetch_hltb(&new_game.title).await {
                new_game.hltb_main = Some(hltb.main_story_hours);
                new_game.hltb_extra = Some(hltb.main_extra_hours);
                new_game.hltb_completionist = Some(hltb.completionist_hours);
            }

            if let Ok(()) = db.upsert_game(&new_game) {
                added_count += 1;
                on_update(&new_game);
                existing_games.push(new_game);
            }
        }
    }

    Ok(added_count)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn scan_and_import_console_roms(
    console_id: String,
    state: State<'_, AppState>,
    app_handle: AppHandle,
) -> Result<u32, String> {
    let handle = app_handle.clone();
    scan_and_import_console_roms_core(&state.db, &console_id, move |g| {
        let _ = handle.emit("game-updated", g);
    }).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_community_systems() -> Result<Option<String>, String> {
    Ok(EmulatorService::read_community_systems())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn save_community_systems(content: String) -> Result<(), String> {
    EmulatorService::write_community_systems(&content)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn open_systems_folder() -> Result<(), String> {
    let p = EmulatorService::get_community_systems_path();
    let target = p.parent().unwrap_or(&p);
    let _ = std::fs::create_dir_all(target);
    open_in_explorer(target.to_string_lossy().to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn scan_retroarch_cores(retroarch_path: String) -> Result<Vec<String>, String> {
    Ok(EmulatorService::scan_retroarch_cores(&retroarch_path))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn list_installed_linux_emulators() -> Result<Vec<models::InstalledEmulatorApp>, String> {
    Ok(EmulatorService::list_installed_linux_emulators())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn resolve_linux_emulator_target(path: String) -> Result<models::ResolvedEmulatorTarget, String> {
    Ok(EmulatorService::resolve_emulator_target(&path))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn scan_rom_directory(dir_path: String, state: State<'_, AppState>) -> Result<Vec<DiscoveredRom>, String> {
    let configured = state.db.get_emulator_profiles().unwrap_or_default();
    EmulatorService::scan_rom_directory(&dir_path, &configured)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn set_game_hidden(
    id: String,
    hidden: bool,
    state: State<'_, AppState>,
    app_handle: AppHandle,
) -> Result<(), String> {
    let all = state.db.get_all_games()?;
    if let Some(mut game) = all.into_iter().find(|g| g.id == id) {
        game.is_hidden = hidden;
        game.updated_at = Some(chrono::Utc::now().to_rfc3339());
        state.db.save_game_exact(&game)?;
        let _ = app_handle.emit("game-updated", &game);
        cloud_sync::spawn_background_export(state.db.clone());
    }
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn stop_game(game_id: String, app_handle: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    GameLauncher::stop_game(
        crate::launcher::LauncherEventSink::Tauri(app_handle),
        Some(state.db.clone()),
        &game_id,
    )
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_running_games(app_handle: AppHandle, state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let sink = crate::launcher::LauncherEventSink::Tauri(app_handle);
    Ok(GameLauncher::get_running_games(Some(&sink), Some(&state.db)))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_available_runners(state: State<'_, AppState>) -> Result<Vec<crate::launcher::RunnerInfo>, String> {
    let cfg = state.db.get_app_config().unwrap_or_default();
    Ok(crate::launcher::RunnerManager::detect_available_runners(cfg.linux_custom_runner_path.as_deref()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseAssetInfo {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub is_update_available: bool,
    pub release_name: Option<String>,
    pub release_notes: Option<String>,
    pub published_at: Option<String>,
    pub html_url: Option<String>,
    pub download_url: Option<String>,
    pub assets: Vec<ReleaseAssetInfo>,
}

fn parse_version_tuple(v: &str) -> (u64, u64, u64) {
    let clean = v.trim().trim_start_matches(|c| c == 'v' || c == 'V');
    let mut parts = clean.split('.');
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.split(|c: char| !c.is_numeric()).next().and_then(|p| p.parse().ok())).unwrap_or(0);
    (major, minor, patch)
}

fn is_version_newer(latest: &str, current: &str) -> bool {
    let l = parse_version_tuple(latest);
    let c = parse_version_tuple(current);
    l > c
}

pub async fn check_for_app_updates_core() -> Result<UpdateCheckResult, String> {
    let current_version = std::env::var("OPENPLAY_DEBUG_APP_VERSION")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    let url = std::env::var("OPENPLAY_DEBUG_RELEASE_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            "https://api.github.com/repos/Screamycat/OpenPlay/releases/latest".to_string()
        });
    let client = crate::http::client();

    let resp = client
        .get(&url)
        .timeout(std::time::Duration::from_secs(10))
        .header("User-Agent", format!("OpenPlay/{}", current_version))
        .header("Accept", "application/vnd.github.v3+json")
        .send()
        .await;

    match resp {
        Ok(res) => {
            if res.status() == reqwest::StatusCode::NOT_FOUND {
                return Ok(UpdateCheckResult {
                    current_version: current_version.clone(),
                    latest_version: current_version,
                    is_update_available: false,
                    release_name: None,
                    release_notes: Some("No releases published yet on GitHub. OpenPlay is up to date.".to_string()),
                    published_at: None,
                    html_url: Some("https://github.com/Screamycat/OpenPlay/releases".to_string()),
                    download_url: None,
                    assets: vec![],
                });
            }

            if !res.status().is_success() {
                return Err(format!("GitHub API responded with status {}", res.status()));
            }

            let json: serde_json::Value = res.json().await.map_err(|e| e.to_string())?;

            let tag = json.get("tag_name").and_then(|v| v.as_str()).unwrap_or("0.1.0").to_string();
            let clean_tag = tag.trim_start_matches(|c| c == 'v' || c == 'V').to_string();
            let release_name = json.get("name").and_then(|v| v.as_str()).map(|s| s.to_string());
            let release_notes = json.get("body").and_then(|v| v.as_str()).map(|s| s.to_string());
            let published_at = json.get("published_at").and_then(|v| v.as_str()).map(|s| s.to_string());
            let html_url = json.get("html_url").and_then(|v| v.as_str()).map(|s| s.to_string());

            let mut assets = Vec::new();
            let mut download_url = None;
            let mut best_priority: u8 = 0;

            if let Some(arr) = json.get("assets").and_then(|a| a.as_array()) {
                for a in arr {
                    let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let url = a.get("browser_download_url").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let size = a.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                    if !name.is_empty() && !url.is_empty() {
                        let lower_name = name.to_lowercase();
                        let priority: u8 = {
                            #[cfg(target_os = "windows")]
                            {
                                // Prefer direct update zip for silent in-app update, then Windows setup .exe, then .msi
                                if lower_name.contains("update") && lower_name.contains("win") && lower_name.ends_with(".zip") {
                                    100
                                } else if lower_name.contains("win") && lower_name.ends_with(".zip") {
                                    90
                                } else if lower_name.ends_with(".exe") {
                                    80
                                } else if lower_name.ends_with(".msi") {
                                    60
                                } else {
                                    0
                                }
                            }
                            #[cfg(target_os = "linux")]
                            {
                                let is_appimage = std::env::var("APPIMAGE").is_ok();
                                if is_appimage && lower_name.ends_with(".appimage") {
                                    100
                                } else if lower_name.contains("update") && lower_name.contains("linux") && lower_name.ends_with(".zip") {
                                    95
                                } else if lower_name.contains("linux") && lower_name.ends_with(".zip") {
                                    85
                                } else if lower_name.ends_with(".appimage") {
                                    75
                                } else if lower_name.contains("setup") && lower_name.contains("linux") {
                                    65
                                } else if lower_name.ends_with(".deb") {
                                    40
                                } else {
                                    0
                                }
                            }
                            #[cfg(target_os = "android")]
                            {
                                if lower_name.ends_with(".apk") && lower_name.contains("arm64") {
                                    100
                                } else if lower_name.ends_with(".apk") {
                                    80
                                } else {
                                    0
                                }
                            }
                            #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "android")))]
                            {
                                if lower_name.ends_with(".zip") { 50 } else { 0 }
                            }
                        };

                        if priority > best_priority {
                            best_priority = priority;
                            download_url = Some(url.clone());
                        }
                        assets.push(ReleaseAssetInfo {
                            name,
                            download_url: url,
                            size,
                        });
                    }
                }
            }

            if download_url.is_none() {
                download_url = html_url.clone();
            }

            let is_newer = is_version_newer(&clean_tag, &current_version);

            Ok(UpdateCheckResult {
                current_version,
                latest_version: clean_tag,
                is_update_available: is_newer,
                release_name,
                release_notes,
                published_at,
                html_url,
                download_url,
                assets,
            })
        }
        Err(e) => Err(format!("Failed to connect to GitHub: {}", e)),
    }
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn check_for_app_updates() -> Result<UpdateCheckResult, String> {
    check_for_app_updates_core().await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateProgressPayload {
    pub downloaded: u64,
    pub total: u64,
    pub percentage: u32,
}

pub async fn download_app_update_core(
    download_url: &str,
    target_version: &str,
    on_progress: impl Fn(UpdateProgressPayload),
) -> Result<String, String> {
    let client = crate::http::client();

    let mut resp = client
        .get(download_url)
        .timeout(std::time::Duration::from_secs(300))
        .header("User-Agent", format!("OpenPlay/{}", env!("CARGO_PKG_VERSION")))
        .send()
        .await
        .map_err(|e| format!("Failed to connect to download URL: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Download failed with status HTTP {}", resp.status()));
    }

    let total = resp.content_length().unwrap_or(0);
    let temp_dir = std::env::temp_dir();
    let clean_version = target_version.trim_start_matches(|c| c == 'v' || c == 'V');

    // Preserve the real asset filename/extension from the download URL
    let url_filename = download_url
        .split('?')
        .next()
        .unwrap_or(download_url)
        .rsplit('/')
        .next()
        .unwrap_or("");
    let sanitized_name: String = url_filename
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();

    let file_name = if !sanitized_name.is_empty() && sanitized_name.contains('.') {
        format!("openplay-update-{}-{}", clean_version, sanitized_name)
    } else if download_url.to_lowercase().ends_with(".zip") {
        format!("OpenPlay-Update-{}.zip", clean_version)
    } else if download_url.to_lowercase().ends_with(".appimage") {
        format!("OpenPlay-Update-{}.AppImage", clean_version)
    } else if download_url.to_lowercase().ends_with(".msi") {
        format!("OpenPlay-Setup-{}.msi", clean_version)
    } else {
        format!("OpenPlay-Setup-{}.exe", clean_version)
    };

    let dest_path = temp_dir.join(&file_name);
    let part_path = temp_dir.join(format!("{}.part", file_name));

    let mut file = std::fs::File::create(&part_path)
        .map_err(|e| format!("Failed to create destination file: {}", e))?;

    use std::io::Write;
    let mut downloaded: u64 = 0;
    let mut last_percentage: u32 = 0;

    on_progress(UpdateProgressPayload {
        downloaded: 0,
        total,
        percentage: 0,
    });

    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Error receiving chunk: {}", e))? {
        file.write_all(&chunk)
            .map_err(|e| format!("Error writing chunk to file: {}", e))?;
        downloaded += chunk.len() as u64;

        let percentage = if total > 0 {
            ((downloaded as f64 / total as f64) * 100.0).round() as u32
        } else {
            0
        };

        if percentage != last_percentage || downloaded == total {
            last_percentage = percentage;
            on_progress(UpdateProgressPayload {
                downloaded,
                total,
                percentage,
            });
        }
    }

    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    if downloaded == 0 || (total > 0 && downloaded != total) {
        let _ = std::fs::remove_file(&part_path);
        return Err(format!(
            "Incomplete update download ({} of {} bytes received). Please try again.",
            downloaded, total
        ));
    }

    // Atomically move .part into final destination
    if dest_path.exists() {
        let _ = std::fs::remove_file(&dest_path);
    }
    std::fs::rename(&part_path, &dest_path)
        .map_err(|e| format!("Failed to finalize downloaded update: {}", e))?;

    on_progress(UpdateProgressPayload {
        downloaded,
        total: downloaded,
        percentage: 100,
    });

    Ok(dest_path.to_string_lossy().to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn download_app_update(
    download_url: String,
    target_version: String,
    app_handle: AppHandle,
) -> Result<String, String> {
    let handle = app_handle.clone();
    download_app_update_core(&download_url, &target_version, move |p| {
        let _ = handle.emit("app-update-progress", p);
    }).await
}

pub fn apply_update_and_restart_core(installer_path: &str) -> Result<(), String> {
    let path = std::path::PathBuf::from(installer_path);
    if !path.exists() {
        return Err("Installer file not found on disk".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let current_exe_str = current_exe.to_string_lossy().to_string();
        let install_dir = current_exe
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let installer_str = path.to_string_lossy().to_string();

        let install_cmd = if installer_str.to_lowercase().ends_with(".msi") {
            format!("start /wait \"\" msiexec /i \"{}\" /qn /norestart", installer_str)
        } else if !install_dir.is_empty() {
            // NSIS /D= must be the last parameter and without quotes
            format!("start /wait \"\" \"{}\" /S /D={}", installer_str, install_dir)
        } else {
            format!("start /wait \"\" \"{}\" /S", installer_str)
        };

        // Write a self-deleting batch script to %TEMP% so Rust's CRT argument quote-escaping
        // (`\"` -> `\\` in cmd.exe) never corrupts paths or triggers "Windows cannot find '\\'".
        let script_path = std::env::temp_dir().join("openplay_apply_update.cmd");
        let script_contents = format!(
            "@echo off\r\n\
             ping 127.0.0.1 -n 3 >nul\r\n\
             {}\r\n\
             ping 127.0.0.1 -n 2 >nul\r\n\
             start \"\" \"{}\"\r\n\
             (goto) 2>nul & del \"%~f0\"\r\n",
            install_cmd, current_exe_str
        );

        std::fs::write(&script_path, script_contents)
            .map_err(|e| format!("Failed to write update script: {}", e))?;

        std::process::Command::new("cmd")
            .args(["/C", &script_path.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to launch updater: {}", e))?;

        std::process::exit(0);
    }

    #[cfg(not(target_os = "windows"))]
    {
        Err("In-app update restart is currently supported on Windows".to_string())
    }
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn apply_update_and_restart(
    installer_path: String,
    _app_handle: AppHandle,
) -> Result<(), String> {
    apply_update_and_restart_core(&installer_path)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn select_file(filter: Option<String>) -> Result<Option<String>, String> {
    let mut dialog = rfd::AsyncFileDialog::new().set_title("Select File");
    if let Some(ref f) = filter {
        if f.contains(".exe") {
            #[cfg(target_os = "windows")]
            {
                dialog = dialog.add_filter("Executable (*.exe)", &["exe"]);
            }
            #[cfg(target_os = "linux")]
            {
                dialog = dialog
                    .add_filter("Linux Executables & Scripts (*, *.AppImage, *.sh, *.desktop, *.bin)", &["AppImage", "sh", "desktop", "bin", "run", "exe"])
                    .add_filter("All Files (*)", &["*"]);
            }
            #[cfg(not(any(target_os = "windows", target_os = "linux")))]
            {
                dialog = dialog.add_filter("All Files (*)", &["*"]);
            }
        } else if f.contains(".zip") {
            dialog = dialog.add_filter("ZIP Archive (*.zip)", &["zip"]);
        }
    }
    let handle = dialog.pick_file().await;
    Ok(handle.map(|h| h.path().to_string_lossy().to_string()))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn select_directory() -> Result<Option<String>, String> {
    let handle = rfd::AsyncFileDialog::new()
        .set_title("Select Folder")
        .pick_folder()
        .await;
    Ok(handle.map(|h| h.path().to_string_lossy().to_string()))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn select_multiple_files(filter: Option<String>) -> Result<Vec<String>, String> {
    let mut dialog = rfd::AsyncFileDialog::new().set_title("Select Files");
    if let Some(ref f) = filter {
        if f.contains(".exe") {
            #[cfg(target_os = "windows")]
            {
                dialog = dialog.add_filter("Executable (*.exe)", &["exe"]);
            }
            #[cfg(target_os = "linux")]
            {
                dialog = dialog
                    .add_filter("Linux Executables & Scripts (*, *.AppImage, *.sh, *.desktop, *.bin)", &["AppImage", "sh", "desktop", "bin", "run", "exe"])
                    .add_filter("All Files (*)", &["*"]);
            }
            #[cfg(not(any(target_os = "windows", target_os = "linux")))]
            {
                dialog = dialog.add_filter("All Files (*)", &["*"]);
            }
        } else if f.contains(".zip") {
            dialog = dialog.add_filter("ZIP Archive (*.zip)", &["zip"]);
        }
    }
    let handles = dialog.pick_files().await.unwrap_or_default();
    Ok(handles.into_iter().map(|h| h.path().to_string_lossy().to_string()).collect())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn auto_detect_playnite_backups() -> Result<Vec<String>, String> {
    Ok(scanner::playnite::PlayniteScanner::auto_detect_backups())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_playnite_backup_summary(zip_path: String) -> Result<scanner::playnite::PlayniteBackupSummary, String> {
    scanner::playnite::PlayniteScanner::scan_playnite_backup_summary(&zip_path)
}

pub fn import_playnite_backup_core(
    options: &scanner::playnite::PlayniteImportOptions,
    db: &Database,
    app_handle: Option<&AppHandle>,
    mut on_game_updated: impl FnMut(&Game),
) -> Result<scanner::playnite::PlayniteImportResult, String> {
    let dest_artwork = crate::paths::app_data_dir()
        .join("artwork")
        .join("playnite");

    let (games, artwork_count) = scanner::playnite::PlayniteScanner::parse_playnite_games(
        options,
        &dest_artwork,
        app_handle,
    )?;

    let total = games.len();
    let mut imported = 0;
    let mut updated = 0;
    let mut sources_set = std::collections::HashSet::new();

    // Cache existing games once for fast, accurate matching & non-destructive preservation
    let mut all_existing = db.get_all_games().unwrap_or_default();

    for mut game in games {
        sources_set.insert(game.source.clone());

        let is_local_or_manual_src = |s: &str| {
            let l = s.trim().to_lowercase();
            l == "local" || l == "manual"
        };

        // Find existing match by ID, (source, source_id), or normalized (title, source)
        let existing_idx = all_existing.iter().position(|eg| {
            eg.id == game.id
                || (!eg.source.is_empty()
                    && eg.source.eq_ignore_ascii_case(&game.source)
                    && eg.source_id.is_some()
                    && eg.source_id == game.source_id)
                || (titles_match_for_relink(&eg.title, &game.title)
                    && (eg.source.trim().eq_ignore_ascii_case(game.source.trim())
                        || (is_local_or_manual_src(&eg.source) && is_local_or_manual_src(&game.source))))
        });

        if let Some(idx) = existing_idx {
            let existing = &all_existing[idx];
            updated += 1;

            // If the existing game was stored under an older ID (e.g. legacy playnite_{guid})
            // and the imported game now has canonical native ID (or vice versa), remove the old duplicate
            if existing.id != game.id {
                let _ = db.delete_game(&existing.id);
            }

            // --- BUG 007 FIX: Selective Non-Destructive Field Preservation ---
            // 1. Artwork preservation: If artwork was not extracted or new game has none, preserve existing artwork
            if !options.extract_artwork || game.cover_image.is_none() {
                if existing.cover_image.as_ref().map(|s| !s.trim().is_empty()).unwrap_or(false) {
                    game.cover_image = existing.cover_image.clone();
                }
            }
            if !options.extract_artwork || game.background_image.is_none() {
                if existing.background_image.as_ref().map(|s| !s.trim().is_empty()).unwrap_or(false) {
                    game.background_image = existing.background_image.clone();
                }
            }
            if !options.extract_artwork || game.icon_image.is_none() {
                if existing.icon_image.as_ref().map(|s| !s.trim().is_empty()).unwrap_or(false) {
                    game.icon_image = existing.icon_image.clone();
                }
            }
            if game.logo_image.is_none() {
                game.logo_image = existing.logo_image.clone();
            }

            // 2. Installation preservation: Never mark an installed game uninstalled
            if existing.is_installed && !game.is_installed {
                game.is_installed = true;
                if game.install_directory.is_none() {
                    game.install_directory = existing.install_directory.clone();
                }
                if game.executable_path.is_none() {
                    game.executable_path = existing.executable_path.clone();
                }
            }

            // 3. User modifications / selective options preservation
            if !options.import_playtime {
                game.playtime_seconds = existing.playtime_seconds;
                game.play_count = existing.play_count;
            } else if existing.playtime_seconds > game.playtime_seconds {
                // If local playtime is higher than backup, preserve higher playtime
                game.playtime_seconds = existing.playtime_seconds;
            }

            if game.playtime_by_device.is_none() && existing.playtime_by_device.is_some() {
                game.playtime_by_device = existing.playtime_by_device.clone();
            }

            if !options.import_last_played {
                game.last_played = existing.last_played.clone();
            }

            if !options.import_notes {
                game.notes = existing.notes.clone();
            } else if game.notes.is_none() || game.notes.as_deref().unwrap_or("").trim().is_empty() {
                game.notes = existing.notes.clone();
            }

            if !options.import_ratings {
                game.user_rating = existing.user_rating;
                game.community_score = existing.community_score;
                game.critic_score = existing.critic_score;
            }

            if !options.import_tags {
                if !existing.genres.is_empty() {
                    game.genres = existing.genres.clone();
                }
                if !existing.tags.is_empty() {
                    game.tags = existing.tags.clone();
                }
                if !existing.categories.is_empty() {
                    game.categories = existing.categories.clone();
                }
                if !existing.features.is_empty() {
                    game.features = existing.features.clone();
                }
            }

            if existing.is_favorite {
                game.is_favorite = true;
            }

            // Update in-memory cache
            all_existing[idx] = game.clone();
        } else {
            imported += 1;
            all_existing.push(game.clone());
        }

        let _ = db.upsert_game(&game);
        on_game_updated(&game);
    }

    let mut sources: Vec<String> = sources_set.into_iter().collect();
    sources.sort();

    Ok(scanner::playnite::PlayniteImportResult {
        total,
        imported,
        updated,
        skipped: 0,
        artwork_extracted: artwork_count,
        sources,
    })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn import_playnite_backup(
    options: scanner::playnite::PlayniteImportOptions,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<scanner::playnite::PlayniteImportResult, String> {
    import_playnite_backup_core(&options, &state.db, Some(&app_handle), |g| {
        let _ = app_handle.emit("game-updated", g);
    })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn open_in_explorer(path: String) -> Result<(), String> {
    let p = std::path::Path::new(&path);
    let target = if p.is_file() {
        p.parent().unwrap_or(p)
    } else {
        p
    };

    if !target.exists() {
        return Err(format!("Path does not exist: {}", target.display()));
    }

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to open Windows Explorer: {}", e))?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to open file manager via xdg-open: {}", e))?;
    }
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn scan_local_executable(path: String) -> Result<Game, String> {
    scanner::local::LocalScanner::scan_executable(&path)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn scan_local_folder(path: String) -> Result<Vec<Game>, String> {
    scanner::local::LocalScanner::scan_folder(&path)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn scan_installed_linux_apps() -> Result<Vec<Game>, String> {
    scanner::local::LocalScanner::scan_installed_desktop_apps()
}

pub fn add_local_games_core(
    games: Vec<Game>,
    db: &Database,
    mut on_game_updated: impl FnMut(&Game),
) -> Result<usize, String> {
    let mut existing_games = db.get_all_games().unwrap_or_default();
    let count = games.len();

    for incoming in games {
        if let Some(idx) = find_matching_existing_game_idx(&existing_games, &incoming) {
            // Re-link to existing game! Keep existing id, user progress, artwork, ratings, tags, notes.
            let merged = merge_incoming_into_existing_game(&existing_games[idx], &incoming);
            let _ = db.save_game_exact(&merged);
            on_game_updated(&merged);
            existing_games[idx] = merged;
        } else {
            let mut new_game = incoming;
            new_game.is_installed = true;
            new_game.updated_at = Some(chrono::Utc::now().to_rfc3339());
            let _ = db.upsert_game(&new_game);
            on_game_updated(&new_game);
            existing_games.push(new_game);
        }
    }

    Ok(count)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn add_local_games(
    games: Vec<Game>,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    add_local_games_core(games, &state.db, |g| {
        let _ = app_handle.emit("game-updated", g);
    })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_game_achievements(
    game_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<Achievement>, String> {
    state.db.get_game_achievements(&game_id)
}

#[derive(Debug, Clone, Serialize)]
pub struct FullRefreshProgress {
    pub current: usize,
    pub total: usize,
    pub phase: String,
    pub message: String,
    pub game_title: Option<String>,
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn full_refresh_library(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let mut all = state.db.get_all_games()?;
    let total_games = all.len();
    if total_games == 0 {
        return Ok(0);
    }

    // Phase 1: Playtime & Last Played Sync
    let _ = app_handle.emit("full-refresh-progress", FullRefreshProgress {
        current: 0,
        total: total_games,
        phase: "playtimes".to_string(),
        message: "Synchronizing playtimes and last played across library...".to_string(),
        game_title: None,
    });

    // Steam play history from localconfig.vdf
    let steam_history = if let Some(steam_dir) = SteamScanner::find_steam_install_dir() {
        SteamScanner::get_user_play_history(&steam_dir)
    } else {
        std::collections::HashMap::new()
    };

    // Epic playtimes from library-service and last_played from local launcher config
    let epic_integration = state.db.get_integration("epic").unwrap_or_default();
    let epic_playtimes = if epic_integration.is_authenticated {
        if let (Some(aid), Some(token)) = (epic_integration.account_id.as_deref(), epic_integration.access_token.as_deref()) {
            EpicScanner::fetch_playtime(aid, token).await.unwrap_or_default()
        } else {
            std::collections::HashMap::new()
        }
    } else {
        std::collections::HashMap::new()
    };
    let epic_last_played = EpicScanner::get_user_last_played();

    // Update playtimes & last played in DB
    for game in &mut all {
        let source_lower = game.source.to_lowercase();
        let mut changed = false;

        if source_lower == "steam" {
            if let Some(ref appid) = game.source_id {
                if let Some((pt, lp)) = steam_history.get(appid) {
                    if *pt > 0 && *pt != game.playtime_seconds {
                        game.playtime_seconds = *pt;
                        game.play_count = Some(1);
                        changed = true;
                    }
                    if lp.is_some() && *lp != game.last_played {
                        game.last_played = lp.clone();
                        changed = true;
                    }
                }
            }
        } else if source_lower == "epic" {
            if let Some(ref app_name) = game.source_id {
                if let Some(pt) = epic_playtimes.get(app_name).or_else(|| epic_playtimes.get(&app_name.to_lowercase())) {
                    if *pt > 0 && *pt != game.playtime_seconds {
                        game.playtime_seconds = *pt;
                        game.play_count = Some(1);
                        changed = true;
                    }
                }
                let lp = epic_last_played.get(app_name)
                    .or_else(|| epic_last_played.get(&app_name.to_lowercase()))
                    .or_else(|| {
                        game.notes.as_ref().and_then(|n| {
                            for part in n.split(';') {
                                let val = part.split(':').nth(1).unwrap_or("").trim();
                                if let Some(found) = epic_last_played.get(val) {
                                    return Some(found);
                                }
                            }
                            None
                        })
                    });
                if let Some(found_lp) = lp {
                    if game.last_played.as_deref() != Some(found_lp) {
                        game.last_played = Some(found_lp.clone());
                        changed = true;
                    }
                }
            }
        }

        if changed {
            let _ = state.db.upsert_game(game);
            let _ = app_handle.emit("game-updated", &game);
        }
    }

    // Phase 2: Metadata & HLTB enrichment across all games (installed & uninstalled)
    let mut refreshed_count = 0;
    for (idx, game) in all.iter_mut().enumerate() {
        let _ = app_handle.emit("full-refresh-progress", FullRefreshProgress {
            current: idx + 1,
            total: total_games,
            phase: "metadata".to_string(),
            message: format!("Refreshed metadata for {}", game.title),
            game_title: Some(game.title.clone()),
        });

        let mut modified = false;
        let source_lower = game.source.to_lowercase();
        let needs_meta = game.description.is_none() || game.tags.is_empty() || game.genres.is_empty() || game.cover_image.is_none() || game.background_image.is_none();
        let needs_hltb = game.hltb_main.is_none();

        if needs_meta {
            if source_lower == "steam" {
                if let Some(ref appid) = game.source_id {
                    if let Ok(meta) = SteamMetadataFetcher::fetch_metadata_for_appid(appid).await {
                        SteamMetadataFetcher::apply_metadata(game, meta);
                        modified = true;
                    }
                }
            } else if source_lower == "epic" {
                if let Ok(meta) = EpicMetadataFetcher::fetch_metadata_by_title(&game.title).await {
                    if game.cover_image.is_none() { game.cover_image = meta.cover_image; modified = true; }
                    if game.background_image.is_none() { game.background_image = meta.background_image; modified = true; }
                    if game.description.is_none() && meta.description.is_some() { game.description = meta.description; modified = true; }
                    if game.developer.is_none() && meta.developer.is_some() { game.developer = meta.developer; modified = true; }
                    if game.publisher.is_none() && meta.publisher.is_some() { game.publisher = meta.publisher; modified = true; }
                    if game.release_date.is_none() && meta.release_date.is_some() { game.release_date = meta.release_date; modified = true; }
                    if game.tags.is_empty() && !meta.tags.is_empty() { game.tags = meta.tags; modified = true; }
                    if game.genres.is_empty() && !meta.genres.is_empty() { game.genres = meta.genres; modified = true; }
                }

                // If Epic game still lacks rich description or genres, fallback to Steam store search
                if game.description.is_none() || game.genres.is_empty() {
                    if let Some(steam_appid) = SteamMetadataFetcher::search_appid_by_title(&game.title).await {
                        if let Ok(steam_meta) = SteamMetadataFetcher::fetch_metadata_for_appid(&steam_appid).await {
                            SteamMetadataFetcher::apply_metadata(game, steam_meta);
                            modified = true;
                        }
                    }
                }
            }
        }

        if needs_hltb {
            if let Some(hltb) = HltbFetcher::fetch_hltb(&game.title).await {
                game.hltb_main = Some(hltb.main_story_hours);
                game.hltb_extra = Some(hltb.main_extra_hours);
                game.hltb_completionist = Some(hltb.completionist_hours);
                modified = true;
            }
        }

        let needs_scores = game.critic_score.is_none() || game.community_score.is_none();
        if needs_scores {
            let scores = ScoreEnrichmentEngine::resolve_scores_for_game(
                &game.title,
                &game.source,
                game.source_id.as_deref(),
            ).await;

            if game.critic_score.is_none() && scores.critic_score.is_some() {
                game.critic_score = scores.critic_score;
                modified = true;
            }
            if game.community_score.is_none() && scores.community_score.is_some() {
                game.community_score = scores.community_score;
                modified = true;
            }
        }

        if modified {
            let _ = state.db.upsert_game(game);
            let _ = app_handle.emit("game-updated", &game);
            refreshed_count += 1;
            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        }
    }

    let _ = app_handle.emit("full-refresh-progress", FullRefreshProgress {
        current: total_games,
        total: total_games,
        phase: "completed".to_string(),
        message: format!("Full library refresh completed! {} games updated.", refreshed_count),
        game_title: None,
    });

    Ok(refreshed_count)
}

/// Extracts the latest YYYY-MM-DD unlock date from a list of unlocked achievements
fn extract_latest_unlock_date(achs: &[Achievement]) -> Option<String> {
    achs.iter()
        .filter(|a| a.is_unlocked)
        .filter_map(|a| a.unlock_time.as_deref())
        .filter_map(|ut| {
            if ut.len() >= 10 && ut.as_bytes()[4] == b'-' && ut.as_bytes()[7] == b'-' {
                Some(ut[..10].to_string())
            } else {
                None
            }
        })
        .max()
}

/// Returns (Option<account_id>, Option<access_token>) ensuring the Epic OAuth token is valid and fresh
async fn ensure_fresh_epic_auth(db: &Database) -> (Option<String>, Option<String>) {
    let integration = db.get_integration("epic").unwrap_or_default();
    if !integration.is_authenticated {
        return (None, None);
    }
    let acc_id = match integration.account_id.clone() {
        Some(id) if !id.is_empty() => id,
        _ => return (None, None),
    };
    let token = integration.access_token.clone().unwrap_or_default();

    // Verify token validity by testing playtime endpoint
    match EpicScanner::fetch_playtime(&acc_id, &token).await {
        Ok(_) => (Some(acc_id), Some(token)),
        Err(_) => {
            if let Some(ref rtoken) = integration.refresh_token {
                if let Ok(new_auth) = EpicScanner::refresh_access_token(rtoken).await {
                    let mut updated = integration.clone();
                    updated.access_token = Some(new_auth.access_token.clone());
                    if new_auth.refresh_token.is_some() {
                        updated.refresh_token = new_auth.refresh_token;
                    }
                    let _ = db.save_integration(&updated);
                    return (Some(acc_id), Some(new_auth.access_token));
                }
            }
            (Some(acc_id), Some(token))
        }
    }
}

/// Fetches Epic cloud playtimes, transparently refreshing expired OAuth tokens if refresh_token is saved
async fn fetch_epic_playtimes_fresh(db: &Database) -> std::collections::HashMap<String, u64> {
    let integration = db.get_integration("epic").unwrap_or_default();
    if !integration.is_authenticated || !integration.sync_playtime {
        return std::collections::HashMap::new();
    }
    let (acc_id, token) = ensure_fresh_epic_auth(db).await;
    match (acc_id, token) {
        (Some(aid), Some(tok)) => EpicScanner::fetch_playtime(&aid, &tok).await.unwrap_or_default(),
        _ => std::collections::HashMap::new(),
    }
}

fn parse_epic_sandbox_from_notes(notes: Option<&str>, source_id: Option<&str>) -> Option<String> {
    if let Some(n) = notes {
        if n.contains("namespace:") {
            if let Some(val) = n.split("namespace:").nth(1).and_then(|s| s.split(';').next()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
                return Some(val);
            }
        }
        if n.contains("sandbox:") {
            if let Some(val) = n.split("sandbox:").nth(1).and_then(|s| s.split(';').next()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
                return Some(val);
            }
        }
    }
    if let Some(sid) = source_id {
        let trimmed = sid.trim();
        if !trimmed.is_empty() && !trimmed.contains(' ') {
            return Some(trimmed.to_string());
        }
    }
    None
}

pub async fn sync_game_achievements_core(
    db: &Database,
    game_id: &str,
    on_update: impl Fn(&Game),
) -> Result<Vec<Achievement>, String> {
    let all = db.get_all_games()?;
    let mut game = all
        .into_iter()
        .find(|g| g.id == game_id)
        .ok_or_else(|| "Game not found".to_string())?;

    let source_lower = game.source.to_lowercase();
    if source_lower == "steam" {
        if let Some(ref appid) = game.source_id {
            if !appid.is_empty() {
                let integration = db.get_integration("steam").unwrap_or_default();
                let local_sid = SteamScanner::find_local_steamid64();
                let steamid64 = if integration.is_authenticated && integration.account_id.is_some() {
                    integration.account_id.as_deref()
                } else {
                    local_sid.as_deref()
                };

                let achievements = SteamMetadataFetcher::fetch_steam_achievements(game_id, appid, steamid64).await?;
                if !achievements.is_empty() {
                    db.save_game_achievements(game_id, &achievements)?;
                }
            }
        }
    } else if source_lower == "epic" {
        if let Some(ns) = parse_epic_sandbox_from_notes(game.notes.as_deref(), game.source_id.as_deref()) {
            let (epic_aid, epic_token) = ensure_fresh_epic_auth(db).await;

            if let Ok(achievements) = EpicMetadataFetcher::fetch_epic_achievements(game_id, &ns, epic_aid.as_deref(), epic_token.as_deref()).await {
                if !achievements.is_empty() {
                    db.save_game_achievements(game_id, &achievements)?;
                    if let Some(latest_date) = extract_latest_unlock_date(&achievements) {
                        game.last_played = Some(latest_date);
                    }
                }
            }
        }
    } else if source_lower == "gog" {
        if let Some(ref pid) = game.source_id {
            if !pid.is_empty() {
                let integration = db.get_integration("gog").unwrap_or_default();
                let uid = integration.account_id.as_deref();
                let tok = integration.access_token.as_deref();
                if let Ok(achievements) = GogScanner::fetch_gog_achievements(game_id, pid, uid, tok).await {
                    if !achievements.is_empty() {
                        db.save_game_achievements(game_id, &achievements)?;
                        if let Some(latest_date) = extract_latest_unlock_date(&achievements) {
                            if game.last_played.is_none() || game.last_played.as_deref() < Some(latest_date.as_str()) {
                                game.last_played = Some(latest_date);
                            }
                        }
                    }
                }
            }
        }
    } else if source_lower == "xbox" {
        if let Some(ref sid) = game.source_id {
            if !sid.is_empty() {
                let integration = db.get_integration("xbox").unwrap_or_default();
                if integration.is_authenticated {
                    if let (Some(ref xuid), Some(ref auth_header)) = (&integration.account_id, &integration.access_token) {
                        if let Ok(achievements) = XboxScanner::fetch_xbox_achievements(game_id, sid, xuid, auth_header).await {
                            if !achievements.is_empty() {
                                db.save_game_achievements(game_id, &achievements)?;
                                if let Some(latest_date) = extract_latest_unlock_date(&achievements) {
                                    if game.last_played.is_none() || game.last_played.as_deref() < Some(latest_date.as_str()) {
                                        game.last_played = Some(latest_date);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    } else if source_lower == "ea app" || source_lower == "ea" {
        if let Some(ref offer_id) = game.source_id {
            if !offer_id.is_empty() {
                let integration = db.get_integration("ea").unwrap_or_default();
                let pid = integration.account_id.as_deref().unwrap_or("");
                let tok = integration.access_token.as_deref();
                if let Ok(achs) = EaScanner::fetch_ea_achievements(&game.id, offer_id, pid, tok, &game.title).await {
                    if !achs.is_empty() {
                        let _ = db.save_game_achievements(&game.id, &achs);
                        if let Some(latest_date) = extract_latest_unlock_date(&achs) {
                            if game.last_played.is_none() || game.last_played.as_deref() < Some(latest_date.as_str()) {
                                game.last_played = Some(latest_date);
                            }
                        }
                    }
                }
            }
        }
    } else if source_lower == "retroachievements" || source_lower.contains("retro") || game.id.starts_with("ra_") {
        let (username, api_key) = {
            let cfg = db.get_app_config()?;
            let u = cfg.retroachievements_username.as_deref().unwrap_or("").trim().to_string();
            let k = cfg.retroachievements_api_key.as_deref().unwrap_or("").trim().to_string();
            if u.is_empty() || k.is_empty() {
                return Err(
                    "RetroAchievements credentials not configured. Please enter your username and Web API key in Settings -> APIs & Services."
                        .to_string(),
                );
            }
            (u, k)
        };

        if let Some(ref sid) = game.source_id {
            if let Ok(ra_id) = sid.parse::<u64>() {
                if let Ok(detail) = RetroAchievementsClient::fetch_game_info_and_progress(ra_id, &username, &api_key).await {
                    let achievements = RetroAchievementsClient::extract_achievements(game_id, &detail);
                    if !achievements.is_empty() {
                        db.save_game_achievements(game_id, &achievements)?;
                        if let Some(playtime) = detail.user_total_playtime {
                            if playtime > game.playtime_seconds {
                                game.playtime_seconds = playtime;
                            }
                        }
                        if let Some(latest_date) = extract_latest_unlock_date(&achievements) {
                            if game.last_played.is_none() || game.last_played.as_deref() < Some(latest_date.as_str()) {
                                game.last_played = Some(latest_date);
                            }
                        }
                    }
                }
            }
        }
    }

    let _ = db.upsert_game(&game);
    on_update(&game);

    db.get_game_achievements(game_id)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn sync_game_achievements(
    game_id: String,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<Achievement>, String> {
    let handle = app_handle.clone();
    let res = sync_game_achievements_core(&state.db, &game_id, move |g| {
        let _ = handle.emit("game-updated", g);
    }).await;
    let _ = app_handle.emit("achievements-updated", &game_id);
    res
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_game_achievement_summary(
    game_id: String,
    state: State<'_, AppState>,
) -> Result<GameAchievementSummary, String> {
    let game = state
        .db
        .get_game_by_id(&game_id)?
        .ok_or_else(|| "Game not found".to_string())?;

    state.db.get_game_achievement_summary(&game)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_hunter_profile(state: State<'_, AppState>) -> Result<HunterProfile, String> {
    let all = state.db.get_all_games_summary()?;
    state.db.get_hunter_profile(&all)
}

pub async fn sync_all_achievements_core(
    app_handle: Option<&AppHandle>,
    db: &Database,
) -> Result<HunterProfile, String> {
    let all = db.get_all_games()?;
    let steam_integration = db.get_integration("steam").unwrap_or_default();
    let steamid64 = if steam_integration.is_authenticated && steam_integration.account_id.is_some() {
        steam_integration.account_id.clone()
    } else {
        SteamScanner::find_local_steamid64()
    };

    // Ensure Epic token is fresh if authenticated
    let (epic_aid, epic_token) = ensure_fresh_epic_auth(db).await;

    let gog_int = db.get_integration("gog").unwrap_or_default();
    let gog_uid = gog_int.account_id.clone();
    let gog_tok = gog_int.access_token.clone();

    let xbox_int = db.get_integration("xbox").unwrap_or_default();
    let xbox_xuid = if xbox_int.is_authenticated { xbox_int.account_id.clone() } else { None };
    let xbox_tok = if xbox_int.is_authenticated { xbox_int.access_token.clone() } else { None };

    let ea_int = db.get_integration("ea").unwrap_or_default();
    let ea_pid = ea_int.account_id.clone().unwrap_or_default();
    let ea_tok = ea_int.access_token.clone();

    // Target games that have playtime, are installed, or already have achievements tracked in the database
    // (ignoring unplayed backlog titles to avoid rate limiting and excessive socket allocations)
    let candidate_games: Vec<Game> = all
        .into_iter()
        .filter(|g| {
            if g.playtime_seconds > 0 || g.is_installed {
                return true;
            }
            if let Ok(summary) = db.get_game_achievement_summary(g) {
                if summary.total_achievements > 0 {
                    return true;
                }
            }
            false
        })
        .collect();

    let steam_semaphore = Arc::new(tokio::sync::Semaphore::new(2));
    let general_semaphore = Arc::new(tokio::sync::Semaphore::new(6));
    let mut join_set = tokio::task::JoinSet::new();

    for game in candidate_games {
        let is_steam = game.source.eq_ignore_ascii_case("steam");
        let sem = if is_steam {
            steam_semaphore.clone()
        } else {
            general_semaphore.clone()
        };
        let sid_clone = steamid64.clone();
        let eaid_clone = epic_aid.clone();
        let etok_clone = epic_token.clone();
        let guid_clone = gog_uid.clone();
        let gtok_clone = gog_tok.clone();
        let xxuid_clone = xbox_xuid.clone();
        let xtok_clone = xbox_tok.clone();
        let epid_clone = ea_pid.clone();
        let eatok_clone = ea_tok.clone();

        join_set.spawn(async move {
            let _permit = sem.acquire_owned().await.ok()?;
            if is_steam {
                tokio::time::sleep(std::time::Duration::from_millis(60)).await;
            }
            let source_lower = game.source.to_lowercase();
            if source_lower == "steam" {
                let appid = game.source_id.as_deref().filter(|s| !s.is_empty())?;
                let achs = SteamMetadataFetcher::fetch_steam_achievements(
                    &game.id,
                    appid,
                    sid_clone.as_deref(),
                )
                .await
                .ok()?;
                Some((game, achs))
            } else if source_lower == "epic" {
                let ns = parse_epic_sandbox_from_notes(game.notes.as_deref(), game.source_id.as_deref())?;
                let achs = EpicMetadataFetcher::fetch_epic_achievements(
                    &game.id,
                    &ns,
                    eaid_clone.as_deref(),
                    etok_clone.as_deref(),
                )
                .await
                .ok()?;
                Some((game, achs))
            } else if source_lower == "gog" {
                let pid = game.source_id.as_deref().filter(|s| !s.is_empty())?;
                let achs = GogScanner::fetch_gog_achievements(
                    &game.id,
                    pid,
                    guid_clone.as_deref(),
                    gtok_clone.as_deref(),
                )
                .await
                .ok()?;
                Some((game, achs))
            } else if source_lower == "xbox" {
                let sid = game.source_id.as_deref().filter(|s| !s.is_empty())?;
                let xuid = xxuid_clone.as_deref()?;
                let xtok = xtok_clone.as_deref()?;
                let achs = XboxScanner::fetch_xbox_achievements(&game.id, sid, xuid, xtok)
                    .await
                    .ok()?;
                Some((game, achs))
            } else if source_lower == "ea app" || source_lower == "ea" {
                let oid = game.source_id.as_deref().filter(|s| !s.is_empty())?;
                let achs = EaScanner::fetch_ea_achievements(
                    &game.id,
                    oid,
                    &epid_clone,
                    eatok_clone.as_deref(),
                    &game.title,
                )
                .await
                .ok()?;
                Some((game, achs))
            } else {
                None
            }
        });
    }

    let mut has_updated_games = false;
    while let Some(res) = join_set.join_next().await {
        if let Ok(Some((mut game, achs))) = res {
            if !achs.is_empty() {
                let _ = db.save_game_achievements(&game.id, &achs);
                if let Some(latest_date) = extract_latest_unlock_date(&achs) {
                    game.last_played = Some(latest_date);
                    let _ = db.upsert_game(&game);
                    has_updated_games = true;
                }
            }
        }
    }

    if has_updated_games {
        if let Some(app) = app_handle {
            let _ = app.emit("library-updated", ());
        }
    }

    // Also sync RetroAchievements if credentials are configured
    let (ra_user, ra_key) = {
        let cfg = db.get_app_config()?;
        let u = cfg.retroachievements_username.as_deref().unwrap_or("").trim().to_string();
        let k = cfg.retroachievements_api_key.as_deref().unwrap_or("").trim().to_string();
        (u, k)
    };
    if !ra_user.is_empty() && !ra_key.is_empty() {
        let _ = sync_retroachievements_core(app_handle, db, &ra_user, &ra_key).await;
    }

    let updated_all = db.get_all_games()?;
    db.get_hunter_profile(&updated_all)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn sync_all_achievements(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<HunterProfile, String> {
    sync_all_achievements_core(Some(&app_handle), &state.db).await
}

async fn sync_retroachievements_core(
    app_handle: Option<&AppHandle>,
    db: &Database,
    username: &str,
    api_key: &str,
) -> Result<(), String> {
    let progress_list = RetroAchievementsClient::fetch_all_user_played_games(username, api_key)
        .await
        .map_err(|e| format!("Failed to fetch RetroAchievements user games: {}", e))?;

    let all_games = db.get_all_games()?;
    let current_device_id = db.get_or_create_device_id().unwrap_or_default();
    let mut game_map_by_source_id: std::collections::HashMap<String, Game> = std::collections::HashMap::new();
    let mut game_map_by_title: std::collections::HashMap<String, Game> = std::collections::HashMap::new();
    let mut game_map_by_norm: std::collections::HashMap<String, Game> = std::collections::HashMap::new();

    for g in all_games {
        let src_lower = g.source.to_lowercase();
        if src_lower.contains("retro") || g.id.starts_with("ra_") {
            if let Some(ref sid) = g.source_id {
                game_map_by_source_id.insert(sid.clone(), g.clone());
            }
            game_map_by_title.insert(g.title.to_lowercase().trim().to_string(), g.clone());
            game_map_by_norm.insert(ScoreEnrichmentEngine::normalize_title(&g.title), g);
        }
    }

    for prog in progress_list {
        let detail = match RetroAchievementsClient::fetch_game_info_and_progress(prog.game_id, username, api_key).await {
            Ok(d) => d,
            Err(e) => {
                eprintln!("[RetroAchievements] Failed to fetch game {} ({}): {}", prog.game_id, prog.title, e);
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                continue;
            }
        };

        let game_id_str = prog.game_id.to_string();
        let title_key = detail.title.to_lowercase().trim().to_string();
        let norm_key = ScoreEnrichmentEngine::normalize_title(&detail.title);

        let (mut game, is_existing_game) = if let Some(existing) = game_map_by_source_id.get(&game_id_str) {
            (existing.clone(), true)
        } else if let Some(existing) = game_map_by_title.get(&title_key) {
            (existing.clone(), true)
        } else if let Some(existing) = game_map_by_norm.get(&norm_key) {
            (existing.clone(), true)
        } else {
            (
                Game {
                    id: format!("ra_{}", prog.game_id),
                    title: detail.title.clone(),
                    source: "Emulation".to_string(),
                    source_id: Some(game_id_str.clone()),
                    platforms: detail.console_name.as_ref().map(|c| vec![c.clone()]).unwrap_or_else(|| vec!["Retro".to_string()]),
                    is_installed: false,
                    date_added: Some(chrono::Utc::now().to_rfc3339()),
                    ..Default::default()
                },
                false,
            )
        };

        if game.source.eq_ignore_ascii_case("RetroAchievements") {
            game.source = "Emulation".to_string();
        }
        if game.source_id.is_none() {
            game.source_id = Some(game_id_str.clone());
        }

        if let Some(ref console) = detail.console_name {
            if !game.platforms.iter().any(|p| p.eq_ignore_ascii_case(console)) {
                game.platforms.insert(0, console.clone());
            }
        } else if game.platforms.is_empty() {
            game.platforms.push("Retro".to_string());
        }

        if game.cover_image.is_none() || game.cover_image.as_deref().unwrap_or("").is_empty() {
            game.cover_image = RetroAchievementsClient::to_media_url(detail.image_box_art.as_deref());
        }
        if game.icon_image.is_none() || game.icon_image.as_deref().unwrap_or("").is_empty() {
            game.icon_image = RetroAchievementsClient::to_media_url(detail.image_icon.as_deref());
        }
        if game.background_image.is_none() || game.background_image.as_deref().unwrap_or("").is_empty() {
            game.background_image = RetroAchievementsClient::to_media_url(detail.image_title.as_deref());
        }
        if game.developer.is_none() {
            game.developer = detail.developer.clone();
        }
        if game.publisher.is_none() {
            game.publisher = detail.publisher.clone();
        }
        let ra_lp = prog
            .last_played
            .as_deref()
            .or(prog.most_recent_awarded_date.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        apply_remote_play_update(
            &mut game,
            ra_lp,
            detail.user_total_playtime,
            is_existing_game,
            &current_device_id,
        );

        if let Some(ref award) = prog.highest_award_kind {
            let award_lower = award.to_lowercase();
            if award_lower.contains("mastered") {
                if game.completion_status.is_none() || game.completion_status.as_deref() == Some("Auto") {
                    game.completion_status = Some("Mastered".to_string());
                }
            } else if award_lower.contains("beaten") || award_lower == "completed" {
                if game.completion_status.is_none() || game.completion_status.as_deref() == Some("Auto") {
                    game.completion_status = Some("Beaten".to_string());
                }
            }
        }
        if game.completion_status.is_none() {
            game.completion_status = Some("Auto".to_string());
        }

        let _ = db.upsert_game(&game);
        game_map_by_source_id.insert(game_id_str, game.clone());
        game_map_by_title.insert(title_key, game.clone());

        let achs = RetroAchievementsClient::extract_achievements(&game.id, &detail);
        if !achs.is_empty() {
            let _ = db.save_game_achievements(&game.id, &achs);
        }

        if let Some(app) = app_handle {
            let _ = app.emit("game-updated", &game);
            let _ = app.emit("achievements-updated", &game.id);
        }

        // Polite pace between requests to prevent HTTP 429 rate limiting
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }

    Ok(())
}

pub async fn sync_retroachievements_core_wrapper(
    app_handle: Option<&AppHandle>,
    db: &Database,
) -> Result<HunterProfile, String> {
    let (username, api_key) = {
        let cfg = db.get_app_config()?;
        let u = cfg.retroachievements_username.as_deref().unwrap_or("").trim().to_string();
        let k = cfg.retroachievements_api_key.as_deref().unwrap_or("").trim().to_string();
        if u.is_empty() || k.is_empty() {
            return Err(
                "RetroAchievements credentials not configured. Please enter your username and Web API key in Library Integrations & Managers."
                    .to_string(),
            );
        }
        (u, k)
    };

    sync_retroachievements_core(app_handle, db, &username, &api_key).await?;

    let updated_all = db.get_all_games()?;
    db.get_hunter_profile(&updated_all)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn sync_retroachievements(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<HunterProfile, String> {
    sync_retroachievements_core_wrapper(Some(&app_handle), &state.db).await
}

/// Unified per-game Refresh command (Right-Click -> Refresh):
/// Refreshes live store playtime & last_played, Achievements, HowLongToBeat, and live store scores/missing metadata.
pub async fn refresh_game_live_data_core(
    db: &Database,
    game_id: &str,
) -> Result<Game, String> {
    let all = db.get_all_games()?;
    let mut game = all
        .into_iter()
        .find(|g| g.id == game_id)
        .ok_or_else(|| "Game not found".to_string())?;

    let source_lower = game.source.to_lowercase();
    let current_device_id = db.get_or_create_device_id().unwrap_or_default();
    let allow_ext_store = !game.is_installed;

    // 1. Live Store Playtime, Last Played, Live Scores & Missing Store Metadata
    if source_lower == "steam" {
        if let Some(steam_dir) = SteamScanner::find_steam_install_dir() {
            let history = SteamScanner::get_user_play_history(&steam_dir);
            if let Some(ref appid) = game.source_id {
                if let Some((pt, lp)) = history.get(appid) {
                    apply_remote_play_update(
                        &mut game,
                        lp.as_deref(),
                        Some(*pt),
                        allow_ext_store,
                        &current_device_id,
                    );
                }
            }
        }

        if let Some(ref appid) = game.source_id {
            if !appid.is_empty() {
                if let Ok(meta) = SteamMetadataFetcher::fetch_metadata_for_appid(appid).await {
                    if meta.community_score.is_some() {
                        game.community_score = meta.community_score;
                    }
                    if meta.critic_score.is_some() {
                        game.critic_score = meta.critic_score;
                    }
                    if game.description.is_none() && meta.description.is_some() {
                        game.description = meta.description;
                    }
                    if game.developer.is_none() && meta.developer.is_some() {
                        game.developer = meta.developer;
                    }
                    if game.publisher.is_none() && meta.publisher.is_some() {
                        game.publisher = meta.publisher;
                    }
                    if game.release_date.is_none() && meta.release_date.is_some() {
                        game.release_date = meta.release_date;
                    }
                    if game.genres.is_empty() && !meta.genres.is_empty() {
                        game.genres = meta.genres;
                    }
                    if game.features.is_empty() && !meta.features.is_empty() {
                        game.features = meta.features;
                    }
                    if game.age_rating.is_none() && meta.age_rating.is_some() {
                        game.age_rating = meta.age_rating;
                    }
                }
            }
        }
    } else if source_lower == "epic" {
        let epic_playtimes = fetch_epic_playtimes_fresh(db).await;
        let epic_last_played = EpicScanner::get_user_last_played();

        if let Some(ref app_name) = game.source_id {
            let pt_opt = epic_playtimes
                .get(app_name)
                .or_else(|| epic_playtimes.get(&app_name.to_lowercase()))
                .copied();

            let lp = epic_last_played
                .get(app_name)
                .or_else(|| epic_last_played.get(&app_name.to_lowercase()))
                .or_else(|| {
                    game.notes.as_ref().and_then(|n| {
                        for part in n.split(';') {
                            let val = part.split(':').nth(1).unwrap_or("").trim();
                            if let Some(found) = epic_last_played.get(val) {
                                return Some(found);
                            }
                        }
                        None
                    })
                });
            apply_remote_play_update(
                &mut game,
                lp.map(|s| s.as_str()),
                pt_opt,
                allow_ext_store,
                &current_device_id,
            );
        }

        if game.description.is_none() || game.genres.is_empty() || game.cover_image.is_none() {
            if let Ok(meta) = EpicMetadataFetcher::fetch_metadata_by_title(&game.title).await {
                if game.cover_image.is_none() && meta.cover_image.is_some() {
                    game.cover_image = meta.cover_image;
                }
                if game.background_image.is_none() && meta.background_image.is_some() {
                    game.background_image = meta.background_image;
                }
                if game.description.is_none() && meta.description.is_some() {
                    game.description = meta.description;
                }
                if game.developer.is_none() && meta.developer.is_some() {
                    game.developer = meta.developer;
                }
                if game.publisher.is_none() && meta.publisher.is_some() {
                    game.publisher = meta.publisher;
                }
                if game.release_date.is_none() && meta.release_date.is_some() {
                    game.release_date = meta.release_date;
                }
                if game.tags.is_empty() && !meta.tags.is_empty() {
                    game.tags = meta.tags;
                }
                if game.genres.is_empty() && !meta.genres.is_empty() {
                    game.genres = meta.genres;
                }
            }
        }
    } else if source_lower == "gog" {
        let local_pt = GogScanner::get_local_playtimes();
        let local_lp = GogScanner::get_local_last_played();
        let pid_opt = game.source_id.clone();
        if let Some(ref pid) = pid_opt {
            apply_remote_play_update(
                &mut game,
                local_lp.get(pid).map(|s| s.as_str()),
                local_pt.get(pid).copied(),
                allow_ext_store,
                &current_device_id,
            );
            let integration = db.get_integration("gog").unwrap_or_default();
            if integration.is_authenticated {
                if let (Some(u), Some(id), Some(tok)) = (
                    integration.username.as_deref(),
                    integration.account_id.as_deref(),
                    integration.access_token.as_deref(),
                ) {
                    let (cloud_pt, cloud_lp) = GogScanner::fetch_cloud_stats(u, id, tok).await;
                    apply_remote_play_update(
                        &mut game,
                        cloud_lp.get(pid).map(|s| s.as_str()),
                        cloud_pt.get(pid).copied(),
                        allow_ext_store,
                        &current_device_id,
                    );
                }
            }
        }
    } else if source_lower == "emulation" || source_lower == "local" || source_lower.contains("retro") {
        let (client_id, client_secret) = {
            let cfg = db.get_app_config()?;
            let c = cfg.igdb_client_id.as_deref().unwrap_or("").trim().to_string();
            let s = cfg.igdb_client_secret.as_deref().unwrap_or("").trim().to_string();
            (c, s)
        };
        if !client_id.is_empty() && !client_secret.is_empty() {
            let hint = if !game.platforms.is_empty() { Some(game.platforms.as_slice()) } else { None };
            if let Ok(meta) = metadata::igdb::IgdbFetcher::fetch_metadata(&client_id, &client_secret, &game.title, hint).await {
                apply_igdb_meta(&mut game, meta);
            }
        }
    }

    // 2. Refresh Achievements
    if source_lower == "steam" {
        if let Some(ref appid) = game.source_id {
            if !appid.is_empty() {
                let integration = db.get_integration("steam").unwrap_or_default();
                let local_sid = SteamScanner::find_local_steamid64();
                let steamid64 = if integration.is_authenticated && integration.account_id.is_some() {
                    integration.account_id.as_deref()
                } else {
                    local_sid.as_deref()
                };
                if let Ok(achs) = SteamMetadataFetcher::fetch_steam_achievements(&game.id, appid, steamid64).await {
                    if !achs.is_empty() {
                        let _ = db.save_game_achievements(&game.id, &achs);
                    }
                }
            }
        }
    } else if source_lower == "epic" {
        if let Some(ns) = parse_epic_sandbox_from_notes(game.notes.as_deref(), game.source_id.as_deref()) {
            let (aid, token) = ensure_fresh_epic_auth(db).await;

            if let Ok(achs) = EpicMetadataFetcher::fetch_epic_achievements(&game.id, &ns, aid.as_deref(), token.as_deref()).await {
                if !achs.is_empty() {
                    let _ = db.save_game_achievements(&game.id, &achs);
                    if let Some(latest_date) = extract_latest_unlock_date(&achs) {
                        apply_remote_play_update(
                            &mut game,
                            Some(latest_date.as_str()),
                            None,
                            allow_ext_store,
                            &current_device_id,
                        );
                    }
                }
            }
        }
    } else if source_lower == "gog" {
        if let Some(ref pid) = game.source_id {
            if !pid.is_empty() {
                let integration = db.get_integration("gog").unwrap_or_default();
                let uid = integration.account_id.as_deref();
                let tok = integration.access_token.as_deref();
                if let Ok(achievements) = GogScanner::fetch_gog_achievements(&game.id, pid, uid, tok).await {
                    if !achievements.is_empty() {
                        db.save_game_achievements(&game.id, &achievements)?;
                        if let Some(latest_date) = extract_latest_unlock_date(&achievements) {
                            apply_remote_play_update(
                                &mut game,
                                Some(latest_date.as_str()),
                                None,
                                allow_ext_store,
                                &current_device_id,
                            );
                        }
                    }
                }
            }
        }
    } else if source_lower == "xbox" {
        if let Some(ref sid) = game.source_id {
            if !sid.is_empty() {
                let integration = db.get_integration("xbox").unwrap_or_default();
                if integration.is_authenticated {
                    if let (Some(ref xuid), Some(ref auth_header)) = (&integration.account_id, &integration.access_token) {
                        if let Ok(achievements) = XboxScanner::fetch_xbox_achievements(&game.id, sid, xuid, auth_header).await {
                            if !achievements.is_empty() {
                                db.save_game_achievements(&game.id, &achievements)?;
                                if let Some(latest_date) = extract_latest_unlock_date(&achievements) {
                                    apply_remote_play_update(
                                        &mut game,
                                        Some(latest_date.as_str()),
                                        None,
                                        allow_ext_store,
                                        &current_device_id,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    } else if source_lower == "ea app" || source_lower == "ea" {
        if let Some(ref offer_id) = game.source_id {
            if !offer_id.is_empty() {
                let integration = db.get_integration("ea").unwrap_or_default();
                let pid = integration.account_id.as_deref().unwrap_or("");
                let tok = integration.access_token.as_deref();
                if let Ok(achs) = EaScanner::fetch_ea_achievements(&game.id, offer_id, pid, tok, &game.title).await {
                    if !achs.is_empty() {
                        let _ = db.save_game_achievements(&game.id, &achs);
                        if let Some(latest_date) = extract_latest_unlock_date(&achs) {
                            apply_remote_play_update(
                                &mut game,
                                Some(latest_date.as_str()),
                                None,
                                allow_ext_store,
                                &current_device_id,
                            );
                        }
                    }
                }
            }
        }
    } else if source_lower == "retroachievements" || source_lower.contains("retro") || game.id.starts_with("ra_") {
        let (username, api_key) = {
            let cfg = db.get_app_config()?;
            let u = cfg.retroachievements_username.as_deref().unwrap_or("").trim().to_string();
            let k = cfg.retroachievements_api_key.as_deref().unwrap_or("").trim().to_string();
            (u, k)
        };
        if !username.is_empty() && !api_key.is_empty() {
            if let Some(ref sid) = game.source_id {
                if let Ok(ra_id) = sid.parse::<u64>() {
                    if let Ok(detail) = RetroAchievementsClient::fetch_game_info_and_progress(ra_id, &username, &api_key).await {
                        if game.cover_image.is_none() || game.cover_image.as_deref().unwrap_or("").is_empty() {
                            game.cover_image = RetroAchievementsClient::to_media_url(detail.image_box_art.as_deref());
                        }
                        if game.icon_image.is_none() || game.icon_image.as_deref().unwrap_or("").is_empty() {
                            game.icon_image = RetroAchievementsClient::to_media_url(detail.image_icon.as_deref());
                        }
                        if game.background_image.is_none() || game.background_image.as_deref().unwrap_or("").is_empty() {
                            game.background_image = RetroAchievementsClient::to_media_url(detail.image_title.as_deref());
                        }
                        let achs = RetroAchievementsClient::extract_achievements(&game.id, &detail);
                        let latest_date = if !achs.is_empty() {
                            let _ = db.save_game_achievements(&game.id, &achs);
                            extract_latest_unlock_date(&achs)
                        } else {
                            None
                        };
                        apply_remote_play_update(
                            &mut game,
                            latest_date.as_deref(),
                            detail.user_total_playtime,
                            true,
                            &current_device_id,
                        );
                    }
                }
            }
        }
    }

    // 3. Refresh HowLongToBeat
    if let Some(hltb) = HltbFetcher::fetch_hltb(&game.title).await {
        game.hltb_main = Some(hltb.main_story_hours);
        game.hltb_extra = Some(hltb.main_extra_hours);
        game.hltb_completionist = Some(hltb.completionist_hours);
    }

    if game.completion_status.is_none() || game.completion_status.as_deref() == Some("Not Played") || game.completion_status.as_deref() == Some("Played") {
        game.completion_status = Some("Auto".to_string());
    }

    // 4. Refresh Size on Disk from dedicated installation directory (or if unmeasured / exe-only)
    if game.is_installed {
        let inst_dir = game.install_directory.as_deref().map(std::path::Path::new);
        let exe_path = game.executable_path.as_deref().map(std::path::Path::new);
        if let Some(computed) =
            scanner::local::LocalScanner::resolve_game_install_size(inst_dir, exe_path)
        {
            if computed > 0 {
                game.size_on_disk = Some(computed);
            }
        }
    }

    // 5. Ensure Date Added is not empty
    if game.date_added.is_none() || game.date_added.as_deref() == Some("") {
        game.date_added = Some(chrono::Local::now().format("%Y-%m-%d").to_string());
    }

    db.populate_other_device_flag(&mut game);
    db.save_game_exact(&game)?;
    Ok(game)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn refresh_game_live_data(
    game_id: String,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<Game, String> {
    let game = refresh_game_live_data_core(&state.db, &game_id).await?;
    let _ = app_handle.emit("achievements-updated", &game.id);
    let _ = app_handle.emit("game-updated", &game);
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(game)
}

/// Lightweight bulk live sync (<400ms): updates playtimes and last_played across all Steam & Epic games
pub async fn sync_live_playtimes_core(
    db: &Database,
    on_update: impl Fn(&Game),
) -> Result<usize, String> {
    let mut all = db.get_all_games()?;
    if all.is_empty() {
        return Ok(0);
    }

    let steam_history = if let Some(steam_dir) = SteamScanner::find_steam_install_dir() {
        SteamScanner::get_user_play_history(&steam_dir)
    } else {
        std::collections::HashMap::new()
    };

    let epic_playtimes = fetch_epic_playtimes_fresh(db).await;
    let epic_last_played = EpicScanner::get_user_last_played();
    let gog_playtimes = GogScanner::get_local_playtimes();
    let gog_last_played = GogScanner::get_local_last_played();

    let mut updated_count = 0;
    let current_device_id = db.get_or_create_device_id().unwrap_or_default();

    for game in &mut all {
        let source_lower = game.source.to_lowercase();
        let mut changed = false;
        let allow_ext = !game.is_installed;

        if source_lower == "steam" {
            if let Some(ref appid) = game.source_id {
                if let Some((pt, lp)) = steam_history.get(appid) {
                    if apply_remote_play_update(
                        game,
                        lp.as_deref(),
                        Some(*pt),
                        allow_ext,
                        &current_device_id,
                    ) {
                        changed = true;
                    }
                }
            }
        } else if source_lower == "gog" {
            if let Some(ref pid) = game.source_id {
                let pt_opt = gog_playtimes.get(pid).copied();
                let lp_opt = gog_last_played.get(pid).map(|s| s.as_str());
                if apply_remote_play_update(game, lp_opt, pt_opt, allow_ext, &current_device_id) {
                    changed = true;
                }
            }
        } else if source_lower == "epic" {
            if let Some(ref app_name) = game.source_id {
                let pt_opt = epic_playtimes
                    .get(app_name)
                    .or_else(|| epic_playtimes.get(&app_name.to_lowercase()))
                    .copied();

                let lp = epic_last_played
                    .get(app_name)
                    .or_else(|| epic_last_played.get(&app_name.to_lowercase()))
                    .or_else(|| {
                        game.notes.as_ref().and_then(|n| {
                            for part in n.split(';') {
                                let val = part.split(':').nth(1).unwrap_or("").trim();
                                if let Some(found) = epic_last_played.get(val) {
                                    return Some(found);
                                }
                            }
                            None
                        })
                    });

                if let Some(found_lp) = lp {
                    if apply_remote_play_update(
                        game,
                        Some(found_lp.as_str()),
                        pt_opt,
                        allow_ext,
                        &current_device_id,
                    ) {
                        changed = true;
                    }
                } else {
                    if apply_remote_play_update(game, None, pt_opt, allow_ext, &current_device_id) {
                        changed = true;
                    }
                    if game.last_played.is_none() {
                        if let Ok(cached_achs) = db.get_game_achievements(&game.id) {
                            if let Some(latest_date) = extract_latest_unlock_date(&cached_achs) {
                                game.last_played = Some(latest_date);
                                changed = true;
                            }
                        }
                    }
                }
            }
        }

        if game.completion_status.is_none() || game.completion_status.as_deref() == Some("Not Played") || game.completion_status.as_deref() == Some("Played") {
            game.completion_status = Some("Auto".to_string());
            changed = true;
        }

        if changed {
            let _ = db.upsert_game(game);
            on_update(game);
            updated_count += 1;
        }
    }

    Ok(updated_count)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn sync_live_playtimes(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let handle = app_handle.clone();
    let count = sync_live_playtimes_core(&state.db, move |g| {
        let _ = handle.emit("game-updated", g);
    }).await?;
    if count > 0 {
        cloud_sync::spawn_background_export(state.db.clone());
    }
    Ok(count)
}

/// One-time background warmup for active (installed or played) games whose achievements haven't been indexed yet
pub async fn warmup_active_achievements_core(
    db: &Database,
    on_achievements_saved: impl Fn(&str, Option<&Game>),
) -> Result<usize, String> {
    let all = db.get_all_games()?;
    let checked_raw = db.get_setting("checked_achievement_games_v1")?.unwrap_or_else(|| "[]".to_string());
    let mut checked_set: std::collections::HashSet<String> =
        serde_json::from_str(&checked_raw).unwrap_or_default();

    let candidates: Vec<Game> = all
        .into_iter()
        .filter(|g| {
            let src = g.source.to_lowercase();
            (src == "steam" || src == "epic" || src == "gog" || src == "xbox" || src == "ea app" || src == "ea")
                && (g.is_installed || g.playtime_seconds > 0 || g.last_played.is_some())
                && !checked_set.contains(&g.id)
        })
        .filter(|g| {
            // Skip if achievements are already in DB unless Epic game has 0 unlocked cached
            match db.get_game_achievements(&g.id) {
                Ok(existing) => {
                    existing.is_empty()
                        || (g.source.eq_ignore_ascii_case("epic")
                            && existing.iter().all(|a| !a.is_unlocked))
                }
                Err(_) => true,
            }
        })
        .collect();

    if candidates.is_empty() {
        return Ok(0);
    }

    let steam_integration = db.get_integration("steam").unwrap_or_default();
    let steamid64 = if steam_integration.is_authenticated && steam_integration.account_id.is_some() {
        steam_integration.account_id
    } else {
        SteamScanner::find_local_steamid64()
    };

    let epic_integration = db.get_integration("epic").unwrap_or_default();
    let epic_aid = if epic_integration.is_authenticated {
        epic_integration.account_id
    } else {
        None
    };
    let epic_token = if epic_integration.is_authenticated {
        epic_integration.access_token
    } else {
        None
    };

    let gog_int = db.get_integration("gog").unwrap_or_default();
    let gog_uid = gog_int.account_id;
    let gog_tok = gog_int.access_token;

    let xbox_int = db.get_integration("xbox").unwrap_or_default();
    let xbox_xuid = if xbox_int.is_authenticated { xbox_int.account_id } else { None };
    let xbox_tok = if xbox_int.is_authenticated { xbox_int.access_token } else { None };

    let ea_int = db.get_integration("ea").unwrap_or_default();
    let ea_pid = ea_int.account_id.unwrap_or_default();
    let ea_tok = ea_int.access_token;

    let semaphore = Arc::new(tokio::sync::Semaphore::new(6));
    let mut join_set = tokio::task::JoinSet::new();

    for game in candidates {
        let sem = semaphore.clone();
        let sid_clone = steamid64.clone();
        let eaid_clone = epic_aid.clone();
        let etok_clone = epic_token.clone();
        let guid_clone = gog_uid.clone();
        let gtok_clone = gog_tok.clone();
        let xxuid_clone = xbox_xuid.clone();
        let xtok_clone = xbox_tok.clone();
        let epid_clone = ea_pid.clone();
        let eatok_clone = ea_tok.clone();

        join_set.spawn(async move {
            let _permit = sem.acquire_owned().await.ok()?;
            let src = game.source.to_lowercase();
            if src == "steam" {
                let appid = game.source_id.as_deref().filter(|s| !s.is_empty())?;
                let achs = SteamMetadataFetcher::fetch_steam_achievements(
                    &game.id,
                    appid,
                    sid_clone.as_deref(),
                )
                .await
                .ok()?;
                Some((game, achs))
            } else if src == "epic" {
                let ns = parse_epic_sandbox_from_notes(game.notes.as_deref(), game.source_id.as_deref())?;
                let achs = EpicMetadataFetcher::fetch_epic_achievements(
                    &game.id,
                    &ns,
                    eaid_clone.as_deref(),
                    etok_clone.as_deref(),
                )
                .await
                .ok()?;
                Some((game, achs))
            } else if src == "gog" {
                let pid = game.source_id.as_deref().filter(|s| !s.is_empty())?;
                let achs = GogScanner::fetch_gog_achievements(
                    &game.id,
                    pid,
                    guid_clone.as_deref(),
                    gtok_clone.as_deref(),
                )
                .await
                .ok()?;
                Some((game, achs))
            } else if src == "xbox" {
                let sid = game.source_id.as_deref().filter(|s| !s.is_empty())?;
                let xuid = xxuid_clone.as_deref()?;
                let xtok = xtok_clone.as_deref()?;
                let achs = XboxScanner::fetch_xbox_achievements(&game.id, sid, xuid, xtok)
                    .await
                    .ok()?;
                Some((game, achs))
            } else if src == "ea app" || src == "ea" {
                let oid = game.source_id.as_deref().filter(|s| !s.is_empty())?;
                let achs = EaScanner::fetch_ea_achievements(
                    &game.id,
                    oid,
                    &epid_clone,
                    eatok_clone.as_deref(),
                    &game.title,
                )
                .await
                .ok()?;
                Some((game, achs))
            } else {
                None
            }
        });
    }

    let mut indexed = 0;
    while let Some(res) = join_set.join_next().await {
        if let Ok(Some((mut game, achs))) = res {
            checked_set.insert(game.id.clone());
            if !achs.is_empty() {
                let _ = db.save_game_achievements(&game.id, &achs);
                let mut updated_game_opt = None;
                if game.source.eq_ignore_ascii_case("epic") && game.last_played.is_none() {
                    if let Some(latest_date) = extract_latest_unlock_date(&achs) {
                        game.last_played = Some(latest_date);
                        let _ = db.upsert_game(&game);
                        updated_game_opt = Some(&game);
                    }
                }
                on_achievements_saved(&game.id, updated_game_opt);
                indexed += 1;
            }
        }
    }

    if let Ok(serialized) = serde_json::to_string(&checked_set) {
        let _ = db.set_setting("checked_achievement_games_v1", &serialized);
    }

    Ok(indexed)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn warmup_active_achievements(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let handle = app_handle.clone();
    warmup_active_achievements_core(&state.db, move |gid, updated_g| {
        let _ = handle.emit("achievements-updated", gid);
        if let Some(g) = updated_g {
            let _ = handle.emit("game-updated", g);
        }
    }).await
}


/// Upgrades heavy animated SteamGridDB WebP/APNG files (often 15–49 MB compressed / 1.3 GB uncompressed RGBA in WebKitGTK)
/// to their lightweight hardware-accelerated .webm streams (~58 KB - 2.8 MB).
pub fn optimize_animated_artwork_core(
    db: &Database,
    on_update: impl Fn(&Game),
) -> Result<usize, String> {
    let mut all = db.get_all_games()?;
    if all.is_empty() {
        return Ok(0);
    }

    let upgrade_url = |val: &str| -> Option<String> {
        let trimmed = val.trim();
        if !trimmed.contains("steamgriddb.com") {
            return None;
        }
        let file_part = trimmed.rsplit('/').next()?.split('?').next()?;
        let (hash, ext) = file_part.rsplit_once('.')?;
        let ext_lower = ext.to_ascii_lowercase();
        let is_animated_candidate = ext_lower == "webp"
            || matches!(
                hash,
                "5164b46830eb9b286b4e6dd514d84d8c"
                    | "1bb6ff4f6f52891ba537ccb13cab09af"
                    | "02b293533a7ab5cb9362b406c8e402fd"
                    | "a14ac55a4f27472c5d894ec1c3c743d2"
            );
        if !is_animated_candidate {
            return None;
        }

        if trimmed.contains("/hero/") {
            Some(format!("https://cdn2.steamgriddb.com/hero_thumb/{}.webm", hash))
        } else if trimmed.contains("/logo/") {
            Some(format!("https://cdn2.steamgriddb.com/logo_thumb/{}.webm", hash))
        } else if trimmed.contains("/grid/") {
            Some(format!("https://cdn2.steamgriddb.com/thumb/{}.webm", hash))
        } else {
            None
        }
    };

    let mut upgraded_games = 0;
    for game in &mut all {
        let mut changed = false;

        let try_clean = |field: &mut Option<String>| -> bool {
            if let Some(ref current) = field {
                if let Some(upgraded) = upgrade_url(current) {
                    *field = Some(upgraded);
                    return true;
                }
            }
            false
        };

        if try_clean(&mut game.cover_image) { changed = true; }
        if try_clean(&mut game.background_image) { changed = true; }
        if try_clean(&mut game.logo_image) { changed = true; }

        if changed {
            let _ = db.save_game_exact(game);
            on_update(game);
            upgraded_games += 1;
        }
    }

    Ok(upgraded_games)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn optimize_animated_artwork(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let handle = app_handle.clone();
    optimize_animated_artwork_core(&state.db, move |g| {
        let _ = handle.emit("game-updated", g);
    })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_autostart_status() -> Result<bool, String> {
    Ok(AutostartManager::is_enabled())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn set_autostart(enabled: bool) -> Result<(), String> {
    AutostartManager::set_enabled(enabled)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn enrich_missing_scores(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let mut all = state.db.get_all_games().map_err(|e| e.to_string())?;
    let mut updated_count = 0;
    for game in &mut all {
        if game.critic_score.is_none() || game.community_score.is_none() {
            let scores = ScoreEnrichmentEngine::resolve_scores_for_game(
                &game.title,
                &game.source,
                game.source_id.as_deref(),
            ).await;
            let mut changed = false;
            if game.critic_score.is_none() && scores.critic_score.is_some() {
                game.critic_score = scores.critic_score;
                changed = true;
            }
            if game.community_score.is_none() && scores.community_score.is_some() {
                game.community_score = scores.community_score;
                changed = true;
            }
            if changed {
                let _ = state.db.save_game_exact(game);
                let _ = app_handle.emit("game-updated", &*game);
                updated_count += 1;
            }
        }
    }
    Ok(updated_count)
}

// ==========================================
// CONNECTED LIBRARIES & BACKUPS (PHASE 1 & 2)
// ==========================================

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_connected_libraries(state: State<'_, AppState>) -> Result<Vec<ConnectedLibraryItem>, String> {
    let mut items = Vec::new();

    let providers = [
        ("steam", "Steam", "STEAM"),
        ("epic", "Epic Games", "EPIC"),
        ("gog", "GOG Galaxy", "GOG"),
        ("xbox", "Xbox / Game Pass", "XBOX"),
        ("battlenet", "Battle.net", "BNET"),
        ("ea", "EA App", "EA"),
        ("ubisoft", "Ubisoft Connect", "UPLAY"),
        ("riot", "Riot Games", "RIOT"),
        ("amazon", "Amazon Games", "AMZN"),
    ];

    let all_games = state.db.get_all_games().unwrap_or_default();
    let sources_in_db: std::collections::HashSet<String> = all_games
        .iter()
        .map(|g| g.source.trim().to_lowercase())
        .collect();

    for (p_id, p_name, p_badge) in providers {
        let integ = state.db.get_integration(p_id).unwrap_or_default();
        let has_games = sources_in_db.iter().any(|s| s.contains(p_id));

        let is_connected = if p_id == "steam" {
            integ.is_authenticated || has_games || scanner::steam::SteamScanner::find_steam_install_dir().is_some()
        } else if p_id == "epic" {
            integ.is_authenticated || has_games || scanner::epic::EpicScanner::find_epic_data_dir().is_some()
        } else {
            integ.is_authenticated || (integ.import_installed && has_games)
        };

        if is_connected {
            items.push(ConnectedLibraryItem {
                id: p_id.to_string(),
                name: p_name.to_string(),
                category: "store".to_string(),
                badge: p_badge.to_string(),
                is_authenticated: integ.is_authenticated,
                last_sync: integ.last_sync,
            });
        }
    }

    if items.is_empty() {
        items.push(ConnectedLibraryItem {
            id: "steam".to_string(),
            name: "Steam".to_string(),
            category: "store".to_string(),
            badge: "STEAM".to_string(),
            is_authenticated: false,
            last_sync: None,
        });
        items.push(ConnectedLibraryItem {
            id: "epic".to_string(),
            name: "Epic Games".to_string(),
            category: "store".to_string(),
            badge: "EPIC".to_string(),
            is_authenticated: false,
            last_sync: None,
        });
    }

    let cfg = state.db.get_app_config().unwrap_or_default();
    if let Some(ref ra_user) = cfg.retroachievements_username {
        if !ra_user.trim().is_empty() {
            items.push(ConnectedLibraryItem {
                id: "retroachievements".to_string(),
                name: "RetroAchievements".to_string(),
                category: "emulation".to_string(),
                badge: "RA".to_string(),
                is_authenticated: true,
                last_sync: None,
            });
        }
    }

    if let Ok(consoles) = state.db.get_configured_consoles() {
        for c in consoles {
            items.push(ConnectedLibraryItem {
                id: format!("console:{}", c.id),
                name: c.name,
                category: "emulation".to_string(),
                badge: c.manufacturer,
                is_authenticated: true,
                last_sync: None,
            });
        }
    }

    Ok(items)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn create_database_backup(
    backup_name: Option<String>,
    is_automatic: Option<bool>,
    state: State<'_, AppState>,
) -> Result<BackupInfo, String> {
    state.db.create_backup(backup_name, is_automatic.unwrap_or(false))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn list_database_backups(state: State<'_, AppState>) -> Result<Vec<BackupInfo>, String> {
    state.db.list_backups()
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn restore_database_backup(
    filename: String,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.db.restore_backup(&filename)?;
    let _ = app_handle.emit("database-restored", serde_json::json!({ "filename": filename }));
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn delete_database_backup(filename: String, state: State<'_, AppState>) -> Result<(), String> {
    state.db.delete_backup(&filename)
}

pub async fn export_portable_backup_core(
    db: &Database,
    target_path: &str,
) -> Result<String, String> {
    let all_games = db.get_all_games()?;
    let configured_consoles = db.get_configured_consoles().unwrap_or_default();
    let app_config = db.get_app_config().unwrap_or_default();
    let achievements = db.get_all_achievements().unwrap_or_default();

    let file = std::fs::File::create(target_path)
        .map_err(|e| format!("Failed to create portable backup file: {}", e))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let manifest = serde_json::json!({
        "app": "OpenPlay",
        "version": "0.1.2",
        "export_date": chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        "game_count": all_games.len(),
        "console_count": configured_consoles.len(),
    });
    zip.start_file("manifest.json", options)
        .map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut zip, serde_json::to_string_pretty(&manifest).unwrap().as_bytes())
        .map_err(|e| e.to_string())?;

    zip.start_file("games.json", options)
        .map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut zip, serde_json::to_string_pretty(&all_games).unwrap().as_bytes())
        .map_err(|e| e.to_string())?;

    zip.start_file("consoles.json", options)
        .map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut zip, serde_json::to_string_pretty(&configured_consoles).unwrap().as_bytes())
        .map_err(|e| e.to_string())?;

    zip.start_file("config.json", options)
        .map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut zip, serde_json::to_string_pretty(&app_config).unwrap().as_bytes())
        .map_err(|e| e.to_string())?;

    zip.start_file("achievements.json", options)
        .map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut zip, serde_json::to_string_pretty(&achievements).unwrap().as_bytes())
        .map_err(|e| e.to_string())?;

    let local_art_dir = dirs::data_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("OpenPlay")
        .join("artwork");
    if local_art_dir.exists() {
        let mut count = 0;
        if let Ok(entries) = std::fs::read_dir(&local_art_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() && count < 250 {
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        let zip_path = format!("artwork/{}", name);
                        if let Ok(mut art_file) = std::fs::File::open(&path) {
                            if zip.start_file(&zip_path, options).is_ok() {
                                let _ = std::io::copy(&mut art_file, &mut zip);
                                count += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    zip.finish().map_err(|e| format!("Failed to finalize backup archive: {}", e))?;
    Ok(target_path.to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn export_portable_backup(
    target_path: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    export_portable_backup_core(&state.db, &target_path).await
}

pub async fn import_portable_backup_core(
    db: &Database,
    file_path: &str,
    on_update: impl Fn(&Game),
) -> Result<ImportBackupSummary, String> {
    let file = std::fs::File::open(file_path)
        .map_err(|e| format!("Failed to open backup archive: {}", e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Invalid zip archive: {}", e))?;

    let _ = db.create_backup(Some("pre_portable_import".to_string()), false);

    let games_entry = archive
        .by_name("games.json")
        .map_err(|_| "Backup archive is missing 'games.json'".to_string())?;
    let imported_games: Vec<Game> = serde_json::from_reader(games_entry)
        .map_err(|e| format!("Failed to parse games from backup: {}", e))?;

    let artwork_dest = crate::paths::app_data_dir().join("artwork");
    let _ = std::fs::create_dir_all(&artwork_dest);

    for i in 0..archive.len() {
        if let Ok(mut entry) = archive.by_index(i) {
            let name = entry.name().to_string();
            if name.starts_with("artwork/") && !name.ends_with('/') {
                let file_name = std::path::Path::new(&name)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("");
                if !file_name.is_empty() {
                    let out_path = artwork_dest.join(file_name);
                    if let Ok(mut out_file) = std::fs::File::create(out_path) {
                        let _ = std::io::copy(&mut entry, &mut out_file);
                    }
                }
            }
        }
    }

    let mut existing_games = db.get_all_games().unwrap_or_default();
    let total_games = imported_games.len();
    let mut imported_count = 0;
    let mut updated_count = 0;

    for mut new_game in imported_games {
        let existing_idx = existing_games.iter().position(|eg| {
            eg.id == new_game.id
                || (!eg.source.is_empty()
                    && eg.source.eq_ignore_ascii_case(&new_game.source)
                    && eg.source_id.is_some()
                    && eg.source_id == new_game.source_id)
                || (eg.title.trim().eq_ignore_ascii_case(new_game.title.trim())
                    && eg.source.trim().eq_ignore_ascii_case(new_game.source.trim()))
        });

        if let Some(idx) = existing_idx {
            let existing = &existing_games[idx];
            updated_count += 1;

            if existing.playtime_seconds > new_game.playtime_seconds {
                new_game.playtime_seconds = existing.playtime_seconds;
            }
            if existing.is_installed {
                new_game.is_installed = true;
                if existing.install_directory.is_some() {
                    new_game.install_directory = existing.install_directory.clone();
                }
                if existing.executable_path.is_some() {
                    new_game.executable_path = existing.executable_path.clone();
                }
            } else if let Some(ref exe) = new_game.executable_path {
                new_game.is_installed = std::path::Path::new(exe).exists();
            }
            if new_game.notes.is_none() || new_game.notes.as_deref().unwrap_or("").trim().is_empty() {
                new_game.notes = existing.notes.clone();
            }
            if new_game.user_rating.is_none() {
                new_game.user_rating = existing.user_rating;
            }
            if new_game.cover_image.is_none() {
                new_game.cover_image = existing.cover_image.clone();
            }
            if new_game.background_image.is_none() {
                new_game.background_image = existing.background_image.clone();
            }
            if new_game.icon_image.is_none() {
                new_game.icon_image = existing.icon_image.clone();
            }
            if new_game.logo_image.is_none() {
                new_game.logo_image = existing.logo_image.clone();
            }

            existing_games[idx] = new_game.clone();
        } else {
            if let Some(ref exe) = new_game.executable_path {
                new_game.is_installed = std::path::Path::new(exe).exists();
            }
            imported_count += 1;
            existing_games.push(new_game.clone());
        }

        let _ = db.upsert_game(&new_game);
        on_update(&new_game);
    }

    if let Ok(consoles_entry) = archive.by_name("consoles.json") {
        if let Ok(consoles) = serde_json::from_reader::<_, Vec<ConfiguredConsole>>(consoles_entry) {
            for c in consoles {
                let _ = db.save_configured_console(&c);
            }
        }
    }

    Ok(ImportBackupSummary {
        total_games,
        imported_count,
        updated_count,
        created_at: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
    })
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn import_portable_backup(
    file_path: String,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<ImportBackupSummary, String> {
    let handle = app_handle.clone();
    import_portable_backup_core(&state.db, &file_path, move |g| {
        let _ = handle.emit("game-updated", g);
    }).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_cloud_sync_status(state: State<'_, AppState>) -> Result<CloudSyncStatus, String> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || cloud_sync::get_cloud_sync_status(&db))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn configure_cloud_sync(
    folder_path: Option<String>,
    enabled: bool,
    sync_settings: Option<bool>,
    sync_extensions: Option<bool>,
    sync_api_keys: Option<bool>,
    state: State<'_, AppState>,
) -> Result<CloudSyncStatus, String> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || {
        if let Some(ref path) = folder_path {
            db.set_setting("cloud_sync_folder_path", path.trim())?;
        }
        db.set_setting("cloud_sync_enabled", if enabled { "1" } else { "0" })?;

        let now_utc = chrono::Utc::now().to_rfc3339();
        if let Some(ss) = sync_settings {
            db.set_setting("cloud_sync_settings_enabled", if ss { "1" } else { "0" })?;
            if ss {
                let _ = db.set_setting("ui_updated_at", &now_utc);
            }
        }
        if let Some(se) = sync_extensions {
            db.set_setting("cloud_sync_extensions_enabled", if se { "1" } else { "0" })?;
            if se {
                let _ = db.set_setting("extensions_updated_at", &now_utc);
            }
        }
        if let Some(sak) = sync_api_keys {
            db.set_setting("cloud_sync_api_keys_enabled", if sak { "1" } else { "0" })?;
            if sak {
                let _ = db.set_setting("ui_updated_at", &now_utc);
            }
        }

        if enabled {
            cloud_sync::spawn_background_export(db.clone());
        }

        cloud_sync::get_cloud_sync_status(&db)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn set_sync_device_name(name: String, state: State<'_, AppState>) -> Result<(), String> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || {
        db.set_device_name(name.trim())?;
        cloud_sync::spawn_background_export(db.clone());
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_sync_peer_devices(state: State<'_, AppState>) -> Result<Vec<PeerDeviceInfo>, String> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || {
        let status = cloud_sync::get_cloud_sync_status(&db)?;
        if let Some(ref path_str) = status.folder_path {
            let p = std::path::Path::new(path_str);
            if p.exists() {
                return cloud_sync::get_peer_devices(&db, p);
            }
        }
        Ok(Vec::new())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn trigger_cloud_sync(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<SyncSummary, String> {
    let db = state.db.clone();
    let status = cloud_sync::get_cloud_sync_status(&db)?;
    let folder_path = status
        .folder_path
        .ok_or_else(|| "Cloud sync folder path is not configured".to_string())?;

    let p = std::path::PathBuf::from(folder_path);
    if !p.exists() || !p.is_dir() {
        return Err("Configured cloud sync folder path does not exist".to_string());
    }

    let summary = tokio::task::spawn_blocking(move || {
        cloud_sync::sync_cloud_directory(&db, &p)
    })
    .await
    .map_err(|e| e.to_string())??;

    let _ = app_handle.emit("cloud-sync-completed", &summary);
    let _ = app_handle.emit("library-updated", ());
    Ok(summary)
}

// -------------------------------------------------------------
// Save Location & Cloud Save Versioning Commands
// -------------------------------------------------------------

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_game_save_state(
    game_id: String,
    force_refresh_detection: Option<bool>,
    state: State<'_, AppState>,
) -> Result<GameSaveState, String> {
    let db = state.db.clone();
    saves::get_game_save_state(&db, &game_id, force_refresh_detection.unwrap_or(false)).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn save_custom_save_paths(
    game_id: String,
    save_paths: Vec<String>,
    config_paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<GameSaveState, String> {
    let db = state.db.clone();
    saves::save_custom_save_paths(&db, &game_id, save_paths, config_paths).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn set_game_cloud_save_settings(
    game_id: String,
    enabled: bool,
    retention_override: Option<u32>,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<GameSaveState, String> {
    let db = state.db.clone();
    let res = saves::set_game_cloud_save_settings(&db, &game_id, enabled, retention_override).await?;
    if let Ok(Some(updated_game)) = db.get_game_by_id(&game_id) {
        let _ = app_handle.emit("game-updated", &updated_game);
    }
    Ok(res)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn force_push_cloud_save(
    game_id: String,
    note: Option<String>,
    allow_oversized: Option<bool>,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<CloudSaveActionResult, String> {
    let db = state.db.clone();
    let res = saves::force_push_cloud_save(&db, &game_id, note, allow_oversized.unwrap_or(false)).await?;
    if !res.skipped {
        let _ = app_handle.emit("save-backup-completed", &serde_json::json!({ "game_id": game_id }));
    }
    Ok(res)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn restore_cloud_save_snapshot(
    game_id: String,
    snapshot_id: String,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<CloudSaveActionResult, String> {
    let db = state.db.clone();
    let res = saves::restore_cloud_save_snapshot(&db, &game_id, &snapshot_id).await?;
    let _ = app_handle.emit("save-backup-completed", &serde_json::json!({ "game_id": game_id }));
    Ok(res)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn delete_cloud_save_snapshot(
    game_id: String,
    snapshot_id: String,
    state: State<'_, AppState>,
) -> Result<GameSaveState, String> {
    let db = state.db.clone();
    saves::delete_cloud_save_snapshot(&db, &game_id, &snapshot_id).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn restore_local_safety_backup(
    game_id: String,
    backup_id: String,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<GameSaveState, String> {
    let db = state.db.clone();
    let res = saves::restore_local_safety_backup(&db, &game_id, &backup_id).await?;
    let _ = app_handle.emit("save-backup-completed", &serde_json::json!({ "game_id": game_id }));
    Ok(res)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn check_pre_launch_cloud_save(
    game_id: String,
    state: State<'_, AppState>,
) -> Result<PreLaunchSaveCheck, String> {
    let db = state.db.clone();
    saves::check_pre_launch_cloud_save(&db, &game_id).await
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_cloud_saves_overview(state: State<'_, AppState>) -> Result<CloudSavesOverview, String> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || saves::get_cloud_saves_overview(&db))
        .await
        .map_err(|e| e.to_string())?
}

// -------------------------------------------------------------
// Themes Management Commands
// -------------------------------------------------------------

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_installed_themes(state: State<'_, AppState>) -> Result<Vec<themes::ThemeInfo>, String> {
    themes::list_themes(&state.db)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn import_theme_zip(zip_path: String, state: State<'_, AppState>) -> Result<themes::ThemeInfo, String> {
    let info = themes::import_theme_zip(&state.db, &zip_path)?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(info)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn delete_theme(theme_id: String, state: State<'_, AppState>) -> Result<(), String> {
    themes::delete_theme(&state.db, &theme_id)?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_active_theme_id(state: State<'_, AppState>) -> Result<String, String> {
    Ok(themes::get_active_theme_id(&state.db))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn set_active_theme(theme_id: String, state: State<'_, AppState>) -> Result<(), String> {
    themes::set_active_theme(&state.db, &theme_id)?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_active_console_theme_id(state: State<'_, AppState>) -> Result<String, String> {
    Ok(themes::get_active_console_theme_id(&state.db))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn set_active_console_theme(theme_id: String, state: State<'_, AppState>) -> Result<(), String> {
    themes::set_active_console_theme(&state.db, &theme_id)?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(())
}

pub fn execute_system_power_action(action: &str) -> Result<(), String> {
    let normalized = action.trim().to_lowercase();
    match normalized.as_str() {
        "sleep" | "suspend" => {
            #[cfg(target_os = "windows")]
            {
                std::process::Command::new("rundll32.exe")
                    .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                    .spawn()
                    .map_err(|e| format!("Failed to put system to sleep: {}", e))?;
                return Ok(());
            }
            #[cfg(target_os = "macos")]
            {
                std::process::Command::new("pmset")
                    .arg("sleepnow")
                    .spawn()
                    .map_err(|e| format!("Failed to put system to sleep: {}", e))?;
                return Ok(());
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                std::process::Command::new("systemctl")
                    .arg("suspend")
                    .spawn()
                    .map_err(|e| format!("Failed to suspend system via systemctl: {}", e))?;
                return Ok(());
            }
        }
        "restart" | "reboot" => {
            #[cfg(target_os = "windows")]
            {
                std::process::Command::new("shutdown")
                    .args(["/r", "/t", "0"])
                    .spawn()
                    .map_err(|e| format!("Failed to restart system: {}", e))?;
                return Ok(());
            }
            #[cfg(target_os = "macos")]
            {
                std::process::Command::new("osascript")
                    .args(["-e", "tell app \"System Events\" to restart"])
                    .spawn()
                    .map_err(|e| format!("Failed to restart system: {}", e))?;
                return Ok(());
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                std::process::Command::new("systemctl")
                    .arg("reboot")
                    .spawn()
                    .map_err(|e| format!("Failed to reboot system via systemctl: {}", e))?;
                return Ok(());
            }
        }
        "shutdown" | "poweroff" => {
            #[cfg(target_os = "windows")]
            {
                std::process::Command::new("shutdown")
                    .args(["/s", "/t", "0"])
                    .spawn()
                    .map_err(|e| format!("Failed to shut down system: {}", e))?;
                return Ok(());
            }
            #[cfg(target_os = "macos")]
            {
                std::process::Command::new("osascript")
                    .args(["-e", "tell app \"System Events\" to shut down"])
                    .spawn()
                    .map_err(|e| format!("Failed to shut down system: {}", e))?;
                return Ok(());
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                std::process::Command::new("systemctl")
                    .arg("poweroff")
                    .spawn()
                    .map_err(|e| format!("Failed to power off system via systemctl: {}", e))?;
                return Ok(());
            }
        }
        _ => Err(format!("Unsupported system power action: {}", action)),
    }
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn system_power_action(action: String) -> Result<(), String> {
    execute_system_power_action(&action)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_theme_config(theme_id: String, state: State<'_, AppState>) -> Result<std::collections::HashMap<String, serde_json::Value>, String> {
    themes::get_theme_config(&state.db, &theme_id)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn save_theme_config(theme_id: String, config_json: String, state: State<'_, AppState>) -> Result<(), String> {
    themes::save_theme_config(&state.db, &theme_id, &config_json)?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_theme_css(theme_id: String) -> Result<String, String> {
    themes::get_theme_css(&theme_id)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn open_themes_folder() -> Result<(), String> {
    let dir = themes::get_themes_dir();
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

// -------------------------------------------------------------
// Plugins Management Commands
// -------------------------------------------------------------

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn get_installed_plugins(state: State<'_, AppState>) -> Result<Vec<plugins::PluginInfo>, String> {
    plugins::list_plugins(&state.db)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn import_plugin_zip(zip_path: String, state: State<'_, AppState>) -> Result<plugins::PluginInfo, String> {
    let info = plugins::import_plugin_zip(&state.db, &zip_path)?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(info)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn delete_plugin(plugin_id: String, state: State<'_, AppState>) -> Result<(), String> {
    plugins::delete_plugin(&state.db, &plugin_id)?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn toggle_plugin(plugin_id: String, enabled: bool, state: State<'_, AppState>) -> Result<(), String> {
    plugins::toggle_plugin(&state.db, &plugin_id, enabled)?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_plugin_config(plugin_id: String, state: State<'_, AppState>) -> Result<std::collections::HashMap<String, serde_json::Value>, String> {
    plugins::get_plugin_config(&state.db, &plugin_id)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn save_plugin_config(plugin_id: String, config_json: String, state: State<'_, AppState>) -> Result<(), String> {
    plugins::save_plugin_config(&state.db, &plugin_id, &config_json)?;
    cloud_sync::spawn_background_export(state.db.clone());
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_plugin_launch_context(
    plugin_id: String,
    game_id: String,
    state: State<'_, AppState>,
) -> Result<launcher::GameLaunchContext, String> {
    plugins::require_plugin_any_permission(&state.db, &plugin_id, &["launch:custom", "library:read"])?;
    GameLauncher::resolve_game_launch_context(&state.db, &game_id)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn launch_game_via_plugin(
    plugin_id: String,
    game_id: String,
    executable: String,
    args: Option<Vec<String>>,
    working_dir: Option<String>,
    env: Option<std::collections::HashMap<String, String>>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    plugins::require_plugin_any_permission(&state.db, &plugin_id, &["launch:custom"])?;
    GameLauncher::launch_custom_command(
        launcher::LauncherEventSink::Tauri(app),
        state.db.clone(),
        game_id,
        executable,
        args.unwrap_or_default(),
        working_dir,
        env.unwrap_or_default(),
    )
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn run_plugin_command(
    plugin_id: String,
    executable: String,
    args: Option<Vec<String>>,
    working_dir: Option<String>,
    timeout_ms: Option<u64>,
    state: State<'_, AppState>,
) -> Result<plugins::PluginCommandOutput, String> {
    let db = state.db.clone();
    let args_vec = args.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        plugins::run_plugin_command(
            &db,
            &plugin_id,
            &executable,
            &args_vec,
            working_dir.as_deref(),
            timeout_ms,
        )
    })
    .await
    .map_err(|e| format!("Plugin command task failed: {}", e))?
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn open_plugins_folder() -> Result<(), String> {
    let dir = plugins::get_plugins_dir();
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_filesystem_roots() -> Result<Vec<FsRootEntry>, String> {
    gamepad::get_filesystem_roots_core()
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn list_directory_entries(
    path: Option<String>,
    include_files: bool,
    filter: Option<String>,
    show_hidden: Option<bool>,
) -> Result<FsDirectoryListing, String> {
    gamepad::list_directory_entries_core(path, include_files, filter, show_hidden.unwrap_or(false))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_native_gamepad_state(state: State<'_, AppState>) -> Result<NativeGamepadSnapshot, String> {
    state
        .native_gamepad
        .lock()
        .map(|g| g.clone())
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "linux")]
    {
        // Fix for WebKitGTK / NVIDIA Wayland explicit-sync protocol crash
        // Disabling explicit sync prevents the Wayland crash while keeping FULL GPU hardware acceleration!
        if std::env::var_os("__NV_DISABLE_EXPLICIT_SYNC").is_none() {
            std::env::set_var("__NV_DISABLE_EXPLICIT_SYNC", "1");
        }
    }

    let database = Arc::new(Database::new().expect("Failed to initialize OpenPlay SQLite database"));
    let db_for_setup = database.clone();
    let native_gamepad = Arc::new(std::sync::Mutex::new(NativeGamepadSnapshot::default()));
    let gamepad_for_setup = native_gamepad.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            db: database,
            native_gamepad,
        })
        .setup(move |app| {
            // Seed default theme and bundled plugins from packaged resources if not present / updated
            let resource_dir = app.path().resource_dir().ok();
            let _ = themes::seed_default_theme(resource_dir.as_deref());
            let _ = plugins::seed_bundled_plugins();
            gamepad::start_native_gamepad_watcher(app.handle().clone(), gamepad_for_setup);

            if let Some(window) = app.get_webview_window("main") {
                if let Some(icon) = app.default_window_icon() {
                    let _ = window.set_icon(icon.clone());
                }
                let win_clone = window.clone();
                // Ensure the window starts inside valid screen bounds (only if not minimized)
                if let Ok(pos) = window.outer_position() {
                    let is_minimized = window.is_minimized().unwrap_or(false);
                    if !is_minimized && (pos.x < -10000 || pos.y < -10000) {
                        let _ = window.center();
                    }
                }
                // Safeguard against sudden off-screen cursor drops during dragging
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::Moved(pos) = event {
                        // On Windows, minimized windows are parked at (-32000, -32000).
                        // Calling center() while minimized corrupts Win32 placement and
                        // prevents the taskbar icon from restoring the window!
                        if win_clone.is_minimized().unwrap_or(false) {
                            return;
                        }
                        if pos.x < -10000 || pos.y < -10000 {
                            let _ = win_clone.center();
                        }
                    }
                });
            }

            let app_handle_bg = app.handle().clone();
            let db_bg = db_for_setup.clone();

            tauri::async_runtime::spawn(async move {
                // 1. Initial 5-second grace period so the UI window displays instantly
                tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;

                // 2. Check if startup sync is enabled in config
                if let Ok(cfg) = db_bg.get_app_config() {
                    let should_sync = cfg.sync_on_startup.unwrap_or(true);
                    if should_sync {
                        eprintln!("[BackgroundSync] Running startup library sync across connected providers...");
                        let _ = sync_all_libraries_core(Some(&app_handle_bg), &db_bg, false).await;
                    }
                }

                // 2b. Check if periodic auto-backup is due on startup
                if let Ok(mut cfg) = db_bg.get_app_config() {
                    let freq = cfg.backup_frequency.as_deref().unwrap_or("daily");
                    if freq != "disabled" {
                        let is_due = match cfg.last_backup_time.as_deref() {
                            None => true,
                            Some(t) => {
                                if let Ok(last_dt) = chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S") {
                                    let now = chrono::Local::now().naive_local();
                                    let diff = now.signed_duration_since(last_dt);
                                    if freq == "weekly" {
                                        diff.num_days() >= 7
                                    } else {
                                        diff.num_days() >= 1
                                    }
                                } else {
                                    true
                                }
                            }
                        };

                        if is_due {
                            eprintln!("[AutoBackup] Creating periodic automated database backup...");
                            if let Ok(info) = db_bg.create_backup(None, true) {
                                eprintln!("[AutoBackup] Snapshot saved: {} ({} bytes, {} games)", info.filename, info.size_bytes, info.game_count);
                                cfg.last_backup_time = Some(chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string());
                                let _ = db_bg.save_app_config(&cfg);

                                let retention = cfg.backup_retention_count.unwrap_or(5) as usize;
                                let _ = db_bg.prune_backups(retention);
                            }
                        }
                    }
                }

                // 3. Startup Cloud Sync (5 second delay)
                tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                let run_cloud_on_startup = db_bg
                    .get_app_config()
                    .ok()
                    .and_then(|c| c.cloud_sync_on_startup)
                    .unwrap_or(true);
                if run_cloud_on_startup {
                    if let Ok(status) = cloud_sync::get_cloud_sync_status(&db_bg) {
                        if status.enabled && status.is_folder_valid {
                            if let Some(folder) = status.folder_path {
                                eprintln!("[CloudSync] Executing startup cloud sync from {:?}", folder);
                                let p = std::path::PathBuf::from(folder);
                                if let Ok(summary) = cloud_sync::sync_cloud_directory(&db_bg, &p) {
                                    let _ = app_handle_bg.emit("cloud-sync-completed", &summary);
                                    let _ = app_handle_bg.emit("library-updated", ());
                                }
                            }
                        }
                    }
                }

                // Background Save Location Pre-Warmer for installed games
                {
                    let db_save = db_bg.clone();
                    let app_save = app_handle_bg.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(tokio::time::Duration::from_secs(4)).await;
                        let warmed = saves::warm_installed_game_save_locations(&db_save, |gid| {
                            let _ = app_save.emit("save-locations-warmed", &serde_json::json!({ "game_id": gid }));
                        })
                        .await;
                        if warmed > 0 {
                            eprintln!("[SaveDiscovery] Background pre-warmed save rules for {} installed games", warmed);
                        }
                    });
                }

                // 4. Periodic loop (checks every 60 seconds against user-configured intervals)
                let mut last_periodic_sync = std::time::Instant::now();
                let mut last_cloud_sync_tick = std::time::Instant::now();
                loop {
                    tokio::time::sleep(tokio::time::Duration::from_secs(60)).await;

                    // Periodic cloud sync if enabled (respects cloud_sync_interval_minutes, default 15m)
                    let cloud_interval_mins = db_bg
                        .get_app_config()
                        .ok()
                        .and_then(|c| c.cloud_sync_interval_minutes)
                        .unwrap_or(15);
                    if cloud_interval_mins > 0
                        && last_cloud_sync_tick.elapsed().as_secs() >= (cloud_interval_mins as u64) * 60
                    {
                        last_cloud_sync_tick = std::time::Instant::now();
                        if let Ok(status) = cloud_sync::get_cloud_sync_status(&db_bg) {
                            if status.enabled && status.is_folder_valid {
                                if let Some(folder) = status.folder_path {
                                    let p = std::path::PathBuf::from(folder);
                                    if let Ok(summary) = cloud_sync::sync_cloud_directory(&db_bg, &p) {
                                        let _ = app_handle_bg.emit("cloud-sync-completed", &summary);
                                        let _ = app_handle_bg.emit("library-updated", ());
                                    }
                                }
                            }
                        }
                    }

                    if let Ok(cfg) = db_bg.get_app_config() {
                        let interval_hours = cfg.periodic_playtime_sync_hours.unwrap_or(0);
                        if interval_hours > 0 {
                            let required_secs = (interval_hours as u64) * 3600;
                            if last_periodic_sync.elapsed().as_secs() >= required_secs {
                                // Gaming-aware check: don't sync if user is currently playing
                                let sink = crate::launcher::LauncherEventSink::Tauri(app_handle_bg.clone());
                                let running = GameLauncher::get_running_games(Some(&sink), Some(&db_bg));
                                if !running.is_empty() {
                                    eprintln!("[BackgroundSync] Periodic sync deferred: active game running ({:?})", running);
                                    continue;
                                }

                                eprintln!("[BackgroundSync] Executing periodic background playtime sync ({}h interval)...", interval_hours);
                                let _ = sync_all_libraries_core(Some(&app_handle_bg), &db_bg, true).await;
                                last_periodic_sync = std::time::Instant::now();
                            }
                        }
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_games,
            get_all_games,
            get_games_page,
            get_game_by_id,
            scan_steam_library,
            fetch_game_metadata,
            get_steam_current_players,
            get_game_current_players,
            get_steam_news,
            get_store_trailers,
            get_game_hltb,
            search_steamgriddb,
            search_steamgriddb_games,
            save_steamgriddb_key,
            get_steamgriddb_key,
            save_igdb_keys,
            get_igdb_keys,
            fetch_metadata_from_source,
            apply_custom_artwork,
            sync_all_metadata,
            full_refresh_library,
            get_steam_integration,
            save_steam_integration,
            open_steam_login_window,
            authenticate_steam_account,
            logout_steam,
            get_epic_integration,
            save_epic_integration,
            open_epic_login_window,
            authenticate_epic_code,
            logout_epic,
            scan_epic_library,
            clear_all_games,
            save_game,
            delete_game,
            toggle_favorite,
            set_game_favorite,
            launch_game,
            install_game,
            sync_local_install_status,
            stop_game,
            get_running_games,
            get_available_runners,
            select_file,
            select_multiple_files,
            select_directory,
            auto_detect_playnite_backups,
            get_playnite_backup_summary,
            import_playnite_backup,
            scan_local_executable,
            scan_local_folder,
            scan_installed_linux_apps,
            add_local_games,
            get_app_config,
            save_app_config,
            get_game_achievements,
            sync_game_achievements,
            sync_all_achievements,
            sync_retroachievements,
            refresh_game_live_data,
            sync_live_playtimes,
            warmup_active_achievements,
            get_game_achievement_summary,
            get_hunter_profile,
            open_in_explorer,
            get_game_news,
            set_game_hidden,
            get_app_version,
            check_for_app_updates,
            download_app_update,
            apply_update_and_restart,
            optimize_animated_artwork,
            get_autostart_status,
            set_autostart,
            enrich_missing_scores,
            get_emulator_profiles,
            save_emulator_profile,
            delete_emulator_profile,
            get_configured_consoles,
            save_configured_console,
            delete_configured_console,
            scan_console_roms,
            scan_and_import_console_roms,
            get_community_systems,
            save_community_systems,
            open_systems_folder,
            scan_retroarch_cores,
            list_installed_linux_emulators,
            resolve_linux_emulator_target,
            scan_rom_directory,
            get_provider_integration,
            save_provider_integration,
            logout_provider,
            open_gog_login_window,
            authenticate_gog_code,
            open_xbox_login_window,
            authenticate_xbox_token,
            open_battlenet_login_window,
            authenticate_battlenet_payload,
            open_ea_login_window,
            authenticate_ea_token,
            open_ubisoft_login_window,
            authenticate_ubisoft_ticket,
            open_amazon_login_window,
            authenticate_amazon_code,
            scan_provider_library,
            sync_all_libraries,
            get_connected_libraries,
            create_database_backup,
            list_database_backups,
            restore_database_backup,
            delete_database_backup,
            export_portable_backup,
            import_portable_backup,
            get_cloud_sync_status,
            configure_cloud_sync,
            set_sync_device_name,
            get_sync_peer_devices,
            trigger_cloud_sync,
            get_game_save_state,
            save_custom_save_paths,
            set_game_cloud_save_settings,
            force_push_cloud_save,
            restore_cloud_save_snapshot,
            delete_cloud_save_snapshot,
            restore_local_safety_backup,
            check_pre_launch_cloud_save,
            get_cloud_saves_overview,
            get_installed_themes,
            import_theme_zip,
            delete_theme,
            get_active_theme_id,
            set_active_theme,
            get_active_console_theme_id,
            set_active_console_theme,
            system_power_action,
            get_theme_config,
            save_theme_config,
            get_theme_css,
            open_themes_folder,
            get_installed_plugins,
            import_plugin_zip,
            delete_plugin,
            toggle_plugin,
            get_plugin_config,
            save_plugin_config,
            get_plugin_launch_context,
            launch_game_via_plugin,
            run_plugin_command,
            open_plugins_folder,
            get_filesystem_roots,
            list_directory_entries,
            get_native_gamepad_state,
            get_app_logs,
            clear_app_logs
        ])
        .run(tauri::generate_context!())
        .expect("error while running OpenPlay application");
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn get_app_logs(limit: Option<usize>) -> Result<Vec<app_log::AppLogEntry>, String> {
    Ok(app_log::get_entries(limit.unwrap_or(200)))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
fn clear_app_logs() -> Result<(), String> {
    app_log::clear_entries();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_local_filesystem_path() {
        assert!(is_local_filesystem_path(r"C:\Games\Hollow Knight\hollow_knight.exe"));
        assert!(is_local_filesystem_path("D:/Games/Hollow Knight"));
        assert!(is_local_filesystem_path(r"\\Server\Share\game.exe"));
        assert!(is_local_filesystem_path("/usr/games/bin/game"));

        assert!(!is_local_filesystem_path(""));
        assert!(!is_local_filesystem_path(r"\\"));
        assert!(!is_local_filesystem_path("//"));
        assert!(!is_local_filesystem_path("steam://run/123"));
        assert!(!is_local_filesystem_path("com.epicgames.launcher://apps/game"));
        assert!(!is_local_filesystem_path("shell:appsfolder\\Package!App"));
    }

    #[test]
    fn test_normalize_title_for_match() {
        assert_eq!(normalize_title_for_match("Hollow Knight"), "hollowknight");
        assert_eq!(normalize_title_for_match("Hollow Knight: Silksong!"), "hollowknightsilksong");
        assert_eq!(normalize_title_for_match("VALORANT"), "valorant");
        assert_eq!(normalize_title_for_match("The Witcher 3: Wild Hunt"), "thewitcher3wildhunt");
    }

    #[test]
    fn test_check_game_installation_status_riot_nonexistent() {
        let game = Game {
            id: "riot_valorant".to_string(),
            title: "VALORANT".to_string(),
            source: "Riot Games".to_string(),
            install_directory: Some(r"C:\Nonexistent_Riot_Games_Path_12345\VALORANT".to_string()),
            is_installed: true,
            ..Default::default()
        };
        // Should detect directory doesn't exist and return false
        assert!(!check_game_installation_status(&game));
    }

    #[test]
    fn test_check_game_installation_status_local_missing() {
        let game = Game {
            id: "local_12345".to_string(),
            title: "My Custom Game".to_string(),
            source: "Manual".to_string(),
            install_directory: Some(r"C:\Nonexistent_Games_Folder_9999\Game".to_string()),
            executable_path: Some(r"C:\Nonexistent_Games_Folder_9999\Game\game.exe".to_string()),
            is_installed: true,
            ..Default::default()
        };
        // Neither executable nor install dir exists on disk
        assert!(!check_game_installation_status(&game));
    }

    #[test]
    fn test_save_game_core_relinks_uninstalled_entry_without_data_loss() {
        let temp_db_path = std::env::temp_dir().join(format!(
            "openplay_test_relink_save_{}.db",
            uuid::Uuid::new_v4()
        ));
        let db = Database::new_at_path(&temp_db_path).expect("create temp db");

        // Existing uninstalled Hollow Knight entry with rich metadata, artwork, playtime, notes, ratings
        let existing_hk = Game {
            id: "playnite_hk_12345".to_string(),
            title: "Hollow Knight".to_string(),
            source: "Local".to_string(),
            is_installed: false,
            is_favorite: true,
            playtime_seconds: 144_000,
            last_played: Some("2026-10-15 21:00".to_string()),
            cover_image: Some("/custom/artwork/hk_cover.png".to_string()),
            background_image: Some("/custom/artwork/hk_hero.png".to_string()),
            logo_image: Some("/custom/artwork/hk_logo.png".to_string()),
            developer: Some("Team Cherry".to_string()),
            publisher: Some("Team Cherry".to_string()),
            description: Some("Forge your own path in Hollow Knight!".to_string()),
            genres: vec!["Metroidvania".to_string(), "Souls-like".to_string()],
            tags: vec!["Indie".to_string()],
            user_rating: Some(95),
            critic_score: Some(90),
            notes: Some("112% Pantheon run".to_string()),
            completion_status: Some("Completed".to_string()),
            hltb_main: Some(27.0),
            playtime_by_device: Some("{\"desktop\":144000}".to_string()),
            ..Default::default()
        };
        db.save_game_exact(&existing_hk).expect("seed existing hollow knight");

        // Incoming newly scanned local executable for Hollow Knight
        let incoming_candidate = Game {
            id: "local_999999".to_string(),
            title: "Hollow Knight".to_string(),
            source: "Manual".to_string(),
            executable_path: Some(r"D:\Games\Hollow Knight\hollow_knight.exe".to_string()),
            install_directory: Some(r"D:\Games\Hollow Knight".to_string()),
            size_on_disk: Some(7_500_000_000),
            is_installed: true,
            playtime_seconds: 0,
            ..Default::default()
        };

        let saved = save_game_core(incoming_candidate, &db).expect("save_game_core should succeed");

        // Verify original ID and all rich data were preserved, and no duplicate row was created
        assert_eq!(saved.id, "playnite_hk_12345");
        assert!(saved.is_installed);
        assert_eq!(saved.executable_path.as_deref(), Some(r"D:\Games\Hollow Knight\hollow_knight.exe"));
        assert_eq!(saved.install_directory.as_deref(), Some(r"D:\Games\Hollow Knight"));
        assert_eq!(saved.size_on_disk, Some(7_500_000_000));
        assert_eq!(saved.playtime_seconds, 144_000);
        assert_eq!(saved.cover_image.as_deref(), Some("/custom/artwork/hk_cover.png"));
        assert_eq!(saved.background_image.as_deref(), Some("/custom/artwork/hk_hero.png"));
        assert_eq!(saved.logo_image.as_deref(), Some("/custom/artwork/hk_logo.png"));
        assert_eq!(saved.developer.as_deref(), Some("Team Cherry"));
        assert_eq!(saved.description.as_deref(), Some("Forge your own path in Hollow Knight!"));
        assert_eq!(saved.notes.as_deref(), Some("112% Pantheon run"));
        assert_eq!(saved.user_rating, Some(95));
        assert_eq!(saved.completion_status.as_deref(), Some("Completed"));
        assert_eq!(saved.hltb_main, Some(27.0));
        assert_eq!(saved.playtime_by_device.as_deref(), Some("{\"desktop\":144000}"));
        assert!(saved.is_favorite);

        let all_in_db = db.get_all_games().expect("get all games");
        assert_eq!(all_in_db.len(), 1, "Must not create a duplicate row in DB");
        assert_eq!(all_in_db[0].id, "playnite_hk_12345");
        assert_eq!(all_in_db[0].playtime_seconds, 144_000);

        let _ = std::fs::remove_file(&temp_db_path);
    }

    #[test]
    fn test_add_local_games_core_relinks_uninstalled_and_roms() {
        let temp_db_path = std::env::temp_dir().join(format!(
            "openplay_test_relink_batch_{}.db",
            uuid::Uuid::new_v4()
        ));
        let db = Database::new_at_path(&temp_db_path).expect("create temp db");

        let existing_rom = Game {
            id: "playnite_rom_metroid".to_string(),
            title: "Super Metroid".to_string(),
            source: "Emulation".to_string(),
            is_installed: false,
            playtime_seconds: 36_000,
            cover_image: Some("/artwork/smetroid_box.png".to_string()),
            description: Some("Classic 1994 SNES action-adventure.".to_string()),
            user_rating: Some(98),
            platforms: vec!["Super Nintendo".to_string()],
            ..Default::default()
        };
        db.save_game_exact(&existing_rom).expect("seed existing rom");

        let incoming_batch = vec![Game {
            id: "local_batch_1".to_string(),
            title: "Super Metroid".to_string(),
            source: "Emulation".to_string(),
            executable_path: Some("/roms/snes/Super Metroid.sfc".to_string()),
            emulator_id: Some("snes9x_conf".to_string()),
            is_installed: true,
            ..Default::default()
        }];

        let mut updated_list = Vec::new();
        let count = add_local_games_core(incoming_batch, &db, |g| updated_list.push(g.clone()))
            .expect("add_local_games_core");
        assert_eq!(count, 1);
        assert_eq!(updated_list.len(), 1);
        assert_eq!(updated_list[0].id, "playnite_rom_metroid");
        assert!(updated_list[0].is_installed);
        assert_eq!(updated_list[0].playtime_seconds, 36_000);
        assert_eq!(updated_list[0].cover_image.as_deref(), Some("/artwork/smetroid_box.png"));
        assert_eq!(updated_list[0].executable_path.as_deref(), Some("/roms/snes/Super Metroid.sfc"));
        assert_eq!(updated_list[0].emulator_id.as_deref(), Some("snes9x_conf"));

        let all_in_db = db.get_all_games().expect("get all games");
        assert_eq!(all_in_db.len(), 1);

        let _ = std::fs::remove_file(&temp_db_path);
    }

    #[test]
    fn test_install_uninstalled_game_does_not_alter_last_played() {
        let temp_db_path = std::env::temp_dir().join(format!(
            "openplay_test_install_last_played_{}.db",
            uuid::Uuid::new_v4()
        ));
        let db = Database::new_at_path(&temp_db_path).expect("create temp db");
        let db_arc = Arc::new(db);

        // Uninstalled game with a historical last_played date
        let uninstalled_game = Game {
            id: "steam_400".to_string(),
            title: "Portal".to_string(),
            source: "Steam".to_string(),
            source_id: Some("400".to_string()),
            is_installed: false,
            playtime_seconds: 7200,
            last_played: Some("2024-03-15 18:30".to_string()),
            ..Default::default()
        };
        db_arc.save_game_exact(&uninstalled_game).expect("seed uninstalled game");

        // Attempting to launch the uninstalled game must route to install without updating last_played
        let res = GameLauncher::launch_game_by_id(
            crate::launcher::LauncherEventSink::None,
            db_arc.clone(),
            "steam_400",
            None,
        );
        assert!(res.is_ok());

        // Verify last_played in database was completely untouched
        let all_in_db = db_arc.get_all_games().expect("get games");
        let portal = all_in_db.iter().find(|g| g.id == "steam_400").expect("portal found");
        assert_eq!(portal.last_played.as_deref(), Some("2024-03-15 18:30"));
        assert_eq!(portal.playtime_seconds, 7200);
        assert!(!portal.is_installed);

        let _ = std::fs::remove_file(&temp_db_path);
    }

    #[test]
    fn test_scan_installed_desktop_apps() {
        let apps = scanner::local::LocalScanner::scan_installed_desktop_apps();
        assert!(apps.is_ok());
        let list = apps.unwrap();
        let has_prism = list.iter().any(|g| {
            let t = g.title.to_lowercase();
            let e = g.executable_path.as_deref().unwrap_or("").to_lowercase();
            t.contains("prism") || e.contains("prism")
        });
        assert!(has_prism, "Prism Launcher desktop entry should be detected");
    }

    #[test]
    fn test_resolve_executable_command() {
        use crate::launcher::resolve_executable_command;
        let res = resolve_executable_command("prismlauncher");
        assert!(res.is_some(), "prismlauncher should resolve in PATH");
        let (buf, args) = res.unwrap();
        assert!(buf.is_file());
        assert!(args.is_empty());

        let res2 = resolve_executable_command("prismlauncher --dir ~/.local/share/PrismLauncher");
        assert!(res2.is_some());
        let (buf2, args2) = res2.unwrap();
        assert!(buf2.is_file());
        assert_eq!(args2.len(), 2);
    }

    #[test]
    fn test_other_device_detection_and_clear() {
        let temp_db_path = std::env::temp_dir().join(format!(
            "openplay_test_other_device_{}.db",
            uuid::Uuid::new_v4()
        ));
        let db = Database::new_at_path(&temp_db_path).expect("create temp db");
        let current_device_id = db.get_or_create_device_id().expect("device id");

        // 1. Uninstalled Steam game gains newer remote activity -> flagged as played_on_other_device
        let mut uninstalled_steam = Game {
            id: "steam_620".to_string(),
            title: "Portal 2".to_string(),
            source: "Steam".to_string(),
            source_id: Some("620".to_string()),
            is_installed: false,
            playtime_seconds: 3600,
            last_played: Some("2026-11-10T12:00:00Z".to_string()),
            ..Default::default()
        };
        let changed = apply_remote_play_update(
            &mut uninstalled_steam,
            Some("2026-11-19T20:15:00Z"),
            Some(5400),
            true,
            &current_device_id,
        );
        assert!(changed);
        assert!(uninstalled_steam.played_on_other_device);
        assert_eq!(uninstalled_steam.last_played_device_id.as_deref(), Some("external"));
        db.save_game_exact(&uninstalled_steam).expect("save uninstalled");

        // 2. Installed PC game advancing without OpenPlay launch -> NOT flagged
        let mut installed_steam = Game {
            id: "steam_400".to_string(),
            title: "Portal".to_string(),
            source: "Steam".to_string(),
            source_id: Some("400".to_string()),
            is_installed: true,
            playtime_seconds: 1200,
            last_played: Some("2026-11-10T12:00:00Z".to_string()),
            ..Default::default()
        };
        let changed_inst = apply_remote_play_update(
            &mut installed_steam,
            Some("2026-11-19T21:00:00Z"),
            Some(2400),
            false,
            &current_device_id,
        );
        assert!(changed_inst);
        assert!(!installed_steam.played_on_other_device);
        assert_eq!(installed_steam.last_played_device_id, None);

        // 3. Clearing via save_game_core persists current_device_id and clears flag
        let mut to_clear = db.get_game_by_id("steam_620").unwrap().unwrap();
        assert!(to_clear.played_on_other_device);
        to_clear.played_on_other_device = false;
        to_clear.last_played_device_id = None;
        let saved = save_game_core(to_clear, &db).expect("save_game_core");
        assert!(!saved.played_on_other_device);
        assert_eq!(saved.last_played_device_id.as_deref(), Some(current_device_id.as_str()));

        let reloaded = db.get_game_by_id("steam_620").unwrap().unwrap();
        assert!(!reloaded.played_on_other_device);

        // 4. Local launch/session via update_playtime clears peer/external flag
        apply_remote_play_update(
            &mut uninstalled_steam,
            Some("2026-11-20T09:00:00Z"),
            None,
            true,
            &current_device_id,
        );
        db.save_game_exact(&uninstalled_steam).unwrap();
        assert!(db.get_game_by_id("steam_620").unwrap().unwrap().played_on_other_device);

        db.update_playtime("steam_620", 60, "2026-11-20 10:00").unwrap();
        let after_local = db.get_game_by_id("steam_620").unwrap().unwrap();
        assert!(!after_local.played_on_other_device);
        assert_eq!(after_local.last_played_device_id.as_deref(), Some(current_device_id.as_str()));

        let _ = std::fs::remove_file(&temp_db_path);
    }

    #[test]
    fn test_paginated_lean_games_and_detail_preservation() {
        let temp_db_path = std::env::temp_dir().join(format!("openplay_test_page_{}.db", uuid::Uuid::new_v4()));
        let db = Database::new_at_path(&temp_db_path).expect("init temp db");

        for i in 0..5 {
            let game = Game {
                id: format!("steam_{}", 1000 + i),
                title: format!("Game {:02}", i),
                source: "Steam".to_string(),
                source_id: Some(format!("{}", 1000 + i)),
                is_installed: false,
                cover_image: Some("custom://missing_cover.png".to_string()),
                description: Some(format!("<p>Long HTML description for Game {}</p>", i)),
                screenshots: vec![format!("https://example.com/shot_{}.jpg", i)],
                notes: Some("Private note".to_string()),
                ..Default::default()
            };
            db.save_game_exact(&game).expect("seed game");
        }

        // Page 1 (lean): limit 2, offset 0
        let page1 = sync_and_get_games_page_core(&db, 2, 0, false).expect("page1");
        assert_eq!(page1.total, 5);
        assert_eq!(page1.games.len(), 2);
        assert!(page1.has_more);
        assert_eq!(page1.next_offset, 2);
        // Heavy fields omitted in lean projection
        assert!(page1.games[0].description.is_none());
        assert!(page1.games[0].screenshots.is_empty());
        assert!(page1.games[0].notes.is_none());

        // Hydrating via get_game_by_id must still have intact heavy fields even after artwork repair ran on page1
        let full = db.get_game_by_id("steam_1000").expect("get_game_by_id").expect("exists");
        assert_eq!(full.description.as_deref(), Some("<p>Long HTML description for Game 0</p>"));
        assert_eq!(full.screenshots.len(), 1);
        assert_eq!(full.notes.as_deref(), Some("Private note"));

        // Page 3 (final partial page)
        let page3 = sync_and_get_games_page_core(&db, 2, 4, false).expect("page3");
        assert_eq!(page3.games.len(), 1);
        assert!(!page3.has_more);
        assert_eq!(page3.next_offset, 5);

        let _ = std::fs::remove_file(&temp_db_path);
    }

    #[test]
    fn test_rom_scanner_never_hijacks_xbox_game_and_db_repairs_legacy_split() {
        let xbox_banjo = Game {
            id: "xbox_1480657237".to_string(),
            title: "Banjo-Tooie".to_string(),
            source: "Xbox".to_string(),
            source_id: Some("1480657237".to_string()),
            platforms: vec!["PC (Windows)".to_string()],
            is_installed: false,
            playtime_seconds: 1200,
            ..Default::default()
        };
        let ra_kazooie = Game {
            id: "ra_10210".to_string(),
            title: "Banjo-Kazooie".to_string(),
            source: "Emulation".to_string(),
            source_id: Some("10210".to_string()),
            platforms: vec!["Nintendo 64".to_string(), "Retro".to_string()],
            is_installed: false,
            ..Default::default()
        };

        let existing = vec![xbox_banjo.clone(), ra_kazooie.clone()];

        // 1. Incoming N64 ROM for Banjo-Tooie MUST NOT match the Xbox entry
        let incoming_tooie = Game {
            id: String::new(),
            title: "Banjo-Tooie".to_string(),
            source: "Emulation".to_string(),
            executable_path: Some("/roms/n64/Banjo-Tooie (USA).n64".to_string()),
            emulator_id: Some("console_n64_1".to_string()),
            platforms: vec!["Nintendo 64".to_string()],
            ..Default::default()
        };
        assert_eq!(find_matching_existing_game_idx(&existing, &incoming_tooie), None);

        // 2. Incoming N64 ROM for Banjo-Kazooie MUST STILL match existing N64 Emulation/RA entry
        let incoming_kazooie = Game {
            id: String::new(),
            title: "Banjo-Kazooie".to_string(),
            source: "Emulation".to_string(),
            executable_path: Some("/roms/n64/Banjo-Kazooie (USA).n64".to_string()),
            emulator_id: Some("console_n64_1".to_string()),
            platforms: vec!["Nintendo 64".to_string()],
            ..Default::default()
        };
        assert_eq!(find_matching_existing_game_idx(&existing, &incoming_kazooie), Some(1));

        // 3. Startup DB repair splits a legacy hijacked Xbox+N64 row cleanly into Xbox + Emulation
        let temp_db_path = std::env::temp_dir().join(format!("openplay_test_emu_repair_{}.db", uuid::Uuid::new_v4()));
        {
            let db = Database::new_at_path(&temp_db_path).expect("init temp db");
            let mut hijacked = xbox_banjo.clone();
            hijacked.executable_path = Some("/roms/n64/Banjo-Tooie (USA).n64".to_string());
            hijacked.emulator_id = Some("console_n64_1".to_string());
            hijacked.is_installed = true;
            hijacked.platforms = vec!["PC (Windows)".to_string(), "Nintendo 64".to_string()];
            db.save_game_exact(&hijacked).expect("seed hijacked row");
        }
        let db = Database::new_at_path(&temp_db_path).expect("reopen temp db to trigger repair");
        let xbox_row = db.get_game_by_id("xbox_1480657237").unwrap().unwrap();
        assert_eq!(xbox_row.source, "Xbox");
        assert!(!xbox_row.is_installed);
        assert!(xbox_row.emulator_id.is_none());
        assert!(xbox_row.executable_path.is_none());
        assert_eq!(xbox_row.playtime_seconds, 1200);
        assert_eq!(xbox_row.platforms, vec!["PC (Windows)".to_string()]);

        let emu_row = db.get_game_by_id("rom_emu_xbox_1480657237").unwrap().unwrap();
        assert_eq!(emu_row.source, "Emulation");
        assert!(emu_row.is_installed);
        assert_eq!(emu_row.emulator_id.as_deref(), Some("console_n64_1"));
        assert_eq!(emu_row.executable_path.as_deref(), Some("/roms/n64/Banjo-Tooie (USA).n64"));
        assert_eq!(emu_row.platforms, vec!["Nintendo 64".to_string()]);
        assert_eq!(emu_row.playtime_seconds, 0);

        let _ = std::fs::remove_file(&temp_db_path);
    }

    #[test]
    fn test_switch2_platform_distinct_from_switch1_and_nup_base_not_skipped() {
        // 1. Switch 1 and Switch 2 versions of the same title must remain distinct
        let sw1 = Game {
            id: "rom_sw1_zelda".to_string(),
            title: "The Legend of Zelda: Ocarina of Time".to_string(),
            source: "Emulation".to_string(),
            platforms: vec!["Nintendo Switch".to_string()],
            emulator_id: Some("console_switch_1".to_string()),
            is_installed: true,
            ..Default::default()
        };
        let incoming_sw2 = Game {
            id: String::new(),
            title: "The Legend of Zelda: Ocarina of Time".to_string(),
            source: "Emulation".to_string(),
            platforms: vec!["Nintendo Switch 2".to_string()],
            emulator_id: Some("console_switch2_1".to_string()),
            executable_path: Some("/roms/switch2/The Legend of Zelda - Ocarina of Time [0400486024DEC000][v131072].nup".to_string()),
            ..Default::default()
        };
        assert_eq!(find_matching_existing_game_idx(&[sw1], &incoming_sw2), None);
    }
}
