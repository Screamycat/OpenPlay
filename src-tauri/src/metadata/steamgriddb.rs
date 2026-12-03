use chrono::Datelike;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SteamGridDBAsset {
    pub id: u64,
    pub score: i64,
    pub style: Option<String>,
    pub width: u32,
    pub height: u32,
    pub url: String,
    pub thumb: String,
    pub mime: String,
    pub is_animated: bool,
    pub author: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SteamGridDBGameMatch {
    pub id: u64,
    pub name: String,
    pub release_year: Option<i32>,
}

pub struct SteamGridDBClient;

fn percent_encode_path_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

fn sanitize_title_for_search(title: &str) -> String {
    title
        .chars()
        .filter(|c| !matches!(*c, '™' | '®' | '©' | '\u{FFFD}'))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ")
}

fn normalize_compare(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

fn parse_direct_sgdb_game_id(input: &str) -> Option<u64> {
    let trimmed = input.trim();
    if !trimmed.is_empty() && trimmed.chars().all(|c| c.is_ascii_digit()) {
        return trimmed.parse::<u64>().ok();
    }
    if let Some(pos) = trimmed.to_lowercase().find("steamgriddb.com/game/") {
        let rest = &trimmed[pos + "steamgriddb.com/game/".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            return digits.parse::<u64>().ok();
        }
    }
    None
}

fn extract_year_hint(title: &str) -> (String, Option<i32>) {
    let trimmed = title.trim();
    if trimmed.ends_with(')') {
        if let Some(open_idx) = trimmed.rfind('(') {
            let inner = trimmed[open_idx + 1..trimmed.len() - 1].trim();
            if inner.len() == 4 && inner.chars().all(|c| c.is_ascii_digit()) {
                if let Ok(year) = inner.parse::<i32>() {
                    if (1970..=2100).contains(&year) {
                        let base = trimmed[..open_idx].trim().to_string();
                        if !base.is_empty() {
                            return (base, Some(year));
                        }
                    }
                }
            }
        }
    }
    (trimmed.to_string(), None)
}

fn strip_edition_suffix(title: &str) -> Option<String> {
    let (base, suffix) = title.split_once(':')?;
    let suffix_lower = suffix.trim().to_lowercase();
    let edition_keywords = [
        "edition",
        "goty",
        "game of the year",
        "director's cut",
        "directors cut",
        "remastered",
        "complete",
        "definitive",
        "deluxe",
        "ultimate",
        "celebration",
        "collector",
    ];
    if edition_keywords.iter().any(|kw| suffix_lower.contains(kw)) {
        let trimmed_base = base.trim();
        if trimmed_base.len() >= 3 && trimmed_base != title {
            return Some(trimmed_base.to_string());
        }
    }
    None
}

fn release_year_from_unix(ts: i64) -> Option<i32> {
    if ts == 0 {
        return None;
    }
    chrono::DateTime::from_timestamp(ts, 0).map(|dt| dt.year())
}

impl SteamGridDBClient {
    /// Resolves Steam App ID to SteamGridDB game ID
    pub async fn get_game_id(api_key: &str, steam_appid: &str) -> Result<u64, String> {
        let url = format!("https://www.steamgriddb.com/api/v2/games/steam/{}", steam_appid);
        let client = crate::http::client();

        let resp = client
            .get(&url)
            .header("Authorization", format!("Bearer {}", api_key))
            .header("User-Agent", "OpenPlay/0.1.0")
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if !resp.status().is_success() {
            return Err(format!("SteamGridDB API returned status: {}", resp.status()));
        }

        let json: Value = resp.json().await.map_err(|e| e.to_string())?;
        let id = json
            .get("data")
            .and_then(|d| d.get("id"))
            .and_then(|v| v.as_u64())
            .ok_or_else(|| "SteamGridDB game ID not found for this Steam app".to_string())?;

        Ok(id)
    }

    /// Searches SteamGridDB for matching games by title, optional (YYYY) year hint, or direct SGDB ID/URL.
    pub async fn search_games(api_key: &str, title: &str) -> Result<Vec<SteamGridDBGameMatch>, String> {
        let raw_trimmed = title.trim();
        if raw_trimmed.is_empty() {
            return Err("Game title is empty; cannot search SteamGridDB".to_string());
        }

        let client = crate::http::client();

        // 0. Direct SteamGridDB game ID or URL (e.g. "5254321" or "https://www.steamgriddb.com/game/5254321")
        if let Some(direct_id) = parse_direct_sgdb_game_id(raw_trimmed) {
            let url = format!("https://www.steamgriddb.com/api/v2/games/id/{}", direct_id);
            if let Ok(resp) = client
                .get(&url)
                .header("Authorization", format!("Bearer {}", api_key))
                .header("User-Agent", "OpenPlay/0.1.0")
                .send()
                .await
            {
                if resp.status().is_success() {
                    if let Ok(json) = resp.json::<Value>().await {
                        if let Some(data) = json.get("data") {
                            let name = data
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("SteamGridDB Game")
                                .to_string();
                            let release_year = data
                                .get("release_date")
                                .and_then(|v| v.as_i64())
                                .and_then(release_year_from_unix);
                            return Ok(vec![SteamGridDBGameMatch {
                                id: direct_id,
                                name,
                                release_year,
                            }]);
                        }
                    }
                }
            }
            return Ok(vec![SteamGridDBGameMatch {
                id: direct_id,
                name: format!("Game #{}", direct_id),
                release_year: None,
            }]);
        }

        let sanitized = sanitize_title_for_search(raw_trimmed);
        let (clean, year_hint) = extract_year_hint(&sanitized);
        if clean.is_empty() {
            return Err("Game title is empty; cannot search SteamGridDB".to_string());
        }

        // Build candidate search queries without stripping real game subtitles after ':'
        let mut candidates = vec![clean.clone()];
        if clean.contains(':') {
            let no_colon = clean.replace(':', " ").split_whitespace().collect::<Vec<&str>>().join(" ");
            if !candidates.contains(&no_colon) {
                candidates.push(no_colon);
            }
        }
        if let Some(base_without_edition) = strip_edition_suffix(&clean) {
            if !candidates.contains(&base_without_edition) {
                candidates.push(base_without_edition);
            }
        }

        let target_norm = normalize_compare(&clean);
        let edition_base_norm = strip_edition_suffix(&clean).map(|b| normalize_compare(&b));

        let mut collected: Vec<SteamGridDBGameMatch> = Vec::new();
        let mut seen_ids = std::collections::HashSet::new();

        for term in candidates {
            let encoded = percent_encode_path_segment(&term);
            let url = format!("https://www.steamgriddb.com/api/v2/search/autocomplete/{}", encoded);

            let resp = client
                .get(&url)
                .header("Authorization", format!("Bearer {}", api_key))
                .header("User-Agent", "OpenPlay/0.1.0")
                .send()
                .await
                .map_err(|e| e.to_string())?;

            if resp.status() == reqwest::StatusCode::UNAUTHORIZED || resp.status() == reqwest::StatusCode::FORBIDDEN {
                return Err(format!("SteamGridDB API key rejected ({}). Check your key in Settings -> APIs & Services.", resp.status()));
            }

            if !resp.status().is_success() {
                continue;
            }

            let json: Value = resp.json().await.map_err(|e| e.to_string())?;
            if let Some(arr) = json.get("data").and_then(|d| d.as_array()) {
                for item in arr {
                    let Some(id) = item.get("id").and_then(|v| v.as_u64()) else {
                        continue;
                    };
                    if !seen_ids.insert(id) {
                        continue;
                    }
                    let name = item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    if name.is_empty() {
                        continue;
                    }
                    let release_year = item
                        .get("release_date")
                        .and_then(|v| v.as_i64())
                        .and_then(release_year_from_unix);
                    collected.push(SteamGridDBGameMatch {
                        id,
                        name,
                        release_year,
                    });
                }
            }

            // Once our primary query returns results, no need to broaden to fallback queries
            if !collected.is_empty() {
                break;
            }
        }

        if collected.is_empty() {
            return Err(format!("No matching game found on SteamGridDB for '{}'", clean));
        }

        // Rank results: exact title + matching year first, then exact title, then edition base, then year match, preserving order
        let score_match = |m: &SteamGridDBGameMatch| -> i32 {
            let n = normalize_compare(&m.name);
            let exact_title = n == target_norm;
            let edition_title = edition_base_norm.as_deref() == Some(n.as_str());
            let year_matches = year_hint.is_some() && m.release_year == year_hint;
            let year_in_name = year_hint
                .map(|y| m.name.contains(&y.to_string()))
                .unwrap_or(false);

            let mut s = 0;
            if exact_title {
                s += 100;
            } else if edition_title {
                s += 60;
            }
            if year_matches || year_in_name {
                s += 80;
            }
            s
        };

        let mut indexed: Vec<(usize, SteamGridDBGameMatch)> = collected.into_iter().enumerate().collect();
        indexed.sort_by(|(ia, a), (ib, b)| {
            score_match(b).cmp(&score_match(a)).then_with(|| ia.cmp(ib))
        });

        Ok(indexed.into_iter().map(|(_, m)| m).take(10).collect())
    }

    /// Searches SteamGridDB by game title (used for Epic Games, Manual games, or custom search queries)
    pub async fn search_game_id_by_title(api_key: &str, title: &str) -> Result<u64, String> {
        let matches = Self::search_games(api_key, title).await?;
        matches
            .first()
            .map(|m| m.id)
            .ok_or_else(|| format!("No matching game found on SteamGridDB for '{}'", title))
    }

    /// Resolves SteamGridDB game ID intelligently across Steam, Epic Games, Manual games, or custom search
    pub async fn resolve_game_id(
        api_key: &str,
        source: Option<&str>,
        appid: Option<&str>,
        title: Option<&str>,
    ) -> Result<u64, String> {
        let is_steam = source
            .map(|s| s.trim().eq_ignore_ascii_case("steam"))
            .unwrap_or(false);

        if is_steam {
            if let Some(aid) = appid.map(|s| s.trim()).filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())) {
                match Self::get_game_id(api_key, aid).await {
                    Ok(id) => return Ok(id),
                    Err(_) if title.is_some() => {
                        // Fall through to title search if Steam App ID wasn't linked on SteamGridDB yet
                    }
                    Err(e) => return Err(e),
                }
            }
        }

        if let Some(t) = title.map(|s| s.trim()).filter(|s| !s.is_empty()) {
            return Self::search_game_id_by_title(api_key, t).await;
        }

        // Legacy fallback if caller only supplied a numeric Steam appid
        if let Some(aid) = appid.map(|s| s.trim()).filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())) {
            return Self::get_game_id(api_key, aid).await;
        }

        Err("Cannot resolve SteamGridDB game without a valid title or Steam App ID".to_string())
    }

    /// Fetches assets (grids, heroes, logos, icons) for a given game ID
    pub async fn fetch_assets(
        api_key: &str,
        game_id: u64,
        asset_type: &str, // "grids", "heroes", "logos", "icons"
        nsfw: bool,
    ) -> Result<Vec<SteamGridDBAsset>, String> {
        let endpoint = match asset_type {
            "heroes" => "heroes",
            "logos" => "logos",
            "icons" => "icons",
            _ => "grids",
        };

        let nsfw_param = if nsfw { "any" } else { "false" };

        // For grids, request 600x900 vertical posters with both animated and static types
        let url = if endpoint == "grids" {
            format!(
                "https://www.steamgriddb.com/api/v2/grids/game/{}?dimensions=600x900&types=animated,static&nsfw={}",
                game_id, nsfw_param
            )
        } else {
            format!(
                "https://www.steamgriddb.com/api/v2/{}/game/{}?types=animated,static&nsfw={}",
                endpoint, game_id, nsfw_param
            )
        };

        let client = crate::http::client();

        let resp = client
            .get(&url)
            .header("Authorization", format!("Bearer {}", api_key))
            .header("User-Agent", "OpenPlay/0.1.0")
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if !resp.status().is_success() {
            return Err(format!("SteamGridDB error: {}", resp.status()));
        }

        let json: Value = resp.json().await.map_err(|e| e.to_string())?;
        let data_arr = json
            .get("data")
            .and_then(|d| d.as_array())
            .ok_or_else(|| "Invalid SteamGridDB response data".to_string())?;

        let mut assets = Vec::new();
        for item in data_arr {
            let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
            let score = item.get("score").and_then(|v| v.as_i64()).unwrap_or(0);
            let style = item.get("style").and_then(|v| v.as_str()).map(|s| s.to_string());
            let width = item.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let height = item.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let url = item.get("url").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let thumb = item.get("thumb").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let mime = item.get("mime").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let author = item
                .get("author")
                .and_then(|a| a.get("name"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());

            // Check if animated: SteamGridDB provides .webm video thumbnails for all animated items
            let is_animated = thumb.ends_with(".webm")
                || url.ends_with(".webm")
                || mime.contains("gif")
                || mime.contains("apng")
                || (mime.contains("webp") && thumb.ends_with(".webm"))
                || item.get("is_animated").and_then(|v| v.as_bool()).unwrap_or(false);

            if !url.is_empty() {
                let final_thumb = if thumb.is_empty() { url.clone() } else { thumb };
                assets.push(SteamGridDBAsset {
                    id,
                    score,
                    style,
                    width,
                    height,
                    url,
                    thumb: final_thumb,
                    mime,
                    is_animated,
                    author,
                });
            }
        }

        // Sort assets so animated and highest-scored assets appear at the top
        assets.sort_by(|a, b| {
            if a.is_animated != b.is_animated {
                b.is_animated.cmp(&a.is_animated)
            } else {
                b.score.cmp(&a.score)
            }
        });

        Ok(assets)
    }
}
