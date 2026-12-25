import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  ArrowLeft,
  Camera,
  Check,
  Gamepad2,
  Music2,
  Pause,
  Play,
  SkipForward,
  Subtitles,
  Volume2,
  X,
} from "lucide-react";
import { useT } from "./i18n";
import { usePrefs } from "./runtime";
import "./overlay.css";

type SubtitleTrackInfo = {
  id?: number | null;
  label: string;
  lang: string;
  selected: boolean;
  sidecarPath?: string | null;
};

type OverlayState = {
  mode: "game" | "media";
  visible: boolean;
  media?: {
    id: string;
    title: string;
    year?: string | null;
    overview?: string | null;
    positionSecs: number;
    durationSecs: number;
    subtitles: SubtitleTrackInfo[];
  } | null;
  game?: {
    id: string;
    title: string;
    kind: string;
    bottleName?: string | null;
    startedAtUnix?: number | null;
    backendSummary?: string | null;
  } | null;
};

type AudioOutput = { id: number; name: string; active: boolean };
type ControllerInfo = { name: string; battery?: number | null };
type SpotifyState = {
  running: boolean;
  isPlaying: boolean;
  title?: string;
  artist?: string;
};

function fmtTime(secs: number) {
  if (!Number.isFinite(secs) || secs <= 0) return "0:00";
  const s = Math.floor(secs);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  return h > 0
    ? `${h}:${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`
    : `${m}:${String(r).padStart(2, "0")}`;
}

export function OverlayApp() {
  const { t } = useT();
  const customCrossover = usePrefs((p) => p.custom);
  const [state, setState] = useState<OverlayState | null>(null);
  const [volume, setVolume] = useState(50);
  const [outputs, setOutputs] = useState<AudioOutput[]>([]);
  const [pads, setPads] = useState<ControllerInfo[]>([]);
  const [spotify, setSpotify] = useState<SpotifyState | null>(null);
  const [shotMsg, setShotMsg] = useState("");
  const [confirmKill, setConfirmKill] = useState(false);

  useEffect(() => {
    document.documentElement.classList.add("atrium-overlay-root");
    document.body.classList.add("atrium-overlay-root");
    void invoke<OverlayState | null>("get_overlay_state")
      .then((s) => s && setState(s))
      .catch(() => {});
    const unlisten = listen<OverlayState>("overlay-state", (e) => {
      setState(e.payload);
      setConfirmKill(false);
      setShotMsg("");
    });
    return () => {
      document.documentElement.classList.remove("atrium-overlay-root");
      document.body.classList.remove("atrium-overlay-root");
      void unlisten.then((stop) => stop());
    };
  }, []);

  useEffect(() => {
    if (!state?.visible || state.mode !== "game") return;
    void invoke<number>("get_system_volume")
      .then(setVolume)
      .catch(() => {});
    void invoke<AudioOutput[]>("audio_outputs")
      .then(setOutputs)
      .catch(() => {});
    void invoke<ControllerInfo[]>("controllers")
      .then(setPads)
      .catch(() => {});
    void invoke<SpotifyState>("get_spotify_state")
      .then(setSpotify)
      .catch(() => {});
  }, [state?.visible, state?.mode]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (!state?.visible) return;
      if (state.mode === "media" && (e.key === "Escape" || e.key === " ")) {
        e.preventDefault();
        void invoke("media_overlay_resume");
      } else if (state.mode === "game" && e.key === "Escape") {
        e.preventDefault();
        void invoke("hide_overlay", {
          refocusGameId: state.game?.id || null,
        });
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [state]);

  if (!state || !state.visible) return null;

  if (state.mode === "media" && state.media) {
    const m = state.media;
    const pct =
      m.durationSecs > 1
        ? Math.min(100, Math.max(0, (m.positionSecs / m.durationSecs) * 100))
        : 0;
    const anySelected = m.subtitles.some((s) => s.selected);
    return (
      <div className="ovMediaBackdrop">
        <div className="ovMediaCard">
          <div className="ovEyebrow">
            <Pause size={12} />
            <span>{t("overlay.paused")}</span>
          </div>
          <h1>{m.title}</h1>
          <div className="ovMeta">
            {m.year && <span>{m.year}</span>}
            <span>
              {fmtTime(m.positionSecs)}
              {m.durationSecs > 1 ? ` / ${fmtTime(m.durationSecs)}` : ""}
            </span>
          </div>
          {m.durationSecs > 1 && (
            <div className="ovProgressTrack">
              <div className="ovProgressFill" style={{ width: `${pct}%` }} />
            </div>
          )}
          {m.overview && <p className="ovOverview">{m.overview}</p>}

          <div className="ovSubSection">
            <div className="ovSubTitle">
              <Subtitles size={13} />
              <span>{t("overlay.subtitles")}</span>
            </div>
            <div className="ovSubRow">
              <button
                className={"ovChip" + (!anySelected ? " active" : "")}
                onClick={() => {
                  void invoke<SubtitleTrackInfo[]>("media_overlay_set_subtitle", {
                    sid: null,
                    sidecarPath: null,
                  }).then((tracks) =>
                    setState((prev) =>
                      prev?.media
                        ? { ...prev, media: { ...prev.media, subtitles: tracks } }
                        : prev,
                    ),
                  );
                }}
              >
                {t("overlay.subOff")}
              </button>
              {m.subtitles.map((sub, i) => (
                <button
                  key={`${sub.id ?? "ext"}-${sub.sidecarPath ?? i}`}
                  className={"ovChip" + (sub.selected ? " active" : "")}
                  onClick={() => {
                    void invoke<SubtitleTrackInfo[]>(
                      "media_overlay_set_subtitle",
                      {
                        sid: sub.id ?? null,
                        sidecarPath: sub.id ? null : sub.sidecarPath ?? null,
                      },
                    ).then((tracks) =>
                      setState((prev) =>
                        prev?.media
                          ? {
                              ...prev,
                              media: { ...prev.media, subtitles: tracks },
                            }
                          : prev,
                      ),
                    );
                  }}
                >
                  {sub.selected && <Check size={12} />}
                  {sub.label}
                </button>
              ))}
            </div>
          </div>

          <div className="ovMediaActions">
            <button
              className="ovPrimary"
              onClick={() => void invoke("media_overlay_resume")}
            >
              <Play size={16} fill="currentColor" />
              {t("overlay.resume")}
            </button>
            <button
              className="ovGlass"
              onClick={() => void invoke("media_overlay_quit_to_atrium")}
            >
              <ArrowLeft size={16} />
              {t("overlay.backToAtrium")}
            </button>
          </div>
        </div>
      </div>
    );
  }

  const g = state.game;
  const elapsedMins =
    g?.startedAtUnix
      ? Math.max(0, Math.floor((Date.now() / 1000 - g.startedAtUnix) / 60))
      : 0;

  return (
    <div
      className="ovGameBackdrop"
      onClick={() =>
        void invoke("hide_overlay", { refocusGameId: g?.id || null })
      }
    >
      <aside className="ovGameDrawer" onClick={(e) => e.stopPropagation()}>
        <div className="ovDrawerTop">
          <div>
            <div className="ovEyebrow">
              {g ? (
                <>
                  <span className="ovLiveDot" />
                  <span>
                    {t("hero.playing")}
                    {elapsedMins >= 1 ? ` · ${elapsedMins}m` : ""}
                  </span>
                </>
              ) : (
                <span>{t("overlay.quickMenu")}</span>
              )}
            </div>
            <h2>{g ? g.title : "Atrium"}</h2>
            {g?.backendSummary && (
              <span className="ovBackendPill">{g.backendSummary}</span>
            )}
          </div>
          <button
            className="ovCloseBtn"
            aria-label={t("modal.close")}
            onClick={() =>
              void invoke("hide_overlay", { refocusGameId: g?.id || null })
            }
          >
            <X size={18} />
          </button>
        </div>

        <div className="ovActionStack">
          <button
            className="ovPrimary ovWide"
            onClick={() =>
              void invoke("hide_overlay", { refocusGameId: g?.id || null })
            }
          >
            <Play size={15} fill="currentColor" />
            {g ? t("overlay.resumeGame") : t("modal.close")}
          </button>
          <button
            className="ovGlass ovWide"
            onClick={() =>
              void invoke("overlay_return_to_atrium", { kind: "game" })
            }
          >
            <ArrowLeft size={15} />
            {t("overlay.backToAtrium")}
          </button>
          {g &&
            (confirmKill ? (
              <div className="ovConfirmKill">
                <p>{t("modal.forceQuitBody")}</p>
                <div className="ovConfirmRow">
                  <button
                    className="ovGlass"
                    onClick={() => setConfirmKill(false)}
                  >
                    {t("modal.cancel")}
                  </button>
                  <button
                    className="ovDanger"
                    onClick={() => {
                      void invoke("stop_active_game", {
                        id: g.id,
                        custom: customCrossover,
                      }).finally(() =>
                        void invoke("overlay_return_to_atrium", {
                          kind: "game",
                        }),
                      );
                    }}
                  >
                    {t("hero.forceQuit")}
                  </button>
                </div>
              </div>
            ) : (
              <button
                className="ovDangerGhost ovWide"
                onClick={() => setConfirmKill(true)}
              >
                {t("hero.forceQuit")}
              </button>
            ))}
        </div>

        <div className="ovSection">
          <div className="ovSectionHead">
            <Volume2 size={14} />
            <span>{t("overlay.volume")}</span>
            <strong>{volume}%</strong>
          </div>
          <input
            type="range"
            min={0}
            max={100}
            value={volume}
            onChange={(e) => {
              const v = Number(e.target.value);
              setVolume(v);
              void invoke("set_system_volume", { level: v });
            }}
          />
        </div>

        {outputs.length > 0 && (
          <div className="ovSection">
            <div className="ovSectionHead">
              <span>{t("overlay.audioOutput")}</span>
            </div>
            <div className="ovChipCol">
              {outputs.slice(0, 4).map((out) => (
                <button
                  key={out.id}
                  className={"ovOutputBtn" + (out.active ? " active" : "")}
                  onClick={() =>
                    void invoke<AudioOutput[]>("audio_outputs", {
                      select: out.id,
                    }).then(setOutputs)
                  }
                >
                  <span className="truncate">{out.name}</span>
                  {out.active && <Check size={13} />}
                </button>
              ))}
            </div>
          </div>
        )}

        {spotify?.running && (
          <div className="ovSection">
            <div className="ovSectionHead">
              <Music2 size={14} />
              <span>Spotify</span>
            </div>
            <div className="ovSpotifyRow">
              <div className="ovSpotifyMeta">
                <strong>{spotify.title || "Spotify"}</strong>
                {spotify.artist && <small>{spotify.artist}</small>}
              </div>
              <button
                className="ovIconBtn"
                onClick={() =>
                  void invoke("spotify_control", { action: "play_pause" }).then(
                    () =>
                      invoke<SpotifyState>("get_spotify_state").then(
                        setSpotify,
                      ),
                  )
                }
              >
                {spotify.isPlaying ? <Pause size={14} /> : <Play size={14} />}
              </button>
              <button
                className="ovIconBtn"
                onClick={() =>
                  void invoke("spotify_control", { action: "next" }).then(() =>
                    invoke<SpotifyState>("get_spotify_state").then(setSpotify),
                  )
                }
              >
                <SkipForward size={14} />
              </button>
            </div>
          </div>
        )}

        <div className="ovFooterRow">
          <button
            className="ovGlass"
            onClick={() =>
              void invoke<string>("take_game_screenshot")
                .then(() => setShotMsg(t("overlay.screenshotSaved")))
                .catch((e) => setShotMsg(String(e)))
            }
          >
            <Camera size={14} />
            {t("overlay.screenshot")}
          </button>
          {pads.length > 0 && (
            <span className="ovPadBadge">
              <Gamepad2 size={13} />
              {pads[0].battery !== null && pads[0].battery !== undefined
                ? `${pads[0].battery}%`
                : "Connected"}
            </span>
          )}
        </div>
        {shotMsg && <p className="ovStatus">{shotMsg}</p>}
      </aside>
    </div>
  );
}
