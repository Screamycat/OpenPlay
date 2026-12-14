use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Debug, Clone)]
struct AndroidEnv {
    data_dir: PathBuf,
    cache_dir: PathBuf,
    device_name: String,
    os_version: String,
}

static ANDROID_ENV: OnceLock<AndroidEnv> = OnceLock::new();

/// Initializes Android runtime directories and device identity from the Kotlin host shell.
/// Safe to call once on startup; subsequent calls are ignored.
pub fn init_android_env(
    data_dir: PathBuf,
    cache_dir: PathBuf,
    device_name: String,
    os_version: String,
) {
    let _ = ANDROID_ENV.set(AndroidEnv {
        data_dir,
        cache_dir,
        device_name,
        os_version,
    });
}

/// Primary OpenPlay data directory (`<data_dir>/OpenPlay` on Desktop, app `filesDir` on Android).
pub fn app_data_dir() -> PathBuf {
    if let Some(env) = ANDROID_ENV.get() {
        return env.data_dir.clone();
    }
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("OpenPlay")
}

/// Local cache/artwork data directory (`<data_local_dir>/OpenPlay` on Desktop, app `filesDir` on Android).
pub fn app_local_data_dir() -> PathBuf {
    if let Some(env) = ANDROID_ENV.get() {
        return env.data_dir.clone();
    }
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("OpenPlay")
}

/// Temporary / cache directory (app `cacheDir` on Android, system temp dir on Desktop).
pub fn app_cache_dir() -> PathBuf {
    if let Some(env) = ANDROID_ENV.get() {
        return env.cache_dir.clone();
    }
    std::env::temp_dir().join("OpenPlay")
}

/// Human-friendly device name for CRDT cloud sync peer identification.
pub fn device_host_name() -> String {
    if let Some(env) = ANDROID_ENV.get() {
        if !env.device_name.trim().is_empty() {
            return env.device_name.clone();
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        sysinfo::System::host_name().unwrap_or_else(|| "OpenPlay Device".to_string())
    }
    #[cfg(target_os = "android")]
    {
        "Android Device".to_string()
    }
}

/// Human-friendly OS version string reported to frontend and cloud sync manifests.
pub fn device_os_version() -> String {
    if let Some(env) = ANDROID_ENV.get() {
        if !env.os_version.trim().is_empty() {
            return env.os_version.clone();
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(content) = std::fs::read_to_string("/etc/os-release") {
            for line in content.lines() {
                if let Some(val) = line.strip_prefix("PRETTY_NAME=") {
                    let clean = val.trim().trim_matches('"').trim_matches('\'').trim();
                    if !clean.is_empty() {
                        return clean.to_string();
                    }
                }
            }
        }
        return "Linux".to_string();
    }
    #[cfg(target_os = "windows")]
    {
        return sysinfo::System::long_os_version().unwrap_or_else(|| "Windows".to_string());
    }
    #[cfg(target_os = "android")]
    {
        return "Android".to_string();
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "android")))]
    {
        return std::env::consts::OS.to_string();
    }
}
