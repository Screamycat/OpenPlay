use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConsoleProfile {
    pub id: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub avatar_game_id: Option<String>,
    #[serde(default)]
    pub accent_color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    // Layout & Session State (Reopen right where you left off)
    pub view_mode: Option<String>,
    pub card_width: Option<f64>,
    pub grid_width_percent: Option<f64>,
    #[serde(default)]
    pub ui_scale: Option<String>,
    pub last_selected_game_id: Option<String>,

    // Filters & Sorting
    pub status_filter: Option<String>,
    pub sort_by: Option<String>,
    pub sort_direction: Option<String>,
    pub group_by: Option<String>,
    pub show_favorites_only: Option<bool>,
    pub selected_genres: Option<Vec<String>>,
    pub selected_developers: Option<Vec<String>>,
    pub selected_sources: Option<Vec<String>>,

    // General App Behavior
    pub auto_scan_on_startup: Option<bool>,
    pub minimize_on_game_launch: Option<bool>,
    pub close_to_tray: Option<bool>,
    pub last_played_date_format: Option<String>,

    // Appearance
    pub active_theme_id: Option<String>,
    pub active_console_theme_id: Option<String>,
    pub theme: Option<String>,
    pub background_blur: Option<i32>,
    pub background_opacity: Option<f64>,
    pub modal_backdrop_opacity: Option<f64>,
    pub modal_backdrop_blur: Option<i32>,
    pub card_border_radius: Option<String>,
    pub enable_card_glow: Option<bool>,
    pub glass_intensity: Option<String>,
    pub accent_color: Option<String>,
    pub panel_tint: Option<String>,

    // Playback & Media
    pub trailer_autoplay: Option<bool>,
    pub trailer_muted: Option<bool>,
    #[serde(default)]
    pub trailer_volume: Option<u32>,

    // Linux Compatibility & Runner Settings
    pub linux_preferred_runner_id: Option<String>,
    pub linux_custom_runner_path: Option<String>,
    pub enable_gamemode: Option<bool>,
    pub enable_mangohud: Option<bool>,

    // APIs & Services
    pub steamgriddb_api_key: Option<String>,
    pub steamgriddb_nsfw: Option<bool>,
    pub retroachievements_username: Option<String>,
    pub retroachievements_api_key: Option<String>,
    pub igdb_client_id: Option<String>,
    pub igdb_client_secret: Option<String>,

    // Library Organization & Duplicates
    pub merge_duplicates: Option<bool>,
    pub unmerged_game_ids: Option<Vec<String>>,

    // Background Synchronization
    pub sync_on_startup: Option<bool>,
    pub periodic_playtime_sync_hours: Option<u32>,

    // Backup & Data
    pub backup_frequency: Option<String>,
    pub backup_retention_count: Option<u32>,
    pub last_backup_time: Option<String>,

    // Cloud Sync & Online Saving (CRDT)
    pub cloud_sync_enabled: Option<bool>,
    pub cloud_sync_folder: Option<String>,
    pub cloud_sync_interval_minutes: Option<u32>,
    pub cloud_sync_on_startup: Option<bool>,
    pub cloud_sync_on_game_exit: Option<bool>,
    pub last_cloud_sync_time: Option<String>,
    pub cloud_save_retention_count: Option<u32>,

    // Controller & Gamepad Navigation
    pub controller_enabled: Option<bool>,
    pub controller_glyph_style: Option<String>,
    pub controller_nintendo_swap: Option<bool>,
    pub controller_deadzone: Option<f64>,
    pub controller_suspend_in_game: Option<bool>,
    pub controller_bindings: Option<std::collections::HashMap<String, String>>,

    // Console Mode (Fullscreen Couch Experience)
    pub start_in_console_mode: Option<bool>,
    pub console_boot_splash_enabled: Option<bool>,
    pub console_boot_video_path: Option<String>,
    pub console_auto_sign_in: Option<bool>,
    pub console_default_home_view: Option<String>,
    pub console_login_bg_video_path: Option<String>,
    pub console_ui_sounds: Option<bool>,
    pub console_ui_volume: Option<f64>,
    pub console_bg_music_enabled: Option<bool>,
    pub console_bg_music_volume: Option<f64>,
    pub console_bg_music_path: Option<String>,
    pub console_display_id: Option<String>,
    pub console_audio_output_id: Option<String>,
    pub console_profiles: Option<Vec<ConsoleProfile>>,
    pub console_active_profile_id: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            view_mode: Some("split".to_string()),
            card_width: Some(108.0),
            grid_width_percent: Some(52.0),
            ui_scale: Some("Auto".to_string()),
            last_selected_game_id: None,
            status_filter: Some("all".to_string()),
            sort_by: Some("playtime".to_string()),
            sort_direction: Some("desc".to_string()),
            group_by: Some("none".to_string()),
            show_favorites_only: Some(false),
            selected_genres: Some(Vec::new()),
            selected_developers: Some(Vec::new()),
            selected_sources: Some(Vec::new()),
            auto_scan_on_startup: Some(true),
            minimize_on_game_launch: Some(false),
            close_to_tray: Some(false),
            last_played_date_format: Some("date_and_time".to_string()),
            active_theme_id: Some("default".to_string()),
            active_console_theme_id: Some("console-default".to_string()),
            theme: Some("dark".to_string()),
            background_blur: Some(32),
            background_opacity: Some(0.75),
            modal_backdrop_opacity: Some(0.45),
            modal_backdrop_blur: Some(8),
            card_border_radius: Some("Rounded (16px)".to_string()),
            enable_card_glow: Some(true),
            glass_intensity: Some("Standard (24px)".to_string()),
            accent_color: Some("#783efe".to_string()),
            panel_tint: Some("#0e0e11".to_string()),
            trailer_autoplay: Some(true),
            trailer_muted: Some(true),
            trailer_volume: Some(50),
            linux_preferred_runner_id: None,
            linux_custom_runner_path: None,
            enable_gamemode: Some(true),
            enable_mangohud: Some(false),
            steamgriddb_api_key: None,
            steamgriddb_nsfw: Some(false),
            retroachievements_username: None,
            retroachievements_api_key: None,
            igdb_client_id: None,
            igdb_client_secret: None,
            merge_duplicates: Some(true),
            unmerged_game_ids: Some(Vec::new()),
            sync_on_startup: Some(true),
            periodic_playtime_sync_hours: Some(0),
            backup_frequency: Some("daily".to_string()),
            backup_retention_count: Some(5),
            last_backup_time: None,
            cloud_sync_enabled: Some(false),
            cloud_sync_folder: None,
            cloud_sync_interval_minutes: Some(15),
            cloud_sync_on_startup: Some(true),
            cloud_sync_on_game_exit: Some(true),
            last_cloud_sync_time: None,
            cloud_save_retention_count: Some(5),
            controller_enabled: Some(true),
            controller_glyph_style: Some("auto".to_string()),
            controller_nintendo_swap: Some(false),
            controller_deadzone: Some(0.18),
            controller_suspend_in_game: Some(true),
            controller_bindings: None,
            start_in_console_mode: Some(false),
            console_boot_splash_enabled: Some(true),
            console_boot_video_path: Some("/videos/splash boot/OpenPlay_Console_2K.mp4".to_string()),
            console_auto_sign_in: Some(false),
            console_default_home_view: Some("carousel".to_string()),
            console_login_bg_video_path: Some("/videos/login loop/50632-464085910_medium.mp4".to_string()),
            console_ui_sounds: Some(true),
            console_ui_volume: Some(0.45),
            console_bg_music_enabled: Some(true),
            console_bg_music_volume: Some(0.25),
            console_bg_music_path: None,
            console_display_id: Some("auto".to_string()),
            console_audio_output_id: Some("auto".to_string()),
            console_profiles: None,
            console_active_profile_id: None,
        }
    }
}

