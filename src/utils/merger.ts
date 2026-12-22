import { Game } from "../types/game";

/**
 * Normalizes a game title for safe, collision-free duplicate detection.
 * Strips punctuation, symbols, and common edition subtitles (e.g. GOTY, Definitive).
 */
export function normalizeTitleForMerge(title: string): string {
  if (!title) return "";
  const lower = title.toLowerCase();
  const withoutEdition = lower
    .replace(/game of the year edition/gi, "")
    .replace(/game of the year/gi, "")
    .replace(/definitive edition/gi, "")
    .replace(/enhanced edition/gi, "")
    .replace(/remastered/gi, "")
    .replace(/digital deluxe edition/gi, "")
    .replace(/deluxe edition/gi, "")
    .replace(/standard edition/gi, "")
    .replace(/director's cut/gi, "");

  return withoutEdition.replace(/[^a-z0-9]/gi, "");
}

/**
 * Extracts a 4-digit year from an ISO or freeform release date string.
 */
function extractYear(releaseDate?: string): number | null {
  if (!releaseDate) return null;
  const match = releaseDate.match(/\b(19\d\d|20\d\d)\b/);
  return match ? parseInt(match[1], 10) : null;
}

const KNOWN_BARE_TITLE_REBOOTS = new Set([
  "prey",
  "godofwar",
  "thief",
  "simcity",
  "starwarsbattlefront",
  "callofdutymodernwarfare",
  "modernwarfare",
  "shadowwarrior",
  "killerinstinct",
  "mortalkombat",
  "gauntlet",
  "tombraider",
  "doom",
  "saintsrow",
  "hitman",
]);

/**
 * Strict safety check: determines if two game instances represent the same title across platforms.
 */
export function canMergeGames(
  g1: Game,
  g2: Game,
  unmergedIds: Set<string> = new Set()
): boolean {
  if (g1.id === g2.id) return false;
  if (unmergedIds.has(g1.id) || unmergedIds.has(g2.id)) return false;

  const key1 = normalizeTitleForMerge(g1.title);
  const key2 = normalizeTitleForMerge(g2.title);

  if (!key1 || !key2 || key1 !== key2) return false;

  // Franchise reboot guard:
  // Digital storefront ports of classic console games (e.g. Banjo-Kazooie 1998 N64 vs 2010 XBLA)
  // often have ~10-14 year storefront listing gaps. Only block automatic merging for known
  // bare-title reboots (e.g. Prey 2006 vs 2017, God of War 2005 vs 2018, Doom 1993 vs 2016)
  // or very large >=15 year gaps without a distinct number / roman numeral.
  const y1 = extractYear(g1.release_date);
  const y2 = extractYear(g2.release_date);
  if (y1 !== null && y2 !== null) {
    const yearDiff = Math.abs(y1 - y2);
    const hasDistinctIdentifier = /\d+|(\b(ii|iii|iv|v|vi|vii|viii|ix|x)\b)/i.test(g1.title);
    if (!hasDistinctIdentifier && (yearDiff >= 15 || (yearDiff >= 8 && KNOWN_BARE_TITLE_REBOOTS.has(key1)))) {
      return false;
    }
  }

  return true;
}

/**
 * Determines store/source priority rank for choosing the primary representation.
 */
function getSourcePriority(source?: string): number {
  const s = (source || "").toLowerCase();
  if (s === "steam") return 4;
  if (s === "epic") return 3;
  if (s === "local" || s === "manual") return 2;
  if (s.includes("retro")) return 1;
  return 0;
}

/**
 * Virtual Library Merger:
 * Groups duplicate games owned across multiple platforms into single unified cards.
 */
export function mergeDuplicateGames(
  games: Game[],
  enabled: boolean = true,
  unmergedIds: string[] = []
): Game[] {
  if (!enabled || games.length === 0) {
    return games;
  }

  const unmergedSet = new Set(unmergedIds);
  const groups = new Map<string, Game[]>();
  const unmergedGames: Game[] = [];

  for (const game of games) {
    if (unmergedSet.has(game.id)) {
      unmergedGames.push({ ...game, sibling_games: [] });
      continue;
    }

    const key = normalizeTitleForMerge(game.title);
    if (!key) {
      unmergedGames.push({ ...game, sibling_games: [] });
      continue;
    }

    const existing = groups.get(key);
    if (existing) {
      // Check year compatibility with group representative
      if (canMergeGames(existing[0], game, unmergedSet)) {
        existing.push(game);
      } else {
        // Year mismatch (e.g. 1993 vs 2016) -> Keep separate
        unmergedGames.push({ ...game, sibling_games: [] });
      }
    } else {
      groups.set(key, [game]);
    }
  }

  const mergedResults: Game[] = [];

  for (const group of groups.values()) {
    if (group.length === 1) {
      mergedResults.push({ ...group[0], sibling_games: [] });
      continue;
    }

    // Sort group members to pick the best primary game:
    // 1. Installed games take absolute precedence
    // 2. Highest playtime
    // 3. Store priority (Steam > Epic > Local > Retro)
    const sorted = [...group].sort((a, b) => {
      if (a.is_installed !== b.is_installed) {
        return a.is_installed ? -1 : 1;
      }
      if ((a.playtime_seconds || 0) !== (b.playtime_seconds || 0)) {
        return (b.playtime_seconds || 0) - (a.playtime_seconds || 0);
      }
      return getSourcePriority(b.source) - getSourcePriority(a.source);
    });

    const primary = { ...sorted[0] };
    const siblings = sorted.slice(1);

    // Inherit missing artwork, metadata, and scores from siblings so an installed copy never appears blank
    for (const sib of siblings) {
      if (!primary.cover_image?.trim() && sib.cover_image?.trim()) {
        primary.cover_image = sib.cover_image;
      }
      if (!primary.background_image?.trim() && sib.background_image?.trim()) {
        primary.background_image = sib.background_image;
      }
      if (!primary.logo_image?.trim() && sib.logo_image?.trim()) {
        primary.logo_image = sib.logo_image;
      }
      if (!primary.icon_image?.trim() && sib.icon_image?.trim()) {
        primary.icon_image = sib.icon_image;
      }
      if (!primary.description?.trim() && sib.description?.trim()) {
        primary.description = sib.description;
      }
      if (!primary.developer?.trim() && sib.developer?.trim()) {
        primary.developer = sib.developer;
      }
      if (!primary.publisher?.trim() && sib.publisher?.trim()) {
        primary.publisher = sib.publisher;
      }
      if (!primary.series?.trim() && sib.series?.trim()) {
        primary.series = sib.series;
      }
      if (!primary.age_rating?.trim() && sib.age_rating?.trim()) {
        primary.age_rating = sib.age_rating;
      }
      if (!primary.release_date?.trim() && sib.release_date?.trim()) {
        primary.release_date = sib.release_date;
      }
      if (!primary.date_added?.trim() && sib.date_added?.trim()) {
        primary.date_added = sib.date_added;
      }
      if (!primary.last_played?.trim() && sib.last_played?.trim()) {
        primary.last_played = sib.last_played;
      }
      if ((!primary.genres || primary.genres.length === 0) && sib.genres && sib.genres.length > 0) {
        primary.genres = sib.genres;
      }
      if ((!primary.tags || primary.tags.length === 0) && sib.tags && sib.tags.length > 0) {
        primary.tags = sib.tags;
      }
      if ((!primary.categories || primary.categories.length === 0) && sib.categories && sib.categories.length > 0) {
        primary.categories = sib.categories;
      }
      if ((!primary.features || primary.features.length === 0) && sib.features && sib.features.length > 0) {
        primary.features = sib.features;
      }
      if ((!primary.trailers || primary.trailers.length === 0) && sib.trailers && sib.trailers.length > 0) {
        primary.trailers = sib.trailers;
      }
      if ((!primary.screenshots || primary.screenshots.length === 0) && sib.screenshots && sib.screenshots.length > 0) {
        primary.screenshots = sib.screenshots;
      }
      if ((!primary.links || primary.links.length === 0) && sib.links && sib.links.length > 0) {
        primary.links = sib.links;
      }
      if (primary.critic_score == null && sib.critic_score != null) {
        primary.critic_score = sib.critic_score;
      }
      if (primary.community_score == null && sib.community_score != null) {
        primary.community_score = sib.community_score;
      }
      if (primary.user_rating == null && sib.user_rating != null) {
        primary.user_rating = sib.user_rating;
      }
      if (primary.hltb_main == null && sib.hltb_main != null) {
        primary.hltb_main = sib.hltb_main;
      }
      if (primary.hltb_extra == null && sib.hltb_extra != null) {
        primary.hltb_extra = sib.hltb_extra;
      }
      if (primary.hltb_completionist == null && sib.hltb_completionist != null) {
        primary.hltb_completionist = sib.hltb_completionist;
      }
      if (!primary.notes?.trim() && sib.notes?.trim()) {
        primary.notes = sib.notes;
      }
    }

    // If any platform version is marked as favorite, the merged game reflects it
    const isAnyFavorite = group.some((g) => g.is_favorite);
    primary.is_favorite = isAnyFavorite;

    // Keep primary's own platforms so sibling platforms (e.g., Android/Switch) never overwrite the Local PC copy's platform badge.
    // Only fall back to siblings' platforms when primary has none.
    if (!primary.platforms || primary.platforms.length === 0) {
      const fallbackPlatforms = Array.from(
        new Set(siblings.flatMap((s) => s.platforms || []))
      );
      if (fallbackPlatforms.length > 0) {
        primary.platforms = fallbackPlatforms;
      }
    }
    primary.sibling_games = siblings;

    mergedResults.push(primary);
  }

  return [...mergedResults, ...unmergedGames];
}

/**
 * Searches for potential merge candidates for an unmerged game.
 */
export function findMergeCandidate(
  game: Game,
  allGames: Game[],
  _unmergedIds: string[] = []
): Game | undefined {
  const targetKey = normalizeTitleForMerge(game.title);
  if (!targetKey) return undefined;

  return allGames.find((other) => {
    if (other.id === game.id) return false;
    // Don't propose if already a merged sibling of this game
    if (game.sibling_games?.some((s) => s.id === other.id)) return false;
    // Don't propose if this game is already a sibling of other
    if (other.sibling_games?.some((s) => s.id === game.id)) return false;

    const otherKey = normalizeTitleForMerge(other.title);
    if (otherKey !== targetKey) return false;

    return true;
  });
}

/**
 * Builds a unified view of a selected sibling copy while preserving all shared metadata
 * inherited by its merged parent (description, artwork, scores, HLTB, trailers, etc.),
 * matching Desktop Mode's activeGame + parent merged metadata parity.
 */
export function resolveMergedSiblingView(parentMerged: Game, selectedCopy: Game): Game {
  if (parentMerged.id === selectedCopy.id) {
    return parentMerged;
  }
  const otherSiblings = [
    parentMerged,
    ...(parentMerged.sibling_games || []).filter((s) => s.id !== selectedCopy.id),
  ];

  return {
    ...selectedCopy,
    cover_image: selectedCopy.cover_image?.trim() ? selectedCopy.cover_image : parentMerged.cover_image,
    background_image: selectedCopy.background_image?.trim()
      ? selectedCopy.background_image
      : parentMerged.background_image,
    logo_image: selectedCopy.logo_image?.trim() ? selectedCopy.logo_image : parentMerged.logo_image,
    icon_image: selectedCopy.icon_image?.trim() ? selectedCopy.icon_image : parentMerged.icon_image,
    description: selectedCopy.description?.trim() ? selectedCopy.description : parentMerged.description,
    developer: selectedCopy.developer?.trim() ? selectedCopy.developer : parentMerged.developer,
    publisher: selectedCopy.publisher?.trim() ? selectedCopy.publisher : parentMerged.publisher,
    series: selectedCopy.series?.trim() ? selectedCopy.series : parentMerged.series,
    age_rating: selectedCopy.age_rating?.trim() ? selectedCopy.age_rating : parentMerged.age_rating,
    release_date: selectedCopy.release_date?.trim() ? selectedCopy.release_date : parentMerged.release_date,
    date_added: selectedCopy.date_added?.trim() ? selectedCopy.date_added : parentMerged.date_added,
    genres: selectedCopy.genres?.length ? selectedCopy.genres : parentMerged.genres,
    tags: selectedCopy.tags?.length ? selectedCopy.tags : parentMerged.tags,
    categories: selectedCopy.categories?.length ? selectedCopy.categories : parentMerged.categories,
    features: selectedCopy.features?.length ? selectedCopy.features : parentMerged.features,
    trailers: selectedCopy.trailers?.length ? selectedCopy.trailers : parentMerged.trailers,
    screenshots: selectedCopy.screenshots?.length ? selectedCopy.screenshots : parentMerged.screenshots,
    links: selectedCopy.links?.length ? selectedCopy.links : parentMerged.links,
    critic_score: selectedCopy.critic_score ?? parentMerged.critic_score,
    community_score: selectedCopy.community_score ?? parentMerged.community_score,
    user_rating: selectedCopy.user_rating ?? parentMerged.user_rating,
    hltb_main: selectedCopy.hltb_main ?? parentMerged.hltb_main,
    hltb_extra: selectedCopy.hltb_extra ?? parentMerged.hltb_extra,
    hltb_completionist: selectedCopy.hltb_completionist ?? parentMerged.hltb_completionist,
    notes: selectedCopy.notes?.trim() ? selectedCopy.notes : parentMerged.notes,
    platforms: selectedCopy.platforms?.length ? selectedCopy.platforms : parentMerged.platforms,
    is_favorite: selectedCopy.is_favorite || parentMerged.is_favorite,
    sibling_games: otherSiblings,
  };
}

/**
 * Returns true if a game entry represents a RetroAchievements-linked record
 * (whether its source is unified under "Emulation" or legacy "RetroAchievements").
 */
export function isRetroAchievementsGame(game: Game | null | undefined): boolean {
  if (!game) return false;
  return (
    game.id.startsWith("ra_") ||
    (game.source || "").toLowerCase().includes("retro")
  );
}

/**
 * Returns true if a specific game row directly supports fetching/syncing achievements.
 */
export function gameDirectlySupportsAchievements(game: Game | null | undefined): boolean {
  if (!game) return false;
  const srcLower = (game.source || "").toLowerCase().trim();
  return (
    (srcLower === "steam" && !!game.source_id) ||
    (srcLower === "epic" && (!!game.source_id || !!game.notes?.includes("namespace:"))) ||
    (srcLower === "gog" && !!game.source_id) ||
    (srcLower === "xbox" && !!game.source_id) ||
    ((srcLower === "ea app" || srcLower === "ea") && !!game.source_id) ||
    isRetroAchievementsGame(game)
  );
}

/**
 * Resolves the underlying game record whose achievements should be displayed/synced
 * for `activeGame`. For emulated ROMs (`rom_*` / `Emulation`), transparently links
 * to a sibling RetroAchievements record (`ra_*`) so the user never has to switch
 * platform pills to play vs. view achievements.
 */
export function resolveAchievementTargetGame(
  activeGame: Game,
  allCopies?: Game[]
): Game {
  if (gameDirectlySupportsAchievements(activeGame)) {
    return activeGame;
  }

  const pool = allCopies && allCopies.length > 0
    ? allCopies
    : [activeGame, ...(activeGame.sibling_games || [])];

  const activePlats = (activeGame.platforms || []).map((p) => p.toLowerCase().trim());
  const raSiblings = pool.filter(
    (g) => g.id !== activeGame.id && isRetroAchievementsGame(g)
  );

  if (raSiblings.length > 0) {
    // Prefer an RA sibling matching the active ROM's console platform
    const sameConsole = raSiblings.find((ra) =>
      (ra.platforms || []).some((p) => activePlats.includes(p.toLowerCase().trim()))
    );
    return sameConsole || raSiblings[0];
  }

  return activeGame;
}

/**
 * Resolves the achievement summary for a game from the shared summary map,
 * falling back to siblings for merged multi-platform games so Desktop & Console match.
 */
export function resolveGameAchievementSummary<
  T extends { total_achievements: number; unlocked_achievements: number; is_perfect: boolean }
>(game: Game | null | undefined, summaryMap: Record<string, T>): T | null {
  if (!game) return null;
  const direct = summaryMap[game.id];
  if (direct && direct.total_achievements > 0) return direct;
  if (game.sibling_games && game.sibling_games.length > 0) {
    for (const sib of game.sibling_games) {
      const sibSum = summaryMap[sib.id];
      if (sibSum && sibSum.total_achievements > 0) {
        return sibSum;
      }
    }
  }
  return direct || null;
}
