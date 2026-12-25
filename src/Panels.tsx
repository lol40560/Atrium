import { LivingSettings } from "./ControlCenter";
import { CompatSection } from "./Compat";
import { EmulatorSettings } from "./Emulators";
import { AnimatePresence, motion, useIsPresent } from "framer-motion";
import { Collapsible, EASE, SPRING_PILL } from "./Motion";
import { ArtSettings } from "./Artwork";
import { MovieSettings } from "./Movies";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { useQuery } from "@tanstack/react-query";
import { X, Search, ArrowUpRight, FolderOpen, Plus, Copy, Check, RotateCcw } from "lucide-react";
import { useHardwareProfile } from "./Compat";
import { type HubItem, type Env, type CompatibilityReport, sync, label } from "./library";
import { forced, message, set, usePrefs } from "./runtime";
type Shared = { close: () => void; mock: boolean; refresh: () => void };
export function Modal({
  reduce,
  title,
  close,
  children,
  palette = false,
}: {
  title: string;
  reduce: boolean;
  close: () => void;
  children: ReactNode;
  palette?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const present = useIsPresent();
  useEffect(() => {
    const d = ref.current!;
    d.showModal();
    d.querySelector<HTMLInputElement>(".search input")?.focus();
    return () => d.close();
  }, []);
  return (
    <motion.dialog
      data-exit={!present}
      initial={
        reduce
          ? false
          : palette
            ? { opacity: 0, y: -16, scale: 0.97 }
            : { opacity: 0, x: "100%" }
      }
      animate={{ opacity: 1, x: 0, y: 0, scale: 1 }}
      exit={
        palette
          ? { opacity: 0, y: -12, scale: 0.98 }
          : { opacity: 0, x: "100%" }
      }
      transition={
        reduce
          ? { duration: 0 }
          : {
              type: "spring",
              stiffness: 420,
              damping: 34,
              opacity: { duration: 0.16 },
            }
      }
      ref={ref}
      aria-label={title}
      className={palette ? "palette" : ""}
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      onClick={(e) => {
        if (e.target === ref.current) close();
      }}
    >
      <section>
        <div className="row">
          <h2>{title}</h2>
          <button aria-label="Close" onClick={close}>
            <X />
          </button>
        </div>
        {children}
      </section>
    </motion.dialog>
  );
}
export function Palette({
  items,
  play,
}: {
  items: HubItem[];
  play: (g: HubItem) => void;
}) {
  const [q, search] = useState(""),
    [i, index] = useState(0);
  const results = items.filter((g) =>
    [
      g.title,
      g.movieMeta?.originalTitle,
      g.movieMeta?.year,
      g.emulatorMeta?.platform,
      g.emulatorMeta?.emulatorId,
    ]
      .join(" ")
      .toLowerCase()
      .includes(q.toLowerCase()),
  );
  useEffect(() => {
    document
      .querySelector(".result.active")
      ?.scrollIntoView({ block: "nearest" });
  }, [i]);
  return (
    <>
      <label className="search">
        <Search size={20} aria-hidden />
        <input
          aria-label="Search library"
          role="combobox"
          aria-expanded="true"
          aria-controls="matches"
          aria-activedescendant={results[i] ? "match-" + i : undefined}
          value={q}
          placeholder="Search your library"
          onChange={(e) => {
            search(e.target.value);
            index(0);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && results[i]) {
              e.preventDefault();
              play(results[i]);
            }
            if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault();
              index(
                Math.max(
                  0,
                  Math.min(
                    results.length - 1,
                    i + (e.key === "ArrowDown" ? 1 : -1),
                  ),
                ),
              );
            }
          }}
        />
      </label>
      <div className="results" role="listbox" id="matches">
        {results.map((g, n) => (
          <button
            role="option"
            aria-selected={n === i}
            id={"match-" + n}
            className={"result row " + (i === n ? "active" : "")}
            key={g.id}
            onMouseMove={() => index(n)}
            onClick={() => play(g)}
          >
            {i === n && (
              <motion.span
                className="resultActiveBg"
                layoutId="atrium-palette-active"
                transition={SPRING_PILL}
                aria-hidden="true"
              />
            )}
            {g.title}
            <small>{label(g)}</small>
          </button>
        ))}
        <AnimatePresence initial={false}>
          {!results.length && (
            <motion.p
              key="empty"
              initial={{ opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.16, ease: EASE }}
            >
              No matches
            </motion.p>
          )}
        </AnimatePresence>
      </div>
    </>
  );
}
export function Settings({
  mock,
  close,
  refresh,
  app,
  onReplayOnboarding,
  counts,
}: {
  app?: string;
  onReplayOnboarding?: () => void;
  counts?: {
    crossoverGames: number;
    nativeGames: number;
    roms: number;
    movies: number;
    consoleMode: boolean;
    offlineMode: boolean;
  };
} & Shared) {
  const p = usePrefs(),
    [custom, change] = useState(p.custom),
    [error, fail] = useState(""),
    [diagCopied, setDiagCopied] = useState(false);
  const hw = useHardwareProfile(mock);
  const update = useQuery({
    queryKey: ["update-check", mock],
    enabled: !mock && isTauri(),
    staleTime: 3600000,
    queryFn: () =>
      invoke<{
        currentVersion: string;
        latestVersion?: string | null;
        releaseUrl?: string | null;
        updateAvailable: boolean;
        configured: boolean;
      }>("check_for_updates"),
  });
  async function copyDiagnostics() {
    try {
      const report =
        mock || !isTauri()
          ? `### Atrium Diagnostic Report\n- **Atrium:** v1.0.0\n- **Hardware:** ${hw?.summary || "Preview Mac"}\n- **Library:** ${counts?.crossoverGames || 0} CrossOver · ${counts?.nativeGames || 0} macOS Native · ${counts?.roms || 0} ROMs · ${counts?.movies || 0} Movies\n- **Flags:** Mock Library: Yes\n`
          : await invoke<string>("diagnostic_report", {
              customCrossover: p.custom || null,
              customIina: p.iina || null,
              counts: {
                crossoverGames: counts?.crossoverGames ?? null,
                nativeGames: counts?.nativeGames ?? null,
                roms: counts?.roms ?? null,
                movies: counts?.movies ?? null,
                consoleMode: counts?.consoleMode ?? false,
                offlineMode: counts?.offlineMode ?? false,
                mockMode: mock,
              },
            });
      await navigator.clipboard.writeText(report);
      setDiagCopied(true);
      window.setTimeout(() => setDiagCopied(false), 2600);
    } catch (e) {
      fail(message(e));
    }
  }
  async function add() {
    try {
      const path = await invoke<string | null>("pick_app");
      if (path) {
        set({ paths: [...new Set([...p.paths, path])] });
        close();
      }
    } catch (e) {
      fail(message(e));
    }
  }
  return (
    <>
      <label className="row">
        Dev Mock Library
        <input
          type="checkbox"
          disabled={forced || !isTauri()}
          checked={mock}
          onChange={() => {
            set({ mock: !mock });
            close();
          }}
        />
      </label>
      <p>
        {forced
          ? "Enabled by VITE_MOCK_LIBRARY."
          : mock
            ? "Preview only. No apps launch or bottles change."
            : "Use sample games, streaming services and movies."}
      </p>
      <label className="row">
        Mute interface sounds
        <input
          type="checkbox"
          checked={p.muted}
          onChange={() => set({ muted: !p.muted })}
        />
      </label>
      <label className="row">
        Auto-pause Spotify when watching movies or TV
        <input
          type="checkbox"
          checked={p.autoPauseSpotify}
          onChange={(e) => set({ autoPauseSpotify: e.target.checked })}
        />
      </label>
      <LivingSettings mock={mock} />
      <EmulatorSettings mock={mock} refresh={refresh} />
      <ArtSettings mock={mock} />
      {!mock && (
        <>
          <MovieSettings />
          <h3>Game library</h3>
          <button className="wide" onClick={add}>
            <Plus />
            Add macOS App (.app)
          </button>
          <button
            className="wide"
            onClick={() => {
              refresh();
              close();
            }}
          >
            Rescan library
          </button>
          <label>
            CrossOver app path
            <input
              value={custom}
              onChange={(e) => change(e.target.value)}
              placeholder="/Applications/CrossOver.app"
            />
          </label>
          <p>
            {app || "CrossOver not found. Leave blank for automatic detection."}
          </p>
          <button
            className="wide"
            onClick={() => {
              set({ custom: custom.trim() });
              close();
            }}
          >
            Apply path
          </button>
        </>
      )}
      <section className="aboutBox">
        <h3>About &amp; Diagnostics</h3>
        <p>
          Atrium v{update.data?.currentVersion || "1.0.0"}
          {hw ? ` · ${hw.summary}` : ""}
        </p>
        {update.data?.updateAvailable && update.data.releaseUrl && (
          <button
            className="updatePill"
            onClick={() =>
              void invoke("open_release_url", {
                url: update.data!.releaseUrl,
              }).catch((e) => fail(message(e)))
            }
          >
            Update available: {update.data.latestVersion} · View on GitHub
            <ArrowUpRight size={14} />
          </button>
        )}
        {onReplayOnboarding && (
          <button
            className="wide"
            onClick={() => {
              close();
              onReplayOnboarding();
            }}
          >
            <RotateCcw size={15} />
            Replay Welcome Guide
          </button>
        )}
        <button className="wide" onClick={() => void copyDiagnostics()}>
          {diagCopied ? <Check size={15} /> : <Copy size={15} />}
          {diagCopied ? "Copied to clipboard" : "Copy Diagnostic Info"}
        </button>
      </section>
      {error && <p role="alert">{error}</p>}
    </>
  );
}
export function BottleSettingsDrawer({
  game,
  mock,
  close,
  refresh,
  scope,
  compatSummary,
}: Shared & { game: HubItem; scope: string; compatSummary?: CompatibilityReport }) {
  const p = usePrefs(),
    cx = game.crossoverMeta,
    name = cx?.bottleName,
    custom = p.custom;
  const [s, update] = useState<Env>(game.settings || {}),
    [error, fail] = useState(""),
    [busy, lock] = useState(false),
    [confirm, ask] = useState(false);
  const [text, edit] = useState(
    Object.entries(p.overrides[scope] || {})
      .map(([k, v]) => k + "=" + v)
      .join("\n"),
  );
  const status = useQuery({
    queryKey: ["status", name, custom],
    enabled: !!cx && !mock,
    queryFn: () => invoke<boolean>("bottle_status", { name, custom }),
    retry: false,
    refetchInterval: 5000,
  });
  async function run(fn: () => Promise<void>) {
    fail("");
    lock(true);
    try {
      await fn();
    } catch (e) {
      fail(message(e));
    } finally {
      lock(false);
    }
  }
  function save() {
    void run(async () => {
      const env: Env = {};
      for (const line of text.split("\n").filter((l) => l.trim())) {
        const at = line.indexOf("="),
          key = line.slice(0, at).trim();
        if (at < 1 || !/^([A-Z_][A-Z0-9_]*)$/.test(key))
          throw Error("Use one KEY=value per line.");
        env[key] = line.slice(at + 1);
      }
      const patch = Object.fromEntries(
        Object.entries(s).filter(([k, v]) => v !== game.settings?.[k]),
      );
      if (mock) set({ preview: s });
      else if (Object.keys(patch).length)
        await invoke("save_settings", { name, custom, patch });
      set({ overrides: { ...p.overrides, [scope]: env } });
      refresh();
      close();
    });
  }
  return (
    <>
      <p>
        {mock ? "Preview · " : ""}
        {cx
          ? name +
            " · " +
            (status.data
              ? "Running"
              : mock
                ? "Stopped"
                : status.isError
                  ? "Status unavailable"
                  : status.isPending
                    ? "Checking…"
                    : "Stopped")
          : game.nativeMeta?.installDir || game.nativeMeta?.appPath}
      </p>
      <fieldset disabled={busy}>
        {game.appMissing && game.nativeMeta && (
          <div className="missingAppBox">
            <p role="alert">
              App not found at its saved location. Relocate it or remove it from
              your library.
            </p>
            <button
              className="wide primary"
              disabled={mock}
              onClick={() =>
                void run(async () => {
                  const nextPath = await invoke<string | null>("pick_app");
                  if (!nextPath) return;
                  const oldPath = game.nativeMeta?.appPath;
                  set({
                    paths: [
                      ...new Set([
                        ...p.paths.filter((x) => x !== oldPath),
                        nextPath,
                      ]),
                    ],
                  });
                  refresh();
                  close();
                })
              }
            >
              Relocate…
            </button>
            <button
              className="wide danger"
              onClick={() => {
                const oldPath = game.nativeMeta?.appPath;
                set({ paths: p.paths.filter((x) => x !== oldPath) });
                refresh();
                close();
              }}
            >
              Remove
            </button>
          </div>
        )}
        <button
          className="wide"
          onClick={() => set({ pins: { ...p.pins, [scope]: !game.pinned } })}
        >
          {game.pinned ? "Unpin from Home" : "Pin to Home"}
        </button>
        {cx && (
          <>
            <h3>Bottle settings</h3>
            <label className="row">
              Graphics Backend
              <select
                value={s.CX_GRAPHICS_BACKEND || "auto"}
                onChange={(e) =>
                  update({ ...s, CX_GRAPHICS_BACKEND: e.target.value })
                }
              >
                {["auto", "d3dmetal", "dxmt", "dxvk", "wined3d"].map((v) => (
                  <option key={v} value={v}>
                    {v.toUpperCase()}
                  </option>
                ))}
              </select>
            </label>
            <label className="row">
              Sync Mode
              <select
                value={sync(s)}
                onChange={(e) =>
                  update({
                    ...s,
                    WINEMSYNC: e.target.value === "msync" ? "1" : "0",
                    WINEESYNC: e.target.value === "esync" ? "1" : "0",
                  })
                }
              >
                <option value="msync">MSync</option>
                <option value="esync">ESync</option>
                <option value="none">None</option>
              </select>
            </label>
            {Object.entries({
              MTL_HUD_ENABLED: "Metal HUD",
              ROSETTA_ADVERTISE_AVX: "Rosetta AVX",
            }).map(([key, title]) => (
              <label className="row" key={key}>
                {title}
                <input
                  type="checkbox"
                  checked={s[key] === "1"}
                  onChange={(e) =>
                    update({ ...s, [key]: e.target.checked ? "1" : "0" })
                  }
                />
              </label>
            ))}
            <Collapsible title="Advanced">
              <label className="row">
                MetalFX
                <input
                  type="checkbox"
                  checked={s.D3DM_ENABLE_METALFX === "1"}
                  onChange={(e) =>
                    update({
                      ...s,
                      D3DM_ENABLE_METALFX: e.target.checked ? "1" : "0",
                    })
                  }
                />
              </label>
            </Collapsible>
            <label>
              Per-game environment overrides
              <textarea
                value={text}
                onChange={(e) => edit(e.target.value)}
                placeholder="KEY=value"
              />
            </label>
            <p>Only for this launch process. Stored locally in plain text.</p>

            <AnimatePresence mode="wait" initial={false}>
              {confirm ? (
                <motion.div
                  key="confirm"
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={{ duration: 0.18, ease: EASE }}
                >
                  <p role="alert">
                    Stop all apps in {name}? Unsaved work may be lost.
                  </p>
                  <button
                    className="wide danger"
                    onClick={() =>
                      run(async () => {
                        await invoke("kill_bottle", { name, custom });
                        ask(false);
                        await status.refetch();
                      })
                    }
                  >
                    Stop all apps
                  </button>
                  <button className="wide" onClick={() => ask(false)}>
                    Cancel
                  </button>
                </motion.div>
              ) : (
                <motion.div
                  key="idle"
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: -4 }}
                  transition={{ duration: 0.18, ease: EASE }}
                >
                  <button
                    className="wide danger"
                    disabled={mock}
                    onClick={() => ask(true)}
                  >
                    Kill Bottle
                  </button>
                </motion.div>
              )}
            </AnimatePresence>
            <button
              className="wide"
              disabled={mock}
              onClick={() => run(() => invoke("open_crossover", { custom }))}
            >
              Open in CrossOver
              <ArrowUpRight />
            </button>
          </>
        )}
        <button
          className="wide"
          disabled={mock}
          onClick={() => run(() => invoke("reveal", { id: game.id }))}
        >
          Reveal in Finder
          <FolderOpen />
        </button>
      </fieldset>
      <CompatSection
        item={game}
        mock={mock}
        scope={scope}
        summary={compatSummary}
        refresh={refresh}
      />
      <div className="save">
        {error && <p role="alert">{error}</p>}
        {cx && (
          <button disabled={busy} className="primary wide" onClick={save}>
            Save changes
          </button>
        )}
      </div>
    </>
  );
}
