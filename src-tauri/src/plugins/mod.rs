use crate::db::Database;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginSetting {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub setting_type: String, // "boolean", "select", "string", "number", "file", "directory"
    pub default: serde_json::Value,
    #[serde(default)]
    pub options: Option<Vec<String>>,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub filter: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub icon: String, // MANDATORY
    #[serde(default)]
    pub screenshots: Option<Vec<String>>,
    pub entry: String, // MANDATORY e.g. "index.js"
    #[serde(default)]
    pub permissions: Option<Vec<String>>,
    #[serde(default)]
    pub settings: Option<Vec<PluginSetting>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginInfo {
    pub manifest: PluginManifest,
    pub is_enabled: bool,
    pub resolved_icon: Option<String>,
    pub resolved_screenshots: Vec<String>,
    pub config_values: HashMap<String, serde_json::Value>,
    pub entry_content: Option<String>,
}

pub fn get_plugins_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("OpenPlay")
        .join("plugins")
}

pub fn list_installed_plugin_ids_in(plugins_dir: &Path) -> Vec<String> {
    let mut ids = Vec::new();
    let Ok(entries) = fs::read_dir(plugins_dir) else {
        return ids;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest_path = if path.join("plugin.json").exists() {
            path.join("plugin.json")
        } else if path.join("manifest.json").exists() {
            path.join("manifest.json")
        } else {
            continue;
        };
        if let Ok(content) = fs::read_to_string(&manifest_path) {
            if let Ok(manifest) = serde_json::from_str::<PluginManifest>(&content) {
                let id = manifest.id.trim().to_lowercase();
                if !id.is_empty() && !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
    }
    ids.sort();
    ids
}

pub fn get_effective_enabled_plugins_in(db: &Database, plugins_dir: &Path) -> Vec<String> {
    if let Ok(Some(raw)) = db.get_setting("enabled_plugins") {
        if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
            return list;
        }
    }
    list_installed_plugin_ids_in(plugins_dir)
}

pub fn get_effective_enabled_plugins(db: &Database) -> Vec<String> {
    get_effective_enabled_plugins_in(db, &get_plugins_dir())
}

pub fn set_enabled_plugins_from_sync(db: &Database, enabled_list: &[String]) -> Result<(), String> {
    let json = serde_json::to_string(enabled_list).map_err(|e| e.to_string())?;
    db.set_setting("enabled_plugins", &json)
}

pub fn get_deleted_plugin_tombstones(db: &Database) -> Vec<crate::models::ExtensionTombstone> {
    if let Ok(Some(raw)) = db.get_setting("deleted_plugins_tombstones") {
        if let Ok(list) = serde_json::from_str::<Vec<crate::models::ExtensionTombstone>>(&raw) {
            return list;
        }
    }
    Vec::new()
}

pub fn record_plugin_tombstone(db: &Database, plugin_id: &str, deleted_at: &str) {
    let mut list = get_deleted_plugin_tombstones(db);
    if let Some(existing) = list.iter_mut().find(|t| t.id == plugin_id) {
        if deleted_at > existing.deleted_at.as_str() {
            existing.deleted_at = deleted_at.to_string();
        }
    } else {
        list.push(crate::models::ExtensionTombstone {
            id: plugin_id.to_string(),
            deleted_at: deleted_at.to_string(),
        });
    }
    if let Ok(json) = serde_json::to_string(&list) {
        let _ = db.set_setting("deleted_plugins_tombstones", &json);
    }
}

pub fn clear_plugin_tombstone(db: &Database, plugin_id: &str) {
    let mut list = get_deleted_plugin_tombstones(db);
    let prev_len = list.len();
    list.retain(|t| t.id != plugin_id);
    if list.len() != prev_len {
        if let Ok(json) = serde_json::to_string(&list) {
            let _ = db.set_setting("deleted_plugins_tombstones", &json);
        }
    }
}

pub fn is_plugin_enabled(db: &Database, plugin_id: &str) -> bool {
    if let Ok(Some(raw)) = db.get_setting("enabled_plugins") {
        if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
            return list.contains(&plugin_id.to_string());
        }
    }
    // By default, newly installed plugins are enabled
    true
}

pub fn toggle_plugin(db: &Database, plugin_id: &str, enabled: bool) -> Result<(), String> {
    let mut list = get_effective_enabled_plugins(db);

    if enabled {
        if !list.contains(&plugin_id.to_string()) {
            list.push(plugin_id.to_string());
        }
    } else {
        list.retain(|id| id != plugin_id);
    }

    let json = serde_json::to_string(&list).map_err(|e| e.to_string())?;
    db.set_setting("enabled_plugins", &json)?;
    let now_utc = chrono::Utc::now().to_rfc3339();
    let _ = db.set_setting("extensions_updated_at", &now_utc);
    Ok(())
}

pub fn get_plugin_config(db: &Database, plugin_id: &str) -> Result<HashMap<String, serde_json::Value>, String> {
    let key = format!("plugin_config:{}", plugin_id);
    if let Ok(Some(raw)) = db.get_setting(&key) {
        if let Ok(map) = serde_json::from_str::<HashMap<String, serde_json::Value>>(&raw) {
            return Ok(map);
        }
    }
    Ok(HashMap::new())
}

pub fn save_plugin_config_from_sync(db: &Database, plugin_id: &str, config_json: &str) -> Result<(), String> {
    let key = format!("plugin_config:{}", plugin_id);
    db.set_setting(&key, config_json)
}

pub fn save_plugin_config(db: &Database, plugin_id: &str, config_json: &str) -> Result<(), String> {
    let key = format!("plugin_config:{}", plugin_id);
    db.set_setting(&key, config_json)?;
    let now_utc = chrono::Utc::now().to_rfc3339();
    let _ = db.set_setting("extensions_updated_at", &now_utc);
    Ok(())
}

fn file_to_data_url(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_lowercase();
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    };
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:{};base64,{}", mime, b64))
}

pub fn list_plugins(db: &Database) -> Result<Vec<PluginInfo>, String> {
    let plugins_dir = get_plugins_dir();
    fs::create_dir_all(&plugins_dir).map_err(|e| e.to_string())?;

    let mut results = Vec::new();
    let entries = fs::read_dir(&plugins_dir).map_err(|e| e.to_string())?;

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // Check for plugin.json or manifest.json
            let manifest_path = if path.join("plugin.json").exists() {
                path.join("plugin.json")
            } else if path.join("manifest.json").exists() {
                path.join("manifest.json")
            } else {
                continue;
            };

            if let Ok(manifest_content) = fs::read_to_string(&manifest_path) {
                if let Ok(manifest) = serde_json::from_str::<PluginManifest>(&manifest_content) {
                    let is_enabled = is_plugin_enabled(db, &manifest.id);

                    // Resolve data URL for icon
                    let icon_file = path.join(&manifest.icon);
                    let resolved_icon = file_to_data_url(&icon_file);

                    // Resolve data URLs for screenshots
                    let mut resolved_screenshots = Vec::new();
                    if let Some(ref screenshots) = manifest.screenshots {
                        for s in screenshots {
                            let s_path = path.join(s);
                            if let Some(data_url) = file_to_data_url(&s_path) {
                                resolved_screenshots.push(data_url);
                            }
                        }
                    }

                    // Load user config from SQLite
                    let config_values = get_plugin_config(db, &manifest.id).unwrap_or_default();

                    // Read entry file content
                    let entry_content = {
                        let entry_path = path.join(&manifest.entry);
                        fs::read_to_string(entry_path).ok()
                    };

                    results.push(PluginInfo {
                        manifest,
                        is_enabled,
                        resolved_icon,
                        resolved_screenshots,
                        config_values,
                        entry_content,
                    });
                }
            }
        }
    }

    results.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    Ok(results)
}

pub fn delete_plugin_from_sync(
    db: &Database,
    plugin_id: &str,
    deleted_at: &str,
    plugins_dir_override: Option<&Path>,
) -> Result<(), String> {
    let plugins_dir = plugins_dir_override
        .map(|p| p.to_path_buf())
        .unwrap_or_else(get_plugins_dir);
    let plugin_dir = plugins_dir.join(plugin_id);
    if plugin_dir.exists() {
        fs::remove_dir_all(&plugin_dir).map_err(|e| format!("Failed to delete plugin directory: {}", e))?;
    }

    let key = format!("plugin_config:{}", plugin_id);
    let _ = db.set_setting(&key, "{}");

    let mut list = get_effective_enabled_plugins_in(db, &plugins_dir);
    list.retain(|id| id != plugin_id);
    let _ = set_enabled_plugins_from_sync(db, &list);

    record_plugin_tombstone(db, plugin_id, deleted_at);
    Ok(())
}

pub fn delete_plugin(db: &Database, plugin_id: &str) -> Result<(), String> {
    let now_utc = chrono::Utc::now().to_rfc3339();
    let plugins_dir = get_plugins_dir();
    let plugin_dir = plugins_dir.join(plugin_id);
    if plugin_dir.exists() {
        fs::remove_dir_all(&plugin_dir).map_err(|e| format!("Failed to delete plugin directory: {}", e))?;
    }

    // Clean up settings
    let key = format!("plugin_config:{}", plugin_id);
    let _ = db.set_setting(&key, "{}");

    // Remove from enabled list (this also stamps extensions_updated_at)
    let _ = toggle_plugin(db, plugin_id, false);
    record_plugin_tombstone(db, plugin_id, &now_utc);
    let _ = db.set_setting("extensions_updated_at", &now_utc);

    Ok(())
}

pub fn extract_and_install_plugin_zip_to(
    zip_path: &Path,
    dest_plugins_dir: &Path,
) -> Result<(String, PathBuf, PluginManifest), String> {
    if !zip_path.exists() {
        return Err("Selected plugin zip file does not exist.".to_string());
    }

    fs::create_dir_all(dest_plugins_dir).map_err(|e| format!("Failed to create plugins folder: {}", e))?;

    let file = fs::File::open(zip_path).map_err(|e| format!("Failed to open zip file: {}", e))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("Invalid zip archive: {}", e))?;

    let temp_import_id = uuid::Uuid::new_v4().to_string();
    let temp_dir = dest_plugins_dir.join(format!(".temp_plugin_{}", temp_import_id));
    fs::create_dir_all(&temp_dir).map_err(|e| format!("Failed to create temporary folder: {}", e))?;

    let canonical_temp = temp_dir.canonicalize().map_err(|e| e.to_string())?;

    // Safe extraction with Zip Slip prevention
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| format!("Corrupt zip entry: {}", e))?;
        let enclosed = match entry.enclosed_name() {
            Some(path) => path.to_owned(),
            None => continue,
        };
        let outpath = canonical_temp.join(enclosed);

        if entry.is_dir() {
            fs::create_dir_all(&outpath).map_err(|e| format!("Failed to create folder: {}", e))?;
        } else {
            if let Some(parent) = outpath.parent() {
                if !parent.exists() {
                    fs::create_dir_all(parent).map_err(|e| format!("Failed to create parent folder: {}", e))?;
                }
            }
            let mut outfile = fs::File::create(&outpath).map_err(|e| format!("Failed to create file: {}", e))?;
            std::io::copy(&mut entry, &mut outfile).map_err(|e| format!("Failed to extract file: {}", e))?;
        }
    }

    // Locate plugin.json or manifest.json: check root first, then single subfolder
    let mut root_source = temp_dir.clone();
    let has_direct = temp_dir.join("plugin.json").exists() || temp_dir.join("manifest.json").exists();
    if !has_direct {
        if let Ok(entries) = fs::read_dir(&temp_dir) {
            let subdirs: Vec<_> = entries
                .flatten()
                .filter(|e| e.path().is_dir())
                .collect();
            if subdirs.len() == 1 {
                let candidate = subdirs[0].path();
                if candidate.join("plugin.json").exists() || candidate.join("manifest.json").exists() {
                    root_source = candidate;
                }
            }
        }
    }

    let manifest_path = if root_source.join("plugin.json").exists() {
        root_source.join("plugin.json")
    } else if root_source.join("manifest.json").exists() {
        root_source.join("manifest.json")
    } else {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err("Plugin package is invalid: 'plugin.json' or 'manifest.json' not found.".to_string());
    };

    let manifest_raw = fs::read_to_string(&manifest_path).map_err(|e| {
        let _ = fs::remove_dir_all(&temp_dir);
        format!("Failed to read plugin manifest: {}", e)
    })?;

    let manifest: PluginManifest = serde_json::from_str(&manifest_raw).map_err(|e| {
        let _ = fs::remove_dir_all(&temp_dir);
        format!("Failed to parse plugin manifest: {}. Please verify json formatting.", e)
    })?;

    // Validate ID
    let plugin_id = manifest.id.trim().to_lowercase();
    if plugin_id.is_empty() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err("Invalid plugin ID: ID cannot be empty.".to_string());
    }
    if !plugin_id.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err("Plugin ID may only contain lowercase alphanumeric letters, hyphens, and underscores.".to_string());
    }

    // Validate Name, Version, Author, Description
    if manifest.name.trim().is_empty() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err("Plugin manifest must have a non-empty 'name'.".to_string());
    }
    if manifest.version.trim().is_empty() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err("Plugin manifest must have a non-empty 'version'.".to_string());
    }
    if manifest.author.trim().is_empty() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err("Plugin manifest must have a non-empty 'author'.".to_string());
    }
    if manifest.description.trim().is_empty() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err("Plugin manifest must have a non-empty 'description'.".to_string());
    }

    // STRICT VALIDATION: Icon is mandatory and must exist on disk
    if manifest.icon.trim().is_empty() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err("Plugin manifest is missing mandatory 'icon' field.".to_string());
    }
    let icon_file = root_source.join(&manifest.icon);
    if !icon_file.exists() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(format!(
            "Plugin icon file '{}' specified in manifest was not found in the package.",
            manifest.icon
        ));
    }

    // Validate Entrypoint
    if manifest.entry.trim().is_empty() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err("Plugin manifest must specify an 'entry' script (e.g. 'index.js').".to_string());
    }
    let entry_file = root_source.join(&manifest.entry);
    if !entry_file.exists() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(format!(
            "Plugin entry file '{}' specified in manifest was not found in the package.",
            manifest.entry
        ));
    }

    // Target destination
    let final_dest = dest_plugins_dir.join(&plugin_id);
    if final_dest.exists() {
        // Replace existing version
        fs::remove_dir_all(&final_dest).map_err(|e| format!("Failed to update existing plugin: {}", e))?;
    }

    // Move to final destination
    if root_source == temp_dir {
        fs::rename(&temp_dir, &final_dest).map_err(|e| format!("Failed to move plugin directory: {}", e))?;
    } else {
        fs::rename(&root_source, &final_dest).map_err(|e| format!("Failed to move plugin directory: {}", e))?;
        let _ = fs::remove_dir_all(&temp_dir);
    }

    Ok((plugin_id, final_dest, manifest))
}

pub fn install_plugin_zip_from_sync(
    db: &Database,
    zip_path: &Path,
    plugins_dir_override: Option<&Path>,
) -> Result<String, String> {
    let dest_dir = plugins_dir_override
        .map(|p| p.to_path_buf())
        .unwrap_or_else(get_plugins_dir);
    let (plugin_id, _, _) = extract_and_install_plugin_zip_to(zip_path, &dest_dir)?;
    clear_plugin_tombstone(db, &plugin_id);
    Ok(plugin_id)
}

pub fn import_plugin_zip(db: &Database, zip_path_str: &str) -> Result<PluginInfo, String> {
    let zip_path = Path::new(zip_path_str);
    let plugins_dir = get_plugins_dir();
    let (plugin_id, final_dest, manifest) = extract_and_install_plugin_zip_to(zip_path, &plugins_dir)?;

    clear_plugin_tombstone(db, &plugin_id);
    // Ensure enabled by default (also stamps extensions_updated_at)
    let _ = toggle_plugin(db, &plugin_id, true);

    let is_enabled = true;
    let resolved_icon = file_to_data_url(&final_dest.join(&manifest.icon));
    let resolved_screenshots = manifest
        .screenshots
        .as_ref()
        .map(|list| {
            list.iter()
                .filter_map(|s| file_to_data_url(&final_dest.join(s)))
                .collect()
        })
        .unwrap_or_default();
    let config_values = get_plugin_config(db, &plugin_id).unwrap_or_default();
    let entry_content = {
        let entry_path = final_dest.join(&manifest.entry);
        fs::read_to_string(entry_path).ok()
    };

    Ok(PluginInfo {
        manifest,
        is_enabled,
        resolved_icon,
        resolved_screenshots,
        config_values,
        entry_content,
    })
}

pub fn seed_bundled_plugins() -> Result<(), String> {
    let plugins_dir = get_plugins_dir();
    fs::create_dir_all(&plugins_dir).map_err(|e| e.to_string())?;
    Ok(())
}

/// Checks whether a plugin is installed in `plugins_dir`, enabled in `db`,
/// and explicitly declares `permission` in its on-disk manifest.
pub fn plugin_has_permission_in(
    db: &Database,
    plugins_dir: &Path,
    plugin_id: &str,
    permission: &str,
) -> Result<bool, String> {
    let clean_id = plugin_id.trim().to_lowercase();
    if clean_id.is_empty() || !clean_id.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        return Ok(false);
    }

    let entries = match fs::read_dir(plugins_dir) {
        Ok(e) => e,
        Err(_) => return Ok(false),
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest_path = if path.join("plugin.json").exists() {
            path.join("plugin.json")
        } else if path.join("manifest.json").exists() {
            path.join("manifest.json")
        } else {
            continue;
        };

        let Ok(content) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<PluginManifest>(&content) else {
            continue;
        };

        if manifest.id.trim().to_lowercase() != clean_id {
            continue;
        }

        if !is_plugin_enabled(db, &manifest.id) {
            return Ok(false);
        }

        let granted = manifest
            .permissions
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .any(|p| p.eq_ignore_ascii_case(permission));
        return Ok(granted);
    }

    Ok(false)
}

/// Checks whether an installed, enabled plugin declares `permission`.
pub fn plugin_has_permission(db: &Database, plugin_id: &str, permission: &str) -> Result<bool, String> {
    plugin_has_permission_in(db, &get_plugins_dir(), plugin_id, permission)
}

/// Ensures an installed, enabled plugin has at least one of `required_permissions`.
pub fn require_plugin_any_permission(
    db: &Database,
    plugin_id: &str,
    required_permissions: &[&str],
) -> Result<(), String> {
    for perm in required_permissions {
        if plugin_has_permission(db, plugin_id, perm)? {
            return Ok(());
        }
    }
    Err(format!(
        "Plugin '{}' is either disabled or does not declare required permission ({}).",
        plugin_id,
        required_permissions.join(" or ")
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginCommandOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Runs a short-lived companion executable on behalf of an authorized plugin
/// (strictly gated by the `"process:run"` permission in its manifest).
/// Never invokes a shell and enforces a bounded execution timeout.
pub fn run_plugin_command(
    db: &Database,
    plugin_id: &str,
    executable: &str,
    args: &[String],
    working_dir: Option<&str>,
    timeout_ms: Option<u64>,
) -> Result<PluginCommandOutput, String> {
    require_plugin_any_permission(db, plugin_id, &["process:run"])?;

    let trimmed = executable.trim();
    if trimmed.is_empty() {
        return Err("Executable path is empty.".to_string());
    }

    let (exe_path, mut full_args) = crate::launcher::resolve_executable_command(trimmed)
        .ok_or_else(|| format!("Executable not found at '{}'.", trimmed))?;
    full_args.extend(args.iter().cloned());

    let mut cmd = std::process::Command::new(&exe_path);
    cmd.args(&full_args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    if let Some(dir) = working_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let dir_path = Path::new(dir);
        if dir_path.is_dir() {
            cmd.current_dir(dir_path);
        }
    } else if let Some(parent) = exe_path.parent().filter(|p| !p.as_os_str().is_empty() && p.is_dir()) {
        cmd.current_dir(parent);
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to execute '{}': {}", trimmed, e))?;

    let mut stdout_reader = child.stdout.take();
    let mut stderr_reader = child.stderr.take();

    let stdout_handle = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(ref mut r) = stdout_reader {
            let _ = r.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let stderr_handle = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(ref mut r) = stderr_reader {
            let _ = r.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });

    let limit = std::time::Duration::from_millis(timeout_ms.unwrap_or(15_000).clamp(1_000, 30_000));
    let start = std::time::Instant::now();
    let exit_code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(-1),
            Ok(None) => {
                if start.elapsed() >= limit {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_handle.join();
                    let _ = stderr_handle.join();
                    return Err(format!("Command '{}' timed out after {} ms.", trimmed, limit.as_millis()));
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(e) => {
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err(format!("Failed while waiting for '{}': {}", trimmed, e));
            }
        }
    };

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();

    Ok(PluginCommandOutput {
        exit_code,
        stdout,
        stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn plugin_permission_checks_enforce_enabled_and_declared_permissions() {
        let tmp = std::env::temp_dir().join(format!("openplay_perm_test_{}", uuid::Uuid::new_v4()));
        let plugins_dir = tmp.join("plugins");
        let plugin_dir = plugins_dir.join("sample-launcher");
        fs::create_dir_all(&plugin_dir).unwrap();

        let db = Database::new_at_path(&tmp.join("test.db")).unwrap();

        fs::write(
            plugin_dir.join("plugin.json"),
            r#"{
              "id": "sample-launcher",
              "name": "Sample Launcher",
              "version": "1.0.0",
              "author": "Test",
              "description": "Generic launch wrapper test plugin",
              "icon": "icon.png",
              "entry": "index.js",
              "permissions": ["launch:custom", "library:read"],
              "settings": [
                {
                  "id": "executablePath",
                  "label": "Wrapper Binary",
                  "type": "file",
                  "default": "",
                  "description": "Path to wrapper binary"
                }
              ]
            }"#,
        )
        .unwrap();
        fs::write(plugin_dir.join("icon.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        fs::write(plugin_dir.join("index.js"), "OpenPlay.registerPlugin('sample-launcher', () => {});").unwrap();

        assert!(plugin_has_permission_in(&db, &plugins_dir, "sample-launcher", "launch:custom").unwrap());
        assert!(plugin_has_permission_in(&db, &plugins_dir, "sample-launcher", "library:read").unwrap());
        assert!(!plugin_has_permission_in(&db, &plugins_dir, "sample-launcher", "network:all").unwrap());
        assert!(!plugin_has_permission_in(&db, &plugins_dir, "../sample-launcher", "launch:custom").unwrap());

        toggle_plugin(&db, "sample-launcher", false).unwrap();
        assert!(!plugin_has_permission_in(&db, &plugins_dir, "sample-launcher", "launch:custom").unwrap());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn extract_plugin_zip_parses_file_setting_and_permissions() {
        let tmp = std::env::temp_dir().join(format!("openplay_zip_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let zip_path = tmp.join("sample-launcher.zip");
        let dest_dir = tmp.join("plugins");

        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();

            zip.start_file("plugin.json", options).unwrap();
            zip.write_all(
                br#"{
                  "id": "sample-launcher",
                  "name": "Sample Launcher",
                  "version": "1.0.0",
                  "author": "Test",
                  "description": "Generic launch wrapper test plugin",
                  "icon": "icon.png",
                  "entry": "index.js",
                  "permissions": ["launch:custom"],
                  "settings": [
                    {
                      "id": "executablePath",
                      "label": "Wrapper Binary",
                      "type": "file",
                      "default": "",
                      "description": "Select binary"
                    }
                  ]
                }"#,
            )
            .unwrap();

            zip.start_file("icon.png", options).unwrap();
            zip.write_all(b"\x89PNG\r\n\x1a\n").unwrap();

            zip.start_file("index.js", options).unwrap();
            zip.write_all(b"OpenPlay.registerPlugin('sample-launcher', function(api) {});").unwrap();

            zip.finish().unwrap();
        }

        let (plugin_id, installed_dir, manifest) =
            extract_and_install_plugin_zip_to(&zip_path, &dest_dir).unwrap();
        assert_eq!(plugin_id, "sample-launcher");
        assert!(installed_dir.join("index.js").exists());
        let settings = manifest.settings.unwrap();
        assert_eq!(settings[0].setting_type, "file");
        assert_eq!(settings[0].description.as_deref(), Some("Select binary"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
