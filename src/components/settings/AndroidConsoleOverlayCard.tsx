import React, { useCallback, useEffect, useState } from "react";
import { CheckCircle2, Tv, Sliders, Sparkles } from "lucide-react";
import { listen } from "@tauri-apps/api/event";
import {
  AndroidOverlayConfig,
  AndroidOverlayStatus,
  getAndroidBridge,
  isAndroidPlatform,
} from "../../utils/ipc";

export const AndroidConsoleOverlayCard: React.FC = () => {
  const [status, setStatus] = useState<AndroidOverlayStatus | null>(null);
  const [saving, setSaving] = useState(false);

  const refreshStatus = useCallback(async () => {
    const android = getAndroidBridge();
    if (!android?.getOverlayStatus) return;
    try {
      const next = await android.getOverlayStatus();
      if (next) setStatus(next);
    } catch {
      // Ignore transient bridge errors
    }
  }, []);

  useEffect(() => {
    if (!isAndroidPlatform()) return;
    refreshStatus();

    let active = true;
    let unlistenResume: (() => void) | undefined;
    listen("android-activity-resumed", () => {
      if (active) refreshStatus();
    })
      .then((fn) => {
        if (active) unlistenResume = fn;
        else fn();
      })
      .catch(() => {});

    return () => {
      active = false;
      if (unlistenResume) unlistenResume();
    };
  }, [refreshStatus]);

  if (!isAndroidPlatform()) return null;

  const android = getAndroidBridge();
  const cfg: AndroidOverlayConfig = status?.config ?? {
    autoLaunchOnDock: true,
    dockDimTopScreen: true,
    dockOledOffBottomScreen: true,
    hotkeyCombo: "guide",
    accentColorHex: "#8B5CF6",
  };

  const updateConfig = async (partial: Partial<AndroidOverlayConfig>) => {
    if (!android?.saveOverlayConfig) return;
    setSaving(true);
    try {
      const updated = await android.saveOverlayConfig(partial);
      setStatus((prev) => (prev ? { ...prev, config: updated } : prev));
    } finally {
      setSaving(false);
    }
  };

  const isServiceActive = Boolean(status?.isAccessibilityEnabled);

  return (
    <div className="space-y-3 bg-white/[0.02] border border-white/5 rounded-xl p-4">
      <div className="flex items-center justify-between gap-3">
        <div className="space-y-0.5">
          <div className="font-semibold text-zinc-100 flex items-center gap-1.5">
            <Tv className="w-3.5 h-3.5 theme-accent-text" />
            <span>Global Side Menu &amp; Docked TV</span>
          </div>
          <div className="text-[11px] text-zinc-500">
            In-game slide-over controls, Virtual Mouse, and automatic HDMI TV switching.
          </div>
        </div>
        {isServiceActive && (
          <button
            type="button"
            onClick={() => android?.toggleGlobalOverlay?.()}
            className="shrink-0 inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/10 hover:bg-white/15 border border-white/10 text-[11px] font-semibold text-white transition-colors cursor-pointer"
          >
            <Sparkles className="w-3 h-3 theme-accent-text" />
            <span>Preview Menu</span>
          </button>
        )}
      </div>

      {/* Permissions Checklist */}
      <div className="space-y-2 pt-1 border-t border-white/5">
        <div className="flex items-center justify-between gap-3 py-1">
          <div className="space-y-0.5">
            <div className="text-xs font-medium text-zinc-200">Overlay Permission</div>
            <div className="text-[11px] text-zinc-500">Display the side menu and cursor over games.</div>
          </div>
          {status?.hasOverlayPermission ? (
            <span className="inline-flex items-center gap-1 text-[11px] font-semibold text-emerald-400">
              <CheckCircle2 className="w-3.5 h-3.5" />
              <span>Allowed</span>
            </span>
          ) : (
            <button
              type="button"
              onClick={() => android?.openOverlayPermissionSettings?.()}
              className="px-3 py-1 rounded-lg bg-white/10 hover:bg-white/15 border border-white/15 text-[11px] font-semibold text-white cursor-pointer"
            >
              Grant
            </button>
          )}
        </div>

        <div className="flex items-center justify-between gap-3 py-1">
          <div className="space-y-0.5">
            <div className="text-xs font-medium text-zinc-200">Global Hotkey Service</div>
            <div className="text-[11px] text-zinc-500">
              Enable <span className="text-zinc-300">OpenPlay Console Overlay</span> in Accessibility for controller chords &amp; Virtual Mouse.
            </div>
          </div>
          {isServiceActive ? (
            <span className="inline-flex items-center gap-1 text-[11px] font-semibold text-emerald-400">
              <CheckCircle2 className="w-3.5 h-3.5" />
              <span>Active</span>
            </span>
          ) : (
            <button
              type="button"
              onClick={() => android?.openAccessibilitySettings?.()}
              className="px-3 py-1 rounded-lg theme-accent-soft-bg theme-accent-border border text-[11px] font-semibold text-white cursor-pointer"
            >
              Enable
            </button>
          )}
        </div>

        <div className="flex items-center justify-between gap-3 py-1">
          <div className="space-y-0.5">
            <div className="text-xs font-medium text-zinc-200">Brightness Control</div>
            <div className="text-[11px] text-zinc-500">Optional: dim handheld screen backlight while docked on TV.</div>
          </div>
          {status?.hasWriteSettings ? (
            <span className="inline-flex items-center gap-1 text-[11px] font-semibold text-emerald-400">
              <CheckCircle2 className="w-3.5 h-3.5" />
              <span>Allowed</span>
            </span>
          ) : (
            <button
              type="button"
              onClick={() => android?.openWriteSettings?.()}
              className="px-3 py-1 rounded-lg bg-white/10 hover:bg-white/15 border border-white/15 text-[11px] font-semibold text-white cursor-pointer"
            >
              Grant
            </button>
          )}
        </div>
      </div>

      {/* Hotkey Combo */}
      <div className="flex items-center justify-between gap-4 pt-2 border-t border-white/5">
        <div className="space-y-0.5">
          <div className="text-xs font-semibold text-zinc-200 flex items-center gap-1.5">
            <Sliders className="w-3.5 h-3.5 text-zinc-400" />
            <span>Side Menu Hotkey</span>
          </div>
          <div className="text-[11px] text-zinc-500">
            Controller button or combo to open and close the global side menu.
          </div>
        </div>
        <select
          disabled={saving}
          value={cfg.hotkeyCombo}
          onChange={(e) => updateConfig({ hotkeyCombo: e.target.value })}
          className="px-3 py-1.5 rounded-xl bg-black/40 border border-white/15 text-xs text-white focus:outline-none cursor-pointer"
        >
          <option value="guide">Guide Button</option>
          <option value="select_start">Select + Start</option>
          <option value="l1_r1_start">L1 + R1 + Start</option>
          <option value="l3_r3">L3 + R3</option>
        </select>
      </div>

      {/* Docked TV Toggles */}
      <div className="space-y-2.5 pt-2 border-t border-white/5">
        <label className="flex items-center justify-between cursor-pointer group">
          <div className="space-y-0.5 pr-4">
            <div className="text-xs font-semibold text-zinc-200 group-hover:text-white transition-colors">
              Auto-Launch Console Mode on HDMI Dock
            </div>
            <div className="text-[11px] text-zinc-500">
              Launch fullscreen Console Mode when plugged into a TV and return to handheld mode on undock.
            </div>
          </div>
          <input
            type="checkbox"
            disabled={saving}
            checked={cfg.autoLaunchOnDock}
            onChange={(e) => updateConfig({ autoLaunchOnDock: e.target.checked })}
            className="w-4 h-4 rounded bg-zinc-800 border-zinc-700 text-white accent-white cursor-pointer"
          />
        </label>

        <label className="flex items-center justify-between cursor-pointer group">
          <div className="space-y-0.5 pr-4">
            <div className="text-xs font-semibold text-zinc-200 group-hover:text-white transition-colors">
              Dim Handheld Screens While Docked
            </div>
            <div className="text-[11px] text-zinc-500">
              Lower handheld backlight on both screens without affecting TV output, restoring brightness on undock.
            </div>
          </div>
          <input
            type="checkbox"
            disabled={saving}
            checked={cfg.dockDimTopScreen}
            onChange={(e) => updateConfig({ dockDimTopScreen: e.target.checked })}
            className="w-4 h-4 rounded bg-zinc-800 border-zinc-700 text-white accent-white cursor-pointer"
          />
        </label>
      </div>
    </div>
  );
};
