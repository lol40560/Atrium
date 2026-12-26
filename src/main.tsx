import { Ambient, useAmbient } from "./Ambient";
import { CompatHeroPill, useCompatSummaries } from "./Compat";
import { Onboarding } from "./Onboarding";
import {
  useDevices,
  useConsole,
  ControlCenter,
  StatusControls,
} from "./ControlCenter";
import {
  connectTip,
  folderArtKey,
  formatBytes,
  formatEpisodeCode,
  groupArtKey,
  movieFolderTargets,
  PLATFORM_BADGE,
  PLATFORM_LABEL,
  progress,
  requiresNetwork,
  steamBusyState,
  steamId,
  steamStateLabel,
  type ActiveGame,
  type EmulatorPlatform,
  type SteamAppState,
} from "./library";
import {
  FolderTile,
  InlineGroupCreator,
  StatusDropdown,
  deleteGroup,
  renameGroup,
} from "./Groups";
import { DetailStage } from "./DetailStage";
import {
  emulatorDisplayName,
  EmulatorDetailDrawer,
  romArtQuery,
  useEmulatorPresets,
  useRomArt,
} from "./Emulators";
import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import { MusicPill, SpotifyDrawer } from "./Spotify";
import { accent, Customize, useNativeArt, nativeQuery } from "./Artwork";
import { listen } from "@tauri-apps/api/event";
import { invoke, convertFileSrc, isTauri } from "@tauri-apps/api/core";
import {
  motion,
  AnimatePresence,
  MotionConfig,
  useScroll,
  useTransform,
  useReducedMotion,
} from "framer-motion";
import {
  ChevronLeft,
  ChevronRight,
  Play,
  Settings as Gear,
  Pin,
  Search,
  SlidersHorizontal,
  Film,
  Subtitles,
  ArrowUpRight,
  Plus,
  WifiOff,
  Download,
  Folder,
  Pencil,
  Trash2,
  Image as ImageIcon,
  Radio,
} from "lucide-react";
import { type HubItem, type Library, samples, sync, label } from "./library";
import { forced, usePrefs, set, tick, message, useArt, resolveCustomArtPath } from "./runtime";
import { useT } from "./i18n";
import { Modal, Settings, BottleSettingsDrawer, Palette, type DetailTab } from "./Panels";
import { OverlayApp } from "./Overlay";
import {
  BrandScene,
  launchStream,
  needsSetup,
  ServicePanel,
  SetupGuide,
  streamLabel,
  useStreaming,
} from "./Streaming";
import {
  useMovies,
  browseMovieFolder,
  MovieSettings,
  MovieTools,
  MovieInfo,
  MoviePanel,
  useSubtitleSearch,
  useProbe,
  chosen,
} from "./Movies";
import { ShareModal, type ShareStatus } from "./ShareModal";
import { EASE, SPRING_OVERLAY, SPRING_PILL } from "./Motion";
import "./style.css";
import "./movies.css";
import "./streaming.css";
import "./console.css";
import "./living.css";
import "./emulators.css";
import "./compat.css";
import "./onboarding.css";
import "./share.css";
const glide = {
  type: "spring",
  stiffness: 420,
  damping: 32,
  mass: 0.7,
} as const;
const ease = [0.22, 1, 0.36, 1] as const;
const rise = {
  hidden: { y: 10, opacity: 0 },
  visible: { y: 0, opacity: 1, transition: { duration: 0.32, ease } },
};
const client = new QueryClient({
  defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } },
});
function timePlayed(seconds: number) {
  if (seconds >= 3600) return (seconds / 3600).toFixed(1) + " hrs played";
  if (seconds < 60) return "< 1 min played";
  const minutes = Math.floor(seconds / 60);
  return minutes + (minutes === 1 ? " min" : " mins") + " played";
}
function Clock() {
  const [now, time] = useState(new Date());
  useEffect(() => {
    const timer = setInterval(() => time(new Date()), 10000);
    return () => clearInterval(timer);
  }, []);
  return (
    <time>
      {now.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" })}
    </time>
  );
}
function Art({
  game,
  kind,
}: {
  game: HubItem;
  kind: "tile" | "hero" | "poster" | "logo";
}) {
  const ref = useRef<HTMLSpanElement>(null),
    [visible, show] = useState(kind === "hero" || kind === "logo"),
    [shown, loaded] = useState(""),
    [broken, fail] = useState(""),
    [ratio, setRatio] = useState<number | null>(null),
    [tone, color] = useState("#354958"),
    [iconError, hide] = useState("");
  useEffect(() => {
    if (visible) return;
    const io = new IntersectionObserver(
      (es) => {
        if (es[0].isIntersecting) show(true);
      },
      { rootMargin: "220px" },
    );
    io.observe(ref.current!);
    return () => io.disconnect();
  }, [visible]);
  const slot = kind === "tile" ? "poster" : kind;
  const path = usePrefs((p) =>
    resolveCustomArtPath(p, game, slot, p.mock || forced ? "demo:" : ""),
  );
  const fitPref = usePrefs(
    (p) => p.artFit[(p.mock || forced ? "demo:" : "") + game.id] || "auto",
  );
  const native = useNativeArt(
    game.id,
    visible && !!game.nativeMeta && !game.nativeMeta.steamAppId,
  );
  const romArt = useRomArt(
    game.id,
    visible && game.kind === "emulator_rom" && (!path || !!broken),
  );
  const base = useArt(game, kind, visible && (!path || !!broken));
  const auto =
    game.kind === "emulator_rom"
      ? kind === "tile"
        ? romArt?.hero || romArt?.poster
        : romArt?.[kind]
      : kind === "tile"
        ? native?.hero || native?.poster
        : native?.[kind];
  const picked = path ? convertFileSrc(path) : null;
  const url =
    picked && picked !== broken ? picked : auto ? convertFileSrc(auto) : base;
  useEffect(() => {
    setRatio(null);
  }, [url]);
  const ready = !!url && shown === url;
  const useContain =
    kind === "poster" &&
    ready &&
    (fitPref === "fit" || (fitPref === "auto" && ratio !== null && ratio > 0.78));
  const icon = native?.icon && convertFileSrc(native.icon);
  const fallback = !ready && icon && iconError !== icon && kind !== "logo";
  const romFallback = !ready && game.kind === "emulator_rom" && kind !== "logo";
  if (
    game.kind === "streaming_web" &&
    kind === "hero" &&
    (!url || broken === url)
  )
    return <BrandScene game={game} />;
  return (
    <span
      ref={ref}
      className={
        "art " +
        kind +
        (ready ? " ready" : "") +
        (fallback ? " nativeFallback" : "") +
        (romFallback ? " romArt" : "") +
        (game.streamingMeta && !path
          ? " serviceMark " + game.id.split(":")[1]
          : "") +
        (game.movieMeta ? " filmArt" : "")
      }
      style={{
        background: fallback
          ? "radial-gradient(ellipse at " +
            (kind === "hero" ? "70% 42%" : "50% 30%") +
            "," +
            tone +
            ",#10141b 76%)"
          : undefined,
        backgroundColor:
          kind === "tile" ||
          kind === "poster" ||
          (kind === "hero" && game.movieMeta)
            ? game.artwork.accentColor
            : undefined,
      }}
    >
      {fallback && (
        <img
          className="nativeIcon"
          src={icon}
          alt=""
          crossOrigin="anonymous"
          onLoad={(e) => color(accent(e.currentTarget))}
          onError={() => hide(icon)}
        />
      )}
      {romFallback && kind !== "hero" && (
        <span className="platformBadge">
          {PLATFORM_BADGE[game.emulatorMeta.platform]}
        </span>
      )}
      {kind !== "hero" && !ready && <strong>{game.title}</strong>}
      {url && broken !== url && useContain && (
        <img className="artBackdrop" src={url} alt="" aria-hidden="true" draggable={false} />
      )}
      {url && broken !== url && (
        <img
          className={useContain ? "artContain" : undefined}
          src={url}
          alt=""
          draggable={false}
          onLoad={(e) => {
            const img = e.currentTarget;
            if (img.naturalWidth > 0 && img.naturalHeight > 0) {
              setRatio(img.naturalWidth / img.naturalHeight);
            }
            loaded(url);
          }}
          onError={() => fail(url)}
        />
      )}
    </span>
  );
}
type Tab = "Home" | "Games" | "Media";
type Panel =
  | "Spotify"
  | "Control Center"
  | "Customize Artwork…"
  | "Movie settings"
  | "Settings"
  | "Quick Launch"
  | "Watch Together"
  | "detail"
  | "Add service"
  | null;
type ActiveSessionInfo = {
  id: string;
  title: string;
  kind: string;
  bottleName?: string | null;
  phase: "launching" | "installing" | "running";
  startedAtUnix?: number | null;
  installerName?: string | null;
};

function App({ reduce }: { reduce: boolean }) {
  const { t } = useT();
  const [ring, highlight] = useState(""),
    [launches, launch] = useState<string[]>([]);
  const [detailTab, setDetailTab] = useState<DetailTab>("overview");
  function openDetail(nextTab: DetailTab = "overview") {
    setDetailTab(nextTab);
    open("detail");
  }
  const { scrollY } = useScroll();
  const y = useTransform(scrollY, [0, 650], [0, -64]);
  const opacity = useTransform(scrollY, [0, 550], [1, 0.18]);
  const filter = useTransform(scrollY, [0, 520], ["blur(0px)", "blur(5px)"]);
  useEffect(() => {
    if (!isTauri()) return;
    const stop = listen("spotify-drawer", () =>
      open((old) => (old === "Spotify" ? null : "Spotify")),
    );
    return () => {
      void stop.then((remove) => remove());
    };
  }, []);

  const p = usePrefs(),
    mock = p.mock || forced,
    scope = (id: string) => (mock ? "demo:" : "") + id;
  const [tab, view] = useState<Tab>("Home"),
    [panel, open] = useState<Panel>(null),
    [selected, select] = useState(""),
    [pad, connect] = useState(false),
    [notice, notify] = useState("");
  const [filmsOnly, setFilmsOnly] = useState(false);
  const [gameFilter, setGameFilter] = useState<
    "all" | "crossover" | "macos" | "retro"
  >("all");
  const [platformFilter, setPlatformFilter] = useState<
    EmulatorPlatform | "all"
  >("all");
  const [compatFilter, setCompatFilter] = useState<
    "all" | "verified" | "playable" | "needs_setup"
  >("all");
  const [movieFolderPath, setMovieFolderPath] = useState<string[]>([]);
  const [activeMovieGroupId, setActiveMovieGroupId] = useState("");
  const [activeGameGroupId, setActiveGameGroupId] = useState("");
  const [creatingMovieGroup, setCreatingMovieGroup] = useState(false);
  const [creatingGameGroup, setCreatingGameGroup] = useState(false);
  const [renamingGroupId, setRenamingGroupId] = useState("");
  const [renameDraft, setRenameDraft] = useState("");
  const [customizeTarget, setCustomizeTarget] = useState<{
    key: string;
    label: string;
    count: number;
  } | null>(null);
  const [detailItemId, setDetailItemId] = useState("");
  const detailReturnScroll = useRef(0);
  const gallery = tab === "Media" && filmsOnly;
  const hoverTarget = useRef<HTMLElement | null>(null);
  const rail = useRef<HTMLDivElement>(null),
    timer = useRef<number>(0),
    toast = useRef<number>(0),
    pending = useRef(new Set<string>());
  const [warning, warn] = useState<{
    item: HubItem;
    highMem: boolean;
    lowPower: boolean;
  } | null>(null);
  const [liveSteamStates, setLiveSteamStates] = useState<
    Record<string, SteamAppState>
  >({});
  const [activeSessions, setActiveSessions] = useState<ActiveSessionInfo[]>(
    [],
  );
  const [installerAlert, setInstallerAlert] = useState<{
    id: string;
    title: string;
    bottleName: string;
    installerName: string;
  } | null>(null);
  const [forceQuitTarget, setForceQuitTarget] =
    useState<ActiveSessionInfo | null>(null);
  const [sessionNow, setSessionNow] = useState(() =>
    Math.floor(Date.now() / 1000),
  );
  const [steamAttention, setSteamAttention] = useState<{
    id: string;
    title: string;
    bottleName: string;
    clue?: string | null;
  } | null>(null);
  const [activeGamePrompt, setActiveGamePrompt] = useState<{
    running: ActiveGame;
    next: HubItem;
  } | null>(null);
  const [emulatorCrash, setEmulatorCrash] = useState<{
    id: string;
    title: string;
    emulatorId: string;
    emulatorName: string;
    exitCode?: number | null;
    hint: string;
  } | null>(null);
  const [youtubeTvOpen, setYoutubeTvOpen] = useState(false);
  const [shareStatus, setShareStatus] = useState<ShareStatus | null>(null);
  const [shareTargetMovie, setShareTargetMovie] = useState<Extract<HubItem, { kind: "local_movie" }> | undefined>(undefined);
  const [onboardingOpen, setOnboardingOpen] = useState(
    () => !p.onboardingCompleted && !forced,
  );
  const crashTimer = useRef<number>(0);
  const checking = useRef(false);
  const mode = useConsole(mock, tell);
  const devices = useDevices(mock, pad);
  const ambient = useAmbient(
    mock,
    !!panel ||
      !!warning ||
      !!launches.length ||
      !!activeGamePrompt ||
      !!steamAttention ||
      !!installerAlert ||
      !!forceQuitTarget ||
      !!emulatorCrash ||
      youtubeTvOpen ||
      onboardingOpen,
    tell,
  );
  useEffect(() => {
    if (mock || !isTauri()) return;
    void invoke("set_overlay_hotkey", {
      hotkey: p.overlayHotkey || "Cmd+Shift+G",
    }).catch(() => {});
  }, [mock, p.overlayHotkey]);
  useEffect(() => {
    if (!activeSessions.some((s) => s.phase === "running")) return;
    const id = window.setInterval(
      () => setSessionNow(Math.floor(Date.now() / 1000)),
      15000,
    );
    return () => clearInterval(id);
  }, [activeSessions]);
  useEffect(() => {
    if (mock || !isTauri()) {
      setYoutubeTvOpen(false);
      setActiveSessions([]);
      return;
    }
    void invoke<boolean>("youtube_tv_open")
      .then((openState) => setYoutubeTvOpen(!!openState))
      .catch(() => {});
    void invoke<ShareStatus | null>("share_status")
      .then((st) => setShareStatus(st || null))
      .catch(() => {});
    void invoke<ActiveSessionInfo[]>("active_sessions")
      .then((list) => setActiveSessions(list || []))
      .catch(() => {});
    const clearPending = (id: string) => {
      const scoped = scope(id);
      pending.current.delete(scoped);
      launch((old) => old.filter((x) => x !== scoped));
    };
    const listeners = [
      listen<Record<string, SteamAppState>>("steam-state-update", (e) => {
        setLiveSteamStates(e.payload || {});
      }),
      listen<ActiveSessionInfo[]>("active-sessions-changed", (e) => {
        setActiveSessions(e.payload || []);
        setSessionNow(Math.floor(Date.now() / 1000));
        if (
          e.payload?.some(
            (s) => s.phase === "running" || s.phase === "installing",
          )
        ) {
          for (const s of e.payload) {
            if (s.phase === "running") clearPending(s.id);
          }
        }
      }),
      listen<{
        id: string;
        title: string;
        bottleName: string;
        installerName: string;
      }>("steam-installer-running", (e) => {
        if (e.payload?.id) clearPending(e.payload.id);
        setInstallerAlert(e.payload);
      }),
      listen<{ id: string }>("steam-launch-ready", (e) => {
        if (e.payload?.id) clearPending(e.payload.id);
      }),
      listen<{
        id: string;
        title: string;
        bottleName: string;
        clue?: string | null;
      }>("steam-attention-needed", (e) => {
        if (e.payload?.id) clearPending(e.payload.id);
        setSteamAttention(e.payload);
      }),
      listen<{
        id: string;
        title: string;
        emulatorId: string;
        emulatorName: string;
        exitCode?: number | null;
        hint: string;
      }>("emulator-fast-crash", (e) => {
        if (e.payload?.id) clearPending(e.payload.id);
        setEmulatorCrash(e.payload);
        clearTimeout(crashTimer.current);
        crashTimer.current = window.setTimeout(
          () => setEmulatorCrash(null),
          12000,
        );
      }),
      listen<boolean>("youtube-tv-state", (e) => {
        setYoutubeTvOpen(!!e.payload);
      }),
      listen<ShareStatus | null>("share-status-changed", (e) => {
        setShareStatus(e.payload || null);
      }),
    ];
    return () => {
      clearTimeout(crashTimer.current);
      for (const l of listeners) void l.then((stop) => stop());
    };
  }, [mock]);
  const lib = useQuery({
    queryKey: ["library", mock, p.paths, p.custom, p.romFolders, p.customEmulators],
    refetchOnWindowFocus: !mock,
    staleTime: 15000,
    queryFn: () =>
      mock
        ? ({ items: samples } as Library)
        : invoke<Library>("scan", {
            paths: p.paths,
            custom: p.custom,
            romFolders: p.romFolders,
            customEmulators: p.customEmulators,
          }),
  });
  const emuPresets = useEmulatorPresets(mock);
  useEffect(() => {
    if (!lib.dataUpdatedAt || !isTauri()) return;
    for (const item of lib.data?.items || []) {
      if (!item.offlineDrive && item.nativeMeta && !item.nativeMeta.steamAppId)
        void client.prefetchQuery(nativeQuery(item.id, mock));
      if (!item.offlineDrive && item.kind === "emulator_rom" && !mock)
        void client.prefetchQuery(romArtQuery(item.id, mock));
    }
  }, [lib.dataUpdatedAt, mock]);
  const streams = useStreaming(mock);
  const cinema = useMovies(mock);
  const finder = useSubtitleSearch(mock);
  const candidates: HubItem[] = [
    ...(lib.data?.items || []).filter((g) => !g.movieMeta),
    ...streams.services,
    ...cinema.items,
  ].map((g) => {
    const liveSteam = !mock ? liveSteamStates[g.id] : undefined;
    const steamLastPlayed = devices.played[g.id]?.steamLastPlayed || 0;
    const mergedLastUsed =
      Math.max(
        p.recent[scope(g.id)] || 0,
        g.lastUsedUnix || 0,
        steamLastPlayed,
      ) || undefined;
    const base = {
      ...g,
      offlineDrive:
        mock &&
        p.demoOffline &&
        (g.id === "mac:steam:391540" || g.id === "emu:gba:metroid-fusion")
          ? "Game SSD"
          : g.offlineDrive,
      steamState: liveSteam || g.steamState,
      played: devices.played[g.id]?.totalSeconds,
      pinned: p.pins[scope(g.id)] ?? g.pinned,
      lastUsedUnix: mergedLastUsed,
      settings:
        mock && g.crossoverMeta ? { ...g.settings, ...p.preview } : g.settings,
    };
    if (base.kind === "emulator_rom") {
      const ov = p.romOverrides[scope(base.id)];
      if (ov) {
        return {
          ...base,
          emulatorMeta: {
            ...base.emulatorMeta,
            emulatorId: ov.emulatorId || base.emulatorMeta.emulatorId,
            corePath:
              ov.corePath !== undefined
                ? ov.corePath
                : base.emulatorMeta.corePath,
          },
        };
      }
    }
    return base;
  });
  // Keep both launch routes accessible while showing one card per Steam AppID.
  const routes = new Map<string, HubItem[]>();
  for (const g of candidates) {
    const id = steamId(g);
    if (id) routes.set(id, [...(routes.get(id) || []), g]);
  }
  const all = candidates.filter((g) => {
    const id = steamId(g);
    if (!id) return true;
    const group = routes.get(id)!;
    const preferred = group.find((x) => x.id === p.preferred[scope(id)]);
    return (
      (preferred && !preferred.offlineDrive
        ? preferred
        : group.find((x) => x.nativeMeta && !x.offlineDrive) ||
          group.find((x) => !x.offlineDrive) ||
          preferred ||
          group[0]) === g
    );
  });
  const games = all.filter(
    (g) => g.crossoverMeta || g.nativeMeta || g.emulatorMeta,
  );
  const compatSummaries = useCompatSummaries(
    mock,
    games,
    lib.dataUpdatedAt,
    scope,
  );
  const romPlatforms = Array.from(
    new Set(
      games
        .filter((g): g is Extract<HubItem, { kind: "emulator_rom" }> => g.kind === "emulator_rom")
        .map((g) => g.emulatorMeta.platform),
    ),
  );
  const gameGroups = p.groups.filter((g) => g.scope === "games");
  const movieGroups = p.groups.filter((g) => g.scope === "movies");
  const activeGameGroup = gameGroups.find((g) => g.id === activeGameGroupId);
  const activeMovieGroup = movieGroups.find((g) => g.id === activeMovieGroupId);
  const displayedGames =
    tab !== "Games"
      ? games
      : games.filter((g) => {
          if (activeGameGroup && !activeGameGroup.itemIds.includes(g.id))
            return false;
          if (gameFilter === "crossover" && !g.crossoverMeta) return false;
          if (gameFilter === "macos" && !g.nativeMeta) return false;
          if (gameFilter === "retro") {
            if (g.kind !== "emulator_rom") return false;
            if (
              platformFilter !== "all" &&
              g.emulatorMeta.platform !== platformFilter
            )
              return false;
          }
          if (compatFilter !== "all") {
            const rep = compatSummaries[g.id];
            if (!rep) return false;
            if (compatFilter === "verified" && rep.tier !== "verified")
              return false;
            if (compatFilter === "playable" && rep.tier !== "playable")
              return false;
            if (
              compatFilter === "needs_setup" &&
              !(
                (rep.recommendedCrossOver?.diffs.length || 0) > 0 ||
                rep.tier === "caution" ||
                rep.tier === "blocked"
              )
            )
              return false;
          }
          return true;
        });
  const media = all.filter((g) => g.kind === "streaming_web");
  const movies = all.filter(
    (g): g is Extract<HubItem, { kind: "local_movie" }> =>
      g.kind === "local_movie",
  );
  const folderView = browseMovieFolder(movies, movieFolderPath);
  const recent = all
    .filter((g) =>
      g.movieMeta
        ? progress(g) || g.pinned || g.lastUsedUnix
        : !g.streamingMeta || g.pinned,
    )
    .sort((a, b) => (b.lastUsedUnix || 0) - (a.lastUsedUnix || 0));
  const pinned = recent.filter((g) => g.streamingMeta);
  const home = recent
    .filter((g) => !g.streamingMeta)
    .filter((g, i) => mock || g.pinned || i < 12);
  home.splice(home.length ? 1 : 0, 0, ...pinned);
  const continuing = movies.filter((m) => progress(m) && !m.offlineDrive);
  for (const film of continuing) {
    const at = home.indexOf(film);
    if (at >= 0) home.splice(at, 1);
  }
  home.splice(home.length ? 1 : 0, 0, ...continuing);
  if (!home.length && movies.length) home.push(...movies.slice(0, 8));
  if (!home.length && media.length) home.push(...media);
  const active = tab === "Games" ? games : tab === "Media" ? media : home;
  const game =
    (!gallery && active.find((g) => g.id === selected)) ||
    (tab !== "Games" ? movies.find((g) => g.id === selected) : undefined) ||
    (tab === "Home" ? games.find((g) => g.id === selected) : undefined) ||
    (gallery && movies[0]) ||
    active[0];
  const appId = game && steamId(game);
  const variants = appId ? routes.get(appId) || [] : [];
  const movie = useProbe(game?.kind === "local_movie" ? game : undefined, mock);
  const searchStatus =
    movie && finder.variables?.id === movie.id
      ? finder.error
        ? message(finder.error)
        : finder.data || ""
      : "";
  const movieSettings = () => open("Movie settings");
  const stream = game?.kind === "streaming_web" ? game : undefined;
  const waking = game && launches.includes(scope(game.id));
  const heroSession = game
    ? activeSessions.find((s) => s.id === game.id)
    : undefined;
  const heroSessionMins =
    heroSession?.phase === "running" && heroSession.startedAtUnix
      ? Math.floor(Math.max(0, sessionNow - heroSession.startedAtUnix) / 60)
      : 0;
  const setup = stream && needsSetup(stream);
  const heroSteamBusy = game ? steamBusyState(game) : undefined;
  const heroOfflineNet = !!game && !devices.online && requiresNetwork(game);
  const heroTvRunning = game?.id === "web:youtube" && youtubeTvOpen;
  const heroCompat = game ? compatSummaries[game.id] : undefined;
  const technical = movie
    ? chosen(movie)
      ? "CC · " +
        movie.movieMeta.languages[
          movie.movieMeta.subtitlePaths.indexOf(chosen(movie))
        ]
      : "Subtitles"
    : stream
      ? streamLabel(stream)
      : game?.kind === "emulator_rom"
        ? PLATFORM_LABEL[game.emulatorMeta.platform] +
          " · " +
          emulatorDisplayName(
            game.emulatorMeta.emulatorId,
            emuPresets.data?.presets || [],
            p.customEmulators,
          )
        : game?.crossoverMeta
          ? [
              game.settings?.CX_GRAPHICS_BACKEND || "auto",
              sync(game.settings || {}),
              game.crossoverMeta.bottleName,
            ].join(" · ")
          : game && label(game);
  const romMetaLine =
    game?.kind === "emulator_rom"
      ? [
          game.subtitle,
          formatBytes(game.emulatorMeta.fileSizeBytes),
          game.played ? timePlayed(game.played) : "",
        ]
          .filter(Boolean)
          .join(" · ")
      : "";
  function pin() {
    if (!game) return;
    set({ pins: { ...p.pins, [scope(game.id)]: !game.pinned } });
    if (stream && tab === "Home" && game.pinned) {
      select("");
      highlight("");
      open(null);
    }
  }
  function showMedia(id: string) {
    switchTab("Media");
    select(id);
    open(null);
    requestAnimationFrame(() => {
      const strip = rail.current,
        card = strip?.querySelector<HTMLElement>(".chosen");
      if (strip && card)
        strip.scrollLeft = Math.max(
          0,
          card.offsetLeft - strip.clientWidth * 0.45,
        );
    });
  }
  async function checkApps() {
    const result = await streams.installed.refetch();
    tell(
      result.error
        ? message(result.error)
        : stream &&
            result.data?.[
              new URL(stream.streamingMeta.url).hostname.replace(/^www\./, "")
            ]
          ? "Web app found"
          : "No web app found yet.",
    );
  }
  function tell(s: string, ms = 3500) {
    clearTimeout(toast.current);
    notify(s);
    toast.current = window.setTimeout(() => notify(""), ms);
  }
  function focus(g: HubItem) {
    clearTimeout(timer.current);
    if (game?.id !== g.id) {
      tick();
      select(g.id);
    }
  }
  function openDetailStage(g: HubItem) {
    detailReturnScroll.current = window.scrollY;
    focus(g);
    setDetailItemId(g.id);
  }
  function closeDetailStage() {
    setDetailItemId("");
    const backY = detailReturnScroll.current;
    requestAnimationFrame(() => {
      window.scrollTo({ top: backY, behavior: "instant" });
    });
  }
  useEffect(() => {
    if (!detailItemId) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !panel) {
        e.preventDefault();
        closeDetailStage();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [detailItemId, panel]);

  function switchTab(next: Tab) {
    if (document.activeElement instanceof HTMLElement)
      document.activeElement.blur();
    clearTimeout(timer.current);
    setFilmsOnly(false);
    setDetailItemId("");
    setMovieFolderPath([]);
    setActiveMovieGroupId("");
    setCreatingMovieGroup(false);
    setCreatingGameGroup(false);
    setRenamingGroupId("");
    setCustomizeTarget(null);
    highlight("");
    view(next);
    select("");
    window.scrollTo(0, 0);
    scrollY.jump(0);
    rail.current?.scrollTo(0, 0);
  }
  async function openSteam(bottleName?: string) {
    if (mock) {
      tell("Preview · Opening Steam");
      return;
    }
    try {
      await invoke("open_steam_client", {
        bottleName: bottleName || null,
        custom: p.custom,
      });
      tell(
        bottleName
          ? `Bringing Steam (${bottleName}) to front…`
          : "Opening Steam…",
      );
    } catch (e) {
      tell(message(e), 5000);
    }
  }
  async function maybeAutoPauseSpotify() {
    if (!p.autoPauseSpotify) return;
    if (mock) {
      const sp = client.getQueryData<{ isPlaying?: boolean }>([
        "spotify",
        true,
      ]);
      if (sp?.isPlaying) {
        client.setQueryData(["spotify", true], { ...sp, isPlaying: false });
        tell("Paused Spotify for playback", 2200);
      }
      return;
    }
    if (!isTauri()) return;
    try {
      const state = await invoke<{ isRunning?: boolean; isPlaying?: boolean }>(
        "get_spotify_state",
      );
      if (state?.isRunning && state?.isPlaying) {
        await invoke("spotify_control", { action: "play_pause" });
      }
    } catch {
      // Never block video playback if Spotify isn't running or permission isn't granted.
    }
  }
  async function play(g: HubItem, confirmed = false) {
    if (g.appMissing) {
      focus(g);
      open("detail");
      return;
    }
    if (g.offlineDrive) {
      tell(connectTip(g)!);
      return;
    }
    if (g.movieMeta?.downloading) {
      tell("This movie is still downloading.");
      return;
    }
    const busyState = steamBusyState(g);
    if (busyState) {
      tell(steamStateLabel(busyState));
      return;
    }
    if (!devices.online && requiresNetwork(g)) {
      tell("You're offline — connect to the internet to launch " + g.title + ".");
      return;
    }
    if (checking.current || (warning && !confirmed) || (activeGamePrompt && !confirmed))
      return;
    const isGameLaunch =
      g.kind === "crossover_steam" ||
      g.kind === "emulator_rom" ||
      g.kind === "macos_native";
    if (!mock && !confirmed && isGameLaunch && isTauri()) {
      const activeRun = await invoke<ActiveGame | null>("active_game").catch(
        () => null,
      );
      if (activeRun && activeRun.id !== g.id) {
        open(null);
        setActiveGamePrompt({ running: activeRun, next: g });
        return;
      }
    }
    if (g.crossoverMeta && !confirmed) {
      checking.current = true;
      const [highMem, lowPower] = mock
        ? [p.demoPressure, false]
        : await Promise.all([
            invoke<boolean>("high_pressure").catch(() => false),
            invoke<boolean>("low_power_mode").catch(() => false),
          ]);
      checking.current = false;
      if (highMem || lowPower) {
        open(null);
        warn({ item: g, highMem, lowPower });
        return;
      }
    }
    if (g.id === "web:spotify") {
      open("Spotify");
      return;
    }
    open(null);
    const id = scope(g.id);
    if (pending.current.has(id)) return;
    tick(true);
    if (g.kind === "streaming_web" && needsSetup(g)) {
      showMedia(g.id);
      requestAnimationFrame(() =>
        document
          .querySelector<HTMLButtonElement>(".setup .primary")
          ?.focus({ preventScroll: true }),
      );
      return;
    }

    const delay = mock ? 1500 : g.crossoverMeta ? 19000 : 3000;
    pending.current.add(id);
    launch((old) => [...old, id]);
    const done = () => {
      pending.current.delete(id);
      launch((old) => old.filter((x) => x !== id));
    };
    tell(
      mock
        ? "Preview · " + g.title
        : g.crossoverMeta
          ? "Waking CrossOver bottle & Steam…"
          : "Opening " + g.title + "…",
      delay,
    );
    try {
      if (
        g.kind === "local_movie" ||
        (g.kind === "streaming_web" &&
          g.streamingMeta.launchMode === "embedded_webview")
      ) {
        await maybeAutoPauseSpotify();
      }
      if (!mock && g.kind === "local_movie") {
        const picked = chosen(g);
        const isEmbedded = picked.startsWith("sid:");
        await invoke("play_movie", {
          id: g.id,
          custom: p.iina,
          config: p.watchConfig,
          subtitle: isEmbedded || !picked ? null : picked,
          embeddedSid: isEmbedded ? Number(picked.slice(4)) : null,
        });
      }
      else if (!mock && g.kind === "streaming_web") await launchStream(g);
      else if (!mock)
        await invoke("launch", {
          id: g.id,
          custom: p.custom,
          env: p.overrides[id] || {},
          resolution: g.crossoverMeta ? p.resolutions[id] || null : null,
          dedicatedSpace: p.dedicatedGameSpace,
          romOverride: g.kind === "emulator_rom" ? p.romOverrides[id] : undefined,
          emulatorOverrides:
            g.kind === "emulator_rom" ? p.emulatorOverrides : undefined,
          customEmulators:
            g.kind === "emulator_rom" ? p.customEmulators : undefined,
        });
      set((state) => ({
        recent: { ...state.recent, [id]: Math.floor(Date.now() / 1000) },
      }));
      if (g.movieMeta) {
        clearTimeout(timer.current);
        if (tab === "Games") switchTab("Media");
        select(g.id);
      } else if (g.streamingMeta && !(tab === "Home" && g.pinned))
        showMedia(g.id);
      else if (tab === "Media") {
        switchTab("Games");
        select(g.id);
      } else select(g.id);
      setTimeout(done, delay);
    } catch (e) {
      done();
      if (message(e) === "SETUP_REQUIRED") {
        showMedia(g.id);
        void streams.installed.refetch();
      } else tell(message(e), 6000);
    }
  }
  async function addQuickMacGame() {
    if (mock || !isTauri()) {
      open("Settings");
      return;
    }
    try {
      const path = await invoke<string | null>("pick_app");
      if (path) {
        set({ paths: [...new Set([...p.paths, path])] });
        void lib.refetch();
      }
    } catch (e) {
      tell(message(e), 5000);
    }
  }
  async function addQuickMovieFolder() {
    if (mock || !isTauri()) {
      open("Settings");
      return;
    }
    try {
      const picked = await invoke<string[]>("pick_movie_folders");
      if (picked.length) {
        set({ folders: [...new Set([...p.folders, ...picked])] });
        void cinema.scan.refetch();
      }
    } catch (e) {
      tell(message(e), 5000);
    }
  }
  function move(key: string) {
    if (onboardingOpen) return;
    if (activeGamePrompt && key === "Escape" && !panel) {
      setActiveGamePrompt(null);
      return;
    }
    if (steamAttention && key === "Escape" && !panel) {
      setSteamAttention(null);
      return;
    }
    if (emulatorCrash && key === "Escape" && !panel) {
      setEmulatorCrash(null);
      return;
    }
    if (mode.restoreApps.length && key === "Escape" && !panel && !warning) {
      mode.dismissRestore();
      return;
    }
    if (warning) {
      if (key === "Escape") warn(null);
      else if (key === "Enter")
        (
          document.querySelector<HTMLButtonElement>(".pressure button:focus") ||
          document.querySelector<HTMLButtonElement>(
            ".pressure button:last-child",
          )
        )?.click();
      else
        document
          .querySelector<HTMLButtonElement>(
            key === "ArrowLeft" || key === "ArrowUp"
              ? ".pressure button:first-of-type"
              : ".pressure button:last-child",
          )
          ?.focus();
      return;
    }
    if (panel) {
      if (key === "Escape") {
        open(null);
        return;
      }
      const controls = Array.from(
        document.querySelectorAll<HTMLElement>(
          "dialog button:enabled,dialog select,dialog input,dialog summary,dialog textarea",
        ),
      ).filter((c) => c.offsetWidth);
      const el = document.activeElement as HTMLElement;
      if (panel === "Quick Launch" && el.tagName === "INPUT") {
        el.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
        return;
      }
      if (key === "Enter") {
        el.click();
        return;
      }
      if (
        el instanceof HTMLInputElement &&
        el.type === "range" &&
        ["ArrowLeft", "ArrowRight"].includes(key)
      ) {
        el.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
        return;
      }
      if (
        el instanceof HTMLSelectElement &&
        ["ArrowLeft", "ArrowRight"].includes(key)
      ) {
        el.selectedIndex = Math.max(
          0,
          Math.min(
            el.options.length - 1,
            el.selectedIndex + (key === "ArrowRight" ? 1 : -1),
          ),
        );
        el.dispatchEvent(new Event("change", { bubbles: true }));
        return;
      }
      controls[
        (controls.indexOf(el) +
          (key === "ArrowDown" || key === "ArrowRight" ? 1 : -1) +
          controls.length) %
          controls.length
      ]?.focus();
      return;
    }
    if (document.activeElement?.closest("header")) {
      const headerButtons = Array.from(
        document.querySelectorAll<HTMLButtonElement>(
          "header nav button:enabled, header .status button:enabled",
        ),
      );
      const curIdx = headerButtons.indexOf(
        document.activeElement as HTMLButtonElement,
      );
      if (key === "ArrowLeft" || key === "ArrowRight") {
        headerButtons[
          (curIdx + (key === "ArrowRight" ? 1 : -1) + headerButtons.length) %
            headerButtons.length
        ]?.focus();
        return;
      }
      if (key === "Enter") {
        headerButtons[curIdx]?.click();
        return;
      }
      if (key === "ArrowDown" || key === "Escape") {
        (
          document.querySelector<HTMLButtonElement>(".card.chosen") ||
          document.querySelector<HTMLButtonElement>(".card")
        )?.focus();
        return;
      }
    }
    if (key === "Escape") {
      switchTab("Home");
      return;
    }
    if (!game) return;
    if (key === "Enter") {
      if (setup && document.activeElement?.matches(".setup .primary"))
        (document.activeElement as HTMLButtonElement).click();
      else void play(game);
      return;
    }
    const nodes = Array.from(
      document.querySelectorAll<HTMLButtonElement>(".card"),
    );
    // Mouse hover can move the selection without changing DOM focus.
    const current = nodes.findIndex((node) => node.querySelector(".focusRing"));
    const start =
      current < 0
        ? Math.max(
            0,
            nodes.findIndex((n) => n.dataset.id === game.id),
          )
        : current;
    // Move vertically between visible rails and grid rows, preserving the column.
    const rows = Array.from(
      new Set(nodes.map((n) => n.getBoundingClientRect().top)),
    );
    const origin = nodes[start]?.getBoundingClientRect();
    if (!origin) return;
    const row = rows.indexOf(origin.top) + (key === "ArrowDown" ? 1 : -1);
    let next = start + (key === "ArrowRight" ? 1 : -1);
    if (key === "ArrowUp" || key === "ArrowDown") {
      const target = rows[row];
      if (target === undefined) {
        if (row < 0) {
          window.scrollTo(0, 0);
          document
            .querySelector<HTMLButtonElement>(
              'header nav button[aria-current="page"], header nav button',
            )
            ?.focus();
        }
        return;
      }
      let distance = Infinity;
      nodes.forEach((node, i) => {
        const rect = node.getBoundingClientRect();
        const d = Math.abs(rect.left - origin.left);
        if (rect.top === target && d < distance) {
          next = i;
          distance = d;
        }
      });
    }
    const n = nodes[Math.max(0, Math.min(nodes.length - 1, next))];
    if (!n) return;
    clearTimeout(timer.current);
    if (n === document.activeElement) {
      highlight((n.closest(".posterWrap") ? "poster" : "rail") + n.dataset.id);
      select(n.dataset.id!);
    }
    n.focus({ preventScroll: true });
    n.scrollIntoView({
      block: "nearest",
      inline: "nearest",
      behavior: reduce ? "instant" : "smooth",
    });
    if (next < 0) window.scrollTo(0, 0);
  }
  const dispatch = useRef(move);
  dispatch.current = move;
  useEffect(() => {
    const root = document.documentElement;
    function pointer() {
      if (!root.hasAttribute("data-pointer"))
        root.setAttribute("data-pointer", "");
    }
    function navigate() {
      root.removeAttribute("data-pointer");
      clearTimeout(timer.current);
      hoverTarget.current = null;
    }
    pointer();
    const pointerEvents = ["pointermove", "pointerdown", "wheel"] as const;
    for (const event of pointerEvents)
      window.addEventListener(event, pointer, { capture: true, passive: true });
    function key(e: KeyboardEvent) {
      if (e.key.startsWith("Arrow") || e.key === "Tab") navigate();
      if ((e.metaKey || e.ctrlKey) && e.key === ".") {
        e.preventDefault();
        open((old) => (old === "Control Center" ? null : "Control Center"));
        return;
      }
      if (
        !isTauri() &&
        (e.metaKey || e.ctrlKey) &&
        e.key.toLowerCase() === "m"
      ) {
        e.preventDefault();
        open((old) => (old === "Spotify" ? null : "Spotify"));
        return;
      }
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        open((old) => (old === "Quick Launch" ? null : "Quick Launch"));
        return;
      }
      if (
        document.querySelector("dialog") ||
        onboardingOpen ||
        e.defaultPrevented ||
        e.metaKey ||
        e.ctrlKey
      )
        return;
      if (
        e.key === "Enter" &&
        document.activeElement instanceof HTMLButtonElement &&
        !document.activeElement.matches(".card")
      )
        return;
      if (
        [
          "Enter",
          "Escape",
          "ArrowDown",
          "ArrowUp",
          "ArrowLeft",
          "ArrowRight",
        ].includes(e.key)
      ) {
        e.preventDefault();
        dispatch.current(e.key);
      }
    }
    window.addEventListener("keydown", key);
    let last = "";
    let poll: number | undefined;
    const pollStep = () => {
      if (document.hidden || !document.hasFocus()) return;
      const g = Array.from(navigator.getGamepads?.() || []).find(Boolean);
      connect(!!g);
      const k = !g
        ? ""
        : g.buttons[0]?.pressed
          ? "Enter"
          : g.buttons[1]?.pressed
            ? "Escape"
            : g.buttons[4]?.pressed
              ? "prev"
              : g.buttons[5]?.pressed
                ? "next"
                : g.buttons[8]?.pressed
                  ? "control_center"
                  : g.buttons[9]?.pressed
                  ? "settings"
                  : g.buttons[3]?.pressed
                    ? "search"
                    : g.buttons[2]?.pressed
                      ? "detail"
                      : g.buttons[12]?.pressed || g.axes[1] < -0.6
                        ? "ArrowUp"
                        : g.buttons[13]?.pressed || g.axes[1] > 0.6
                          ? "ArrowDown"
                          : g.buttons[14]?.pressed || g.axes[0] < -0.6
                            ? "ArrowLeft"
                            : g.buttons[15]?.pressed || g.axes[0] > 0.6
                              ? "ArrowRight"
                              : "";
      if (k && ambient.gamepad.current()) {
        last = k;
        return;
      }
      if (k && k !== last) {
        navigate();
        if (k === "prev" || k === "next") {
          const dlg = document.querySelector("dialog");
          if (dlg) {
            const dTabs = Array.from(
              dlg.querySelectorAll<HTMLButtonElement>(
                '[role="tab"][data-detail-tab]',
              ),
            );
            if (dTabs.length > 1) {
              const idx = dTabs.findIndex(
                (t) => t.getAttribute("aria-selected") === "true",
              );
              dTabs[
                (idx + (k === "prev" ? dTabs.length - 1 : 1)) % dTabs.length
              ]?.click();
            }
          } else {
            const tabs = Array.from(
              document.querySelectorAll<HTMLButtonElement>("nav button"),
            );
            tabs[
              (tabs.findIndex((t) => t.ariaCurrent === "page") +
                (k === "prev" ? 2 : 1)) %
                3
            ]?.click();
          }
        } else if (k === "control_center") {
          open((old) => (old === "Control Center" ? null : "Control Center"));
        } else if (k === "detail") {
          (
            document.querySelector<HTMLButtonElement>(
              ".posterWrap:focus-within .options",
            ) || document.querySelector<HTMLButtonElement>(".tech, .options")
          )?.click();
        } else if (k === "settings" || k === "search")
          open(k === "settings" ? "Settings" : "Quick Launch");
        else dispatch.current(k);
      }
      last = k;
    };
    const syncPoll = () => {
      if (document.hidden || !document.hasFocus()) {
        if (poll !== undefined) {
          clearInterval(poll);
          poll = undefined;
        }
      } else if (poll === undefined) {
        poll = window.setInterval(pollStep, 80);
      }
    };
    syncPoll();
    window.addEventListener("focus", syncPoll);
    window.addEventListener("blur", syncPoll);
    document.addEventListener("visibilitychange", syncPoll);
    return () => {
      if (poll !== undefined) clearInterval(poll);
      window.removeEventListener("focus", syncPoll);
      window.removeEventListener("blur", syncPoll);
      document.removeEventListener("visibilitychange", syncPoll);
      for (const event of pointerEvents)
        window.removeEventListener(event, pointer, true);
      root.removeAttribute("data-pointer");
      window.removeEventListener("keydown", key);
    };
  }, []);
  useEffect(() => {
    const strips = Array.from(document.querySelectorAll<HTMLElement>(".rail"));
    function wheel(e: WheelEvent) {
      const strip = e.currentTarget as HTMLElement;
      if (
        !strip ||
        e.deltaX ||
        e.ctrlKey ||
        !e.deltaY ||
        (!e.deltaMode && Math.abs(e.deltaY) < 48)
      )
        return;
      if (
        e.deltaY < 0
          ? strip.scrollLeft < 1
          : strip.scrollLeft + strip.clientWidth >= strip.scrollWidth - 1
      )
        return;
      e.preventDefault();
      strip.scrollBy({
        left: Math.sign(e.deltaY) * strip.clientWidth * 0.24,
        behavior: reduce ? "instant" : "smooth",
      });
    }
    strips.forEach((strip) =>
      strip.addEventListener("wheel", wheel, { passive: false }),
    );
    const clear = () => {
      clearTimeout(timer.current);
      hoverTarget.current = null;
    };
    window.addEventListener("blur", clear);
    return () => {
      strips.forEach((strip) => strip.removeEventListener("wheel", wheel));
      window.removeEventListener("blur", clear);
      clear();
    };
  }, [tab, !!game, gallery, !!movies.length, reduce]);
  function card(g: HubItem, poster = false) {
    const slot = (poster ? "poster" : "rail") + g.id;
    const selectedSlot =
      ring ||
      (tab === "Games" || gallery || !active.some((x) => x.id === game?.id)
        ? "poster"
        : "rail") + game?.id;
    const resume = progress(g);
    const epCode = g.movieMeta
      ? formatEpisodeCode(g.movieMeta.season, g.movieMeta.episode)
      : undefined;
    const busy = steamBusyState(g);
    const offlineNet = !devices.online && requiresNetwork(g);
    const movieDownloading = !!g.movieMeta?.downloading;
    const tvRunning = g.id === "web:youtube" && youtubeTvOpen;
    const tileSession = activeSessions.find((s) => s.id === g.id);
    const tilePlaying = tileSession?.phase === "running";
    const tileCompat = compatSummaries[g.id];
    const showCompatCorner =
      tileCompat &&
      (tileCompat.tier === "blocked" ||
        (tab === "Games" && compatFilter !== "all"));
    const dimmed =
      !!g.offlineDrive || !!g.appMissing || offlineNet || movieDownloading;
    const badgeText = g.offlineDrive
      ? `Drive Offline · ${g.offlineDrive}`
      : g.appMissing
        ? t("hero.appNotFound")
        : movieDownloading
          ? "Downloading…"
          : busy
            ? steamStateLabel(busy)
            : offlineNet
              ? t("badge.offline")
              : "";
    const tile = (
      <motion.button
        whileTap={reduce ? undefined : { scale: 0.97 }}
        transition={glide}
        onContextMenu={(e) => {
          e.preventDefault();
          highlight(slot);
          focus(g);
          setCustomizeTarget(null);
          open("Customize Artwork…");
        }}
        data-id={g.id}
        title={connectTip(g)}
        key={g.id}
        className={
          "card " +
          ((!poster || g.movieMeta) && g.id === game?.id ? "chosen" : "")
        }
        aria-label={g.title}
        onFocus={() => {
          highlight(slot);
          focus(g);
        }}
        onDoubleClick={() => {
          void play(g);
        }}
        onClick={(e) => {
          highlight(slot);
          focus(g);
          if (g.kind !== "streaming_web") {
            if (e.detail > 0) {
              openDetailStage(g);
              return;
            }
            void play(g);
            return;
          }
          // Streaming cards select into the Hero stage on click, launch on Enter.
          if (e.detail > 0) {
            if (window.scrollY > 40) {
              window.scrollTo({
                top: 0,
                behavior: reduce ? "instant" : "smooth",
              });
            }
            return;
          }
          void play(g);
        }}
      >
        <span className={dimmed ? "frame disconnected" : "frame"}>
          <Art game={g} kind={poster ? "poster" : "tile"} />
          {epCode && (
            <span className="epBadge" aria-label={epCode}>
              {epCode}
            </span>
          )}
          {resume && !movieDownloading && (
            <span
              className="watchProgress"
              style={{ width: resume.ratio * 100 + "%" }}
            />
          )}
          {busy &&
            (busy.status === "downloading" ||
              busy.status === "staging" ||
              busy.status === "paused") && (
              <span
                className={
                  "steamProgress" +
                  (busy.status === "paused" ? " paused" : "")
                }
                style={{
                  width:
                    Math.max(
                      2,
                      Math.min(100, Math.round((busy.progress || 0) * 100)),
                    ) + "%",
                }}
              />
            )}
          <AnimatePresence initial={false}>
            {badgeText && (
              <motion.span
                key={badgeText}
                className="offlineBadge glass"
                initial={reduce ? false : { opacity: 0, y: 4, scale: 0.94 }}
                animate={{ opacity: 1, y: 0, scale: 1 }}
                exit={{ opacity: 0, y: 4, scale: 0.94 }}
                transition={{ duration: 0.18, ease: EASE }}
              >
                {badgeText}
              </motion.span>
            )}
            {!badgeText && (tvRunning || tilePlaying) && (
              <motion.span
                key={tilePlaying ? "game-playing" : "tv-running"}
                className="offlineBadge runningBadge glass"
                initial={reduce ? false : { opacity: 0, y: 4, scale: 0.94 }}
                animate={{ opacity: 1, y: 0, scale: 1 }}
                exit={{ opacity: 0, y: 4, scale: 0.94 }}
                transition={{ duration: 0.18, ease: EASE }}
              >
                <span
                  className={"runningDot" + (tilePlaying ? " pulse" : "")}
                  aria-hidden="true"
                />
                {tilePlaying ? t("badge.playing") : t("badge.running")}
              </motion.span>
            )}
            {!badgeText && !tvRunning && !tilePlaying && showCompatCorner && tileCompat && (
              <motion.span
                key="compat-pill"
                className="offlineBadge compatTilePill glass"
                initial={reduce ? false : { opacity: 0, y: 4, scale: 0.94 }}
                animate={{ opacity: 1, y: 0, scale: 1 }}
                exit={{ opacity: 0, y: 4, scale: 0.94 }}
                transition={{ duration: 0.18, ease: EASE }}
              >
                <span
                  className={"compatDot tier-" + tileCompat.tier}
                  aria-hidden="true"
                />
                {tileCompat.tier === "blocked"
                  ? "Anti-Cheat"
                  : tileCompat.tier === "verified"
                    ? "Verified"
                    : tileCompat.tier === "playable"
                      ? "Playable"
                      : "Needs Setup"}
              </motion.span>
            )}
          </AnimatePresence>
          {selectedSlot === slot && (
            <motion.span
              aria-hidden
              className="focusRing"
              layoutId={reduce ? undefined : "atrium-focus-ring"}
              transition={glide}
            />
          )}
        </span>
        <span className="caption">
          <span className="truncate">{g.title}</span>
          <AnimatePresence initial={false}>
            {g.pinned && (
              <motion.span
                key="pin"
                style={{ display: "inline-flex", flexShrink: 0 }}
                initial={reduce ? false : { opacity: 0, scale: 0.5 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.5 }}
                transition={{ duration: 0.18, ease: EASE }}
              >
                <Pin size={14} fill="currentColor" />
              </motion.span>
            )}
          </AnimatePresence>
        </span>
        {(g.played || g.movieMeta?.year || epCode || g.crossoverMeta?.bottleName) && (
          <span className="captionSub">
            {g.movieMeta
              ? epCode
                ? [epCode, g.movieMeta.episodeTitle || g.movieMeta.year]
                    .filter(Boolean)
                    .join(" · ")
                : [
                    g.movieMeta.year,
                    g.movieMeta.runtimeMinutes
                      ? `${Math.floor(g.movieMeta.runtimeMinutes / 60)}h ${g.movieMeta.runtimeMinutes % 60}m`
                      : "",
                  ]
                    .filter(Boolean)
                    .join(" · ")
              : g.crossoverMeta
                ? [g.crossoverMeta.bottleName, g.played ? timePlayed(g.played).replace(" played", "") : ""].filter(Boolean).join(" · ")
                : g.played
                  ? timePlayed(g.played).replace(" played", "")
                  : ""}
          </span>
        )}
      </motion.button>
    );
    const canQuickPlay =
      !g.offlineDrive && !g.appMissing && !movieDownloading && !offlineNet;
    const quickPlayBtn = canQuickPlay ? (
      <button
        type="button"
        className="cardQuickPlay"
        aria-label={`Play ${g.title}`}
        title={`Play ${g.title}`}
        onClick={(e) => {
          e.stopPropagation();
          void play(g);
        }}
      >
        <Play size={15} fill="currentColor" />
      </button>
    ) : null;
    return poster ? (
      <div className="posterWrap" key={g.id}>
        {tile}
        {quickPlayBtn}
        <button
          className="options"
          aria-label={"Settings for " + g.title}
          onClick={() => {
            focus(g);
            openDetail("overview");
          }}
        >
          <SlidersHorizontal size={16} />
        </button>
      </div>
    ) : (
      <div className="railCardWrap" key={g.id}>
        {tile}
        {quickPlayBtn}
      </div>
    );
  }
  useEffect(() => {
    if (panel) clearTimeout(timer.current);
  }, [panel]);
  const shared = {
    close: () => {
      setCustomizeTarget(null);
      open(null);
    },
    mock,
    refresh: () => void lib.refetch(),
  };
  return (
    <>
      <div
        className="atriumAmbientGlow"
        aria-hidden="true"
        style={
          game?.artwork.accentColor
            ? ({ "--ambient-tint": game.artwork.accentColor } as React.CSSProperties)
            : undefined
        }
      />
      <div className="atriumGrain" aria-hidden="true" />
      <div
        className={ambient.idle ? "shell resting" : "shell"}
        inert={ambient.idle || onboardingOpen}
      >
        <header data-tauri-drag-region>
          <div className="brand">
            <svg viewBox="0 0 512 512" width="34" fill="currentColor">
              <path d="M92 383 230 119h52L148 383zm103 0 110-212 115 212h-58l-57-109-56 109z" />
            </svg>
            Atrium
          </div>
          <nav className="navIsland">
            {pad && (
              <span className="padHintPill" aria-hidden="true">
                L1
              </span>
            )}
            {(
              [
                ["Home", t("nav.home")],
                ["Games", t("nav.games")],
                ["Media", t("nav.media")],
              ] as const
            ).map(([tabId, tabLabel]) => (
              <button
                key={tabId}
                aria-current={tabId === tab ? "page" : undefined}
                onClick={() => switchTab(tabId)}
              >
                {tabId === tab && (
                  <motion.span
                    className="navPill"
                    layoutId={reduce ? undefined : "atrium-nav-pill"}
                    transition={SPRING_PILL}
                    aria-hidden="true"
                  />
                )}
                {tabLabel}
              </button>
            ))}
            {pad && (
              <span className="padHintPill" aria-hidden="true">
                R1
              </span>
            )}
          </nav>
          <div className="status">
            <AnimatePresence initial={false}>
              {shareStatus?.active && (
                <motion.button
                  key="live-share"
                  className="liveSharePill"
                  initial={reduce ? false : { opacity: 0, scale: 0.92 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={{ opacity: 0, scale: 0.92 }}
                  transition={{ duration: 0.18, ease: EASE }}
                  onClick={() => {
                    const m = cinema.items.find((x) => x.id === shareStatus.movieId);
                    setShareTargetMovie(m);
                    open("Watch Together");
                  }}
                >
                  <span className="liveShareDot" />
                  <span>{shareStatus.peers.length}</span>
                  <Radio size={13} />
                </motion.button>
              )}
              {!devices.online && (
                <motion.span
                  key="net-offline"
                  className="glass offlinePill"
                  initial={reduce ? false : { opacity: 0, scale: 0.92 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={{ opacity: 0, scale: 0.92 }}
                  transition={{ duration: 0.18, ease: EASE }}
                >
                  <WifiOff size={13} />
                  Offline
                </motion.span>
              )}
            </AnimatePresence>
            <StatusControls
              mode={mode}
              pads={devices.pads}
              connected={pad}
              open={() => open("Control Center")}
            />
            <MusicPill mock={mock} open={() => open("Spotify")} />
            <Clock />
            <button
              className="glass"
              aria-label="Quick Launch"
              onClick={() => open("Quick Launch")}
            >
              <Search size={16} />⌘ K
            </button>
            <button aria-label="Settings" onClick={() => open("Settings")}>
              <Gear />
            </button>
          </div>
        </header>
        <main>
          <AnimatePresence mode="wait" initial={false}>
            {!game || (lib.isPending && tab === "Home") ? (
              <motion.section
                key="empty"
                className="page"
                initial={reduce ? false : { opacity: 0, y: 10 }}
                animate={{ opacity: 1, y: 0 }}
                exit={reduce ? undefined : { opacity: 0, y: -6 }}
                transition={{ duration: 0.2, ease: EASE }}
              >
                <h1>
                  {lib.isPending
                    ? "Finding games…"
                    : lib.error
                      ? "Library unavailable"
                      : "Your library is empty"}
                </h1>
                <p>
                  {lib.error
                    ? message(lib.error)
                    : "Atrium looks for Steam games in CrossOver bottles and native games in Applications."}
                </p>
                {!lib.isPending && (
                  <div className="flex gap-4 mt-6">
                    <button className="primary" onClick={() => open("Settings")}>
                      <Plus />
                      Manage library
                    </button>
                    <button className="glass" onClick={() => set({ mock: true })}>
                      Preview sample library
                    </button>
                  </div>
                )}
              </motion.section>
            ) : (
              <motion.div
                key={tab}
                initial={reduce ? false : { opacity: 0, y: 10 }}
                animate={{ opacity: 1, y: 0 }}
                exit={reduce ? undefined : { opacity: 0, y: -6 }}
                transition={{ duration: 0.22, ease: EASE }}
              >
              {tab !== "Games" && (
                <>
                  <motion.section
                    style={reduce ? {} : { y, opacity, filter }}
                    className={
                      "stage" +
                      (waking ? " waking" : "") +
                      (setup ? " setup" : "") +
                      (movie ? " cinemaStage" : "")
                    }
                  >
                    <AnimatePresence mode="sync" initial={false}>
                      <motion.div
                        className="scene"
                        key={game.id}
                        initial={reduce ? false : { opacity: 0, scale: 1.045 }}
                        animate={{ opacity: 1, scale: 1 }}
                        exit={{ opacity: 0 }}
                        transition={{ duration: reduce ? 0 : 0.38, ease }}
                      >
                        <Art game={game} kind="hero" />
                      </motion.div>
                    </AnimatePresence>
                    <div className="front">
                      <motion.div
                        key={game.id}
                        initial={reduce ? false : "hidden"}
                        animate="visible"
                        variants={{
                          visible: { transition: { staggerChildren: 0.04 } },
                        }}
                      >
                        <motion.h1 variants={rise} aria-label={game.title}>
                          <Art key={game.id} game={game} kind="logo" />
                        </motion.h1>
                        <motion.div variants={rise} className="heroMetaStrip">
                          {game.kind === "emulator_rom"
                            ? romMetaLine && (
                                <span className="metaText">{romMetaLine}</span>
                              )
                            : !!game.played && (
                                <span className="metaText">
                                  {timePlayed(game.played)}
                                </span>
                              )}
                          {technical && (
                            <button
                              className="metaChip"
                              aria-label={
                                stream
                                  ? "Launch settings for " + game.title
                                  : undefined
                              }
                              onClick={() =>
                                openDetail(
                                  game.crossoverMeta ? "engine" : "overview",
                                )
                              }
                            >
                              {movie && <Subtitles size={13} />}
                              <span className="truncate">{technical}</span>
                            </button>
                          )}
                          {heroCompat && heroCompat.tier !== "blocked" && (
                            <CompatHeroPill
                              report={heroCompat}
                              onClick={() => openDetail("compat")}
                            />
                          )}
                        </motion.div>
                        {movie && (
                          <motion.div variants={rise}>
                            <MovieInfo movie={movie} />
                          </motion.div>
                        )}
                        {setup && (
                          <motion.div variants={rise}>
                            <SetupGuide game={stream} refresh={checkApps} />
                          </motion.div>
                        )}
                      </motion.div>
                      <div className="actions">
                        {heroSession?.phase === "running" ? (
                          <div className="playingGroup">
                            <button
                              className="playingBtn"
                              onClick={() => {
                                if (mock || !isTauri()) {
                                  tell(`Preview · Focusing ${game.title}`);
                                  return;
                                }
                                void invoke("focus_active_game", {
                                  id: game.id,
                                }).catch((e) => tell(message(e)));
                              }}
                            >
                              <span
                                className="runningDot pulse"
                                aria-hidden="true"
                              />
                              {t("hero.playing")}
                              {heroSessionMins >= 1
                                ? ` · ${heroSessionMins}m`
                                : ""}
                            </button>
                            <button
                              className="forceQuitBtn"
                              onClick={() => setForceQuitTarget(heroSession)}
                            >
                              {t("hero.forceQuit")}
                            </button>
                          </div>
                        ) : heroSession?.phase === "installing" ? (
                          <>
                            <span
                              className="glass steamStatusPill"
                              role="status"
                            >
                              <span className="pulseDot" />
                              {t("hero.installing")}
                            </span>
                            <button
                              className="glass"
                              onClick={() =>
                                void invoke("focus_active_game", {
                                  id: game.id,
                                }).catch((e) => tell(message(e)))
                              }
                            >
                              {t("hero.bringToFront")}
                            </button>
                          </>
                        ) : heroSteamBusy ? (
                          <>
                            <span className="glass steamStatusPill" role="status">
                              <Download size={15} />
                              {steamStateLabel(heroSteamBusy)}
                            </span>
                            <button
                              className="glass"
                              onClick={() =>
                                void openSteam(game.crossoverMeta?.bottleName)
                              }
                            >
                              <ArrowUpRight size={17} />
                              {t("hero.openSteam")}
                            </button>
                          </>
                        ) : game.movieMeta?.downloading ? (
                          <span className="glass steamStatusPill" role="status">
                            <Download size={15} />
                            Downloading…
                          </span>
                        ) : game.appMissing ? (
                          <>
                            <span className="glass steamStatusPill" role="status">
                              App Not Found
                            </span>
                            <button
                              className="glass"
                              onClick={() => openDetail("overview")}
                            >
                              Relocate…
                            </button>
                          </>
                        ) : heroCompat?.tier === "blocked" ? (
                          <>
                            <span
                              className="glass steamStatusPill"
                              role="status"
                            >
                              <span
                                className="compatDot tier-blocked"
                                aria-hidden="true"
                              />
                              Anti-Cheat Blocked
                            </span>
                            <button
                              className="glass blockedLaunchBtn"
                              onClick={() => void play(game, true)}
                            >
                              Launch Anyway
                            </button>
                          </>
                        ) : (
                          <button
                            className={waking ? "primary launching" : "primary"}
                            disabled={!!game.offlineDrive || heroOfflineNet}
                            title={
                              heroOfflineNet
                                ? "Connect to the internet to launch"
                                : connectTip(game)
                            }
                            aria-busy={!!waking}
                            onClick={() => {
                              if (!setup) return void play(game);
                              if (mock) return tell("Preview · Open in Safari");
                              void launchStream(stream, true).catch((e) =>
                                tell(message(e)),
                              );
                            }}
                          >
                            {waking ? (
                              <span className="pulseDot" />
                            ) : stream ? (
                              <ArrowUpRight size={19} />
                            ) : (
                              <Play fill="currentColor" size={18} />
                            )}
                            {waking
                              ? t("hero.opening")
                              : heroOfflineNet
                                ? t("badge.offline")
                                : heroTvRunning
                                  ? t("hero.focusTv")
                                  : game.id === "web:spotify"
                                    ? t("hero.openPlayer")
                                    : setup
                                      ? t("hero.openSafari")
                                      : stream
                                        ? t("hero.launch")
                                        : progress(game)
                                          ? t("hero.resume")
                                          : game.movieMeta && mock
                                            ? t("hero.preview")
                                            : t("hero.play")}
                          </button>
                        )}
                        <button
                          className="glass round"
                          aria-label={"Settings for " + game.title}
                          onClick={() =>
                            openDetail(game.crossoverMeta ? "engine" : "overview")
                          }
                        >
                          <SlidersHorizontal size={17} />
                        </button>
                        <AnimatePresence initial={false}>
                          {movie && (
                            <motion.button
                              key="watch-together"
                              initial={reduce ? false : { opacity: 0, scale: 0.92 }}
                              animate={{ opacity: 1, scale: 1 }}
                              exit={{ opacity: 0, scale: 0.92 }}
                              transition={{ duration: 0.2, ease: EASE }}
                              className="glass autoFind"
                              disabled={!!game.offlineDrive || !!movie.movieMeta.downloading}
                              onClick={() => {
                                setShareTargetMovie(movie);
                                open("Watch Together");
                              }}
                            >
                              <Radio size={15} />
                              {t("share.button")}
                            </motion.button>
                          )}
                          {movie && (
                            <motion.button
                              key="auto-sub"
                              initial={reduce ? false : { opacity: 0, scale: 0.92 }}
                              animate={{ opacity: 1, scale: 1 }}
                              exit={{ opacity: 0, scale: 0.92 }}
                              transition={{ duration: 0.2, ease: EASE }}
                              className="glass autoFind"
                              disabled={finder.isPending || !!game.offlineDrive}
                              onClick={() => {
                                open("detail");
                                finder.mutate(movie);
                              }}
                            >
                              <Search size={16} />
                              {t("hero.autoFindSubtitles")}
                            </motion.button>
                          )}
                        </AnimatePresence>
                        <motion.button
                          layout={reduce ? false : "position"}
                          transition={SPRING_PILL}
                          aria-label={game.pinned ? "Unpin" : "Pin"}
                          aria-pressed={!!game.pinned}
                          className="glass round"
                          onClick={pin}
                        >
                          <Pin
                            size={18}
                            fill={game.pinned ? "currentColor" : "none"}
                          />
                        </motion.button>
                      </div>
                    </div>
                    {heroSteamBusy &&
                      (heroSteamBusy.status === "downloading" ||
                        heroSteamBusy.status === "staging" ||
                        heroSteamBusy.status === "paused") && (
                        <div className="steamHeroProgressTrack" aria-hidden="true">
                          <div
                            className={
                              "steamHeroProgress" +
                              (heroSteamBusy.status === "paused"
                                ? " paused"
                                : "")
                            }
                            style={{
                              width:
                                Math.max(
                                  2,
                                  Math.min(
                                    100,
                                    Math.round(
                                      (heroSteamBusy.progress || 0) * 100,
                                    ),
                                  ),
                                ) + "%",
                            }}
                          />
                        </div>
                      )}
                  </motion.section>
                  <div className="row railTitle">
                    {tab === "Media" ? (
                      <div className="mediaSwitch">
                        <button
                          aria-pressed={!gallery}
                          onClick={() => switchTab("Media")}
                        >
                          Streaming
                          {!gallery && (
                            <motion.span
                              className="mediaUnderline"
                              layoutId={
                                reduce ? undefined : "atrium-media-underline"
                              }
                              transition={SPRING_PILL}
                              aria-hidden="true"
                            />
                          )}
                        </button>
                        <button
                          aria-pressed={gallery}
                          onClick={() => {
                            clearTimeout(timer.current);
                            highlight("");
                            setFilmsOnly(true);
                            select("");
                            window.scrollTo(0, 0);
                          }}
                        >
                          Local Movies
                          {gallery && (
                            <motion.span
                              className="mediaUnderline"
                              layoutId={
                                reduce ? undefined : "atrium-media-underline"
                              }
                              transition={SPRING_PILL}
                              aria-hidden="true"
                            />
                          )}
                        </button>
                      </div>
                    ) : (
                      <h2>{t("hero.recentlyPlayed")}</h2>
                    )}
                    <div className="flex gap-2">
                      {tab === "Media" && !gallery && (
                        <button
                          className="glass addService"
                          onClick={() => open("Add service")}
                        >
                          <Plus size={16} />
                          Add service
                        </button>
                      )}
                      {!gallery &&
                        (tab !== "Media" || media.length > 3) &&
                        [-1, 1].map((d) => (
                          <button
                            key={d}
                            aria-label={
                              d === 1 ? "Next items" : "Previous items"
                            }
                            className="glass round"
                            onClick={() =>
                              rail.current?.scrollBy({
                                left: d * innerWidth * 0.65,
                                behavior: reduce ? "instant" : "smooth",
                              })
                            }
                          >
                            {d === 1 ? <ChevronRight /> : <ChevronLeft />}
                          </button>
                        ))}
                    </div>
                  </div>
                  <AnimatePresence initial={false}>
                    {!gallery && (
                      <motion.div
                        key="media-rail"
                        style={{ overflow: "hidden" }}
                        initial={reduce ? false : { height: 0, opacity: 0 }}
                        animate={{ height: "auto", opacity: 1 }}
                        exit={{ height: 0, opacity: 0 }}
                        transition={{ duration: 0.26, ease: EASE }}
                      >
                        <motion.div
                          layoutScroll
                          className={
                            "rail" + (tab === "Media" ? " streamingRail" : "")
                          }
                          key={tab}
                          ref={rail}
                        >
                          {active.map((g) => card(g))}
                        </motion.div>
                      </motion.div>
                    )}
                  </AnimatePresence>
                </>
              )}
              {(tab === "Media" || (tab === "Home" && movies.length > 0)) && (
                <section
                  className={"collection cinema" + (gallery ? " gallery" : "")}
                >
                  <div className="row">
                    <div className="movieHeaderLeft">
                      <h2>
                        {tab === "Media"
                          ? gallery
                            ? t("hero.allMovies")
                            : t("hero.localMovies")
                          : t("hero.recentlyAdded")}{" "}
                        <small>
                          {tab === "Home"
                            ? Math.min(12, movies.length)
                            : movies.length}
                        </small>
                      </h2>
                      {tab === "Media" && (
                        <div
                          className="filterPills viewModeSwitch"
                          role="group"
                          aria-label="Movie view mode"
                        >
                          {(
                            [
                              ["folders", t("movies.viewFolders")],
                              ["all", t("movies.viewAll")],
                              ["groups", t("movies.viewGroups")],
                            ] as const
                          ).map(([modeKey, labelText]) => (
                            <button
                              key={modeKey}
                              aria-pressed={p.movieViewMode === modeKey}
                              onClick={() => {
                                set({ movieViewMode: modeKey });
                                if (modeKey !== "folders") setMovieFolderPath([]);
                                if (modeKey !== "groups") setActiveMovieGroupId("");
                              }}
                            >
                              {p.movieViewMode === modeKey && (
                                <motion.span
                                  className="filterPillBg"
                                  layoutId={
                                    reduce ? undefined : "atrium-movie-view"
                                  }
                                  transition={SPRING_PILL}
                                  aria-hidden="true"
                                />
                              )}
                              {labelText}
                            </button>
                          ))}
                        </div>
                      )}
                    </div>
                    <div className="flex gap-2">
                      {tab === "Media" && p.movieViewMode === "groups" && !activeMovieGroup && (
                        <button
                          className="glass"
                          onClick={() => setCreatingMovieGroup((v) => !v)}
                        >
                          <Plus size={15} />
                          {t("group.new")}
                        </button>
                      )}
                      {!mock && tab === "Media" && (
                        <MovieTools
                          settings={movieSettings}
                          rescan={() => {
                            void cinema.scan.refetch();
                            void client.invalidateQueries({
                              queryKey: ["movie-meta"],
                            });
                          }}
                          scanning={cinema.scan.isFetching}
                        />
                      )}
                    </div>
                  </div>
                  {!mock && cinema.warning && p.folders.length > 0 && (
                    <p role="alert">{cinema.warning}</p>
                  )}
                  {!movies.length ? (
                    <div className="emptyCinema">
                      <Film />
                      <p>
                        {cinema.scan.isFetching
                          ? "Looking for movies…"
                          : "Add a local folder or external drive to browse your films here."}
                      </p>
                      {!cinema.scan.isFetching && !mock && (
                        <div className="emptyActions">
                          <button
                            className="glass"
                            onClick={() => void addQuickMovieFolder()}
                          >
                            <Plus size={15} />
                            Link Movie Folder
                          </button>
                        </div>
                      )}
                    </div>
                  ) : tab === "Home" ? (
                    <motion.div layoutScroll className="newMovies rail">
                      {movies.slice(0, 12).map((g) => card(g, true))}
                    </motion.div>
                  ) : p.movieViewMode === "folders" ? (
                    <>
                      {movieFolderPath.length > 0 && (() => {
                        const currentItems = [
                          ...folderView.directItems,
                          ...folderView.subfolders.flatMap((sf) => sf.items),
                        ];
                        const currentRoot = currentItems[0]?.movieMeta.rootFolder || "";
                        const currentKey = folderArtKey(currentRoot, movieFolderPath);
                        const currentName = movieFolderPath[movieFolderPath.length - 1];
                        return (
                          <div className="breadcrumbBar">
                            <div className="breadcrumbTrail">
                              <button
                                onClick={() =>
                                  setMovieFolderPath((prev) => prev.slice(0, -1))
                                }
                                aria-label="Back"
                              >
                                <ChevronLeft size={14} />
                              </button>
                              <button onClick={() => setMovieFolderPath([])}>
                                {t("movies.allFolders")}
                              </button>
                              {movieFolderPath.map((seg, idx) => (
                                <span key={idx} className="flex gap-1 items-center">
                                  <span>/</span>
                                  <button
                                    aria-current={
                                      idx === movieFolderPath.length - 1
                                        ? "page"
                                        : undefined
                                    }
                                    onClick={() =>
                                      setMovieFolderPath(
                                        movieFolderPath.slice(0, idx + 1),
                                      )
                                    }
                                  >
                                    {seg}
                                  </button>
                                </span>
                              ))}
                            </div>
                            <button
                              className="glass"
                              onClick={() => {
                                setCustomizeTarget({
                                  key: currentKey,
                                  label: currentName,
                                  count: currentItems.length,
                                });
                                open("Customize Artwork…");
                              }}
                            >
                              <ImageIcon size={14} />
                              {t("art.customizeFolder")}
                            </button>
                          </div>
                        );
                      })()}
                      <motion.div
                        key={"folder:" + movieFolderPath.join("/")}
                        initial={reduce ? false : { opacity: 0, y: 8 }}
                        animate={{ opacity: 1, y: 0 }}
                        transition={{ duration: 0.22, ease: EASE }}
                        className="gridset"
                      >
                        {folderView.subfolders.map((sf) => (
                          <FolderTile
                            key={sf.key}
                            name={sf.name}
                            artKey={sf.key}
                            items={sf.items}
                            scopePrefix={scope("")}
                            onOpen={() => setMovieFolderPath(sf.path)}
                            onCustomizeArt={() => {
                              setCustomizeTarget({
                                key: sf.key,
                                label: sf.name,
                                count: sf.items.length,
                              });
                              open("Customize Artwork…");
                            }}
                          />
                        ))}
                        {folderView.directItems.map((g) => card(g, true))}
                      </motion.div>
                    </>
                  ) : p.movieViewMode === "groups" ? (
                    <>
                      {creatingMovieGroup && !activeMovieGroup && (
                        <div className="groupStrip">
                          <InlineGroupCreator
                            scope="movies"
                            onCancel={() => setCreatingMovieGroup(false)}
                            onCreated={() => setCreatingMovieGroup(false)}
                          />
                        </div>
                      )}
                      {activeMovieGroup ? (() => {
                        const groupMovies = movies.filter((m) =>
                          activeMovieGroup.itemIds.includes(m.id),
                        );
                        return (
                          <>
                            <div className="breadcrumbBar">
                              <div className="breadcrumbTrail">
                                <button
                                  onClick={() => setActiveMovieGroupId("")}
                                  aria-label="Back"
                                >
                                  <ChevronLeft size={14} />
                                </button>
                                <button onClick={() => setActiveMovieGroupId("")}>
                                  {t("movies.allGroups")}
                                </button>
                                <span>/</span>
                                {renamingGroupId === activeMovieGroup.id ? (
                                  <form
                                    className="inlineGroupForm"
                                    onSubmit={(e) => {
                                      e.preventDefault();
                                      renameGroup(activeMovieGroup.id, renameDraft);
                                      setRenamingGroupId("");
                                    }}
                                  >
                                    <input
                                      autoFocus
                                      value={renameDraft}
                                      onChange={(e) => setRenameDraft(e.target.value)}
                                    />
                                    <button type="submit" className="glass">
                                      Save
                                    </button>
                                  </form>
                                ) : (
                                  <button aria-current="page">
                                    {activeMovieGroup.name}
                                  </button>
                                )}
                              </div>
                              <div className="flex gap-2">
                                <button
                                  className="glass"
                                  onClick={() => {
                                    setCustomizeTarget({
                                      key: groupArtKey(activeMovieGroup.id),
                                      label: activeMovieGroup.name,
                                      count: groupMovies.length,
                                    });
                                    open("Customize Artwork…");
                                  }}
                                >
                                  <ImageIcon size={14} />
                                  {t("art.customizeFolder")}
                                </button>
                                <button
                                  className="glass round"
                                  title={t("group.rename")}
                                  aria-label={t("group.rename")}
                                  onClick={() => {
                                    setRenamingGroupId(activeMovieGroup.id);
                                    setRenameDraft(activeMovieGroup.name);
                                  }}
                                >
                                  <Pencil size={14} />
                                </button>
                                <button
                                  className="glass round"
                                  title={t("group.delete")}
                                  aria-label={t("group.delete")}
                                  onClick={() => {
                                    deleteGroup(activeMovieGroup.id);
                                    setActiveMovieGroupId("");
                                  }}
                                >
                                  <Trash2 size={14} />
                                </button>
                              </div>
                            </div>
                            {groupMovies.length === 0 ? (
                              <div className="emptyCinema">
                                <Folder />
                                <p>{t("group.empty")}</p>
                              </div>
                            ) : (
                              <motion.div
                                key={"mgroup:" + activeMovieGroup.id}
                                initial={reduce ? false : { opacity: 0, y: 8 }}
                                animate={{ opacity: 1, y: 0 }}
                                transition={{ duration: 0.22, ease: EASE }}
                                className="gridset"
                              >
                                {groupMovies.map((g) => card(g, true))}
                              </motion.div>
                            )}
                          </>
                        );
                      })() : movieGroups.length === 0 ? (
                        <div className="emptyCinema">
                          <Folder />
                          <p>{t("group.empty")}</p>
                          <div className="emptyActions">
                            <button
                              className="glass"
                              onClick={() => setCreatingMovieGroup(true)}
                            >
                              <Plus size={15} />
                              {t("group.new")}
                            </button>
                          </div>
                        </div>
                      ) : (
                        <motion.div layoutScroll className="gridset">
                          {movieGroups.map((grp) => {
                            const grpItems = movies.filter((m) =>
                              grp.itemIds.includes(m.id),
                            );
                            return (
                              <FolderTile
                                key={grp.id}
                                name={grp.name}
                                artKey={groupArtKey(grp.id)}
                                items={grpItems}
                                isGroup
                                scopePrefix={scope("")}
                                onOpen={() => setActiveMovieGroupId(grp.id)}
                                onCustomizeArt={() => {
                                  setCustomizeTarget({
                                    key: groupArtKey(grp.id),
                                    label: grp.name,
                                    count: grpItems.length,
                                  });
                                  open("Customize Artwork…");
                                }}
                                onRename={() => {
                                  setActiveMovieGroupId(grp.id);
                                  setRenamingGroupId(grp.id);
                                  setRenameDraft(grp.name);
                                }}
                                onDelete={() => deleteGroup(grp.id)}
                              />
                            );
                          })}
                        </motion.div>
                      )}
                    </>
                  ) : (
                    <motion.div layoutScroll className="gridset">
                      {movies.map((g) => card(g, true))}
                    </motion.div>
                  )}
                </section>
              )}
              {tab !== "Media" && (
                <section className={tab === "Games" ? "page" : "collection"}>
                  <div className="row">
                    <h2>
                      {t("hero.allGames")}{" "}
                      <small>
                        {tab === "Games" ? displayedGames.length : games.length}
                      </small>
                    </h2>
                    {tab === "Games" && (
                      <button
                        className="quietAction"
                        onClick={() => open("Settings")}
                      >
                        <Plus size={15} />
                        {t("hero.manageLibrary")}
                      </button>
                    )}
                  </div>
                  {tab === "Games" && (
                    <div className="filterStrip">
                      <div
                        className="filterPills"
                        role="group"
                        aria-label="Game source filter"
                      >
                        {(
                          [
                            ["all", "All"],
                            ["crossover", "CrossOver"],
                            ["macos", "macOS"],
                            ["retro", "Retro"],
                          ] as const
                        ).map(([id, name]) => (
                          <button
                            key={id}
                            aria-pressed={gameFilter === id}
                            onClick={() => {
                              setGameFilter(id);
                              if (id !== "retro") setPlatformFilter("all");
                            }}
                          >
                            {gameFilter === id && (
                              <motion.span
                                className="filterPillBg"
                                layoutId={
                                  reduce ? undefined : "atrium-game-filter"
                                }
                                transition={SPRING_PILL}
                                aria-hidden="true"
                              />
                            )}
                            {name}
                          </button>
                        ))}
                      </div>
                      <StatusDropdown
                        ariaLabel="Compatibility status filter"
                        value={compatFilter}
                        options={[
                          { value: "all", label: "All Status" },
                          { value: "verified", label: "Verified" },
                          { value: "playable", label: "Playable" },
                          { value: "needs_setup", label: "Needs Setup" },
                        ]}
                        onChange={setCompatFilter}
                      />
                      <AnimatePresence initial={false}>
                        {gameFilter === "retro" && romPlatforms.length > 0 && (
                          <motion.div
                            key="platform-pills"
                            className="platformPills"
                            role="group"
                            aria-label="Retro platform filter"
                            initial={
                              reduce
                                ? false
                                : { opacity: 0, x: -10, scale: 0.96 }
                            }
                            animate={{ opacity: 1, x: 0, scale: 1 }}
                            exit={{ opacity: 0, x: -8, scale: 0.96 }}
                            transition={{ duration: 0.2, ease: EASE }}
                          >
                            <button
                              aria-pressed={platformFilter === "all"}
                              onClick={() => setPlatformFilter("all")}
                            >
                              {platformFilter === "all" && (
                                <motion.span
                                  className="platformPillBg"
                                  layoutId={
                                    reduce
                                      ? undefined
                                      : "atrium-platform-filter"
                                  }
                                  transition={SPRING_PILL}
                                  aria-hidden="true"
                                />
                              )}
                              ALL
                            </button>
                            {romPlatforms.map((plat) => (
                              <button
                                key={plat}
                                aria-pressed={platformFilter === plat}
                                onClick={() => setPlatformFilter(plat)}
                              >
                                {platformFilter === plat && (
                                  <motion.span
                                    className="platformPillBg"
                                    layoutId={
                                      reduce
                                        ? undefined
                                        : "atrium-platform-filter"
                                    }
                                    transition={SPRING_PILL}
                                    aria-hidden="true"
                                  />
                                )}
                                {PLATFORM_BADGE[plat]}
                              </button>
                            ))}
                          </motion.div>
                        )}
                      </AnimatePresence>
                      <div className="groupStrip">
                        {gameGroups.length > 0 && (
                          <button
                            className="groupChip"
                            aria-pressed={!activeGameGroupId}
                            onClick={() => setActiveGameGroupId("")}
                          >
                            {t("filter.all")}
                          </button>
                        )}
                        {gameGroups.map((grp) => (
                          <button
                            key={grp.id}
                            className="groupChip"
                            aria-pressed={activeGameGroupId === grp.id}
                            onClick={() =>
                              setActiveGameGroupId((cur) =>
                                cur === grp.id ? "" : grp.id,
                              )
                            }
                          >
                            <span>{grp.name}</span>
                            <small>{grp.itemIds.length}</small>
                          </button>
                        ))}
                        {activeGameGroup && renamingGroupId === activeGameGroup.id ? (
                          <form
                            className="inlineGroupForm"
                            onSubmit={(e) => {
                              e.preventDefault();
                              renameGroup(activeGameGroup.id, renameDraft);
                              setRenamingGroupId("");
                            }}
                          >
                            <input
                              autoFocus
                              value={renameDraft}
                              onChange={(e) => setRenameDraft(e.target.value)}
                            />
                            <button type="submit" className="glass">
                              Save
                            </button>
                          </form>
                        ) : activeGameGroup ? (
                          <>
                            <button
                              className="glass round"
                              title={t("group.rename")}
                              aria-label={t("group.rename")}
                              onClick={() => {
                                setRenamingGroupId(activeGameGroup.id);
                                setRenameDraft(activeGameGroup.name);
                              }}
                            >
                              <Pencil size={13} />
                            </button>
                            <button
                              className="glass round"
                              title={t("group.delete")}
                              aria-label={t("group.delete")}
                              onClick={() => {
                                deleteGroup(activeGameGroup.id);
                                setActiveGameGroupId("");
                              }}
                            >
                              <Trash2 size={13} />
                            </button>
                          </>
                        ) : null}
                        {creatingGameGroup ? (
                          <InlineGroupCreator
                            scope="games"
                            onCancel={() => setCreatingGameGroup(false)}
                            onCreated={(g) => {
                              setCreatingGameGroup(false);
                              setActiveGameGroupId(g.id);
                            }}
                          />
                        ) : (
                          <button
                            className="groupChip"
                            onClick={() => setCreatingGameGroup(true)}
                          >
                            <Plus size={13} />
                            <span>{t("group.new")}</span>
                          </button>
                        )}
                      </div>
                    </div>
                  )}
                  {games.length === 0 ? (
                    <div className="emptyCard">
                      <p>
                        No games added yet. Add a native macOS app, install
                        CrossOver &amp; Steam, or link a ROM folder anytime.
                      </p>
                      <div className="emptyActions">
                        <button
                          className="primary"
                          onClick={() => void addQuickMacGame()}
                        >
                          <Plus size={15} />
                          Add macOS Game
                        </button>
                        <button
                          className="glass"
                          onClick={() => open("Settings")}
                        >
                          Open Settings
                        </button>
                        {tab === "Games" && (
                          <button
                            className="glass"
                            onClick={() => set({ mock: true })}
                          >
                            Preview sample library
                          </button>
                        )}
                      </div>
                    </div>
                  ) : displayedGames.length === 0 ? (
                    <div className="emptyCard">
                      <p>No games match this filter.</p>
                      <div className="emptyActions">
                        <button
                          className="glass"
                          onClick={() => {
                            setGameFilter("all");
                            setPlatformFilter("all");
                            setCompatFilter("all");
                            setActiveGameGroupId("");
                          }}
                        >
                          Show All Games
                        </button>
                      </div>
                    </div>
                  ) : (
                    <motion.div
                      key={
                        tab === "Games"
                          ? `${gameFilter}:${platformFilter}:${compatFilter}`
                          : "home-games"
                      }
                      initial={reduce ? false : { opacity: 0, y: 8 }}
                      animate={{ opacity: 1, y: 0 }}
                      transition={{ duration: 0.22, ease: EASE }}
                      className="gridset"
                    >
                      {displayedGames.map((g) => card(g, true))}
                    </motion.div>
                  )}
                </section>
              )}
            </motion.div>
          )}
          </AnimatePresence>
        </main>
      </div>
      <AnimatePresence>
        {ambient.idle && <Ambient items={all} mock={mock} reduce={reduce} />}
      </AnimatePresence>
      <AnimatePresence>
        {activeGamePrompt && (
          <motion.div
            key="active-game"
            className="pressure glass"
            role="alert"
            initial={reduce ? false : { opacity: 0, y: 18, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 12, scale: 0.97 }}
            transition={SPRING_OVERLAY}
          >
            <span>
              <strong>{activeGamePrompt.running.title}</strong> is currently
              running — stop it and switch to {activeGamePrompt.next.title}?
            </span>
            <button
              className="primary"
              onClick={() => {
                const { running, next } = activeGamePrompt;
                setActiveGamePrompt(null);
                void (async () => {
                  try {
                    await invoke("stop_active_game", {
                      id: running.id,
                      custom: p.custom,
                    });
                    await play(next, true);
                  } catch (e) {
                    tell(message(e), 6000);
                  }
                })();
              }}
            >
              Stop &amp; Switch
            </button>
            <button
              className="glass"
              onClick={() => setActiveGamePrompt(null)}
            >
              Keep Playing
            </button>
          </motion.div>
        )}
      </AnimatePresence>
      <AnimatePresence>
        {warning && !activeGamePrompt && (
          <motion.div
            key="pressure"
            className="pressure glass"
            role="alert"
            initial={reduce ? false : { opacity: 0, y: 18, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 12, scale: 0.97 }}
            transition={SPRING_OVERLAY}
          >
            <span>
              {warning.highMem && warning.lowPower
                ? "Memory pressure is high and macOS Low Power Mode is on — performance may be throttled."
                : warning.lowPower
                  ? "macOS Low Power Mode is on — disable it in System Settings for full GPU speed."
                  : "Memory pressure is high — closing heavy browser tabs or dev tools may improve FPS."}
            </span>
            {warning.highMem && !mode.enabled && p.workApps.length > 0 && (
              <button
                className="primary"
                onClick={() => {
                  const target = warning.item;
                  warn(null);
                  void (async () => {
                    await mode.toggle(true);
                    await new Promise((r) => setTimeout(r, 1200));
                    await play(target, true);
                  })();
                }}
              >
                Close Work Apps &amp; Launch
              </button>
            )}
            <button
              className={
                warning.highMem && !mode.enabled && p.workApps.length > 0
                  ? "glass"
                  : "primary"
              }
              onClick={() => {
                const target = warning.item;
                warn(null);
                void play(target, true);
              }}
            >
              Launch Anyway
            </button>
            <button className="glass" onClick={() => warn(null)}>
              Cancel
            </button>
          </motion.div>
        )}
      </AnimatePresence>
      <AnimatePresence>
        {forceQuitTarget && (
          <motion.div
            key="force-quit-modal"
            className="forceQuitOverlay"
            role="alertdialog"
            aria-modal="true"
            aria-labelledby="fq-title"
            initial={reduce ? false : { opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.16, ease: EASE }}
            onClick={() => setForceQuitTarget(null)}
          >
            <motion.div
              className="forceQuitDialog"
              initial={reduce ? false : { scale: 0.95, y: 8 }}
              animate={{ scale: 1, y: 0 }}
              exit={{ scale: 0.96, y: 6 }}
              transition={SPRING_OVERLAY}
              onClick={(e) => e.stopPropagation()}
            >
              <h3 id="fq-title">
                {t("modal.forceQuitTitle", { title: forceQuitTarget.title })}
              </h3>
              <p>{t("modal.forceQuitBody")}</p>
              <div className="forceQuitActions">
                <button
                  autoFocus
                  className="glass"
                  onClick={() => setForceQuitTarget(null)}
                >
                  {t("modal.cancel")}
                </button>
                <button
                  className="dangerSolid"
                  onClick={() => {
                    const target = forceQuitTarget;
                    setForceQuitTarget(null);
                    if (mock || !isTauri()) {
                      setActiveSessions((prev) =>
                        prev.filter((s) => s.id !== target.id),
                      );
                      tell(`Preview · Force quit ${target.title}`);
                      return;
                    }
                    void invoke("stop_active_game", {
                      id: target.id,
                      custom: p.custom,
                    }).catch((e) => tell(message(e), 6000));
                  }}
                >
                  {t("hero.forceQuit")}
                </button>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
      <AnimatePresence>
        {installerAlert && !activeGamePrompt && !warning && (
          <motion.div
            key="steam-installer"
            className="pressure glass"
            role="status"
            initial={reduce ? false : { opacity: 0, y: 18, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 12, scale: 0.97 }}
            transition={SPRING_OVERLAY}
          >
            <span>
              {t("modal.installerBanner", {
                name: installerAlert.installerName,
                title: installerAlert.title,
              })}
            </span>
            <button
              className="primary"
              onClick={() => {
                void invoke("focus_active_game", {
                  id: installerAlert.id,
                }).catch(() => {});
              }}
            >
              {t("hero.bringToFront")}
            </button>
            <button className="glass" onClick={() => setInstallerAlert(null)}>
              {t("modal.dismiss")}
            </button>
          </motion.div>
        )}
      </AnimatePresence>
      <AnimatePresence>
        {steamAttention && !activeGamePrompt && !warning && !installerAlert && (
          <motion.div
            key="steam-attention"
            className="pressure glass"
            role="alert"
            initial={reduce ? false : { opacity: 0, y: 18, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 12, scale: 0.97 }}
            transition={SPRING_OVERLAY}
          >
            <span>
              Steam needs attention — a Family Sharing copy may be in use, or
              Steam is waiting on a login/cloud sync prompt.
              {steamAttention.clue ? ` (${steamAttention.clue})` : ""}
            </span>
            <button
              className="primary"
              onClick={() => {
                const bottle = steamAttention.bottleName;
                setSteamAttention(null);
                void openSteam(bottle);
              }}
            >
              Bring Steam to Front
            </button>
            <button className="glass" onClick={() => setSteamAttention(null)}>
              Dismiss
            </button>
          </motion.div>
        )}
      </AnimatePresence>
      <AnimatePresence>
        {emulatorCrash && !activeGamePrompt && !warning && !steamAttention && (
          <motion.div
            key="emu-crash"
            className="pressure glass"
            role="alert"
            initial={reduce ? false : { opacity: 0, y: 18, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 12, scale: 0.97 }}
            transition={SPRING_OVERLAY}
          >
            <span>{emulatorCrash.hint}</span>
            <button
              className="primary"
              onClick={() => {
                const emuId = emulatorCrash.emulatorId;
                setEmulatorCrash(null);
                void invoke("open_emulator_app", {
                  emulatorId: emuId,
                  emulatorOverrides: p.emulatorOverrides,
                  customEmulators: p.customEmulators,
                }).catch((e) => tell(message(e), 6000));
              }}
            >
              Open Emulator App
            </button>
            <button className="glass" onClick={() => setEmulatorCrash(null)}>
              Dismiss
            </button>
          </motion.div>
        )}
      </AnimatePresence>
      <AnimatePresence>
        {mode.restoreApps.length > 0 &&
          !warning &&
          !activeGamePrompt &&
          !steamAttention &&
          !emulatorCrash && (
          <motion.div
            key="restore"
            className="restoreBanner glass"
            role="status"
            initial={reduce ? false : { opacity: 0, y: 18, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 12, scale: 0.97 }}
            transition={SPRING_OVERLAY}
          >
            <span>
              Restore {mode.restoreApps.length} closed work{" "}
              {mode.restoreApps.length === 1 ? "app" : "apps"}
              {mode.restoreApps.length <= 3
                ? ` (${mode.restoreApps.map((a) => a.appName).join(", ")})`
                : ""}
              ?
            </span>
            <div className="flex gap-2">
              <button
                className="primary"
                onClick={() => void mode.restoreClosedApps()}
              >
                Restore
              </button>
              <button className="glass" onClick={mode.dismissRestore}>
                Dismiss
              </button>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
      <AnimatePresence>
        {detailItemId && (() => {
          const detailItem =
            all.find((g) => g.id === detailItemId) ||
            movies.find((m) => m.id === detailItemId);
          if (!detailItem) return null;
          return (
            <DetailStage
              key={detailItem.id}
              item={detailItem}
              allMovies={movies}
              compat={compatSummaries[detailItem.id]}
              mock={mock}
              onClose={closeDetailStage}
              onSelectItem={(next) => {
                focus(next);
                setDetailItemId(next.id);
              }}
              onPlay={(target) => void play(target)}
              onPin={(target) => {
                set({ pins: { ...p.pins, [scope(target.id)]: !target.pinned } });
              }}
              onOpenSettings={() => {
                focus(detailItem);
                openDetail("overview");
              }}
              onOpenEngine={() => {
                focus(detailItem);
                openDetail("engine");
              }}
              onOpenCompat={() => {
                focus(detailItem);
                openDetail("compat");
              }}
              onCustomizeArt={() => {
                focus(detailItem);
                setCustomizeTarget(null);
                open("Customize Artwork…");
              }}
              onWatchTogether={(m) => {
                setShareTargetMovie(m);
                open("Watch Together");
              }}
            />
          );
        })()}
      </AnimatePresence>
      <AnimatePresence>
        {panel && (
          <Modal
            reduce={reduce}
            key={panel === "Quick Launch" ? "palette" : "drawer"}
            title={panel === "detail" ? game?.title || "Details" : panel}
            palette={panel === "Quick Launch"}
            close={shared.close}
          >
            <AnimatePresence mode="wait" initial={false}>
              <motion.div
                key={panel + (panel === "detail" ? ":" + game?.id : "")}
                initial={reduce ? false : { opacity: 0, x: 12 }}
                animate={{ opacity: 1, x: 0 }}
                exit={reduce ? undefined : { opacity: 0, x: -8 }}
                transition={{ duration: 0.18, ease: EASE }}
              >
            {panel === "detail" &&
              game &&
              (stream || game.id === "web:spotify") && (
                <button
                  className="wide"
                  onClick={() => {
                    setCustomizeTarget(null);
                    open("Customize Artwork…");
                  }}
                >
                  Customize Artwork…
                </button>
              )}
            {panel === "detail" &&
              game &&
              (movie || stream || game.id === "web:spotify") &&
              appId &&
              variants.length > 1 && (
              <label>
                Launch with
                <select
                  value={game.id}
                  onChange={(e) => {
                    const id = e.target.value;
                    set({ preferred: { ...p.preferred, [scope(appId)]: id } });
                    highlight("");
                    select(id);
                  }}
                >
                  {variants.map((v) => (
                    <option disabled={!!v.offlineDrive} key={v.id} value={v.id}>
                      {v.nativeMeta
                        ? "Steam · macOS"
                        : "CrossOver · " + v.crossoverMeta?.bottleName}
                    </option>
                  ))}
                </select>
              </label>
            )}
            {panel === "Control Center" ? (
              <ControlCenter
                connected={pad}
                mock={mock}
                pads={devices.pads}
                mode={mode}
                ambient={() => {
                  open(null);
                  void ambient.begin();
                }}
              />
            ) : panel === "Customize Artwork…" && (customizeTarget || game) ? (
              <Customize
                key={customizeTarget ? customizeTarget.key : game!.id}
                id={customizeTarget ? scope(customizeTarget.key) : scope(game!.id)}
                rawId={customizeTarget ? customizeTarget.key : game!.id}
                title={customizeTarget ? customizeTarget.label : game!.title}
                mock={mock}
                steamAppId={customizeTarget ? undefined : appId}
                scopePrefix={scope("")}
                folderTargets={
                  customizeTarget
                    ? [customizeTarget]
                    : game?.kind === "local_movie"
                      ? movieFolderTargets(game, movies)
                      : []
                }
                initialTargetKey={customizeTarget?.key || ""}
                defaultMode={customizeTarget || game?.kind === "local_movie" ? "local" : "sgdb"}
                onlyTarget={!!customizeTarget}
              />
            ) : panel === "Spotify" ||
              (panel === "detail" && game?.id === "web:spotify") ? (
              <>
                {panel === "detail" && (
                  <button className="wide" onClick={pin}>
                    {game.pinned ? "Unpin" : "Pin to Home"}
                  </button>
                )}
                <SpotifyDrawer mock={mock} />
              </>
            ) : panel === "Movie settings" ? (
              <MovieSettings />
            ) : panel === "Settings" ? (
              <Settings
                {...shared}
                app={lib.data?.app}
                onReplayOnboarding={() => setOnboardingOpen(true)}
                counts={{
                  crossoverGames: games.filter((g) => !!g.crossoverMeta).length,
                  nativeGames: games.filter((g) => !!g.nativeMeta).length,
                  roms: games.filter((g) => g.kind === "emulator_rom").length,
                  movies: movies.length,
                  consoleMode: mode.enabled,
                  offlineMode: !devices.online,
                }}
              />
            ) : panel === "Quick Launch" ? (
              <Palette items={all} play={play} />
            ) : panel === "Watch Together" ? (
              <ShareModal
                movie={shareTargetMovie || movie}
                status={shareStatus}
                onStatus={setShareStatus}
                mock={mock}
                close={shared.close}
              />
            ) : panel === "detail" && movie ? (
              <MoviePanel
                movie={movie}
                mock={mock}
                play={() => void play(movie)}
                pin={pin}
                find={() => finder.mutate(movie)}
                busy={finder.isPending}
                status={searchStatus}
                settings={movieSettings}
                onCustomizeArt={() => {
                  setCustomizeTarget(null);
                  open("Customize Artwork…");
                }}
                onWatchTogether={() => {
                  setShareTargetMovie(movie);
                  open("Watch Together");
                }}
              />
            ) : panel === "Add service" || stream ? (
              <ServicePanel
                key={panel === "Add service" ? panel : stream?.id}
                game={panel === "Add service" ? undefined : stream}
                pin={pin}
                close={shared.close}
                changeMode={streams.changeMode}
                save={(site, remove) => {
                  streams.save(site, remove);
                  showMedia(remove ? "" : site.id);
                }}
              />
            ) : panel === "detail" && game?.kind === "emulator_rom" ? (
              <EmulatorDetailDrawer
                key={game.id}
                game={game}
                mock={mock}
                close={shared.close}
                scope={scope(game.id)}
                compatSummary={compatSummaries[game.id]}
                refresh={shared.refresh}
                initialTab={detailTab === "compat" ? "compat" : "overview"}
                onCustomizeArt={() => open("Customize Artwork…")}
                onPlay={() => void play(game)}
              />
            ) : (
              game && (
                <BottleSettingsDrawer
                  key={game.id}
                  {...shared}
                  game={game}
                  scope={scope(game.id)}
                  compatSummary={compatSummaries[game.id]}
                  initialTab={detailTab}
                  onTabChange={setDetailTab}
                  onCustomizeArt={() => open("Customize Artwork…")}
                  variantSelector={
                    appId && variants.length > 1 ? (
                      <label>
                        Launch with
                        <select
                          value={game.id}
                          onChange={(e) => {
                            const id = e.target.value;
                            set({
                              preferred: { ...p.preferred, [scope(appId)]: id },
                            });
                            highlight("");
                            select(id);
                          }}
                        >
                          {variants.map((v) => (
                            <option
                              disabled={!!v.offlineDrive}
                              key={v.id}
                              value={v.id}
                            >
                              {v.nativeMeta
                                ? "Steam · macOS"
                                : "CrossOver · " + v.crossoverMeta?.bottleName}
                            </option>
                          ))}
                        </select>
                      </label>
                    ) : undefined
                  }
                  onPlay={() => void play(game)}
                />
              )
            )}
              </motion.div>
            </AnimatePresence>
          </Modal>
        )}
      </AnimatePresence>
      <AnimatePresence>
        {onboardingOpen && (
          <Onboarding
            key="onboarding"
            mock={mock}
            reduce={reduce}
            connectedPad={pad}
            controllerName={devices.pads[0]?.name}
            crossoverGameCount={games.filter((g) => !!g.crossoverMeta).length}
            nativeGameCount={games.filter((g) => !!g.nativeMeta).length}
            onComplete={() => {
              setOnboardingOpen(false);
              void lib.refetch();
              void cinema.scan.refetch();
            }}
          />
        )}
      </AnimatePresence>
      <AnimatePresence>
        {notice && (
          <motion.div
            key="notice"
            className="notice glass"
            role="status"
            initial={reduce ? false : { opacity: 0, y: 16, scale: 0.96 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 10, scale: 0.97 }}
            transition={SPRING_OVERLAY}
          >
            {notice}
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}
function Root() {
  const system = useReducedMotion(),
    pref = usePrefs((p) => p.reduce);
  const reduce = !!system || pref;
  const isOverlay =
    new URLSearchParams(window.location.search).get("overlay") === "1";
  if (isOverlay) {
    return (
      <MotionConfig reducedMotion={reduce ? "always" : "never"}>
        <OverlayApp />
      </MotionConfig>
    );
  }
  return (
    <MotionConfig reducedMotion={reduce ? "always" : "never"}>
      <div data-reduce={reduce}>
        <App reduce={reduce} />
      </div>
    </MotionConfig>
  );
}
createRoot(document.getElementById("root")!).render(
  <QueryClientProvider client={client}>
    <Root />
  </QueryClientProvider>,
);
