import { GameAction } from "../types/game";
import { isAndroidPlatform } from "./ipc";

export type PlayActionOs = "android" | "linux" | "windows" | "macos";

export function getCurrentPlayActionOs(): PlayActionOs {
  if (isAndroidPlatform()) return "android";
  if (typeof navigator !== "undefined") {
    const plat = (navigator.platform || navigator.userAgent || "").toLowerCase();
    if (plat.includes("win")) return "windows";
    if (plat.includes("mac")) return "macos";
  }
  return "linux";
}

/**
 * Infers which OS a Play Action targets if `action.platform` wasn't explicitly set
 * (e.g., `android://` targets Android, `C:\` / `.exe` targets Windows, `/storage/` targets Android).
 */
export function inferPlayActionOs(action: GameAction): PlayActionOs | null {
  const explicit = (action.platform || "").trim().toLowerCase();
  if (explicit === "android" || explicit === "linux" || explicit === "windows" || explicit === "macos") {
    return explicit;
  }
  const p = (action.path || "").trim();
  const low = p.toLowerCase();
  if (low.startsWith("android://") || low.startsWith("/storage/")) {
    return "android";
  }
  if (/^[a-z]:\\/i.test(p)) {
    return "windows";
  }
  return null;
}

/**
 * Filters a game's Play Actions to those compatible with the current device OS,
 * so Linux native binaries and Android PeanutsNative/BananaNative actions can coexist
 * cleanly on the same cloud-synced game without cluttering the other device.
 */
export function filterPlayActionsForCurrentOs(actions?: GameAction[]): GameAction[] {
  if (!actions || actions.length === 0) return [];
  const currentOs = getCurrentPlayActionOs();
  return actions.filter((act) => {
    const targetOs = inferPlayActionOs(act);
    return !targetOs || targetOs === currentOs;
  });
}

/**
 * Resolves the primary Play Action for the current OS (if any).
 */
export function getPrimaryPlayActionForCurrentOs(actions?: GameAction[]): GameAction | undefined {
  const compatible = filterPlayActionsForCurrentOs(actions);
  return compatible.find((a) => a.is_primary);
}
