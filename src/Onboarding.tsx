import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { AnimatePresence, motion } from "framer-motion";
import {
  Check,
  ChevronRight,
  Cpu,
  Film,
  FolderPlus,
  Gamepad2,
  KeyRound,
  Monitor,
  Music2,
  Plus,
  Search,
} from "lucide-react";
import { Collapsible, EASE } from "./Motion";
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
  { id: "web:youtube", label: "YouTube TV", defaultOn: true },
  { id: "web:spotify", label: "Spotify", defaultOn: true },
  { id: "web:netflix", label: "Netflix", defaultOn: false },
  { id: "web:disneyplus", label: "Disney+", defaultOn: false },
] as const;

const stepVariants = {
  enter: (dir: number) => ({
    opacity: 0,
    x: dir >= 0 ? 36 : -36,
  }),
  center: {
    opacity: 1,
    x: 0,
    transition: { duration: 0.28, ease: EASE },
  },
  exit: (dir: number) => ({
    opacity: 0,
    x: dir >= 0 ? -36 : 36,
    transition: { duration: 0.2, ease: EASE },
  }),
};

export function Onboarding({
  mock,
  reduce,
  crossoverGameCount,
  nativeGameCount,
  onComplete,
}: {
  mock: boolean;
  reduce: boolean;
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
  const [setupMsg, setSetupMsg] = useState("");
  const [setupErr, setSetupErr] = useState("");
  const [savingKeys, setSavingKeys] = useState(false);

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

  function go(next: number) {
    setDir(next >= step ? 1 : -1);
    setStep(Math.max(0, Math.min(3, next)));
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

  async function pickMovies() {
    setSetupErr("");
    setSetupMsg("");
    if (mock || !isTauri()) {
      setSetupMsg("Preview · Movie folder picker opens in the desktop app.");
      return;
    }
    try {
      const folders = await invoke<string[]>("pick_movie_folders");
      if (folders.length) {
        set({ folders: [...new Set([...p.folders, ...folders])] });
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
      setSetupMsg("Preview · App picker opens in the desktop app.");
      return;
    }
    try {
      const path = await invoke<string | null>("pick_app");
      if (path) {
        set({ paths: [...new Set([...p.paths, path])] });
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

  const missingSomeOptional =
    env &&
    (!env.crossoverInstalled ||
      !env.iinaInstalled ||
      env.detectedEmulators.length === 0);

  return (
    <motion.div
      className="onboardingOverlay"
      role="dialog"
      aria-modal="true"
      aria-label="Welcome to Atrium"
      initial={reduce ? false : { opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{ opacity: 0 }}
      transition={{ duration: reduce ? 0 : 0.3, ease: EASE }}
    >
      <div className="onboardingAmbient" aria-hidden="true" />
      <button
        className="onboardingSkip"
        onClick={() => finish(false)}
      >
        {t("onboard.skip")}
      </button>

      <div className="onboardingStage glass">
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
              <div className="onboardingLogo" aria-hidden="true">
                <svg viewBox="0 0 512 512" width="54" fill="currentColor">
                  <path d="M92 383 230 119h52L148 383zm103 0 110-212 115 212h-58l-57-109-56 109z" />
                </svg>
              </div>
              <h1>Atrium</h1>
              <p className="onboardingTagline">
                {t("onboard.welcomeTag")}
              </p>
              <select
                aria-label={t("settings.language")}
                value={p.language || "auto"}
                onChange={(e) =>
                  set({ language: e.target.value as LanguagePref })
                }
                style={{ width: 200, marginBottom: 14, textAlign: "center" }}
              >
                {LANGUAGE_OPTIONS.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {opt.label}
                  </option>
                ))}
              </select>
              <button
                className="primary onboardingCta"
                onClick={() => go(1)}
              >
                {t("onboard.getStarted")}
                <ChevronRight size={17} />
              </button>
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
              <h2>Checking your Mac</h2>
              <p className="onboardingSub">
                Atrium adapts automatically to what’s already installed.
              </p>

              <div className="envList">
                {[
                  {
                    icon: Cpu,
                    label: "Mac Hardware",
                    ready: !!env,
                    detail: env ? env.hardware.summary : "Detecting…",
                  },
                  {
                    icon: Gamepad2,
                    label: "CrossOver & Steam",
                    ready: !!env?.crossoverInstalled,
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
                    detail: `${nativeGameCount} ${nativeGameCount === 1 ? "game" : "games"} detected`,
                  },
                  {
                    icon: Film,
                    label: "IINA (Local Movies)",
                    ready: !!env?.iinaInstalled,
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
                    detail: !env
                      ? "Checking…"
                      : env.detectedEmulators.length > 0
                        ? env.detectedEmulators.join(", ")
                        : "None detected — optional",
                  },
                ].map((row, idx) => {
                  const Icon = row.icon;
                  return (
                    <motion.div
                      key={row.label}
                      className={"envRow " + (row.ready ? "ready" : "muted")}
                      initial={reduce ? false : { opacity: 0, y: 8 }}
                      animate={{ opacity: 1, y: 0 }}
                      transition={{
                        duration: 0.22,
                        delay: reduce ? 0 : idx * 0.055,
                        ease: EASE,
                      }}
                    >
                      <span className="envIcon">
                        {row.ready ? <Check size={14} /> : <Icon size={14} />}
                      </span>
                      <strong>{row.label}</strong>
                      <span className="envDetail truncate">{row.detail}</span>
                    </motion.div>
                  );
                })}
              </div>

              {missingSomeOptional && (
                <p className="onboardingCalm">
                  You can start with Streaming &amp; macOS apps right away, and
                  add CrossOver or IINA anytime in Settings.
                </p>
              )}

              <div className="onboardingNav">
                <button className="glass" onClick={() => go(0)}>
                  Back
                </button>
                <button className="primary" onClick={() => go(2)}>
                  Continue
                  <ChevronRight size={16} />
                </button>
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
              <h2>Quick setup</h2>
              <p className="onboardingSub">
                Everything here is optional — change it anytime later.
              </p>

              <div className="setupGroup">
                <h3>Pin Streaming Tiles</h3>
                <div className="streamToggleRow">
                  {STREAM_TOGGLES.map((s) => {
                    const active = !!pins[s.id];
                    return (
                      <button
                        key={s.id}
                        aria-pressed={active}
                        className={active ? "pillToggle active" : "pillToggle"}
                        onClick={() =>
                          setPins((old) => ({ ...old, [s.id]: !old[s.id] }))
                        }
                      >
                        {active && <Check size={13} />}
                        {s.label}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="setupGroup">
                <h3>Optional Folders</h3>
                <div className="folderActionRow">
                  <button className="glass" onClick={() => void pickMovies()}>
                    <FolderPlus size={15} />
                    Link Movie Folder
                  </button>
                  <button className="glass" onClick={() => void pickGameApp()}>
                    <Plus size={15} />
                    Add macOS Game
                  </button>
                </div>
              </div>

              <Collapsible title="Optional Artwork & Metadata Keys">
                <div className="keyFields">
                  <label>
                    <span className="keyLabel">
                      <KeyRound size={12} /> SteamGridDB API Key
                    </span>
                    <input
                      type="password"
                      autoComplete="off"
                      placeholder="Optional — fetches custom posters & logos"
                      value={sgdbKey}
                      onChange={(e) => setSgdbKey(e.target.value)}
                    />
                  </label>
                  <label>
                    <span className="keyLabel">
                      <KeyRound size={12} /> TMDB API Key
                    </span>
                    <input
                      type="password"
                      autoComplete="off"
                      placeholder="Optional — fetches movie synopses & backdrops"
                      value={tmdbKey}
                      onChange={(e) => setTmdbKey(e.target.value)}
                    />
                  </label>
                  <p>Stored safely in your macOS Keychain. Never uploaded.</p>
                  <button
                    className="wide"
                    disabled={savingKeys || (!sgdbKey.trim() && !tmdbKey.trim())}
                    onClick={() => void saveOptionalKeys()}
                  >
                    {savingKeys ? "Saving…" : "Save Keys"}
                  </button>
                </div>
              </Collapsible>

              {setupMsg && (
                <p className="onboardingStatus" role="status">
                  {setupMsg}
                </p>
              )}
              {setupErr && <p role="alert">{setupErr}</p>}

              <div className="onboardingNav">
                <button className="glass" onClick={() => go(1)}>
                  Back
                </button>
                <button className="primary" onClick={() => go(3)}>
                  Continue
                  <ChevronRight size={16} />
                </button>
              </div>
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
              <h2>Ready for living-room mode</h2>
              <p className="onboardingSub">
                Navigate seamlessly with trackpad, keyboard, or Bluetooth controller.
              </p>

              <div className="shortcutGrid">
                <div className="shortcutTile">
                  <kbd>⌘K</kbd>
                  <Search size={18} />
                  <strong>Quick Search</strong>
                  <span>Find &amp; launch anything</span>
                </div>
                <div className="shortcutTile">
                  <kbd>⌘M</kbd>
                  <Music2 size={18} />
                  <strong>Spotify Player</strong>
                  <span>Control music in-place</span>
                </div>
                <div className="shortcutTile">
                  <kbd>⌘.</kbd>
                  <Monitor size={18} />
                  <strong>Console Mode</strong>
                  <span>Audio &amp; workspace focus</span>
                </div>
                <div className="shortcutTile">
                  <kbd>PAD</kbd>
                  <Gamepad2 size={18} />
                  <strong>Controller Ready</strong>
                  <span>DualSense &amp; Xbox mapped</span>
                </div>
              </div>

              <div className="onboardingNav">
                <button className="glass" onClick={() => go(2)}>
                  Back
                </button>
                <button
                  className="primary onboardingCta"
                  onClick={() => finish(true)}
                >
                  Enter Atrium
                </button>
              </div>
            </motion.section>
          )}
        </AnimatePresence>

        <div className="stepDots" aria-label={`Step ${step + 1} of 4`}>
          {[0, 1, 2, 3].map((i) => (
            <button
              key={i}
              aria-label={`Go to step ${i + 1}`}
              aria-current={step === i ? "step" : undefined}
              className={step === i ? "dot active" : "dot"}
              onClick={() => go(i)}
            />
          ))}
        </div>
      </div>
    </motion.div>
  );
}
