// Linux Runner & Compatibility
export interface RunnerInfo {
  id: string;
  name: string;
  runner_type: "proton" | "wine";
  path: string;
  is_default: boolean;
}

export interface ConsoleProfile {
  id: string;
  name: string;
  avatar_url?: string | null;
  avatar_game_id?: string | null;
  accent_color?: string | null;
}

export interface AppConfig {
  // Layout & Session State (Reopen right where you left off)
  view_mode?: "split" | "grid" | "list";
  card_width?: number;
  grid_width_percent?: number;
  ui_scale?: string;
  last_selected_game_id?: string | null;

  // Filters & Sorting
  status_filter?: "all" | "installed" | "uninstalled";
  sort_by?: "playtime" | "title" | "last_played" | "release_date" | "rating";
  sort_direction?: "asc" | "desc";
  group_by?: "none" | "source" | "status" | "first_letter" | "completion_status";
  show_favorites_only?: boolean;
  selected_genres?: string[];
  selected_developers?: string[];
  selected_sources?: string[];

  // General App Behavior
  auto_scan_on_startup?: boolean;
  launch_on_startup?: boolean;
  minimize_on_game_launch?: boolean;
  close_to_tray?: boolean;
  merge_duplicates?: boolean;
  unmerged_game_ids?: string[];
  last_played_date_format?: "date_and_time" | "date_only";

  // Appearance
  active_theme_id?: string;
  active_console_theme_id?: string;
  theme?: "dark" | "oled" | "midnight";
  background_blur?: number; // 0 to 64
  background_opacity?: number; // 0 to 1
  modal_backdrop_opacity?: number; // 0.2 to 0.95
  modal_backdrop_blur?: number; // 0 to 32
  card_border_radius?: string; // e.g. "Rounded (16px)"
  enable_card_glow?: boolean;
  glass_intensity?: string; // e.g. "Standard (24px)"
  accent_color?: string; // hex color e.g. #783efe
  panel_tint?: string; // hex color e.g. #0e0e11

  // Playback & Media
  trailer_autoplay?: boolean;
  trailer_muted?: boolean;
  trailer_volume?: number;

  // Linux Compatibility & Runner Settings
  linux_preferred_runner_id?: string;
  linux_custom_runner_path?: string;
  enable_gamemode?: boolean;
  enable_mangohud?: boolean;

  // APIs & Services
  steamgriddb_api_key?: string;
  steamgriddb_nsfw?: boolean;
  retroachievements_username?: string;
  retroachievements_api_key?: string;
  igdb_client_id?: string;
  igdb_client_secret?: string;

  // Background Library Sync
  sync_on_startup?: boolean;
  periodic_playtime_sync_hours?: number;

  // Backup & Snapshots
  backup_frequency?: "disabled" | "daily" | "weekly" | "on_exit";
  backup_retention_count?: number;
  last_backup_time?: string;

  // Cloud Sync & Online Saving (CRDT)
  cloud_sync_enabled?: boolean;
  cloud_sync_folder?: string | null;
  cloud_sync_interval_minutes?: number;
  cloud_sync_on_startup?: boolean;
  cloud_sync_on_game_exit?: boolean;
  last_cloud_sync_time?: string | null;
  cloud_save_retention_count?: number;

  // Controller & Gamepad Navigation
  controller_enabled?: boolean;
  controller_glyph_style?: "auto" | "xbox" | "playstation" | "nintendo";
  controller_nintendo_swap?: boolean;
  controller_deadzone?: number;
  controller_suspend_in_game?: boolean;
  controller_bindings?: Record<string, string>;

  // Console Mode (Fullscreen Couch Experience)
  start_in_console_mode?: boolean;
  console_boot_splash_enabled?: boolean;
  console_boot_video_path?: string | null;
  console_auto_sign_in?: boolean;
  console_default_home_view?: "carousel" | "grid";
  console_login_bg_video_path?: string | null;
  console_ui_sounds?: boolean;
  console_ui_volume?: number;
  console_bg_music_enabled?: boolean;
  console_bg_music_volume?: number;
  console_bg_music_path?: string | null;
  console_display_id?: string | null;
  console_audio_output_id?: string | null;
  console_profiles?: ConsoleProfile[];
  console_active_profile_id?: string | null;
}

export const DEFAULT_APP_CONFIG: AppConfig = {
  view_mode: "split",
  card_width: 108,
  grid_width_percent: 52,
  ui_scale: "Auto",
  status_filter: "all",
  sort_by: "playtime",
  sort_direction: "desc",
  group_by: "none",
  show_favorites_only: false,
  selected_genres: [],
  selected_developers: [],
  selected_sources: [],
  auto_scan_on_startup: true,
  sync_on_startup: true,
  periodic_playtime_sync_hours: 0,
  backup_frequency: "daily",
  backup_retention_count: 5,
  cloud_sync_enabled: false,
  cloud_sync_folder: null,
  cloud_sync_interval_minutes: 15,
  cloud_sync_on_startup: true,
  cloud_sync_on_game_exit: true,
  last_cloud_sync_time: null,
  cloud_save_retention_count: 5,
  controller_enabled: true,
  controller_glyph_style: "auto",
  controller_nintendo_swap: false,
  controller_deadzone: 0.18,
  controller_suspend_in_game: true,
  controller_bindings: {},
  start_in_console_mode: false,
  console_boot_splash_enabled: true,
  console_boot_video_path: "/videos/splash boot/OpenPlay_Console_2K.mp4",
  console_auto_sign_in: false,
  console_default_home_view: "carousel",
  console_login_bg_video_path: "/videos/login loop/50632-464085910_medium.mp4",
  console_ui_sounds: true,
  console_ui_volume: 0.45,
  console_bg_music_enabled: true,
  console_bg_music_volume: 0.25,
  console_bg_music_path: null,
  console_display_id: "auto",
  console_audio_output_id: "auto",
  console_profiles: [],
  console_active_profile_id: null,
  launch_on_startup: false,
  minimize_on_game_launch: false,
  close_to_tray: false,
  merge_duplicates: true,
  unmerged_game_ids: [],
  active_theme_id: "default",
  active_console_theme_id: "console-default",
  theme: "dark",
  background_blur: 32,
  background_opacity: 0.75,
  modal_backdrop_opacity: 0.45,
  modal_backdrop_blur: 8,
  card_border_radius: "Rounded (16px)",
  enable_card_glow: true,
  glass_intensity: "Standard (24px)",
  accent_color: "#783efe",
  panel_tint: "#0e0e11",
  trailer_autoplay: true,
  trailer_muted: true,
  trailer_volume: 50,
  steamgriddb_nsfw: false,
  last_played_date_format: "date_and_time",
  enable_gamemode: true,
  enable_mangohud: false,
};

export interface RunnerInfo {
  id: string;
  name: string;
  runner_type: "proton" | "wine";
  path: string;
  is_default: boolean;
}
