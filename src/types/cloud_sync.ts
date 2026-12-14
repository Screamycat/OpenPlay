export interface TombstoneRecord {
  id: string;
  title?: string | null;
  source?: string | null;
  deleted_at: string;
}

export interface SyncSummary {
  success: boolean;
  games_pulled: number;
  games_pushed: number;
  games_deleted: number;
  achievements_synced?: number;
  extensions_synced?: number;
  settings_synced?: boolean;
  peer_devices_count: number;
  timestamp: string;
  message: string;
}

export type CloudSyncProvider = "folder" | "gdrive";

export interface CloudSyncStatus {
  enabled: boolean;
  provider?: CloudSyncProvider;
  folder_path?: string | null;
  device_id: string;
  device_name: string;
  last_sync_time?: string | null;
  peer_count: number;
  is_folder_valid: boolean;
  sync_settings: boolean;
  sync_extensions: boolean;
  sync_api_keys: boolean;
  gdrive_connected?: boolean;
  gdrive_email?: string | null;
}

export interface PeerDeviceInfo {
  device_id: string;
  device_name: string;
  last_active: string;
  games_count: number;
  is_current_device: boolean;
}
