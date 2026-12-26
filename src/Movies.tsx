import { useEffect, useState } from "react";
import { convertFileSrc, invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  useQuery,
  useQueries,
  useQueryClient,
  useMutation,
} from "@tanstack/react-query";
import {
  FolderPlus,
  RotateCw,
  Subtitles,
  Search,
  Play,
  X,
  Settings2,
  Pin,
  Radio,
  Image as ImageIcon,
  Copy,
  Check,
  Sparkles,
} from "lucide-react";
import { GroupMembershipControl, StatusDropdown } from "./Groups";
import {
  type Movie,
  samples,
  progress,
  connectTip,
  folderArtKey,
  formatEpisodeCode,
} from "./library";
import { message, usePrefs, set } from "./runtime";

type Scan = {
  movies: (Pick<Movie, "id" | "title" | "movieMeta" | "offlineDrive"> & {
    cached?: Meta;
  })[];
  warnings: string[];
};
type Meta = Partial<Movie["movieMeta"]> & {
  title?: string;
  poster?: string;
  hero?: string;
};
type Config = { tmdb: boolean; subtitles: boolean; iina?: string };
const config = (custom: string, tmdb?: string, subtitles?: string) =>
  invoke<Config>("movie_settings", { custom, tmdb, subtitles });
const mockMovies = samples.filter((g): g is Movie => g.kind === "local_movie");

// Static TMDB references keep the preview usable without account credentials.
const art = [
  ["x2FJsf1ElAgr63Y3PNPtJrcmpoe", "5B14ls1dftgOyTSRdzV9EPCa5pR"],
  ["tY6ypjKOOtujhxiSwTmvA4OZ5IE", "8hSjOHRY4OUEpqxszYbMdem8z9C"],
  ["d5NXSklXo0qyIYkgV94XAgMIckC", "jYEW5xZkZk2WTrdbMGAPFuBqbDc"],
  ["gEU2QniE6E77NI6lCU6MxlNBvIx", "pbrkL804c8yAv3zBZR4QPEafpAR"],
  ["eWdyYQreja6JGCzqHWXpWHDrrPo", "xHDynIimfsgj0ZOs0j5ma8v1vmM"],
];
export function useMovies(mock: boolean) {
  const preview = useQueries({
    queries: mock
      ? art.flat().map((name, i) => ({
          queryKey: ["preview", name],
          staleTime: Infinity,
          queryFn: async () => {
            const poster = i % 2 === 0;
            if (!isTauri())
              return (
                "https://image.tmdb.org/t/p/" +
                (poster ? "w500" : "w1280") +
                "/" +
                name +
                ".jpg"
              );
            const path = await invoke<string | null>("preview_art", {
              name,
              poster,
            });
            return path ? convertFileSrc(path) : null;
          },
        }))
      : [],
  });
  const folders = usePrefs((s) => s.folders);
  const configDir = usePrefs((p) => p.watchConfig);
  const scan = useQuery({
    queryKey: ["movies", folders, mock, configDir],
    queryFn: () => invoke<Scan>("scan_movies", { folders, config: configDir }),
    enabled: !mock,
    staleTime: 0,
    gcTime: 0,
  });
  const rows = mock ? [] : scan.data?.movies || [];
  const details = useQueries({
    queries: rows.map(({ id, offlineDrive }) => ({
      enabled: !offlineDrive,
      queryKey: ["movie-meta", id],
      queryFn: () => invoke<Meta | null>("movie_metadata", { id }),
      staleTime: 3600000,
    })),
  });
  const items: Movie[] = mock
    ? mockMovies.map((g, i) => {
        const heroUrl = preview[2 * i + 1].data || undefined;
        return {
          ...g,
          artwork: {
            ...g.artwork,
            heroUrl,
            tileUrl: heroUrl,
            posterUrl: preview[i * 2].data || undefined,
          },
        };
      })
    : rows.map((g, i) => {
        const data = details[i]?.data || g.cached;
        const heroUrl = data?.hero ? convertFileSrc(data.hero) : undefined;
        const posterUrl = data?.poster
          ? convertFileSrc(data.poster)
          : undefined;
        return {
          ...g,
          kind: "local_movie",
          title: data?.title || g.title,
          artwork: { posterUrl, heroUrl, tileUrl: heroUrl || posterUrl },
          movieMeta: {
            ...g.movieMeta,
            originalTitle: g.title,
            year: data?.year || g.movieMeta.year,
            overview: data?.overview,
            runtimeMinutes: data?.runtimeMinutes || g.movieMeta.runtimeMinutes,
            rating: data?.rating,
            tmdbId: data?.tmdbId,
          },
        };
      });
  const problem = scan.error || details.find((d) => d.error)?.error;
  return {
    items,
    scan,
    warning: [problem ? message(problem) : "", ...(scan.data?.warnings || [])]
      .filter(Boolean)
      .join(" · "),
  };
}

async function pick() {
  const paths = await invoke<string[]>("pick_movie_folders");
  if (paths.length)
    set((p) => ({ folders: [...new Set([...p.folders, ...paths])] }));
}
export function MovieSettings() {
  const client = useQueryClient();
  const { folders, iina } = usePrefs();
  const [custom, path] = useState(iina),
    [tmdb, tm] = useState(""),
    [subs, sub] = useState(""),
    [error, fail] = useState("");
  const status = useQuery({
    queryKey: ["movie-settings", iina],
    queryFn: () => config(iina),
  });
  const save = useMutation({
    gcTime: 0,
    mutationFn: async (change: { tmdb?: string; subtitles?: string }) => {
      const result = await config(custom.trim(), change.tmdb, change.subtitles);
      set({ iina: custom.trim() });
      client.setQueryData(["movie-settings", custom.trim()], result);
      tm("");
      sub("");
      void client.invalidateQueries({ queryKey: ["movie-meta"] });
      return result;
    },
  });
  return (
    <section className="movieSettings">
      <h3>Local Movies</h3>
      {folders.map((folder) => (
        <div className="row folder" key={folder}>
          <span>{folder}</span>
          <button
            aria-label={"Remove folder " + folder}
            title="Remove from library"
            onClick={() =>
              set({ folders: folders.filter((x) => x !== folder) })
            }
          >
            <X size={16} />
          </button>
        </div>
      ))}
      <button
        className="wide"
        onClick={() => pick().catch((e) => fail(message(e)))}
      >
        <FolderPlus size={18} />
        Add movie folders
      </button>
      <label>
        IINA CLI path
        <input
          value={custom}
          onChange={(e) => path(e.target.value)}
          placeholder="/Applications/IINA.app/Contents/MacOS/iina-cli"
        />
      </label>
      <p>
        {status.data?.iina
          ? "Detected · " + status.data.iina
          : "Install IINA or enter the full path to iina-cli."}
      </p>
      {(["tmdb", "subtitles"] as const).map((k) => (
        <div key={k}>
          <label>
            {k === "tmdb" ? "TMDB" : "OpenSubtitles"} API Key
            <input
              type="password"
              autoComplete="off"
              placeholder={status.data?.[k] ? "Saved in Keychain" : "Optional"}
              value={k === "tmdb" ? tmdb : subs}
              onChange={(e) => (k === "tmdb" ? tm : sub)(e.target.value)}
            />
          </label>
          {status.data?.[k] && (
            <button className="forget" onClick={() => save.mutate({ [k]: "" })}>
              Remove saved key
            </button>
          )}
        </div>
      ))}
      <p>
        Optional — Atrium automatically fetches movie posters via local sidecars,
        Apple iTunes, and QuickLook even without a TMDB key. Auto-Find Subtitles
        uses free zero-key sources first; OpenSubtitles is only an optional
        fallback. Keys stay in macOS Keychain.
      </p>
      <button
        className="wide primary"
        disabled={save.isPending}
        onClick={() =>
          save.mutate({
            tmdb: tmdb.trim() || undefined,
            subtitles: subs.trim() || undefined,
          })
        }
      >
        Save movie settings
      </button>
      {save.isSuccess && <p role="status">Movie settings saved.</p>}
      {(error || save.error || status.error) && (
        <p role="alert">{error || message(save.error || status.error)}</p>
      )}
      <img className="tmdbCredit" alt="TMDB" src="/brands/tmdb.svg" />
      <p className="credit">
        This product uses the TMDB API but is not endorsed or certified by TMDB.
      </p>
    </section>
  );
}

export function MovieTools({
  settings,
  rescan,
  scanning,
}: {
  settings: () => void;
  rescan: () => void;
  scanning: boolean;
}) {
  const [error, fail] = useState("");
  return (
    <div className="movieTools flex gap-2">
      {error && <p role="alert">{error}</p>}
      <button
        className="glass round"
        title="Movie settings"
        aria-label="Movie settings"
        onClick={settings}
      >
        <Settings2 size={17} />
      </button>
      <button
        className="glass round"
        title="Rescan movies"
        aria-label="Rescan movies"
        disabled={scanning}
        onClick={rescan}
      >
        <RotateCw size={16} />
      </button>
      <button
        className="glass"
        onClick={() => pick().catch((e) => fail(message(e)))}
      >
        <FolderPlus size={18} />
        Add folders
      </button>
    </div>
  );
}
export function useProbe(movie: Movie | undefined, mock: boolean) {
  const { data } = useQuery({
    queryKey: ["probe", movie?.id],
    enabled: !!movie && !movie.offlineDrive && !mock,
    staleTime: 3600000,
    queryFn: () =>
      invoke<
        Meta & {
          width?: number;
          height?: number;
          embeddedSubtitles?: Movie["movieMeta"]["embeddedSubtitles"];
        }
      >("probe_movie", {
        id: movie?.id,
      }),
  });
  if (!movie) return;
  const m = movie.movieMeta;
  return {
    ...movie,
    movieMeta: {
      ...m,
      resolution:
        data?.resolution || (data?.height ? data.height + "p" : m.resolution),
      codec: data?.codec || m.codec,
      runtimeMinutes: data?.runtimeMinutes || m.runtimeMinutes,
      embeddedSubtitles: data?.embeddedSubtitles || m.embeddedSubtitles,
    },
  };
}
export type MovieSubfolder = {
  name: string;
  path: string[];
  key: string;
  items: Movie[];
};

export function browseMovieFolder(
  movies: Movie[],
  currentPath: string[],
): { subfolders: MovieSubfolder[]; directItems: Movie[] } {
  const folderMap = new Map<string, { path: string[]; items: Movie[]; root: string }>();
  const directItems: Movie[] = [];

  for (const movie of movies) {
    const rel = movie.movieMeta.relativeFolders || [];
    if (
      rel.length < currentPath.length ||
      !currentPath.every((seg, i) => rel[i] === seg)
    ) {
      continue;
    }
    if (rel.length === currentPath.length) {
      directItems.push(movie);
    } else {
      const name = rel[currentPath.length];
      const existing = folderMap.get(name);
      if (existing) {
        existing.items.push(movie);
      } else {
        folderMap.set(name, {
          path: [...currentPath, name],
          items: [movie],
          root: movie.movieMeta.rootFolder || "",
        });
      }
    }
  }

  const sortMovies = (list: Movie[]) =>
    list.sort((a, b) => {
      const aTv = a.movieMeta.mediaType === "tv" || a.movieMeta.episode !== undefined;
      const bTv = b.movieMeta.mediaType === "tv" || b.movieMeta.episode !== undefined;
      if (aTv && bTv) {
        return (
          (a.movieMeta.season ?? 0) - (b.movieMeta.season ?? 0) ||
          (a.movieMeta.episode ?? 0) - (b.movieMeta.episode ?? 0) ||
          a.title.localeCompare(b.title)
        );
      }
      return a.title.localeCompare(b.title);
    });

  const subfolders: MovieSubfolder[] = [...folderMap.entries()]
    .sort(([a], [b]) => a.localeCompare(b, undefined, { numeric: true }))
    .map(([name, entry]) => ({
      name,
      path: entry.path,
      key: folderArtKey(entry.root, entry.path),
      items: sortMovies(entry.items),
    }));

  return { subfolders, directItems: sortMovies(directItems) };
}

export function MovieInfo({ movie }: { movie: Movie }) {
  const m = movie.movieMeta;
  const mins = m.runtimeMinutes;
  const resume = progress(movie);
  const epCode = formatEpisodeCode(m.season, m.episode);
  return (
    <>
      <div className="movieFacts">
        {epCode && (
          <code className="epFact">
            {epCode}
            {m.episodeTitle ? ` · ${m.episodeTitle}` : ""}
          </code>
        )}
        {resume && <span>{resume.left}m left</span>}
        {m.year && <span>{m.year}</span>}
        {!!mins && (
          <span>
            {mins >= 60 ? Math.floor(mins / 60) + "h " : ""}
            {mins % 60}m
          </span>
        )}
        {!!m.rating && <span>★ {m.rating.toFixed(1)}</span>}
        {m.resolution && <code>{m.resolution}</code>}
        {m.codec && <code>{m.codec}</code>}
        {!!m.languages.length && (
          <span title={m.languages.join(", ")}>
            <Subtitles size={18} />
            {[...new Set(m.languages)]
              .map((l) => (l === "und" ? "Other" : l))
              .join(" · ")}
          </span>
        )}
      </div>
      {m.overview && <p className="synopsis">{m.overview}</p>}
    </>
  );
}
export function chosen(movie: Movie) {
  const track = usePrefs.getState().tracks[movie.id];
  if (!track) return "";
  if (track.startsWith("sid:")) return track;
  return movie.movieMeta.subtitlePaths.includes(track) ? track : "";
}
export function setMovieTrack(id: string, path: string) {
  set((p) => ({ tracks: { ...p.tracks, [id]: path } }));
}
function choose(id: string, path: string) {
  setMovieTrack(id, path);
}
export function useSubtitleSearch(mock: boolean) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (movie: Movie) => {
      if (mock) return "Preview only · No subtitle downloaded.";
      const path = await invoke<string>("find_subtitles", { id: movie.id });
      choose(movie.id, path);
      await client.invalidateQueries({ queryKey: ["movies"] });
      return "Saved and selected · " + path.split("/").pop();
    },
  });
}
export function MoviePanel({
  movie,
  play,
  pin,
  find,
  busy,
  status,
  settings,
  mock,
  onWatchTogether,
  onCustomizeArt,
}: {
  movie: Movie;
  play: () => void;
  pin: () => void;
  find: () => void;
  busy: boolean;
  status: string;
  settings: () => void;
  mock: boolean;
  onWatchTogether?: () => void;
  onCustomizeArt?: () => void;
}) {
  const m = movie.movieMeta;
  const client = useQueryClient();
  const [importMsg, setImportMsg] = useState("");
  const [copiedPath, setCopiedPath] = useState(false);
  const [aiLang, setAiLang] = useState("auto");
  const [aiModel, setAiModel] = useState("large-v3-turbo");
  const [aiBusy, setAiBusy] = useState(false);
  const [aiProgress, setAiProgress] = useState<{
    stage: string;
    percent: number;
    message: string;
  } | null>(null);

  useEffect(() => {
    if (mock || !isTauri()) return;
    let active = true;
    const stop = listen<{
      movieId: string;
      stage: string;
      percent: number;
      message: string;
    }>("local-caption-progress", (e) => {
      if (!active || e.payload?.movieId !== movie.id) return;
      setAiProgress({
        stage: e.payload.stage,
        percent: e.payload.percent,
        message: e.payload.message,
      });
    });
    return () => {
      active = false;
      void stop.then((fn) => fn());
    };
  }, [movie.id, mock]);

  async function generateAiCaptions() {
    setImportMsg("");
    if (mock || !isTauri()) {
      setImportMsg("Preview · Offline AI captions run locally via whisper.cpp in the desktop app.");
      return;
    }
    setAiBusy(true);
    setAiProgress({ stage: "starting", percent: 0, message: "Preparing local AI…" });
    try {
      const saved = await invoke<string>("generate_local_captions", {
        id: movie.id,
        language: aiLang,
        model: aiModel,
      });
      choose(movie.id, saved);
      await client.invalidateQueries({ queryKey: ["movies"] });
      setImportMsg("Generated & selected · " + saved.split("/").pop());
    } catch (e) {
      const msg = message(e);
      if (msg !== "CANCELLED") setImportMsg(msg);
      else setImportMsg("Caption generation cancelled.");
    } finally {
      setAiBusy(false);
      setAiProgress(null);
    }
  }

  async function cancelAiCaptions() {
    if (mock || !isTauri()) return;
    try {
      await invoke("cancel_local_captions");
    } catch {}
  }

  async function importSub() {
    setImportMsg("");
    if (mock) {
      setImportMsg("Preview · Subtitle importer opens in the desktop app.");
      return;
    }
    try {
      const saved = await invoke<string>("import_subtitle", { id: movie.id });
      choose(movie.id, saved);
      await client.invalidateQueries({ queryKey: ["movies"] });
      setImportMsg("Imported · " + saved.split("/").pop());
    } catch (e) {
      const msg = message(e);
      if (msg !== "CANCELLED") setImportMsg(msg);
    }
  }
  const embedded = m.embeddedSubtitles || [];
  const subOptions = [
    { value: "", label: "Automatic · IINA" },
    ...embedded.map((sub) => ({
      value: `sid:${sub.sid}`,
      label: `Embedded · ${sub.language}${sub.title ? ` (${sub.title})` : ""}`,
    })),
    ...m.subtitlePaths.map((path, i) => ({
      value: path,
      label: `${m.languages[i] || "Sub"} · ${path.split("/").pop() || path}`,
    })),
  ];
  const fileName = m.filePath.split("/").pop() || m.filePath;
  return (
    <div className="moviePanel">
      {movie.artwork.heroUrl && (
        <img className="moviePanelHero" src={movie.artwork.heroUrl} alt="" />
      )}
      <div className="moviePanelActions">
        {m.downloading ? (
          <div className="steamStatusPill" role="status">
            Downloading…
          </div>
        ) : (
          <button
            className="primary moviePlayBtn"
            title={connectTip(movie)}
            disabled={!!movie.offlineDrive}
            onClick={play}
          >
            <Play size={16} fill="currentColor" />
            {progress(movie) ? "Resume" : mock ? "Preview" : "Play in IINA"}
          </button>
        )}
        <button
          className="movieIconBtn"
          title={movie.pinned ? "Unpin from Home" : "Pin to Home"}
          aria-label={movie.pinned ? "Unpin from Home" : "Pin to Home"}
          onClick={pin}
        >
          <Pin size={16} fill={movie.pinned ? "currentColor" : "none"} />
        </button>
        {onWatchTogether && (
          <button
            className="movieIconBtn"
            title="Watch Together"
            aria-label="Watch Together"
            disabled={!!movie.offlineDrive || !!m.downloading}
            onClick={onWatchTogether}
          >
            <Radio size={16} />
          </button>
        )}
        {onCustomizeArt && (
          <button
            className="movieIconBtn"
            title="Customize Artwork"
            aria-label="Customize Artwork"
            onClick={onCustomizeArt}
          >
            <ImageIcon size={16} />
          </button>
        )}
        {!mock && (
          <button
            className="movieIconBtn"
            title="Movie settings"
            aria-label="Movie settings"
            onClick={settings}
          >
            <Settings2 size={16} />
          </button>
        )}
      </div>

      <MovieInfo movie={movie} />

      <div className="settingsSectionLabel" style={{ marginTop: 14 }}>
        Subtitles
      </div>
      <div className="settingsGroup movieSubGroup">
        <div className="movieSubDropdownWrap">
          <StatusDropdown
            ariaLabel="Subtitle track"
            value={chosen(movie)}
            options={subOptions}
            onChange={(val) => choose(movie.id, val)}
          />
        </div>
        <div className="movieSubBtnRow">
          <button
            className="movieSubBtn"
            disabled={busy || !!movie.offlineDrive || !!m.downloading}
            onClick={find}
          >
            <Search size={14} />
            {busy ? "Searching…" : "Auto-Find"}
          </button>
          <button
            className="movieSubBtn"
            disabled={!!movie.offlineDrive || !!m.downloading || aiBusy}
            onClick={() => void importSub()}
          >
            <Subtitles size={14} />
            Import .srt / .ass
          </button>
        </div>
        <div className="localCaptionBox">
          <div className="localCaptionHeader">
            <Sparkles size={13} />
            <span>Offline AI Captions (No API)</span>
          </div>
          <div className="localCaptionRow">
            <select
              aria-label="Caption language"
              value={aiLang}
              disabled={aiBusy}
              onChange={(e) => setAiLang(e.target.value)}
            >
              <option value="auto">Auto-Detect</option>
              <option value="en">English</option>
              <option value="zh">中文 (Chinese)</option>
              <option value="ja">日本語</option>
              <option value="ko">한국어</option>
            </select>
            <select
              aria-label="Whisper model"
              value={aiModel}
              disabled={aiBusy}
              onChange={(e) => setAiModel(e.target.value)}
            >
              <option value="large-v3-turbo">Turbo (~574MB)</option>
              <option value="small">Small (~466MB)</option>
            </select>
          </div>
          {aiBusy ? (
            <>
              <div className="localCaptionProgress">
                <div
                  className="localCaptionBar"
                  style={{ width: `${Math.max(4, aiProgress?.percent || 0)}%` }}
                />
              </div>
              <div className="localCaptionStatusRow">
                <span>{aiProgress?.message || "Working locally…"}</span>
                <button
                  type="button"
                  className="localCaptionCancel"
                  onClick={() => void cancelAiCaptions()}
                >
                  Cancel
                </button>
              </div>
            </>
          ) : (
            <button
              type="button"
              className="movieSubBtn wide"
              disabled={!!movie.offlineDrive || !!m.downloading}
              onClick={() => void generateAiCaptions()}
            >
              <Sparkles size={14} />
              Generate Captions (Local GPU)
            </button>
          )}
        </div>
        <p className="movieSubHint">Zero-key multi-source · Local whisper.cpp Metal GPU</p>
        {(importMsg || status) && (
          <p className="trackStatus" role="status">
            {importMsg || status}
          </p>
        )}
      </div>

      <div className="movieGroupWrap">
        <GroupMembershipControl itemId={movie.id} scope="movies" />
      </div>

      <button
        type="button"
        className="movieFileFooter"
        title="Click to copy full file path"
        onClick={() => {
          void navigator.clipboard.writeText(m.filePath).then(() => {
            setCopiedPath(true);
            setTimeout(() => setCopiedPath(false), 1800);
          });
        }}
      >
        <span className="truncate">{fileName}</span>
        {copiedPath ? <Check size={12} /> : <Copy size={12} />}
      </button>
    </div>
  );
}
