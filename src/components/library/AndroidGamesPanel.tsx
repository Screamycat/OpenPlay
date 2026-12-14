import React, { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  AndroidInstalledApp,
  getAndroidBridge,
  listen,
} from "../../utils/ipc";
import { resolveImageSrc } from "../../utils/image";
import { Game } from "../../types/game";
import {
  Activity,
  CheckCircle2,
  Gamepad2,
  Loader2,
  Plus,
  RefreshCw,
  Search,
  ShieldCheck,
  Smartphone,
} from "lucide-react";

interface AndroidGamesPanelProps {
  onBatchAdded?: (games: Game[]) => void;
}

export const AndroidGamesPanel: React.FC<AndroidGamesPanelProps> = ({
  onBatchAdded,
}) => {
  const android = getAndroidBridge();

  const [apps, setApps] = useState<AndroidInstalledApp[]>([]);
  const [selectedPkgs, setSelectedPkgs] = useState<Record<string, boolean>>({});
  const [includeNonGames, setIncludeNonGames] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [isScanning, setIsScanning] = useState(false);
  const [isImporting, setIsImporting] = useState(false);
  const [feedback, setFeedback] = useState<{ type: "success" | "error"; text: string } | null>(null);

  const [hasUsageAccess, setHasUsageAccess] = useState<boolean>(false);
  const [usageJustEnabled, setUsageJustEnabled] = useState<boolean>(false);

  const refreshSystemStatus = async () => {
    if (!android) return;
    try {
      const usageOk = await android.hasUsageAccess().catch(() => false);
      setHasUsageAccess((prev) => {
        if (!prev && usageOk) {
          setUsageJustEnabled(true);
        }
        return Boolean(usageOk);
      });
    } catch {}
  };

  useEffect(() => {
    refreshSystemStatus();
    const onFocus = () => refreshSystemStatus();
    const onVisibility = () => {
      if (!document.hidden) refreshSystemStatus();
    };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisibility);

    let unlistenResume: (() => void) | null = null;
    listen<{ hasUsageAccess?: boolean }>("android-activity-resumed", (event) => {
      if (typeof event.payload?.hasUsageAccess === "boolean") {
        const granted = event.payload.hasUsageAccess;
        setHasUsageAccess((prev) => {
          if (!prev && granted) setUsageJustEnabled(true);
          return granted;
        });
      }
      refreshSystemStatus();
    })
      .then((fn) => {
        unlistenResume = fn;
      })
      .catch(() => {});

    return () => {
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibility);
      unlistenResume?.();
    };
  }, []);

  const handleScanApps = async (showAll = includeNonGames) => {
    if (!android) return;
    setIsScanning(true);
    setFeedback(null);
    try {
      const list = await android.listInstalledApps(showAll);
      setApps(list || []);
      const nextSel: Record<string, boolean> = {};
      for (const item of list || []) {
        if (item.isGame) {
          nextSel[item.packageName] = true;
        }
      }
      setSelectedPkgs(nextSel);
      if (!list || list.length === 0) {
        setFeedback({
          type: "error",
          text: showAll
            ? "No launchable apps found."
            : "No games flagged by Android found. Toggle 'Show all apps' to pick ports like Balatro or Silksong.",
        });
      }
    } catch (err: any) {
      setFeedback({
        type: "error",
        text: typeof err === "string" ? err : err?.message || "Failed to scan Android apps",
      });
    } finally {
      setIsScanning(false);
    }
  };

  const filteredApps = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return apps;
    return apps.filter(
      (a) =>
        a.label.toLowerCase().includes(q) || a.packageName.toLowerCase().includes(q)
    );
  }, [apps, searchQuery]);

  const selectedCount = useMemo(
    () => apps.filter((a) => selectedPkgs[a.packageName]).length,
    [apps, selectedPkgs]
  );

  const handleImportSelected = async () => {
    const toImport = apps
      .filter((a) => selectedPkgs[a.packageName])
      .map((a) => ({
        packageName: a.packageName,
        label: a.label,
        iconPath: a.iconPath || null,
      }));
    if (toImport.length === 0) return;

    setIsImporting(true);
    setFeedback(null);
    try {
      const imported = await invoke<Game[]>("import_android_apps", { apps: toImport });
      setFeedback({
        type: "success",
        text: `Imported ${imported?.length ?? toImport.length} Android title(s) into OpenPlay.`,
      });
      onBatchAdded?.(imported || []);
    } catch (err: any) {
      setFeedback({
        type: "error",
        text: typeof err === "string" ? err : err?.message || "Import failed",
      });
    } finally {
      setIsImporting(false);
    }
  };

  if (!android) return null;

  return (
    <div className="space-y-4 text-zinc-200">
      {/* Header */}
      <div>
        <h3 className="text-base font-bold text-white flex items-center space-x-2">
          <span className="p-1.5 rounded-xl theme-accent-subtle-bg theme-accent-text border theme-accent-subtle-border">
            <Smartphone className="w-4 h-4" />
          </span>
          <span>Android Games & Playtime Tracking</span>
        </h3>
        <p className="text-xs text-zinc-400 mt-1">
          Import native Android games &amp; ports into your Android library and enable foreground playtime tracking.
        </p>
      </div>

      {/* Usage Access Card */}
      <div className="p-3.5 rounded-xl bg-[#12141f] border border-white/10 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        <div className="space-y-1 min-w-0">
          <div className="flex items-center gap-2">
            <Activity className="w-4 h-4 text-sky-400 shrink-0" />
            <span className="text-xs font-bold text-white">Playtime Tracking</span>
            {hasUsageAccess ? (
              <span className="px-2 py-0.5 rounded-full bg-emerald-500/15 border border-emerald-500/30 text-emerald-300 text-[10px] font-bold inline-flex items-center gap-1">
                <ShieldCheck className="w-3 h-3" />
                Active
              </span>
            ) : (
              <span className="px-2 py-0.5 rounded-full bg-amber-500/15 border border-amber-500/30 text-amber-300 text-[10px] font-bold">
                Fallback Mode
              </span>
            )}
          </div>
          <p className="text-[11px] text-zinc-400 leading-relaxed">
            {hasUsageAccess
              ? usageJustEnabled
                ? "Permission granted! Foreground playtime tracking is now active across APKs, emulators, and PC runners."
                : "Usage Access is enabled. OpenPlay tracks exact foreground session time and syncs it to PC."
              : "Grant Android Usage Access for exact foreground playtime across APKs, emulators, and PC runners."}
          </p>
        </div>
        {hasUsageAccess ? (
          <div className="flex items-center gap-1.5 text-[11px] font-semibold text-emerald-300 shrink-0">
            <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
            <span>Active</span>
          </div>
        ) : (
          <button
            type="button"
            onClick={() => android.openUsageAccessSettings()}
            className="w-fit px-3 py-1.5 rounded-lg theme-accent-btn text-white text-[11px] font-bold cursor-pointer shrink-0"
          >
            Grant Usage Access
          </button>
        )}
      </div>

      {/* Native Android APK Scanner */}
      <div className="p-3.5 rounded-xl bg-[#12141f] border border-white/10 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={isScanning}
              onClick={() => handleScanApps(includeNonGames)}
              className="px-3.5 py-2 rounded-xl theme-accent-btn text-white text-xs font-bold flex items-center gap-1.5 cursor-pointer disabled:opacity-60"
            >
              {isScanning ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <RefreshCw className="w-3.5 h-3.5" />
              )}
              <span>{isScanning ? "Scanning..." : "Scan Installed Android Games"}</span>
            </button>

            <button
              type="button"
              onClick={() => {
                const next = !includeNonGames;
                setIncludeNonGames(next);
                handleScanApps(next);
              }}
              className={`px-2.5 py-1.5 rounded-lg border text-[11px] font-semibold cursor-pointer transition-colors ${
                includeNonGames
                  ? "bg-white/15 border-white/30 text-white"
                  : "bg-white/5 border-white/10 text-zinc-400 hover:text-white"
              }`}
            >
              {includeNonGames ? "Showing All Apps" : "Show All Apps (Ports)"}
            </button>
          </div>

          {selectedCount > 0 && (
            <button
              type="button"
              disabled={isImporting}
              onClick={handleImportSelected}
              className="px-3.5 py-2 rounded-xl bg-emerald-500 hover:bg-emerald-400 text-slate-950 text-xs font-extrabold flex items-center gap-1.5 cursor-pointer disabled:opacity-60"
            >
              {isImporting ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Plus className="w-3.5 h-3.5" />
              )}
              <span>Import Selected ({selectedCount})</span>
            </button>
          )}
        </div>

        {feedback && (
          <div
            className={`px-3 py-2 rounded-lg text-xs border flex items-center gap-2 ${
              feedback.type === "success"
                ? "bg-emerald-500/10 border-emerald-500/30 text-emerald-300"
                : "bg-rose-500/10 border-rose-500/30 text-rose-300"
            }`}
          >
            {feedback.type === "success" && <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />}
            <span>{feedback.text}</span>
          </div>
        )}

        {apps.length > 0 && (
          <div className="space-y-2">
            <div className="relative">
              <Search className="w-3.5 h-3.5 text-zinc-400 absolute left-3 top-1/2 -translate-y-1/2" />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Filter Android apps by name or package..."
                className="w-full bg-black/40 border border-white/10 rounded-lg pl-8 pr-3 py-1.5 text-xs text-white placeholder-zinc-500 focus:outline-none focus:border-white/30"
              />
            </div>

            <div className="max-h-56 overflow-y-auto space-y-1 pr-1">
              {filteredApps.map((app) => {
                const checked = Boolean(selectedPkgs[app.packageName]);
                return (
                  <button
                    key={app.packageName}
                    type="button"
                    onClick={() =>
                      setSelectedPkgs((prev) => ({
                        ...prev,
                        [app.packageName]: !prev[app.packageName],
                      }))
                    }
                    className={`w-full flex items-center justify-between gap-2.5 px-2.5 py-2 rounded-xl border text-left transition-colors cursor-pointer ${
                      checked
                        ? "theme-accent-subtle-bg border-[var(--app-accent-color)]/50 text-white"
                        : "bg-white/[0.03] border-white/5 hover:bg-white/[0.07] text-zinc-300"
                    }`}
                  >
                    <div className="flex items-center gap-2.5 min-w-0">
                      <div
                        className={`w-4 h-4 rounded border flex items-center justify-center shrink-0 ${
                          checked
                            ? "theme-accent-bg border-transparent text-white"
                            : "border-white/25 bg-black/30"
                        }`}
                      >
                        {checked && <span className="text-[10px] font-black leading-none">✓</span>}
                      </div>
                      {app.iconPath ? (
                        <img
                          src={resolveImageSrc(app.iconPath)}
                          alt=""
                          className="w-7 h-7 rounded-lg object-cover shrink-0"
                        />
                      ) : (
                        <div className="w-7 h-7 rounded-lg bg-white/10 flex items-center justify-center shrink-0">
                          <Gamepad2 className="w-4 h-4 text-zinc-400" />
                        </div>
                      )}
                      <div className="min-w-0">
                        <div className="text-xs font-bold truncate">{app.label}</div>
                        <div className="text-[10px] font-mono text-zinc-500 truncate">
                          {app.packageName}
                        </div>
                      </div>
                    </div>

                    {app.isGame && (
                      <span className="px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 text-[9px] font-bold uppercase shrink-0">
                        Game
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
