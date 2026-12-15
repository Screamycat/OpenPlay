// OpenPlay Universal IPC Bridge (Electron <-> Tauri <-> Browser fallback)

export interface DisplayInfo {
  id: string;
  outputName?: string;
  label: string;
  width: number;
  height: number;
  logicalWidth?: number;
  logicalHeight?: number;
  scaleFactor?: number;
  x: number;
  y: number;
  isPrimary: boolean;
  isDisabled?: boolean;
}

export interface AudioOutputInfo {
  id: string;
  label: string;
  isDefault: boolean;
}

export interface WindowControls {
  minimize: () => Promise<void>;
  restore: () => Promise<void>;
  toggleMaximize: () => Promise<void>;
  maximize: () => Promise<void>;
  isMaximized: () => Promise<boolean>;
  setFullscreen: (enabled: boolean, displayId?: string) => Promise<boolean>;
  isFullscreen: () => Promise<boolean>;
  getDisplays: () => Promise<DisplayInfo[]>;
  getAudioOutputs: () => Promise<AudioOutputInfo[]>;
  setAudioOutput: (sinkId?: string) => Promise<boolean>;
  restoreAudioOutput: () => Promise<void>;
  onResized: (handler: () => void) => Promise<() => void>;
  close: () => Promise<void>;
  startDragging: () => Promise<void>;
}

export interface AndroidInstalledApp {
  packageName: string;
  label: string;
  isGame: boolean;
  isEmulator: boolean;
  isSteamRunner: boolean;
  iconPath?: string | null;
  versionName?: string;
}

export interface AndroidInstalledEmulator {
  id: string;
  name: string;
  packageName: string;
  executablePath: string;
  emulatorType: "retroarch" | "standalone" | string;
  platforms: string[];
  iconPath?: string | null;
}

export interface AndroidInstalledSteamRunner {
  id: string;
  name: string;
  packageName: string;
  description: string;
  iconPath?: string | null;
}

export interface AndroidLaunchResult {
  ok: boolean;
  packageName?: string;
  error?: string;
}

export interface AndroidOverlayConfig {
  autoLaunchOnDock: boolean;
  dockDimTopScreen: boolean;
  dockOledOffBottomScreen: boolean;
  hotkeyCombo: "select_start" | "l1_r1_start" | "l3_r3" | string;
  accentColorHex: string;
}

export interface AndroidOverlayStatus {
  hasOverlayPermission: boolean;
  isAccessibilityEnabled: boolean;
  hasWriteSettings: boolean;
  isDocked: boolean;
  hasSecondaryDisplay: boolean;
  pendingEnterConsoleMode?: boolean;
  config: AndroidOverlayConfig;
}

export interface AndroidBridgeAPI {
  listInstalledApps: (includeNonGames?: boolean) => Promise<AndroidInstalledApp[]>;
  listInstalledEmulators: () => Promise<AndroidInstalledEmulator[]>;
  listInstalledSteamRunners: () => Promise<AndroidInstalledSteamRunner[]>;
  launchNativeApp: (gameId: string, packageName: string) => Promise<AndroidLaunchResult>;
  launchEmulatorRom: (
    gameId: string,
    emulatorPackage: string,
    romPath: string,
    coreName?: string
  ) => Promise<AndroidLaunchResult>;
  launchSteamRunner: (
    gameId: string,
    runnerPackage: string,
    steamAppId?: string,
    gameTitle?: string,
    store?: string,
    launchArgs?: string
  ) => Promise<AndroidLaunchResult>;
  hasUsageAccess: () => Promise<boolean>;
  openUsageAccessSettings: () => Promise<void>;
  hasAllFilesAccess: () => Promise<boolean>;
  openAllFilesAccessSettings: () => Promise<void>;
  listStorageVolumes?: () => Promise<Array<{ name: string; path: string; kind: string }>>;
  updateSecondaryDisplay?: (payload: {
    title: string;
    backgroundUrl: string;
    logoUrl: string;
    coverUrl: string;
    isConsoleMode: boolean;
    consoleStage?: string;
    accentColorHex?: string;
    enabled: boolean;
    oledOff?: boolean;
  }) => Promise<void>;
  getOverlayStatus?: () => Promise<AndroidOverlayStatus>;
  saveOverlayConfig?: (partial: Partial<AndroidOverlayConfig>) => Promise<AndroidOverlayConfig>;
  openOverlayPermissionSettings?: () => Promise<void>;
  openAccessibilitySettings?: () => Promise<void>;
  openWriteSettings?: () => Promise<void>;
  toggleGlobalOverlay?: () => Promise<void>;
}

declare global {
  interface Window {
    openplayAPI?: {
      platform?: "desktop" | "android";
      osPlatform?: string;
      invoke: (command: string, args?: any) => Promise<any>;
      listen: (event: string, callback: (eventData: { payload: any }) => void) => () => void;
      convertFileSrc: (filePath: string) => string;
      setZoomFactor?: (factor: number) => void;
      getZoomFactor?: () => number;
      minimize: () => Promise<void>;
      restore?: () => Promise<void>;
      maximize: () => Promise<boolean>;
      close: () => Promise<void>;
      isMaximized: () => Promise<boolean>;
      setFullscreen?: (enabled: boolean, displayId?: string) => Promise<boolean>;
      isFullscreen?: () => Promise<boolean>;
      getDisplays?: () => Promise<DisplayInfo[]>;
      getAudioOutputs?: () => Promise<AudioOutputInfo[]>;
      setAudioOutput?: (sinkId?: string) => Promise<boolean>;
      restoreAudioOutput?: () => Promise<void>;
      openExternalOAuth?: (url: string) => Promise<void>;
      android?: AndroidBridgeAPI;
    };
    __TAURI_INTERNALS__?: any;
  }
}

export function isAndroidPlatform(): boolean {
  return typeof window !== "undefined" && window.openplayAPI?.platform === "android";
}

export function getOsPlatform(): string {
  if (typeof window !== "undefined" && window.openplayAPI?.osPlatform) {
    return window.openplayAPI.osPlatform;
  }
  if (typeof navigator !== "undefined") {
    const plat = (navigator as any).userAgentData?.platform || navigator.platform || "";
    const ua = navigator.userAgent || "";
    if (/win/i.test(plat) || /windows/i.test(ua)) return "win32";
    if (/mac/i.test(plat) || /macintosh/i.test(ua)) return "darwin";
    if (/android/i.test(ua)) return "android";
  }
  return "linux";
}

export function setUiZoomFactor(factor: number): void {
  if (typeof window === "undefined" || isAndroidPlatform()) return;
  const clamped = Math.max(0.5, Math.min(2.0, Number.isFinite(factor) ? factor : 1.0));
  if (window.openplayAPI?.setZoomFactor) {
    window.openplayAPI.setZoomFactor(clamped);
  }
}

export function getUiZoomFactor(): number {
  if (typeof window === "undefined" || isAndroidPlatform()) return 1.0;
  if (window.openplayAPI?.getZoomFactor) {
    const factor = window.openplayAPI.getZoomFactor();
    return Number.isFinite(factor) && factor > 0 ? factor : 1.0;
  }
  return 1.0;
}

export function getAndroidBridge(): AndroidBridgeAPI | null {
  if (typeof window === "undefined") return null;
  return window.openplayAPI?.android ?? null;
}

export type FilePickerCommand =
  | "select_file"
  | "select_directory"
  | "select_multiple_files";

type FilePickerInterceptorFn = (
  command: FilePickerCommand,
  args?: Record<string, any>
) => Promise<any> | null;

let filePickerInterceptor: FilePickerInterceptorFn | null = null;

export function setControllerFilePickerInterceptor(
  fn: FilePickerInterceptorFn | null
) {
  filePickerInterceptor = fn;
}

/**
 * Invokes an IPC command on the backend.
 * Routes directly to Electron's openplay-core daemon supervisor via window.openplayAPI,
 * or falls back to Tauri's native IPC if running inside Tauri.
 */
export async function invoke<T = any>(command: string, args?: Record<string, any>): Promise<T> {
  if (
    filePickerInterceptor &&
    (command === "select_file" ||
      command === "select_directory" ||
      command === "select_multiple_files")
  ) {
    const intercepted = filePickerInterceptor(command, args);
    if (intercepted) {
      return intercepted as Promise<T>;
    }
  }

  if (typeof window !== "undefined" && window.openplayAPI?.invoke) {
    return window.openplayAPI.invoke(command, args) as Promise<T>;
  }

  // Fallback to Tauri if running in Tauri runtime
  if (typeof window !== "undefined" && window.__TAURI_INTERNALS__) {
    const tauriCore = await import("@tauri-apps/api/core");
    return tauriCore.invoke<T>(command, args);
  }

  console.warn(`[IPC] No native bridge available for '${command}'. Returning null.`);
  return null as unknown as T;
}

export type UnlistenFn = () => void;

/**
 * Listens for backend push events (scans, achievements, sync, themes, OAuth detection).
 */
export async function listen<T = any>(
  event: string,
  callback: (eventData: { payload: T }) => void
): Promise<UnlistenFn> {
  if (typeof window !== "undefined" && window.openplayAPI?.listen) {
    const unlisten = window.openplayAPI.listen(event, callback as any);
    return unlisten;
  }

  // Fallback to Tauri
  if (typeof window !== "undefined" && window.__TAURI_INTERNALS__) {
    const tauriEvent = await import("@tauri-apps/api/event");
    return tauriEvent.listen<T>(event, callback as any);
  }

  return () => {};
}

/**
 * Converts a local filesystem path to a hardware-accelerated streaming URL (openplay://file/...)
 */
export function convertFileSrc(filePath: string): string {
  if (!filePath) return "";

  if (
    filePath.startsWith("http://") ||
    filePath.startsWith("https://") ||
    filePath.startsWith("data:") ||
    filePath.startsWith("blob:") ||
    filePath.startsWith("asset:") ||
    filePath.startsWith("openplay://")
  ) {
    return filePath;
  }

  if (typeof window !== "undefined" && window.openplayAPI?.convertFileSrc) {
    return window.openplayAPI.convertFileSrc(filePath);
  }

  const withoutVerbatim = filePath.replace(/^\\\\\?\\/, "");
  const normalized = withoutVerbatim.replace(/\\/g, "/");
  const leading = normalized.startsWith("/") ? normalized : "/" + normalized;
  const encoded = encodeURI(leading).replace(/#/g, "%23").replace(/\?/g, "%3F");
  return `openplay://file${encoded}`;
}

/**
 * Native frameless window controls
 */
export function getCurrentWindow(): WindowControls {
  return {
    minimize: async () => {
      if (typeof window !== "undefined" && window.openplayAPI?.minimize) {
        await window.openplayAPI.minimize();
      }
    },
    restore: async () => {
      if (typeof window !== "undefined" && window.openplayAPI?.restore) {
        await window.openplayAPI.restore();
      }
    },
    toggleMaximize: async () => {
      if (typeof window !== "undefined" && window.openplayAPI?.maximize) {
        await window.openplayAPI.maximize();
      }
    },
    maximize: async () => {
      if (typeof window !== "undefined" && window.openplayAPI?.maximize) {
        await window.openplayAPI.maximize();
      }
    },
    isMaximized: async () => {
      if (typeof window !== "undefined" && window.openplayAPI?.isMaximized) {
        return await window.openplayAPI.isMaximized();
      }
      return false;
    },
    setFullscreen: async (enabled: boolean, displayId?: string) => {
      if (typeof window !== "undefined" && window.openplayAPI?.setFullscreen) {
        return await window.openplayAPI.setFullscreen(enabled, displayId);
      }
      try {
        if (enabled && !document.fullscreenElement) {
          await document.documentElement.requestFullscreen();
          return true;
        } else if (!enabled && document.fullscreenElement) {
          await document.exitFullscreen();
          return false;
        }
      } catch {}
      return enabled;
    },
    isFullscreen: async () => {
      if (typeof window !== "undefined" && window.openplayAPI?.isFullscreen) {
        return await window.openplayAPI.isFullscreen();
      }
      return Boolean(typeof document !== "undefined" && document.fullscreenElement);
    },
    getDisplays: async () => {
      if (typeof window !== "undefined" && window.openplayAPI?.getDisplays) {
        return await window.openplayAPI.getDisplays();
      }
      return [];
    },
    getAudioOutputs: async () => {
      if (typeof window !== "undefined" && window.openplayAPI?.getAudioOutputs) {
        return await window.openplayAPI.getAudioOutputs();
      }
      return [];
    },
    setAudioOutput: async (sinkId?: string) => {
      if (typeof window !== "undefined" && window.openplayAPI?.setAudioOutput) {
        return await window.openplayAPI.setAudioOutput(sinkId);
      }
      return false;
    },
    restoreAudioOutput: async () => {
      if (typeof window !== "undefined" && window.openplayAPI?.restoreAudioOutput) {
        await window.openplayAPI.restoreAudioOutput();
      }
    },
    onResized: async (handler: () => void) => {
      if (typeof window !== "undefined") {
        window.addEventListener("resize", handler);
        return () => window.removeEventListener("resize", handler);
      }
      return () => {};
    },
    close: async () => {
      if (typeof window !== "undefined" && window.openplayAPI?.close) {
        await window.openplayAPI.close();
      }
    },
    startDragging: async () => {
      // In Electron frameless windows, dragging is handled natively by CSS:
      // -webkit-app-region: drag;
    },
  };
}

/**
 * Returns the current application version.
 */
export async function getVersion(): Promise<string> {
  try {
    const ver = await invoke<string>("get_app_version");
    return ver || "0.1.4";
  } catch {
    return "0.1.4";
  }
}

/**
 * Opens an external URL or local path using the system default handler.
 */
export async function openUrl(url: string): Promise<void> {
  if (!url) return;
  if (url.startsWith("file://")) {
    const rawPath = decodeURIComponent(url.replace(/^file:\/\/\/?/, "/"));
    await invoke("open_in_explorer", { path: rawPath });
    return;
  }
  await invoke("open_external_url", { url });
}

export async function openPath(path: string): Promise<void> {
  if (!path) return;
  await invoke("open_in_explorer", { path });
}
