import { LivingSettings } from "./ControlCenter";
import { CompatSection } from "./Compat";
import { EmulatorSettings } from "./Emulators";
import { AnimatePresence, motion, useIsPresent } from "framer-motion";
import { Collapsible, EASE, SPRING_PILL } from "./Motion";
import { ArtSettings } from "./Artwork";
import { MovieSettings } from "./Movies";
import { GroupMembershipControl } from "./Groups";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { useQuery } from "@tanstack/react-query";
import { X, Search, ArrowUpRight, FolderOpen, Plus, Copy, Check, RotateCcw, Play, Trash2, Pin, Image as ImageIcon } from "lucide-react";
import { useHardwareProfile } from "./Compat";
import { type HubItem, type Env, type CompatibilityReport, type ResolutionOverride, sync, label } from "./library";
import { forced, message, set, usePrefs } from "./runtime";
import { LANGUAGE_OPTIONS, type LanguagePref, useT } from "./i18n";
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
  const { t } = useT();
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
          placeholder={t("empty.searchPlaceholder")}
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
              {t("empty.noMatches")}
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
    { t } = useT(),
    [custom, change] = useState(p.custom),
    [error, fail] = useState(""),
    [diagCopied, setDiagCopied] = useState(false),
    [cacheMsg, setCacheMsg] = useState("");
  const hw = useHardwareProfile(mock);
  const storage = useQuery({
    queryKey: ["storage-summary", mock],
    staleTime: 15000,
    queryFn: () =>
      mock || !isTauri()
        ? {
            artworkBytes: 18_400_000,
            metadataBytes: 2_100_000,
            steamCacheBytes: 42_000_000,
            totalBytes: 62_500_000,
          }
        : invoke<{
            artworkBytes: number;
            metadataBytes: number;
            steamCacheBytes: number;
            totalBytes: number;
          }>("storage_summary"),
  });
  const fmtMb = (b: number) =>
    b >= 1_000_000_000
      ? (b / 1_000_000_000).toFixed(2) + " GB"
      : b >= 1_000_000
        ? (b / 1_000_000).toFixed(1) + " MB"
        : b > 0
          ? Math.max(1, Math.round(b / 1000)) + " KB"
          : "0 MB";
  async function clearCacheTarget(target: "artwork" | "metadata" | "steam_cache") {
    setCacheMsg("");
    if (mock || !isTauri()) {
      setCacheMsg("Preview · Cache cleared.");
      return;
    }
    try {
      const freed = await invoke<number>("clear_caches", { targets: [target] });
      setCacheMsg(`Freed ${fmtMb(freed)}.`);
      void storage.refetch();
    } catch (e) {
      fail(message(e));
    }
  }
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
          ? `### Atrium Diagnostic Report\n- **Atrium:** v1.3.1\n- **Hardware:** ${hw?.summary || "Preview Mac"}\n- **Library:** ${counts?.crossoverGames || 0} CrossOver · ${counts?.nativeGames || 0} macOS Native · ${counts?.roms || 0} ROMs · ${counts?.movies || 0} Movies\n- **Flags:** Mock Library: Yes\n`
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
      <div className="settingsSectionLabel">General</div>
      <div className="settingsGroup">
        <label className="row">
          {t("settings.language")}
          <select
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
        </label>
        <label className="row">
          Reduce Motion
          <input
            type="checkbox"
            checked={p.reduce}
            onChange={() => set({ reduce: !p.reduce })}
          />
        </label>
        <label className="row">
          {t("settings.devMock")}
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
      </div>

      <div className="settingsSectionLabel">Playback &amp; Audio</div>
      <div className="settingsGroup">
        <label className="row">
          {t("settings.muteSounds")}
          <input
            type="checkbox"
            checked={p.muted}
            onChange={() => set({ muted: !p.muted })}
          />
        </label>
        <label className="row">
          {t("settings.autoPauseSpotify")}
          <input
            type="checkbox"
            checked={p.autoPauseSpotify}
            onChange={(e) => set({ autoPauseSpotify: e.target.checked })}
          />
        </label>
        <label className="row">
          {t("overlay.hotkeyLabel")}
          <select
            aria-label={t("overlay.hotkeyLabel")}
            value={p.overlayHotkey || "Cmd+Shift+G"}
            onChange={(e) => {
              const val = e.target.value;
              set({ overlayHotkey: val });
              if (!mock && isTauri()) {
                void invoke("set_overlay_hotkey", { hotkey: val }).catch((err) =>
                  fail(message(err)),
                );
              }
            }}
          >
            <option value="Cmd+Shift+G">⌘⇧G</option>
            <option value="Opt+Space">⌥Space</option>
            <option value="Cmd+Shift+O">⌘⇧O</option>
            <option value="Ctrl+Shift+G">⌃⇧G</option>
            <option value="F12">F12</option>
            <option value="off">Off</option>
          </select>
        </label>
        <p>{t("overlay.hotkeyHint")}</p>
        {!mock && isTauri() && (
          <button
            className="settingsInlineBtn"
            onClick={() => void invoke("toggle_game_overlay")}
          >
            {t("overlay.testOverlay")}
          </button>
        )}
      </div>

      <div className="settingsSectionLabel">Library &amp; Emulators</div>
      <div className="settingsGroup">
        <div className="settingsGroupItem">
          <LivingSettings mock={mock} />
        </div>
        <div className="settingsGroupItem">
          <EmulatorSettings mock={mock} refresh={refresh} />
        </div>
        <div className="settingsGroupItem">
          <Collapsible title={t("settings.storageCache")}>
            <p>
              Safe cleanup — never touches game saves, bottle configs, or active
              downloads.
            </p>
            <div className="row compactRow">
              <span>Artwork cache</span>
              <small>{fmtMb(storage.data?.artworkBytes || 0)}</small>
            </div>
            <button
              className="settingsInlineBtn"
              onClick={() => void clearCacheTarget("artwork")}
            >
              <Trash2 size={14} />
              Clear Artwork Cache
            </button>
            <div className="row compactRow" style={{ marginTop: 10 }}>
              <span>Metadata &amp; compat cache</span>
              <small>{fmtMb(storage.data?.metadataBytes || 0)}</small>
            </div>
            <button
              className="settingsInlineBtn"
              onClick={() => void clearCacheTarget("metadata")}
            >
              <Trash2 size={14} />
              Clear Metadata Cache
            </button>
            <div className="row compactRow" style={{ marginTop: 10 }}>
              <span>Steam HTTP cache</span>
              <small>{fmtMb(storage.data?.steamCacheBytes || 0)}</small>
            </div>
            <button
              className="settingsInlineBtn"
              onClick={() => void clearCacheTarget("steam_cache")}
            >
              <Trash2 size={14} />
              Clear Steam HTTP Cache
            </button>
            {cacheMsg && (
              <p className="compatStatusMsg" role="status">
                {cacheMsg}
              </p>
            )}
          </Collapsible>
        </div>
        {!mock && (
          <>
            <div className="settingsGroupItem">
              <Collapsible title="Local Movies">
                <MovieSettings />
              </Collapsible>
            </div>
            <div className="settingsGroupItem">
              <Collapsible title="Game Library">
                <button className="wide" onClick={add}>
                  <Plus size={15} />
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
                <label style={{ marginTop: 10 }}>
                  CrossOver app path
                  <input
                    value={custom}
                    onChange={(e) => change(e.target.value)}
                    placeholder="/Applications/CrossOver.app"
                  />
                </label>
                <p>
                  {app ||
                    "CrossOver not found. Leave blank for automatic detection."}
                </p>
                <button
                  className="settingsInlineBtn"
                  onClick={() => {
                    set({ custom: custom.trim() });
                    close();
                  }}
                >
                  Apply path
                </button>
              </Collapsible>
            </div>
          </>
        )}
      </div>

      <div className="settingsSectionLabel">Artwork &amp; Integrations</div>
      <div className="settingsGroup">
        <ArtSettings mock={mock} />
      </div>

      <div className="settingsSectionLabel">About &amp; Diagnostics</div>
      <div className="settingsGroup">
        <div className="settingsField">
          <p style={{ margin: 0, color: "var(--muted)", fontSize: 13 }}>
            Atrium v{update.data?.currentVersion || "1.4.0"}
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
          <div className="flex gap-2" style={{ marginTop: 10, flexWrap: "wrap" }}>
            {onReplayOnboarding && (
              <button
                className="settingsInlineBtn"
                style={{ margin: 0 }}
                onClick={() => {
                  close();
                  onReplayOnboarding();
                }}
              >
                <RotateCcw size={14} />
                Replay Welcome Guide
              </button>
            )}
            <button
              className="settingsInlineBtn"
              style={{ margin: 0 }}
              onClick={() => void copyDiagnostics()}
            >
              {diagCopied ? <Check size={14} /> : <Copy size={14} />}
              {diagCopied ? "Copied to clipboard" : "Copy Diagnostic Info"}
            </button>
          </div>
        </div>
      </div>
      {error && <p role="alert">{error}</p>}
    </>
  );
}
const RES_PRESETS: { value: string; label: string; w?: number; h?: number }[] = [
  { value: "default", label: "Game Default" },
  { value: "1280x720", label: "1280×720 (720p)", w: 1280, h: 720 },
  { value: "1600x900", label: "1600×900 (900p)", w: 1600, h: 900 },
  { value: "1920x1080", label: "1920×1080 (1080p)", w: 1920, h: 1080 },
  { value: "1920x1200", label: "1920×1200 (16:10)", w: 1920, h: 1200 },
  { value: "2560x1440", label: "2560×1440 (1440p)", w: 2560, h: 1440 },
  { value: "2560x1600", label: "2560×1600 (16:10)", w: 2560, h: 1600 },
  { value: "3840x2160", label: "3840×2160 (4K)", w: 3840, h: 2160 },
  { value: "custom", label: "Custom…" },
];
function presetKeyFor(res?: ResolutionOverride): string {
  if (!res?.width || !res?.height) return "default";
  const match = RES_PRESETS.find((r) => r.w === res.width && r.h === res.height);
  return match ? match.value : "custom";
}
export type DetailTab = "overview" | "engine" | "compat";

export function BottleSettingsDrawer({
  game,
  mock,
  close,
  refresh,
  scope,
  compatSummary,
  onPlay,
  initialTab = "overview",
  onTabChange,
  onCustomizeArt,
  variantSelector,
}: Shared & {
  game: HubItem;
  scope: string;
  compatSummary?: CompatibilityReport;
  onPlay?: () => void;
  initialTab?: DetailTab;
  onTabChange?: (t: DetailTab) => void;
  onCustomizeArt?: () => void;
  variantSelector?: ReactNode;
}) {
  const p = usePrefs(),
    { t } = useT(),
    cx = game.crossoverMeta,
    name = cx?.bottleName,
    custom = p.custom;
  const availableTabs: DetailTab[] = cx
    ? ["overview", "engine", "compat"]
    : ["overview", "compat"];
  const safeInitial = availableTabs.includes(initialTab)
    ? initialTab
    : "overview";
  const [activeTab, setActiveTab] = useState<DetailTab>(safeInitial);
  useEffect(() => {
    const next = availableTabs.includes(initialTab) ? initialTab : "overview";
    setActiveTab(next);
  }, [initialTab, game.id]);
  const switchDetailTab = (next: DetailTab) => {
    setActiveTab(next);
    onTabChange?.(next);
  };
  const hasCompatDot =
    (compatSummary?.recommendedCrossOver?.diffs.length || 0) > 0;
  const [uninstallConfirm, setUninstallConfirm] = useState(false);
  const [uninstallMsg, setUninstallMsg] = useState("");
  const sizeBytes = game.crossoverMeta?.sizeOnDiskBytes || 0;
  const sizeLabel =
    sizeBytes >= 1_000_000_000
      ? (sizeBytes / 1_000_000_000).toFixed(1) + " GB"
      : sizeBytes >= 1_000_000
        ? Math.round(sizeBytes / 1_000_000) + " MB"
        : "local files";
  const displayQuery = useQuery({
    queryKey: ["display-info", mock],
    enabled: !!cx,
    staleTime: 60000,
    queryFn: () =>
      mock || !isTauri()
        ? {
            width: 2560,
            height: 1664,
            refreshHz: 60,
            isRetina: true,
            label: "2560×1664 Retina · 60Hz",
            recommendedWidth: 1920,
            recommendedHeight: 1200,
          }
        : invoke<{
            width: number;
            height: number;
            refreshHz?: number | null;
            isRetina: boolean;
            label: string;
            recommendedWidth: number;
            recommendedHeight: number;
          } | null>("display_info"),
  });
  const savedRes = p.resolutions[scope] || {};
  const [resPreset, setResPreset] = useState(() => presetKeyFor(savedRes));
  const [customW, setCustomW] = useState(savedRes.width ? String(savedRes.width) : "1920");
  const [customH, setCustomH] = useState(savedRes.height ? String(savedRes.height) : "1080");
  const [windowMode, setWindowMode] = useState<
    "default" | "fullscreen" | "borderless" | "windowed"
  >(savedRes.windowMode || "default");
  const [extraArgs, setExtraArgs] = useState(savedRes.extraArgs || "");
  const [s, update] = useState<Env>(game.settings || {}),
    [error, fail] = useState(""),
    [busy, lock] = useState(false),
    [confirm, ask] = useState(false);
  const retinaQuery = useQuery({
    queryKey: ["retina", name, mock],
    enabled: !!cx && !mock && isTauri(),
    queryFn: () => invoke<boolean>("get_retina_mode", { name }),
    retry: false,
  });
  const [retinaDraft, setRetinaDraft] = useState<boolean | null>(null);
  const retinaOn = retinaDraft ?? retinaQuery.data ?? false;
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
      let nextRes: ResolutionOverride = {
        windowMode: windowMode !== "default" ? windowMode : undefined,
        extraArgs: extraArgs.trim() || undefined,
      };
      if (resPreset === "custom") {
        const w = Number(customW);
        const h = Number(customH);
        if (
          !Number.isInteger(w) ||
          !Number.isInteger(h) ||
          w < 640 ||
          w > 7680 ||
          h < 480 ||
          h > 4320
        ) {
          throw Error("Custom resolution must be between 640×480 and 7680×4320.");
        }
        nextRes.width = w;
        nextRes.height = h;
      } else if (resPreset !== "default") {
        const preset = RES_PRESETS.find((r) => r.value === resPreset);
        if (preset?.w && preset?.h) {
          nextRes.width = preset.w;
          nextRes.height = preset.h;
        }
      }
      if (mock) set({ preview: s });
      else if (Object.keys(patch).length)
        await invoke("save_settings", { name, custom, patch });
      if (!mock && name && retinaDraft !== null && retinaDraft !== retinaQuery.data) {
        await invoke("set_retina_mode", { name, custom, enabled: retinaDraft });
        void retinaQuery.refetch();
      }
      set({
        overrides: { ...p.overrides, [scope]: env },
        resolutions: { ...p.resolutions, [scope]: nextRes },
      });
      refresh();
      close();
    });
  }
  return (
    <>
      <div className="drawerInlineStatus">
        <span
          className={
            "drawerStatusDot " +
            (cx && status.data
              ? "running"
              : cx && status.isError
                ? "warn"
                : "idle")
          }
          aria-hidden="true"
        />
        <strong>{cx ? name : game.nativeMeta ? "macOS Native" : game.title}</strong>
        <span>
          {mock ? "Preview · " : ""}
          {cx
            ? status.data
              ? "Running"
              : mock
                ? "Stopped"
                : status.isError
                  ? "Unknown"
                  : status.isPending
                    ? "Checking…"
                    : "Stopped"
            : "Ready"}
        </span>
      </div>
      <div className="drawerTabs" role="tablist" aria-label="Game details sections">
        {availableTabs.map((tabId) => {
          const tabLabel =
            tabId === "overview"
              ? t("drawer.tabOverview")
              : tabId === "engine"
                ? t("drawer.tabDisplayEngine")
                : t("drawer.tabCompat");
          return (
            <button
              key={tabId}
              role="tab"
              data-detail-tab={tabId}
              aria-selected={activeTab === tabId}
              onClick={() => switchDetailTab(tabId)}
            >
              {activeTab === tabId && (
                <motion.span
                  className="drawerTabPill"
                  layoutId="detail-drawer-tab"
                  transition={SPRING_PILL}
                  aria-hidden="true"
                />
              )}
              <span>{tabLabel}</span>
              {tabId === "compat" && hasCompatDot && (
                <span className="drawerTabDot" aria-hidden="true" />
              )}
            </button>
          );
        })}
      </div>

      <AnimatePresence mode="wait" initial={false}>
        <motion.div
          key={activeTab}
          initial={{ opacity: 0, y: 6 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: -4 }}
          transition={{ duration: 0.16, ease: EASE }}
        >
          {activeTab === "overview" && (
            <fieldset disabled={busy}>
              {game.appMissing && game.nativeMeta && (
                <div className="missingAppBox">
                  <p role="alert">
                    App not found at its saved location. Relocate it or remove
                    it from your library.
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
              {onPlay && !game.appMissing && (
                <button
                  className="wide primary"
                  disabled={!!game.offlineDrive}
                  onClick={onPlay}
                >
                  <Play size={16} fill="currentColor" />
                  {t("hero.play")}
                </button>
              )}
              <div className="quickActionGrid">
                <button
                  className="quickActionTile"
                  onClick={() =>
                    set({ pins: { ...p.pins, [scope]: !game.pinned } })
                  }
                >
                  <Pin size={16} fill={game.pinned ? "currentColor" : "none"} />
                  <span>{game.pinned ? t("hero.unpin") : t("hero.pin")}</span>
                </button>
                {onCustomizeArt && (
                  <button className="quickActionTile" onClick={onCustomizeArt}>
                    <ImageIcon size={16} />
                    <span>Artwork</span>
                  </button>
                )}
                <button
                  className="quickActionTile"
                  disabled={mock}
                  onClick={() => run(() => invoke("reveal", { id: game.id }))}
                >
                  <FolderOpen size={16} />
                  <span>Finder</span>
                </button>
                {cx && (
                  <button
                    className="quickActionTile"
                    disabled={mock}
                    onClick={() =>
                      run(() => invoke("open_crossover", { custom }))
                    }
                  >
                    <ArrowUpRight size={16} />
                    <span>CrossOver</span>
                  </button>
                )}
              </div>
              {variantSelector}
              <div style={{ marginTop: 12, marginBottom: 10 }}>
                <GroupMembershipControl itemId={game.id} scope="games" />
              </div>
              {(cx || game.nativeMeta) && !game.appMissing && (
                <AnimatePresence mode="wait" initial={false}>
                  {uninstallConfirm ? (
                    <motion.div
                      key="uninstall-confirm"
                      className="uninstallBox"
                      initial={{ opacity: 0, y: 4 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, y: -4 }}
                      transition={{ duration: 0.18, ease: EASE }}
                    >
                      <p role="alert">
                        {t("drawer.uninstallConfirm", {
                          title: game.title,
                          size: sizeLabel,
                        })}
                      </p>
                      <button
                        className="wide danger"
                        onClick={() =>
                          void run(async () => {
                            if (mock || !isTauri()) {
                              setUninstallMsg(
                                `Preview · Moved ${game.title} to Trash.`,
                              );
                              setUninstallConfirm(false);
                              return;
                            }
                            const res = await invoke<{
                              freedBytes: number;
                              message: string;
                            }>("uninstall_game", {
                              id: game.id,
                              mode: "trash",
                              custom,
                            });
                            setUninstallMsg(res.message);
                            setUninstallConfirm(false);
                            refresh();
                            close();
                          })
                        }
                      >
                        <Trash2 size={15} />
                        {t("drawer.uninstallTrash")}
                      </button>
                      {(cx || game.nativeMeta?.steamAppId) && (
                        <button
                          className="wide"
                          onClick={() =>
                            void run(async () => {
                              if (mock || !isTauri()) {
                                setUninstallMsg(
                                  `Preview · Opened Steam uninstall.`,
                                );
                                setUninstallConfirm(false);
                                return;
                              }
                              const res = await invoke<{
                                freedBytes: number;
                                message: string;
                              }>("uninstall_game", {
                                id: game.id,
                                mode: "steam",
                                custom,
                              });
                              setUninstallMsg(res.message);
                              setUninstallConfirm(false);
                            })
                          }
                        >
                          <ArrowUpRight size={15} />
                          {t("drawer.uninstallSteam")}
                        </button>
                      )}
                      {game.nativeMeta && !game.nativeMeta.steamAppId && (
                        <button
                          className="wide"
                          onClick={() => {
                            const oldPath = game.nativeMeta?.appPath;
                            set({ paths: p.paths.filter((x) => x !== oldPath) });
                            setUninstallConfirm(false);
                            refresh();
                            close();
                          }}
                        >
                          {t("drawer.removeFromAtrium")}
                        </button>
                      )}
                      <button
                        className="wide"
                        onClick={() => setUninstallConfirm(false)}
                      >
                        {t("modal.cancel")}
                      </button>
                    </motion.div>
                  ) : (
                    <motion.div
                      key="uninstall-idle"
                      initial={{ opacity: 0, y: 4 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, y: -4 }}
                      transition={{ duration: 0.18, ease: EASE }}
                    >
                      <button
                        className="wide danger"
                        onClick={() => {
                          setUninstallMsg("");
                          setUninstallConfirm(true);
                        }}
                      >
                        <Trash2 size={15} />
                        {t("drawer.uninstall")}
                      </button>
                    </motion.div>
                  )}
                </AnimatePresence>
              )}
              {uninstallMsg && <p role="status">{uninstallMsg}</p>}
            </fieldset>
          )}

          {activeTab === "engine" && cx && (
            <fieldset disabled={busy}>
              <h3>{t("drawer.displayRes")}</h3>
              {displayQuery.data && (
                <p style={{ marginBottom: 8 }}>
                  Display: <code>{displayQuery.data.label}</code> · Rec:{" "}
                  <code>
                    {displayQuery.data.recommendedWidth}×
                    {displayQuery.data.recommendedHeight}
                  </code>
                </p>
              )}
              <div className="insetGroup">
                <label className="row">
                  {t("drawer.resolution")}
                  <select
                    value={resPreset}
                    onChange={(e) => setResPreset(e.target.value)}
                  >
                    {displayQuery.data && (
                      <option
                        value={`${displayQuery.data.recommendedWidth}x${displayQuery.data.recommendedHeight}`}
                      >
                        Recommended ({displayQuery.data.recommendedWidth}×
                        {displayQuery.data.recommendedHeight})
                      </option>
                    )}
                    {RES_PRESETS.filter(
                      (r) =>
                        !displayQuery.data ||
                        r.value !==
                          `${displayQuery.data.recommendedWidth}x${displayQuery.data.recommendedHeight}`,
                    ).map((r) => (
                      <option key={r.value} value={r.value}>
                        {r.label}
                      </option>
                    ))}
                  </select>
                </label>
                {resPreset === "custom" && (
                  <div className="resCustomRow" style={{ paddingBottom: 10 }}>
                    <input
                      type="number"
                      aria-label="Width"
                      min={640}
                      max={7680}
                      value={customW}
                      onChange={(e) => setCustomW(e.target.value)}
                      placeholder="1920"
                    />
                    <span>×</span>
                    <input
                      type="number"
                      aria-label="Height"
                      min={480}
                      max={4320}
                      value={customH}
                      onChange={(e) => setCustomH(e.target.value)}
                      placeholder="1080"
                    />
                  </div>
                )}
                <label className="row">
                  {t("drawer.displayMode")}
                  <select
                    value={windowMode}
                    onChange={(e) =>
                      setWindowMode(
                        e.target.value as
                          | "default"
                          | "fullscreen"
                          | "borderless"
                          | "windowed",
                      )
                    }
                  >
                    <option value="default">Game Default</option>
                    <option value="fullscreen">Fullscreen</option>
                    <option value="borderless">Borderless Window</option>
                    <option value="windowed">Windowed</option>
                  </select>
                </label>
              </div>
              <label>
                Extra launch arguments
                <input
                  value={extraArgs}
                  onChange={(e) => setExtraArgs(e.target.value)}
                  placeholder="-dx11"
                />
              </label>
              <p>
                Patches Unreal <code>GameUserSettings.ini</code> automatically
                (fixes Hogwarts Legacy &amp; UE4/UE5 resolution locks).
              </p>
              <h3>{t("drawer.bottleSettings")}</h3>
              <div className="insetGroup">
                <label className="row">
                  {t("drawer.retinaMode")}
                  <input
                    type="checkbox"
                    checked={retinaOn}
                    onChange={(e) => setRetinaDraft(e.target.checked)}
                  />
                </label>
                <label className="row">
                  {t("drawer.graphicsBackend")}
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
                  {t("drawer.syncMode")}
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
              </div>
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
                      {t("drawer.stopAllApps")}
                    </button>
                    <button className="wide" onClick={() => ask(false)}>
                      {t("modal.cancel")}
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
                      {t("drawer.killBottle")}
                    </button>
                  </motion.div>
                )}
              </AnimatePresence>
            </fieldset>
          )}

          {activeTab === "compat" && (
            <CompatSection
              item={game}
              mock={mock}
              scope={scope}
              summary={compatSummary}
              refresh={refresh}
            />
          )}
        </motion.div>
      </AnimatePresence>

      <div className="save">
        {error && <p role="alert">{error}</p>}
        {cx && activeTab === "engine" && (
          <button disabled={busy} className="primary wide" onClick={save}>
            {t("drawer.saveChanges")}
          </button>
        )}
      </div>
    </>
  );
}
