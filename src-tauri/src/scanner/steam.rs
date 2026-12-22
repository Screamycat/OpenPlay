use crate::models::{Game, GameLink};
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static ANDROID_STORAGE_ROOTS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
static ANDROID_CUSTOM_STEAM_DIRS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

pub struct SteamScanner;

impl SteamScanner {
    pub fn set_android_storage_roots(roots: Vec<String>) {
        let store = ANDROID_STORAGE_ROOTS.get_or_init(|| Mutex::new(Vec::new()));
        if let Ok(mut guard) = store.lock() {
            *guard = roots
                .into_iter()
                .map(|r| r.trim().trim_end_matches('/').to_string())
                .filter(|r| !r.is_empty())
                .collect();
        }
    }

    pub fn set_android_custom_steam_dirs(dirs: Vec<String>) {
        let store = ANDROID_CUSTOM_STEAM_DIRS.get_or_init(|| Mutex::new(Vec::new()));
        if let Ok(mut guard) = store.lock() {
            *guard = dirs
                .into_iter()
                .map(|r| r.trim().trim_end_matches('/').to_string())
                .filter(|r| !r.is_empty())
                .collect();
        }
    }

    fn normalize_android_steam_candidate(raw: &Path) -> Option<PathBuf> {
        if !raw.exists() || !raw.is_dir() {
            return None;
        }
        if raw.join("steamapps").is_dir() {
            return Some(raw.to_path_buf());
        }
        // User selected the `steamapps` folder directly — step up to its parent
        if raw
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.eq_ignore_ascii_case("steamapps"))
            .unwrap_or(false)
        {
            if let Some(parent) = raw.parent() {
                return Some(parent.to_path_buf());
            }
        }
        None
    }

    fn collect_android_storage_roots() -> Vec<String> {
        let mut roots: Vec<String> = Vec::new();
        if let Some(store) = ANDROID_STORAGE_ROOTS.get() {
            if let Ok(guard) = store.lock() {
                roots.extend(guard.iter().cloned());
            }
        }
        if !roots.iter().any(|r| r == "/storage/emulated/0") {
            roots.push("/storage/emulated/0".to_string());
        }
        // Best-effort /storage scan in case storage roots haven't been pushed yet
        if let Ok(entries) = fs::read_dir("/storage") {
            for entry in entries.flatten() {
                let p = entry.path();
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    let lower = name.to_lowercase();
                    if lower == "emulated" || lower == "self" || lower.contains("emulated") {
                        continue;
                    }
                    let s = p.to_string_lossy().to_string();
                    if !roots.contains(&s) {
                        roots.push(s);
                    }
                }
            }
        }
        roots
    }

    /// Discovers Steam library roots on Android across DroidDeck, BanaNative/GameNative,
    /// GameHub, and user-configured custom Steam directories on Internal Storage & SD Cards.
    pub fn find_android_steam_dirs() -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = Vec::new();
        let mut push_unique = |p: PathBuf| {
            if !found.contains(&p) {
                found.push(p);
            }
        };

        // 1. User-added custom Steam directories
        if let Some(store) = ANDROID_CUSTOM_STEAM_DIRS.get() {
            if let Ok(guard) = store.lock() {
                for raw in guard.iter() {
                    let p = PathBuf::from(raw);
                    if let Some(norm) = Self::normalize_android_steam_candidate(&p) {
                        push_unique(norm);
                    }
                }
            }
        }

        // 2. Collect Android storage roots (Internal Storage + SD Cards provided by StorageManager)
        let roots = Self::collect_android_storage_roots();

        const RELATIVE_CANDIDATES: &[&str] = &[
            "Android/data/com.droiddeck.launcher/files/steam",
            "Android/data/dev.bananative.android/files/steam",
            "Android/data/app.gamenative/files/steam",
            "Android/data/dev.gamenative.android/files/steam",
            "Android/data/com.xj.landscape.launcher/files/steam",
            "Steam",
            "Games/Steam",
        ];

        for root in roots {
            let root_path = Path::new(&root);
            for rel in RELATIVE_CANDIDATES {
                let cand = root_path.join(rel);
                if let Some(norm) = Self::normalize_android_steam_candidate(&cand) {
                    push_unique(norm);
                }
            }
        }

        found
    }

    pub fn count_installed_manifests_in_dir(steam_dir: &Path) -> usize {
        let steamapps = steam_dir.join("steamapps");
        let Ok(entries) = fs::read_dir(&steamapps) else {
            return 0;
        };
        let Ok(state_re) = Regex::new(r#""StateFlags"\s+"(\d+)""#) else {
            return 0;
        };
        let mut count = 0usize;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("appmanifest_") && name.ends_with(".acf") {
                if let Ok(content) = fs::read_to_string(entry.path()) {
                    let flags = state_re
                        .captures(&content)
                        .and_then(|c| c.get(1))
                        .and_then(|m| m.as_str().parse::<u32>().ok())
                        .unwrap_or(0);
                    if (flags & 4) != 0 && (flags & 2048) == 0 {
                        count += 1;
                    }
                }
            }
        }
        count
    }

    fn normalize_match_key(raw: &str) -> String {
        raw.to_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect()
    }

    /// Reads DroidDeck's exported `.droiddeck-sync.json` files (e.g. `<root>/Emulators/Steam/.droiddeck-sync.json`)
    /// to map non-Steam (GOG / Epic / Amazon / Custom `.exe`) game titles to their 64-bit Steam Shortcut GameID
    /// used by `droiddeck://game/<id>`.
    fn load_droiddeck_sync_links() -> std::collections::HashMap<String, (String, String, String)> {
        let mut out: std::collections::HashMap<String, (String, String, String)> =
            std::collections::HashMap::new();
        let mut sync_files: Vec<PathBuf> = Vec::new();

        for root in Self::collect_android_storage_roots() {
            let base = PathBuf::from(&root);
            for rel in [
                "Emulators/Steam/.droiddeck-sync.json",
                "ROMs/Steam/.droiddeck-sync.json",
                "Roms/Steam/.droiddeck-sync.json",
                "Games/Steam/.droiddeck-sync.json",
                "DroidDeck/.droiddeck-sync.json",
            ] {
                let p = base.join(rel);
                if p.is_file() && !sync_files.contains(&p) {
                    sync_files.push(p);
                }
            }
            for container in ["Emulators", "ROMs", "Roms"] {
                let cdir = base.join(container);
                if let Ok(entries) = fs::read_dir(&cdir) {
                    for e in entries.flatten() {
                        let p = e.path().join(".droiddeck-sync.json");
                        if p.is_file() && !sync_files.contains(&p) {
                            sync_files.push(p);
                        }
                    }
                }
            }
        }

        for file in sync_files {
            let Ok(raw) = fs::read_to_string(&file) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                continue;
            };
            let Some(games_obj) = val.get("games").and_then(|v| v.as_object()) else {
                continue;
            };
            for (filename, id_val) in games_obj {
                let id_str = id_val
                    .as_str()
                    .map(|s| s.trim().to_string())
                    .or_else(|| id_val.as_u64().map(|n| n.to_string()))
                    .unwrap_or_default();
                if id_str.is_empty() {
                    continue;
                }
                let (stem, ext) = match filename.rsplit_once('.') {
                    Some((s, e)) => (s.trim().to_string(), e.trim().to_lowercase()),
                    None => (filename.trim().to_string(), String::new()),
                };
                let key = Self::normalize_match_key(&stem);
                if !key.is_empty() {
                    out.insert(key, (stem, ext, id_str));
                }
            }
        }

        out
    }

    /// Scans non-Steam storefront games installed inside Android PC runners (e.g. DroidDeck's
    /// `<steam_dir>/Games/GOG/<Title>/.droiddeck-store.json` or `Games/Epic/...`), returning them
    /// tagged with their TRUE native library source (`GOG`, `Epic`, `Amazon`, etc.) rather than `Steam`.
    pub fn scan_android_runner_store_games() -> Vec<Game> {
        let mut results: Vec<Game> = Vec::new();
        let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        let sync_links = Self::load_droiddeck_sync_links();

        for steam_dir in Self::find_android_steam_dirs() {
            let games_root = steam_dir.join("Games");
            if !games_root.is_dir() {
                continue;
            }
            let Ok(top_entries) = fs::read_dir(&games_root) else {
                continue;
            };

            let mut candidate_dirs: Vec<(PathBuf, Option<String>)> = Vec::new();
            for top in top_entries.flatten() {
                let top_path = top.path();
                if !top_path.is_dir() {
                    continue;
                }
                let top_name = top.file_name().to_string_lossy().to_string();
                if top_path.join(".droiddeck-store.json").is_file() {
                    candidate_dirs.push((top_path, None));
                } else if let Ok(sub_entries) = fs::read_dir(&top_path) {
                    for sub in sub_entries.flatten() {
                        let sub_path = sub.path();
                        if sub_path.is_dir() {
                            candidate_dirs.push((sub_path, Some(top_name.clone())));
                        }
                    }
                }
            }

            for (game_dir, parent_store_hint) in candidate_dirs {
                let store_json_path = game_dir.join(".droiddeck-store.json");
                let mut raw_store = parent_store_hint.unwrap_or_default().to_lowercase();
                let mut store_id: Option<String> = None;
                let mut title: Option<String> = None;
                let mut exe_rel: Option<String> = None;
                let mut cover: Option<String> = None;
                let mut hero: Option<String> = None;
                let mut logo: Option<String> = None;

                if let Ok(raw) = fs::read_to_string(&store_json_path) {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                        if let Some(s) = val.get("store").and_then(|v| v.as_str()) {
                            raw_store = s.trim().to_lowercase();
                        }
                        if let Some(id) = val.get("id").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                            store_id = Some(id.trim().to_string());
                        } else if let Some(id_num) = val.get("id").and_then(|v| v.as_u64()) {
                            store_id = Some(id_num.to_string());
                        }
                        if let Some(t) = val.get("title").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                            title = Some(t.trim().to_string());
                        }
                        if let Some(e) = val.get("exe").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                            exe_rel = Some(e.trim().to_string());
                        }
                        if let Some(c) = val.get("cover").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                            cover = Some(c.trim().to_string());
                        }
                        if let Some(h) = val.get("hero").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                            hero = Some(h.trim().to_string());
                        }
                        if let Some(l) = val.get("logo").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                            logo = Some(l.trim().to_string());
                        }
                    }
                } else {
                    // Fallback: detect standard GOG `goggame-<id>.info` file if `.droiddeck-store.json` is absent
                    if let Ok(files) = fs::read_dir(&game_dir) {
                        for f in files.flatten() {
                            let fname = f.file_name().to_string_lossy().to_string();
                            if fname.starts_with("goggame-") && fname.ends_with(".info") {
                                if let Ok(raw) = fs::read_to_string(f.path()) {
                                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                                        raw_store = "gog".to_string();
                                        store_id = val
                                            .get("gameId")
                                            .and_then(|v| v.as_str())
                                            .map(|s| s.trim().to_string());
                                        title = val
                                            .get("name")
                                            .and_then(|v| v.as_str())
                                            .map(|s| s.trim().to_string());
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }

                let Some(sid) = store_id else {
                    continue;
                };

                let (source_name, id_prefix) = match raw_store.as_str() {
                    "gog" | "gog galaxy" => ("GOG", "gog"),
                    "epic" | "epicgames" | "epic games" | "egs" => ("Epic", "epic"),
                    "amazon" | "prime" | "amazon games" => ("Amazon", "amazon"),
                    "ea" | "ea app" | "origin" => ("EA App", "ea"),
                    "ubisoft" | "uplay" | "ubisoft connect" => ("Ubisoft Connect", "ubisoft"),
                    "battlenet" | "battle.net" => ("Battle.net", "battlenet"),
                    _ => ("Local", "local"),
                };

                let gid = format!("{}_{}", id_prefix, sid);
                if !seen_ids.insert(gid.clone()) {
                    continue;
                }

                let resolved_title = title.unwrap_or_else(|| {
                    game_dir
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| sid.clone())
                });

                // Local artwork fallbacks inside the DroidDeck game directory
                if cover.is_none() && game_dir.join("cover.jpg").is_file() {
                    cover = Some(game_dir.join("cover.jpg").to_string_lossy().to_string());
                }
                if hero.is_none() && game_dir.join("hero.jpg").is_file() {
                    hero = Some(game_dir.join("hero.jpg").to_string_lossy().to_string());
                }
                if logo.is_none() && game_dir.join("logo.png").is_file() {
                    logo = Some(game_dir.join("logo.png").to_string_lossy().to_string());
                }

                let exe_path = exe_rel.map(|e| game_dir.join(e).to_string_lossy().to_string());

                results.push(Game {
                    id: gid,
                    title: resolved_title.clone(),
                    sorting_title: Some(resolved_title),
                    source: source_name.to_string(),
                    source_id: Some(sid),
                    install_directory: Some(game_dir.to_string_lossy().to_string()),
                    executable_path: exe_path,
                    is_installed: true,
                    cover_image: cover,
                    background_image: hero,
                    logo_image: logo,
                    platforms: vec!["PC (Windows)".to_string()],
                    date_added: Some(chrono::Local::now().format("%Y-%m-%d").to_string()),
                    updated_at: Some(chrono::Utc::now().to_rfc3339()),
                    ..Default::default()
                });
            }
        }

        // Also auto-discover freely imported Windows `.exe` game folders placed under `<storage_root>/Games/`
        // (e.g. `/storage/<sd>/Games/Vampire.Crawlers/game/Vampire Crawlers.exe`) into the `Local` library
        // when an Android PC runner (DroidDeck, etc.) is present.
        #[cfg(target_os = "android")]
        if !Self::find_android_steam_dirs().is_empty() {
            const SKIP_FOLDERS: &[&str] = &[
                "roms", "rom", "bios", "saves", "save", "emulators", "emulator",
                "nds", "3ds", "gba", "gbc", "gb", "snes", "nes", "psx", "ps1",
                "ps2", "ps3", "psp", "psvita", "vita", "gc", "gamecube", "wii",
                "wiiu", "switch", "n64", "dreamcast", "saturn", "genesis",
                "megadrive", "pce", "mame", "fbneo", "arcade", "android",
                "apk", "apks", "retroarch", "ppsspp", "dolphin", "citra",
                "azahar", "melonds", "drastic", "yuzu", "eden", "cemu",
                "downloads", "temp", "tmp", "cache",
            ];
            const IGNORED_EXE_KEYWORDS: &[&str] = &[
                "unins", "setup", "update", "patch", "crash", "reporter",
                "redist", "vcredist", "dxsetup", "directx", "dotnet", "cef",
                "browser", "helper", "config", "tool", "server", "dedicated",
                "benchmark", "eac", "easyanticheat", "battleye", "support",
                "unitycrashhandler",
            ];

            fn collect_win_exes(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<(PathBuf, usize, u64)>) {
                if depth > max_depth {
                    return;
                }
                let Ok(entries) = fs::read_dir(dir) else {
                    return;
                };
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_file() {
                        let is_exe = p
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("exe"))
                            .unwrap_or(false);
                        if is_exe {
                            let stem = p
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                                .to_lowercase();
                            if !IGNORED_EXE_KEYWORDS.iter().any(|k| stem.contains(k)) {
                                let sz = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                                out.push((p, depth, sz));
                            }
                        }
                    } else if p.is_dir() && depth < max_depth {
                        let dname = p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("")
                            .to_lowercase();
                        if !dname.ends_with("_data")
                            && !matches!(
                                dname.as_str(),
                                "_redist" | "redist" | "support" | "mono" | "jre" | "crashpad"
                                    | "logs" | "save" | "saves" | "steam_settings" | "d3d12"
                            )
                        {
                            collect_win_exes(&p, depth + 1, max_depth, out);
                        }
                    }
                }
            }

            for root in Self::collect_android_storage_roots() {
                let games_dir = PathBuf::from(&root).join("Games");
                if !games_dir.is_dir() {
                    continue;
                }
                let Ok(entries) = fs::read_dir(&games_dir) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let folder = entry.path();
                    if !folder.is_dir() {
                        continue;
                    }
                    let folder_name = entry.file_name().to_string_lossy().to_string();
                    let folder_lower = folder_name.trim().to_lowercase();
                    if folder_lower.is_empty()
                        || folder_lower.starts_with('.')
                        || SKIP_FOLDERS.contains(&folder_lower.as_str())
                    {
                        continue;
                    }

                    let mut exes: Vec<(PathBuf, usize, u64)> = Vec::new();
                    collect_win_exes(&folder, 0, 2, &mut exes);
                    if exes.is_empty() {
                        continue;
                    }

                    let folder_norm: String = folder_lower
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric())
                        .collect();

                    exes.sort_by(|a, b| {
                        let stem_a: String = a
                            .0
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_lowercase()
                            .chars()
                            .filter(|c| c.is_ascii_alphanumeric())
                            .collect();
                        let stem_b: String = b
                            .0
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_lowercase()
                            .chars()
                            .filter(|c| c.is_ascii_alphanumeric())
                            .collect();

                        let match_a = !folder_norm.is_empty()
                            && (stem_a.contains(&folder_norm) || folder_norm.contains(&stem_a));
                        let match_b = !folder_norm.is_empty()
                            && (stem_b.contains(&folder_norm) || folder_norm.contains(&stem_b));

                        match_b
                            .cmp(&match_a)
                            .then_with(|| a.1.cmp(&b.1))
                            .then_with(|| b.2.cmp(&a.2))
                    });

                    let best_exe = &exes[0].0;
                    let title = crate::scanner::local::LocalScanner::clean_title_from_path(best_exe);
                    let slug: String = title
                        .to_lowercase()
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                        .collect::<String>()
                        .split('_')
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("_");
                    if slug.is_empty() {
                        continue;
                    }

                    let gid = format!("local_pc_{}", slug);
                    if !seen_ids.insert(gid.clone()) {
                        continue;
                    }

                    let size_on_disk = crate::scanner::local::LocalScanner::resolve_game_install_size(
                        Some(&folder),
                        Some(best_exe),
                    );

                    results.push(Game {
                        id: gid,
                        title: title.clone(),
                        sorting_title: Some(title),
                        source: "Local".to_string(),
                        source_id: None,
                        install_directory: Some(folder.to_string_lossy().to_string()),
                        executable_path: Some(best_exe.to_string_lossy().to_string()),
                        is_installed: true,
                        platforms: vec!["PC (Windows)".to_string()],
                        size_on_disk,
                        date_added: Some(chrono::Local::now().format("%Y-%m-%d").to_string()),
                        updated_at: Some(chrono::Utc::now().to_rfc3339()),
                        ..Default::default()
                    });
                }
            }
        }

        // Attach DroidDeck's 64-bit `droiddeck://game/<id>` launch URI from `.droiddeck-sync.json`
        // to every discovered GOG / Epic / Amazon / Local game, and also import any 64-bit non-Steam
        // entries present only in `.droiddeck-sync.json`.
        if !sync_links.is_empty() {
            let mut matched_sync_keys: std::collections::HashSet<String> =
                std::collections::HashSet::new();
            for g in &mut results {
                let key = Self::normalize_match_key(&g.title);
                if let Some((_, _, sync_id)) = sync_links.get(&key) {
                    g.launch_arguments = Some(format!("droiddeck://game/{}", sync_id));
                    matched_sync_keys.insert(key);
                }
            }

            for (key, (stem, ext, sync_id)) in &sync_links {
                if matched_sync_keys.contains(key) {
                    continue;
                }
                let parsed_id = sync_id.parse::<u64>().unwrap_or(0);
                // 32-bit `.steam` IDs are regular Steam apps already handled by `appmanifest_*.acf`.
                // 64-bit IDs (>= 2^32) or `.gog`/`.epic`/`.amazon` files are non-Steam/custom DroidDeck shortcuts.
                let is_non_steam_shortcut = parsed_id >= (1u64 << 32) || ext != "steam";
                if !is_non_steam_shortcut {
                    continue;
                }
                let (source_name, id_prefix) = match ext.as_str() {
                    "gog" => ("GOG", "gog"),
                    "epic" => ("Epic", "epic"),
                    "amazon" => ("Amazon", "amazon"),
                    _ => ("Local", "local_dd"),
                };
                let gid = format!("{}_{}", id_prefix, sync_id);
                if !seen_ids.insert(gid.clone()) {
                    continue;
                }
                results.push(Game {
                    id: gid,
                    title: stem.clone(),
                    sorting_title: Some(stem.clone()),
                    source: source_name.to_string(),
                    source_id: if source_name == "Local" {
                        None
                    } else {
                        Some(sync_id.clone())
                    },
                    launch_arguments: Some(format!("droiddeck://game/{}", sync_id)),
                    is_installed: true,
                    platforms: vec!["PC (Windows)".to_string()],
                    date_added: Some(chrono::Local::now().format("%Y-%m-%d").to_string()),
                    updated_at: Some(chrono::Utc::now().to_rfc3339()),
                    ..Default::default()
                });
            }
        }

        results
    }

    /// Detects Steam install path across Windows, Linux, and Android PC runners (DroidDeck, BanaNative, etc.)
    pub fn find_steam_install_dir() -> Option<PathBuf> {
        #[cfg(target_os = "android")]
        {
            if let Some(first) = Self::find_android_steam_dirs().into_iter().next() {
                return Some(first);
            }
        }

        #[cfg(target_os = "windows")]
        {
            let common_paths = [
                r"C:\Program Files (x86)\Steam",
                r"C:\Program Files\Steam",
                r"D:\Steam",
                r"E:\Steam",
                r"F:\Steam",
                r"T:\Steam",
            ];
            for p in &common_paths {
                let path = PathBuf::from(p);
                if path.exists() && path.join("steamapps").exists() {
                    return Some(path);
                }
            }
        }

        #[cfg(target_os = "linux")]
        {
            if let Some(home) = dirs::home_dir() {
                let candidates = [
                    home.join(".local/share/Steam"),
                    home.join(".steam/steam"),
                    home.join(".steam/root"),
                    home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
                ];
                for c in &candidates {
                    if c.exists() && c.join("steamapps").exists() {
                        return Some(c.clone());
                    }
                }
            }
        }

        None
    }

    /// Finds all library paths configured in libraryfolders.vdf
    pub fn get_library_folders(steam_dir: &Path) -> Vec<PathBuf> {
        let mut folders = Vec::new();
        folders.push(steam_dir.to_path_buf());

        let vdf_path = steam_dir.join("steamapps").join("libraryfolders.vdf");
        if let Ok(content) = fs::read_to_string(&vdf_path) {
            // Regex match `"path"\s+"([^"]+)"`
            if let Ok(re) = Regex::new(r#""path"\s+"([^"]+)""#) {
                for cap in re.captures_iter(&content) {
                    if let Some(p) = cap.get(1) {
                        let clean_path = p.as_str().replace(r"\\", r"\");
                        let path_buf = PathBuf::from(&clean_path);
                        if path_buf.exists() && !folders.contains(&path_buf) {
                            folders.push(path_buf);
                        }
                    }
                }
            }
        }

        #[cfg(target_os = "android")]
        {
            for dir in Self::find_android_steam_dirs() {
                if !folders.contains(&dir) {
                    folders.push(dir);
                }
            }
        }

        folders
    }

    /// Discovers the active local user SteamID64 from the Steam userdata directory
    pub fn find_local_steamid64() -> Option<String> {
        let steam_dir = Self::find_steam_install_dir()?;
        let userdata_dir = steam_dir.join("userdata");
        if userdata_dir.exists() {
            if let Ok(entries) = fs::read_dir(&userdata_dir) {
                let mut candidates: Vec<u64> = Vec::new();
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        if let Some(folder_name) = path.file_name().and_then(|n| n.to_str()) {
                            if let Ok(acc32) = folder_name.parse::<u64>() {
                                if acc32 > 0 {
                                    candidates.push(acc32);
                                }
                            }
                        }
                    }
                }
                if let Some(&first) = candidates.first() {
                    let sid64 = first + 76561197960265728;
                    return Some(sid64.to_string());
                }
            }
        }
        None
    }

    /// Reads user playtime (in seconds) from localconfig.vdf across all userdata profiles
    pub fn get_user_playtimes(steam_dir: &Path) -> std::collections::HashMap<String, u64> {
        let mut playtimes = std::collections::HashMap::new();
        let userdata_dir = steam_dir.join("userdata");
        if !userdata_dir.exists() {
            return playtimes;
        }

        let app_re = match Regex::new(r#"^"(\d+)"$"#) {
            Ok(r) => r,
            Err(_) => return playtimes,
        };
        let playtime_re = match Regex::new(r#"^"Playtime"\s+"(\d+)"$"#) {
            Ok(r) => r,
            Err(_) => return playtimes,
        };

        if let Ok(entries) = fs::read_dir(&userdata_dir) {
            for entry in entries.flatten() {
                let localconfig = entry.path().join("config").join("localconfig.vdf");
                if localconfig.exists() {
                    if let Ok(content) = fs::read_to_string(&localconfig) {
                        let mut current_appid: Option<String> = None;
                        let mut depth: usize = 0;

                        for line in content.lines() {
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }

                            if current_appid.is_none() {
                                if let Some(cap) = app_re.captures(trimmed) {
                                    if let Some(m) = cap.get(1) {
                                        current_appid = Some(m.as_str().to_string());
                                        depth = 0;
                                    }
                                }
                            } else {
                                if trimmed.contains('{') {
                                    depth += trimmed.matches('{').count();
                                }
                                if trimmed.contains('}') {
                                    let closes = trimmed.matches('}').count();
                                    if closes >= depth {
                                        depth = 0;
                                        current_appid = None;
                                        continue;
                                    } else {
                                        depth -= closes;
                                    }
                                }
                                if let Some(ref appid) = current_appid {
                                    if let Some(pt_cap) = playtime_re.captures(trimmed) {
                                        if let Some(pt_m) = pt_cap.get(1) {
                                            if let Ok(minutes) = pt_m.as_str().parse::<u64>() {
                                                playtimes.insert(appid.clone(), minutes * 60);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        playtimes
    }

    /// Reads user playtime (in seconds) and last_played timestamp from localconfig.vdf
    pub fn get_user_play_history(steam_dir: &Path) -> std::collections::HashMap<String, (u64, Option<String>)> {
        let mut history = std::collections::HashMap::new();
        let userdata_dir = steam_dir.join("userdata");
        if !userdata_dir.exists() {
            return history;
        }

        let app_re = match Regex::new(r#"^"(\d+)"$"#) {
            Ok(r) => r,
            Err(_) => return history,
        };
        let playtime_re = match Regex::new(r#"^"Playtime"\s+"(\d+)"$"#) {
            Ok(r) => r,
            Err(_) => return history,
        };
        let last_played_re = match Regex::new(r#"^"LastPlayed"\s+"(\d+)"$"#) {
            Ok(r) => r,
            Err(_) => return history,
        };

        if let Ok(entries) = fs::read_dir(&userdata_dir) {
            for entry in entries.flatten() {
                let localconfig = entry.path().join("config").join("localconfig.vdf");
                if localconfig.exists() {
                    if let Ok(content) = fs::read_to_string(&localconfig) {
                        let mut current_appid: Option<String> = None;
                        let mut depth: usize = 0;

                        for line in content.lines() {
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }

                            if current_appid.is_none() {
                                if let Some(cap) = app_re.captures(trimmed) {
                                    if let Some(m) = cap.get(1) {
                                        current_appid = Some(m.as_str().to_string());
                                        depth = 0;
                                    }
                                }
                            } else {
                                if trimmed.contains('{') {
                                    depth += trimmed.matches('{').count();
                                }
                                if trimmed.contains('}') {
                                    let closes = trimmed.matches('}').count();
                                    if closes >= depth {
                                        depth = 0;
                                        current_appid = None;
                                        continue;
                                    } else {
                                        depth -= closes;
                                    }
                                }
                                if let Some(ref appid) = current_appid {
                                    if let Some(pt_cap) = playtime_re.captures(trimmed) {
                                        if let Some(pt_m) = pt_cap.get(1) {
                                            if let Ok(minutes) = pt_m.as_str().parse::<u64>() {
                                                let entry = history.entry(appid.clone()).or_insert((0u64, None));
                                                entry.0 = minutes * 60;
                                            }
                                        }
                                    } else if let Some(lp_cap) = last_played_re.captures(trimmed) {
                                        if let Some(lp_m) = lp_cap.get(1) {
                                            if let Ok(ts) = lp_m.as_str().parse::<i64>() {
                                                if ts > 0 {
                                                    if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
                                                        let entry = history.entry(appid.clone()).or_insert((0u64, None));
                                                        entry.1 = Some(dt.to_rfc3339());
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Discard phantom LastPlayed timestamps when Playtime is 0 (Steam updates LastPlayed
        // when installing/downloading a game even if it was never launched).
        for entry in history.values_mut() {
            if entry.0 == 0 {
                entry.1 = None;
            }
        }

        history
    }

    /// Fetches public Steam user profile information (avatar, username, steamid64) from Steam XML feed
    pub async fn fetch_steam_profile(id_or_vanity: &str) -> Result<(String, String, String), String> {
        let is_numeric = id_or_vanity.chars().all(|c| c.is_ascii_digit()) && id_or_vanity.len() >= 16;
        let url = if is_numeric {
            format!("https://steamcommunity.com/profiles/{}/?xml=1", id_or_vanity)
        } else {
            format!("https://steamcommunity.com/id/{}/?xml=1", id_or_vanity)
        };

        let client = crate::http::client();

        let text = client
            .get(&url)
            .header("User-Agent", "OpenPlay/0.1.0")
            .send()
            .await
            .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())?;

        let id64_re = Regex::new(r#"<steamID64>(\d+)</steamID64>"#).map_err(|e| e.to_string())?;
        let name_re = Regex::new(r#"<steamID><!\[CDATA\[(.*?)\]\]></steamID>"#).map_err(|e| e.to_string())?;
        let avatar_re = Regex::new(r#"<avatarFull><!\[CDATA\[(.*?)\]\]></avatarFull>"#).map_err(|e| e.to_string())?;

        let steamid64 = id64_re
            .captures(&text)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
            .unwrap_or_else(|| id_or_vanity.to_string());

        let username = name_re
            .captures(&text)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
            .unwrap_or_else(|| "Steam User".to_string());

        let avatar_url = avatar_re
            .captures(&text)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
            .unwrap_or_default();

        Ok((steamid64, username, avatar_url))
    }

    /// Fetches all owned games from Steam user account (including uninstalled games)
    pub async fn fetch_owned_games(steamid64: &str) -> Result<Vec<Game>, String> {
        let url = format!(
            "https://steamcommunity.com/profiles/{}/games/?tab=all&xml=1",
            steamid64
        );

        let client = crate::http::client();

        let text = client
            .get(&url)
            .header("User-Agent", "OpenPlay/0.1.0")
            .send()
            .await
            .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())?;

        let game_block_re = Regex::new(r#"<game>([\s\S]*?)</game>"#).map_err(|e| e.to_string())?;
        let appid_re = Regex::new(r#"<appID>(\d+)</appID>"#).map_err(|e| e.to_string())?;
        let name_re = Regex::new(r#"<name><!\[CDATA\[(.*?)\]\]></name>"#).map_err(|e| e.to_string())?;
        let hours_re = Regex::new(r#"<hoursOnRecord>([\d.,]+)</hoursOnRecord>"#).map_err(|e| e.to_string())?;

        let mut games = Vec::new();

        for cap in game_block_re.captures_iter(&text) {
            if let Some(block) = cap.get(1) {
                let block_str = block.as_str();
                let appid = appid_re
                    .captures(block_str)
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().to_string());
                let name = name_re
                    .captures(block_str)
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().to_string());

                let hours = hours_re
                    .captures(block_str)
                    .and_then(|c| c.get(1))
                    .and_then(|m| m.as_str().replace(',', "").parse::<f64>().ok())
                    .unwrap_or(0.0);

                if let (Some(appid), Some(name)) = (appid, name) {
                    let cover = format!(
                        "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900.jpg",
                        appid
                    );
                    let hero = format!(
                        "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{}/library_hero.jpg",
                        appid
                    );
                    let logo = format!(
                        "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{}/logo.png",
                        appid
                    );

                    let links = vec![
                        GameLink {
                            title: "Store Page".to_string(),
                            url: format!("https://store.steampowered.com/app/{}", appid),
                        },
                        GameLink {
                            title: "Community Hub".to_string(),
                            url: format!("https://steamcommunity.com/app/{}", appid),
                        },
                    ];

                    let game = Game {
                        id: format!("steam_{}", appid),
                        title: name.clone(),
                        sorting_title: Some(name),
                        source: "Steam".to_string(),
                        source_id: Some(appid),
                        install_directory: None,
                        executable_path: None,
                        launch_arguments: None,
                        is_installed: false,
                        is_favorite: false,
                        cover_image: Some(cover),
                        background_image: Some(hero),
                        logo_image: Some(logo),
                        icon_image: None,
                        developer: None,
                        publisher: None,
                        release_date: None,
                        genres: Vec::new(),
                        features: Vec::new(),
                        platforms: vec!["Windows".to_string(), "Linux".to_string()],
                        community_score: None,
                        user_rating: None,
                        playtime_seconds: (hours * 3600.0) as u64,
                        last_played: None,
                        date_added: Some(chrono::Local::now().format("%Y-%m-%d").to_string()),
                        completion_status: Some("Not Played".to_string()),
                        description: None,
                        notes: None,
                        links,
                        screenshots: Vec::new(),
                        trailers: Vec::new(),
                        age_rating: None,
                        critic_score: None,
                        series: None,
                        hltb_main: None,
                        hltb_extra: None,
                        hltb_completionist: None,
                        size_on_disk: None,
                        tags: Vec::new(),
                        categories: Vec::new(),
                        region: None,
                        play_count: Some(0),
                        is_hidden: false,
                        play_actions: Vec::new(),
                        ..Default::default()
                    };

                    games.push(game);
                }
            }
        }

        Ok(games)
    }

    pub fn is_blacklisted_app(appid: &str, name: &str) -> bool {
        let lower = name.to_lowercase();
        if lower.contains("dedicated server")
            || lower.contains("server")
            || lower.contains("redistributable")
            || lower.contains("steam linux runtime")
            || lower.contains("proton")
            || lower.contains("soundtrack")
            || lower.contains("benchmark")
            || lower.contains("playtest")
        {
            return true;
        }

        // Known non-game utility/software appids
        matches!(
            appid,
            "250820" // SteamVR
            | "365670" // Blender
            | "400040" // ShareX
            | "431960" // Wallpaper Engine
            | "228980" // Steamworks Common Redistributables
            | "3041230" // Windrose playtest
            | "1962700" // Subnautica 2 playtest
        )
    }

    /// Fetches game title directly from Steam Storefront API, ensuring it is a game
    pub async fn fetch_app_name(client: &reqwest::Client, appid: &str) -> Option<String> {
        let url = format!(
            "https://store.steampowered.com/api/appdetails?appids={}&filters=basic&l=english",
            appid
        );
        let resp = client
            .get(&url)
            .header("User-Agent", "OpenPlay/0.1.0")
            .send()
            .await
            .ok()?;

        let json: serde_json::Value = resp.json().await.ok()?;
        let app_obj = json.get(appid)?;
        if !app_obj.get("success").and_then(|v| v.as_bool()).unwrap_or(false) {
            return None;
        }
        let data = app_obj.get("data")?;
        if let Some(app_type) = data.get("type").and_then(|v| v.as_str()) {
            if app_type != "game" {
                return None;
            }
        }
        data.get("name").and_then(|v| v.as_str()).map(|s| s.to_string())
    }

    /// Reads all owned App IDs from Steam's local `appcache/packageinfo.vdf` (skipping `pkg_id == 0`
    /// which holds global free base tools/dedicated servers). This captures newly purchased games
    /// immediately — even with 0 playtime and even on private Steam profiles.
    pub fn get_owned_appids_from_packageinfo(steam_dir: &Path) -> std::collections::HashSet<String> {
        let mut owned = std::collections::HashSet::new();
        let pkg_path = steam_dir.join("appcache").join("packageinfo.vdf");
        let Ok(data) = fs::read(&pkg_path) else {
            return owned;
        };
        if data.len() < 8 {
            return owned;
        }

        let magic = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        // Steam binary packageinfo.vdf magic:
        // 0x06565527 (v27): 20-byte sha1 + 4-byte change_number
        // 0x06565528 (v28): 20-byte sha1 + 4-byte change_number + 8-byte pics_token
        let header_skip = match magic {
            0x0656_5527 => 24usize,
            0x0656_5528 => 32usize,
            _ => return owned,
        };

        fn read_cstr(buf: &[u8], pos: &mut usize) -> Option<String> {
            let start = *pos;
            let rel_end = buf[start..].iter().position(|&b| b == 0)?;
            *pos = start + rel_end + 1;
            Some(String::from_utf8_lossy(&buf[start..start + rel_end]).into_owned())
        }

        fn skip_or_collect_kv(
            buf: &[u8],
            pos: &mut usize,
            in_appids: bool,
            collect: bool,
            out: &mut std::collections::HashSet<String>,
        ) -> bool {
            while *pos < buf.len() {
                let tag = buf[*pos];
                *pos += 1;
                if tag == 8 {
                    return true;
                }
                let Some(key) = read_cstr(buf, pos) else {
                    return false;
                };
                match tag {
                    0 => {
                        let child_is_appids = key.eq_ignore_ascii_case("appids");
                        if !skip_or_collect_kv(buf, pos, child_is_appids, collect, out) {
                            return false;
                        }
                    }
                    1 => {
                        if read_cstr(buf, pos).is_none() {
                            return false;
                        }
                    }
                    2 | 3 | 4 | 6 => {
                        if *pos + 4 > buf.len() {
                            return false;
                        }
                        if tag == 2 && in_appids && collect {
                            let appid = u32::from_le_bytes([
                                buf[*pos],
                                buf[*pos + 1],
                                buf[*pos + 2],
                                buf[*pos + 3],
                            ]);
                            if appid > 0 {
                                out.insert(appid.to_string());
                            }
                        }
                        *pos += 4;
                    }
                    7 => {
                        if *pos + 8 > buf.len() {
                            return false;
                        }
                        *pos += 8;
                    }
                    5 => {
                        // UTF-16 null-terminated string
                        while *pos + 1 < buf.len() {
                            let lo = buf[*pos];
                            let hi = buf[*pos + 1];
                            *pos += 2;
                            if lo == 0 && hi == 0 {
                                break;
                            }
                        }
                    }
                    _ => return false,
                }
            }
            false
        }

        let mut pos = 8usize;
        while pos + 4 <= data.len() {
            let pkg_id = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
            pos += 4;
            if pkg_id == 0xFFFF_FFFF {
                break;
            }
            if pos + header_skip > data.len() {
                break;
            }
            pos += header_skip;
            let collect = pkg_id != 0;
            if !skip_or_collect_kv(&data, &mut pos, false, collect, &mut owned) {
                break;
            }
        }

        owned
    }

    /// Batch-resolves Steam App IDs to game names via `IStoreBrowseService/GetItems/v1` (up to 80 per call,
    /// no API key needed), filtering strictly to actual games (`type == 0`) so DLCs/demos/tools are excluded.
    pub async fn fetch_store_game_names_batch(
        client: &reqwest::Client,
        appids: &[String],
    ) -> std::collections::HashMap<String, String> {
        let mut resolved = std::collections::HashMap::new();
        for chunk in appids.chunks(80) {
            let ids_json: Vec<serde_json::Value> = chunk
                .iter()
                .filter_map(|s| s.parse::<u64>().ok())
                .map(|id| serde_json::json!({ "appid": id }))
                .collect();
            if ids_json.is_empty() {
                continue;
            }
            let input = serde_json::json!({
                "ids": ids_json,
                "context": {
                    "language": "english",
                    "country_code": "US"
                }
            });
            let Ok(resp) = client
                .get("https://api.steampowered.com/IStoreBrowseService/GetItems/v1/")
                .query(&[("input_json", input.to_string())])
                .header("User-Agent", "OpenPlay/1.2.0")
                .send()
                .await
            else {
                continue;
            };
            if !resp.status().is_success() {
                continue;
            }
            let Ok(json) = resp.json::<serde_json::Value>().await else {
                continue;
            };
            if let Some(items) = json
                .get("response")
                .and_then(|r| r.get("store_items"))
                .and_then(|v| v.as_array())
            {
                for item in items {
                    // Store item type 0 = Game (excludes 1=Demo, 2=Mod, 4=DLC, 6=Software, 9=Soundtrack, etc.)
                    let item_type = item.get("type").and_then(|v| v.as_i64()).unwrap_or(-1);
                    if item_type != 0 {
                        continue;
                    }
                    let Some(aid) = item.get("appid").and_then(|v| v.as_u64()) else {
                        continue;
                    };
                    let Some(name) = item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    resolved.insert(aid.to_string(), name.to_string());
                }
            }
        }
        resolved
    }

    /// Scans uninstalled owned Steam games from `appcache/packageinfo.vdf` AND `localconfig.vdf` history.
    pub async fn scan_uninstalled_from_localconfig(
        steam_dir: &Path,
        installed_appids: &std::collections::HashSet<String>,
    ) -> Vec<Game> {
        let play_history = Self::get_user_play_history(steam_dir);
        let owned_from_pkg = Self::get_owned_appids_from_packageinfo(steam_dir);

        let mut candidate_set: std::collections::HashSet<String> = owned_from_pkg;
        for aid in play_history.keys() {
            candidate_set.insert(aid.clone());
        }

        let mut candidate_ids: Vec<String> = candidate_set
            .into_iter()
            .filter(|aid| !installed_appids.contains(aid) && !Self::is_blacklisted_app(aid, ""))
            .collect();
        // Sort newest / highest App IDs first so newly purchased games are prioritized
        candidate_ids.sort_by(|a, b| {
            let na = a.parse::<u64>().unwrap_or(0);
            let nb = b.parse::<u64>().unwrap_or(0);
            nb.cmp(&na)
        });

        let client = crate::http::client();
        let mut names_map = Self::fetch_store_game_names_batch(&client, &candidate_ids).await;

        // Fallback to single appdetails only for played games not returned by the batch store API (e.g. delisted)
        let missed_played: Vec<String> = candidate_ids
            .iter()
            .filter(|aid| {
                !names_map.contains_key(*aid)
                    && play_history.get(*aid).map(|(pt, _)| *pt > 0).unwrap_or(false)
            })
            .take(20)
            .cloned()
            .collect();

        for chunk in missed_played.chunks(8) {
            let mut join_set = tokio::task::JoinSet::new();
            for appid in chunk {
                let client = client.clone();
                let aid = appid.clone();
                join_set.spawn(async move {
                    let maybe_name = Self::fetch_app_name(&client, &aid).await;
                    (aid, maybe_name)
                });
            }
            while let Some(res) = join_set.join_next().await {
                if let Ok((aid, Some(name))) = res {
                    names_map.insert(aid, name);
                }
            }
        }

        let mut uninstalled = Vec::new();
        for appid in candidate_ids {
            let Some(name) = names_map.remove(&appid) else {
                continue;
            };
            if Self::is_blacklisted_app(&appid, &name) {
                continue;
            }

            let (playtime_sec, last_played_opt) = play_history
                .get(&appid)
                .cloned()
                .unwrap_or((0, None));

            let (cover, hero, logo, icon) = Self::find_artwork(steam_dir, &appid);
            let links = vec![
                GameLink {
                    title: "Store Page".to_string(),
                    url: format!("https://store.steampowered.com/app/{}", appid),
                },
                GameLink {
                    title: "Community Hub".to_string(),
                    url: format!("https://steamcommunity.com/app/{}", appid),
                },
            ];

            let game = Game {
                id: format!("steam_{}", appid),
                title: name.clone(),
                sorting_title: Some(name),
                source: "Steam".to_string(),
                source_id: Some(appid),
                install_directory: None,
                executable_path: None,
                launch_arguments: None,
                is_installed: false,
                is_favorite: false,
                cover_image: cover,
                background_image: hero,
                logo_image: logo,
                icon_image: icon,
                developer: None,
                publisher: None,
                release_date: None,
                genres: Vec::new(),
                features: Vec::new(),
                platforms: vec!["Windows".to_string(), "Linux".to_string()],
                community_score: None,
                user_rating: None,
                playtime_seconds: playtime_sec,
                last_played: last_played_opt,
                date_added: Some(chrono::Local::now().format("%Y-%m-%d").to_string()),
                completion_status: Some("Not Played".to_string()),
                description: None,
                notes: None,
                links,
                screenshots: Vec::new(),
                trailers: Vec::new(),
                age_rating: None,
                critic_score: None,
                series: None,
                hltb_main: None,
                hltb_extra: None,
                hltb_completionist: None,
                size_on_disk: None,
                tags: Vec::new(),
                categories: Vec::new(),
                region: None,
                play_count: Some(0),
                is_hidden: false,
                play_actions: Vec::new(),
                ..Default::default()
            };

            uninstalled.push(game);
        }

        uninstalled
    }

    /// Returns the set of Steam App IDs that are installed (`StateFlags & 4 != 0`, not uninstalling)
    /// and currently have an update queued (`StateFlags & 2 != 0`).
    pub fn get_apps_needing_update() -> std::collections::HashSet<String> {
        let mut result = std::collections::HashSet::new();
        let Some(steam_dir) = Self::find_steam_install_dir() else {
            return result;
        };
        let Ok(appid_re) = Regex::new(r#""appid"\s+"(\d+)""#) else {
            return result;
        };
        let Ok(state_re) = Regex::new(r#""StateFlags"\s+"(\d+)""#) else {
            return result;
        };

        for lib in Self::get_library_folders(&steam_dir) {
            let steamapps = lib.join("steamapps");
            if let Ok(entries) = fs::read_dir(&steamapps) {
                for entry in entries.flatten() {
                    let file_name = entry.file_name().to_string_lossy().to_string();
                    if file_name.starts_with("appmanifest_") && file_name.ends_with(".acf") {
                        if let Ok(content) = fs::read_to_string(entry.path()) {
                            let flags = state_re
                                .captures(&content)
                                .and_then(|c| c.get(1))
                                .and_then(|m| m.as_str().parse::<u32>().ok())
                                .unwrap_or(0);
                            if (flags & 4) != 0 && (flags & 2048) == 0 && (flags & 2) != 0 {
                                if let Some(aid) = appid_re
                                    .captures(&content)
                                    .and_then(|c| c.get(1))
                                    .map(|m| m.as_str().to_string())
                                {
                                    result.insert(aid);
                                }
                            }
                        }
                    }
                }
            }
        }
        result
    }

    /// Checks if a specific Steam App ID is installed (`StateFlags & 4 != 0` and not uninstalling)
    /// across all Steam library folders.
    /// Returns `Some((install_directory, size_on_disk, needs_update))`.
    pub fn check_app_installed(appid: &str) -> Option<(Option<String>, Option<u64>, bool)> {
        let aid = appid.trim();
        if aid.is_empty() || !aid.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let steam_dir = Self::find_steam_install_dir()?;
        let library_folders = Self::get_library_folders(&steam_dir);
        let manifest_name = format!("appmanifest_{}.acf", aid);

        let state_re = Regex::new(r#""StateFlags"\s+"(\d+)""#).ok()?;
        let installdir_re = Regex::new(r#""installdir"\s+"([^"]+)""#).ok()?;
        let size_re = Regex::new(r#""SizeOnDisk"\s+"(\d+)""#).ok()?;

        for lib in library_folders {
            let steamapps = lib.join("steamapps");
            let manifest_path = steamapps.join(&manifest_name);
            if !manifest_path.is_file() {
                continue;
            }
            let Ok(content) = fs::read_to_string(&manifest_path) else {
                continue;
            };
            let state_flags = state_re
                .captures(&content)
                .and_then(|c| c.get(1))
                .and_then(|m| m.as_str().parse::<u32>().ok())
                .unwrap_or(0);
            // Bit 4 (0x004) = StateFullyInstalled, Bit 2048 (0x800) = StateUninstalling, Bit 2 (0x002) = StateUpdateRequired
            if (state_flags & 4) == 0 || (state_flags & 2048) != 0 {
                continue;
            }
            let needs_update = (state_flags & 2) != 0;
            let install_path = installdir_re
                .captures(&content)
                .and_then(|c| c.get(1))
                .map(|m| steamapps.join("common").join(m.as_str()).to_string_lossy().to_string());
            let size_on_disk = size_re
                .captures(&content)
                .and_then(|c| c.get(1))
                .and_then(|m| m.as_str().parse::<u64>().ok())
                .filter(|&s| s > 0);
            return Some((install_path, size_on_disk, needs_update));
        }
        None
    }

    /// Scans all libraries and returns discovered games
    pub fn scan_installed_games() -> Result<Vec<Game>, String> {
        let steam_dir = Self::find_steam_install_dir()
            .ok_or_else(|| "Steam installation directory not found".to_string())?;

        let library_folders = Self::get_library_folders(&steam_dir);
        let playtimes = Self::get_user_playtimes(&steam_dir);
        let mut games = Vec::new();

        let appid_re = Regex::new(r#""appid"\s+"(\d+)""#).map_err(|e| e.to_string())?;
        let name_re = Regex::new(r#""name"\s+"([^"]+)""#).map_err(|e| e.to_string())?;
        let installdir_re = Regex::new(r#""installdir"\s+"([^"]+)""#).map_err(|e| e.to_string())?;
        let last_played_re = Regex::new(r#""LastPlayed"\s+"(\d+)""#).map_err(|e| e.to_string())?;
        let size_re = Regex::new(r#""SizeOnDisk"\s+"(\d+)""#).map_err(|e| e.to_string())?;
        let state_re = Regex::new(r#""StateFlags"\s+"(\d+)""#).map_err(|e| e.to_string())?;

        for lib in library_folders {
            let steamapps = lib.join("steamapps");
            if !steamapps.exists() {
                continue;
            }

            if let Ok(entries) = fs::read_dir(&steamapps) {
                for entry in entries.flatten() {
                    let file_name = entry.file_name().to_string_lossy().to_string();
                    if file_name.starts_with("appmanifest_") && file_name.ends_with(".acf") {
                        if let Ok(content) = fs::read_to_string(entry.path()) {
                            // Bit 4 = StateFullyInstalled, Bit 2048 = StateUninstalling, Bit 2 = StateUpdateRequired.
                            // Installed games needing an update have flags like 6 (4 | 2) and must remain installed!
                            let mut needs_update = false;
                            if let Some(flags) = state_re
                                .captures(&content)
                                .and_then(|c| c.get(1))
                                .and_then(|m| m.as_str().parse::<u32>().ok())
                            {
                                if (flags & 4) == 0 || (flags & 2048) != 0 {
                                    continue;
                                }
                                needs_update = (flags & 2) != 0;
                            }
                            let appid = appid_re
                                .captures(&content)
                                .and_then(|c| c.get(1))
                                .map(|m| m.as_str().to_string());
                            let name = name_re
                                .captures(&content)
                                .and_then(|c| c.get(1))
                                .map(|m| m.as_str().to_string());
                            let installdir = installdir_re
                                .captures(&content)
                                .and_then(|c| c.get(1))
                                .map(|m| m.as_str().to_string());
                            let last_played_raw = last_played_re
                                .captures(&content)
                                .and_then(|c| c.get(1))
                                .and_then(|m| m.as_str().parse::<i64>().ok());
                            let size_on_disk = size_re
                                .captures(&content)
                                .and_then(|c| c.get(1))
                                .and_then(|m| m.as_str().parse::<u64>().ok());

                            if let (Some(appid), Some(name)) = (appid, name) {
                                if Self::is_blacklisted_app(&appid, &name) {
                                    continue;
                                }

                                let install_path = installdir.as_ref().map(|dir| {
                                    steamapps.join("common").join(dir).to_string_lossy().to_string()
                                });

                                let (cover, hero, logo, icon) = Self::find_artwork(&steam_dir, &appid);

                                let links = vec![
                                    GameLink {
                                        title: "Community Hub".to_string(),
                                        url: format!("https://steamcommunity.com/app/{}", appid),
                                    },
                                    GameLink {
                                        title: "Discussions".to_string(),
                                        url: format!("https://steamcommunity.com/app/{}/discussions/", appid),
                                    },
                                    GameLink {
                                        title: "Guides".to_string(),
                                        url: format!("https://steamcommunity.com/app/{}/guides/", appid),
                                    },
                                    GameLink {
                                        title: "News".to_string(),
                                        url: format!("https://store.steampowered.com/news/app/{}", appid),
                                    },
                                    GameLink {
                                        title: "Store Page".to_string(),
                                        url: format!("https://store.steampowered.com/app/{}", appid),
                                    },
                                    GameLink {
                                        title: "PCGamingWiki".to_string(),
                                        url: format!("https://www.pcgamingwiki.com/api/appid.php?appid={}", appid),
                                    },
                                ];

                                let initial_playtime = playtimes.get(&appid).copied().unwrap_or(0);

                                let last_played_str = if initial_playtime > 0 {
                                    last_played_raw.and_then(|ts| {
                                        if ts > 0 {
                                            chrono::DateTime::from_timestamp(ts, 0)
                                                .map(|dt| dt.to_rfc3339())
                                        } else {
                                            None
                                        }
                                    })
                                } else {
                                    None
                                };

                                let game = Game {
                                    id: format!("steam_{}", appid),
                                    title: name.clone(),
                                    sorting_title: Some(name),
                                    source: "Steam".to_string(),
                                    source_id: Some(appid.clone()),
                                    install_directory: install_path,
                                    executable_path: None,
                                    launch_arguments: None,
                                    is_installed: true,
                                    needs_update,
                                    is_favorite: false,
                                    cover_image: cover,
                                    background_image: hero,
                                    logo_image: logo,
                                    icon_image: icon,
                                    developer: None,
                                    publisher: None,
                                    release_date: None,
                                    genres: Vec::new(),
                                    features: Vec::new(),
                                    platforms: vec!["Windows".to_string(), "Linux".to_string()],
                                    community_score: None,
                                    user_rating: None,
                                    playtime_seconds: initial_playtime,
                                    last_played: last_played_str,
                                    date_added: Some(chrono::Local::now().format("%Y-%m-%d").to_string()),
                                    completion_status: Some("Not Played".to_string()),
                                    description: None,
                                    notes: None,
                                    links,
                                    screenshots: Vec::new(),
                                    trailers: Vec::new(),
                                    age_rating: None,
                                    critic_score: None,
                                    series: None,
                                    hltb_main: None,
                                    hltb_extra: None,
                                    hltb_completionist: None,
                                    size_on_disk,
                                    tags: Vec::new(),
                                    categories: Vec::new(),
                                    region: None,
                                    play_count: Some(0),
                                    is_hidden: false,
                                    play_actions: Vec::new(),
                                    ..Default::default()
                                };

                                games.push(game);
                            }
                        }
                    }
                }
            }
        }

        Ok(games)
    }

    /// Finds artwork locally in appcache/librarycache or falls back to official Steam CDN
    /// Finds artwork using official Steam Akamai CDN URLs and checks for client icon locally
    fn find_artwork(steam_dir: &Path, appid: &str) -> (Option<String>, Option<String>, Option<String>, Option<String>) {
        let librarycache = steam_dir.join("appcache").join("librarycache");
        let app_dir = librarycache.join(appid);
        let mut icon = None;

        if app_dir.exists() {
            // Look for client icon file in app_dir
            if let Ok(entries) = fs::read_dir(&app_dir) {
                for e in entries.flatten() {
                    let fn_str = e.file_name().to_string_lossy().to_string();
                    if (fn_str.ends_with(".jpg") || fn_str.ends_with(".png") || fn_str.ends_with(".ico"))
                        && !fn_str.starts_with("library_")
                        && !fn_str.starts_with("header")
                        && !fn_str.starts_with("logo")
                    {
                        icon = Some(e.path().to_string_lossy().to_string());
                        break;
                    }
                }
            }
        }

        if icon.is_none() {
            let p = librarycache.join(format!("{}_icon.jpg", appid));
            if p.exists() {
                icon = Some(p.to_string_lossy().to_string());
            }
        }

        // Use official Steam Akamai CDN URLs for cross-device portability without machine-specific local disk paths
        let final_cover = Some(format!(
            "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900.jpg",
            appid
        ));
        let final_hero = Some(format!(
            "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{}/library_hero.jpg",
            appid
        ));
        let final_logo = Some(format!(
            "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{}/logo.png",
            appid
        ));

        (final_cover, final_hero, final_logo, icon)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_steam_detection() {
        let dir = SteamScanner::find_steam_install_dir();
        assert!(dir.is_some(), "Steam install directory should be detected");
    }

    #[test]
    fn test_scan_installed_games() {
        let games = SteamScanner::scan_installed_games().expect("Should scan installed games");
        assert!(!games.is_empty(), "Should discover at least one installed game");
        println!("\n=== Discovered {} Steam games ===", games.len());
        for g in games.iter().take(5) {
            println!(" - {} (ID: {}, Playtime: {}m, Cover: {:?})", g.title, g.id, g.playtime_seconds / 60, g.cover_image);
        }
    }

    #[tokio::test]
    async fn test_scan_uninstalled_games() {
        let steam_dir = SteamScanner::find_steam_install_dir().unwrap();
        let installed = SteamScanner::scan_installed_games().unwrap();
        let installed_ids: std::collections::HashSet<String> = installed
            .into_iter()
            .filter_map(|g| g.source_id)
            .collect();
        let uninstalled = SteamScanner::scan_uninstalled_from_localconfig(&steam_dir, &installed_ids).await;
        println!("\n=== Discovered {} uninstalled Steam games ===", uninstalled.len());
        for g in uninstalled.iter().take(10) {
            println!(" - {} (ID: {}, Playtime: {}m, Installed: {})", g.title, g.id, g.playtime_seconds / 60, g.is_installed);
        }
    }

    #[test]
    fn test_parse_packageinfo_vdf() {
        let temp_dir = std::env::temp_dir().join(format!(
            "openplay_test_pkginfo_{}",
            uuid::Uuid::new_v4()
        ));
        let appcache_dir = temp_dir.join("appcache");
        fs::create_dir_all(&appcache_dir).expect("create temp appcache dir");

        let mut buf: Vec<u8> = Vec::new();
        // Header: magic (v28 = 0x06565528) + universe (1)
        buf.extend_from_slice(&0x0656_5528u32.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());

        // Helper to write a single package record
        let write_pkg = |out: &mut Vec<u8>, pkg_id: u32, appids: &[u32]| {
            out.extend_from_slice(&pkg_id.to_le_bytes());
            // 20-byte sha1 + 4-byte change_number + 8-byte pics_token = 32 bytes
            out.extend_from_slice(&[0u8; 32]);
            // Root object keyed by pkg_id
            out.push(0);
            out.extend_from_slice(pkg_id.to_string().as_bytes());
            out.push(0);
            // Nested "appids" object
            out.push(0);
            out.extend_from_slice(b"appids\0");
            for (i, aid) in appids.iter().enumerate() {
                out.push(2); // int32/uint32
                out.extend_from_slice(i.to_string().as_bytes());
                out.push(0);
                out.extend_from_slice(&aid.to_le_bytes());
            }
            out.push(8); // end appids
            out.push(8); // end pkg_id object
            out.push(8); // end implicit package root KV map
        };

        // pkg_id == 0 (global base tools - must be skipped)
        write_pkg(&mut buf, 0, &[90]);
        // pkg_id == 12345 (user owned package - must be included)
        write_pkg(&mut buf, 12345, &[3405340, 1145350]);
        // Terminator
        buf.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());

        let pkg_path = appcache_dir.join("packageinfo.vdf");
        fs::write(&pkg_path, &buf).expect("write synthetic packageinfo.vdf");

        let parsed = SteamScanner::get_owned_appids_from_packageinfo(&temp_dir);
        let _ = fs::remove_dir_all(&temp_dir);

        assert!(parsed.contains("3405340"), "Expected owned appid 3405340");
        assert!(parsed.contains("1145350"), "Expected owned appid 1145350");
        assert!(!parsed.contains("90"), "pkg_id 0 appid 90 must be skipped");
    }
}
