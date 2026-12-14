import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  AndroidInstalledSteamRunner,
  getAndroidBridge,
} from "../../utils/ipc";
import { resolveImageSrc } from "../../utils/image";
import {
  CheckCircle2,
  FolderOpen,
  Gamepad2,
  Loader2,
  RefreshCw,
  Trash2,
} from "lucide-react";

interface DetectedSteamDir {
  path: string;
  runner: string;
  manifestCount: number;
}

interface AndroidSteamInfo {
  detectedDirs: DetectedSteamDir[];
  customDirs: string[];
  totalInstalled: number;
}

interface AndroidSteamRunnerCardProps {
  onGamesChanged?: () => void;
}

export const AndroidSteamRunnerCard: React.FC<AndroidSteamRunnerCardProps> = ({
  onGamesChanged,
}) => {
  const android = getAndroidBridge();
  const [runners, setRunners] = useState<AndroidInstalledSteamRunner[]>([]);
  const [preferredRunner, setPreferredRunner] = useState<string>(
    () => localStorage.getItem("openplay_android_steam_runner") || ""
  );
  const [steamInfo, setSteamInfo] = useState<AndroidSteamInfo | null>(null);
  const [isScanning, setIsScanning] = useState(false);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  const loadState = async () => {
    if (!android) return;
    try {
      const [foundRunners, info] = await Promise.all([
        android.listInstalledSteamRunners().catch(() => []),
        invoke<AndroidSteamInfo>("get_android_steam_info").catch(() => null),
      ]);
      setRunners(foundRunners || []);
      if (foundRunners && foundRunners.length > 0) {
        setPreferredRunner((prev) => {
          if (prev && foundRunners.some((r) => r.packageName === prev)) {
            return prev;
          }
          const first = foundRunners[0].packageName;
          try {
            localStorage.setItem("openplay_android_steam_runner", first);
          } catch {}
          return first;
        });
      }
      if (info) setSteamInfo(info);
    } catch {}
  };

  useEffect(() => {
    loadState();
  }, []);

  const handleSelectRunner = (pkg: string) => {
    setPreferredRunner(pkg);
    try {
      localStorage.setItem("openplay_android_steam_runner", pkg);
    } catch {}
  };

  const handleRescanLocal = async () => {
    setIsScanning(true);
    setStatusMsg(null);
    try {
      const res = await invoke<{ installed?: number; count?: number }>(
        "scan_steam_library"
      );
      await loadState();
      onGamesChanged?.();
      const count = res?.installed ?? res?.count ?? 0;
      setStatusMsg(
        count > 0
          ? `Found ${count} installed Steam game${count === 1 ? "" : "s"} on this device.`
          : "No installed Steam manifests found yet."
      );
    } catch (err: any) {
      setStatusMsg(
        typeof err === "string"
          ? err
          : err?.message || "No local Steam manifests detected."
      );
    } finally {
      setIsScanning(false);
    }
  };

  const handleAddCustomFolder = async () => {
    try {
      const dir = await invoke<string | null>("select_directory");
      if (!dir) return;
      setIsScanning(true);
      setStatusMsg(null);
      await invoke("add_android_steam_folder", { path: dir });
      await loadState();
      onGamesChanged?.();
      setStatusMsg("Added Steam library folder and updated installed games.");
    } catch (err: any) {
      setStatusMsg(
        typeof err === "string" ? err : err?.message || "Could not add folder."
      );
    } finally {
      setIsScanning(false);
    }
  };

  const handleRemoveCustomFolder = async (path: string) => {
    try {
      await invoke("remove_android_steam_folder", { path });
      await loadState();
      onGamesChanged?.();
    } catch {}
  };

  return (
    <div className="theme-surface-card rounded-xl p-4 space-y-4">
      <div className="flex items-center justify-between gap-2">
        <div>
          <div className="text-[11px] uppercase font-bold text-slate-400 tracking-wider flex items-center space-x-1.5">
            <Gamepad2 className="w-3.5 h-3.5 text-sky-400" />
            <span>Android Steam Runner</span>
          </div>
          <p className="text-[11px] text-slate-400 mt-0.5">
            Installed games inside DroidDeck / BanaNative appear directly under Steam and launch via your chosen runner.
          </p>
        </div>
        {steamInfo && steamInfo.totalInstalled > 0 && (
          <span className="text-[10px] font-bold px-2 py-0.5 rounded-full bg-emerald-500/15 text-emerald-300 border border-emerald-500/30 shrink-0">
            {steamInfo.totalInstalled} Installed
          </span>
        )}
      </div>

      {/* Runner selector */}
      {runners.length > 0 ? (
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
          {runners.map((r) => {
            const active = preferredRunner === r.packageName;
            return (
              <button
                key={r.packageName}
                type="button"
                onClick={() => handleSelectRunner(r.packageName)}
                className={`p-2.5 rounded-xl border text-left transition-all flex items-center space-x-2.5 cursor-pointer ${
                  active
                    ? "theme-accent-subtle-bg border-[var(--app-accent-color)] text-white"
                    : "bg-black/25 border-white/10 text-zinc-300 hover:bg-white/[0.04]"
                }`}
              >
                {r.iconPath ? (
                  <img
                    src={resolveImageSrc(r.iconPath)}
                    alt=""
                    className="w-7 h-7 rounded-lg object-contain shrink-0"
                  />
                ) : (
                  <div className="w-7 h-7 rounded-lg bg-white/5 flex items-center justify-center shrink-0">
                    <Gamepad2 className="w-4 h-4 text-sky-400" />
                  </div>
                )}
                <div className="min-w-0 flex-1">
                  <div className="text-xs font-bold truncate">{r.name}</div>
                  <div className="text-[10px] text-zinc-400 truncate">
                    {r.description}
                  </div>
                </div>
                {active && (
                  <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
                )}
              </button>
            );
          })}
        </div>
      ) : (
        <div className="p-2.5 rounded-lg bg-black/25 border border-white/10 text-[11px] text-slate-400">
          No Android Steam runner detected (DroidDeck, BanaNative / GameNative, GameHub, Winlator).
        </div>
      )}

      {/* Detected local Steam library folders */}
      <div className="space-y-2">
        <div className="flex items-center justify-between">
          <span className="text-[10px] uppercase font-bold text-slate-400 tracking-wider">
            Detected Steam Folders
          </span>
          <div className="flex items-center space-x-2">
            <button
              type="button"
              onClick={handleAddCustomFolder}
              disabled={isScanning}
              className="px-2.5 py-1 rounded-lg bg-white/5 hover:bg-white/10 border border-white/10 text-[11px] text-slate-200 flex items-center space-x-1 cursor-pointer"
            >
              <FolderOpen className="w-3 h-3" />
              <span>Add Folder</span>
            </button>
            <button
              type="button"
              onClick={handleRescanLocal}
              disabled={isScanning}
              className="px-2.5 py-1 rounded-lg bg-sky-500/20 hover:bg-sky-500/30 border border-sky-400/30 text-[11px] font-semibold text-sky-200 flex items-center space-x-1 cursor-pointer"
            >
              {isScanning ? (
                <Loader2 className="w-3 h-3 animate-spin" />
              ) : (
                <RefreshCw className="w-3 h-3" />
              )}
              <span>Scan Now</span>
            </button>
          </div>
        </div>

        {steamInfo && steamInfo.detectedDirs.length > 0 ? (
          <div className="space-y-1.5">
            {steamInfo.detectedDirs.map((d) => {
              const isCustom = steamInfo.customDirs.some(
                (c) => c.replace(/\/+$/, "") === d.path.replace(/\/+$/, "")
              );
              return (
                <div
                  key={d.path}
                  className="px-2.5 py-2 rounded-lg bg-black/30 border border-white/10 flex items-center justify-between gap-2"
                >
                  <div className="min-w-0">
                    <div className="text-xs font-semibold text-white flex items-center space-x-2">
                      <span>{d.runner}</span>
                      <span className="text-[10px] font-mono text-emerald-300">
                        {d.manifestCount} game{d.manifestCount === 1 ? "" : "s"}
                      </span>
                    </div>
                    <div className="text-[10px] font-mono text-slate-400 truncate">
                      {d.path}
                    </div>
                  </div>
                  {isCustom && (
                    <button
                      type="button"
                      onClick={() => handleRemoveCustomFolder(d.path)}
                      className="p-1 rounded-md text-slate-400 hover:text-rose-300 hover:bg-rose-500/15 cursor-pointer shrink-0"
                      title="Remove custom folder"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        ) : (
          <div className="p-2.5 rounded-lg bg-black/25 border border-white/10 text-[11px] text-slate-400">
            No Steam library folder found automatically. Use <strong>Add Folder</strong> to point to your runner&apos;s <code className="text-slate-300">steam</code> or <code className="text-slate-300">steamapps</code> directory.
          </div>
        )}

        {statusMsg && (
          <div className="text-[11px] text-emerald-300 flex items-center space-x-1.5 pt-0.5">
            <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
            <span>{statusMsg}</span>
          </div>
        )}
      </div>
    </div>
  );
};
