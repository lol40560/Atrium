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
  RotateCcw,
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
const DOOR_EASE_CSS = "cubic-bezier(0.22, 1, 0.36, 1)";
const INTRO_DURATION_MS = 2350;

// Exact Atrium A mark decomposed into three architectural SVG planes (viewBox 0 0 512 512).
// Right door overlaps the vertical peak seam by 1.2 SVG units so zero anti-alias hairline shows at t=0.
const LEFT_DOOR_PATH = "M92 383 230 119h52L148 383Z";
const STRUT_PATH = "M195 383 305 171v103l-56 109Z";
const RIGHT_DOOR_PATH = "M303.8 171 420 383h-58l-58.2-109Z";

function readInitialIntroMs(): number | null {
  try {
    const raw = new URLSearchParams(window.location.search).get("introMs");
    if (raw === null || raw.trim() === "") return null;
    const n = Number(raw);
    return Number.isFinite(n) ? Math.max(0, Math.min(INTRO_DURATION_MS + 500, n)) : null;
  } catch {
    return null;
  }
}

declare global {
  interface Window {
    __atriumSeekIntro?: (ms: number) => void;
    __atriumReplayIntro?: () => void;
  }
}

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
  const [showKeyHint, setShowKeyHint] = useState(false);
  const [introDone, setIntroDone] = useState(() => reduce);
  const [introRunId, setIntroRunId] = useState(0);

  const leftDoorRef = useRef<HTMLDivElement | null>(null);
  const strutRef = useRef<HTMLDivElement | null>(null);
  const rightDoorRef = useRef<HTMLDivElement | null>(null);
  const wordmarkRef = useRef<HTMLHeadingElement | null>(null);
  const subtitleRef = useRef<HTMLParagraphElement | null>(null);
  const topBarRef = useRef<HTMLElement | null>(null);
  const bottomBarRef = useRef<HTMLElement | null>(null);
  const introAnimsRef = useRef<Animation[]>([]);
  const introFrozenRef = useRef(false);
  const initialQueryMsRef = useRef<number | null>(readInitialIntroMs());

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
    if (clamped > 0) {
      setIntroDone(true);
    }
  }

  function replayIntro() {
    introFrozenRef.current = false;
    initialQueryMsRef.current = null;
    if (step !== 0) {
      setDir(-1);
      setStep(0);
    }
    setIntroDone(false);
    setIntroRunId((n) => n + 1);
  }

  // Deterministic Web Animations API timeline for the pure-black "A" → "Atrium" double-door morph.
  useEffect(() => {
    const cancelAll = () => {
      for (const a of introAnimsRef.current) {
        try {
          a.cancel();
        } catch {}
      }
      introAnimsRef.current = [];
    };

    const setChromeImmediate = (visible: boolean) => {
      const opacity = visible ? "1" : "0";
      const pe = visible ? "auto" : "none";
      if (topBarRef.current) {
        topBarRef.current.style.opacity = opacity;
        topBarRef.current.style.pointerEvents = pe;
      }
      if (bottomBarRef.current) {
        bottomBarRef.current.style.opacity = opacity;
        bottomBarRef.current.style.pointerEvents = pe;
      }
    };

    const setSettledStyles = () => {
      if (leftDoorRef.current) {
        leftDoorRef.current.style.opacity = "0";
        leftDoorRef.current.style.transform = "translate3d(-204px, 0, 0)";
      }
      if (strutRef.current) {
        strutRef.current.style.opacity = "0";
        strutRef.current.style.transform = "scaleY(0.1)";
      }
      if (rightDoorRef.current) {
        rightDoorRef.current.style.opacity = "0";
        rightDoorRef.current.style.transform = "translate3d(180px, 0, 0)";
      }
      if (wordmarkRef.current) {
        wordmarkRef.current.style.opacity = "1";
        wordmarkRef.current.style.clipPath = "inset(0 0% 0 0%)";
        wordmarkRef.current.style.letterSpacing = "-0.045em";
        wordmarkRef.current.style.transform = "scale(1)";
      }
      if (subtitleRef.current) {
        subtitleRef.current.style.opacity = "1";
        subtitleRef.current.style.transform = "translate3d(0, 0, 0)";
      }
      setChromeImmediate(true);
    };

    if (step !== 0) {
      cancelAll();
      setChromeImmediate(true);
      setIntroDone(true);
      return;
    }

    if (reduce) {
      cancelAll();
      setSettledStyles();
      setIntroDone(true);
      return;
    }

    const leftEl = leftDoorRef.current;
    const strutEl = strutRef.current;
    const rightEl = rightDoorRef.current;
    const wordEl = wordmarkRef.current;
    const subEl = subtitleRef.current;
    const topEl = topBarRef.current;
    const botEl = bottomBarRef.current;
    if (!leftEl || !strutEl || !rightEl || !wordEl || !subEl || !topEl || !botEl) {
      return;
    }

    cancelAll();
    const anims: Animation[] = [];

    const run = (
      el: HTMLElement,
      keyframes: Keyframe[],
      duration: number,
      delay = 0,
      easing = DOOR_EASE_CSS,
    ) => {
      const a = el.animate(keyframes, {
        duration,
        delay,
        easing,
        fill: "both",
      });
      anims.push(a);
      return a;
    };

    // 1. Inner crossbar strut retracts vertically and dissolves (360ms -> 820ms)
    run(
      strutEl,
      [
        { opacity: 1, transform: "scaleY(1)" },
        { opacity: 0, transform: "scaleY(0.1)" },
      ],
      460,
      360,
      "cubic-bezier(0.32, 0.72, 0, 1)",
    );

    // 2. Doors slide outward symmetrically in a separate transform timeline (440ms -> 1740ms)
    //    At t=980ms both crisp pure-white doors frame "Atrium" cleanly with balanced negative space.
    run(
      leftEl,
      [
        { transform: "translate3d(0px, 0, 0)" },
        { transform: "translate3d(-204px, 0, 0)" },
      ],
      1300,
      440,
      DOOR_EASE_CSS,
    );
    run(
      rightEl,
      [
        { transform: "translate3d(0px, 0, 0)" },
        { transform: "translate3d(180px, 0, 0)" },
      ],
      1300,
      440,
      DOOR_EASE_CSS,
    );

    // 3. Door opacity stays crisp #FFFFFF through the reveal, then fades cleanly away (1140ms -> 1680ms)
    run(
      leftEl,
      [{ opacity: 1 }, { opacity: 0 }],
      540,
      1140,
      "cubic-bezier(0.4, 0, 0.2, 1)",
    );
    run(
      rightEl,
      [{ opacity: 1 }, { opacity: 0 }],
      540,
      1140,
      "cubic-bezier(0.4, 0, 0.2, 1)",
    );

    // 4. "Atrium" wordmark unmasks outward from center opening geometry (500ms -> 1340ms)
    run(
      wordEl,
      [
        {
          clipPath: "inset(0 50% 0 50%)",
          letterSpacing: "-0.095em",
          transform: "scale(0.95)",
        },
        {
          clipPath: "inset(0 0% 0 0%)",
          letterSpacing: "-0.045em",
          transform: "scale(1)",
        },
      ],
      840,
      500,
      DOOR_EASE_CSS,
    );
    run(
      wordEl,
      [{ opacity: 0 }, { opacity: 1 }],
      260,
      500,
      "ease-out",
    );

    // 5. Subtitle settles cleanly under the wordmark (1480ms -> 1980ms)
    run(
      subEl,
      [
        { opacity: 0, transform: "translate3d(0, 8px, 0)" },
        { opacity: 1, transform: "translate3d(0, 0, 0)" },
      ],
      500,
      1480,
      DOOR_EASE_CSS,
    );

    // 6. Minimal top bar & bottom dock fade in only after wordmark settles (1750ms -> 2350ms)
    run(
      topEl,
      [
        { opacity: 0, pointerEvents: "none" },
        { opacity: 1, pointerEvents: "auto" },
      ],
      600,
      1750,
      "ease-out",
    );
    const botAnim = run(
      botEl,
      [
        { opacity: 0, pointerEvents: "none" },
        { opacity: 1, pointerEvents: "auto" },
      ],
      600,
      1750,
      "ease-out",
    );

    introAnimsRef.current = anims;

    const applySeek = (ms: number) => {
      const clamped = Math.max(0, Math.min(INTRO_DURATION_MS + 400, ms));
      introFrozenRef.current = true;
      for (const a of anims) {
        a.pause();
        a.currentTime = clamped;
      }
      const chromeReady = clamped >= 1850;
      topEl.style.pointerEvents = chromeReady ? "auto" : "none";
      botEl.style.pointerEvents = chromeReady ? "auto" : "none";
      setIntroDone(clamped >= INTRO_DURATION_MS);
    };

    window.__atriumSeekIntro = applySeek;
    window.__atriumReplayIntro = () => replayIntro();

    const queryMs = initialQueryMsRef.current;
    if (queryMs !== null) {
      applySeek(queryMs);
      return () => {
        cancelAll();
      };
    }

    setIntroDone(false);
    botAnim.onfinish = () => {
      if (!introFrozenRef.current) {
        setSettledStyles();
        setIntroDone(true);
      }
    };

    return () => {
      cancelAll();
    };
  }, [step, reduce, introRunId]);

  useEffect(() => {
    return () => {
      delete window.__atriumSeekIntro;
      delete window.__atriumReplayIntro;
    };
  }, []);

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

  const actionsRef = useRef({ step, go, finish, replayIntro });
  actionsRef.current = { step, go, finish, replayIntro };

  // Keyboard navigation (ArrowLeft / ArrowRight / Enter / R replay with input & button guards).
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
      const { step: s, go: nav, finish: done, replayIntro: replay } = actionsRef.current;
      if ((e.key === "r" || e.key === "R") && s === 0) {
        e.preventDefault();
        replay();
      } else if (e.key === "ArrowRight") {
        setShowKeyHint(true);
        if (s < 3) {
          e.preventDefault();
          nav(s + 1);
        }
      } else if (e.key === "ArrowLeft") {
        setShowKeyHint(true);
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
      {/* Zone 1: Fixed Top Bar (respects macOS traffic lights & titlebar drag) */}
      <header
        ref={topBarRef}
        className="onboardingTopBar"
        data-tauri-drag-region
        style={
          step === 0 && !reduce && !introDone
            ? { opacity: 0, pointerEvents: "none" }
            : undefined
        }
      >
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

        <div className="onboardingTopRight">
          {step === 0 && (
            <button
              className="onboardingReplay"
              aria-label="Replay intro"
              title="Replay intro (R)"
              onClick={replayIntro}
            >
              <RotateCcw size={13} />
            </button>
          )}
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
        </div>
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
                <div className="welcomeMorphStage">
                  {/* Standalone crisp white vector "A" split into 3 planes — zero box, zero glow */}
                  <div className="atriumMarkLayer" aria-hidden="true">
                    <div ref={leftDoorRef} className="atriumDoor atriumDoorLeft">
                      <svg viewBox="0 0 512 512" width="160" height="160">
                        <path d={LEFT_DOOR_PATH} fill="#FFFFFF" />
                      </svg>
                    </div>
                    <div ref={strutRef} className="atriumDoor atriumStrut">
                      <svg viewBox="0 0 512 512" width="160" height="160">
                        <path d={STRUT_PATH} fill="#FFFFFF" />
                      </svg>
                    </div>
                    <div ref={rightDoorRef} className="atriumDoor atriumDoorRight">
                      <svg viewBox="0 0 512 512" width="160" height="160">
                        <path d={RIGHT_DOOR_PATH} fill="#FFFFFF" />
                      </svg>
                    </div>
                  </div>

                  <h1 ref={wordmarkRef} className="welcomeWordmark">
                    Atrium
                  </h1>
                </div>

                <p ref={subtitleRef} className="onboardingTagline">
                  {t("onboard.welcomeTag")}
                </p>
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

      {/* Zone 3: Unified Centered Console Dock (Zero vertical shift across all 4 steps) */}
      <footer
        ref={bottomBarRef}
        className="onboardingBottomBar"
        style={
          step === 0 && !reduce && !introDone
            ? { opacity: 0, pointerEvents: "none" }
            : undefined
        }
      >
        <div className="onboardingDockActions">
          <AnimatePresence initial={false} mode="popLayout">
            {step > 0 && (
              <motion.button
                key="dock-back"
                layout={!reduce}
                initial={reduce ? false : { opacity: 0, x: -10, scale: 0.96 }}
                animate={{ opacity: 1, x: 0, scale: 1 }}
                exit={reduce ? undefined : { opacity: 0, x: -8, scale: 0.96 }}
                transition={{ type: "spring", stiffness: 420, damping: 32 }}
                className="onboardingBack"
                onClick={() => go(step - 1)}
              >
                <ChevronLeft size={16} />
                <span>{t("onboard.back")}</span>
              </motion.button>
            )}
          </AnimatePresence>

          <motion.button
            layout={!reduce}
            whileTap={reduce ? undefined : { scale: 0.965 }}
            transition={{
              layout: { type: "spring", stiffness: 420, damping: 34 },
            }}
            className="onboardingCta"
            onClick={() => (step === 3 ? finish(true) : go(step + 1))}
          >
            <span>{primaryCtaLabel}</span>
            {step < 3 && <ChevronRight size={16} />}
          </motion.button>
        </div>

        <div className="stepDots" role="tablist" aria-label="Setup steps">
          {[0, 1, 2, 3].map((i) => {
            const active = i === step;
            return (
              <button
                key={i}
                role="tab"
                aria-selected={active}
                aria-label={`Step ${i + 1}`}
                className={active ? "dot active" : "dot"}
                onClick={() => go(i)}
              >
                {active && (
                  <motion.span
                    className="dotActivePill"
                    layoutId={reduce ? undefined : "onboarding-active-dot"}
                    transition={{
                      type: "spring",
                      stiffness: 440,
                      damping: 32,
                      mass: 0.7,
                    }}
                    aria-hidden="true"
                  />
                )}
              </button>
            );
          })}
        </div>

        <div
          className={
            livePadConnected || showKeyHint
              ? "onboardingControlHint visible"
              : "onboardingControlHint"
          }
          aria-hidden="true"
        >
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
