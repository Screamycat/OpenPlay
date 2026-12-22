import React, { useState, useEffect, useRef, useMemo } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Game } from "../types/game";
import {
  filterPlayActionsForCurrentOs,
  getPrimaryPlayActionForCurrentOs,
} from "../utils/playActions";
import { GameSaveState } from "../types/saves";
import { resolveImageSrc, resolveGridCoverSrc, getStaticFallbackCover, formatPlaytime, formatFileSize, isVideoSrc } from "../utils/image";
import { SteamDescription } from "./SteamDescription";
import { HowLongToBeatWidget } from "./HowLongToBeatWidget";
import { SteamGridDBModal } from "./SteamGridDBModal";
import { TrailerModal, getYouTubeEmbedUrl } from "./TrailerModal";
import { VideoPlayer } from "./VideoPlayer";
import { AchievementsTab } from "./AchievementsTab";
import { AchievementsQuickWidget } from "./AchievementsQuickWidget";
import { NewsArticleModal, SteamNewsItem } from "./NewsArticleModal";
import {
  Play,
  Download,
  Cloud,
  ExternalLink,
  Sparkles,
  Loader2,
  Calendar,
  Clock,
  User,
  Building,
  HardDrive,
  MoreHorizontal,
  Settings,
  Award,
  Tag,
  ShieldAlert,
  Star,
  Newspaper,
  Film,
  Plus,
  Square,
  RefreshCw,
  Trash2,
  ChevronDown,
  ChevronLeft,
  Crown,
  ShieldCheck,
  Target,
  Flame,
  CircleDot,
  Puzzle,
} from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { getEffectiveCompletionStatus, shouldPromptBeatenModal } from "../utils/completionStatus";
import { resolveAchievementTargetGame } from "../utils/merger";
import { formatReleaseYear, formatLastPlayed } from "../utils/date";
import { StoryBeatenModal } from "./StoryBeatenModal";
import { PlatformIcon } from "./icons/PlatformIcons";
import { useGamepad } from "../contexts/GamepadContext";
import { ControllerGlyph } from "./gamepad/ControllerGlyph";
import { pluginRuntime } from "../utils/pluginRuntime";

export interface GamePlatformBadge {
  id: string;
  gameId: string;
  title: string;
  label: string;
  icon: React.ReactNode;
  isInstalled: boolean;
  gameInstance: Game;
}

function createBadgeForGame(g: Game): GamePlatformBadge {
  const src = (g.source || "").toLowerCase().trim();
  if (src === "steam") {
    return {
      id: "steam",
      gameId: g.id,
      title: "Steam",
      label: "STEAM",
      icon: <PlatformIcon platform="steam" className="w-4 h-4 mx-auto" />,
      isInstalled: !!g.is_installed,
      gameInstance: g,
    };
  } else if (src === "epic" || src.includes("epic")) {
    return {
      id: "epic",
      gameId: g.id,
      title: "Epic Games",
      label: "EPIC",
      icon: <PlatformIcon platform="epic" className="w-4 h-4 mx-auto" />,
      isInstalled: !!g.is_installed,
      gameInstance: g,
    };
  } else if (src === "gog") {
    return {
      id: "gog",
      gameId: g.id,
      title: "GOG Galaxy",
      label: "GOG",
      icon: <PlatformIcon platform="gog" className="w-4 h-4 mx-auto" />,
      isInstalled: !!g.is_installed,
      gameInstance: g,
    };
  } else if (src === "battle.net" || src.includes("battle")) {
    return {
      id: "battlenet",
      gameId: g.id,
      title: "Battle.net",
      label: "BATTLE.NET",
      icon: <PlatformIcon platform="battlenet" className="w-4 h-4 mx-auto" />,
      isInstalled: !!g.is_installed,
      gameInstance: g,
    };
  } else if (src.includes("ea") || src.includes("origin")) {
    return {
      id: "ea",
      gameId: g.id,
      title: "EA App",
      label: "EA APP",
      icon: <PlatformIcon platform="ea" className="w-4 h-4 mx-auto" />,
      isInstalled: !!g.is_installed,
      gameInstance: g,
    };
  } else if (src.includes("ubisoft") || src.includes("uplay")) {
    return {
      id: "ubisoft",
      gameId: g.id,
      title: "Ubisoft Connect",
      label: "UBISOFT",
      icon: <PlatformIcon platform="ubisoft" className="w-4 h-4 mx-auto" />,
      isInstalled: !!g.is_installed,
      gameInstance: g,
    };
  } else if (src.includes("riot")) {
    return {
      id: "riot",
      gameId: g.id,
      title: "Riot Games",
      label: "RIOT",
      icon: <PlatformIcon platform="riot" className="w-4 h-4 mx-auto" />,
      isInstalled: !!g.is_installed,
      gameInstance: g,
    };
  } else if (src.includes("amazon")) {
    return {
      id: "amazon",
      gameId: g.id,
      title: "Amazon Games",
      label: "AMAZON",
      icon: <PlatformIcon platform="amazon" className="w-4 h-4 mx-auto" />,
      isInstalled: !!g.is_installed,
      gameInstance: g,
    };
  } else if (src.includes("xbox")) {
    return {
      id: "xbox",
      gameId: g.id,
      title: "Xbox",
      label: "XBOX",
      icon: <PlatformIcon platform="xbox" className="w-4 h-4 mx-auto" />,
      isInstalled: !!g.is_installed,
      gameInstance: g,
    };
  } else if (src.includes("playstation") || src.includes("psn")) {
    return {
      id: "psn",
      gameId: g.id,
      title: "PlayStation",
      label: "PSN",
      icon: <PlatformIcon platform="psn" className="w-4 h-4 mx-auto" />,
      isInstalled: !!g.is_installed,
      gameInstance: g,
    };
  } else {
    // Check if game is an emulated title (including RetroAchievements-linked titles) or belongs to a specific console platform
    const platforms = (g.platforms || []).map((p) => p.toLowerCase().trim());
    const emu = (g.emulator_id || "").toLowerCase();
    const isExplicitLocalOrManual = src === "local" || src === "manual";
    const isEmulated =
      src === "emulation" ||
      src.includes("retroachievements") ||
      src === "retro" ||
      g.id.startsWith("rom_") ||
      g.id.startsWith("ra_") ||
      Boolean(g.emulator_id) ||
      (!isExplicitLocalOrManual &&
        platforms.some((p) =>
          [
            "switch",
            "snes",
            "nes",
            "n64",
            "gamecube",
            "game boy",
            "gba",
            "nds",
            "3ds",
            "wii",
            "ps1",
            "ps2",
            "ps3",
            "psp",
            "psvita",
            "genesis",
            "saturn",
            "dreamcast",
            "atari",
          ].some((c) => p.includes(c))
        ));

    if (isEmulated) {
      // 0. Nintendo Switch 2 (checked BEFORE Switch 1 so "switch 2" never collides with "switch")
      if (
        platforms.some((p) => p.includes("switch 2") || p.includes("switch2")) ||
        emu.includes("switch2") ||
        emu.includes("switch_2")
      ) {
        return {
          id: "switch2",
          gameId: g.id,
          title: "Nintendo Switch 2",
          label: "SWITCH 2",
          icon: <PlatformIcon platform="switch2" className="w-5 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 1. Nintendo Switch
      if (platforms.some((p) => p.includes("switch")) || emu.includes("switch")) {
        return {
          id: "switch",
          gameId: g.id,
          title: "Nintendo Switch",
          label: "SWITCH",
          icon: <PlatformIcon platform="switch" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 2. Super Nintendo (SNES)
      if (
        platforms.some((p) => p.includes("snes") || p.includes("super nintendo") || p.includes("super famicom")) ||
        emu.includes("snes")
      ) {
        return {
          id: "snes",
          gameId: g.id,
          title: "Super Nintendo",
          label: "SNES",
          icon: <PlatformIcon platform="snes" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 3. Nintendo Entertainment System (NES)
      if (
        platforms.some(
          (p) =>
            p === "nes" ||
            p.includes("famicom") ||
            p.includes("nintendo entertainment system")
        ) ||
        emu.includes("nes")
      ) {
        return {
          id: "nes",
          gameId: g.id,
          title: "NES",
          label: "NES",
          icon: <PlatformIcon platform="nes" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 4. Nintendo 64
      if (platforms.some((p) => p.includes("n64") || p.includes("nintendo 64")) || emu.includes("n64")) {
        return {
          id: "n64",
          gameId: g.id,
          title: "Nintendo 64",
          label: "N64",
          icon: <PlatformIcon platform="n64" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 5. Nintendo GameCube
      if (platforms.some((p) => p.includes("gamecube") || p === "gc") || emu.includes("gamecube")) {
        return {
          id: "gamecube",
          gameId: g.id,
          title: "Nintendo GameCube",
          label: "GAMECUBE",
          icon: <PlatformIcon platform="gamecube" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 6. Nintendo Wii U
      if (platforms.some((p) => p.includes("wii u") || p.includes("wiiu")) || emu.includes("wiiu")) {
        return {
          id: "wiiu",
          gameId: g.id,
          title: "Nintendo Wii U",
          label: "WII U",
          icon: <PlatformIcon platform="wiiu" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 7. Nintendo Wii
      if (platforms.some((p) => p.includes("wii")) || emu.includes("wii")) {
        return {
          id: "wii",
          gameId: g.id,
          title: "Nintendo Wii",
          label: "WII",
          icon: <PlatformIcon platform="wii" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 8. Game Boy Advance
      if (
        platforms.some(
          (p) =>
            p.includes("gba") ||
            p.includes("game boy advance") ||
            p.includes("gameboy advance")
        ) ||
        emu.includes("gba")
      ) {
        return {
          id: "gba",
          gameId: g.id,
          title: "Game Boy Advance",
          label: "GBA",
          icon: <PlatformIcon platform="gba" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 9. Game Boy / Color
      if (
        platforms.some(
          (p) =>
            p === "gb" ||
            p === "gbc" ||
            p.includes("game boy") ||
            p.includes("gameboy")
        ) ||
        emu.includes("gb")
      ) {
        return {
          id: "gb",
          gameId: g.id,
          title: "Game Boy",
          label: "GAME BOY",
          icon: <PlatformIcon platform="gb" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 10. Nintendo DS
      if (
        platforms.some(
          (p) => p === "nds" || p === "ds" || p.includes("nintendo ds")
        ) ||
        emu.includes("ds") ||
        emu.includes("nds")
      ) {
        return {
          id: "nds",
          gameId: g.id,
          title: "Nintendo DS",
          label: "NDS",
          icon: <PlatformIcon platform="nds" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 11. Nintendo 3DS
      if (platforms.some((p) => p.includes("3ds")) || emu.includes("3ds")) {
        return {
          id: "3ds",
          gameId: g.id,
          title: "Nintendo 3DS",
          label: "3DS",
          icon: <PlatformIcon platform="3ds" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 12. PlayStation 2
      if (platforms.some((p) => p === "ps2" || p.includes("playstation 2")) || emu.includes("ps2")) {
        return {
          id: "ps2",
          gameId: g.id,
          title: "PlayStation 2",
          label: "PS2",
          icon: <PlatformIcon platform="ps2" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 13. PlayStation 3
      if (platforms.some((p) => p === "ps3" || p.includes("playstation 3")) || emu.includes("ps3")) {
        return {
          id: "ps3",
          gameId: g.id,
          title: "PlayStation 3",
          label: "PS3",
          icon: <PlatformIcon platform="ps3" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 14. PlayStation Portable
      if (platforms.some((p) => p === "psp" || p.includes("playstation portable")) || emu.includes("psp")) {
        return {
          id: "psp",
          gameId: g.id,
          title: "PlayStation Portable",
          label: "PSP",
          icon: <PlatformIcon platform="psp" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 15. PlayStation Vita
      if (
        platforms.some((p) => p === "psvita" || p === "vita" || p.includes("playstation vita") || p.includes("ps vita")) ||
        emu.includes("vita")
      ) {
        return {
          id: "psvita",
          gameId: g.id,
          title: "PlayStation Vita",
          label: "PS VITA",
          icon: <PlatformIcon platform="psvita" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 16. PlayStation 1
      if (platforms.some((p) => p === "ps1" || p === "psx" || p.includes("playstation 1")) || emu.includes("ps1") || emu.includes("psx")) {
        return {
          id: "ps1",
          gameId: g.id,
          title: "PlayStation",
          label: "PS1",
          icon: <PlatformIcon platform="ps1" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 17. Sega Genesis
      if (platforms.some((p) => p.includes("genesis") || p.includes("mega drive") || p.includes("megadrive")) || emu.includes("genesis")) {
        return {
          id: "genesis",
          gameId: g.id,
          title: "Sega Genesis",
          label: "GENESIS",
          icon: <PlatformIcon platform="genesis" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 18. Sega Saturn
      if (platforms.some((p) => p.includes("saturn")) || emu.includes("saturn")) {
        return {
          id: "saturn",
          gameId: g.id,
          title: "Sega Saturn",
          label: "SATURN",
          icon: <PlatformIcon platform="saturn" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 19. Sega Dreamcast
      if (platforms.some((p) => p.includes("dreamcast")) || emu.includes("dreamcast")) {
        return {
          id: "dreamcast",
          gameId: g.id,
          title: "Sega Dreamcast",
          label: "DREAMCAST",
          icon: <PlatformIcon platform="dreamcast" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 20. Atari
      if (platforms.some((p) => p.includes("atari")) || emu.includes("atari")) {
        return {
          id: "atari",
          gameId: g.id,
          title: "Atari",
          label: "ATARI",
          icon: <PlatformIcon platform="atari" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }
      // 21. Xbox 360
      if (platforms.some((p) => p.includes("360")) || emu.includes("360")) {
        return {
          id: "xbox360",
          gameId: g.id,
          title: "Xbox 360",
          label: "XBOX 360",
          icon: <PlatformIcon platform="xbox360" className="w-4 h-4 mx-auto" />,
          isInstalled: !!g.is_installed,
          gameInstance: g,
        };
      }

      // Generic Emulation fallback with exact name
      const consoleTitle = g.platforms?.[0] || "Emulation";
      const consoleLabel = consoleTitle.toUpperCase().replace(/\s+/g, " ").slice(0, 10);
      return {
        id: `emu_${consoleLabel.toLowerCase().replace(/[^a-z0-9]/g, "_")}`,
        gameId: g.id,
        title: consoleTitle,
        label: consoleLabel,
        icon: <PlatformIcon platform={consoleTitle} className="w-4 h-4 mx-auto" />,
        isInstalled: !!g.is_installed,
        gameInstance: g,
      };
    }

    if (
      src === "android" ||
      src === "googleplay" ||
      src === "google play" ||
      src === "google play games" ||
      g.id.startsWith("android_")
    ) {
      return {
        id: "android",
        gameId: g.id,
        title: "Android",
        label: "ANDROID",
        icon: <PlatformIcon platform="android" className="w-4 h-4 mx-auto" />,
        isInstalled: !!g.is_installed,
        gameInstance: g,
      };
    }

    return {
      id: "local",
      gameId: g.id,
      title: "PC (Local)",
      label: "LOCAL PC",
      icon: <PlatformIcon platform="local" className="w-4 h-4 mx-auto" />,
      isInstalled: !!g.is_installed,
      gameInstance: g,
    };
  }
}

export function getGamePlatformBadges(
  game: Game,
  _achSummary?: { total_achievements?: number; unlocked_achievements?: number } | null
): GamePlatformBadge[] {
  const badges: GamePlatformBadge[] = [];
  const allInstances = [game, ...(game.sibling_games || [])];

  for (const inst of allInstances) {
    const badge = createBadgeForGame(inst);
    const existingIndex = badges.findIndex((b) => b.id === badge.id);
    if (existingIndex >= 0) {
      // If a badge for this platform already exists, keep the installed instance
      if (!badges[existingIndex].isInstalled && badge.isInstalled) {
        badges[existingIndex] = badge;
      }
    } else {
      badges.push(badge);
    }
  }

  return badges;
}

function renderScoreStars(score?: number) {
  if (score === undefined || score === null) return "★★★★★";
  const numStars = score <= 5 ? Math.round(score) : Math.round((score / 100) * 5);
  const clamped = Math.max(0, Math.min(5, numStars));
  return (
    <>
      <span className="text-white">{"★".repeat(clamped)}</span>
      {clamped < 5 && <span className="text-white/30">{"★".repeat(5 - clamped)}</span>}
    </>
  );
}

interface GameDetailsProps {
  game: Game;
  onLaunch: (game: Game, actionId?: string) => void;
  onInstall?: (game: Game) => void;
  onStop?: (game: Game) => void;
  onToggleFavorite: (id: string) => void;
  onOpenEdit: (game: Game) => void;
  onRemoveGame?: (game: Game) => void;
  onFetchMetadata: (id: string) => void;
  onRefreshGame?: (id: string) => void;
  isRefreshing?: boolean;
  isLaunching: boolean;
  isRunning?: boolean;
  isFetchingMeta: boolean;
  onSaveNotes?: (id: string, notes: string) => void;
  onUpdateGame?: (updated: Game) => void;
  onOpenContextMenu?: (game: Game, x: number, y: number) => void;
  onOpenSteamGridDB?: (game: Game) => void;
  onOpenTrailers?: (game: Game) => void;
  onOpenSaveManager?: (game: Game) => void;
  saveRefreshNonce?: number;
  selectedGenres?: string[];
  onToggleGenre?: (genre: string) => void;
  selectedDevelopers?: string[];
  onToggleDeveloper?: (dev: string) => void;
  selectedSources?: string[];
  onToggleSource?: (source: string) => void;
  statusFilter?: "all" | "installed" | "uninstalled";
  trailerAutoplay?: boolean;
  trailerMuted?: boolean;
  trailerVolume?: number;
  lastPlayedDateFormat?: "date_and_time" | "date_only";
  onBack?: () => void;
}

export const GameDetails: React.FC<GameDetailsProps> = ({
  game,
  onBack,
  onLaunch,
  onInstall,
  onStop,
  onToggleFavorite,
  onOpenEdit,
  onRemoveGame,
  onFetchMetadata,
  onRefreshGame,
  isRefreshing = false,
  isLaunching,
  isRunning = false,
  isFetchingMeta,
  onUpdateGame,
  onOpenContextMenu,
  onOpenSteamGridDB,
  onOpenTrailers,
  onOpenSaveManager,
  saveRefreshNonce = 0,
  selectedGenres,
  onToggleGenre,
  selectedDevelopers,
  onToggleDeveloper,
  selectedSources,
  onToggleSource,
  statusFilter = "all",
  trailerAutoplay = true,
  trailerMuted = true,
  trailerVolume = 50,
  lastPlayedDateFormat = "date_and_time",
}) => {
  const [activeTab, setActiveTab] = useState<"overview" | "achievements" | "news">("overview");
  const [isExitModalOpen, setIsExitModalOpen] = useState(false);
  const {
    isControllerActive,
    glyphProfile,
    customBindings,
    nintendoSwap,
    activeZone,
  } = useGamepad();

  // Live in-game player count
  const [playerCount, setPlayerCount] = useState<number | null>(null);

  // Video trailer state
  const [isTrailerModalOpen, setIsTrailerModalOpen] = useState(false);
  const [selectedTrailerIndex, setSelectedTrailerIndex] = useState(0);

  // HowLongToBeat state
  const [hltbData, setHltbData] = useState<{
    main?: number;
    extra?: number;
    completionist?: number;
  }>({
    main: game.hltb_main,
    extra: game.hltb_extra,
    completionist: game.hltb_completionist,
  });
  const [isLoadingHltb, setIsLoadingHltb] = useState(false);

  // Steam news & changelog state
  const [newsItems, setNewsItems] = useState<SteamNewsItem[]>([]);
  const [isLoadingNews, setIsLoadingNews] = useState(false);
  const [selectedArticle, setSelectedArticle] = useState<SteamNewsItem | null>(null);

  // Play Actions / Dual Launch dropdown state
  const [isPlayActionsDropdownOpen, setIsPlayActionsDropdownOpen] = useState(false);
  const playActionsDropdownRef = useRef<HTMLDivElement>(null);

  // Subscribe to plugin runtime changes so dynamic Play Actions update live
  const [pluginRevision, setPluginRevision] = useState(0);
  useEffect(() => {
    return pluginRuntime.subscribeToSlots(() => {
      setPluginRevision((r) => r + 1);
    });
  }, []);

  // SteamGridDB Modal state
  const [isSteamGridDBOpen, setIsSteamGridDBOpen] = useState(false);

  // Context Menu state for "..." button
  const [isActionMenuOpen, setIsActionMenuOpen] = useState(false);
  const actionMenuRef = useRef<HTMLDivElement>(null);

  const scrollContainerRef = useRef<HTMLDivElement>(null);

  const heroSrc = resolveImageSrc(game.background_image);
  const logoSrc = resolveImageSrc(game.logo_image);
  const coverSrc = resolveGridCoverSrc(game.cover_image, 720);
  const iconSrc = resolveImageSrc(game.icon_image);

  // Key-preserving dual-layer Hero Art transition (zero black flash or video re-decode on promotion)
  const targetHero = heroSrc ?? null;
  const [heroLayers, setHeroLayers] = useState<Array<{ src: string; isVideo: boolean; ready: boolean }>>(
    () => (targetHero ? [{ src: targetHero, isVideo: isVideoSrc(targetHero), ready: true }] : [])
  );

  useEffect(() => {
    if (!targetHero) {
      setHeroLayers([]);
      return;
    }
    const nextIsVideo = isVideoSrc(targetHero);
    setHeroLayers((prev) => {
      const top = prev[prev.length - 1];
      if (top && top.src === targetHero) return prev;
      if (prev.length === 0) {
        return [{ src: targetHero, isVideo: nextIsVideo, ready: !nextIsVideo }];
      }
      const settledBase = [...prev].reverse().find((l) => l.ready) || prev[0];
      if (settledBase.src === targetHero) {
        return [{ ...settledBase, ready: true }];
      }
      return [settledBase, { src: targetHero, isVideo: nextIsVideo, ready: false }];
    });
  }, [targetHero]);

  const topHeroLayer = heroLayers.length > 1 ? heroLayers[heroLayers.length - 1] : null;
  const topHeroSrc = topHeroLayer?.src ?? null;
  const topHeroReady = Boolean(topHeroLayer?.ready);

  useEffect(() => {
    if (!topHeroSrc || !topHeroReady) return;
    const timer = window.setTimeout(() => {
      setHeroLayers((prev) => {
        if (prev.length <= 1) return prev;
        const latest = prev[prev.length - 1];
        if (latest.src !== topHeroSrc || !latest.ready) return prev;
        return [latest];
      });
    }, 380);
    return () => window.clearTimeout(timer);
  }, [topHeroSrc, topHeroReady]);

  const markHeroLayerReady = (srcUrl: string) => {
    setHeroLayers((prev) => {
      if (!prev.some((l) => l.src === srcUrl && !l.ready)) return prev;
      return prev.map((l) => (l.src === srcUrl ? { ...l, ready: true } : l));
    });
  };

  // Active trailer
  const trailers = game.trailers || [];
  const activeTrailer = trailers[selectedTrailerIndex] || trailers[0] || null;
  const steamAppId = game.source.toLowerCase() === "steam" ? game.source_id : null;

  const handleSaveTrailers = (updatedTrailers: any[]) => {
    const updated = {
      ...game,
      trailers: updatedTrailers,
    };
    if (onUpdateGame) {
      onUpdateGame(updated);
    }
  };

  // Sync state when game changes
  useEffect(() => {
    setSelectedTrailerIndex(0);
    setIsActionMenuOpen(false);
    setHltbData({
      main: game.hltb_main,
      extra: game.hltb_extra,
      completionist: game.hltb_completionist,
    });

    // 1. Fetch live player count (for all games via title resolution or native steamAppId)
    invoke<number>("get_game_current_players", {
      title: activeGame.title,
      appid: steamAppId,
    })
      .then((count) => setPlayerCount(count))
      .catch(() => setPlayerCount(null));

    // 2. Fetch HLTB if missing
    if (game.hltb_main === undefined || game.hltb_main === null) {
      setIsLoadingHltb(true);
      invoke<any>("get_game_hltb", { gameId: game.id, title: game.title })
        .then((res) => {
          if (res) {
            setHltbData({
              main: res.main_story_hours,
              extra: res.main_extra_hours,
              completionist: res.completionist_hours,
            });
          }
        })
        .catch((e) => console.warn("HLTB fetch error:", e))
        .finally(() => setIsLoadingHltb(false));
    }

    // 3. Fetch News & Patch Notes (Supports Steam AppID directly + auto title resolution for non-Steam/backup games)
    setIsLoadingNews(true);
    invoke<SteamNewsItem[]>("get_game_news", {
      gameId: game.id,
      title: game.title,
      appid: steamAppId ? String(steamAppId) : null,
    })
      .then((items) => setNewsItems(items))
      .catch((e) => {
        console.warn("Game news fetch error:", e);
        setNewsItems([]);
      })
      .finally(() => setIsLoadingNews(false));
  }, [game.id, game.source_id, game.title]);

  // Keep HLTB widget synced when live refresh updates props on the same game
  useEffect(() => {
    setHltbData({
      main: game.hltb_main,
      extra: game.hltb_extra,
      completionist: game.hltb_completionist,
    });
  }, [game.hltb_main, game.hltb_extra, game.hltb_completionist]);

  // Achievement summary for completion status evaluation
  const platformBadges = useMemo(
    () => getGamePlatformBadges(game),
    [game]
  );

  // Active platform selector state (for merged multi-source games)
  const [selectedBadgeKey, setSelectedBadgeKey] = useState<string>("");

  useEffect(() => {
    // When game changes, pick default badge context-aware:
    // 1. If a specific source filter is active and matches one of our badges, prefer it:
    let candidateBadge: GamePlatformBadge | undefined;

    if (selectedSources && selectedSources.length > 0) {
      candidateBadge = platformBadges.find((b) => {
        const src = (b.gameInstance?.source || b.id || "").toLowerCase();
        return selectedSources.some((s) => s.toLowerCase() === src);
      });
    }

    // 2. If filtering by uninstalled, default to an uninstalled badge
    if (!candidateBadge && statusFilter === "uninstalled") {
      candidateBadge = platformBadges.find((b) => !b.isInstalled);
    }

    // 3. If filtering by installed or all, prefer installed badge, or first
    if (!candidateBadge) {
      candidateBadge = platformBadges.find((b) => b.isInstalled) || platformBadges[0];
    }

    const initial = candidateBadge
      ? candidateBadge.id + "_" + candidateBadge.gameId
      : "";
    setSelectedBadgeKey(initial);
  }, [game.id, platformBadges, statusFilter, selectedSources]);

  const activeBadge = useMemo(() => {
    if (!platformBadges || platformBadges.length === 0) return null;
    return (
      platformBadges.find((b) => b.id + "_" + b.gameId === selectedBadgeKey) ||
      platformBadges.find((b) => b.isInstalled) ||
      platformBadges[0]
    );
  }, [platformBadges, selectedBadgeKey]);

  const activeGame: Game = useMemo(() => {
    if (!activeBadge) return game;
    if (activeBadge.gameInstance) return activeBadge.gameInstance;
    if (activeBadge.gameId === game.id) return game;
    const found = game.sibling_games?.find((s) => s.id === activeBadge.gameId);
    return found || game;
  }, [game, activeBadge]);

  const achievementTargetGame: Game = useMemo(
    () =>
      resolveAchievementTargetGame(activeGame, [
        game,
        ...(game.sibling_games || []),
      ]),
    [activeGame, game]
  );

  // Achievement summary for completion status evaluation (links RA siblings seamlessly onto console ROMs)
  const [achSummary, setAchSummary] = useState<{
    total_achievements: number;
    unlocked_achievements: number;
    is_perfect: boolean;
  } | null>(null);

  useEffect(() => {
    let active = true;
    setAchSummary(null);
    invoke<any>("get_game_achievement_summary", { gameId: achievementTargetGame.id })
      .then((res) => {
        if (active && res) {
          setAchSummary({
            total_achievements: res.total_achievements,
            unlocked_achievements: res.unlocked_achievements,
            is_perfect: res.is_perfect,
          });
        }
      })
      .catch(() => {
        if (active) setAchSummary(null);
      });
    return () => {
      active = false;
    };
  }, [achievementTargetGame.id]);

  // Save & Config Location state for currently selected platform copy
  const [saveState, setSaveState] = useState<GameSaveState | null>(null);

  useEffect(() => {
    let active = true;
    const fetchSaveState = () => {
      invoke<GameSaveState>("get_game_save_state", {
        gameId: activeGame.id,
        forceRefreshDetection: false,
      })
        .then((res) => {
          if (active && res) setSaveState(res);
        })
        .catch(() => {
          if (active) setSaveState(null);
        });
    };

    fetchSaveState();
    const unlistenBackup = listen<any>("save-backup-completed", (ev) => {
      if (ev.payload?.game_id === activeGame.id) {
        fetchSaveState();
      }
    });
    const unlistenWarmed = listen<any>("save-locations-warmed", (ev) => {
      if (ev.payload?.game_id === activeGame.id) {
        fetchSaveState();
      }
    });

    return () => {
      active = false;
      unlistenBackup.then((fn) => fn());
      unlistenWarmed.then((fn) => fn());
    };
  }, [activeGame.id, saveRefreshNonce]);

  const effectiveStatus = getEffectiveCompletionStatus(activeGame, achSummary);

  // Story Beaten Prompt Modal state
  const [isBeatenModalOpen, setIsBeatenModalOpen] = useState(false);
  const sessionDismissedBeatenPromptRef = useRef<Set<string>>(new Set());

  // Subtle auto-trigger when selecting the game if story hours reached
  useEffect(() => {
    if (shouldPromptBeatenModal(game) && !sessionDismissedBeatenPromptRef.current.has(game.id)) {
      const timer = window.setTimeout(() => {
        setIsBeatenModalOpen(true);
      }, 500);
      return () => window.clearTimeout(timer);
    }
  }, [game.id, game.playtime_seconds, game.hltb_main, game.auto_beaten, game.beaten_prompt_playtime]);

  const handleConfirmBeaten = () => {
    const updated: Game = {
      ...game,
      auto_beaten: true,
    };
    if (onUpdateGame) onUpdateGame(updated);
    setIsBeatenModalOpen(false);
  };

  const handleSnoozeBeaten = () => {
    const updated: Game = {
      ...game,
      beaten_prompt_playtime: game.playtime_seconds || 0,
    };
    sessionDismissedBeatenPromptRef.current.add(game.id);
    if (onUpdateGame) onUpdateGame(updated);
    setIsBeatenModalOpen(false);
  };

  const handleCloseBeatenModal = () => {
    sessionDismissedBeatenPromptRef.current.add(game.id);
    setIsBeatenModalOpen(false);
  };

  const handleDisableBeatenPrompts = () => {
    const updated: Game = {
      ...game,
      beaten_prompt_playtime: 999999999,
    };
    sessionDismissedBeatenPromptRef.current.add(game.id);
    if (onUpdateGame) onUpdateGame(updated);
    setIsBeatenModalOpen(false);
  };

  const handleUndoAutoBeaten = () => {
    const updated: Game = {
      ...game,
      auto_beaten: false,
      beaten_prompt_playtime: game.playtime_seconds || 0,
    };
    if (onUpdateGame) onUpdateGame(updated);
  };

  // Close context menu when clicking outside
  useEffect(() => {
    const handleClickOutside = (e: MouseEvent) => {
      if (actionMenuRef.current && !actionMenuRef.current.contains(e.target as Node)) {
        setIsActionMenuOpen(false);
      }
    };
    if (isActionMenuOpen) {
      document.addEventListener("mousedown", handleClickOutside);
    }
    return () => {
      document.removeEventListener("mousedown", handleClickOutside);
    };
  }, [isActionMenuOpen]);

  // Close Play Actions dropdown when clicking outside
  useEffect(() => {
    const handleClickOutside = (e: MouseEvent) => {
      if (
        playActionsDropdownRef.current &&
        !playActionsDropdownRef.current.contains(e.target as Node)
      ) {
        setIsPlayActionsDropdownOpen(false);
      }
    };
    if (isPlayActionsDropdownOpen) {
      document.addEventListener("mousedown", handleClickOutside);
    }
    return () => {
      document.removeEventListener("mousedown", handleClickOutside);
    };
  }, [isPlayActionsDropdownOpen]);

  const handleOpenLink = async (url: string) => {
    try {
      await openUrl(url);
    } catch (e) {
      console.warn("Failed to open link:", url, e);
    }
  };

  const handleApplyArtwork = async (updates: any) => {
    try {
      const updated = await invoke<Game>("apply_custom_artwork", {
        gameId: game.id,
        game_id: game.id,
        coverImage: updates.coverImage ?? updates.cover_image,
        cover_image: updates.coverImage ?? updates.cover_image,
        backgroundImage: updates.backgroundImage ?? updates.background_image,
        background_image: updates.backgroundImage ?? updates.background_image,
        logoImage: updates.logoImage ?? updates.logo_image,
        logo_image: updates.logoImage ?? updates.logo_image,
        iconImage: updates.iconImage ?? updates.icon_image,
        icon_image: updates.iconImage ?? updates.icon_image,
      });
      if (onUpdateGame) onUpdateGame(updated);
    } catch (err: any) {
      console.error("Failed to apply artwork:", err);
    }
  };

  // Helper to format BBCode/HTML excerpt in news feed
  const formatNewsExcerpt = (content: string) => {
    const clean = content
      .replace(/\[\/?(b|i|u|h[1-6]|quote|list|\*|code|spoiler)[^\]]*\]/gi, "")
      .replace(/\[url=[^\]]*\](.*?)\[\/url\]/gi, "$1")
      .replace(/\[img\].*?\[\/img\]/gi, "")
      .replace(/<[^>]+>/g, " ")
      .replace(/&quot;/g, '"')
      .replace(/&#39;/g, "'")
      .replace(/&amp;/g, "&")
      .replace(/&lt;/g, "<")
      .replace(/&gt;/g, ">")
      .replace(/\s+/g, " ")
      .trim();
    return clean.length > 280 ? clean.slice(0, 280) + "..." : clean;
  };

  return (
    <div
      data-theme-part="game-details"
      data-gamepad-zone="game-details"
      className="@container relative flex-1 w-full h-full bg-transparent overflow-hidden select-text font-sans flex flex-col"
    >
      {/* Portrait Mobile Drill-Down Back Bar */}
      {onBack && (
        <div className="shrink-0 h-10 px-3 bg-black/30 backdrop-blur-md border-b border-white/10 flex items-center justify-between gap-2 z-30">
          <button
            type="button"
            onClick={onBack}
            className="inline-flex items-center space-x-1 px-2 py-1 -ml-1 rounded-lg text-xs font-semibold text-zinc-200 hover:text-white hover:bg-white/10 active:scale-95 transition-all cursor-pointer shrink-0"
          >
            <ChevronLeft className="w-4 h-4" />
            <span>Library</span>
          </button>
          <span className="text-xs font-bold text-zinc-200 truncate text-right">
            {game.title}
          </span>
        </div>
      )}

      {/* Static bottom-fade mask wrapper (kept off the scrolling element so GPU tiled scroll compositing stays fast) */}
      <div
        className={`w-full ${
          onBack
            ? "flex-1 min-h-0 pb-[46px]"
            : "h-[calc(100%-46px)] @[620px]:h-[calc(100%-72px)] @[880px]:h-[calc(100%-80px)]"
        } overflow-hidden`}
        style={{
          WebkitMaskImage:
            "linear-gradient(to bottom, black 0px, black calc(100% - 65px), rgba(0,0,0,0.8) calc(100% - 45px), rgba(0,0,0,0.35) calc(100% - 25px), rgba(0,0,0,0.08) calc(100% - 10px), transparent 100%)",
          maskImage:
            "linear-gradient(to bottom, black 0px, black calc(100% - 65px), rgba(0,0,0,0.8) calc(100% - 45px), rgba(0,0,0,0.35) calc(100% - 25px), rgba(0,0,0,0.08) calc(100% - 10px), transparent 100%)",
        }}
      >
        {/* Scrollable details container stopping above bottom bar, matching Playnite FusionX's Margin="0,0,0,64" */}
        <div
          ref={scrollContainerRef}
          data-gamepad-scroll="game-details"
          className="w-full h-full overflow-y-auto pb-6 @[880px]:pb-10"
        >
        {/* Top Hero Header - Strictly 96/31 Aspect Ratio & 50% Opacity Mask Fading on Desktop; compact clean Hero on narrow panes (< 620px) */}
        <div
          data-theme-part="hero-banner"
          style={{ aspectRatio: "var(--theme-hero-aspect, 96 / 31)" }}
          className={`relative w-full select-none ${
            onBack
              ? "max-h-[144px] min-h-[124px] mb-2"
              : "max-h-[92px] @[480px]:max-h-[98px] @[620px]:max-h-none min-h-[82px] @[620px]:min-h-0 mb-1 @[620px]:mb-[74px] @[860px]:mb-[100px]"
          }`}
        >
          {/* Background Hero Art with Pure Alpha Mask Fading & Key-Preserving Zero-Flash Morphing */}
          {heroLayers.length > 0 ? (
            <div
              data-theme-part="hero-backdrop"
              className="absolute inset-0 translate-y-0 @[620px]:translate-y-[10px] pointer-events-none overflow-hidden"
              style={{
                WebkitMaskImage:
                  "linear-gradient(to right, transparent 0%, rgba(0,0,0,0.35) 8%, black 18%, black 82%, rgba(0,0,0,0.35) 92%, transparent 100%)",
                maskImage:
                  "linear-gradient(to right, transparent 0%, rgba(0,0,0,0.35) 8%, black 18%, black 82%, rgba(0,0,0,0.35) 92%, transparent 100%)",
              }}
            >
              <div
                className="w-full h-full relative"
                style={{
                  WebkitMaskImage:
                    "linear-gradient(to bottom, transparent 0%, rgba(0,0,0,0.45) 14%, black 28%, black 60%, rgba(0,0,0,0.45) 82%, transparent 100%)",
                  maskImage:
                    "linear-gradient(to bottom, transparent 0%, rgba(0,0,0,0.45) 14%, black 28%, black 60%, rgba(0,0,0,0.45) 82%, transparent 100%)",
                }}
              >
                {heroLayers.map((layer, idx) => {
                  const isIncoming = idx > 0;
                  return (
                    <div
                      key={layer.src}
                      className={`absolute inset-0 transition-opacity duration-350 ease-out pointer-events-none ${
                        !isIncoming || layer.ready ? "opacity-100" : "opacity-0"
                      }`}
                      style={{ zIndex: idx }}
                    >
                      {layer.isVideo ? (
                        <video
                          ref={(el) => {
                            if (el) {
                              el.defaultMuted = true;
                              el.muted = true;
                              if (el.paused) el.play().catch(() => {});
                            }
                          }}
                          src={layer.src}
                          poster={getStaticFallbackCover(layer.src)}
                          autoPlay
                          loop
                          muted
                          playsInline
                          onLoadedData={() => markHeroLayerReady(layer.src)}
                          onError={() => markHeroLayerReady(layer.src)}
                          className="w-full h-full object-cover opacity-50"
                        />
                      ) : (
                        <img
                          src={layer.src}
                          alt={game.title}
                          fetchPriority={isIncoming ? "high" : undefined}
                          decoding="async"
                          onLoad={() => markHeroLayerReady(layer.src)}
                          className="w-full h-full object-cover opacity-50"
                          onError={(e) => {
                            const target = e.currentTarget;
                            if (target.src.includes(".webp")) {
                              target.src = target.src.replace(/\.webp$/i, ".png");
                              return;
                            }
                            markHeroLayerReady(layer.src);
                          }}
                        />
                      )}
                    </div>
                  );
                })}
              </div>
            </div>
          ) : null}

          {/* Prominent Title Logo: Generous unobstructed placement on Compact (< 620px), FusionX geometry on >= 620px */}
          {logoSrc ? (
            <>
              {/* Compact (< 620px): Unobstructed hero logo cleanly clearing the right-side cover poster */}
              <div
                key={`logo_compact_${game.id}`}
                data-theme-part="hero-title-logo"
                className="@[620px]:hidden absolute top-1.5 left-3 bottom-1.5 right-[70px] @[480px]:right-[76px] z-20 pointer-events-none flex items-center animate-game-switch"
              >
                {isVideoSrc(logoSrc) ? (
                  <video
                    ref={(el) => {
                      if (el) {
                        el.defaultMuted = true;
                        el.muted = true;
                        if (el.paused) el.play().catch(() => {});
                      }
                    }}
                    src={logoSrc}
                    poster={getStaticFallbackCover(logoSrc)}
                    autoPlay
                    loop
                    muted
                    playsInline
                    onLoadedData={(e) => {
                      const el = e.currentTarget;
                      el.defaultMuted = true;
                      el.muted = true;
                      if (el.paused) el.play().catch(() => {});
                    }}
                    className="max-w-full max-h-full object-contain object-left drop-shadow-[0_6px_24px_rgba(0,0,0,0.95)]"
                  />
                ) : (
                  <img
                    src={logoSrc}
                    alt={game.title}
                    decoding="async"
                    className="max-w-full max-h-full object-contain object-left drop-shadow-[0_6px_24px_rgba(0,0,0,0.95)]"
                    onError={(e) => {
                      const target = e.currentTarget;
                      if (target.src.includes(".webp")) {
                        target.src = target.src.replace(/\.webp$/i, ".png");
                      } else {
                        target.style.display = "none";
                      }
                    }}
                  />
                )}
              </div>

              {/* Desktop (>= 620px): Original 50% width / 65% height logo anchored top-left */}
              <div
                key={`logo_${game.id}`}
                data-theme-part="hero-title-logo"
                className="hidden @[620px]:flex absolute top-[20px] @[760px]:top-[30px] @[880px]:top-[38px] left-4 @[760px]:left-6 @[880px]:left-8 z-20 pointer-events-auto items-start animate-game-switch"
                style={{
                  width: "var(--theme-logo-max-w, 50%)",
                  maxWidth: "var(--theme-logo-max-w, 50%)",
                  height: "var(--theme-logo-max-h, 65%)",
                  maxHeight: "var(--theme-logo-max-h, 65%)",
                }}
              >
                {isVideoSrc(logoSrc) ? (
                  <video
                    ref={(el) => {
                      if (el) {
                        el.defaultMuted = true;
                        el.muted = true;
                        if (el.paused) el.play().catch(() => {});
                      }
                    }}
                    src={logoSrc}
                    poster={getStaticFallbackCover(logoSrc)}
                    autoPlay
                    loop
                    muted
                    playsInline
                    onLoadedData={(e) => {
                      const el = e.currentTarget;
                      el.defaultMuted = true;
                      el.muted = true;
                      if (el.paused) el.play().catch(() => {});
                    }}
                    className="w-full h-full max-w-full max-h-full object-contain object-left-top drop-shadow-[0_6px_24px_rgba(0,0,0,0.95)]"
                  />
                ) : (
                  <img
                    src={logoSrc}
                    alt={game.title}
                    decoding="async"
                    className="w-full h-full max-w-full max-h-full object-contain object-left-top drop-shadow-[0_6px_24px_rgba(0,0,0,0.95)]"
                    onError={(e) => {
                      const target = e.currentTarget;
                      if (target.src.includes(".webp")) {
                        target.src = target.src.replace(/\.webp$/i, ".png");
                      } else {
                        target.style.display = "none";
                      }
                    }}
                  />
                )}
              </div>
            </>
          ) : null}

          {/* Compact (< 620px): Anchored Cover Poster seated cleanly inside Hero right edge */}
          <div
            role="button"
            data-gamepad-atomic="true"
            onClick={() => {
              if (onOpenSteamGridDB) {
                onOpenSteamGridDB(activeGame);
              } else {
                setIsSteamGridDBOpen(true);
              }
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              e.stopPropagation();
              if (onOpenContextMenu) {
                onOpenContextMenu(activeGame, e.clientX, e.clientY);
              } else {
                setIsActionMenuOpen(true);
              }
            }}
            title="Left click to change artwork, right click for options"
            className="@[620px]:hidden group absolute right-3.5 top-1/2 -translate-y-1/2 z-20 h-[98px] @[480px]:h-[108px] aspect-[2/3] rounded-lg overflow-hidden shadow-2xl shadow-black/80 transition-shadow cursor-pointer hover:ring-1 hover:ring-white/40 bg-black/50 border border-white/10 isolated-widget"
          >
            <div className="card-shine-container">
              <div className="card-shine-beam" />
            </div>
            {coverSrc ? (
              isVideoSrc(coverSrc) ? (
                <video
                  ref={(el) => {
                    if (el) {
                      el.defaultMuted = true;
                      el.muted = true;
                      if (el.paused) el.play().catch(() => {});
                    }
                  }}
                  src={coverSrc}
                  poster={getStaticFallbackCover(coverSrc)}
                  autoPlay
                  loop
                  muted
                  playsInline
                  width={300}
                  height={450}
                  className="w-full h-full object-cover pointer-events-none"
                />
              ) : (
                <img
                  src={coverSrc}
                  alt={game.title}
                  width={300}
                  height={450}
                  decoding="async"
                  className="w-full h-full object-cover"
                  onError={(e) => {
                    const target = e.currentTarget;
                    if (target.src.includes(".webp")) {
                      target.src = target.src.replace(/\.webp$/i, ".png");
                    }
                  }}
                />
              )
            ) : (
              <div className="w-full h-full flex flex-col items-center justify-center text-slate-500 p-1.5 text-center">
                <PlatformIcon platform={game.platforms?.[0] || game.source} className="w-6 h-6 mb-1" />
                <span className="text-[9px]">No Poster</span>
              </div>
            )}
          </div>

          {/* Desktop (>= 620px) Foreground Header Content: Responsive FusionX Shifted Down */}
          <div
            key={`header_${game.id}`}
            data-theme-part="hero-meta"
            className="hidden @[620px]:flex absolute inset-0 translate-y-[74px] @[860px]:translate-y-[100px] px-4 @[760px]:px-6 @[880px]:px-8 pb-3 @[860px]:pb-4 items-end justify-between gap-3 @[760px]:gap-5 @[880px]:gap-6 z-10 pointer-events-none animate-game-switch"
          >
            {/* Left Column: Title + Ratings + Genres */}
            <div className="flex-1 min-w-0 space-y-1.5 @[860px]:space-y-2 pointer-events-auto">
              {/* Game Title with Client Icon */}
              <div className="flex items-center space-x-1.5 @[860px]:space-x-2">
                {iconSrc ? (
                  <img
                    src={iconSrc}
                    alt=""
                    width={16}
                    height={16}
                    decoding="async"
                    className="w-4 h-4 rounded object-contain shrink-0 drop-shadow"
                    onError={(e) => {
                      (e.target as HTMLElement).style.display = "none";
                    }}
                  />
                ) : (
                  <PlatformIcon platform={game.platforms?.[0] || game.source} className="w-3.5 h-3.5 text-slate-300 shrink-0" />
                )}
                <h1 className="text-xs @[760px]:text-sm @[880px]:text-base font-bold uppercase tracking-wider text-white drop-shadow-[0_2px_4px_rgba(0,0,0,0.9)] truncate">
                  {game.title}
                </h1>
              </div>

              {/* Ratings, Year, Platform Row - Clean Playnite aesthetic */}
              <div className="flex flex-wrap items-center gap-1.5 @[860px]:gap-2 text-[11px] @[860px]:text-xs text-slate-200 font-semibold drop-shadow">
                {/* User Score / Personal Rating */}
                {game.user_rating ? (
                  <div
                    onClick={() => onOpenEdit(activeGame)}
                    className="flex items-center space-x-1 text-white cursor-pointer hover:opacity-80 transition-opacity"
                    title={`User Score: ${game.user_rating} (Click to edit)`}
                  >
                    <span className="tracking-tighter text-xs">
                      {renderScoreStars(game.user_rating)}
                    </span>
                    <span className="font-bold text-white text-xs">{game.user_rating}</span>
                  </div>
                ) : null}

                {/* Community Score / Star Rating */}
                {game.community_score ? (
                  <div
                    className="flex items-center space-x-1 text-white"
                    title={`Community Score: ${game.community_score}%`}
                  >
                    <span className="tracking-tighter text-xs">
                      {renderScoreStars(game.community_score)}
                    </span>
                    <span className="font-bold text-white text-xs">{game.community_score}</span>
                  </div>
                ) : null}

                {/* Critic Score / Metacritic */}
                {game.critic_score ? (
                  <div
                    className="flex items-center space-x-1 text-white"
                    title={`Critic Score: ${game.critic_score}`}
                  >
                    <span className="tracking-tighter text-xs">
                      {renderScoreStars(game.critic_score)}
                    </span>
                    <span className="font-bold text-white text-xs">{game.critic_score}</span>
                  </div>
                ) : null}

                {/* Release Year */}
                {formatReleaseYear(game.release_date) && (
                  <span className="text-slate-300 font-semibold text-xs">
                    {formatReleaseYear(game.release_date)}
                  </span>
                )}

                {/* Platform */}
                <span className="text-slate-400">·</span>
                <span className="text-slate-300 font-semibold text-[11px] uppercase tracking-wide">
                  {game.platforms && game.platforms.length > 0
                    ? game.platforms.join(", ")
                    : "PC (WINDOWS)"}
                </span>

                {/* Not Installed Cloud Badge */}
                {!activeGame.is_installed && (
                  <span className="px-1.5 @[860px]:px-2 py-0.5 rounded bg-black/60 border border-slate-700 text-slate-300 text-[9px] @[860px]:text-[10px] font-bold inline-flex items-center space-x-1 shadow-sm whitespace-nowrap max-w-full">
                    <Cloud className="w-2.5 h-2.5 @[860px]:w-3 @[860px]:h-3 text-slate-400 shrink-0" />
                    <span className="truncate">NOT INSTALLED ({activeGame.source.toUpperCase()})</span>
                  </span>
                )}
              </div>

              {/* Genre Pills Row - Translucent with subtle line border & click-to-filter */}
              <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
                {game.genres.slice(0, 4).map((g) => {
                  const isSelected = selectedGenres?.includes(g);
                  return (
                    <button
                      key={g}
                      type="button"
                      onClick={() => onToggleGenre?.(g)}
                      title={`Filter by ${g}`}
                      className={`px-2.5 py-0.5 rounded-md text-[10px] font-extrabold uppercase tracking-wider shadow-sm transition-colors cursor-pointer ${
                        isSelected
                          ? "bg-white text-zinc-950 font-black ring-1 ring-white"
                          : "bg-black/35 border border-white/15 text-white hover:bg-white/15 hover:border-white/30"
                      }`}
                    >
                      {g}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Right Column: Action Widgets (Horizontal) + Anchored Cover Poster */}
            <div className="flex items-end space-x-2 @[880px]:space-x-3 shrink-0 pointer-events-auto">
              {/* Horizontal Widget Action Buttons (IN-GAME, PLATFORMS, VIDEO ON side-by-side with subtle line border & opacity) */}
              <div data-theme-part="platform-cells" className="flex flex-wrap items-center gap-1.5 @[880px]:gap-2 justify-end pb-0.5 max-w-[140px] @[760px]:max-w-[200px] @[900px]:max-w-none">
                {/* Live In-Game Player Count Box */}
                {playerCount !== null && (
                  <div
                    title="Live active concurrent players"
                    className="w-11 h-10 @[760px]:w-12 @[760px]:h-11 @[880px]:w-14 @[880px]:h-12 bg-black/35 border border-white/15 hover:border-white/25 rounded-lg @[880px]:rounded-xl flex flex-col items-center justify-center p-1 shadow-lg text-center transition-colors shrink-0"
                  >
                    <div className="text-[10px] @[880px]:text-[11px] font-bold text-white font-mono leading-none">
                      {playerCount > 9999 ? `${Math.round(playerCount / 1000)}k` : playerCount}
                    </div>
                    <div className="text-[6.5px] @[880px]:text-[7px] font-bold text-emerald-400 tracking-wider uppercase mt-0.5 @[880px]:mt-1 whitespace-nowrap">
                      IN-GAME
                    </div>
                  </div>
                )}

                {/* Platform / Source Badges (Supports Merged Multi-Platform games) */}
                {platformBadges.map((plat) => {
                  const badgeKey = plat.id + "_" + plat.gameId;
                  const isActive = activeBadge
                    ? activeBadge.id + "_" + activeBadge.gameId === badgeKey
                    : false;
                  return (
                    <button
                      key={badgeKey}
                      type="button"
                      onClick={() => setSelectedBadgeKey(badgeKey)}
                      title={
                        plat.isInstalled
                          ? `${plat.title} (Installed on PC) — Click to select`
                          : `${plat.title} (Cloud / Not Installed) — Click to select`
                      }
                      className={`w-11 h-10 @[760px]:w-12 @[760px]:h-11 @[880px]:w-14 @[880px]:h-12 rounded-lg @[880px]:rounded-xl flex flex-col items-center justify-center p-1 text-center transition-all cursor-pointer shrink-0 ${
                        isActive
                          ? "bg-white/20 border-2 border-white shadow-[0_0_15px_rgba(255,255,255,0.35)] text-white scale-105"
                          : plat.isInstalled
                          ? "bg-white/[0.08] border border-white/50 text-white/90 hover:opacity-100 opacity-80 hover:bg-white/[0.12]"
                          : "bg-black/35 border border-white/10 hover:border-white/20 text-slate-400 opacity-60 hover:opacity-90"
                      }`}
                    >
                      {plat.icon}
                      <div
                        className={`text-[6.5px] @[880px]:text-[7px] font-bold tracking-wider uppercase mt-0.5 @[880px]:mt-1 truncate max-w-full px-0.5 ${
                          isActive
                            ? "text-white font-black"
                            : plat.isInstalled
                            ? "text-slate-100"
                            : "text-slate-400"
                        }`}
                      >
                        {plat.label}
                      </div>
                    </button>
                  );
                })}
              </div>

              {/* Anchored Vertical Cover Poster - Scales cleanly across container widths */}
              <div
                role="button"
                data-gamepad-atomic="true"
                onClick={() => {
                  if (onOpenSteamGridDB) {
                    onOpenSteamGridDB(activeGame);
                  } else {
                    setIsSteamGridDBOpen(true);
                  }
                }}
                onContextMenu={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  if (onOpenContextMenu) {
                    onOpenContextMenu(activeGame, e.clientX, e.clientY);
                  } else {
                    setIsActionMenuOpen(true);
                  }
                }}
                title="Left click to change artwork, right click for options"
                className="group relative w-[128px] @[740px]:w-[160px] @[880px]:w-[200px] aspect-[2/3] rounded-xl overflow-hidden shadow-2xl transition-shadow cursor-pointer hover:ring-1 hover:ring-white/40 hover:shadow-black/80 bg-black/40 shrink-0 border-0 isolated-widget"
              >
                {/* FusionX Corner-to-Corner Shine Overlay */}
                <div className="card-shine-container">
                  <div className="card-shine-beam" />
                </div>

                {coverSrc ? (
                  isVideoSrc(coverSrc) ? (
                    <video
                      ref={(el) => {
                        if (el) {
                          el.defaultMuted = true;
                          el.muted = true;
                          if (el.paused) el.play().catch(() => {});
                        }
                      }}
                      src={coverSrc}
                      poster={getStaticFallbackCover(coverSrc)}
                      autoPlay
                      loop
                      muted
                      playsInline
                      onLoadedData={(e) => {
                        const el = e.currentTarget;
                        el.defaultMuted = true;
                        el.muted = true;
                        if (el.paused) el.play().catch(() => {});
                      }}
                      width={400}
                      height={600}
                      className="w-full h-full object-cover pointer-events-none"
                    />
                  ) : (
                    <img
                      src={coverSrc}
                      alt={game.title}
                      width={400}
                      height={600}
                      decoding="async"
                      className="w-full h-full object-cover"
                      onError={(e) => {
                        const target = e.currentTarget;
                        if (target.src.includes(".webp")) {
                          target.src = target.src.replace(/\.webp$/i, ".png");
                        }
                      }}
                    />
                  )
                ) : (
                  <div className="w-full h-full flex flex-col items-center justify-center text-slate-500 p-2 text-center">
                    <PlatformIcon platform={game.platforms?.[0] || game.source} className="w-8 h-8 mb-1" />
                    <span className="text-[10px]">No Poster</span>
                  </div>
                )}

                {/* Hover overlay hint */}
                <div className="absolute inset-0 bg-black/75 opacity-0 group-hover:opacity-100 transition-opacity flex flex-col items-center justify-center p-2 text-center">
                  <Sparkles className="w-4 h-4 text-white mb-1" />
                  <span className="text-[10px] font-bold text-white leading-tight">
                    Change Artwork
                  </span>
                  <span className="text-[8px] text-slate-300 mt-0.5">SteamGridDB</span>
                </div>
              </div>
            </div>
          </div>
        </div>

        {/* Compact (< 620px) Scaled (~55-60%) Metadata + Platform Cells & Scrollable Stats Block below Hero */}
        <div
          key={`compact_meta_${game.id}`}
          className="@[620px]:hidden px-3 pt-0.5 pb-1 space-y-1.5 animate-game-switch"
        >
          {/* Balanced Left Metadata + Right Platform Cells Row */}
          <div className="flex flex-wrap sm:flex-nowrap items-end justify-between gap-x-2 gap-y-1.5">
            {/* Left: Title + Scores + Genres */}
            <div className="flex-1 min-w-0 space-y-0.5">
              <div className="flex items-center space-x-1.5">
                {iconSrc ? (
                  <img
                    src={iconSrc}
                    alt=""
                    width={13}
                    height={13}
                    decoding="async"
                    className="w-3 h-3 rounded object-contain shrink-0 drop-shadow"
                    onError={(e) => {
                      (e.target as HTMLElement).style.display = "none";
                    }}
                  />
                ) : (
                  <PlatformIcon platform={game.platforms?.[0] || game.source} className="w-3 h-3 text-slate-300 shrink-0" />
                )}
                <h1 className="text-[11px] sm:text-xs font-bold uppercase tracking-wider text-white leading-tight truncate drop-shadow-[0_2px_4px_rgba(0,0,0,0.9)]">
                  {game.title}
                </h1>
              </div>

              {/* Compact inline ratings + year + cloud pill */}
              <div className="flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-[10px] text-slate-300 font-semibold">
                {game.user_rating ? (
                  <button
                    type="button"
                    onClick={() => onOpenEdit(activeGame)}
                    className="inline-flex items-center space-x-0.5 text-amber-300 hover:opacity-80 cursor-pointer"
                    title={`User Score: ${game.user_rating}`}
                  >
                    <Star className="w-2.5 h-2.5 fill-amber-300 text-amber-300" />
                    <span className="font-bold">{game.user_rating}</span>
                  </button>
                ) : null}

                {game.community_score ? (
                  <span className="inline-flex items-center space-x-0.5 text-white" title={`Community Score: ${game.community_score}%`}>
                    <Star className="w-2.5 h-2.5 fill-white/80 text-white/80" />
                    <span className="font-bold">{game.community_score}</span>
                  </span>
                ) : null}

                {game.critic_score ? (
                  <span className="inline-flex items-center space-x-0.5 text-slate-200" title={`Critic Score: ${game.critic_score}`}>
                    <span className="text-[9.5px] text-slate-400 font-bold">MC</span>
                    <span className="font-bold">{game.critic_score}</span>
                  </span>
                ) : null}

                {formatReleaseYear(game.release_date) && (
                  <span className="text-slate-300 font-semibold">
                    {formatReleaseYear(game.release_date)}
                  </span>
                )}

                {!activeGame.is_installed && (
                  <span className="px-1.5 py-0.5 rounded bg-black/50 border border-white/10 text-slate-300 text-[9px] font-bold inline-flex items-center space-x-1 whitespace-nowrap">
                    <Cloud className="w-2.5 h-2.5 text-slate-400 shrink-0" />
                    <span>NOT INSTALLED ({activeGame.source.toUpperCase()})</span>
                  </span>
                )}
              </div>

              {/* Genre Pills */}
              {game.genres.length > 0 && (
                <div className="flex flex-wrap items-center gap-1 pt-0.5">
                  {game.genres.slice(0, 4).map((g) => {
                    const isSelected = selectedGenres?.includes(g);
                    return (
                      <button
                        key={g}
                        type="button"
                        onClick={() => onToggleGenre?.(g)}
                        title={`Filter by ${g}`}
                        className={`px-2 py-0.5 rounded-md text-[9.5px] font-extrabold uppercase tracking-wider shadow-sm transition-colors cursor-pointer ${
                          isSelected
                            ? "bg-white text-zinc-950 font-black ring-1 ring-white"
                            : "bg-black/35 border border-white/15 text-white hover:bg-white/15 hover:border-white/30"
                        }`}
                      >
                        {g}
                      </button>
                    );
                  })}
                </div>
              )}
            </div>

            {/* Right: Platform / Store Cells right-aligned cleanly beside metadata */}
            {(playerCount !== null || platformBadges.length > 0) && (
              <div data-theme-part="platform-cells" className="flex items-center justify-end gap-1.5 shrink-0 flex-wrap max-w-full sm:max-w-[52%]">
                {playerCount !== null && (
                  <div
                    title="Live active concurrent players"
                    className="h-7 min-w-[36px] px-1 bg-black/35 border border-white/15 rounded-md flex flex-col items-center justify-center text-center shrink-0"
                  >
                    <div className="text-[9px] font-bold text-white font-mono leading-none">
                      {playerCount > 9999 ? `${Math.round(playerCount / 1000)}k` : playerCount}
                    </div>
                    <div className="text-[6px] font-bold text-emerald-400 tracking-wider uppercase mt-0.5 whitespace-nowrap">
                      IN-GAME
                    </div>
                  </div>
                )}

                {platformBadges.map((plat) => {
                  const badgeKey = plat.id + "_" + plat.gameId;
                  const isActive = activeBadge
                    ? activeBadge.id + "_" + activeBadge.gameId === badgeKey
                    : false;
                  return (
                    <button
                      key={`compact_${badgeKey}`}
                      type="button"
                      onClick={() => setSelectedBadgeKey(badgeKey)}
                      className={`h-7 min-w-[36px] px-1 rounded-md flex flex-col items-center justify-center text-center transition-all cursor-pointer shrink-0 ${
                        isActive
                          ? "bg-white/20 border-2 border-white shadow-[0_0_10px_rgba(255,255,255,0.3)] text-white"
                          : plat.isInstalled
                          ? "bg-white/[0.08] border border-white/40 text-white/90 opacity-85"
                          : "bg-black/35 border border-white/10 text-slate-400 opacity-65"
                      }`}
                    >
                      <span className="scale-75 flex items-center justify-center leading-none">{plat.icon}</span>
                      <div
                        className={`text-[6px] font-bold tracking-wider uppercase leading-none truncate max-w-[40px] ${
                          isActive ? "text-white font-black" : plat.isInstalled ? "text-slate-100" : "text-slate-400"
                        }`}
                      >
                        {plat.label}
                      </div>
                    </button>
                  );
                })}
              </div>
            )}
          </div>

          {/* Compact Scrollable Stats Strip (Status / Last Played / Time Played) */}
          <div className="grid grid-cols-3 gap-1.5 px-2 py-1 rounded-lg bg-white/[0.04] border border-white/10">
            <div className="flex items-center space-x-1.5 min-w-0">
              {effectiveStatus.iconName === "Crown" && <Crown className="w-3.5 h-3.5 text-amber-400 shrink-0" />}
              {effectiveStatus.iconName === "ShieldCheck" && <ShieldCheck className="w-3.5 h-3.5 text-emerald-400 shrink-0" />}
              {effectiveStatus.iconName === "Target" && <Target className="w-3.5 h-3.5 text-purple-400 shrink-0" />}
              {effectiveStatus.iconName === "Flame" && <Flame className="w-3.5 h-3.5 text-cyan-400 shrink-0" />}
              {effectiveStatus.iconName === "Clock" && <Clock className="w-3.5 h-3.5 text-orange-400 shrink-0" />}
              {effectiveStatus.iconName === "CircleDot" && <CircleDot className="w-3.5 h-3.5 text-slate-400 shrink-0" />}
              <div className="min-w-0">
                <div className="text-[8px] text-slate-400 uppercase font-bold tracking-wider flex items-center gap-1">
                  <span>Status</span>
                  {effectiveStatus.isAuto && (
                    <span className="text-[7px] px-1 rounded bg-white/10 text-zinc-300 font-mono">Auto</span>
                  )}
                </div>
                <div className="font-extrabold text-slate-100 text-[11px] truncate leading-tight">
                  {effectiveStatus.status}
                </div>
              </div>
            </div>

            <div className="flex items-center space-x-1.5 min-w-0">
              <Calendar className="w-3.5 h-3.5 text-slate-400 shrink-0" />
              <div className="min-w-0">
                <div className="text-[8px] text-slate-400 uppercase font-bold tracking-wider">Last Played</div>
                <div className="font-extrabold text-slate-100 font-mono text-[11px] truncate leading-tight">
                  {formatLastPlayed(activeGame.last_played, lastPlayedDateFormat)}
                </div>
              </div>
            </div>

            <div className="flex items-center space-x-1.5 min-w-0">
              <Clock className="w-3.5 h-3.5 text-slate-400 shrink-0" />
              <div className="min-w-0">
                <div className="text-[8px] text-slate-400 uppercase font-bold tracking-wider">Time Played</div>
                <div className="font-extrabold text-slate-100 font-mono text-[11px] truncate leading-tight">
                  {formatPlaytime(activeGame.playtime_seconds)}
                </div>
              </div>
            </div>
          </div>
        </div>



        {/* Main Workspace: Container-Responsive 2-Column Layout */}
        <div className="px-3.5 @[620px]:px-4 @[760px]:px-6 @[880px]:px-8 pt-2 pb-5 grid grid-cols-1 @[680px]:grid-cols-12 gap-4 @[880px]:gap-6">
          {/* Left Column: Media Showcase + 3 Tabs (Overview, Achievements, News) (~65%) */}
          <div className="min-w-0 @[680px]:col-span-7 @[900px]:col-span-8 space-y-5">
            {/* Media Showcase: Video Trailer (NO still image fallback, hidden completely when no trailer) */}
            {activeTrailer && (
              <div className="space-y-2">
                {/* Video Trailer Container */}
                <div className="isolated-widget relative rounded-xl overflow-hidden border border-white/10 shadow-xl bg-black/65 aspect-video flex items-center justify-center group">
                  {(() => {
                    const ytEmbed = getYouTubeEmbedUrl(
                      activeTrailer.url,
                      trailerAutoplay,
                      trailerMuted
                    );
                    if (ytEmbed) {
                      return (
                        <iframe
                          src={ytEmbed}
                          title={activeTrailer.name || "Game Trailer"}
                          className="w-full h-full border-0 rounded-xl"
                          referrerPolicy="strict-origin-when-cross-origin"
                          allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture"
                          allowFullScreen
                          onLoad={(e) => {
                            try {
                              e.currentTarget.contentWindow?.postMessage(
                                JSON.stringify({
                                  event: "command",
                                  func: "setVolume",
                                  args: [Math.max(0, Math.min(100, Math.round(trailerVolume)))],
                                }),
                                "*"
                              );
                            } catch {}
                          }}
                        />
                      );
                    }
                    return (
                      <VideoPlayer
                        key={activeTrailer.url}
                        src={activeTrailer.url}
                        poster={activeTrailer.thumbnail}
                        controls
                        autoPlay={trailerAutoplay}
                        muted={trailerMuted}
                        volume={trailerVolume}
                        loop
                        className="w-full h-full object-cover rounded-xl"
                      />
                    );
                  })()}

                  {/* Watermark Badges */}
                  {game.age_rating && (
                    <div className="absolute bottom-3 left-3 px-2 py-0.5 rounded-md bg-black/85 border border-white/10 text-slate-200 font-extrabold text-[11px] shadow-md flex items-center space-x-1 pointer-events-none">
                      <ShieldAlert className="w-3 h-3 text-slate-400" />
                      <span>{game.age_rating}</span>
                    </div>
                  )}

                  {/* Edit Trailer Button Overlay (Hover) */}
                  <div className="absolute top-3 right-3 opacity-0 group-hover:opacity-100 transition-opacity z-20">
                    <button
                      onClick={() => (onOpenTrailers ? onOpenTrailers(game) : setIsTrailerModalOpen(true))}
                      title="Manage Trailers"
                      className="px-2.5 py-1 rounded-lg bg-black/85 hover:bg-black text-white text-[10px] font-bold border border-white/20 shadow-md flex items-center space-x-1 cursor-pointer"
                    >
                      <Film className="w-3 h-3 theme-accent-text" />
                      <span>Manage Trailers</span>
                    </button>
                  </div>
                </div>

                {/* Multiple Trailers Switcher Tabs (if more than 1 trailer) */}
                {trailers.length > 1 && (
                  <div className="flex items-center space-x-1.5 overflow-x-auto pb-1 text-xs">
                    {trailers.map((t, i) => (
                      <button
                        key={i}
                        onClick={() => setSelectedTrailerIndex(i)}
                        className={`px-3 py-1 rounded-lg text-xs font-semibold transition-all cursor-pointer whitespace-nowrap ${
                          selectedTrailerIndex === i
                            ? "bg-white/20 text-white border border-white/30"
                            : "bg-black/30 text-slate-400 hover:text-slate-200 border border-white/5"
                        }`}
                      >
                        {t.name || `Trailer ${i + 1}`}
                      </button>
                    ))}
                    <button
                      onClick={() => (onOpenTrailers ? onOpenTrailers(game) : setIsTrailerModalOpen(true))}
                      title="Add or edit trailers"
                      className="p-1 text-slate-400 hover:text-white rounded-lg hover:bg-white/10 transition-colors cursor-pointer"
                    >
                      <Plus className="w-3.5 h-3.5" />
                    </button>
                  </div>
                )}
              </div>
            )}

            {/* Content Tabs Navigation: Clean Playnite Style with White Underline */}
            <div
              data-theme-part="details-tabs"
              data-gamepad-tabs="true"
              className="border-b border-white/10 flex items-center space-x-4 @[760px]:space-x-6 @[880px]:space-x-8 select-none pt-0.5 @[620px]:pt-2 overflow-x-auto @[760px]:overflow-visible"
            >
              <button
                onClick={() => setActiveTab("overview")}
                data-gamepad-tab-active={activeTab === "overview" ? "true" : undefined}
                className={`pb-1.5 @[620px]:pb-2.5 @[880px]:pb-3 text-[10px] @[620px]:text-xs font-bold uppercase tracking-wider transition-all cursor-pointer relative whitespace-nowrap ${
                  activeTab === "overview"
                    ? "text-white"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                Overview
                {activeTab === "overview" && (
                  <div
                    className="absolute bottom-0 left-0 right-0 h-0.5 rounded-full shadow-sm"
                    style={{ backgroundColor: "var(--app-accent-color, #ffffff)" }}
                  />
                )}
              </button>

              <button
                onClick={() => setActiveTab("achievements")}
                data-gamepad-tab-active={activeTab === "achievements" ? "true" : undefined}
                className={`pb-1.5 @[620px]:pb-2.5 @[880px]:pb-3 text-[10px] @[620px]:text-xs font-bold uppercase tracking-wider transition-all cursor-pointer relative whitespace-nowrap ${
                  activeTab === "achievements"
                    ? "text-white"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                Achievements
                {activeTab === "achievements" && (
                  <div
                    className="absolute bottom-0 left-0 right-0 h-0.5 rounded-full shadow-sm"
                    style={{ backgroundColor: "var(--app-accent-color, #ffffff)" }}
                  />
                )}
              </button>

              <button
                onClick={() => setActiveTab("news")}
                data-gamepad-tab-active={activeTab === "news" ? "true" : undefined}
                className={`pb-1.5 @[620px]:pb-2.5 @[880px]:pb-3 text-[10px] @[620px]:text-xs font-bold uppercase tracking-wider transition-all cursor-pointer relative flex items-center space-x-1.5 @[880px]:space-x-2 whitespace-nowrap ${
                  activeTab === "news"
                    ? "text-white"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                <span>News</span>
                {newsItems.length > 0 && (
                  <span className="text-[10px] px-1.5 py-0.2 rounded-full bg-white/15 text-white font-mono">
                    {newsItems.length}
                  </span>
                )}
                {activeTab === "news" && (
                  <div
                    className="absolute bottom-0 left-0 right-0 h-0.5 rounded-full shadow-sm"
                    style={{ backgroundColor: "var(--app-accent-color, #ffffff)" }}
                  />
                )}
              </button>
            </div>

            {/* Tab Body */}
            <div>
              {/* Tab 1: Overview */}
              {activeTab === "overview" && (
                <div className="space-y-4">
                  <SteamDescription
                    html={game.description}
                    fallbackText="No description available yet. Open Game Properties -> Download Metadata to fetch rich store details."
                  />
                </div>
              )}

              {/* Tab 2: Achievements (Full Showcase) */}
              {activeTab === "achievements" && (
                <AchievementsTab key={achievementTargetGame.id} game={achievementTargetGame} />
              )}

              {/* Tab 3: News & Activity Feed (Terraria Style) */}
              {activeTab === "news" && (
                <div className="space-y-5">
                  {isLoadingNews ? (
                    <div className="flex flex-col items-center justify-center py-16 space-y-3 text-zinc-400 text-xs">
                      <Loader2 className="w-6 h-6 animate-spin theme-accent-text" />
                      <span>Fetching latest news and patch notes...</span>
                    </div>
                  ) : newsItems.length === 0 ? (
                    <div className="p-8 bg-black/35 border border-white/10 rounded-2xl text-center space-y-2">
                      <Newspaper className="w-8 h-8 text-zinc-600 mx-auto" />
                      <p className="text-xs text-zinc-400">
                        No news articles or changelogs found for this game.
                      </p>
                      {steamAppId && (
                        <button
                          onClick={() =>
                            handleOpenLink(`https://store.steampowered.com/news/app/${steamAppId}`)
                          }
                          className="text-xs text-zinc-300 hover:text-white underline inline-flex items-center space-x-1 cursor-pointer"
                        >
                          <span>Open Steam News Hub</span>
                          <ExternalLink className="w-3 h-3" />
                        </button>
                      )}
                    </div>
                  ) : (
                    <div className="space-y-6">
                      {/* Top Featured Hero Card */}
                      {(() => {
                        const featured = newsItems[0];
                        const bannerImg = featured.image_url || featured.banner_image;
                        return (
                          <div
                            role="button"
                            data-gamepad-atomic="true"
                            onClick={() => setSelectedArticle(featured)}
                            className="isolated-widget group relative rounded-2xl overflow-hidden border border-white/10 bg-black/45 hover:border-white/25 shadow-2xl transition-colors cursor-pointer"
                          >
                            {bannerImg && (
                              <div className="relative w-full aspect-[21/9] sm:aspect-[2.4/1] max-h-[280px] overflow-hidden bg-black/60">
                                <img
                                  src={bannerImg}
                                  alt=""
                                  decoding="async"
                                  onError={(e) => {
                                    const el = e.currentTarget;
                                    el.style.display = "none";
                                    const parent = el.parentElement;
                                    if (parent) parent.style.display = "none";
                                  }}
                                  className="w-full h-full object-cover transition-transform duration-500 group-hover:scale-105"
                                />
                                <div className="absolute inset-0 bg-gradient-to-t from-[#0e0e11] via-black/40 to-transparent" />
                              </div>
                            )}

                            <div className="p-5 sm:p-6 space-y-3">
                              <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                                <div className="flex items-center space-x-2">
                                  <span
                                    className="px-2.5 py-0.5 rounded-full font-extrabold text-[10px] tracking-wider uppercase border"
                                    style={{
                                      backgroundColor: "color-mix(in srgb, var(--app-accent-color, #783efe) 20%, transparent)",
                                      borderColor: "color-mix(in srgb, var(--app-accent-color, #783efe) 35%, transparent)",
                                      color: "var(--app-accent-color, #783efe)",
                                    }}
                                  >
                                    {featured.category || "MAJOR UPDATE"}
                                  </span>
                                  <span className="text-zinc-400 font-mono text-[11px]">
                                    {new Date(featured.date * 1000).toLocaleDateString(undefined, {
                                      year: "numeric",
                                      month: "short",
                                      day: "numeric",
                                    })}
                                  </span>
                                </div>
                                <span className="text-[11px] text-zinc-500">
                                  By {featured.author}
                                </span>
                              </div>

                              <h3 className="text-base sm:text-lg font-black text-white transition-colors line-clamp-2">
                                {featured.title}
                              </h3>

                              <p className="text-xs text-zinc-300 leading-relaxed line-clamp-3">
                                {formatNewsExcerpt(featured.contents)}
                              </p>

                              <div className="pt-2 flex items-center justify-between">
                                <span
                                  className="text-xs font-bold flex items-center space-x-1.5"
                                  style={{ color: "var(--app-accent-color, #783efe)" }}
                                >
                                  <span>Read Full Changelog</span>
                                  <span>→</span>
                                </span>
                                {featured.url && (
                                  <button
                                    onClick={(e) => {
                                      e.stopPropagation();
                                      handleOpenLink(featured.url);
                                    }}
                                    className="text-[11px] text-zinc-400 hover:text-white flex items-center space-x-1 cursor-pointer"
                                  >
                                    <span>Steam Hub</span>
                                    <ExternalLink className="w-3 h-3" />
                                  </button>
                                )}
                              </div>
                            </div>
                          </div>
                        );
                      })()}

                      {/* Subsequent News & Activity Cards */}
                      {newsItems.length > 1 && (
                        <div className="space-y-3">
                          <h4 className="text-xs font-bold uppercase tracking-wider text-zinc-400 pt-2 border-t border-white/10">
                            Recent Events & Updates
                          </h4>
                          <div className="grid grid-cols-1 md:grid-cols-2 gap-3.5">
                            {newsItems.slice(1).map((item) => {
                              const bannerImg = item.image_url || item.banner_image;
                              return (
                                <div
                                  key={item.gid}
                                  role="button"
                                  data-gamepad-atomic="true"
                                  onClick={() => setSelectedArticle(item)}
                                  className="isolated-widget group p-4 bg-black/40 border border-white/10 hover:border-white/20 rounded-2xl space-y-2.5 transition-colors shadow-md cursor-pointer hover:bg-black/55 flex flex-col justify-between"
                                >
                                  <div className="space-y-2">
                                    {bannerImg && (
                                      <div className="w-full aspect-[16/9] max-h-[140px] rounded-xl overflow-hidden border border-white/5 bg-black/40 mb-2">
                                        <img
                                          src={bannerImg}
                                          alt=""
                                          loading="lazy"
                                          decoding="async"
                                          onError={(e) => {
                                            const el = e.currentTarget;
                                            el.style.display = "none";
                                            const parent = el.parentElement;
                                            if (parent) parent.style.display = "none";
                                          }}
                                          className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-105"
                                        />
                                      </div>
                                    )}
                                    <div className="flex items-center justify-between text-xs">
                                      <span className="px-2 py-0.5 rounded-full bg-white/10 text-zinc-300 font-bold text-[10px] uppercase tracking-wider">
                                        {item.category || item.feedlabel || "Update"}
                                      </span>
                                      <span className="text-zinc-500 font-mono text-[11px]">
                                        {new Date(item.date * 1000).toLocaleDateString(undefined, {
                                          month: "short",
                                          day: "numeric",
                                          year: "numeric",
                                        })}
                                      </span>
                                    </div>
                                    <h5 className="text-xs font-bold text-white group-hover:theme-accent-text transition-colors line-clamp-2">
                                      {item.title}
                                    </h5>
                                    <p className="text-[11px] text-zinc-400 leading-relaxed line-clamp-2">
                                      {formatNewsExcerpt(item.contents)}
                                    </p>
                                  </div>
                                  <div className="pt-2 flex items-center justify-between border-t border-white/5 text-[11px]">
                                    <span
                                      className="font-medium hover:underline"
                                      style={{ color: "var(--app-accent-color, #783efe)" }}
                                    >
                                      View Article
                                    </span>
                                    <span className="text-zinc-500">By {item.author}</span>
                                  </div>
                                </div>
                              );
                            })}
                          </div>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              )}
            </div>
          </div>

          {/* Right Column: HowLongToBeat + Details Table (~35%) */}
          <div className="min-w-0 @[680px]:col-span-5 @[900px]:col-span-4 space-y-6">
            {/* 1. HowLongToBeat Widget */}
            <HowLongToBeatWidget
              mainStoryHours={hltbData.main}
              mainExtraHours={hltbData.extra}
              completionistHours={hltbData.completionist}
              isLoading={isLoadingHltb}
            />

            {/* 2. Details Card - Matches Playnite FusionX reference (No Text Clipping) */}
            <div className="isolated-widget bg-black/25 border border-white/10 rounded-xl p-4 shadow-xl space-y-3 select-none text-xs">
              <h3 className="text-xs font-bold text-white border-b border-white/10 pb-2 uppercase tracking-wider">
                Details
              </h3>

              <div className="space-y-2 text-[11px]">
                {/* Series */}
                <div className="flex items-center justify-between gap-2 min-w-0">
                  <span className="text-slate-400 flex items-center space-x-1.5 shrink-0">
                    <Tag className="w-3 h-3 text-slate-400" />
                    <span>Series</span>
                  </span>
                  <span className="px-2 py-0.5 rounded bg-white/5 border border-white/10 text-slate-200 font-semibold truncate text-right max-w-[140px]">
                    {game.series || game.title}
                  </span>
                </div>

                {/* Developer */}
                <div className="flex items-center justify-between gap-2 min-w-0">
                  <span className="text-slate-400 flex items-center space-x-1.5 shrink-0">
                    <User className="w-3 h-3 text-slate-400" />
                    <span>Developer</span>
                  </span>
                  {game.developer ? (
                    <button
                      type="button"
                      onClick={() => onToggleDeveloper?.(game.developer!)}
                      title={`Filter by ${game.developer}`}
                      className={`px-2 py-0.5 rounded border text-[11px] truncate text-right max-w-[140px] transition-all cursor-pointer ${
                        selectedDevelopers?.includes(game.developer)
                          ? "bg-white text-zinc-950 font-bold border-white"
                          : "bg-white/5 border-white/10 text-slate-200 hover:bg-white/15 hover:text-white"
                      }`}
                    >
                      {game.developer}
                    </button>
                  ) : (
                    <span className="px-2 py-0.5 rounded bg-white/5 border border-white/10 text-slate-400 truncate text-right max-w-[140px]">
                      —
                    </span>
                  )}
                </div>

                {/* Publisher */}
                <div className="flex items-center justify-between gap-2 min-w-0">
                  <span className="text-slate-400 flex items-center space-x-1.5 shrink-0">
                    <Building className="w-3 h-3 text-slate-400" />
                    <span>Publisher</span>
                  </span>
                  <span className="px-2 py-0.5 rounded bg-white/5 border border-white/10 text-slate-200 font-semibold truncate text-right max-w-[140px]">
                    {game.publisher || "—"}
                  </span>
                </div>

                {/* Age Rating */}
                <div className="flex items-center justify-between gap-2 min-w-0">
                  <span className="text-slate-400 flex items-center space-x-1.5 shrink-0">
                    <ShieldAlert className="w-3 h-3 text-slate-400" />
                    <span>Age Rating</span>
                  </span>
                  <span className="px-2 py-0.5 rounded bg-white/5 border border-white/10 text-slate-200 font-bold text-right">
                    {game.age_rating || "All Ages"}
                  </span>
                </div>

                {/* Date Added */}
                <div className="flex items-center justify-between gap-2 min-w-0">
                  <span className="text-slate-400 flex items-center space-x-1.5 shrink-0">
                    <Calendar className="w-3 h-3 text-slate-400" />
                    <span>Date Added</span>
                  </span>
                  <span className="text-slate-300 font-mono text-right truncate">
                    {game.date_added || "—"}
                  </span>
                </div>

                {/* Recent Activity */}
                <div className="flex items-center justify-between gap-2 min-w-0">
                  <span className="text-slate-400 flex items-center space-x-1.5 shrink-0">
                    <Clock className="w-3 h-3 text-slate-400" />
                    <span>Recent Activity</span>
                  </span>
                  <span className="text-slate-300 font-mono text-right truncate">
                    {formatLastPlayed(activeGame.last_played, lastPlayedDateFormat)}
                  </span>
                </div>

                {/* Size on Disk */}
                {game.size_on_disk && game.size_on_disk > 0 && (
                  <div className="flex items-center justify-between gap-2 min-w-0">
                    <span className="text-slate-400 flex items-center space-x-1.5 shrink-0">
                      <HardDrive className="w-3 h-3 text-slate-400" />
                      <span>Size on Disk</span>
                    </span>
                    <span className="text-slate-300 font-mono text-right truncate">
                      {formatFileSize(game.size_on_disk)}
                    </span>
                  </div>
                )}

                {/* Source */}
                <div className="flex items-center justify-between gap-2 min-w-0">
                  <span className="text-slate-400 flex items-center space-x-1.5 shrink-0">
                    <HardDrive className="w-3 h-3 text-slate-400" />
                    <span>Source</span>
                  </span>
                  <button
                    type="button"
                    onClick={() => onToggleSource?.(activeGame.source)}
                    title={`Filter by ${activeGame.source}`}
                    className={`px-2 py-0.5 rounded border text-[11px] font-semibold text-right transition-all cursor-pointer ${
                      selectedSources?.includes(activeGame.source)
                        ? "bg-white text-zinc-950 font-bold border-white"
                        : "bg-white/5 border-white/10 text-slate-200 hover:bg-white/15 hover:text-white"
                    }`}
                  >
                    {activeGame.source}
                  </button>
                </div>

                {/* Genres & Tags */}
                {game.genres && game.genres.length > 0 && (
                  <div className="pt-2 border-t border-white/10 space-y-1.5">
                    <div className="text-slate-400 text-[10px] flex items-center space-x-1">
                      <Tag className="w-3 h-3 text-slate-400" />
                      <span>Genres & Tags</span>
                    </div>
                    <div className="flex flex-wrap gap-1">
                      {game.genres.map((g) => {
                        const isSelected = selectedGenres?.includes(g);
                        return (
                          <button
                            key={g}
                            type="button"
                            onClick={() => onToggleGenre?.(g)}
                            title={`Filter by ${g}`}
                            className={`px-2 py-0.5 rounded text-[10px] font-medium transition-all cursor-pointer ${
                              isSelected
                                ? "bg-white text-zinc-950 font-bold ring-1 ring-white"
                                : "bg-white/5 border border-white/10 text-slate-300 hover:bg-white/15 hover:text-white"
                            }`}
                          >
                            {g}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}

                {/* User Score */}
                {game.user_rating ? (
                  <div className="flex items-center justify-between gap-2 min-w-0">
                    <span className="text-slate-400 flex items-center space-x-1.5 shrink-0">
                      <Star className="w-3 h-3 text-slate-400" />
                      <span>User Score</span>
                    </span>
                    <span className="text-slate-200 font-bold font-mono text-right">
                      {game.user_rating}
                    </span>
                  </div>
                ) : null}

                {/* Community Score */}
                <div className="flex items-center justify-between gap-2 min-w-0">
                  <span className="text-slate-400 flex items-center space-x-1.5 shrink-0">
                    <Star className="w-3 h-3 text-slate-400" />
                    <span>Community Score</span>
                  </span>
                  <span className="text-slate-200 font-bold font-mono text-right">
                    {game.community_score ? `${game.community_score}` : "—"}
                  </span>
                </div>

                {/* Critic Score */}
                <div className="flex items-center justify-between gap-2 min-w-0">
                  <span className="text-slate-400 flex items-center space-x-1.5 shrink-0">
                    <Award className="w-3 h-3 text-slate-400" />
                    <span>Critic Score</span>
                  </span>
                  <span className="text-slate-200 font-bold font-mono text-right">
                    {game.critic_score ? `${game.critic_score}` : "—"}
                  </span>
                </div>

                {/* Installation Folder */}
                {(game.install_directory || game.executable_path) && (
                  <div className="pt-2 border-t border-white/10 space-y-1">
                    <div className="text-slate-400 text-[10px] flex items-center space-x-1">
                      <HardDrive className="w-3 h-3 text-slate-400" />
                      <span>Installation Folder</span>
                    </div>
                    <button
                      type="button"
                      onClick={() => {
                        const target =
                          game.install_directory ||
                          (game.executable_path
                            ? game.executable_path.substring(
                                0,
                                Math.max(
                                  game.executable_path.lastIndexOf("\\"),
                                  game.executable_path.lastIndexOf("/")
                                )
                              )
                            : "");
                        if (target) {
                          invoke("open_in_explorer", { path: target }).catch((err) =>
                            console.warn("Failed to open explorer:", err)
                          );
                        }
                      }}
                      title={`Click to open in Explorer: ${game.install_directory || game.executable_path}`}
                      className="text-[10px] text-slate-400 hover:text-white font-mono truncate text-left w-full transition-colors cursor-pointer block"
                    >
                      {game.install_directory || game.executable_path}
                    </button>
                  </div>
                )}

                {/* Save Location & Cloud Saves */}
                <div className="pt-2 border-t border-white/10 space-y-1">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-slate-400 text-[10px] flex items-center space-x-1">
                      <Cloud className="w-3 h-3 text-slate-400" />
                      <span>Save Location</span>
                    </span>
                    {onOpenSaveManager && (
                      <button
                        type="button"
                        onClick={() => onOpenSaveManager(activeGame)}
                        title="Manage Save Locations & Cloud Saves"
                        className="text-[10px] text-slate-300 hover:text-white flex items-center space-x-1 transition-colors cursor-pointer"
                      >
                        {saveState?.sync_status === "peer_ahead" ? (
                          <span className="w-1.5 h-1.5 rounded-full bg-amber-400" />
                        ) : saveState?.cloud_save_enabled ? (
                          <span className="w-1.5 h-1.5 rounded-full bg-emerald-400" />
                        ) : null}
                        <span>Cloud Saves</span>
                      </button>
                    )}
                  </div>

                  {saveState && saveState.save_paths.length > 0 ? (
                    <div className="space-y-0.5">
                      {saveState.save_paths.slice(0, 2).map((sp) => (
                        <button
                          key={sp.path}
                          type="button"
                          onClick={() => {
                            if (sp.exists) {
                              invoke("open_in_explorer", { path: sp.path }).catch((err) =>
                                console.warn("Failed to open explorer:", err)
                              );
                            } else {
                              onOpenSaveManager?.(activeGame);
                            }
                          }}
                          title={
                            sp.exists
                              ? `Click to open in Explorer: ${sp.path}`
                              : `Predicted path (not created yet): ${sp.path}`
                          }
                          className={`text-[10px] font-mono truncate text-left w-full transition-colors cursor-pointer block ${
                            sp.exists
                              ? "text-slate-400 hover:text-white"
                              : "text-slate-500 hover:text-slate-300 italic"
                          }`}
                        >
                          {sp.path}
                        </button>
                      ))}
                      {saveState.save_paths.length > 2 && onOpenSaveManager && (
                        <button
                          type="button"
                          onClick={() => onOpenSaveManager(activeGame)}
                          className="text-[10px] text-slate-400 hover:text-white cursor-pointer"
                        >
                          +{saveState.save_paths.length - 2} more in Save Manager
                        </button>
                      )}
                    </div>
                  ) : (
                    <button
                      type="button"
                      onClick={() => onOpenSaveManager?.(activeGame)}
                      className="text-[10px] text-slate-500 hover:text-white text-left w-full transition-colors cursor-pointer block"
                    >
                      Not detected — Set path
                    </button>
                  )}
                </div>

                {/* Config Location (shown conditionally when found or routed) */}
                {saveState && saveState.config_paths.length > 0 && (
                  <div className="pt-2 border-t border-white/10 space-y-1">
                    <div className="text-slate-400 text-[10px] flex items-center space-x-1">
                      <Settings className="w-3 h-3 text-slate-400" />
                      <span>Config Location</span>
                    </div>
                    {saveState.config_paths.slice(0, 1).map((cp) => (
                      <button
                        key={cp.path}
                        type="button"
                        onClick={() => {
                          if (cp.exists) {
                            invoke("open_in_explorer", { path: cp.path }).catch((err) =>
                              console.warn("Failed to open explorer:", err)
                            );
                          } else {
                            onOpenSaveManager?.(activeGame);
                          }
                        }}
                        title={
                          cp.exists
                            ? `Click to open in Explorer: ${cp.path}`
                            : `Predicted config path: ${cp.path}`
                        }
                        className="text-[10px] text-slate-400 hover:text-white font-mono truncate text-left w-full transition-colors cursor-pointer block"
                      >
                        {cp.path}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            </div>

            {/* 3. Quick Achievements Showcase Widget */}
            <AchievementsQuickWidget
              key={achievementTargetGame.id}
              game={achievementTargetGame}
              onOpenFullAchievements={() => setActiveTab("achievements")}
            />
          </div>
        </div>
      </div>
      </div>

      {/* Floating Bottom Stats & Action Launch Bar - Slim 46px single-row on Compact (< 620px), container-responsive FusionX scale on >= 620px */}
      <div data-theme-part="floating-action-bar" className="absolute bottom-0 inset-x-0 h-[46px] @[620px]:h-[72px] @[880px]:h-20 px-3 @[620px]:px-4 @[760px]:px-6 @[880px]:px-8 pb-1.5 @[620px]:pb-3 @[880px]:pb-4 flex items-center @[620px]:items-end justify-between gap-2 @[760px]:gap-4 select-none z-30 pointer-events-none bg-gradient-to-t from-black/80 via-black/45 to-transparent @[620px]:bg-none">
        {/* Left Side (Desktop >= 620px): Stats (Completion Status, Last Played, Time Played) */}
        <div
          key={`stats_${activeGame.id}`}
          className="hidden @[620px]:flex items-center gap-3 @[740px]:gap-5 @[880px]:gap-7 @[980px]:gap-10 text-slate-300 pointer-events-auto animate-game-switch min-w-0 flex-1 overflow-hidden"
        >
          {/* Completion Status */}
          <div className="flex items-center space-x-1.5 @[860px]:space-x-2.5 @[960px]:space-x-3 min-w-0">
            {effectiveStatus.iconName === "Crown" && <Crown className="w-4 h-4 @[860px]:w-5 @[860px]:h-5 @[960px]:w-6 @[960px]:h-6 text-amber-400 shrink-0" />}
            {effectiveStatus.iconName === "ShieldCheck" && <ShieldCheck className="w-4 h-4 @[860px]:w-5 @[860px]:h-5 @[960px]:w-6 @[960px]:h-6 text-emerald-400 shrink-0" />}
            {effectiveStatus.iconName === "Target" && <Target className="w-4 h-4 @[860px]:w-5 @[860px]:h-5 @[960px]:w-6 @[960px]:h-6 text-purple-400 shrink-0" />}
            {effectiveStatus.iconName === "Flame" && <Flame className="w-4 h-4 @[860px]:w-5 @[860px]:h-5 @[960px]:w-6 @[960px]:h-6 text-cyan-400 shrink-0" />}
            {effectiveStatus.iconName === "Clock" && <Clock className="w-4 h-4 @[860px]:w-5 @[860px]:h-5 @[960px]:w-6 @[960px]:h-6 text-orange-400 shrink-0" />}
            {effectiveStatus.iconName === "CircleDot" && <CircleDot className="w-4 h-4 @[860px]:w-5 @[860px]:h-5 @[960px]:w-6 @[960px]:h-6 text-slate-400 shrink-0" />}
            <div className="min-w-0">
              <div className="text-[9px] @[760px]:text-[10px] @[900px]:text-xs text-slate-400 uppercase font-bold tracking-wider flex items-center space-x-1 @[880px]:space-x-1.5 whitespace-nowrap">
                <span className="@[860px]:hidden">Status</span>
                <span className="hidden @[860px]:inline">Completion Status</span>
                {effectiveStatus.isAuto && (
                  <span className="text-[8px] @[880px]:text-[9px] px-1 @[880px]:px-1.5 py-0.5 rounded-full bg-white/10 text-zinc-300 font-mono font-medium tracking-normal border border-white/10">
                    Auto
                  </span>
                )}
              </div>
              <div className="font-extrabold text-slate-100 text-[11px] @[760px]:text-xs @[900px]:text-sm @[980px]:text-base whitespace-nowrap truncate">
                {effectiveStatus.status}
              </div>
            </div>
          </div>

          {/* Last Played */}
          <div className="flex items-center space-x-1.5 @[860px]:space-x-2.5 @[960px]:space-x-3 min-w-0">
            <Calendar className="w-4 h-4 @[860px]:w-5 @[860px]:h-5 @[960px]:w-6 @[960px]:h-6 text-slate-400 shrink-0" />
            <div className="min-w-0">
              <div className="text-[9px] @[760px]:text-[10px] @[900px]:text-xs text-slate-400 uppercase font-bold tracking-wider whitespace-nowrap">Last Played</div>
              <div className="font-extrabold text-slate-100 font-mono text-[11px] @[760px]:text-xs @[900px]:text-sm @[980px]:text-base whitespace-nowrap truncate">
                {formatLastPlayed(activeGame.last_played, lastPlayedDateFormat)}
              </div>
            </div>
          </div>

          {/* Time Played */}
          <div className="flex items-center space-x-1.5 @[860px]:space-x-2.5 @[960px]:space-x-3 min-w-0">
            <Clock className="w-4 h-4 @[860px]:w-5 @[860px]:h-5 @[960px]:w-6 @[960px]:h-6 text-slate-400 shrink-0" />
            <div className="min-w-0">
              <div className="text-[9px] @[760px]:text-[10px] @[900px]:text-xs text-slate-400 uppercase font-bold tracking-wider whitespace-nowrap">Time Played</div>
              <div className="font-extrabold text-slate-100 font-mono text-[11px] @[760px]:text-xs @[900px]:text-sm @[980px]:text-base whitespace-nowrap truncate">
                {formatPlaytime(activeGame.playtime_seconds)}
              </div>
            </div>
          </div>
        </div>

        {/* Right Side: Action buttons + Large Play / Install Button */}
        <div className="flex items-center space-x-1.5 @[760px]:space-x-2 @[880px]:space-x-3 pointer-events-auto shrink-0 ml-auto">
          {/* 1. Star (Favorite) Button */}
          <button
            onClick={() => onToggleFavorite(game.id)}
            title={game.is_favorite ? "Remove from Favorites" : "Add to Favorites"}
            className={`w-8 h-8 @[620px]:w-9 @[620px]:h-9 @[760px]:w-10 @[760px]:h-10 @[900px]:w-12 @[900px]:h-12 rounded-full border transition-colors flex items-center justify-center cursor-pointer shadow-lg group ${
              game.is_favorite
                ? "bg-amber-400/15 text-amber-400 border-amber-400/30 hover:bg-amber-400/25 hover:border-amber-400/50"
                : "bg-white/[0.07] text-slate-300 border-white/10 hover:text-white hover:bg-white/15"
            }`}
          >
            <Star
              className={`w-3.5 h-3.5 @[760px]:w-4 @[760px]:h-4 @[900px]:w-4.5 @[900px]:h-4.5 transition-transform group-hover:scale-110 ${
                game.is_favorite ? "fill-amber-400 text-amber-400" : "text-slate-300 group-hover:text-amber-300"
              }`}
            />
          </button>

          {/* 2. Dots Context Menu Button */}
          <div className="relative" ref={actionMenuRef}>
            <button
              onClick={(e) => {
                e.stopPropagation();
                if (onOpenContextMenu) {
                  const rect = e.currentTarget.getBoundingClientRect();
                  onOpenContextMenu(activeGame, rect.right - 224, rect.top - 290);
                } else {
                  setIsActionMenuOpen(!isActionMenuOpen);
                }
              }}
              title="More Actions"
              className={`w-8 h-8 @[620px]:w-9 @[620px]:h-9 @[760px]:w-10 @[760px]:h-10 @[900px]:w-12 @[900px]:h-12 rounded-full border transition-colors flex items-center justify-center cursor-pointer shadow-lg ${
                isActionMenuOpen
                  ? "bg-white/20 text-white border-white/40"
                  : "bg-white/[0.07] text-slate-300 border-white/10 hover:text-white hover:bg-white/15"
              }`}
            >
              <MoreHorizontal className="w-3.5 h-3.5 @[760px]:w-4 @[760px]:h-4 @[900px]:w-4.5 @[900px]:h-4.5" />
            </button>

            {/* Context Dropdown Popover */}
            {isActionMenuOpen && (
              <div
                data-gamepad-zone="popover"
                className="absolute bottom-full right-0 mb-3 w-56 theme-panel-surface backdrop-blur-xl border border-white/10 rounded-2xl shadow-2xl p-1.5 z-50 text-xs space-y-0.5 animate-in fade-in slide-in-from-bottom-2 duration-150"
              >
                <button
                  onClick={() => {
                    setIsTrailerModalOpen(true);
                    setIsActionMenuOpen(false);
                  }}
                  className="w-full flex items-center space-x-2.5 px-3 py-2 rounded-xl text-left text-slate-200 hover:text-white hover:bg-white/10 transition-colors cursor-pointer"
                >
                  <Film className="w-4 h-4 theme-accent-text shrink-0" />
                  <span>{trailers.length > 0 ? "Manage Trailers" : "Add Trailer"}</span>
                </button>

                <button
                  onClick={() => {
                    onToggleFavorite(activeGame.id);
                    setIsActionMenuOpen(false);
                  }}
                  className="w-full flex items-center space-x-2.5 px-3 py-2 rounded-xl text-left text-slate-200 hover:text-white hover:bg-white/10 transition-colors cursor-pointer"
                >
                  <Star
                    className={`w-4 h-4 shrink-0 ${
                      activeGame.is_favorite ? "fill-amber-400 text-amber-400" : "text-slate-400"
                    }`}
                  />
                  <span>{activeGame.is_favorite ? "Remove from Favorites" : "Add to Favorites"}</span>
                </button>

                <button
                  onClick={() => {
                    if (onRefreshGame) {
                      onRefreshGame(activeGame.id);
                    } else {
                      onFetchMetadata(activeGame.id);
                    }
                    setIsActionMenuOpen(false);
                  }}
                  disabled={isRefreshing || isFetchingMeta}
                  className="w-full flex items-center space-x-2.5 px-3 py-2 rounded-xl text-left text-slate-200 hover:text-white hover:bg-white/10 transition-colors cursor-pointer disabled:opacity-50"
                >
                  <RefreshCw
                    className={`w-4 h-4 text-emerald-400 shrink-0 ${
                      isRefreshing || isFetchingMeta ? "animate-spin" : ""
                    }`}
                  />
                  <span>{isRefreshing || isFetchingMeta ? "Refreshing..." : "Refresh"}</span>
                </button>

                {effectiveStatus.isAuto && (
                  <button
                    onClick={() => {
                      if (game.auto_beaten) {
                        handleUndoAutoBeaten();
                      } else {
                        setIsBeatenModalOpen(true);
                      }
                      setIsActionMenuOpen(false);
                    }}
                    className="w-full flex items-center space-x-2.5 px-3 py-2 rounded-xl text-left text-slate-200 hover:text-white hover:bg-white/10 transition-colors cursor-pointer"
                  >
                    <ShieldCheck className={`w-4 h-4 shrink-0 ${game.auto_beaten ? "text-zinc-400" : "text-emerald-400"}`} />
                    <span>{game.auto_beaten ? "Undo Story Beaten" : "Claim Story Beaten (Auto)"}</span>
                  </button>
                )}

                <div className="my-1 border-t border-white/10" />

                <button
                  onClick={() => {
                    onOpenEdit(activeGame);
                    setIsActionMenuOpen(false);
                  }}
                  className="w-full flex items-center space-x-2.5 px-3 py-2 rounded-xl text-left text-slate-200 hover:text-white hover:bg-white/10 transition-colors cursor-pointer"
                >
                  <Settings className="w-4 h-4 text-slate-400 shrink-0" />
                  <span>Game Properties</span>
                </button>

                {activeGame.install_directory && (
                  <button
                    onClick={() => {
                      handleOpenLink(`file:///${activeGame.install_directory}`);
                      setIsActionMenuOpen(false);
                    }}
                    className="w-full flex items-center space-x-2.5 px-3 py-2 rounded-xl text-left text-slate-200 hover:text-white hover:bg-white/10 transition-colors cursor-pointer"
                  >
                    <HardDrive className="w-4 h-4 text-slate-400 shrink-0" />
                    <span>Open Game Folder</span>
                  </button>
                )}

                {onOpenSaveManager && (
                  <button
                    onClick={() => {
                      setIsActionMenuOpen(false);
                      onOpenSaveManager(activeGame);
                    }}
                    className="w-full flex items-center space-x-2.5 px-3 py-2 rounded-xl text-left text-slate-200 hover:text-white hover:bg-white/10 transition-colors cursor-pointer"
                  >
                    <Cloud className="w-4 h-4 theme-accent-text shrink-0" />
                    <span>Save Manager &amp; Cloud Saves</span>
                  </button>
                )}

                {(!["steam", "epic", "gog", "battle.net", "ea app", "ubisoft connect", "xbox"].includes(
                  activeGame.source.toLowerCase()
                ) ||
                  activeGame.source.toLowerCase() === "local" ||
                  activeGame.source.toLowerCase() === "manual") &&
                  onRemoveGame && (
                    <>
                      <div className="my-1 border-t border-white/10" />
                      <button
                        onClick={() => {
                          setIsActionMenuOpen(false);
                          onRemoveGame(activeGame);
                        }}
                        className="w-full flex items-center space-x-2.5 px-3 py-2 rounded-xl text-left text-red-400 hover:text-red-300 hover:bg-red-500/10 transition-colors cursor-pointer"
                      >
                        <Trash2 className="w-4 h-4 text-red-400 shrink-0" />
                        <span>Remove Game</span>
                      </button>
                    </>
                  )}
              </div>
            )}
          </div>

          {/* 3. Settings Button */}
          <button
            onClick={() => onOpenEdit(activeGame)}
            title="Game Properties"
            className="w-8 h-8 @[620px]:w-9 @[620px]:h-9 @[760px]:w-10 @[760px]:h-10 @[900px]:w-12 @[900px]:h-12 rounded-full bg-white/[0.07] hover:bg-white/15 text-slate-300 hover:text-white border border-white/10 flex items-center justify-center transition-colors cursor-pointer shadow-lg"
          >
            <Settings className="w-3.5 h-3.5 @[760px]:w-4 @[760px]:h-4 @[900px]:w-4.5 @[900px]:h-4.5" />
          </button>

          {/* 4. Big Play / Dual Launch Split 80/20 Button */}
          {isRunning ? (
            <button
              data-gamepad-primary-action="true"
              onClick={() => setIsExitModalOpen(true)}
              title="Game is running. Click to exit."
              className="px-4 @[620px]:px-0 w-auto @[620px]:w-[126px] @[760px]:w-[156px] @[900px]:w-[200px] h-9 @[620px]:h-10 @[900px]:h-12 rounded-full flex items-center justify-center space-x-2 text-xs @[900px]:text-sm font-bold tracking-wider uppercase transition-all shadow-lg cursor-pointer bg-emerald-500/15 hover:bg-rose-500/20 text-emerald-300 hover:text-rose-200 border border-emerald-500/30 hover:border-rose-500/40 group/run"
            >
              <div className="w-2.5 h-2.5 rounded-full bg-emerald-400 group-hover/run:bg-rose-400 animate-pulse shadow-[0_0_8px_rgba(52,211,153,0.8)]" />
              <span className="group-hover/run:hidden">Running</span>
              <span className="hidden group-hover/run:inline">Exit Game</span>
            </button>
          ) : !activeGame.is_installed ? (
            <button
              data-gamepad-primary-action="true"
              onClick={async () => {
                if (onInstall) {
                  onInstall(activeGame);
                } else {
                  try {
                    await invoke("install_game", { gameId: activeGame.id });
                  } catch (e: any) {
                    const msg = typeof e === "string" ? e : e?.message || "Failed to start installation";
                    alert(msg);
                  }
                }
              }}
              disabled={isLaunching}
              className="px-4 @[620px]:px-0 w-auto @[620px]:w-[126px] @[760px]:w-[156px] @[900px]:w-[200px] h-9 @[620px]:h-10 @[900px]:h-12 rounded-full flex items-center justify-center space-x-2 @[900px]:space-x-2.5 text-xs @[900px]:text-sm font-black tracking-wider uppercase transition-all shadow-xl cursor-pointer bg-white text-slate-950 play-btn-glow"
            >
              <Download className="w-3.5 h-3.5 @[760px]:w-4 @[760px]:h-4 @[900px]:w-4.5 @[900px]:h-4.5" />
              <span>Install</span>
              {isControllerActive && (
                <ControllerGlyph
                  action={activeZone === "game-details" ? "confirm" : "launch"}
                  profile={glyphProfile}
                  customBindings={customBindings}
                  nintendoSwap={nintendoSwap}
                  size="xs"
                  className="ml-1"
                />
              )}
            </button>
          ) : (() => {
            const pluginPlayActions = pluginRuntime.getPlayActionsForGame(activeGame);
            const osPlayActions = filterPlayActionsForCurrentOs(activeGame.play_actions);
            const hasUserPlayActions = osPlayActions.length > 0;
            const hasSplitPlayActions = hasUserPlayActions || pluginPlayActions.length > 0;
            const userPrimaryAction = getPrimaryPlayActionForCurrentOs(activeGame.play_actions);
            const pluginPrimaryAction = !userPrimaryAction
              ? pluginPlayActions.find((a) => a.isPrimary)
              : undefined;

            if (!hasSplitPlayActions) {
              return (
                /* Single Large Play Button when no custom or plugin play actions apply */
                <button
                  data-gamepad-primary-action="true"
                  onClick={() => onLaunch(activeGame)}
                  disabled={isLaunching}
                  className={`px-4 @[620px]:px-0 w-auto @[620px]:w-[126px] @[760px]:w-[156px] @[900px]:w-[200px] h-9 @[620px]:h-10 @[900px]:h-12 rounded-full flex items-center justify-center space-x-2 @[900px]:space-x-2.5 text-xs @[900px]:text-sm font-black tracking-wider uppercase transition-all shadow-xl cursor-pointer ${
                    isLaunching
                      ? "bg-white text-slate-950 cursor-wait launching-pulse"
                      : "bg-white text-slate-950 play-btn-glow"
                  }`}
                >
                  {isLaunching ? (
                    <>
                      <Loader2 className="w-3.5 h-3.5 @[900px]:w-4 @[900px]:h-4 animate-spin text-slate-950" />
                      <span>LAUNCHING...</span>
                    </>
                  ) : activeGame.needs_update ? (
                    <div className="flex flex-col items-center justify-center leading-none">
                      <div className="flex items-center space-x-1.5 @[900px]:space-x-2">
                        <Play className="w-3.5 h-3.5 @[900px]:w-4 @[900px]:h-4 fill-slate-950 text-slate-950" />
                        <span>Play</span>
                        {isControllerActive && (
                          <ControllerGlyph
                            action={activeZone === "game-details" ? "confirm" : "launch"}
                            profile={glyphProfile}
                            customBindings={customBindings}
                            nintendoSwap={nintendoSwap}
                            size="xs"
                            className="ml-0.5"
                          />
                        )}
                      </div>
                      <span className="text-[9px] font-semibold tracking-normal normal-case text-slate-600 mt-0.5">
                        Update available
                      </span>
                    </div>
                  ) : (
                    <>
                      <Play className="w-3.5 h-3.5 @[760px]:w-4 @[760px]:h-4 @[900px]:w-4.5 @[900px]:h-4.5 fill-slate-950 text-slate-950" />
                      <span>Play</span>
                      {isControllerActive && (
                        <ControllerGlyph
                          action={activeZone === "game-details" ? "confirm" : "launch"}
                          profile={glyphProfile}
                          customBindings={customBindings}
                          nintendoSwap={nintendoSwap}
                          size="xs"
                          className="ml-1"
                        />
                      )}
                    </>
                  )}
                </button>
              );
            }

            return (
              /* 80/20 Split Play Button for Games with Multiple Play Actions */
              <div className="relative" ref={playActionsDropdownRef} data-plugin-rev={pluginRevision}>
                <div className="w-[132px] @[620px]:w-[144px] @[760px]:w-[172px] @[900px]:w-[220px] h-9 @[620px]:h-10 @[900px]:h-12 rounded-full flex overflow-hidden shadow-xl play-btn-glow bg-white text-slate-950 font-black">
                  {/* 80% Play Primary Action */}
                  <button
                    data-gamepad-primary-action="true"
                    onClick={() => {
                      onLaunch(activeGame, userPrimaryAction?.id ?? pluginPrimaryAction?.actionId);
                    }}
                    disabled={isLaunching}
                    className="flex-1 h-full flex items-center justify-center space-x-2 px-3 text-sm tracking-wider uppercase transition-colors hover:bg-zinc-200 cursor-pointer disabled:opacity-50"
                  >
                    {isLaunching ? (
                      <>
                        <Loader2 className="w-4 h-4 animate-spin text-slate-950" />
                        <span>LAUNCHING...</span>
                      </>
                    ) : activeGame.needs_update ? (
                      <div className="flex flex-col items-center justify-center leading-none">
                        <div className="flex items-center space-x-1.5">
                          <Play className="w-4 h-4 fill-slate-950 text-slate-950" />
                          <span>Play</span>
                          {isControllerActive && (
                            <ControllerGlyph
                              action={activeZone === "game-details" ? "confirm" : "launch"}
                              profile={glyphProfile}
                              customBindings={customBindings}
                              nintendoSwap={nintendoSwap}
                              size="xs"
                              className="ml-0.5"
                            />
                          )}
                        </div>
                        <span className="text-[9px] font-semibold tracking-normal normal-case text-slate-600 mt-0.5">
                          Update available
                        </span>
                      </div>
                    ) : (
                      <>
                        <Play className="w-4.5 h-4.5 fill-slate-950 text-slate-950" />
                        <span>Play</span>
                        {isControllerActive && (
                          <ControllerGlyph
                            action={activeZone === "game-details" ? "confirm" : "launch"}
                            profile={glyphProfile}
                            customBindings={customBindings}
                            nintendoSwap={nintendoSwap}
                            size="xs"
                            className="ml-0.5"
                          />
                        )}
                      </>
                    )}
                  </button>

                  {/* 1px Vertical Divider */}
                  <div className="w-px h-6 bg-slate-950/20 self-center" />

                  {/* 20% Action Dropdown Toggle */}
                  <button
                    onClick={() => setIsPlayActionsDropdownOpen(!isPlayActionsDropdownOpen)}
                    title="Choose launch configuration"
                    className="w-11 h-full flex items-center justify-center hover:bg-zinc-200 transition-colors cursor-pointer"
                  >
                    <ChevronDown
                      className={`w-4 h-4 text-slate-950 transition-transform ${
                        isPlayActionsDropdownOpen ? "rotate-180" : ""
                      }`}
                    />
                  </button>
                </div>

                {/* Play Actions Dropdown Menu */}
                {isPlayActionsDropdownOpen && (
                  <div
                    data-gamepad-zone="popover"
                    className="absolute bottom-full right-0 mb-3 w-64 theme-panel-surface backdrop-blur-2xl border border-white/10 rounded-2xl shadow-2xl p-2 z-50 text-xs space-y-1 animate-in fade-in slide-in-from-bottom-2 duration-150"
                  >
                    <div className="px-2.5 py-1 text-[10px] uppercase font-bold tracking-wider text-zinc-500">
                      Launch Configurations
                    </div>

                    {/* Standard Launch Option */}
                    <button
                      onClick={() => {
                        setIsPlayActionsDropdownOpen(false);
                        onLaunch(activeGame);
                      }}
                      className="w-full flex items-center justify-between px-3 py-2 rounded-xl text-left text-zinc-200 hover:text-white hover:bg-white/10 transition-colors cursor-pointer"
                    >
                      <div className="flex items-center space-x-2 truncate pr-2">
                        <Play className="w-3.5 h-3.5 text-emerald-400 shrink-0 fill-emerald-400" />
                        <span className="truncate font-semibold">Standard Launch</span>
                      </div>
                      {!userPrimaryAction && !pluginPrimaryAction && (
                        <span className="text-[9px] px-1.5 py-0.5 rounded bg-white/10 text-zinc-300 font-mono shrink-0">
                          Default
                        </span>
                      )}
                    </button>

                    {/* Configured User Actions (OS-aware) */}
                    {osPlayActions.map((act) => (
                      <button
                        key={act.id}
                        onClick={() => {
                          setIsPlayActionsDropdownOpen(false);
                          onLaunch(activeGame, act.id);
                        }}
                        className="w-full flex items-center justify-between px-3 py-2 rounded-xl text-left text-zinc-200 hover:text-white hover:bg-white/10 transition-colors cursor-pointer group"
                      >
                        <div className="flex items-center space-x-2 truncate pr-2">
                          <Play className="w-3.5 h-3.5 theme-accent-text shrink-0 group-hover:fill-[var(--app-accent-color)]" />
                          <span className="truncate font-semibold">{act.name}</span>
                        </div>
                        {act.is_primary && (
                          <span className="text-[9px] px-1.5 py-0.5 rounded theme-accent-pill font-mono shrink-0">
                            Primary
                          </span>
                        )}
                      </button>
                    ))}

                    {/* Dynamic Plugin Actions */}
                    {pluginPlayActions.map((pact) => (
                      <button
                        key={pact.actionId}
                        title={pact.description || pact.name}
                        onClick={() => {
                          setIsPlayActionsDropdownOpen(false);
                          onLaunch(activeGame, pact.actionId);
                        }}
                        className="w-full flex items-center justify-between px-3 py-2 rounded-xl text-left text-zinc-200 hover:text-white hover:bg-white/10 transition-colors cursor-pointer group"
                      >
                        <div className="flex items-center space-x-2 truncate pr-2">
                          <Puzzle className="w-3.5 h-3.5 theme-accent-text shrink-0" />
                          <span className="truncate font-semibold">{pact.name}</span>
                        </div>
                        {pluginPrimaryAction?.actionId === pact.actionId && (
                          <span className="text-[9px] px-1.5 py-0.5 rounded theme-accent-pill font-mono shrink-0">
                            Primary
                          </span>
                        )}
                      </button>
                    ))}

                    <div className="my-1 border-t border-white/10" />

                    <button
                      onClick={() => {
                        setIsPlayActionsDropdownOpen(false);
                        onOpenEdit(activeGame);
                      }}
                      className="w-full flex items-center space-x-2 px-3 py-1.5 rounded-xl text-left text-zinc-400 hover:text-white hover:bg-white/[0.06] transition-colors cursor-pointer text-[11px]"
                    >
                      <Settings className="w-3.5 h-3.5 text-zinc-400" />
                      <span>Manage Actions...</span>
                    </button>
                  </div>
                )}
              </div>
            );
          })()}
        </div>
      </div>

      {/* Exit Game Confirmation Modal */}
      {isExitModalOpen && (
        <div
          onClick={() => setIsExitModalOpen(false)}
          className="fixed inset-0 z-50 flex items-center justify-center theme-modal-backdrop p-4 animate-in fade-in duration-150"
        >
          <div
            data-gamepad-zone="modal"
            onClick={(e) => e.stopPropagation()}
            className="w-full max-w-sm theme-modal-container rounded-2xl p-5 shadow-2xl space-y-4 text-center select-none"
          >
            <div className="w-12 h-12 rounded-full bg-rose-500/15 border border-rose-500/30 text-rose-400 flex items-center justify-center mx-auto shadow-md">
              <Square className="w-5 h-5 fill-rose-400" />
            </div>

            <div className="space-y-1">
              <h3 className="text-base font-bold text-white">Exit Game?</h3>
              <p className="text-xs text-slate-300">
                Are you sure you want to stop <span className="font-semibold text-white">{game.title}</span>? Any unsaved progress may be lost.
              </p>
            </div>

            <div className="flex items-center space-x-2.5 pt-1">
              <button
                data-gamepad-close="true"
                onClick={() => setIsExitModalOpen(false)}
                className="flex-1 py-2 px-3 rounded-xl bg-white/10 hover:bg-white/15 text-slate-300 hover:text-white text-xs font-semibold transition-colors cursor-pointer"
              >
                Cancel
              </button>
              <button
                onClick={() => {
                  setIsExitModalOpen(false);
                  if (onStop) onStop(game);
                }}
                className="flex-1 py-2 px-3 rounded-xl bg-rose-600 hover:bg-rose-500 text-white text-xs font-bold transition-all shadow-md shadow-rose-950/50 cursor-pointer"
              >
                Exit Game
              </button>
            </div>
          </div>
        </div>
      )}

      {/* SteamGridDB Artwork Selection Modal */}
      {!onOpenSteamGridDB && (
        <SteamGridDBModal
          isOpen={isSteamGridDBOpen}
          onClose={() => setIsSteamGridDBOpen(false)}
          game={game}
          onApplyArtwork={handleApplyArtwork}
        />
      )}

      {/* Video Trailer Manager Modal */}
      {!onOpenTrailers && (
        <TrailerModal
          isOpen={isTrailerModalOpen}
          onClose={() => setIsTrailerModalOpen(false)}
          game={game}
          onSaveTrailers={handleSaveTrailers}
        />
      )}

      {/* Steam News Article & Patch Notes Reader Modal */}
      {selectedArticle && (
        <NewsArticleModal
          article={selectedArticle}
          gameTitle={game.title}
          onClose={() => setSelectedArticle(null)}
        />
      )}

      {/* Story Beaten Confirmation & Snooze Modal */}
      <StoryBeatenModal
        game={game}
        isOpen={isBeatenModalOpen}
        onClose={handleCloseBeatenModal}
        onConfirmBeaten={handleConfirmBeaten}
        onSnooze={handleSnoozeBeaten}
        onDisablePrompts={handleDisableBeatenPrompts}
      />
    </div>
  );
};
