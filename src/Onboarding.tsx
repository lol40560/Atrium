import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { AnimatePresence, motion } from "framer-motion";
import {
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Cpu,
  Film,
  FolderPlus,
  Gamepad2,
  Globe,
  KeyRound,
  Loader2,
  Monitor,
  Music2,
  Plus,
  Search,
  Sparkles,
  Tv,
} from "lucide-react";
import { EASE, SmoothCollapse } from "./Motion";
import type { HardwareProfile } from "./library";
import { MOCK_HARDWARE } from "./Compat";
import { message, set, usePrefs } from "./runtime";
import { LANGUAGE_OPTIONS, type LanguagePref, useT } from "./i18n";

type EnvCheck = {
  hardware: HardwareProfile;
  crossoverInstalled: boolean;
  crossoverVersion?: string | null;
  bottleCount: number;
  iinaInstalled: boolean;
  spotifyInstalled: boolean;
  detectedEmulators: string[];
};

const MOCK_ENV: EnvCheck = {
  hardware: MOCK_HARDWARE,
  crossoverInstalled: true,
  crossoverVersion: "25.0",
  bottleCount: 1,
  iinaInstalled: true,
  spotifyInstalled: true,
  detectedEmulators: ["Dolphin", "PCSX2", "RetroArch"],
};

const STREAM_TOGGLES = [
  { id: "web:youtube", label: "YouTube", accent: "youtube", defaultOn: true },
  { id: "web:spotify", label: "Spotify", accent: "spotify", defaultOn: true },
  { id: "web:netflix", label: "Netflix", accent: "netflix", defaultOn: false },
  { id: "web:disneyplus", label: "Disney+", accent: "disney", defaultOn: false },
] as const;

const CONSOLE_EASE = [0.22, 1, 0.36, 1] as const;

const AMBIENT_TRANSFORMS = [
  "translate3d(0%, 0%, 0) scale(1)",
  "translate3d(-3.5%, 2%, 0) scale(1.04)",
  "translate3d(3%, -2%, 0) scale(1.06)",
  "translate3d(0%, -3.5%, 0) scale(1.08)",
] as const;

const stepVariants = {
  enter: (dir: number) => ({
    opacity: 0,
    x: dir >= 0 ? 20 : -20,
  }),
  center: {
    opacity: 1,
    x: 0,
    transition: { duration: 0.28, ease: CONSOLE_EASE },
  },
  exit: (dir: number) => ({
    opacity: 0,
    x: dir >= 0 ? -20 : 20,
    transition: { duration: 0.2, ease: CONSOLE_EASE },
  }),
};

function ServiceGlyph({ id }: { id: (typeof STREAM_TOGGLES)[number]["id"] }) {
  if (id === "web:youtube") {
    return (
      <svg viewBox="0 0 28 20" width="28" height="20" aria-hidden="true">
        <rect x="0" y="0" width="28" height="20" rx="5.5" fill="currentColor" />
        <path d="M11.2 5.6 18.8 10l-7.6 4.4V5.6Z" fill="#0d1016" />
      </svg>
    );
  }
  if (id === "web:spotify") {
    return <Music2 size={22} aria-hidden="true" />;
  }
  if (id === "web:netflix") {
    return (
      <svg viewBox="0 0 20 24" width="18" height="22" aria-hidden="true">
        <path
          d="M2.5 1.5h4.2l6.6 14.3V1.5h4.2v21h-4.2L6.7 8.2v14.3H2.5v-21Z"
          fill="currentColor"
        />
      </svg>
    );
  }
  return <Tv size={22} aria-hidden="true" />;
}

function folderBaseName(fullPath: string): string {
  const parts = fullPath.replace(/\/+$/, "").split("/");
  return parts[parts.length - 1] || fullPath;
}

export function Onboarding({
  mock,
  reduce,
  connectedPad = false,
  controllerName,
  crossoverGameCount,
  nativeGameCount,
  onComplete,
}: {
  mock: boolean;
  reduce: boolean;
  connectedPad?: boolean;
  controllerName?: string;
  crossoverGameCount: number;
  nativeGameCount: number;
  onComplete: () => void;
}) {
  const p = usePrefs();
  const { t } = useT();
  const client = useQueryClient();
  const [step, setStep] = useState(0);
  const [dir, setDir] = useState(1);
  const [pins, setPins] = useState<Record<string, boolean>>(() => {
    const scope = (id: string) => (mock ? "demo:" : "") + id;
    return Object.fromEntries(
      STREAM_TOGGLES.map((s) => [s.id, p.pins[scope(s.id)] ?? s.defaultOn]),
    );
  });
  const [sgdbKey, setSgdbKey] = useState("");
  const [tmdbKey, setTmdbKey] = useState("");
  const [showAdvancedKeys, setShowAdvancedKeys] = useState(false);
  const [setupMsg, setSetupMsg] = useState("");
  const [setupErr, setSetupErr] = useState("");
  const [savingKeys, setSavingKeys] = useState(false);
  const [addedMovieLabel, setAddedMovieLabel] = useState<string>("");
  const [addedGameLabel, setAddedGameLabel] = useState<string>("");
  const [resolvedRows, setResolvedRows] = useState(0);
  const [livePadConnected, setLivePadConnected] = useState(connectedPad);
  const [livePadName, setLivePadName] = useState(controllerName || "");

  const envQuery = useQuery({
    queryKey: ["onboarding-env", mock, p.custom, p.iina],
    staleTime: 30000,
    queryFn: () =>
      mock || !isTauri()
        ? MOCK_ENV
        : invoke<EnvCheck>("environment_check", {
            customCrossover: p.custom || null,
            customIina: p.iina || null,
          }),
  });
  const env = envQuery.data;

  // Lock scrolling on html, body, and #root while Onboarding is mounted.
  useEffect(() => {
    const targets = [
      document.documentElement,
      document.body,
      document.getElementById("root"),
    ].filter((el): el is HTMLElement => !!el);
    for (const el of targets) el.classList.add("onboarding-active");
    return () => {
      for (const el of targets) el.classList.remove("onboarding-active");
    };
  }, []);

  // Keep external prop changes synced.
  useEffect(() => {
    if (connectedPad) setLivePadConnected(true);
    if (controllerName) setLivePadName(controllerName);
  }, [connectedPad, controllerName]);

  // Sequential staggered reveal for Step 2 (Checking Your Mac).
  useEffect(() => {
    if (step !== 1 || !env) {
      if (step !== 1) setResolvedRows(0);
      return;
    }
    if (reduce) {
      setResolvedRows(6);
      return;
    }
    setResolvedRows(0);
    let current = 0;
    const interval = window.setInterval(() => {
      current += 1;
      setResolvedRows(current);
      if (current >= 6) window.clearInterval(interval);
    }, 95);
    return () => window.clearInterval(interval);
  }, [step, env, reduce]);

  function go(next: number) {
    const clamped = Math.max(0, Math.min(3, next));
    if (clamped === step) return;
    setDir(clamped >= step ? 1 : -1);
    setStep(clamped);
  }

  function finish(applyPins: boolean) {
    const scope = (id: string) => (mock ? "demo:" : "") + id;
    if (applyPins) {
      const nextPins = { ...p.pins };
      for (const s of STREAM_TOGGLES) {
        nextPins[scope(s.id)] = !!pins[s.id];
      }
      set({ pins: nextPins, onboardingCompleted: true });
    } else {
      set({ onboardingCompleted: true });
    }
    onComplete();
  }

  const actionsRef = useRef({ step, go, finish });
  actionsRef.current = { step, go, finish };

  // Keyboard navigation (ArrowLeft / ArrowRight / Enter with input & button guards).
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName;
      if (
        tag === "INPUT" ||
        tag === "SELECT" ||
        tag === "TEXTAREA" ||
        target?.isContentEditable
      ) {
        return;
      }
      const { step: s, go: nav, finish: done } = actionsRef.current;
      if (e.key === "ArrowRight") {
        if (s < 3) {
          e.preventDefault();
          nav(s + 1);
        }
      } else if (e.key === "ArrowLeft") {
        if (s > 0) {
          e.preventDefault();
          nav(s - 1);
        }
      } else if (e.key === "Enter") {
        const activeTag = document.activeElement?.tagName;
        if (activeTag === "BUTTON" || activeTag === "A") return;
        e.preventDefault();
        if (s < 3) nav(s + 1);
        else done(true);
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  // Lightweight gamepad polling for D-pad / stick / A / B + live Step 4 badge.
  useEffect(() => {
    let last = "";
    const poll = window.setInterval(() => {
      if (document.hidden || !document.hasFocus()) return;
      const gp = Array.from(navigator.getGamepads?.() || []).find(Boolean);
      setLivePadConnected((prev) => prev !== !!gp ? !!gp : prev);
      if (gp?.id && !controllerName) {
        setLivePadName(gp.id.split("(")[0].trim());
      }
      const key = !gp
        ? ""
        : gp.buttons[0]?.pressed
          ? "confirm"
          : gp.buttons[1]?.pressed
            ? "back"
            : gp.buttons[15]?.pressed || gp.axes[0] > 0.6
              ? "right"
              : gp.buttons[14]?.pressed || gp.axes[0] < -0.6
                ? "left"
                : "";
      if (key && key !== last) {
        const { step: s, go: nav, finish: done } = actionsRef.current;
        if (key === "right" && s < 3) nav(s + 1);
        else if ((key === "left" || key === "back") && s > 0) nav(s - 1);
        else if (key === "confirm") {
          if (s < 3) nav(s + 1);
          else done(true);
        }
      }
      last = key;
    }, 80);
    return () => window.clearInterval(poll);
  }, [controllerName]);

  async function pickMovies() {
    setSetupErr("");
    setSetupMsg("");
    if (mock || !isTauri()) {
      setAddedMovieLabel("Preview · Movies");
      setSetupMsg("Preview · Movie folder picker opens in the desktop app.");
      return;
    }
    try {
      const folders = await invoke<string[]>("pick_movie_folders");
      if (folders.length) {
        const nextFolders = [...new Set([...p.folders, ...folders])];
        set({ folders: nextFolders });
        const name = folderBaseName(folders[folders.length - 1]);
        setAddedMovieLabel(
          folders.length === 1 ? name : `${folders.length} folders linked`,
        );
        setSetupMsg(
          `Linked ${folders.length} movie ${folders.length === 1 ? "folder" : "folders"}.`,
        );
      }
    } catch (e) {
      setSetupErr(message(e));
    }
  }

  async function pickGameApp() {
    setSetupErr("");
    setSetupMsg("");
    if (mock || !isTauri()) {
      setAddedGameLabel("Preview · Game.app");
      setSetupMsg("Preview · App picker opens in the desktop app.");
      return;
    }
    try {
      const path = await invoke<string | null>("pick_app");
      if (path) {
        set({ paths: [...new Set([...p.paths, path])] });
        setAddedGameLabel(folderBaseName(path).replace(/\.app$/i, ""));
        setSetupMsg("Added macOS game app.");
      }
    } catch (e) {
      setSetupErr(message(e));
    }
  }

  async function saveOptionalKeys() {
    if (savingKeys) return;
    setSavingKeys(true);
    setSetupErr("");
    setSetupMsg("");
    try {
      if (mock || !isTauri()) {
        setSetupMsg("Preview · Keys are stored in macOS Keychain on desktop.");
        setSgdbKey("");
        setTmdbKey("");
        return;
      }
      if (sgdbKey.trim()) {
        await invoke("grid_key", { value: sgdbKey.trim() });
        void client.invalidateQueries({ queryKey: ["grid-key"] });
      }
      if (tmdbKey.trim()) {
        await invoke("movie_settings", {
          custom: p.iina,
          tmdb: tmdbKey.trim(),
          subtitles: undefined,
        });
        void client.invalidateQueries({ queryKey: ["movie-settings"] });
      }
      if (sgdbKey.trim() || tmdbKey.trim()) {
        setSgdbKey("");
        setTmdbKey("");
        setSetupMsg("Saved keys to macOS Keychain.");
      }
    } catch (e) {
      setSetupErr(message(e));
    } finally {
      setSavingKeys(false);
    }
  }

  const currentLangLabel =
    LANGUAGE_OPTIONS.find((opt) => opt.value === (p.language || "auto"))
      ?.label || "Auto (System)";
  const missingCore = !!env && (!env.crossoverInstalled || !env.iinaInstalled);
  const totalGames = crossoverGameCount + nativeGameCount;
  const movieCount = p.folders.length;
  const nativeCount = p.paths.length;

  const envRows = [
    {
      icon: Cpu,
      label: "Mac Hardware",
      ready: !!env,
      optional: false,
      detail: env ? env.hardware.summary : "Detecting…",
    },
    {
      icon: Gamepad2,
      label: "CrossOver & Steam",
      ready: !!env?.crossoverInstalled,
      optional: true,
      detail: !env
        ? "Checking…"
        : env.crossoverInstalled
          ? `${env.bottleCount} ${env.bottleCount === 1 ? "bottle" : "bottles"} · ${crossoverGameCount} ${crossoverGameCount === 1 ? "game" : "games"}`
          : "Not installed — optional",
    },
    {
      icon: Monitor,
      label: "macOS Native Games",
      ready: nativeGameCount > 0,
      optional: true,
      detail: `${nativeGameCount} ${nativeGameCount === 1 ? "game" : "games"} detected`,
    },
    {
      icon: Film,
      label: "IINA (Local Movies)",
      ready: !!env?.iinaInstalled,
      optional: true,
      detail: !env
        ? "Checking…"
        : env.iinaInstalled
          ? "Ready"
          : "Not installed — optional",
    },
    {
      icon: Music2,
      label: "Spotify",
      ready: !!env?.spotifyInstalled,
      optional: true,
      detail: !env
        ? "Checking…"
        : env.spotifyInstalled
          ? "Ready for mini-player"
          : "Not installed — optional",
    },
    {
      icon: Gamepad2,
      label: "Retro Emulators",
      ready: !!env && env.detectedEmulators.length > 0,
      optional: true,
      detail: !env
        ? "Checking…"
        : env.detectedEmulators.length > 0
          ? env.detectedEmulators.join(", ")
          : "None detected — optional",
    },
  ];

  const primaryCtaLabel =
    step === 0
      ? t("onboard.getStarted")
      : step === 3
        ? t("onboard.enterAtrium")
        : t("onboard.continue");

  return (
    <motion.div
      className="onboardingOverlay"
      role="dialog"
      aria-modal="true"
      aria-label="Welcome to Atrium"
      initial={reduce ? false : { opacity: 0 }}
      animate={{ opacity: 1, scale: 1 }}
      exit={{
        opacity: 0,
        scale: reduce ? 1 : 1.04,
        transition: { duration: reduce ? 0 : 0.32, ease: CONSOLE_EASE },
      }}
      transition={{ duration: reduce ? 0 : 0.28, ease: CONSOLE_EASE }}
    >
      {/* Ambient GPU-composited backdrop & static grain */}
      <div
        className="onboardingAmbient"
        aria-hidden="true"
        style={
          reduce ? undefined : { transform: AMBIENT_TRANSFORMS[step] }
        }
      />
      <div className="onboardingGrain" aria-hidden="true" />

      {/* Zone 1: Fixed Top Bar (respects macOS traffic lights & titlebar drag) */}
      <header className="onboardingTopBar" data-tauri-drag-region>
        <div className="langPillWrap">
          <div className="langPill" aria-hidden="true">
            <Globe size={14} />
            <span>{currentLangLabel}</span>
            <ChevronDown size={13} />
          </div>
          <select
            className="langPillSelect"
            aria-label={t("settings.language")}
            value={p.language || "auto"}
            onChange={(e) => set({ language: e.target.value as LanguagePref })}
          >
            {LANGUAGE_OPTIONS.map((opt) => (
              <option key={opt.value} value={opt.value}>
                {opt.label}
              </option>
            ))}
          </select>
        </div>

        <button
          className={
            step === 3 ? "onboardingSkip hiddenSkip" : "onboardingSkip"
          }
          tabIndex={step === 3 ? -1 : 0}
          aria-hidden={step === 3}
          disabled={step === 3}
          onClick={() => finish(false)}
        >
          {t("onboard.skip")}
        </button>
      </header>

      {/* Zone 2: Frameless Center Stage */}
      <main className="onboardingCenter">
        <div className="onboardingColumn">
          <AnimatePresence mode="wait" custom={dir} initial={false}>
            {step === 0 && (
              <motion.section
                key="step-0"
                className="onboardingStep welcomeStep"
                custom={dir}
                variants={reduce ? undefined : stepVariants}
                initial={reduce ? false : "enter"}
                animate="center"
                exit={reduce ? undefined : "exit"}
              >
                <motion.div
                  className="onboardingLogoWrap"
                  initial={reduce ? false : { opacity: 0, scale: 0.9 }}
                  animate={{ opacity: 1, scale: 1 }}
                  transition={{ duration: 0.28, ease: CONSOLE_EASE }}
                >
                  <span className="onboardingLogoGlow" aria-hidden="true" />
                  <div className="onboardingLogo" aria-hidden="true">
                    <svg viewBox="0 0 512 512" width="58" fill="currentColor">
                      <path d="M92 383 230 119h52L148 383zm103 0 110-212 115 212h-58l-57-109-56 109z" />
                    </svg>
                  </div>
                </motion.div>

                <motion.div
                  className="welcomeCopy"
                  initial={reduce ? false : { opacity: 0, y: 12 }}
                  animate={{ opacity: 1, y: 0 }}
                  transition={{
                    duration: 0.28,
                    delay: reduce ? 0 : 0.14,
                    ease: CONSOLE_EASE,
                  }}
                >
                  <h1>Atrium</h1>
                  <p className="onboardingTagline">{t("onboard.welcomeTag")}</p>
                </motion.div>
              </motion.section>
            )}

            {step === 1 && (
              <motion.section
                key="step-1"
                className="onboardingStep"
                custom={dir}
                variants={reduce ? undefined : stepVariants}
                initial={reduce ? false : "enter"}
                animate="center"
                exit={reduce ? undefined : "exit"}
              >
                <div className="stepHeading">
                  <h2>Checking your Mac</h2>
                  <p className="onboardingSub">
                    Atrium adapts automatically to what’s already installed.
                  </p>
                </div>

                <div className="envList">
                  {envRows.map((row, idx) => {
                    const Icon = row.icon;
                    const settled = !!env && idx < resolvedRows;
                    const isOptionalMuted =
                      settled && !row.ready && row.optional;
                    return (
                      <motion.div
                        key={row.label}
                        className={
                          "envRow" +
                          (settled && row.ready ? " ready" : "") +
                          (isOptionalMuted ? " optionalMuted" : "")
                        }
                        initial={reduce ? false : { opacity: 0, y: 6 }}
                        animate={{ opacity: isOptionalMuted ? 0.52 : 1, y: 0 }}
                        transition={{
                          duration: 0.22,
                          delay: reduce ? 0 : idx * 0.055,
                          ease: EASE,
                        }}
                      >
                        <span className="envIcon">
                          {!settled ? (
                            <Loader2
                              size={14}
                              className={reduce ? undefined : "envSpin"}
                            />
                          ) : row.ready ? (
                            <Check size={14} />
                          ) : (
                            <Icon size={14} />
                          )}
                        </span>
                        <strong>{row.label}</strong>
                        <span className="envDetail truncate">
                          {settled ? row.detail : "Scanning…"}
                        </span>
                      </motion.div>
                    );
                  })}
                </div>

                <div className="onboardingFooterNoteSlot">
                  {env && missingCore && (
                    <p className="onboardingCalm">
                      You can start with Streaming &amp; macOS apps right away,
                      and add CrossOver or IINA anytime in Settings.
                    </p>
                  )}
                  {env && !missingCore && (
                    <p className="onboardingReadySummary">
                      <Sparkles size={13} />
                      Ready to launch · {totalGames}{" "}
                      {totalGames === 1 ? "game" : "games"} ·{" "}
                      {env.detectedEmulators.length}{" "}
                      {env.detectedEmulators.length === 1
                        ? "emulator"
                        : "emulators"}
                    </p>
                  )}
                </div>
              </motion.section>
            )}

            {step === 2 && (
              <motion.section
                key="step-2"
                className="onboardingStep"
                custom={dir}
                variants={reduce ? undefined : stepVariants}
                initial={reduce ? false : "enter"}
                animate="center"
                exit={reduce ? undefined : "exit"}
              >
                <div className="stepHeading">
                  <h2>Quick setup</h2>
                  <p className="onboardingSub">
                    Everything here is optional — change it anytime later.
                  </p>
                </div>

                <div className="setupGroup">
                  <h3>Pin Streaming Tiles</h3>
                  <div className="streamTileGrid">
                    {STREAM_TOGGLES.map((s) => {
                      const active = !!pins[s.id];
                      return (
                        <button
                          key={s.id}
                          aria-pressed={active}
                          className={
                            "streamTile accent-" +
                            s.accent +
                            (active ? " active" : "")
                          }
                          onClick={() =>
                            setPins((old) => ({ ...old, [s.id]: !old[s.id] }))
                          }
                        >
                          <span className="streamTileCheck" aria-hidden="true">
                            {active && <Check size={12} />}
                          </span>
                          <span className="streamTileGlyph">
                            <ServiceGlyph id={s.id} />
                          </span>
                          <span className="streamTileLabel">{s.label}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="setupGroup">
                  <h3>Optional Folders</h3>
                  <div className="folderCardGrid">
                    <button
                      className={
                        "folderActionCard" +
                        (addedMovieLabel || movieCount > 0 ? " linked" : "")
                      }
                      onClick={() => void pickMovies()}
                    >
                      <span className="folderCardIcon">
                        {addedMovieLabel || movieCount > 0 ? (
                          <Check size={16} />
                        ) : (
                          <FolderPlus size={16} />
                        )}
                      </span>
                      <span className="folderCardText">
                        <strong>Link Movie Folder</strong>
                        <small>
                          {addedMovieLabel ||
                            (movieCount > 0
                              ? `${movieCount} ${movieCount === 1 ? "folder" : "folders"} linked`
                              : "Local films & external drives")}
                        </small>
                      </span>
                    </button>

                    <button
                      className={
                        "folderActionCard" +
                        (addedGameLabel || nativeCount > 0 ? " linked" : "")
                      }
                      onClick={() => void pickGameApp()}
                    >
                      <span className="folderCardIcon">
                        {addedGameLabel || nativeCount > 0 ? (
                          <Check size={16} />
                        ) : (
                          <Plus size={16} />
                        )}
                      </span>
                      <span className="folderCardText">
                        <strong>Add macOS Game</strong>
                        <small>
                          {addedGameLabel ||
                            (nativeCount > 0
                              ? `${nativeCount} ${nativeCount === 1 ? "app" : "apps"} added`
                              : "Select any .app bundle")}
                        </small>
                      </span>
                    </button>
                  </div>
                </div>

                <div className="advancedKeysWrap">
                  <button
                    className="advancedKeysLink"
                    aria-expanded={showAdvancedKeys}
                    onClick={() => setShowAdvancedKeys((v) => !v)}
                  >
                    <KeyRound size={12} />
                    <span>Configure Artwork &amp; Metadata Keys (Advanced)</span>
                    <ChevronDown
                      size={13}
                      className={showAdvancedKeys ? "advChevron open" : "advChevron"}
                    />
                  </button>
                  <SmoothCollapse show={showAdvancedKeys}>
                    <div className="keyFields">
                      <label>
                        <span className="keyLabel">SteamGridDB API Key</span>
                        <input
                          type="password"
                          autoComplete="off"
                          placeholder="Optional — fetches custom posters & logos"
                          value={sgdbKey}
                          onChange={(e) => setSgdbKey(e.target.value)}
                        />
                      </label>
                      <label>
                        <span className="keyLabel">TMDB API Key</span>
                        <input
                          type="password"
                          autoComplete="off"
                          placeholder="Optional — fetches movie synopses & backdrops"
                          value={tmdbKey}
                          onChange={(e) => setTmdbKey(e.target.value)}
                        />
                      </label>
                      <div className="keyActionsRow">
                        <p>Stored safely in macOS Keychain. Never uploaded.</p>
                        <button
                          className="glass"
                          disabled={
                            savingKeys || (!sgdbKey.trim() && !tmdbKey.trim())
                          }
                          onClick={() => void saveOptionalKeys()}
                        >
                          {savingKeys ? "Saving…" : "Save Keys"}
                        </button>
                      </div>
                    </div>
                  </SmoothCollapse>
                </div>

                {setupMsg && (
                  <p className="onboardingStatus" role="status">
                    {setupMsg}
                  </p>
                )}
                {setupErr && (
                  <p className="onboardingErr" role="alert">
                    {setupErr}
                  </p>
                )}
              </motion.section>
            )}

            {step === 3 && (
              <motion.section
                key="step-3"
                className="onboardingStep"
                custom={dir}
                variants={reduce ? undefined : stepVariants}
                initial={reduce ? false : "enter"}
                animate="center"
                exit={reduce ? undefined : "exit"}
              >
                <div className="stepHeading">
                  <h2>Ready for living-room mode</h2>
                  <p className="onboardingSub">
                    Navigate seamlessly with trackpad, keyboard, or Bluetooth
                    controller.
                  </p>
                </div>

                <div className="shortcutGrid">
                  <div className="shortcutTile">
                    <kbd>⌘K</kbd>
                    <span className="shortcutIcon">
                      <Search size={19} />
                    </span>
                    <strong>Quick Search</strong>
                    <span>Find &amp; launch anything</span>
                  </div>
                  <div className="shortcutTile">
                    <kbd>⌘M</kbd>
                    <span className="shortcutIcon">
                      <Music2 size={19} />
                    </span>
                    <strong>Spotify Player</strong>
                    <span>Control music in-place</span>
                  </div>
                  <div className="shortcutTile">
                    <kbd>⌘.</kbd>
                    <span className="shortcutIcon">
                      <Monitor size={19} />
                    </span>
                    <strong>Console Mode</strong>
                    <span>Fullscreen &amp; workspace focus</span>
                  </div>
                  <div
                    className={
                      livePadConnected
                        ? "shortcutTile controllerLive"
                        : "shortcutTile"
                    }
                  >
                    <kbd>PAD</kbd>
                    <span className="shortcutIcon">
                      <Gamepad2 size={19} />
                    </span>
                    <strong>Controller Ready</strong>
                    <span className="controllerStatusText">
                      {livePadConnected && (
                        <span className="livePadDot" aria-hidden="true" />
                      )}
                      {livePadConnected
                        ? livePadName || "Connected"
                        : "DualSense & Xbox mapped"}
                    </span>
                  </div>
                </div>
              </motion.section>
            )}
          </AnimatePresence>
        </div>
      </main>

      {/* Zone 3: Fixed Pinned Bottom Bar (Zero vertical jump across all 4 steps) */}
      <footer className="onboardingBottomBar">
        <div className="onboardingBarInner">
          <div className="onboardingBarLeft">
            <button
              className={
                step === 0 ? "glass onboardingBack hiddenNav" : "glass onboardingBack"
              }
              disabled={step === 0}
              tabIndex={step === 0 ? -1 : 0}
              aria-hidden={step === 0}
              onClick={() => go(step - 1)}
            >
              <ChevronLeft size={16} />
              {t("onboard.back")}
            </button>
          </div>

          <div className="stepDots" role="tablist" aria-label="Setup steps">
            {[0, 1, 2, 3].map((i) => (
              <button
                key={i}
                role="tab"
                aria-selected={i === step}
                aria-label={`Step ${i + 1}`}
                className={i === step ? "dot active" : "dot"}
                onClick={() => go(i)}
              />
            ))}
          </div>

          <div className="onboardingBarRight">
            <motion.button
              initial={step === 0 && !reduce ? { opacity: 0, y: 8 } : false}
              animate={{ opacity: 1, y: 0 }}
              transition={{
                duration: 0.28,
                delay: step === 0 && !reduce ? 0.28 : 0,
                ease: CONSOLE_EASE,
              }}
              className="primary onboardingCta"
              onClick={() => (step === 3 ? finish(true) : go(step + 1))}
            >
              <span>{primaryCtaLabel}</span>
              {step < 3 && <ChevronRight size={17} />}
            </motion.button>
          </div>
        </div>

        <div className="onboardingControlHint" aria-hidden="true">
          {livePadConnected ? (
            <>
              <span>D-Pad Navigate</span>
              <span className="hintSep">·</span>
              <span>A Confirm</span>
              {step > 0 && (
                <>
                  <span className="hintSep">·</span>
                  <span>B Back</span>
                </>
              )}
            </>
          ) : (
            <>
              <span>← → Navigate</span>
              <span className="hintSep">·</span>
              <span>Enter Confirm</span>
            </>
          )}
        </div>
      </footer>
    </motion.div>
  );
}
