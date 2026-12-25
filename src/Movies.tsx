import { useState } from "react";
import { convertFileSrc, invoke, isTauri } from "@tauri-apps/api/core";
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
} from "lucide-react";
import { type Movie, samples, progress, connectTip } from "./library";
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
export function MovieInfo({ movie }: { movie: Movie }) {
  const m = movie.movieMeta;
  const mins = m.runtimeMinutes;
  const resume = progress(movie);
  return (
    <>
      <div className="movieFacts">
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
function choose(id: string, path: string) {
  set((p) => ({ tracks: { ...p.tracks, [id]: path } }));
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
}: {
  movie: Movie;
  play: () => void;
  pin: () => void;
  find: () => void;
  busy: boolean;
  status: string;
  settings: () => void;
  mock: boolean;
}) {
  const m = movie.movieMeta;
  const client = useQueryClient();
  const [importMsg, setImportMsg] = useState("");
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
  return (
    <div className="moviePanel">
      {movie.artwork.heroUrl && <img src={movie.artwork.heroUrl} alt="" />}
      <MovieInfo movie={movie} />
      <label>
        Subtitle track
        <select
          value={chosen(movie)}
          onChange={(e) => choose(movie.id, e.target.value)}
        >
          <option value="">Automatic · IINA</option>
          {embedded.map((sub) => (
            <option value={`sid:${sub.sid}`} key={`sid:${sub.sid}`}>
              Embedded · {sub.language}
              {sub.title ? ` (${sub.title})` : ""}
            </option>
          ))}
          {m.subtitlePaths.map((path, i) => (
            <option value={path} key={path}>
              {m.languages[i]} · {path.split("/").pop()}
            </option>
          ))}
        </select>
      </label>
      <button
        className="wide"
        disabled={busy || !!movie.offlineDrive || !!m.downloading}
        onClick={find}
      >
        <Search size={17} />
        {busy ? "Searching…" : "Auto-Find Subtitles"}
      </button>
      <button
        className="wide"
        disabled={!!movie.offlineDrive || !!m.downloading}
        onClick={() => void importSub()}
      >
        <Subtitles size={17} />
        Import Subtitle (.srt / .ass)
      </button>
      <p className="mt-3">Zero-key multi-source · zh-TW → zh-CN → English</p>
      {(importMsg || status) && (
        <p className="trackStatus" role="status">
          {importMsg || status}
        </p>
      )}
      {m.downloading ? (
        <div className="steamStatusPill wide" role="status">
          Downloading…
        </div>
      ) : (
        <button
          className="wide primary"
          title={connectTip(movie)}
          disabled={!!movie.offlineDrive}
          onClick={play}
        >
          <Play size={16} fill="currentColor" />
          {progress(movie) ? "Resume" : mock ? "Preview" : "Play in IINA"}
        </button>
      )}
      <button className="wide" onClick={pin}>
        <Pin size={16} />
        {movie.pinned ? "Unpin from Home" : "Pin to Home"}
      </button>
      {!mock && (
        <button className="wide" onClick={settings}>
          Movie settings
        </button>
      )}
      <p className="mt-5">{m.filePath}</p>
    </div>
  );
}
