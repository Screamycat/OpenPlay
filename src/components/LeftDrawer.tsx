import React, { useState, useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import {
  X,
  Library,
  Settings,
  RefreshCw,
  Sparkles,
  ChevronRight,
  Layers,
  Loader2,
  HardDrive,
  Palette,
  Blocks,
  Tv,
  Trophy,
} from "lucide-react";
import { ConnectedLibraryItem } from "../types/backup";
import { PlatformIcon } from "./icons/PlatformIcons";

interface LeftDrawerProps {
  isOpen: boolean;
  onClose: () => void;
  onEnterConsoleMode?: () => void;
  onOpenLibraryManager: () => void;
  onOpenThemes?: () => void;
  onOpenPlugins?: () => void;
  onOpenAchievementHub?: () => void;
  hunterLevel?: number;
  onOpenSettings: (tab?: string) => void;
  gameCount?: number;
  onRefreshAll: () => void;
  onRefreshAllLibraries: () => void;
  onRefreshAllMetadata: () => void;
  onRefreshInstalledMetadata: () => void;
  onRefreshLibrary: (provider: string) => void;
  isSyncingMetadata?: boolean;
  isScanning?: boolean;
  isFullRefreshing?: boolean;
}

export const LeftDrawer: React.FC<LeftDrawerProps> = ({
  isOpen,
  onClose,
  onEnterConsoleMode,
  onOpenLibraryManager,
  onOpenThemes,
  onOpenPlugins,
  onOpenAchievementHub,
  hunterLevel,
  onOpenSettings,
  onRefreshAll,
  onRefreshAllLibraries,
  onRefreshAllMetadata,
  onRefreshInstalledMetadata,
  onRefreshLibrary,
  isSyncingMetadata = false,
  isScanning = false,
  isFullRefreshing = false,
}) => {
  const [isRefreshHovered, setIsRefreshHovered] = useState(false);
  const [isRefreshExpanded, setIsRefreshExpanded] = useState(false);
  const [connectedLibs, setConnectedLibs] = useState<ConnectedLibraryItem[]>([]);
  const [appVersion, setAppVersion] = useState("0.1.4");
  const hoverTimeoutRef = useRef<number | null>(null);
  const drawerRef = useRef<HTMLElement | null>(null);
  const refreshContainerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    getVersion()
      .then((ver) => setAppVersion(ver))
      .catch(() => setAppVersion("0.1.4"));
  }, []);

  useEffect(() => {
    if (isOpen) {
      invoke<ConnectedLibraryItem[]>("get_connected_libraries")
        .then((items) => setConnectedLibs(items || []))
        .catch((err) => console.warn("Failed to load connected libraries:", err));
    } else {
      if (hoverTimeoutRef.current) clearTimeout(hoverTimeoutRef.current);
      setIsRefreshHovered(false);
      setIsRefreshExpanded(false);
    }
  }, [isOpen]);

  // Auto-open Refresh flyout when controller focus lands on Refresh, and auto-close when focus moves to another main drawer item
  useEffect(() => {
    const drawerEl = drawerRef.current;
    if (!drawerEl || !isOpen) return;

    const handleGamepadFocus = (e: Event) => {
      const target = e.target as HTMLElement | null;
      if (!target) return;
      if (refreshContainerRef.current?.contains(target)) {
        setIsRefreshExpanded(true);
      } else {
        setIsRefreshExpanded(false);
        setIsRefreshHovered(false);
      }
    };

    drawerEl.addEventListener("gamepadfocus", handleGamepadFocus);
    return () => {
      drawerEl.removeEventListener("gamepadfocus", handleGamepadFocus);
    };
  }, [isOpen]);

  const handleMouseEnterRefresh = () => {
    if (hoverTimeoutRef.current) clearTimeout(hoverTimeoutRef.current);
    setIsRefreshHovered(true);
  };

  const handleMouseLeaveRefresh = () => {
    hoverTimeoutRef.current = window.setTimeout(() => {
      setIsRefreshHovered(false);
    }, 250);
  };

  const isFlyoutVisible = isOpen && (isRefreshHovered || isRefreshExpanded);

  return (
    <>
      {/* Backdrop */}
      <div
        onClick={onClose}
        className={`fixed inset-0 z-40 theme-modal-backdrop transition-opacity duration-200 ${
          isOpen ? "opacity-100 pointer-events-auto" : "opacity-0 pointer-events-none"
        }`}
      />

      {/* Sliding Drawer Container: Smoked Neutral Dark Glass */}
      <aside
        ref={drawerRef}
        data-theme-part="drawer"
        data-gamepad-zone={isOpen ? "left-drawer" : undefined}
        className={`fixed top-0 left-0 bottom-0 w-64 theme-panel-surface backdrop-blur-2xl border-r border-white/10 z-50 flex flex-col shadow-[0_20px_60px_rgba(0,0,0,0.85)] transition-transform duration-250 ease-out select-none ${
          isOpen ? "translate-x-0" : "-translate-x-full"
        }`}
      >
        {/* Header */}
        <div className="h-14 px-4 border-b border-white/10 flex items-center justify-between bg-white/[0.03] backdrop-blur-sm shrink-0">
          <div className="flex items-center space-x-2.5">
            <img
              src="/OpenPlayIcon.svg"
              alt="OpenPlay"
              className="w-5 h-5 openplay-icon-white"
            />
            <span className="font-extrabold text-sm text-white tracking-wide">
              OpenPlay
            </span>
          </div>

          <button
            onClick={onClose}
            data-gamepad-close="true"
            className="w-7 h-7 rounded-full bg-white/5 hover:bg-white/15 text-zinc-400 hover:text-white flex items-center justify-center transition-colors cursor-pointer border border-white/5"
          >
            <X className="w-4 h-4 text-zinc-400" />
          </button>
        </div>

        {/* Navigation Items */}
        <div data-theme-part="drawer-menu" className="flex-1 min-h-0 overflow-y-auto lg:overflow-visible p-3 space-y-1.5 text-xs">
          {/* Achievements Hub (Portrait mobile quick access) */}
          {onOpenAchievementHub && (
            <button
              onClick={() => {
                onClose();
                onOpenAchievementHub();
              }}
              className="sm:hidden w-full flex items-center space-x-3 px-3 py-2.5 rounded-xl bg-amber-400/10 hover:bg-amber-400/15 text-amber-200 border border-amber-400/25 font-semibold transition-all shadow-sm cursor-pointer group"
            >
              <Trophy className="w-4 h-4 text-amber-400 shrink-0" />
              <div className="text-left flex-1 min-w-0">
                <div className="text-amber-100">Achievements Hub</div>
                <div className="text-[10px] text-amber-300/70 font-normal truncate">
                  Trophies & Hunter Level
                </div>
              </div>
              <span className="text-[10px] px-1.5 py-0.5 rounded bg-amber-400/15 border border-amber-400/30 text-amber-300 font-bold">
                Lv {hunterLevel || 1}
              </span>
            </button>
          )}

          {/* Library Button */}
          <button
            onClick={() => {
              onClose();
              onOpenLibraryManager();
            }}
            className="w-full flex items-center space-x-3 px-3 py-2.5 rounded-xl bg-white/[0.04] hover:bg-white/[0.08] text-zinc-200 hover:text-white border border-white/10 font-semibold transition-all shadow-sm cursor-pointer group"
          >
            <Library className="w-4 h-4 text-zinc-400 group-hover:text-white shrink-0 transition-colors" />
            <div className="text-left flex-1 min-w-0">
              <div className="text-zinc-100">Library Manager</div>
              <div className="text-[10px] text-zinc-500 font-normal truncate">
                Steam, Epic, GOG & Emulators
              </div>
            </div>
          </button>

          {/* Themes Button */}
          <button
            onClick={() => {
              onClose();
              if (onOpenThemes) onOpenThemes();
            }}
            className="w-full flex items-center space-x-3 px-3 py-2.5 rounded-xl bg-white/[0.04] hover:bg-white/[0.08] text-zinc-200 hover:text-white border border-white/10 font-semibold transition-all shadow-sm cursor-pointer group"
          >
            <Palette className="w-4 h-4 text-zinc-400 group-hover:text-white shrink-0 transition-colors" />
            <div className="text-left flex-1 min-w-0">
              <div className="text-zinc-100">Themes</div>
              <div className="text-[10px] text-zinc-500 font-normal truncate">
                Visual styles & UI layouts
              </div>
            </div>
          </button>

          {/* Plugins Button */}
          <button
            onClick={() => {
              onClose();
              if (onOpenPlugins) onOpenPlugins();
            }}
            className="w-full flex items-center space-x-3 px-3 py-2.5 rounded-xl bg-white/[0.04] hover:bg-white/[0.08] text-zinc-200 hover:text-white border border-white/10 font-semibold transition-all shadow-sm cursor-pointer group"
          >
            <Blocks className="w-4 h-4 text-zinc-400 group-hover:text-white shrink-0 transition-colors" />
            <div className="text-left flex-1 min-w-0">
              <div className="text-zinc-100">Plugins</div>
              <div className="text-[10px] text-zinc-500 font-normal truncate">
                Extensions & feature add-ons
              </div>
            </div>
          </button>

          {/* Console Mode Button */}
          {onEnterConsoleMode && (
            <button
              onClick={() => {
                onClose();
                onEnterConsoleMode();
              }}
              className="w-full flex items-center space-x-3 px-3 py-2.5 rounded-xl bg-white/[0.04] hover:bg-white/[0.08] text-zinc-200 hover:text-white border border-white/10 font-semibold transition-all shadow-sm cursor-pointer group"
            >
              <Tv className="w-4 h-4 text-zinc-400 group-hover:text-white shrink-0 transition-colors" />
              <div className="text-left flex-1 min-w-0">
                <div className="text-zinc-100">Console Mode</div>
                <div className="text-[10px] text-zinc-500 font-normal truncate">
                  Fullscreen TV & Controller UI
                </div>
              </div>
              <kbd className="text-[10px] px-1.5 py-0.5 rounded bg-black/40 border border-white/10 text-zinc-400 font-mono">
                F12
              </kbd>
            </button>
          )}

          {/* Refresh Menu Item with Hover Flyout */}
          <div
            ref={refreshContainerRef}
            className="relative"
            onMouseEnter={handleMouseEnterRefresh}
            onMouseLeave={handleMouseLeaveRefresh}
          >
            <button
              data-gamepad-submenu-trigger="true"
              onClick={() => setIsRefreshExpanded((prev) => !prev)}
              className={`w-full flex items-center justify-between px-3 py-2.5 rounded-xl transition-all font-medium cursor-pointer group ${
                isFlyoutVisible
                  ? "bg-white/10 text-white shadow-sm border border-white/15"
                  : "text-zinc-300 hover:text-white hover:bg-white/[0.05]"
              }`}
            >
              <div className="flex items-center space-x-3">
                {isScanning || isSyncingMetadata ? (
                  <Loader2 className="w-4 h-4 text-white animate-spin shrink-0" />
                ) : (
                  <RefreshCw className="w-4 h-4 text-zinc-400 group-hover:text-white shrink-0 transition-colors" />
                )}
                <div className="text-left">
                  <span>Refresh</span>
                  {(isScanning || isSyncingMetadata) && (
                    <span className="text-[10px] text-zinc-400 block leading-none">
                      Syncing...
                    </span>
                  )}
                </div>
              </div>
              <ChevronRight
                className={`w-3.5 h-3.5 text-zinc-500 transition-transform duration-200 ${
                  isFlyoutVisible ? "rotate-90 lg:rotate-0 lg:translate-x-0.5 text-white" : "group-hover:text-zinc-300"
                }`}
              />
            </button>

            {/* Submenu: Inline scrollable accordion on compact screens (< lg), original side flyout on desktop (>= lg) */}
            {isFlyoutVisible && (
              <div
                data-gamepad-submenu="true"
                className="mt-1.5 lg:mt-0 lg:absolute lg:left-full lg:top-0 lg:ml-2 w-full lg:w-72 theme-panel-surface backdrop-blur-2xl border border-white/10 rounded-2xl shadow-[0_16px_48px_rgba(0,0,0,0.8)] p-2 lg:p-2.5 z-50 flex flex-col space-y-1 text-zinc-200 animate-in fade-in lg:slide-in-from-left-2 duration-150"
              >
                <div className="px-2.5 py-1 text-[10px] font-bold uppercase tracking-wider text-zinc-500 flex items-center justify-between">
                  <span>Refresh Options</span>
                  {(isScanning || isSyncingMetadata || isFullRefreshing) && (
                    <Loader2 className="w-3 h-3 text-white animate-spin" />
                  )}
                </div>

                {/* 1. Refresh All (Libraries + Metadata) */}
                <button
                  onClick={() => {
                    onClose();
                    onRefreshAll();
                  }}
                  className="w-full text-left p-2.5 rounded-xl theme-accent-subtle-bg border border-[var(--app-accent-color)]/30 hover:border-[var(--app-accent-color)]/50 transition-all group flex items-start space-x-2.5 cursor-pointer"
                >
                  <Sparkles className="w-4 h-4 theme-accent-text group-hover:opacity-90 mt-0.5 shrink-0 transition-colors" />
                  <div>
                    <div className="font-semibold text-xs text-zinc-100 group-hover:text-white flex items-center space-x-1.5">
                      <span>Refresh All</span>
                      <span className="text-[9px] px-1.5 py-0.2 rounded theme-accent-pill font-mono font-bold">ALL</span>
                    </div>
                    <div className="text-[10px] text-zinc-400 leading-tight mt-0.5">
                      Refreshes all libraries and updates missing metadata across your collection
                    </div>
                  </div>
                </button>

                {/* 2. Refresh All libraries */}
                <button
                  onClick={() => {
                    onClose();
                    onRefreshAllLibraries();
                  }}
                  className="w-full text-left p-2.5 rounded-xl hover:bg-white/10 transition-colors group flex items-start space-x-2.5 cursor-pointer border border-transparent hover:border-white/10"
                >
                  <RefreshCw className="w-4 h-4 text-zinc-400 group-hover:text-white mt-0.5 shrink-0 transition-colors" />
                  <div>
                    <div className="font-semibold text-xs text-zinc-200 group-hover:text-white">
                      Refresh All libraries
                    </div>
                    <div className="text-[10px] text-zinc-400 leading-tight mt-0.5">
                      Fetches games from all connected libraries (Steam, Epic)
                    </div>
                  </div>
                </button>

                {/* 3. Refresh All Metadata */}
                <button
                  onClick={() => {
                    onClose();
                    onRefreshAllMetadata();
                  }}
                  className="w-full text-left p-2.5 rounded-xl hover:bg-white/10 transition-colors group flex items-start space-x-2.5 cursor-pointer border border-transparent hover:border-white/10"
                >
                  <Layers className="w-4 h-4 text-zinc-400 group-hover:text-white mt-0.5 shrink-0 transition-colors" />
                  <div>
                    <div className="font-semibold text-xs text-zinc-200 group-hover:text-white">
                      Refresh All Metadata
                    </div>
                    <div className="text-[10px] text-zinc-400 leading-tight mt-0.5">
                      Fetches metadata for all games in library (only replaces empty fields from native stores)
                    </div>
                  </div>
                </button>

                {/* 4. Refresh Installed Metadata */}
                <button
                  onClick={() => {
                    onClose();
                    onRefreshInstalledMetadata();
                  }}
                  className="w-full text-left p-2.5 rounded-xl hover:bg-white/10 transition-colors group flex items-start space-x-2.5 cursor-pointer border border-transparent hover:border-white/10"
                >
                  <HardDrive className="w-4 h-4 text-zinc-400 group-hover:text-white mt-0.5 shrink-0 transition-colors" />
                  <div>
                    <div className="font-semibold text-xs text-zinc-200 group-hover:text-white">
                      Refresh Installed Metadata
                    </div>
                    <div className="text-[10px] text-zinc-400 leading-tight mt-0.5">
                      Fetches metadata for installed games in library (only replaces empty fields from native stores)
                    </div>
                  </div>
                </button>

                <div className="h-px bg-white/10 my-1" />

                {/* 3. Refresh individual connected library (Option A: Categorized) */}
                <div className="px-2.5 pt-1 text-[10px] font-bold uppercase tracking-wider text-zinc-500 flex items-center justify-between">
                  <span>Connected Libraries</span>
                  <Layers className="w-3 h-3 text-zinc-500" />
                </div>

                {/* Subcategory: Stores */}
                {connectedLibs.some((l) => l.category === "store") && (
                  <div className="space-y-0.5">
                    <div className="px-2.5 pt-1 text-[9px] font-bold uppercase tracking-wider text-zinc-500">
                      Stores
                    </div>
                    {connectedLibs
                      .filter((l) => l.category === "store")
                      .map((lib) => (
                        <button
                          key={lib.id}
                          onClick={() => {
                            onClose();
                            onRefreshLibrary(lib.id);
                          }}
                          className="w-full text-left px-2.5 py-1.5 rounded-xl hover:bg-white/10 transition-colors flex items-center justify-between text-xs text-zinc-300 hover:text-white cursor-pointer group border border-transparent hover:border-white/10"
                        >
                          <div className="flex items-center space-x-2.5">
                            <PlatformIcon platform={lib.id} className="w-4 h-4 shrink-0" />
                            <span className="font-medium truncate max-w-[130px]">{lib.name}</span>
                          </div>
                          <span className="text-[10px] text-zinc-500 group-hover:text-zinc-300 font-mono">
                            Scan
                          </span>
                        </button>
                      ))}
                  </div>
                )}

                {/* Subcategory: Consoles & Retro */}
                {connectedLibs.some((l) => l.category === "emulation") && (
                  <div className="space-y-0.5 pt-1">
                    <div className="px-2.5 pt-1 text-[9px] font-bold uppercase tracking-wider text-zinc-500">
                      Consoles & Retro
                    </div>
                    {connectedLibs
                      .filter((l) => l.category === "emulation")
                      .map((lib) => (
                        <button
                          key={lib.id}
                          onClick={() => {
                            onClose();
                            onRefreshLibrary(lib.id);
                          }}
                          className="w-full text-left px-2.5 py-1.5 rounded-xl hover:bg-white/10 transition-colors flex items-center justify-between text-xs text-zinc-300 hover:text-white cursor-pointer group border border-transparent hover:border-white/10"
                        >
                          <div className="flex items-center space-x-2.5">
                            <PlatformIcon
                              platform={lib.id === "retroachievements" ? "retroachievements" : lib.name}
                              className="w-4 h-4 shrink-0"
                            />
                            <span className="font-medium truncate max-w-[130px]">{lib.name}</span>
                          </div>
                          <span className="text-[10px] text-zinc-500 group-hover:text-zinc-300 font-mono">
                            Scan
                          </span>
                        </button>
                      ))}
                  </div>
                )}
              </div>
            )}
          </div>

          {/* Settings Button */}
          <button
            onClick={() => {
              onClose();
              onOpenSettings();
            }}
            className="w-full flex items-center space-x-3 px-3 py-2.5 rounded-xl text-zinc-300 hover:text-white hover:bg-white/[0.05] transition-all font-medium cursor-pointer group"
          >
            <Settings className="w-4 h-4 text-zinc-400 group-hover:text-white shrink-0 transition-colors" />
            <span>Settings</span>
          </button>
        </div>

        {/* Footer */}
        <div className="mt-auto p-4 border-t border-white/10 bg-white/[0.02] backdrop-blur-sm text-[11px] text-zinc-500 flex justify-between items-center">
          <span>OpenPlay v{appVersion}</span>
        </div>
      </aside>
    </>
  );
};
