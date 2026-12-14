import React, { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isAndroidPlatform } from "../../utils/ipc";
import { CloudSyncProvider, CloudSyncStatus, PeerDeviceInfo, SyncSummary } from "../../types/cloud_sync";
import { CloudSavesOverview } from "../../types/saves";
import { AppConfig } from "../../types/config";
import { formatFileSize } from "../../utils/image";
import {
  Cloud,
  FolderOpen,
  RefreshCw,
  Laptop,
  CheckCircle2,
  AlertCircle,
  ArrowUpDown,
  Shield,
  HardDrive,
  Info,
  Sliders,
  LogIn,
  LogOut,
} from "lucide-react";

interface CloudSyncSettingsCardProps {
  onReloadGames?: () => Promise<void>;
  config?: AppConfig;
  onSaveConfig?: (updated: AppConfig) => void;
}

export const CloudSyncSettingsCard: React.FC<CloudSyncSettingsCardProps> = ({
  onReloadGames,
  config,
  onSaveConfig,
}) => {
  const [status, setStatusMessage] = useState<CloudSyncStatus | null>(null);
  const [peers, setPeers] = useState<PeerDeviceInfo[]>([]);
  const [savesOverview, setSavesOverview] = useState<CloudSavesOverview | null>(null);
  const [retentionCount, setRetentionCount] = useState<number>(
    config?.cloud_save_retention_count ?? 5
  );
  const [isLoading, setIsLoading] = useState(true);
  const [isSyncing, setIsSyncing] = useState(false);
  const [syncProgress, setSyncProgress] = useState<{
    phase: string;
    done: number;
    total: number;
  } | null>(null);
  const [isSigningInGDrive, setIsSigningInGDrive] = useState(false);
  const [deviceName, setDeviceName] = useState("");
  const [isSavingName, setIsSavingName] = useState(false);
  const activeProvider: CloudSyncProvider = status?.provider === "gdrive" ? "gdrive" : "folder";
  const [feedback, setFeedback] = useState<{
    type: "success" | "error" | "info";
    text: string;
  } | null>(null);

  const loadStatusAndPeers = async () => {
    setIsLoading(true);
    try {
      const s = await invoke<CloudSyncStatus>("get_cloud_sync_status");
      setStatusMessage(s);
      setDeviceName(s.device_name);

      if (s.is_folder_valid) {
        const p = await invoke<PeerDeviceInfo[]>("get_sync_peer_devices");
        setPeers(p || []);
      } else {
        setPeers([]);
      }

      const ov = await invoke<CloudSavesOverview>("get_cloud_saves_overview");
      if (ov) setSavesOverview(ov);
    } catch (err: any) {
      console.warn("Failed to load cloud sync status:", err);
    } finally {
      setIsLoading(false);
    }
  };

  useEffect(() => {
    setRetentionCount(config?.cloud_save_retention_count ?? 5);
  }, [config?.cloud_save_retention_count]);

  const handleRetentionChange = (val: number) => {
    const clamped = Math.max(1, Math.min(50, Math.round(val || 5)));
    setRetentionCount(clamped);
    if (config && onSaveConfig) {
      onSaveConfig({ ...config, cloud_save_retention_count: clamped });
    }
  };

  useEffect(() => {
    loadStatusAndPeers();
    const unlisten = listen("cloud-sync-completed", () => {
      loadStatusAndPeers();
    });
    const unlistenSave = listen("save-backup-completed", () => {
      loadStatusAndPeers();
    });
    const unlistenGDriveOk = listen<{ email?: string }>("gdrive-auth-completed", (ev) => {
      setIsSigningInGDrive(false);
      loadStatusAndPeers();
      setFeedback({
        type: "success",
        text: `Signed in to Google Drive${ev.payload?.email ? ` as ${ev.payload.email}` : ""}. Click Sync Now to run your first sync.`,
      });
    });
    const unlistenGDriveErr = listen<{ error?: string }>("gdrive-auth-error", (ev) => {
      setIsSigningInGDrive(false);
      setFeedback({
        type: "error",
        text: ev.payload?.error || "Google Drive sign-in was cancelled or failed.",
      });
    });
    const unlistenGDriveProg = listen<{ phase: string; done: number; total: number }>(
      "gdrive-sync-progress",
      (ev) => {
        setSyncProgress(ev.payload);
      }
    );
    return () => {
      unlisten.then((fn) => fn());
      unlistenSave.then((fn) => fn());
      unlistenGDriveOk.then((fn) => fn());
      unlistenGDriveErr.then((fn) => fn());
      unlistenGDriveProg.then((fn) => fn());
    };
  }, []);

  const handleSelectProvider = async (nextProvider: CloudSyncProvider) => {
    if (nextProvider === activeProvider) return;
    setFeedback(null);
    try {
      const nextEnabled =
        nextProvider === "gdrive"
          ? Boolean(status?.gdrive_connected)
          : Boolean(status?.folder_path && status?.enabled);
      const updated = await invoke<CloudSyncStatus>("configure_cloud_sync", {
        provider: nextProvider,
        enabled: nextEnabled,
      });
      setStatusMessage(updated);
      if (updated.is_folder_valid) {
        const p = await invoke<PeerDeviceInfo[]>("get_sync_peer_devices");
        setPeers(p || []);
      } else {
        setPeers([]);
      }
    } catch (err: any) {
      setFeedback({
        type: "error",
        text: typeof err === "string" ? err : err.message || "Failed to switch sync provider",
      });
    }
  };

  const handleGoogleDriveSignIn = async () => {
    setIsSigningInGDrive(true);
    setFeedback(null);
    try {
      if (isAndroidPlatform()) {
        const prep = await invoke<{ auth_url: string; redirect_uri: string }>(
          "gdrive_prepare_android_oauth"
        );
        if (!prep?.auth_url) {
          throw new Error("Could not prepare Google sign-in URL");
        }
        if (window.openplayAPI?.openExternalOAuth) {
          await window.openplayAPI.openExternalOAuth(prep.auth_url);
          setFeedback({
            type: "info",
            text: "Finish signing in with Google in the browser tab to connect Drive.",
          });
        } else {
          throw new Error("Android external OAuth bridge unavailable");
        }
      } else {
        setFeedback({
          type: "info",
          text: "Browser opened — sign in with Google to connect OpenPlaySync.",
        });
        const updated = await invoke<CloudSyncStatus>("gdrive_sign_in_desktop");
        setStatusMessage(updated);
        setIsSigningInGDrive(false);
        await loadStatusAndPeers();
        setFeedback({
          type: "success",
          text: `Connected Google Drive${updated.gdrive_email ? ` (${updated.gdrive_email})` : ""}. Click Sync Now to sync your library.`,
        });
      }
    } catch (err: any) {
      setIsSigningInGDrive(false);
      setFeedback({
        type: "error",
        text: typeof err === "string" ? err : err.message || "Google Drive sign-in failed",
      });
    }
  };

  const handleGoogleDriveDisconnect = async () => {
    setFeedback(null);
    try {
      const updated = await invoke<CloudSyncStatus>("gdrive_disconnect");
      setStatusMessage(updated);
      setPeers([]);
      setFeedback({
        type: "info",
        text: "Signed out of Google Drive.",
      });
    } catch (err: any) {
      setFeedback({
        type: "error",
        text: typeof err === "string" ? err : err.message || "Failed to sign out of Google Drive",
      });
    }
  };

  const handleBrowseFolder = async () => {
    try {
      const selected = await invoke<string | null>("select_directory");
      if (selected) {
        setIsLoading(true);
        const updated = await invoke<CloudSyncStatus>("configure_cloud_sync", {
          folderPath: selected,
          enabled: true,
        });
        setStatusMessage(updated);
        const p = await invoke<PeerDeviceInfo[]>("get_sync_peer_devices");
        setPeers(p || []);
        setFeedback({
          type: "success",
          text: `Cloud sync folder set to: ${selected}`,
        });
      }
    } catch (err: any) {
      setFeedback({
        type: "error",
        text: typeof err === "string" ? err : err.message || "Failed to select folder",
      });
    } finally {
      setIsLoading(false);
    }
  };

  const handleToggleEnabled = async (enabled: boolean) => {
    if (activeProvider === "gdrive") {
      if (!status?.gdrive_connected && enabled) {
        handleGoogleDriveSignIn();
        return;
      }
    } else if (!status?.folder_path && enabled) {
      handleBrowseFolder();
      return;
    }

    setStatusMessage((prev) => (prev ? { ...prev, enabled } : prev));

    try {
      const updated = await invoke<CloudSyncStatus>("configure_cloud_sync", {
        provider: activeProvider,
        folderPath: activeProvider === "folder" ? status?.folder_path || null : null,
        enabled,
      });
      setStatusMessage(updated);
      setFeedback({
        type: "info",
        text: enabled ? "Cloud sync enabled." : "Cloud sync paused.",
      });
    } catch (err: any) {
      setFeedback({
        type: "error",
        text: typeof err === "string" ? err : err.message || "Failed to update sync state",
      });
    }
  };

  const handleToggleSyncScope = async (
    overrides: Partial<{
      syncSettings: boolean;
      syncExtensions: boolean;
      syncApiKeys: boolean;
    }>
  ) => {
    setStatusMessage((prev) =>
      prev
        ? {
            ...prev,
            sync_settings: overrides.syncSettings ?? prev.sync_settings,
            sync_extensions: overrides.syncExtensions ?? prev.sync_extensions,
            sync_api_keys: overrides.syncApiKeys ?? prev.sync_api_keys,
          }
        : prev
    );

    try {
      const updated = await invoke<CloudSyncStatus>("configure_cloud_sync", {
        folderPath: status?.folder_path || null,
        enabled: status?.enabled || false,
        syncSettings: overrides.syncSettings ?? (status?.sync_settings ?? true),
        syncExtensions: overrides.syncExtensions ?? (status?.sync_extensions ?? true),
        syncApiKeys: overrides.syncApiKeys ?? (status?.sync_api_keys ?? false),
      });
      setStatusMessage(updated);
    } catch (err: any) {
      setFeedback({
        type: "error",
        text: typeof err === "string" ? err : err.message || "Failed to update sync preferences",
      });
    }
  };

  const handleSaveDeviceName = async () => {
    if (!deviceName.trim()) return;
    setIsSavingName(true);
    try {
      await invoke("set_sync_device_name", { name: deviceName.trim() });
      await loadStatusAndPeers();
      setFeedback({
        type: "success",
        text: "Device name updated.",
      });
    } catch (err: any) {
      setFeedback({
        type: "error",
        text: typeof err === "string" ? err : err.message || "Failed to save device name",
      });
    } finally {
      setIsSavingName(false);
    }
  };

  const handleTriggerSync = async () => {
    setIsSyncing(true);
    setFeedback(null);
    try {
      const summary = await invoke<SyncSummary>("trigger_cloud_sync");
      await loadStatusAndPeers();
      if (onReloadGames) {
        await onReloadGames();
      }
      setFeedback({
        type: "success",
        text: summary.message,
      });
    } catch (err: any) {
      setFeedback({
        type: "error",
        text: typeof err === "string" ? err : err.message || "Cloud sync failed",
      });
    } finally {
      setIsSyncing(false);
      setSyncProgress(null);
    }
  };

  const formatIsoDate = (isoStr?: string | null) => {
    if (!isoStr) return "Never";
    try {
      const d = new Date(isoStr);
      return d.toLocaleString([], {
        month: "short",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
      });
    } catch {
      return isoStr;
    }
  };

  if (isLoading && !status) {
    return (
      <div className="py-12 flex flex-col items-center justify-center text-zinc-500 gap-2">
        <RefreshCw className="w-5 h-5 animate-spin text-sky-400" />
        <span className="text-xs">Loading cloud sync status...</span>
      </div>
    );
  }

  return (
    <div className="space-y-5">
      {/* Header card */}
      <div className="p-4 rounded-xl bg-white/[0.03] border border-white/10 relative overflow-hidden">
        <div className="flex flex-col sm:flex-row items-start sm:items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="p-2.5 rounded-xl bg-sky-500/10 border border-sky-500/20 text-sky-400">
              <Cloud className="w-5 h-5" />
            </div>
            <div>
              <h4 className="text-sm font-semibold text-white flex items-center gap-2">
                Offline-First Cloud Sync
                {status?.enabled && status?.is_folder_valid && (
                  <span className="px-2 py-0.5 rounded-full text-[10px] font-medium bg-emerald-500/10 text-emerald-400 border border-emerald-500/20">
                    Active
                  </span>
                )}
              </h4>
              <p className="text-xs text-zinc-400 mt-0.5">
                Multi-device synchronization via OneDrive, Syncthing, Dropbox, or a shared network folder.
              </p>
            </div>
          </div>

          <div className="flex items-center gap-3">
            <button
              type="button"
              role="switch"
              aria-checked={Boolean(status?.enabled)}
              onClick={() => handleToggleEnabled(!status?.enabled)}
              className="flex items-center gap-2 cursor-pointer py-1 px-1 rounded-lg"
            >
              <span className="text-xs text-zinc-400">
                {status?.enabled ? "Enabled" : "Disabled"}
              </span>
              <span
                className="relative inline-flex items-center w-10 h-5 rounded-full transition-colors shrink-0"
                style={{
                  backgroundColor: status?.enabled ? "#0ea5e9" : "rgba(255, 255, 255, 0.16)",
                }}
              >
                <span
                  className="inline-block w-4 h-4 rounded-full bg-white shadow transition-transform duration-150"
                  style={{
                    transform: status?.enabled ? "translateX(22px)" : "translateX(2px)",
                  }}
                />
              </span>
            </button>

            {status?.enabled && status?.is_folder_valid ? (
              <button
                onClick={handleTriggerSync}
                disabled={isSyncing}
                className="px-3 py-1.5 rounded-lg bg-sky-600 hover:bg-sky-500 text-white text-xs font-semibold flex items-center gap-1.5 transition-colors cursor-pointer shadow-sm disabled:opacity-50 whitespace-nowrap"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${isSyncing ? "animate-spin" : ""}`} />
                {isSyncing
                  ? syncProgress && syncProgress.total > 0
                    ? `${syncProgress.phase === "uploading" ? "Uploading" : "Downloading"} ${syncProgress.done}/${syncProgress.total}`
                    : syncProgress?.phase === "merging"
                    ? "Merging..."
                    : "Syncing..."
                  : "Sync Now"}
              </button>
            ) : status?.enabled && status?.folder_path && !status?.is_folder_valid ? (
              <button
                disabled
                title="Sync folder is unmounted or cannot be accessed on disk"
                className="px-3 py-1.5 rounded-lg bg-white/5 border border-amber-500/30 text-amber-300 text-xs font-medium flex items-center gap-1.5 cursor-not-allowed opacity-80"
              >
                <AlertCircle className="w-3.5 h-3.5 text-amber-400" />
                <span>Folder Unmounted</span>
              </button>
            ) : null}
          </div>
        </div>

        {status?.enabled && status?.folder_path && !status?.is_folder_valid && (
          <div className="mt-4 p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-amber-200 text-xs flex items-start gap-2.5">
            <AlertCircle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
            <div className="space-y-1">
              <div className="font-semibold text-amber-300 flex items-center gap-2">
                <span>Sync folder is unmounted or missing</span>
                <button
                  onClick={loadStatusAndPeers}
                  className="px-2 py-0.5 rounded text-[10px] font-bold bg-amber-400/20 hover:bg-amber-400/30 text-amber-200 border border-amber-400/40 transition-colors cursor-pointer inline-flex items-center gap-1"
                >
                  <RefreshCw className="w-2.5 h-2.5" />
                  <span>Retry Detection</span>
                </button>
              </div>
              <p className="text-[11px] text-amber-200/80 leading-relaxed font-mono break-all">
                {status.folder_path}
              </p>
              <p className="text-[11px] text-amber-200/70">
                Please mount your cloud storage (e.g. Google Drive, OneDrive, Syncthing) or click "Change" to point to a valid folder. Once mounted, OpenPlay will immediately reconnect with your other devices.
              </p>
            </div>
          </div>
        )}

        {feedback && (
          <div
            className={`mt-4 p-3 rounded-lg text-xs flex items-center gap-2 ${
              feedback.type === "success"
                ? "bg-emerald-500/10 text-emerald-400 border border-emerald-500/20"
                : feedback.type === "error"
                ? "bg-rose-500/10 text-rose-400 border border-rose-500/20"
                : "bg-sky-500/10 text-sky-400 border border-sky-500/20"
            }`}
          >
            {feedback.type === "success" ? (
              <CheckCircle2 className="w-4 h-4 shrink-0" />
            ) : feedback.type === "error" ? (
              <AlertCircle className="w-4 h-4 shrink-0" />
            ) : (
              <Info className="w-4 h-4 shrink-0" />
            )}
            <span>{feedback.text}</span>
          </div>
        )}
      </div>

      {/* Sync provider + folder/Google Drive and device name configuration */}
      <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
        {/* Sync Provider & Connection Card */}
        <div className="p-4 rounded-xl bg-white/[0.02] border border-white/5 space-y-3">
          <div className="flex items-center justify-between gap-2">
            <span className="text-xs font-medium text-white flex items-center gap-1.5">
              {activeProvider === "gdrive" ? (
                <Cloud className="w-4 h-4 text-sky-400" />
              ) : (
                <HardDrive className="w-4 h-4 text-zinc-400" />
              )}
              Sync Provider
            </span>
            <div className="flex items-center p-0.5 rounded-lg bg-black/40 border border-white/10 text-[11px]">
              <button
                type="button"
                onClick={() => handleSelectProvider("folder")}
                className={`px-2 py-1 rounded-md font-medium transition-colors cursor-pointer ${
                  activeProvider === "folder"
                    ? "bg-white/15 text-white"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                Local Folder
              </button>
              <button
                type="button"
                onClick={() => handleSelectProvider("gdrive")}
                className={`px-2 py-1 rounded-md font-medium transition-colors cursor-pointer ${
                  activeProvider === "gdrive"
                    ? "bg-sky-500/25 text-sky-200 border border-sky-400/30"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                Google Drive
              </button>
            </div>
          </div>

          {activeProvider === "gdrive" ? (
            <div className="space-y-2.5">
              {status?.gdrive_connected ? (
                <>
                  <div className="p-2.5 rounded-lg bg-black/40 border border-white/10 flex items-center justify-between gap-2">
                    <div className="min-w-0">
                      <div className="text-xs font-medium text-white truncate">
                        {status.gdrive_email || "Google Account"}
                      </div>
                      <div className="text-[10px] text-zinc-400 font-mono truncate">
                        My Drive / OpenPlaySync
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={handleGoogleDriveDisconnect}
                      className="px-2.5 py-1 rounded-md bg-white/5 hover:bg-rose-500/20 text-zinc-300 hover:text-rose-200 border border-white/10 text-[11px] font-medium flex items-center gap-1 cursor-pointer shrink-0 transition-colors"
                    >
                      <LogOut className="w-3 h-3" />
                      <span>Sign Out</span>
                    </button>
                  </div>
                  <p className="text-[11px] text-zinc-500">
                    Syncs directly to your own Google Drive folder (drive.file scope — OpenPlay only accesses files it creates).
                  </p>
                </>
              ) : (
                <>
                  <button
                    type="button"
                    onClick={handleGoogleDriveSignIn}
                    disabled={isSigningInGDrive}
                    className="w-full py-2 px-3 rounded-lg bg-sky-600 hover:bg-sky-500 text-white text-xs font-semibold flex items-center justify-center gap-2 transition-colors cursor-pointer disabled:opacity-60"
                  >
                    {isSigningInGDrive ? (
                      <RefreshCw className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <LogIn className="w-3.5 h-3.5" />
                    )}
                    <span>
                      {isSigningInGDrive ? "Waiting for Google Sign-In..." : "Sign in with Google Drive"}
                    </span>
                  </button>
                  <p className="text-[11px] text-zinc-500">
                    Sign in on PC and Android to sync your library, playtime, artwork, and saves directly via your own Google Drive — no extra sync apps needed.
                  </p>
                </>
              )}
            </div>
          ) : (
            <>
              <div className="flex items-center justify-between">
                <span className="text-[11px] text-zinc-400">Shared Folder Path</span>
                <button
                  type="button"
                  onClick={handleBrowseFolder}
                  className="text-xs text-sky-400 hover:text-sky-300 font-medium flex items-center gap-1 cursor-pointer transition-colors"
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                  {status?.folder_path ? "Change" : "Browse..."}
                </button>
              </div>

              <div className="p-2.5 rounded-lg bg-black/40 border border-white/5 text-[11px] text-zinc-400 truncate font-mono">
                {status?.folder_path || "No sync directory configured"}
              </div>

              <p className="text-[11px] text-zinc-500">
                Select a folder synced by your cloud provider (e.g. OneDrive, Syncthing, Dropbox, or a network NAS).
              </p>
            </>
          )}
        </div>

        {/* Device Identity */}
        <div className="p-4 rounded-xl bg-white/[0.02] border border-white/5 space-y-3">
          <span className="text-xs font-medium text-white flex items-center gap-1.5">
            <Laptop className="w-4 h-4 text-zinc-400" />
            This Device Identity
          </span>

          <div className="flex items-center gap-2">
            <input
              type="text"
              value={deviceName}
              onChange={(e) => setDeviceName(e.target.value)}
              placeholder="e.g. Desktop PC, Steam Deck"
              className="flex-1 px-3 py-1.5 rounded-lg bg-black/40 border border-white/10 text-xs text-white placeholder-zinc-500 focus:outline-none focus:border-sky-500"
            />
            <button
              onClick={handleSaveDeviceName}
              disabled={isSavingName || deviceName === status?.device_name}
              className="px-3 py-1.5 rounded-lg bg-white/10 hover:bg-white/15 text-white text-xs font-medium transition-colors cursor-pointer disabled:opacity-40"
            >
              {isSavingName ? "Saving..." : "Save"}
            </button>
          </div>

          <div className="flex items-center justify-between text-[11px] text-zinc-500">
            <span>Device ID: <span className="font-mono text-zinc-400">{status?.device_id.slice(0, 8)}...</span></span>
            <span>Last Synced: <span className="text-zinc-400">{formatIsoDate(status?.last_sync_time)}</span></span>
          </div>
        </div>
      </div>

      {/* Synced Data Scope */}
      <div className="p-4 rounded-xl bg-white/[0.02] border border-white/5 space-y-3">
        <div>
          <h5 className="text-xs font-semibold text-white flex items-center gap-1.5">
            <Sliders className="w-3.5 h-3.5 text-zinc-400" />
            Synced Data
          </h5>
          <p className="text-[11px] text-zinc-400 mt-0.5">
            Playtimes, last played dates, completion status, ratings, notes, and custom artwork always sync.
          </p>
        </div>

        <div className="divide-y divide-white/5">
          <button
            type="button"
            role="switch"
            aria-checked={status?.sync_settings ?? true}
            onClick={() => handleToggleSyncScope({ syncSettings: !(status?.sync_settings ?? true) })}
            className="w-full text-left py-2.5 first:pt-1 flex items-center justify-between gap-4 cursor-pointer"
          >
            <div className="min-w-0">
              <div className="text-xs font-medium text-white">Settings &amp; Appearance</div>
              <div className="text-[11px] text-zinc-500">
                Layout, theme preferences, filters, and app behavior.
              </div>
            </div>
            <span
              className="relative inline-flex items-center w-10 h-5 rounded-full transition-colors shrink-0"
              style={{
                backgroundColor: (status?.sync_settings ?? true) ? "#0ea5e9" : "rgba(255, 255, 255, 0.16)",
              }}
            >
              <span
                className="inline-block w-4 h-4 rounded-full bg-white shadow transition-transform duration-150"
                style={{
                  transform: (status?.sync_settings ?? true) ? "translateX(22px)" : "translateX(2px)",
                }}
              />
            </span>
          </button>

          <button
            type="button"
            role="switch"
            aria-checked={status?.sync_extensions ?? true}
            onClick={() => handleToggleSyncScope({ syncExtensions: !(status?.sync_extensions ?? true) })}
            className="w-full text-left py-2.5 flex items-center justify-between gap-4 cursor-pointer"
          >
            <div className="min-w-0">
              <div className="text-xs font-medium text-white">Themes &amp; Plugins</div>
              <div className="text-[11px] text-zinc-500">
                Installed theme and plugin packages, active states, and extension settings.
              </div>
            </div>
            <span
              className="relative inline-flex items-center w-10 h-5 rounded-full transition-colors shrink-0"
              style={{
                backgroundColor: (status?.sync_extensions ?? true) ? "#0ea5e9" : "rgba(255, 255, 255, 0.16)",
              }}
            >
              <span
                className="inline-block w-4 h-4 rounded-full bg-white shadow transition-transform duration-150"
                style={{
                  transform: (status?.sync_extensions ?? true) ? "translateX(22px)" : "translateX(2px)",
                }}
              />
            </span>
          </button>

          <button
            type="button"
            role="switch"
            aria-checked={status?.sync_api_keys ?? false}
            onClick={() => handleToggleSyncScope({ syncApiKeys: !(status?.sync_api_keys ?? false) })}
            className="w-full text-left py-2.5 flex items-center justify-between gap-4 cursor-pointer"
          >
            <div className="min-w-0">
              <div className="text-xs font-medium text-white">API Keys</div>
              <div className="text-[11px] text-zinc-500">
                SteamGridDB, IGDB, and RetroAchievements keys. Storefront logins stay local.
              </div>
            </div>
            <span
              className="relative inline-flex items-center w-10 h-5 rounded-full transition-colors shrink-0"
              style={{
                backgroundColor: (status?.sync_api_keys ?? false) ? "#0ea5e9" : "rgba(255, 255, 255, 0.16)",
              }}
            >
              <span
                className="inline-block w-4 h-4 rounded-full bg-white shadow transition-transform duration-150"
                style={{
                  transform: (status?.sync_api_keys ?? false) ? "translateX(22px)" : "translateX(2px)",
                }}
              />
            </span>
          </button>

          <div className="py-2.5 last:pb-0.5 flex items-center justify-between gap-4">
            <div className="min-w-0">
              <div className="text-xs font-medium text-white">Game Save Retention (Latest X)</div>
              <div className="text-[11px] text-zinc-500">
                Opt in per game from Save Manager.{" "}
                {savesOverview
                  ? `${savesOverview.opted_in_games} opted in · ${savesOverview.total_snapshots} snapshots (${formatFileSize(savesOverview.total_bytes)})`
                  : "Automatically keeps the newest snapshots per game."}
              </div>
            </div>
            <div className="shrink-0 flex items-center gap-2">
              <input
                type="number"
                min={1}
                max={50}
                value={retentionCount}
                onChange={(e) => handleRetentionChange(Number(e.target.value))}
                className="w-16 px-2.5 py-1 rounded-lg bg-black/40 border border-white/10 text-xs text-white text-center font-mono focus:outline-none focus:border-sky-500"
              />
            </div>
          </div>
        </div>
      </div>

      {/* Discovered Peer Devices Cluster */}
      <div className="p-4 rounded-xl bg-white/[0.02] border border-white/5 space-y-3">
        <div className="flex items-center justify-between">
          <div>
            <h5 className="text-xs font-semibold text-white flex items-center gap-1.5">
              <ArrowUpDown className="w-3.5 h-3.5 text-zinc-400" />
              Connected Peer Devices ({peers.length})
            </h5>
            <p className="text-[11px] text-zinc-400 mt-0.5">
              Devices writing to their own conflict-free state files in this shared folder.
            </p>
          </div>

          <button
            onClick={loadStatusAndPeers}
            className="p-1.5 rounded-lg text-zinc-400 hover:text-white hover:bg-white/5 transition-colors cursor-pointer"
            title="Refresh Devices"
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </button>
        </div>

        {peers.length === 0 ? (
          <div className="py-6 text-center text-xs text-zinc-500 bg-white/[0.01] rounded-lg border border-dashed border-white/5">
            {status?.folder_path
              ? "No peer devices found in this folder yet. Connect OpenPlay on another device pointing to this same folder!"
              : "Choose a sync folder to discover and link peer devices."}
          </div>
        ) : (
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            {peers.map((peer) => (
              <div
                key={peer.device_id}
                className={`p-3 rounded-xl border flex items-center justify-between transition-all ${
                  peer.is_current_device
                    ? "bg-sky-500/[0.06] border-sky-500/20 shadow-sm"
                    : "bg-white/[0.02] border-white/5 hover:border-white/10"
                }`}
              >
                <div className="flex items-center gap-2.5 min-w-0">
                  <div
                    className={`p-2 rounded-lg ${
                      peer.is_current_device
                        ? "bg-sky-500/20 text-sky-400"
                        : "bg-white/5 text-zinc-400"
                    }`}
                  >
                    <Laptop className="w-4 h-4" />
                  </div>
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span className="text-xs font-medium text-white truncate">
                        {peer.device_name}
                      </span>
                      {peer.is_current_device && (
                        <span className="px-1.5 py-0.2 rounded text-[9px] font-semibold bg-sky-500/20 text-sky-400">
                          This Device
                        </span>
                      )}
                    </div>
                    <span className="text-[10px] text-zinc-500 block truncate font-mono">
                      {peer.games_count} games &bull; {formatIsoDate(peer.last_active)}
                    </span>
                  </div>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Architecture & Offline-First Information */}
      <div className="p-3.5 rounded-xl bg-white/[0.01] border border-white/5 flex items-start gap-3">
        <Shield className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
        <div className="text-[11px] text-zinc-400 leading-relaxed">
          <span className="font-semibold text-zinc-300">Conflict-Free Distributed State: </span>
          Each device writes exclusively to its own state file in the sync folder. OpenPlay performs multi-leader
          CRDT playtime merging and Last-Write-Wins metadata synchronization without overwriting local install paths
          or requiring any third-party servers.
        </div>
      </div>
    </div>
  );
};
