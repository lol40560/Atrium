import { useState, useEffect, useRef } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "framer-motion";
import { Collapsible, EASE, SPRING_PILL } from "./Motion";
import {
  Gamepad2,
  Check,
  Headphones,
  Monitor,
  SlidersHorizontal,
  Sparkles,
  BatteryMedium,
  RotateCw,
  X,
} from "lucide-react";
import { message, usePrefs, set } from "./runtime";
import type { ConsoleModeStatus, RunningApp, WorkAppRule } from "./library";

const COMMON_WORK_APPS: { appName: string; bundleId: string; label: string }[] = [
  { appName: "Visual Studio Code", bundleId: "com.microsoft.VSCode", label: "VS Code" },
  { appName: "Cursor", bundleId: "com.todesktop.230313mzl4w4u92", label: "Cursor" },
  { appName: "Xcode", bundleId: "com.apple.dt.Xcode", label: "Xcode" },
  { appName: "Google Chrome", bundleId: "com.google.Chrome", label: "Chrome" },
  { appName: "Arc", bundleId: "company.thebrowser.Browser", label: "Arc" },
  { appName: "Slack", bundleId: "com.tinyspeck.slackmacgap", label: "Slack" },
  { appName: "Discord", bundleId: "com.hnc.Discord", label: "Discord" },
  { appName: "Notion", bundleId: "notion.id", label: "Notion" },
  { appName: "Terminal", bundleId: "com.apple.Terminal", label: "Terminal" },
];

const MOCK_RUNNING_APPS: RunningApp[] = [
  { appName: "Visual Studio Code", bundleId: "com.microsoft.VSCode" },
  { appName: "Arc", bundleId: "company.thebrowser.Browser" },
  { appName: "Slack", bundleId: "com.tinyspeck.slackmacgap" },
  { appName: "Terminal", bundleId: "com.apple.Terminal" },
];

type Output = { id: number; name: string; active: boolean };
type Pad = { name: string; battery: number | null };
export function useDevices(mock: boolean, connected: boolean) {
  const client = useQueryClient();
  const [focused, setFocused] = useState(
    () => !document.hidden && document.hasFocus(),
  );
  useEffect(() => {
    const sync = () => setFocused(!document.hidden && document.hasFocus());
    window.addEventListener("focus", sync);
    window.addEventListener("blur", sync);
    document.addEventListener("visibilitychange", sync);
    return () => {
      window.removeEventListener("focus", sync);
      window.removeEventListener("blur", sync);
      document.removeEventListener("visibilitychange", sync);
    };
  }, []);
  const drives = useQuery({
    queryKey: ["volumes"],
    enabled: !mock,
    queryFn: () => invoke<string[]>("mounted_volumes"),
    refetchInterval: !mock && focused ? 2000 : false,
    refetchOnWindowFocus: true,
  });
  const last = useRef<string | undefined>(undefined);
  useEffect(() => {
    if (mock || !drives.data) return;
    const key = JSON.stringify(drives.data);
    if (last.current !== undefined && last.current !== key) {
      for (const name of ["library", "movies"])
        void client.invalidateQueries({ queryKey: [name] });
    }
    last.current = key;
  }, [mock, drives.data, client]);
  useEffect(() => {
    if (mock || !isTauri()) return;
    const listeners = [
      listen(
        "movie-exited",
        () => void client.invalidateQueries({ queryKey: ["movies"] }),
      ),
      listen<{
        id: string;
        positionSecs?: number | null;
        runtimeMinutes?: number | null;
      }>("movie-progress-updated", (event) => {
        const { id, positionSecs, runtimeMinutes } = event.payload;
        client.setQueriesData<{
          movies: Array<{
            id: string;
            movieMeta: Record<string, unknown>;
          }>;
          warnings: string[];
        }>({ queryKey: ["movies"] }, (old) => {
          if (!old) return old;
          return {
            ...old,
            movies: old.movies.map((m) =>
              m.id !== id
                ? m
                : {
                    ...m,
                    movieMeta: {
                      ...m.movieMeta,
                      ...(positionSecs != null ? { positionSecs } : {}),
                      ...(runtimeMinutes != null ? { runtimeMinutes } : {}),
                    },
                  },
            ),
          };
        });
        void client.invalidateQueries({ queryKey: ["movies"] });
      }),
      listen(
        "playtime-updated",
        () => void client.invalidateQueries({ queryKey: ["playtime"] }),
      ),
    ];
    return () => {
      for (const p of listeners) void p.then((stop) => stop());
    };
  }, [mock, client]);
  const demoNetworkOffline = usePrefs((p) => p.demoNetworkOffline);
  const network = useQuery({
    queryKey: ["network", mock, mock ? demoNetworkOffline : false],
    queryFn: () =>
      mock ? !demoNetworkOffline : invoke<boolean>("network_online"),
    refetchInterval: !mock && focused ? 15000 : false,
    refetchOnWindowFocus: true,
    staleTime: mock ? Infinity : 10000,
  });
  const pads = useQuery({
    queryKey: ["controllers", mock, connected],
    queryFn: () =>
      mock
        ? [{ name: "DualSense Wireless Controller", battery: 78 }]
        : invoke<Pad[]>("controllers"),
    refetchInterval: !mock && focused ? 60000 : false,
    refetchOnWindowFocus: true,
  });
  const playtime = useQuery({
    queryKey: ["playtime", mock],
    queryFn: async (): Promise<
      Record<string, { totalSeconds: number; steamLastPlayed?: number | null }>
    > =>
      mock
        ? {
            "cx:Steam:1245620": { totalSeconds: 52200 },
            "mac:Roblox": { totalSeconds: 2700 },
            "emu:ps2:shadow-of-the-colossus": { totalSeconds: 23400 },
            "emu:switch:zelda-totk": { totalSeconds: 65520 },
          }
        : invoke("playtime"),
    refetchInterval: !mock && focused ? 30000 : false,
    refetchOnWindowFocus: true,
  });
  return {
    pads: pads.data || [],
    played: playtime.data || {},
    online: network.data ?? true,
  };
}
const EMPTY_CONSOLE: ConsoleModeStatus = {
  enabled: false,
  hiddenCount: 0,
  quitRequestedCount: 0,
  restoredHiddenCount: 0,
  quitAppsToRestore: [],
};

function extraProtectedNames() {
  const custom = usePrefs.getState().customEmulators;
  const names: string[] = [];
  for (const emu of custom) {
    if (emu.name.trim()) names.push(emu.name.trim());
    const stem = emu.binaryPath
      .split("/")
      .pop()
      ?.replace(/\.app$/i, "")
      .trim();
    if (stem) names.push(stem);
  }
  return names;
}

export function useConsole(
  mock: boolean,
  notify: (s: string, ms?: number) => void,
) {
  const p = usePrefs();
  const [busy, setBusy] = useState(false);
  const [restoreApps, setRestoreApps] = useState<RunningApp[]>([]);
  const client = useQueryClient();
  const key = ["console", mock];
  const { data: status = EMPTY_CONSOLE, refetch } = useQuery({
    queryKey: key,
    queryFn: () =>
      mock
        ? EMPTY_CONSOLE
        : invoke<ConsoleModeStatus>("console_mode"),
    staleTime: mock ? Infinity : 0,
    refetchOnWindowFocus: !mock,
  });
  async function toggle(next: boolean) {
    if (busy) return;
    setBusy(true);
    try {
      let result: ConsoleModeStatus;
      if (mock) {
        if (next) {
          const hideCount = p.workApps.filter((a) => a.action === "hide").length;
          const quitCount = p.workApps.filter(
            (a) => a.action === "graceful_quit",
          ).length;
          result = {
            ...EMPTY_CONSOLE,
            enabled: true,
            hiddenCount: p.workApps.length ? hideCount : 2,
            quitRequestedCount: p.workApps.length ? quitCount : 1,
          };
        } else {
          const quitRules = p.workApps.filter(
            (a) => a.action === "graceful_quit",
          );
          const toRestore = p.autoRestoreWorkApps
            ? []
            : quitRules.length
              ? quitRules.map(({ appName, bundleId }) => ({
                  appName,
                  bundleId,
                }))
              : p.workApps.length
                ? []
                : [{ appName: "Visual Studio Code", bundleId: "com.microsoft.VSCode" }];
          result = {
            ...EMPTY_CONSOLE,
            enabled: false,
            restoredHiddenCount: p.workApps.filter((a) => a.action === "hide")
              .length,
            quitAppsToRestore: toRestore,
          };
        }
      } else {
        result = await invoke<ConsoleModeStatus>("console_mode", {
          enabled: next,
          on: p.focusOn,
          off: p.focusOff,
          rules: p.workApps,
          autoRestore: p.autoRestoreWorkApps,
          extraProtected: extraProtectedNames(),
        });
      }
      client.setQueryData(key, result);
      if (result.enabled) {
        setRestoreApps([]);
        const total = result.hiddenCount + result.quitRequestedCount;
        if (result.warning) {
          notify(result.warning, 5500);
        } else if (total > 0) {
          const parts: string[] = [];
          if (result.hiddenCount > 0)
            parts.push(`${result.hiddenCount} hidden`);
          if (result.quitRequestedCount > 0)
            parts.push(`${result.quitRequestedCount} closing`);
          notify(
            `Console Mode · ${total} work ${total === 1 ? "app" : "apps"} tucked away (${parts.join(", ")})`,
          );
        } else {
          notify("Console Mode enabled");
        }
      } else {
        if (result.warning) notify(result.warning, 5500);
        else if (result.restoredHiddenCount > 0) {
          notify(
            `Restored ${result.restoredHiddenCount} hidden ${result.restoredHiddenCount === 1 ? "app" : "apps"}`,
          );
        }
        if (result.quitAppsToRestore.length > 0) {
          setRestoreApps(result.quitAppsToRestore);
        }
      }
    } catch (e) {
      notify(message(e));
      void refetch();
    } finally {
      setBusy(false);
    }
  }
  async function restoreClosedApps() {
    const apps = restoreApps;
    setRestoreApps([]);
    if (!apps.length) return;
    if (mock) {
      notify(
        `Preview · Restoring ${apps.length} ${apps.length === 1 ? "app" : "apps"}`,
      );
      return;
    }
    try {
      const count = await invoke<number>("restore_work_apps", { apps });
      notify(`Restored ${count} ${count === 1 ? "app" : "apps"}`);
    } catch (e) {
      notify(message(e), 5500);
    }
  }
  function dismissRestore() {
    setRestoreApps([]);
  }
  // A real sleep assertion must never be stranded behind the mock controls.
  useEffect(() => {
    const real = client.getQueryData<ConsoleModeStatus>(["console", false]);
    if (mock && isTauri() && real?.enabled === true) {
      void invoke<ConsoleModeStatus>("console_mode", { enabled: false })
        .then((v) => client.setQueryData(["console", false], v))
        .catch((e) => notify(message(e)));
    }
  }, [mock, client]);
  const action = useRef(toggle);
  action.current = toggle;
  useEffect(() => {
    if (!p.autoConsole) return;
    let last = false,
      disposed = false;
    async function changed() {
      const now = isTauri()
        ? await getCurrentWindow().isFullscreen()
        : !!document.fullscreenElement;
      if (disposed || last === now) return;
      last = now;
      void action.current(now);
    }
    void changed();
    window.addEventListener("resize", changed);
    document.addEventListener("fullscreenchange", changed);
    const stop = isTauri()
      ? getCurrentWindow().onResized(() => void changed())
      : null;
    return () => {
      disposed = true;
      window.removeEventListener("resize", changed);
      document.removeEventListener("fullscreenchange", changed);
      void stop?.then((f) => f());
    };
  }, [p.autoConsole, mock]);
  return {
    enabled: status.enabled,
    hiddenCount: status.hiddenCount,
    quitRequestedCount: status.quitRequestedCount,
    busy,
    toggle,
    restoreApps,
    restoreClosedApps,
    dismissRestore,
  };
}
export function StatusControls({
  mode,
  pads,
  connected,
  open,
}: {
  mode: ReturnType<typeof useConsole>;
  pads: Pad[];
  connected: boolean;
  open: () => void;
}) {
  const level = pads[0]?.battery;
  return (
    <>
      <button
        className="glass consoleToggle"
        title="Console Mode"
        aria-label="Console Mode"
        aria-pressed={mode.enabled}
        disabled={mode.busy}
        onClick={() => void mode.toggle(!mode.enabled)}
      >
        <Monitor size={16} />
        <span>Console</span>
      </button>
      <button
        className={"devices " + (connected || pads.length ? "connected" : "")}
        aria-label="Control Center"
        title="Control Center  ⌘."
        onClick={open}
      >
        <Gamepad2 size={21} />
        {level != null && (
          <span className="battery">
            <BatteryMedium size={15} />
            {level}%
          </span>
        )}
        <SlidersHorizontal size={15} />
      </button>
    </>
  );
}
export function ControlCenter({
  mock,
  pads,
  connected,
  ambient,
  mode,
}: {
  mock: boolean;
  pads: Pad[];
  connected: boolean;
  ambient: () => void;
  mode: ReturnType<typeof useConsole>;
}) {
  const [error, fail] = useState(""),
    [busy, lock] = useState(false);
  const client = useQueryClient(),
    key = ["outputs", mock];
  const outputs = useQuery({
    queryKey: key,
    staleTime: mock ? Infinity : 0,
    refetchInterval: mock ? false : 5000,
    queryFn: () =>
      mock
        ? [
            { id: 1, name: "MacBook Pro Speakers", active: true },
            { id: 2, name: "AirPods Pro", active: false },
          ]
        : invoke<Output[]>("audio_outputs"),
  });
  async function choose(id: number) {
    lock(true);
    fail("");
    try {
      const result = mock
        ? outputs.data?.map((d) => ({ ...d, active: d.id === id }))
        : await invoke<Output[]>("audio_outputs", { select: id });
      client.setQueryData(key, result);
    } catch (e) {
      fail(message(e));
    } finally {
      lock(false);
    }
  }
  const tucked = mode.hiddenCount + mode.quitRequestedCount;
  return (
    <>
      {mock && <p>Preview only · System settings stay unchanged.</p>}
      <div className="consoleCard">
        <div className="consoleCardMeta">
          <strong>Console Mode</strong>
          <span>
            {mode.enabled
              ? tucked > 0
                ? `${tucked} work ${tucked === 1 ? "app" : "apps"} tucked away`
                : "Active · Display awake"
              : "Off · Normal desktop"}
          </span>
        </div>
        <button
          className="glass"
          aria-pressed={mode.enabled}
          disabled={mode.busy}
          onClick={() => void mode.toggle(!mode.enabled)}
        >
          <Monitor size={14} />
          {mode.enabled ? "Turn Off" : "Turn On"}
        </button>
      </div>
      <h3>Audio output</h3>
      {outputs.data?.map((d) => (
        <button
          key={d.id}
          className="wide output"
          aria-pressed={d.active}
          disabled={busy}
          onClick={() => void choose(d.id)}
        >
          <Headphones size={18} />
          <span className="truncate">{d.name}</span>
          {d.active && <Check size={17} />}
        </button>
      ))}
      {outputs.data?.length === 0 && <p>No audio output available.</p>}
      {(outputs.error || error) && (
        <p role="alert">{error || message(outputs.error)}</p>
      )}
      <h3>Controllers</h3>
      {pads.length ? (
        pads.map((d, i) => (
          <div key={i} className="row">
            <Gamepad2 size={20} />
            <span className="truncate">{d.name}</span>
            {d.battery != null ? (
              <small>
                <BatteryMedium size={18} />
                {d.battery}%
              </small>
            ) : (
              <small>Connected</small>
            )}
          </div>
        ))
      ) : (
        <p>
          {connected
            ? "Connected · Battery unavailable"
            : "No controller connected"}
        </p>
      )}
      <button className="wide" onClick={ambient}>
        <Sparkles size={17} />
        Ambient Mode<small>⌘ ⇧ I</small>
      </button>
    </>
  );
}
export function LivingSettings({ mock }: { mock: boolean }) {
  const p = usePrefs();
  const running = useQuery({
    queryKey: ["running-apps", mock, p.customEmulators.length],
    staleTime: 10000,
    queryFn: () =>
      mock || !isTauri()
        ? MOCK_RUNNING_APPS
        : invoke<RunningApp[]>("list_running_user_apps", {
            extraProtected: extraProtectedNames(),
          }),
  });
  function ruleKey(rule: { appName: string; bundleId?: string }) {
    return (rule.bundleId || rule.appName).trim().toLowerCase();
  }
  function hasRule(candidate: { appName: string; bundleId?: string }) {
    const k = ruleKey(candidate);
    return p.workApps.some(
      (r) =>
        ruleKey(r) === k ||
        r.appName.trim().toLowerCase() === candidate.appName.trim().toLowerCase(),
    );
  }
  function addRule(candidate: { appName: string; bundleId?: string }) {
    if (hasRule(candidate)) return;
    const rule: WorkAppRule = {
      appName: candidate.appName,
      bundleId: candidate.bundleId,
      action: "hide",
    };
    set({ workApps: [...p.workApps, rule] });
  }
  function updateAction(index: number, action: "hide" | "graceful_quit") {
    const next = [...p.workApps];
    next[index] = { ...next[index], action };
    set({ workApps: next });
  }
  function removeRule(index: number) {
    set({ workApps: p.workApps.filter((_, i) => i !== index) });
  }
  return (
    <Collapsible title="Console & Ambient Mode">
      <label className="row">
        Console Mode in fullscreen
        <input
          type="checkbox"
          checked={p.autoConsole}
          onChange={(e) => set({ autoConsole: e.target.checked })}
        />
      </label>
      <label className="row">
        Launch games in a dedicated Space
        <input
          type="checkbox"
          checked={p.dedicatedGameSpace}
          onChange={(e) => set({ dedicatedGameSpace: e.target.checked })}
        />
      </label>
      <p>
        Moves windowed games into their own macOS fullscreen Space and returns
        to Atrium automatically when the game closes (requires Accessibility
        permission if prompted).
      </p>
      <label>
        Ambient Mode after
        <select
          value={p.idleMinutes}
          onChange={(e) => set({ idleMinutes: Number(e.target.value) })}
        >
          {[2, 4, 5, 10, 0].map((n) => (
            <option key={n} value={n}>
              {n ? n + " minutes" : "Off"}
            </option>
          ))}
        </select>
      </label>
      <div className="workAppsSection">
        <div className="row compactRow">
          <h3>Workspace Apps</h3>
          <button
            className="glass iconBtn"
            aria-label="Refresh running apps"
            onClick={() => void running.refetch()}
          >
            <RotateCw size={14} />
          </button>
        </div>
        <p>
          Graceful Quit uses standard macOS quit and will never discard unsaved
          files.
        </p>
        <AnimatePresence initial={false}>
          {p.workApps.map((rule, i) => (
            <motion.div
              className="workRuleRow"
              key={ruleKey(rule)}
              layout
              initial={{ opacity: 0, height: 0, scale: 0.97 }}
              animate={{ opacity: 1, height: "auto", scale: 1 }}
              exit={{ opacity: 0, height: 0, scale: 0.97 }}
              transition={{ duration: 0.22, ease: EASE }}
              style={{ overflow: "hidden" }}
            >
              <div className="row">
                <strong className="truncate">{rule.appName}</strong>
                <button
                  className="removeRule"
                  aria-label={"Remove " + rule.appName}
                  onClick={() => removeRule(i)}
                >
                  <X size={15} />
                </button>
              </div>
              <div
                className="segmented"
                role="group"
                aria-label={rule.appName + " action"}
              >
                <button
                  aria-pressed={rule.action === "hide"}
                  onClick={() => updateAction(i, "hide")}
                >
                  {rule.action === "hide" && (
                    <motion.span
                      className="segPill"
                      layoutId={"seg-" + ruleKey(rule)}
                      transition={SPRING_PILL}
                      aria-hidden="true"
                    />
                  )}
                  Hide (Safe)
                </button>
                <button
                  aria-pressed={rule.action === "graceful_quit"}
                  onClick={() => updateAction(i, "graceful_quit")}
                >
                  {rule.action === "graceful_quit" && (
                    <motion.span
                      className="segPill"
                      layoutId={"seg-" + ruleKey(rule)}
                      transition={SPRING_PILL}
                      aria-hidden="true"
                    />
                  )}
                  Graceful Quit (Frees RAM)
                </button>
              </div>
            </motion.div>
          ))}
        </AnimatePresence>
        <label className="row">
          Auto-restore closed apps on exit
          <input
            type="checkbox"
            checked={p.autoRestoreWorkApps}
            onChange={(e) => set({ autoRestoreWorkApps: e.target.checked })}
          />
        </label>
        <h4>Currently Running</h4>
        <div className="pillGrid">
          <AnimatePresence initial={false}>
            {(running.data || [])
              .filter((app) => !hasRule(app))
              .map((app) => (
                <motion.button
                  layout
                  initial={{ opacity: 0, scale: 0.9 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={{ opacity: 0, scale: 0.9 }}
                  transition={{ duration: 0.16, ease: EASE }}
                  key={ruleKey(app)}
                  onClick={() => addRule(app)}
                >
                  + {app.appName}
                </motion.button>
              ))}
          </AnimatePresence>
          {running.isError && <p role="alert">{message(running.error)}</p>}
          {!running.isError &&
            (running.data || []).filter((app) => !hasRule(app)).length === 0 && (
              <small>No additional apps available</small>
            )}
        </div>
        <h4>Common Presets</h4>
        <div className="pillGrid">
          <AnimatePresence initial={false}>
            {COMMON_WORK_APPS.filter((preset) => !hasRule(preset)).map(
              (preset) => (
                <motion.button
                  layout
                  initial={{ opacity: 0, scale: 0.9 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={{ opacity: 0, scale: 0.9 }}
                  transition={{ duration: 0.16, ease: EASE }}
                  key={preset.bundleId}
                  onClick={() =>
                    addRule({
                      appName: preset.appName,
                      bundleId: preset.bundleId,
                    })
                  }
                >
                  + {preset.label}
                </motion.button>
              ),
            )}
          </AnimatePresence>
        </div>
      </div>
      {mock ? (
        <>
          <label className="row">
            Preview offline SSD
            <input
              type="checkbox"
              checked={p.demoOffline}
              onChange={(e) => set({ demoOffline: e.target.checked })}
            />
          </label>
          <label className="row">
            Preview memory warning
            <input
              type="checkbox"
              checked={p.demoPressure}
              onChange={(e) => set({ demoPressure: e.target.checked })}
            />
          </label>
          <label className="row">
            Preview offline network
            <input
              type="checkbox"
              checked={p.demoNetworkOffline}
              onChange={(e) => set({ demoNetworkOffline: e.target.checked })}
            />
          </label>
        </>
      ) : (
        <>
          <label>
            Focus On Shortcut
            <input
              value={p.focusOn}
              placeholder="Optional"
              onChange={(e) => set({ focusOn: e.target.value })}
            />
          </label>
          <label>
            Focus Off Shortcut
            <input
              value={p.focusOff}
              placeholder="Optional"
              onChange={(e) => set({ focusOff: e.target.value })}
            />
          </label>
          <p>
            In Shortcuts, create one shortcut per state with a single Set Focus
            action for Gaming or Do Not Disturb, then enter their names here.
          </p>
          <label>
            IINA configuration folder
            <input
              value={p.watchConfig}
              placeholder="Default · com.colliderli.iina"
              onChange={(e) => set({ watchConfig: e.target.value })}
            />
          </label>
          <p>Atrium reads resume points from watch_later inside this folder.</p>
        </>
      )}
    </Collapsible>
  );
}
