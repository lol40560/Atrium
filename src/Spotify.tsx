import { useState, useEffect } from "react";
import {
  Music2,
  SkipBack,
  SkipForward,
  Play,
  Pause,
  Volume2,
  X,
} from "lucide-react";
import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "framer-motion";
import { EASE } from "./Motion";
import { set, message, usePrefs } from "./runtime";
import { accent } from "./Artwork";
const preview = {
  isRunning: true,
  isPlaying: true,
  trackName: "Night Transit",
  artist: "Atrium Sessions",
  album: "After Hours",
  positionSecs: 38,
  durationSecs: 226,
  volume: 42,
  artworkUrl: "/night-transit.svg",
};
type Track = typeof preview;
const focused = () => document.hasFocus() && !document.hidden;
const queryKey = (mock: boolean) => ["spotify", mock];
function usePlayer(mock: boolean, poll: boolean) {
  const [active, focus] = useState(focused);
  useEffect(() => {
    if (!poll) return;
    const sync = () => focus(focused());
    window.addEventListener("focus", sync);
    window.addEventListener("blur", sync);
    document.addEventListener("visibilitychange", sync);
    return () => {
      window.removeEventListener("focus", sync);
      window.removeEventListener("blur", sync);
      document.removeEventListener("visibilitychange", sync);
    };
  }, [poll]);
  return useQuery({
    queryKey: queryKey(mock),
    enabled: mock || active,
    queryFn: () => (mock ? preview : invoke<Track>("get_spotify_state")),
    staleTime: mock ? Infinity : 0,
    refetchInterval: (q) =>
      poll && !mock && active && !q.state.error && q.state.data?.isRunning
        ? 1500
        : false,
  });
}
function Cover({ track }: { track: Track }) {
  const [tone, color] = useState("#386657"),
    [bad, failed] = useState("");
  const source = track.artworkUrl;
  const { data: url } = useQuery({
    queryKey: ["cover", source],
    staleTime: Infinity,
    enabled: !!source,
    queryFn: async () => {
      if (source === preview.artworkUrl) return source;
      const path = await invoke<string | null>("album_cover", { source });
      return path ? convertFileSrc(path) : null;
    },
  });
  return (
    <span className="cover" style={{ backgroundColor: tone, color: tone }}>
      {url && bad !== url ? (
        <img
          alt=""
          src={url}
          crossOrigin="anonymous"
          onLoad={(e) => color(accent(e.currentTarget))}
          onError={() => failed(url)}
        />
      ) : (
        <Music2 />
      )}
    </span>
  );
}
export function MusicPill({ mock, open }: { mock: boolean; open: () => void }) {
  const { data: t, error } = usePlayer(mock, true);
  return (
    <button
      className="glass now"
      aria-label="Spotify"
      title="Spotify  ⌘ M"
      onClick={open}
    >
      {t?.trackName && !error ? (
        <>
          <Cover track={t} />
          <AnimatePresence initial={false}>
            {t.isPlaying && (
              <motion.span
                key="eq"
                className="bars"
                aria-hidden="true"
                initial={{ opacity: 0, width: 0 }}
                animate={{ opacity: 1, width: "auto" }}
                exit={{ opacity: 0, width: 0 }}
                transition={{ duration: 0.22, ease: EASE }}
                style={{ overflow: "hidden" }}
              >
                <span className="eqBar" aria-hidden="true" />
                <span className="eqBar" aria-hidden="true" />
                <span className="eqBar" aria-hidden="true" />
                <span className="eqBar" aria-hidden="true" />
              </motion.span>
            )}
          </AnimatePresence>
          <AnimatePresence mode="wait" initial={false}>
            <motion.span
              key={t.trackName}
              className="truncate"
              initial={{ opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={{ duration: 0.18, ease: EASE }}
            >
              {t.trackName}
            </motion.span>
          </AnimatePresence>
        </>
      ) : (
        <Music2 size={16} />
      )}
    </button>
  );
}
function Slider({
  title,
  value,
  max,
  commit,
}: {
  title: string;
  value: number;
  max: number;
  commit: (n: number) => void;
}) {
  const [draft, change] = useState<number>();
  function end(n: number) {
    if (draft !== undefined) {
      commit(n);
      change(undefined);
    }
  }
  return (
    <input
      aria-label={title}
      type="range"
      min={0}
      max={max}
      value={draft ?? value}
      disabled={!max}
      onChange={(e) => change(e.target.valueAsNumber)}
      onPointerUp={(e) => end(e.currentTarget.valueAsNumber)}
      onKeyDown={(e) => {
        if (!e.isTrusted && ["ArrowRight", "ArrowLeft"].includes(e.key)) {
          e.preventDefault();
          commit(
            Math.min(
              max,
              Math.max(
                0,
                value +
                  (e.key === "ArrowRight" ? 1 : -1) *
                    (title === "Volume" ? 2 : 5),
              ),
            ),
          );
        }
      }}
      onKeyUp={(e) => end(e.currentTarget.valueAsNumber)}
      onBlur={(e) => end(e.currentTarget.valueAsNumber)}
      onPointerCancel={() => change(undefined)}
    />
  );
}
function clock(n: number) {
  return Math.floor(n / 60) + ":" + String(Math.floor(n % 60)).padStart(2, "0");
}
export function SpotifyDrawer({ mock }: { mock: boolean }) {
  const { data: t, error, refetch } = usePlayer(mock, false);
  const client = useQueryClient(),
    group = mock ? "demo" : "live";
  const pins = usePrefs((p) => p.playlists[group]) || [];
  const [status, report] = useState(""),
    [uri, link] = useState(""),
    [name, title] = useState("");
  const [asking, setAsking] = useState(false);
  const [connectionError, setConnectionError] = useState("");
  const reason = error ? message(error) : "";
  const denied =
    reason === "SPOTIFY_DENIED" || connectionError === "SPOTIFY_DENIED";
  const connectNeeded =
    reason === "SPOTIFY_CONSENT" || denied || (!error && t && !t.isRunning);
  async function connect() {
    if (mock || asking) return;
    setAsking(true);
    setConnectionError("");
    try {
      await invoke("request_spotify_access");
      await refetch();
    } catch (e) {
      setConnectionError(message(e));
      await refetch();
    } finally {
      setAsking(false);
    }
  }
  function save(items: typeof pins) {
    set((p) => ({ playlists: { ...p.playlists, [group]: items } }));
  }
  async function control(action: string, value?: number, uri?: string) {
    report("");
    if (mock && t) {
      const titles = ["Night Transit", "Still Water", "Daybreak"];
      const index = titles.indexOf(t.trackName);
      const next = ["next", "previous"].includes(action);
      client.setQueryData(queryKey(mock), {
        ...t,
        isPlaying: action === "play_pause" ? !t.isPlaying : t.isPlaying,
        positionSecs: action === "seek" ? value : next ? 0 : t.positionSecs,
        volume: action === "set_volume" ? value : t.volume,
        trackName: next
          ? titles[(index + (action === "next" ? 1 : 2)) % 3]
          : t.trackName,
      });
      if (uri) report("Preview · Playlist selected");
      return;
    }
    try {
      await invoke("spotify_control", { action, value, uri });
      if (focused()) void refetch();
    } catch (e) {
      report(message(e));
    }
  }
  return (
    <div className="player">
      {mock && <p>Preview controls · No audio</p>}
      {asking ? (
        <p role="status">Waiting for macOS permission…</p>
      ) : connectNeeded ? (
        <>
          <p>
            {denied
              ? "macOS blocked access. In Automation, allow Atrium to control Spotify, then retry."
              : "Atrium needs permission to read the current track and control playback. Connect to open Spotify and request access from macOS."}
          </p>
          {denied && (
            <button
              className="wide primary"
              onClick={() => void control("automation_settings")}
            >
              Open Automation Settings
            </button>
          )}
          <button
            className={denied ? "wide" : "wide primary"}
            onClick={() => void connect()}
          >
            {denied ? "Retry connection" : "Connect Spotify"}
          </button>
          {connectionError && !connectionError.startsWith("SPOTIFY_") && (
            <p role="alert">{connectionError}</p>
          )}
        </>
      ) : error ? (
        <>
          <p role="alert">{message(error)}</p>
          <button className="wide" onClick={() => void refetch()}>
            Try again
          </button>
        </>
      ) : t?.isRunning ? (
        <>
          <Cover track={t} />
          <h2>{t.trackName || "Nothing playing"}</h2>
          <p>{[t.artist, t.album].filter(Boolean).join(" · ")}</p>
          <Slider
            title="Seek"
            value={t.positionSecs}
            max={t.durationSecs}
            commit={(n) => void control("seek", n)}
          />
          <div className="times">
            <span>{clock(t.positionSecs)}</span>
            {clock(t.durationSecs)}
          </div>
          <div className="transport">
            <button
              aria-label="Previous"
              onClick={() => void control("previous")}
            >
              <SkipBack fill="currentColor" />
            </button>
            <button
              className="primary"
              aria-label={t.isPlaying ? "Pause" : "Play"}
              onClick={() => void control("play_pause")}
            >
              {t.isPlaying ? (
                <Pause fill="currentColor" />
              ) : (
                <Play fill="currentColor" />
              )}
            </button>
            <button aria-label="Next" onClick={() => void control("next")}>
              <SkipForward fill="currentColor" />
            </button>
          </div>
          <div className="volume">
            <Volume2 size={20} />
            <Slider
              title="Volume"
              value={t.volume}
              max={100}
              commit={(n) => void control("set_volume", n)}
            />
            {t.volume}
          </div>
        </>
      ) : (
        <p role="status">Checking Spotify…</p>
      )}
      <h3>Pinned Playlists</h3>
      {pins.map((p) => (
        <div key={p.uri} className="row">
          <button
            className="truncate"
            onClick={() => void control("open_uri", undefined, p.uri)}
          >
            {p.title}
          </button>
          <button
            aria-label={"Remove " + p.title}
            onClick={() => save(pins.filter((x) => x !== p))}
          >
            <X size={16} />
          </button>
        </div>
      ))}
      <form
        onSubmit={(e) => {
          e.preventDefault();
          const id = uri
            .trim()
            .match(
              /^(?:spotify:playlist:|https:\/\/open\.spotify\.com\/(?:intl-[\w-]+\/)?playlist\/)([a-zA-Z0-9]{1,64})\/?(?:[?#].*)?$/,
            )?.[1];
          if (!id) return report("Paste a Spotify playlist link or URI.");
          const canonical = "spotify:playlist:" + id;
          save([
            ...pins.filter((p) => p.uri !== canonical),
            {
              uri: canonical,
              title: name.trim() || "Playlist " + (pins.length + 1),
            },
          ]);
          link("");
          title("");
          report("");
        }}
      >
        <input
          aria-label="Playlist name"
          placeholder="Playlist name"
          value={name}
          onChange={(e) => title(e.target.value)}
        />
        <input
          aria-label="Spotify playlist link"
          placeholder="Paste a Spotify playlist link"
          required
          value={uri}
          onChange={(e) => link(e.target.value)}
        />
        <button className="wide">Pin playlist</button>
      </form>
      <p role="status">{status}</p>
    </div>
  );
}
