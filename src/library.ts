export type HubItemKind =
  | "crossover_steam"
  | "macos_native"
  | "emulator_rom"
  | "streaming_web"
  | "local_movie";

export type EmulatorPlatform =
  | "switch"
  | "ps2"
  | "gamecube"
  | "wii"
  | "psp"
  | "ps1"
  | "gba"
  | "snes"
  | "n64"
  | "nds"
  | "custom";

export interface RomFolderConfig {
  id: string;
  path: string;
  platform: EmulatorPlatform;
  emulatorId: string;
  corePath?: string;
}

export interface EmulatorOverride {
  binaryPath?: string;
  argsTemplate?: string;
}

export interface CustomEmulatorPreset {
  id: string;
  name: string;
  binaryPath: string;
  extensions: string[];
  argsTemplate: string;
}

export interface EmulatorPresetInfo {
  id: string;
  name: string;
  platforms: EmulatorPlatform[];
  extensions: string[];
  defaultArgsTemplate: string;
  detectedPath?: string | null;
  needsCore: boolean;
}

export interface RetroArchCore {
  name: string;
  path: string;
}

export interface WorkAppRule {
  appName: string;
  bundleId?: string;
  action: "hide" | "graceful_quit";
}

export interface RunningApp {
  appName: string;
  bundleId?: string;
}

export interface ConsoleModeStatus {
  enabled: boolean;
  hiddenCount: number;
  quitRequestedCount: number;
  restoredHiddenCount: number;
  quitAppsToRestore: RunningApp[];
  warning?: string | null;
}

export const PLATFORM_BADGE: Record<EmulatorPlatform, string> = {
  switch: "SWITCH",
  ps2: "PS2",
  gamecube: "GC",
  wii: "WII",
  psp: "PSP",
  ps1: "PS1",
  gba: "GBA",
  snes: "SNES",
  n64: "N64",
  nds: "NDS",
  custom: "RETRO",
};

export const PLATFORM_LABEL: Record<EmulatorPlatform, string> = {
  switch: "SWITCH",
  ps2: "PS2",
  gamecube: "GAMECUBE",
  wii: "WII",
  psp: "PSP",
  ps1: "PS1",
  gba: "GBA",
  snes: "SNES",
  n64: "N64",
  nds: "NDS",
  custom: "RETRO",
};

export function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "";
  if (bytes >= 1e9) return (bytes / 1e9).toFixed(1) + " GB";
  if (bytes >= 1e6) return (bytes / 1e6).toFixed(1) + " MB";
  return Math.max(1, Math.round(bytes / 1e3)) + " KB";
}

export type GraphicsBackend = "auto" | "d3dmetal" | "dxmt" | "dxvk" | "wined3d";
export type SyncMode = "msync" | "esync" | "none";

export type SteamDownloadStatus =
  | "ready"
  | "downloading"
  | "staging"
  | "paused"
  | "update_required"
  | "uninstalled";

export interface SteamAppState {
  status: SteamDownloadStatus;
  stateFlags: number;
  progress: number;
  bytesDownloaded: number;
  bytesToDownload: number;
  bytesStaged: number;
  bytesToStage: number;
  lastPlayed?: number | null;
}

export interface ActiveGame {
  id: string;
  title: string;
  kind: string;
  bottleName?: string | null;
}

export interface ResolutionOverride {
  width?: number;
  height?: number;
  windowMode?: "default" | "fullscreen" | "borderless" | "windowed";
  extraArgs?: string;
}

export type CompatTier =
  | "verified"
  | "playable"
  | "caution"
  | "blocked"
  | "unknown";

export interface SetupDiffEntry {
  key: string;
  label: string;
  currentValue: string;
  recommendedValue: string;
}

export interface CompatUserVerdict {
  rating: "great" | "playable" | "issues";
  note?: string;
  verifiedSetupSummary?: string;
  updatedAtUnix: number;
}

export interface CompatibilityReport {
  itemId: string;
  tier: CompatTier;
  tierReason: string;
  expectedPerformance: string;
  detectedTech: string[];
  advisories: string[];
  recommendedCrossOver?: {
    graphicsBackend: GraphicsBackend;
    syncMode: SyncMode;
    rosettaAvx?: boolean;
    enableMetalFx?: boolean;
    diffs: SetupDiffEntry[];
    envPatch: Record<string, string>;
  };
  emulatorAdvice?: {
    recommendedScale: string;
    rendererHint: string;
  };
  externalLinks: {
    codeweaversUrl?: string;
    macGamingDbUrl?: string;
  };
  userVerdict?: CompatUserVerdict;
}

export interface HardwareProfile {
  chipName: string;
  gpuCores?: number | null;
  gpuTier: "base" | "pro" | "max" | "ultra" | "intel";
  memoryGb: number;
  memoryTier: "8gb_or_less" | "16gb" | "24gb_plus";
  modelName: string;
  fanless: boolean;
  macosVersion: string;
  crossoverVersion?: string | null;
  summary: string;
}

export interface ArtworkAssets {
  posterUrl?: string; // 2:3 vertical poster (local cached path or asset protocol URL)
  tileUrl?: string; // 16:9 or square tile fallback
  heroUrl?: string; // full-bleed 16:9 hero backdrop
  logoUrl?: string; // transparent title logo
  accentColor?: string; // subtle extracted dominant tone
}

export interface BaseItem {
  id: string; // e.g. "cx:Steam:1091500", "mac:com.roblox.Roblox", "web:netflix", "movie:<hash>"
  kind: HubItemKind;
  title: string;
  subtitle?: string; // e.g. Bottle name, "macOS Native", "4K HDR · 2h 18m"
  lastUsedUnix?: number;
  pinned?: boolean;
  offlineDrive?: string;
  appMissing?: boolean;
  steamState?: SteamAppState;
  played?: number;
  artwork: ArtworkAssets;
  crossoverMeta?: {
    appId: string;
    bottleName: string;
    installDir: string;
    sizeOnDiskBytes: number;
    perGameEnvOverrides?: Record<string, string>;
    extraLaunchArgs?: string;
  };
  nativeMeta?: {
    steamAppId?: string;
    installDir?: string;
    appPath?: string; // e.g. "/Applications/Roblox.app"
    bundleId?: string;
  };
  emulatorMeta?: {
    platform: EmulatorPlatform;
    emulatorId: string;
    romPath: string;
    fileSizeBytes: number;
    corePath?: string;
  };
  streamingMeta?: {
    launchMode: "safari_webapp" | "embedded_webview" | "external_url";
    safariAppPath?: string; // e.g. "~/Applications/Netflix.app"
    url: string;
  };
  movieMeta?: {
    filePath: string;
    tmdbId?: number;
    year?: string;
    overview?: string;
    rating?: number;
    runtimeMinutes?: number;
    positionSecs?: number;
    subtitlePaths: string[];
    languages: string[];
    resolution?: string;
    codec?: string;
    added?: number;
    originalTitle?: string;
    downloading?: boolean;
    embeddedSubtitles?: {
      sid: number;
      language: string;
      title: string;
      codec: string;
    }[];
    season?: number;
    episode?: number;
    episodeTitle?: string;
    mediaType?: "movie" | "tv";
    rootFolder?: string;
    relativeFolders?: string[];
  };
}

export interface UserGroup {
  id: string;
  name: string;
  scope: "games" | "movies";
  itemIds: string[];
}
type Specific<K extends HubItemKind, F extends keyof BaseItem> = BaseItem & {
  kind: K;
} & Required<Pick<BaseItem, F>>;
export type Env = Record<string, string>;
export type HubItem = (
  | Specific<"crossover_steam", "crossoverMeta">
  | Specific<"macos_native", "nativeMeta">
  | Specific<"emulator_rom", "emulatorMeta">
  | Specific<"streaming_web", "streamingMeta">
  | Specific<"local_movie", "movieMeta">
) & { settings?: Env };
export type RomItem = Extract<HubItem, { kind: "emulator_rom" }>;
export type Library = { items: HubItem[]; app?: string };
export const samples: HubItem[] = [
  ...Object.entries({
    "1245620": "ELDEN RING",
    "1091500": "Cyberpunk 2077",
    "1174180": "Red Dead Redemption 2",
    "1145360": "Hades",
    "367520": "Hollow Knight",
    "1086940": "Baldur’s Gate 3",
    "814380": "Sekiro™",
    "413150": "Stardew Valley",
    "1151640": "Horizon Zero Dawn",
    "1172470": "Apex Legends",
  })
    .sort(([a], [b]) => order(a) - order(b))
    .map(([appId, title], i): HubItem => ({
      id: "cx:Steam:" + appId,
      title,
      kind: "crossover_steam",
      pinned: i === 0 || i === 3,
      artwork: {},
      subtitle: "Steam",
      settings:
        appId === "1245620"
          ? { CX_GRAPHICS_BACKEND: "dxmt", WINEMSYNC: "0", WINEESYNC: "1" }
          : appId === "814380"
            ? { CX_GRAPHICS_BACKEND: "d3dmetal", WINEMSYNC: "1" }
            : { CX_GRAPHICS_BACKEND: "d3dmetal", WINEMSYNC: "1" },
      steamState:
        appId === "1091500"
          ? {
              status: "downloading",
              stateFlags: 1048832,
              progress: 0.64,
              bytesDownloaded: 44_800_000_000,
              bytesToDownload: 70_000_000_000,
              bytesStaged: 0,
              bytesToStage: 0,
            }
          : {
              status: "ready",
              stateFlags: 4,
              progress: 1,
              bytesDownloaded: 0,
              bytesToDownload: 0,
              bytesStaged: 0,
              bytesToStage: 0,
            },
      crossoverMeta: {
        appId,
        bottleName: "Steam",
        installDir: "Steam/steamapps/common/" + title,
        sizeOnDiskBytes: 0,
      },
    })),
  {
    id: "mac:steam:391540",
    title: "Undertale",
    kind: "macos_native",
    nativeMeta: {
      steamAppId: "391540",
      installDir: "/Volumes/Game SSD/SteamLibrary/steamapps/common/Undertale",
    },
    artwork: {},
  },
  ...["Roblox", "Minecraft"].map((title): HubItem => ({
    id: "mac:" + title,
    title,
    kind: "macos_native",
    artwork: {},
    nativeMeta: { appPath: "/Applications/" + title + ".app" },
  })),
  {
    id: "emu:ps2:shadow-of-the-colossus",
    title: "Shadow of the Colossus",
    kind: "emulator_rom",
    pinned: true,
    artwork: {},
    emulatorMeta: {
      platform: "ps2",
      emulatorId: "pcsx2",
      romPath: "/Users/demo/ROMs/PS2/Shadow of the Colossus (USA).chd",
      fileSizeBytes: 2_380_000_000,
    },
  },
  {
    id: "emu:switch:zelda-totk",
    title: "The Legend of Zelda: Tears of the Kingdom",
    kind: "emulator_rom",
    artwork: {},
    emulatorMeta: {
      platform: "switch",
      emulatorId: "ryujinx",
      romPath:
        "/Users/demo/ROMs/Switch/The Legend of Zelda - Tears of the Kingdom (USA).nsp",
      fileSizeBytes: 17_600_000_000,
    },
  },
  {
    id: "emu:gba:metroid-fusion",
    title: "Metroid Fusion",
    kind: "emulator_rom",
    artwork: {},
    emulatorMeta: {
      platform: "gba",
      emulatorId: "retroarch",
      romPath: "/Volumes/Game SSD/ROMs/GBA/Metroid Fusion (USA).gba",
      fileSizeBytes: 8_800_000,
      corePath:
        "~/Library/Application Support/RetroArch/cores/mgba_libretro.dylib",
    },
  },
  {
    kind: "local_movie",
    id: "movie:arrival",
    title: "Arrival",
    artwork: { accentColor: "#304852" },
    movieMeta: {
      filePath: "~/Movies/Arrival.mkv",
      year: "2016",
      overview:
        "一位語言學家受邀解讀外星訪客的訊息，逐漸發現語言與時間之間的關聯。",
      runtimeMinutes: 116,
      positionSecs: 4440,
      rating: 7.6,
      resolution: "4K",
      codec: "HEVC",
      subtitlePaths: ["~/Movies/Arrival.zh-TW.srt", "~/Movies/Arrival.en.ass"],
      languages: ["zh-TW", "en"],
    },
  },
  ...[
    ["The Secret Life of Walter Mitty", "2013", "114", "#5f8e98", []],
    ["Dune", "2021", "155", "#a26131", ["Sci-Fi"]],
    ["Interstellar", "2014", "169", "#586475", ["Sci-Fi"]],
    ["The Grand Budapest Hotel", "2014", "100", "#854858", []],
  ].map(([title, year, length, accentColor, relativeFolders], i): HubItem => ({
    id: "movie:sample-" + i,
    kind: "local_movie",
    title: title as string,
    artwork: { accentColor: accentColor as string },
    movieMeta: {
      filePath:
        "~/Movies/" +
        ((relativeFolders as string[]).length
          ? (relativeFolders as string[]).join("/") + "/"
          : "") +
        title +
        ".mkv",
      year: year as string,
      runtimeMinutes: Number(length),
      resolution: "1080p",
      codec: "H.264",
      mediaType: "movie",
      rootFolder: "~/Movies",
      relativeFolders: relativeFolders as string[],
      languages: ["en"],
      subtitlePaths: ["~/Movies/" + title + ".en.srt"],
    },
  })),
  ...[
    [1, 1, "The New World"],
    [1, 2, "Sunrise"],
  ].map(([season, episode, episodeTitle]): HubItem => ({
    id: `movie:sample-tmithc-s0${season}e0${episode}`,
    kind: "local_movie",
    title: "The Man in the High Castle",
    artwork: { accentColor: "#2f3542" },
    movieMeta: {
      filePath: `~/Movies/The Man in the High Castle/Season ${season}/The Man in the High Castle (2015) - S0${season}E0${episode} - ${episodeTitle}.mkv`,
      year: "2015",
      season: season as number,
      episode: episode as number,
      episodeTitle: episodeTitle as string,
      mediaType: "tv",
      runtimeMinutes: 60,
      resolution: "1080p",
      codec: "HEVC",
      rootFolder: "~/Movies",
      relativeFolders: ["The Man in the High Castle", `Season ${season}`],
      languages: ["en"],
      subtitlePaths: [],
    },
  })),
];
function order(id: string) {
  return [
    "1245620",
    "1091500",
    "1174180",
    "1145360",
    "367520",
    "1086940",
    "814380",
    "413150",
    "1151640",
    "1172470",
  ].indexOf(id);
}
export function sync(s: Env): SyncMode {
  return s.WINEMSYNC === "1" ? "msync" : s.WINEESYNC === "1" ? "esync" : "none";
}
export function label(item: HubItem) {
  return item.crossoverMeta
    ? "CrossOver"
    : item.emulatorMeta
      ? PLATFORM_BADGE[item.emulatorMeta.platform] +
        " · " +
        item.emulatorMeta.emulatorId.toUpperCase()
      : item.nativeMeta?.steamAppId
        ? "Steam · macOS"
        : item.nativeMeta
          ? "macOS Native"
          : item.movieMeta
            ? "Local movie"
            : "Streaming";
}

export type Stream = Extract<HubItem, { kind: "streaming_web" }>;
export type StreamMode = Stream["streamingMeta"]["launchMode"];
export type CustomSite = { id: string; title: string; url: string };

export type Movie = Extract<HubItem, { kind: "local_movie" }>;

export const steamId = (item: HubItem) =>
  item.nativeMeta?.steamAppId || item.crossoverMeta?.appId;

export function formatEpisodeCode(
  season?: number | null,
  episode?: number | null,
): string | undefined {
  if (typeof season !== "number" || typeof episode !== "number") return undefined;
  return `S${String(season).padStart(2, "0")}E${String(episode).padStart(2, "0")}`;
}

export function folderArtKey(
  rootFolder: string,
  relFolders: string[],
): string {
  const joined = [rootFolder.replace(/\/+$/, ""), ...relFolders]
    .filter(Boolean)
    .join("/");
  return `folder:${joined}`;
}

export function groupArtKey(groupId: string): string {
  return `group:${groupId}`;
}

export function movieFolderKeys(movie: Movie): string[] {
  const root = movie.movieMeta.rootFolder || "";
  const rel = movie.movieMeta.relativeFolders || [];
  if (!root && !rel.length) return [];
  const keys: string[] = [];
  for (let i = rel.length; i >= 1; i--) {
    keys.push(folderArtKey(root, rel.slice(0, i)));
  }
  return keys;
}

export function movieFolderTargets(
  movie: Movie,
  allMovies: Movie[],
): { key: string; label: string; count: number }[] {
  const root = movie.movieMeta.rootFolder || "";
  const rel = movie.movieMeta.relativeFolders || [];
  if (!rel.length) return [];
  const targets: { key: string; label: string; count: number }[] = [];
  for (let i = rel.length; i >= 1; i--) {
    const prefix = rel.slice(0, i);
    const key = folderArtKey(root, prefix);
    const count = allMovies.filter((m) => {
      const mRoot = m.movieMeta.rootFolder || "";
      const mRel = m.movieMeta.relativeFolders || [];
      return (
        mRoot === root &&
        mRel.length >= i &&
        prefix.every((seg, idx) => mRel[idx] === seg)
      );
    }).length;
    targets.push({ key, label: prefix[prefix.length - 1], count });
  }
  return targets;
}
export function progress(item: HubItem) {
  const duration = (item.movieMeta?.runtimeMinutes || 0) * 60;
  const position = item.movieMeta?.positionSecs || 0;
  const ratio = position / duration;
  return ratio >= 0.03 && ratio <= 0.92
    ? { ratio, left: Math.ceil((duration - position) / 60) }
    : undefined;
}
export function connectTip(item: HubItem) {
  return item.offlineDrive
    ? "Connect " + item.offlineDrive + " to launch"
    : undefined;
}
export function steamBusyState(item: HubItem): SteamAppState | undefined {
  return item.steamState && item.steamState.status !== "ready"
    ? item.steamState
    : undefined;
}
export function steamStateLabel(state: SteamAppState): string {
  const pct = Math.round(Math.max(0, Math.min(1, state.progress || 0)) * 100);
  if (state.status === "downloading")
    return state.bytesToDownload > 0 ? `Downloading ${pct}%` : "Downloading…";
  if (state.status === "staging")
    return state.bytesToStage > 0 ? `Installing ${pct}%` : "Installing…";
  if (state.status === "paused")
    return pct > 0 ? `Update Paused · ${pct}%` : "Update Paused";
  if (state.status === "update_required") return "Update Required";
  if (state.status === "uninstalled") return "Not Installed";
  return "Ready";
}
export function requiresNetwork(item: HubItem): boolean {
  if (item.kind === "streaming_web") return true;
  if (item.kind === "macos_native") {
    const t = item.title.toLowerCase();
    return [
      "roblox",
      "league of legends",
      "world of warcraft",
      "valorant",
      "genshin",
      "fortnite",
      "osu!",
    ].some((name) => t.includes(name));
  }
  return false;
}
