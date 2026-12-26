import { useEffect, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import {
  Check,
  ChevronDown,
  Copy,
  Download,
  Globe,
  MonitorPlay,
  Play,
  Power,
  Radio,
  Smartphone,
  Users,
  UserX,
  Wifi,
} from "lucide-react";
import { formatEpisodeCode, type Movie } from "./library";
import { chosen } from "./Movies";
import { message, usePrefs } from "./runtime";
import { useT } from "./i18n";

export type StreamQuality = "original" | "1080p" | "720p" | "480p";
export type SessionMode = "personal" | "party";

export interface ShareCapabilities {
  hasFfmpeg: boolean;
  hasFfprobe: boolean;
  hasCloudflared: boolean;
  hasTailscale: boolean;
  tailscaleHost?: string | null;
  lanIp?: string | null;
}

export interface QrCodeDto {
  size: number;
  path: string;
}

export interface SharePeer {
  id: string;
  name: string;
  isHost: boolean;
  rttMs: number;
  driftMs: number;
  buffering: boolean;
}

export interface ShareSubtitleDto {
  id: string;
  label: string;
  lang: string;
  sourceKind: string;
  isDefault: boolean;
}

export interface ShareStatus {
  active: boolean;
  sessionMode: SessionMode;
  movieId: string;
  title: string;
  episodeLabel?: string | null;
  year?: string | null;
  token: string;
  port: number;
  lanUrl: string;
  lanQr: QrCodeDto;
  remoteUrl?: string | null;
  remoteQr?: QrCodeDto | null;
  remoteLoading: boolean;
  remoteError?: string | null;
  tailscaleUrl?: string | null;
  tailscaleQr?: QrCodeDto | null;
  mode: "direct" | "hls";
  quality: StreamQuality;
  engineLabel: string;
  displayLabel: string;
  hostOnlyControl: boolean;
  waitForBuffer: boolean;
  pin?: string | null;
  syncWithIina: boolean;
  iinaActive: boolean;
  subtitles: ShareSubtitleDto[];
  defaultSubtitleId?: string | null;
  skippedBitmapSubs: number;
  peers: SharePeer[];
  durationSecs: number;
}

function QrSvg({ qr }: { qr?: QrCodeDto | null }) {
  if (!qr || !qr.path || !qr.size) return null;
  return (
    <div className="shareQrBox" aria-label="QR Code">
      <svg viewBox={`0 0 ${qr.size} ${qr.size}`} shapeRendering="crispEdges">
        <rect width={qr.size} height={qr.size} fill="#F5F7FA" />
        <path d={qr.path} fill="#08090C" />
      </svg>
    </div>
  );
}

function makeMockStatus(movie: Movie, mode: SessionMode = "personal"): ShareStatus {
  const ep = formatEpisodeCode(movie.movieMeta.season, movie.movieMeta.episode);
  const epLabel = ep
    ? movie.movieMeta.episodeTitle
      ? `${ep} · ${movie.movieMeta.episodeTitle}`
      : ep
    : null;
  return {
    active: true,
    sessionMode: mode,
    movieId: movie.id,
    title: movie.title,
    episodeLabel: epLabel,
    year: movie.movieMeta.year,
    token: "demo98a7f6c5",
    port: 48210,
    lanUrl: "http://192.168.0.250:48210/w/demo98a7f6c5",
    lanQr: {
      size: 11,
      path: "M1,1h3v3h-3zM7,1h3v3h-3zM1,7h3v3h-3zM5,5h1v1h-1zM7,7h1v1h-1zM9,9h1v1h-1zM5,2h1v2h-1zM2,5h2v1h-2zM8,5h2v1h-2z",
    },
    remoteUrl: null,
    remoteQr: null,
    remoteLoading: false,
    remoteError: null,
    tailscaleUrl: null,
    mode: "hls",
    quality: "1080p",
    engineLabel: "HLS · VideoToolbox (1080p)",
    displayLabel: "1080p Stream",
    hostOnlyControl: false,
    waitForBuffer: true,
    pin: null,
    syncWithIina: true,
    iinaActive: false,
    subtitles: [
      {
        id: "sidecar-0",
        label: "zh-TW · Arrival.zh-TW.srt",
        lang: "zh-TW",
        sourceKind: "sidecar",
        isDefault: true,
      },
      {
        id: "sidecar-1",
        label: "en · Arrival.en.ass",
        lang: "en",
        sourceKind: "sidecar",
        isDefault: false,
      },
    ],
    defaultSubtitleId: "sidecar-0",
    skippedBitmapSubs: 0,
    peers: [
      { id: "p1", name: "Host", isHost: true, rttMs: 4, driftMs: 0, buffering: false },
      { id: "p2", name: "iPhone", isHost: false, rttMs: 18, driftMs: 12, buffering: false },
    ],
    durationSecs: (movie.movieMeta.runtimeMinutes || 110) * 60,
  };
}

export function ShareModal({
  movie,
  status,
  onStatus,
  mock,
  close,
}: {
  movie?: Movie;
  status: ShareStatus | null;
  onStatus: (next: ShareStatus | null) => void;
  mock: boolean;
  close: () => void;
}) {
  const { t } = useT();
  const prefs = usePrefs();
  const [netMode, setNetMode] = useState<"lan" | "remote">("lan");
  const [caps, setCaps] = useState<ShareCapabilities | null>(null);
  const [busy, setBusy] = useState(false);
  const [installingCf, setInstallingCf] = useState(false);
  const [copied, setCopied] = useState(false);
  const [pinDraft, setPinDraft] = useState(status?.pin || "");
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [confirmSwitch, setConfirmSwitch] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    setPinDraft(status?.pin || "");
  }, [status?.pin]);

  useEffect(() => {
    if (mock || !isTauri()) {
      setCaps({
        hasFfmpeg: true,
        hasFfprobe: true,
        hasCloudflared: true,
        hasTailscale: false,
        lanIp: "192.168.0.250",
      });
      return;
    }
    void invoke<ShareCapabilities>("share_capabilities")
      .then(setCaps)
      .catch(() => {});
  }, [mock]);

  async function startForMovie(target: Movie, mode: SessionMode = "personal") {
    if (mock || !isTauri()) {
      onStatus(makeMockStatus(target, mode));
      setConfirmSwitch(false);
      return;
    }
    setBusy(true);
    setError("");
    const picked = chosen(target);
    const isEmbedded = picked.startsWith("sid:");
    try {
      const res = await invoke<ShareStatus>("share_start", {
        args: {
          movieId: target.id,
          sessionMode: mode,
          quality: "original",
          hostOnlyControl: false,
          waitForBuffer: true,
          syncWithIina: true,
          preferredSubtitle: isEmbedded || !picked ? null : picked,
          preferredSid: isEmbedded ? Number(picked.slice(4)) : null,
        },
      });
      onStatus(res);
      setConfirmSwitch(false);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    if (!movie) return;
    if (status?.active) {
      if (status.movieId !== movie.id) {
        // Protect active stream instead of silently killing it.
        setConfirmSwitch(true);
      } else {
        setConfirmSwitch(false);
      }
      return;
    }
    void startForMovie(movie, "personal");
  }, [movie?.id, mock]);

  async function updateOpts(patch: Record<string, unknown>) {
    if (!status) return;
    setError("");
    if (mock || !isTauri()) {
      onStatus({
        ...status,
        ...(patch.sessionMode ? { sessionMode: patch.sessionMode as SessionMode } : {}),
        ...(patch.quality
          ? {
              quality: patch.quality as StreamQuality,
              displayLabel:
                patch.quality === "original"
                  ? "Original Stream"
                  : `${patch.quality} Stream`,
            }
          : {}),
        ...(typeof patch.hostOnlyControl === "boolean"
          ? { hostOnlyControl: patch.hostOnlyControl }
          : {}),
        ...(typeof patch.waitForBuffer === "boolean"
          ? { waitForBuffer: patch.waitForBuffer }
          : {}),
        ...(typeof patch.syncWithIina === "boolean"
          ? { syncWithIina: patch.syncWithIina }
          : {}),
        ...(patch.defaultSubtitleId !== undefined
          ? { defaultSubtitleId: String(patch.defaultSubtitleId || "") || null }
          : {}),
        ...(patch.clearPin ? { pin: null } : patch.pin ? { pin: String(patch.pin) } : {}),
      });
      return;
    }
    try {
      const next = await invoke<ShareStatus>("share_update_options", { args: patch });
      onStatus(next);
    } catch (e) {
      setError(message(e));
    }
  }

  async function switchNet(mode: "lan" | "remote") {
    setNetMode(mode);
    setError("");
    if (!status || mode === "lan") return;
    if (mock || !isTauri()) {
      onStatus({
        ...status,
        quality: status.quality === "original" ? "720p" : status.quality,
        displayLabel:
          status.quality === "original" ? "720p Smooth" : status.displayLabel,
        remoteUrl: "https://cinema-night-demo.trycloudflare.com/w/demo98a7f6c5",
        remoteQr: status.lanQr,
        remoteLoading: false,
      });
      return;
    }
    if (!caps?.hasCloudflared || status.remoteUrl || status.remoteLoading) return;
    try {
      // Backend atomically drops Original -> 1080p before spawning tunnel (no race).
      const next = await invoke<ShareStatus>("share_toggle_tunnel", { enable: true });
      onStatus(next);
    } catch (e) {
      setError(message(e));
    }
  }

  async function installCloudflared() {
    setInstallingCf(true);
    setError("");
    try {
      await invoke<string>("share_install_cloudflared");
      const fresh = await invoke<ShareCapabilities>("share_capabilities");
      setCaps(fresh);
      if (status) {
        const next = await invoke<ShareStatus>("share_toggle_tunnel", { enable: true });
        onStatus(next);
      }
    } catch (e) {
      setError(message(e));
    } finally {
      setInstallingCf(false);
    }
  }

  async function copyUrl(url: string) {
    try {
      await navigator.clipboard.writeText(url);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      setError("Could not copy link.");
    }
  }

  async function launchIina() {
    if (!status) return;
    setError("");
    if (mock || !isTauri()) {
      onStatus({ ...status, iinaActive: true, syncWithIina: true });
      return;
    }
    const targetMovie = movie && movie.id === status.movieId ? movie : undefined;
    const picked = targetMovie ? chosen(targetMovie) : "";
    const isEmbedded = picked.startsWith("sid:");
    try {
      await invoke("share_launch_host_iina", {
        customIina: prefs.iina,
        config: prefs.watchConfig,
        subtitle: isEmbedded || !picked ? null : picked,
        embeddedSid: isEmbedded ? Number(picked.slice(4)) : null,
      });
    } catch (e) {
      setError(message(e));
    }
  }

  async function openBrowser() {
    if (mock || !isTauri()) return;
    try {
      await invoke("share_open_in_browser");
    } catch (e) {
      setError(message(e));
    }
  }

  async function stopRoom() {
    if (mock || !isTauri()) {
      onStatus(null);
      close();
      return;
    }
    try {
      await invoke("share_stop");
      onStatus(null);
      close();
    } catch (e) {
      setError(message(e));
    }
  }

  async function kickPeer(peerId: string) {
    if (mock || !isTauri() || !status) return;
    try {
      await invoke("share_kick_peer", { peerId });
    } catch {}
  }

  const isPersonal = (status?.sessionMode || "personal") === "personal";
  const activeUrl =
    netMode === "remote" ? status?.remoteUrl || "" : status?.lanUrl || "";
  const activeQr = netMode === "remote" ? status?.remoteQr : status?.lanQr;

  return (
    <div className="shareModal">
      {busy && !status && <p className="shareHint">{t("share.starting")}</p>}
      {error && (
        <p className="shareWarn" role="alert">
          {error}
        </p>
      )}

      {confirmSwitch && status && movie && (
        <div className="shareSwitchPrompt" role="dialog">
          <p>
            {t("share.switchPrompt", {
              current: status.title,
              next: movie.title,
            })}
          </p>
          <div className="shareHostActions">
            <button
              className="primary"
              disabled={busy}
              onClick={() => void startForMovie(movie, status.sessionMode)}
            >
              {t("share.switchNow")}
            </button>
            <button onClick={() => setConfirmSwitch(false)}>
              {t("share.keepCurrent")}
            </button>
          </div>
        </div>
      )}

      {status && (
        <>
          <div className="shareModeSwitch" role="tablist" aria-label="Streaming mode">
            <button
              role="tab"
              aria-selected={isPersonal}
              onClick={() => void updateOpts({ sessionMode: "personal" })}
            >
              <Smartphone size={15} />
              {t("share.modePersonal")}
            </button>
            <button
              role="tab"
              aria-selected={!isPersonal}
              onClick={() => void updateOpts({ sessionMode: "party" })}
            >
              <Users size={15} />
              {t("share.modeParty")}
            </button>
          </div>

          <div className="shareHeroMeta">
            <div className="shareTitleWrap">
              <strong>{status.title}</strong>
              {status.episodeLabel && (
                <span className="shareEpisode">{status.episodeLabel}</span>
              )}
            </div>
            <span className="shareEnginePill" title={status.engineLabel}>
              {status.displayLabel}
            </span>
          </div>

          {caps !== null && !caps.hasFfmpeg && (
            <p className="shareWarn">{t("share.noFfmpegWarn")}</p>
          )}

          <div className="shareNetSwitch" role="group" aria-label="Network mode">
            <button
              aria-pressed={netMode === "lan"}
              onClick={() => void switchNet("lan")}
            >
              <Wifi size={15} />
              {t("share.sameWifi")}
            </button>
            <button
              aria-pressed={netMode === "remote"}
              onClick={() => void switchNet("remote")}
            >
              <Globe size={15} />
              {t("share.remoteFriends")}
            </button>
          </div>

          <div className="shareQrCard">
            {netMode === "remote" && caps !== null && !caps.hasCloudflared && !mock ? (
              <>
                <p className="shareHint">{t("share.cfMissingHint")}</p>
                <button
                  className="wide primary"
                  disabled={installingCf}
                  onClick={() => void installCloudflared()}
                >
                  <Download size={16} />
                  {installingCf ? t("share.cfInstalling") : t("share.cfInstallBtn")}
                </button>
              </>
            ) : netMode === "remote" && status.remoteLoading ? (
              <p className="shareHint">{t("share.tunnelStarting")}</p>
            ) : activeUrl ? (
              <>
                <QrSvg qr={activeQr} />
                <div className="shareUrlRow">
                  <input
                    readOnly
                    value={activeUrl}
                    onFocus={(e) => e.currentTarget.select()}
                    aria-label="Share URL"
                  />
                  <button
                    className="shareCopyBtn"
                    onClick={() => void copyUrl(activeUrl)}
                  >
                    {copied ? <Check size={14} /> : <Copy size={14} />}
                    {copied ? t("share.copied") : t("share.copy")}
                  </button>
                </div>
                <p className="shareHint">
                  {netMode === "remote"
                    ? t("share.remoteHint")
                    : isPersonal
                      ? t("share.personalLanHint")
                      : t("share.lanHint")}
                </p>
              </>
            ) : (
              <p className="shareHint">{status.remoteError || t("share.tunnelIdle")}</p>
            )}
          </div>

          {status.tailscaleUrl && netMode === "remote" && (
            <div className="shareTailscaleBox">
              <span>{t("share.tailscaleDetected")}</span>
              <div className="shareUrlRow">
                <input readOnly value={status.tailscaleUrl} />
                <button
                  className="shareCopyBtn"
                  onClick={() => void copyUrl(status.tailscaleUrl!)}
                >
                  <Copy size={14} />
                </button>
              </div>
            </div>
          )}

          {isPersonal ? (
            <div className="shareGroup">
              <h3>{t("share.streamQuality")}</h3>
              <div className="shareSeg">
                {(["original", "1080p", "720p", "480p"] as StreamQuality[]).map((q) => (
                  <button
                    key={q}
                    aria-pressed={status.quality === q}
                    onClick={() => void updateOpts({ quality: q })}
                  >
                    {q === "original" ? t("share.qualityOriginal") : q}
                  </button>
                ))}
              </div>
              <p className="shareHint">
                {status.subtitles.length === 0
                  ? t("share.noCaptionsTip")
                  : t("share.personalLibraryTip")}
              </p>
            </div>
          ) : (
            <>
              <div className="shareGroup">
                <h3>{t("share.macRoleTitle")}</h3>
                <div className="shareHostActions">
                  <button className="primary" onClick={() => void launchIina()}>
                    <Play size={15} fill="currentColor" />
                    {t("share.playIina")}
                  </button>
                  <button onClick={() => void openBrowser()}>
                    <MonitorPlay size={15} />
                    {t("share.openBrowser")}
                  </button>
                </div>
                <p className="shareHint">
                  {status.iinaActive ? t("share.iinaSynced") : t("share.macRoleHint")}
                </p>
              </div>

              <div className="shareGroup">
                <h3>
                  <Radio size={12} style={{ display: "inline", marginRight: 6 }} />
                  {t("share.viewers", { n: status.peers.length })}
                </h3>
                <div className="sharePeers">
                  {status.peers.length === 0 ? (
                    <p className="shareHint">{t("share.waitingPeers")}</p>
                  ) : (
                    status.peers.map((peer) => (
                      <div className="sharePeerRow" key={peer.id}>
                        <span>
                          {peer.name}
                          {peer.isHost ? " · Host" : ""}
                        </span>
                        <span className="sharePeerStats">
                          {peer.buffering ? "buffering" : `${peer.rttMs}ms`}
                          {!peer.isHost && (
                            <button
                              className="shareKickBtn"
                              title={t("share.kick")}
                              aria-label={t("share.kick")}
                              onClick={() => void kickPeer(peer.id)}
                            >
                              <UserX size={13} />
                            </button>
                          )}
                        </span>
                      </div>
                    ))
                  )}
                </div>
              </div>

              <div className="shareGroup">
                <button
                  className="shareAccordionBtn"
                  aria-expanded={advancedOpen}
                  onClick={() => setAdvancedOpen((v) => !v)}
                >
                  <span>{t("share.advancedSettings")}</span>
                  <ChevronDown
                    size={15}
                    style={{
                      transform: advancedOpen ? "rotate(180deg)" : "none",
                      transition: "transform 0.18s ease",
                    }}
                  />
                </button>
                {advancedOpen && (
                  <div className="shareAccordionBody">
                    <div className="shareSeg">
                      {(["original", "1080p", "720p", "480p"] as StreamQuality[]).map((q) => (
                        <button
                          key={q}
                          aria-pressed={status.quality === q}
                          onClick={() => void updateOpts({ quality: q })}
                        >
                          {q === "original" ? t("share.qualityOriginal") : q}
                        </button>
                      ))}
                    </div>
                    {status.subtitles.length > 0 && (
                      <label>
                        {t("share.defaultCaption")}
                        <select
                          value={status.defaultSubtitleId || ""}
                          onChange={(e) =>
                            void updateOpts({ defaultSubtitleId: e.target.value })
                          }
                        >
                          <option value="">{t("share.captionOff")}</option>
                          {status.subtitles.map((s) => (
                            <option key={s.id} value={s.id}>
                              {s.label}
                            </option>
                          ))}
                        </select>
                      </label>
                    )}
                    {status.skippedBitmapSubs > 0 && (
                      <p className="shareWarn">
                        {t("share.bitmapSubWarn", { n: status.skippedBitmapSubs })}
                      </p>
                    )}
                    <label className="shareToggleRow">
                      <span>{t("share.hostOnly")}</span>
                      <input
                        type="checkbox"
                        checked={status.hostOnlyControl}
                        onChange={(e) =>
                          void updateOpts({ hostOnlyControl: e.target.checked })
                        }
                      />
                    </label>
                    <label className="shareToggleRow">
                      <span>{t("share.waitBuffer")}</span>
                      <input
                        type="checkbox"
                        checked={status.waitForBuffer}
                        onChange={(e) =>
                          void updateOpts({ waitForBuffer: e.target.checked })
                        }
                      />
                    </label>
                    <label className="shareToggleRow">
                      <span>{t("share.syncIinaToggle")}</span>
                      <input
                        type="checkbox"
                        checked={status.syncWithIina}
                        onChange={(e) =>
                          void updateOpts({ syncWithIina: e.target.checked })
                        }
                      />
                    </label>
                    <div className="shareToggleRow">
                      <span>{t("share.roomPin")}</span>
                      <div className="sharePinRow">
                        <input
                          type="text"
                          inputMode="numeric"
                          maxLength={6}
                          placeholder={t("share.pinOptional")}
                          value={pinDraft}
                          onChange={(e) =>
                            setPinDraft(e.target.value.replace(/[^0-9]/g, ""))
                          }
                        />
                        <button
                          className="shareCopyBtn"
                          onClick={() =>
                            void updateOpts(
                              pinDraft ? { pin: pinDraft } : { clearPin: true },
                            )
                          }
                        >
                          {t("share.savePin")}
                        </button>
                      </div>
                    </div>
                  </div>
                )}
              </div>
            </>
          )}

          <button className="shareDangerBtn" onClick={() => void stopRoom()}>
            <Power size={15} />
            {isPersonal ? t("share.stopStream") : t("share.endSession")}
          </button>
        </>
      )}
    </div>
  );
}
