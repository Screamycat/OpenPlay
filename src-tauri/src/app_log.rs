use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const MAX_LOG_ENTRIES: usize = 300;
const MAX_LOG_FILE_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppLogEntry {
    pub timestamp: String,
    pub level: String,
    pub source: String,
    pub message: String,
}

static LOG_BUFFER: OnceLock<Mutex<VecDeque<AppLogEntry>>> = OnceLock::new();

fn log_file_path() -> PathBuf {
    crate::paths::app_data_dir().join("logs").join("activity.jsonl")
}

fn sanitize_message(raw: &str) -> String {
    let collapsed = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<&str>>()
        .join(" ");

    // Redact sensitive OAuth/token query values if any ever appear in an error string
    let sensitive_keys = [
        "access_token=",
        "refresh_token=",
        "client_secret=",
        "api_key=",
    ];
    let mut out = collapsed;
    for key in sensitive_keys {
        let lower = out.to_lowercase();
        let mut search_from = 0;
        let mut rebuilt = String::with_capacity(out.len());
        let mut changed = false;
        while let Some(rel) = lower[search_from..].find(key) {
            let start = search_from + rel;
            let val_start = start + key.len();
            let val_end = out[val_start..]
                .find(|c: char| c == '&' || c == ' ' || c == '"' || c == '\'' || c == ',')
                .map(|r| val_start + r)
                .unwrap_or(out.len());
            rebuilt.push_str(&out[search_from..val_start]);
            rebuilt.push_str("[redacted]");
            search_from = val_end;
            changed = true;
        }
        if changed {
            rebuilt.push_str(&out[search_from..]);
            out = rebuilt;
        }
    }

    if out.len() > 1000 {
        out.truncate(1000);
        out.push('…');
    }
    out
}

fn load_from_disk() -> VecDeque<AppLogEntry> {
    let path = log_file_path();
    let mut entries = VecDeque::new();
    let Ok(file) = fs::File::open(&path) else {
        return entries;
    };
    let reader = BufReader::new(file);
    for line in reader.lines().flatten() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<AppLogEntry>(trimmed) {
            entries.push_back(entry);
            while entries.len() > MAX_LOG_ENTRIES {
                entries.pop_front();
            }
        }
    }
    entries
}

fn buffer() -> &'static Mutex<VecDeque<AppLogEntry>> {
    LOG_BUFFER.get_or_init(|| Mutex::new(load_from_disk()))
}

fn rewrite_file(entries: &VecDeque<AppLogEntry>) {
    let path = log_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = fs::File::create(&path) {
        for entry in entries {
            if let Ok(line) = serde_json::to_string(entry) {
                let _ = writeln!(file, "{}", line);
            }
        }
    }
}

fn append_to_file(entry: &AppLogEntry, snapshot: &VecDeque<AppLogEntry>) {
    let path = log_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > MAX_LOG_FILE_BYTES {
            rewrite_file(snapshot);
            return;
        }
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        if let Ok(line) = serde_json::to_string(entry) {
            let _ = writeln!(file, "{}", line);
        }
    }
}

/// Records an activity or error log entry in the rolling in-memory buffer and JSONL log file.
pub fn record(level: &str, source: &str, message: impl AsRef<str>) {
    let normalized_level = match level.to_lowercase().as_str() {
        "error" | "err" => "error",
        "warn" | "warning" => "warn",
        _ => "info",
    };

    let clean_msg = sanitize_message(message.as_ref());
    if clean_msg.is_empty() {
        return;
    }

    let entry = AppLogEntry {
        timestamp: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        level: normalized_level.to_string(),
        source: source.trim().to_string(),
        message: clean_msg,
    };

    let mut guard = match buffer().lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.push_back(entry.clone());
    while guard.len() > MAX_LOG_ENTRIES {
        guard.pop_front();
    }
    append_to_file(&entry, &guard);
}

/// Returns up to `limit` entries (clamped to 1..=300) in newest-first order.
pub fn get_entries(limit: usize) -> Vec<AppLogEntry> {
    let clamped = limit.clamp(1, MAX_LOG_ENTRIES);
    let guard = match buffer().lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.iter().rev().take(clamped).cloned().collect()
}

/// Clears all entries from the in-memory buffer and truncates the persisted log file.
pub fn clear_entries() {
    let mut guard = match buffer().lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.clear();
    let path = log_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&path, "");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_log_record_and_order() {
        let mut q: VecDeque<AppLogEntry> = VecDeque::new();
        for i in 0..(MAX_LOG_ENTRIES + 5) {
            q.push_back(AppLogEntry {
                timestamp: format!("2026-12-21 22:00:{:02}", i % 60),
                level: if i % 2 == 0 { "info" } else { "error" }.to_string(),
                source: "TestSource".to_string(),
                message: format!("event-{}", i),
            });
            while q.len() > MAX_LOG_ENTRIES {
                q.pop_front();
            }
        }
        assert_eq!(q.len(), MAX_LOG_ENTRIES);
        let newest_first: Vec<AppLogEntry> = q.iter().rev().take(3).cloned().collect();
        assert_eq!(newest_first[0].message, format!("event-{}", MAX_LOG_ENTRIES + 4));
        assert_eq!(newest_first[1].message, format!("event-{}", MAX_LOG_ENTRIES + 3));
        assert_eq!(newest_first[2].message, format!("event-{}", MAX_LOG_ENTRIES + 2));

        let sanitized = sanitize_message("line1\n  line2 access_token=secret123&foo=bar");
        assert_eq!(sanitized, "line1 line2 access_token=[redacted]&foo=bar");
    }
}
