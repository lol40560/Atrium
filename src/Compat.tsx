import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke, isTauri } from "@tauri-apps/api/core";
import {
  ArrowRight,
  ArrowUpRight,
  Check,
  Cpu,
  Package,
  ShieldAlert,
  SlidersHorizontal,
} from "lucide-react";
import { useT } from "./i18n";
import type {
  CompatibilityReport,
  CompatUserVerdict,
  Env,
  GraphicsBackend,
  HardwareProfile,
  HubItem,
  SetupDiffEntry,
  SyncMode,
} from "./library";
import { message, set, usePrefs } from "./runtime";

export const MOCK_HARDWARE: HardwareProfile = {
  chipName: "Apple M3",
  gpuCores: 10,
  gpuTier: "base",
  memoryGb: 16,
  memoryTier: "16gb",
  modelName: "MacBook Air",
  fanless: true,
  macosVersion: "15.2",
  crossoverVersion: "25.0",
  summary: "Apple M3 · 16GB · Fanless",
};

function computeMockDiffs(
  env: Env,
  backend: GraphicsBackend,
  syncMode: SyncMode,
  rosettaAvx: boolean,
  enableMetalFx: boolean,
): SetupDiffEntry[] {
  const diffs: SetupDiffEntry[] = [];
  const curBackend = (env.CX_GRAPHICS_BACKEND || "auto").toLowerCase();
  if (curBackend !== backend) {
    diffs.push({
      key: "CX_GRAPHICS_BACKEND",
      label: "Graphics Backend",
      currentValue: curBackend.toUpperCase(),
      recommendedValue: backend.toUpperCase(),
    });
  }
  const curSync =
    env.WINEMSYNC === "1" ? "msync" : env.WINEESYNC === "1" ? "esync" : "none";
  if (curSync !== syncMode) {
    diffs.push({
      key: "WINEMSYNC",
      label: "Sync Mode",
      currentValue: curSync.toUpperCase(),
      recommendedValue: syncMode.toUpperCase(),
    });
  }
  if (rosettaAvx && env.ROSETTA_ADVERTISE_AVX !== "1") {
    diffs.push({
      key: "ROSETTA_ADVERTISE_AVX",
      label: "Rosetta AVX",
      currentValue: "OFF",
      recommendedValue: "ON",
    });
  }
  if (enableMetalFx && env.D3DM_ENABLE_METALFX !== "1") {
    diffs.push({
      key: "D3DM_ENABLE_METALFX",
      label: "MetalFX Upscaling",
      currentValue: "OFF",
      recommendedValue: "ON",
    });
  }
  return diffs;
}

export function buildMockReport(
  item: HubItem,
  envOverrides: Env | undefined,
  verdict: CompatUserVerdict | undefined,
): CompatibilityReport {
  const links = {
    codeweaversUrl: `https://www.codeweavers.com/compatibility?search=${encodeURIComponent(item.title)}`,
    macGamingDbUrl: `https://macgamingdb.app/?q=${encodeURIComponent(item.title)}`,
  };
  const effectiveEnv: Env = {
    ...(item.settings || {}),
    ...(envOverrides || {}),
  };

  if (item.id === "cx:Steam:1172470") {
    return {
      itemId: item.id,
      tier: "blocked",
      tierReason: "Blocked by Easy Anti-Cheat",
      expectedPerformance: "Blocked on macOS / CrossOver",
      detectedTech: ["DX11", "64-BIT", "EASY ANTI-CHEAT"],
      advisories: [
        "Blocked by kernel-level Easy Anti-Cheat under Wine/CrossOver.",
      ],
      externalLinks: links,
      userVerdict: verdict,
    };
  }

  if (item.id === "cx:Steam:1245620") {
    const patch: Env = {
      CX_GRAPHICS_BACKEND: "d3dmetal",
      WINEMSYNC: "1",
      WINEESYNC: "0",
      ROSETTA_ADVERTISE_AVX: "1",
      D3DM_ENABLE_METALFX: "1",
    };
    const diffs = computeMockDiffs(effectiveEnv, "d3dmetal", "msync", true, true);
    return {
      itemId: item.id,
      tier: verdict?.rating === "issues" ? "caution" : "verified",
      tierReason:
        verdict?.rating === "great"
          ? "Verified on This Mac"
          : "DX12 + DLSS — D3DMetal with MetalFX recommended",
      expectedPerformance: "900p–1080p Medium · 40–60 FPS",
      detectedTech: ["DX12", "64-BIT", "DLSS"],
      advisories: [
        "Fanless MacBook Air: cap in-game FPS to 40 or 60 for steady thermals.",
        "Play offline if Easy Anti-Cheat prompts during launch.",
      ],
      recommendedCrossOver: {
        graphicsBackend: "d3dmetal",
        syncMode: "msync",
        rosettaAvx: true,
        enableMetalFx: true,
        diffs,
        envPatch: patch,
      },
      externalLinks: links,
      userVerdict: verdict,
    };
  }

  if (item.id === "cx:Steam:814380") {
    const patch: Env = {
      CX_GRAPHICS_BACKEND: "dxmt",
      WINEMSYNC: "1",
      WINEESYNC: "0",
    };
    const diffs = computeMockDiffs(effectiveEnv, "dxmt", "msync", false, false);
    return {
      itemId: item.id,
      tier:
        verdict?.rating === "great"
          ? "verified"
          : verdict?.rating === "issues"
            ? "caution"
            : "playable",
      tierReason:
        verdict?.rating === "great"
          ? "Verified on This Mac"
          : "DirectX 11 title — DXMT recommended",
      expectedPerformance: "1080p Medium–High · 50–60 FPS",
      detectedTech: ["DX11", "64-BIT"],
      advisories: ["Switch to D3DMetal if you see visual artifacts."],
      recommendedCrossOver: {
        graphicsBackend: "dxmt",
        syncMode: "msync",
        rosettaAvx: false,
        enableMetalFx: false,
        diffs,
        envPatch: patch,
      },
      externalLinks: links,
      userVerdict: verdict,
    };
  }

  if (item.id === "mac:Roblox") {
    return {
      itemId: item.id,
      tier: "verified",
      tierReason:
        verdict?.rating === "great"
          ? "Verified on This Mac"
          : "Apple Silicon Native",
      expectedPerformance: "1080p High · 60 FPS",
      detectedTech: ["ARM64", "Apple Silicon Native", "METAL"],
      advisories: [],
      externalLinks: links,
      userVerdict: verdict,
    };
  }

  if (item.id === "mac:Minecraft") {
    return {
      itemId: item.id,
      tier:
        verdict?.rating === "great"
          ? "verified"
          : verdict?.rating === "issues"
            ? "caution"
            : "playable",
      tierReason:
        verdict?.rating === "great"
          ? "Verified on This Mac"
          : "Runs via Rosetta 2 translation",
      expectedPerformance: "1080p Medium · 45–60 FPS",
      detectedTech: ["X86_64", "ROSETTA 2", "OPENGL"],
      advisories: [
        "Intel binary runs under Rosetta 2 — expect slight translation overhead; enable MetalFX or resolution scaling if available.",
        "Uses legacy OpenGL — performance may vary on newer macOS versions.",
      ],
      externalLinks: links,
      userVerdict: verdict,
    };
  }

  if (item.kind === "emulator_rom") {
    const plat = item.emulatorMeta.platform;
    const isSwitch = plat === "switch";
    return {
      itemId: item.id,
      tier:
        verdict?.rating === "great"
          ? "verified"
          : isSwitch
            ? "playable"
            : "verified",
      tierReason:
        verdict?.rating === "great"
          ? "Verified on This Mac"
          : isSwitch
            ? "Playable via Metal / MoltenVK at 1x"
            : "Runs smoothly via Metal",
      expectedPerformance: isSwitch
        ? "1x (1080p) · 30–60 FPS"
        : plat === "gba"
          ? "Native (Integer Scaling) · 60 FPS"
          : "2x–3x (720p–1080p) · 60 FPS",
      detectedTech: [plat.toUpperCase(), "METAL"],
      advisories: isSwitch
        ? ["Fanless MacBook Air: cap in-game FPS to 30 or 60 for steady thermals."]
        : [],
      emulatorAdvice: {
        recommendedScale: isSwitch
          ? "1x (Docked 1080p / Handheld 720p)"
          : plat === "gba"
            ? "Native (Integer Scaling)"
            : "2x–3x (720p–1080p)",
        rendererHint: isSwitch ? "Metal / MoltenVK" : "Metal",
      },
      externalLinks: links,
      userVerdict: verdict,
    };
  }

  if (item.crossoverMeta) {
    const isCp = item.id === "cx:Steam:1091500";
    const patch: Env = {
      CX_GRAPHICS_BACKEND: "d3dmetal",
      WINEMSYNC: "1",
      WINEESYNC: "0",
      ROSETTA_ADVERTISE_AVX: isCp ? "1" : "0",
      D3DM_ENABLE_METALFX: isCp ? "1" : "0",
    };
    const diffs = computeMockDiffs(
      effectiveEnv,
      "d3dmetal",
      "msync",
      isCp,
      isCp,
    );
    return {
      itemId: item.id,
      tier:
        verdict?.rating === "great"
          ? "verified"
          : verdict?.rating === "issues"
            ? "caution"
            : "verified",
      tierReason:
        verdict?.rating === "great"
          ? "Verified on This Mac"
          : "Curated recipe: D3DMetal",
      expectedPerformance: "1080p Medium–High · 45–60 FPS",
      detectedTech: isCp ? ["DX12", "64-BIT", "DLSS"] : ["DX11", "64-BIT"],
      advisories: isCp
        ? [
            "Native macOS version available on Steam for better battery and performance.",
            "Fanless MacBook Air: cap in-game FPS to 40 or 60 for steady thermals.",
          ]
        : [],
      recommendedCrossOver: {
        graphicsBackend: "d3dmetal",
        syncMode: "msync",
        rosettaAvx: isCp,
        enableMetalFx: isCp,
        diffs,
        envPatch: patch,
      },
      externalLinks: links,
      userVerdict: verdict,
    };
  }

  return {
    itemId: item.id,
    tier: "verified",
    tierReason:
      verdict?.rating === "great"
        ? "Verified on This Mac"
        : "Apple Silicon Native",
    expectedPerformance: "1080p High · 60 FPS",
    detectedTech: ["ARM64", "Apple Silicon Native", "METAL"],
    advisories: [],
    externalLinks: links,
    userVerdict: verdict,
  };
}

export function useHardwareProfile(mock: boolean) {
  const custom = usePrefs((p) => p.custom);
  return useQuery({
    queryKey: ["hardware-profile", mock, custom],
    staleTime: Infinity,
    queryFn: () =>
      mock || !isTauri()
        ? MOCK_HARDWARE
        : invoke<HardwareProfile>("get_hardware_profile", { custom }),
  }).data;
}

export function useCompatSummaries(
  mock: boolean,
  items: HubItem[],
  libUpdatedAt: number,
  scopeFn: (id: string) => string,
) {
  const p = usePrefs();
  const overridesMap: Record<string, Env> = {};
  for (const g of items) {
    const ov = p.overrides[scopeFn(g.id)];
    if (ov && Object.keys(ov).length) overridesMap[g.id] = ov;
  }

  const query = useQuery({
    queryKey: ["compat-summaries", mock, libUpdatedAt, p.custom, overridesMap],
    enabled: !mock && isTauri() && items.length > 0,
    staleTime: 60000,
    queryFn: () =>
      invoke<Record<string, CompatibilityReport>>(
        "scan_compatibility_summaries",
        {
          custom: p.custom,
          overridesMap,
        },
      ),
  });

  if (mock) {
    const out: Record<string, CompatibilityReport> = {};
    for (const item of items) {
      if (
        item.kind !== "crossover_steam" &&
        item.kind !== "macos_native" &&
        item.kind !== "emulator_rom"
      ) {
        continue;
      }
      out[item.id] = buildMockReport(
        item,
        p.overrides[scopeFn(item.id)],
        p.mockVerdicts[scopeFn(item.id)],
      );
    }
    return out;
  }
  return query.data || {};
}

export function useCompatDetail(
  item: HubItem,
  mock: boolean,
  scope: string,
  summary?: CompatibilityReport,
) {
  const p = usePrefs();
  const envOverrides = p.overrides[scope];
  const query = useQuery({
    queryKey: ["compat-detail", mock, item.id, p.custom, envOverrides],
    enabled: !mock && isTauri() && !item.offlineDrive && !item.appMissing,
    staleTime: 300000,
    queryFn: () =>
      invoke<CompatibilityReport>("get_compatibility_report", {
        itemId: item.id,
        custom: p.custom,
        envOverrides: envOverrides || null,
        enrich: true,
      }),
  });

  if (mock) {
    return buildMockReport(item, envOverrides, p.mockVerdicts[scope]);
  }
  return query.data || summary;
}

export function compatHeroText(report: CompatibilityReport): string {
  if (report.tier === "blocked") return "Anti-Cheat Blocked";
  if (report.userVerdict?.rating === "great") return "Verified on This Mac";
  if (report.detectedTech.includes("Apple Silicon Native"))
    return "Verified · Native";
  if (report.detectedTech.includes("ROSETTA 2")) return "Playable · Rosetta 2";
  if (report.recommendedCrossOver?.diffs.length) {
    return `${report.tier === "verified" ? "Verified" : "Playable"} · Suggest ${report.recommendedCrossOver.graphicsBackend.toUpperCase()}`;
  }
  if (report.tier === "verified") return "Verified";
  if (report.tier === "playable") return "Playable";
  if (report.tier === "caution") return "Caution";
  return "Unknown";
}

export function CompatHeroPill({
  report,
  onClick,
}: {
  report: CompatibilityReport;
  onClick: () => void;
}) {
  const hasDiff = (report.recommendedCrossOver?.diffs.length || 0) > 0;
  return (
    <button
      className={"glass compatHeroPill tier-" + report.tier}
      onClick={onClick}
      title={report.tierReason}
    >
      <span className={"compatDot tier-" + report.tier} aria-hidden="true" />
      <span className="truncate">{compatHeroText(report)}</span>
      {hasDiff && (
        <span
          className="compatOptDot"
          aria-label="Optimization available"
          title="1-click optimization available"
        />
      )}
    </button>
  );
}

type PrereqItem = {
  id: string;
  name: string;
  status: "missing" | "bundled" | "installed";
  actionKind: "run_bundled" | "open_crossover" | "install_rosetta" | "open_download";
  installerPath?: string | null;
  downloadUrl?: string | null;
  note: string;
};

export function CompatSection({
  item,
  mock,
  scope,
  summary,
  refresh,
}: {
  item: HubItem;
  mock: boolean;
  scope: string;
  summary?: CompatibilityReport;
  refresh: () => void;
}) {
  const p = usePrefs();
  const { t } = useT();
  const client = useQueryClient();
  const hw = useHardwareProfile(mock);
  const report = useCompatDetail(item, mock, scope, summary);
  const [busy, setBusy] = useState(false);
  const [prereqBusy, setPrereqBusy] = useState<string | null>(null);
  const [status, setStatus] = useState("");
  const [err, setErr] = useState("");

  const prereqsQuery = useQuery({
    queryKey: ["prereqs", item.id, mock],
    enabled:
      item.kind === "crossover_steam" || item.kind === "macos_native",
    staleTime: 30000,
    queryFn: () =>
      mock || !isTauri()
        ? Promise.resolve<PrereqItem[]>(
            item.crossoverMeta
              ? [
                  {
                    id: "vcredist",
                    name: "Visual C++ Redistributable",
                    status: "bundled",
                    actionKind: "run_bundled",
                    note: "Bundled Visual C++ installer included with this game if launch fails.",
                  },
                ]
              : [],
          )
        : invoke<PrereqItem[]>("check_prerequisites", { itemId: item.id }),
  });

  if (!report) return null;
  const rec = report.recommendedCrossOver;
  const diffs = rec?.diffs || [];
  const prereqs = prereqsQuery.data || [];

  async function runPrereq(pr: PrereqItem) {
    if (prereqBusy) return;
    setPrereqBusy(pr.id);
    setErr("");
    setStatus("");
    try {
      if (mock || !isTauri()) {
        setStatus(`Preview · Would run ${pr.name}.`);
        return;
      }
      const msg = await invoke<string>("run_prerequisite", {
        itemId: item.id,
        prereqId: pr.id,
        custom: p.custom,
      });
      setStatus(msg);
      void prereqsQuery.refetch();
    } catch (e) {
      setErr(message(e));
    } finally {
      setPrereqBusy(null);
    }
  }

  async function applySetup(targetScope: "per_game" | "bottle") {
    if (!rec || busy) return;
    setBusy(true);
    setErr("");
    setStatus("");
    try {
      if (mock) {
        if (targetScope === "per_game") {
          set({
            overrides: {
              ...p.overrides,
              [scope]: { ...(p.overrides[scope] || {}), ...rec.envPatch },
            },
          });
          setStatus("Applied optimization for this game (preview).");
        } else {
          set({ preview: { ...p.preview, ...rec.envPatch } });
          setStatus("Applied optimization to bottle (preview).");
        }
        return;
      }
      const patch = await invoke<Env>("apply_recommended_setup", {
        itemId: item.id,
        scope: targetScope,
        custom: p.custom,
        envOverrides: p.overrides[scope] || null,
      });
      if (targetScope === "per_game") {
        set({
          overrides: {
            ...p.overrides,
            [scope]: { ...(p.overrides[scope] || {}), ...patch },
          },
        });
        setStatus("Applied optimization for this game.");
      } else {
        setStatus("Applied optimization to entire bottle.");
        refresh();
      }
      void client.invalidateQueries({ queryKey: ["compat-summaries"] });
      void client.invalidateQueries({ queryKey: ["compat-detail"] });
    } catch (e) {
      setErr(message(e));
    } finally {
      setBusy(false);
    }
  }

  async function rate(rating: "great" | "playable" | "issues") {
    setErr("");
    setStatus("");
    const setupSummary = rec
      ? `${rec.graphicsBackend.toUpperCase()} · ${rec.syncMode.toUpperCase()}`
      : report?.detectedTech.slice(0, 2).join(" · ");
    try {
      if (mock) {
        set({
          mockVerdicts: {
            ...p.mockVerdicts,
            [scope]: {
              rating,
              verifiedSetupSummary: setupSummary,
              updatedAtUnix: Math.floor(Date.now() / 1000),
            },
          },
        });
        setStatus(
          rating === "great"
            ? "Marked Verified on This Mac."
            : "Saved your verdict.",
        );
        return;
      }
      await invoke("set_compat_verdict", {
        itemId: item.id,
        rating,
        note: null,
        verifiedSetupSummary: setupSummary || null,
      });
      setStatus(
        rating === "great"
          ? "Marked Verified on This Mac."
          : "Saved your verdict.",
      );
      void client.invalidateQueries({ queryKey: ["compat-summaries"] });
      void client.invalidateQueries({ queryKey: ["compat-detail"] });
    } catch (e) {
      setErr(message(e));
    }
  }

  async function openExternal(url?: string) {
    if (!url) return;
    if (mock || !isTauri()) {
      window.open(url, "_blank", "noopener,noreferrer");
      return;
    }
    try {
      await invoke("open_compat_link", { url });
    } catch (e) {
      setErr(message(e));
    }
  }

  return (
    <section className="compatSection">
      <div className="compatHeader">
        <h3>{t("drawer.compatTitle")}</h3>
        {hw && (
          <span className="compatHw">
            <Cpu size={12} />
            Tailored for {hw.summary}
          </span>
        )}
      </div>

      <div className={"compatSummary tier-" + report.tier}>
        <div className="compatSummaryTop">
          <span className={"compatBadge tier-" + report.tier}>
            <span className={"compatDot tier-" + report.tier} />
            {report.tier === "blocked" ? (
              <>
                <ShieldAlert size={12} />
                Blocked
              </>
            ) : report.userVerdict?.rating === "great" ? (
              "Verified on This Mac"
            ) : (
              report.tier.charAt(0).toUpperCase() + report.tier.slice(1)
            )}
          </span>
          <span className="compatPerf">{report.expectedPerformance}</span>
        </div>
        <p className="compatReason">{report.tierReason}</p>
        {report.detectedTech.length > 0 && (
          <div className="compatTechRow">
            {report.detectedTech.map((t) => (
              <code key={t}>{t}</code>
            ))}
          </div>
        )}
        {report.advisories.length > 0 && (
          <ul className="compatAdvisories">
            {report.advisories.map((tip, i) => (
              <li key={i}>{tip}</li>
            ))}
          </ul>
        )}
      </div>

      {report.emulatorAdvice && (
        <div className="compatEmuBox">
          <div>
            <small>Recommended Scale</small>
            <strong>{report.emulatorAdvice.recommendedScale}</strong>
          </div>
          <div>
            <small>Renderer</small>
            <strong>{report.emulatorAdvice.rendererHint}</strong>
          </div>
        </div>
      )}

      {prereqs.length > 0 && (
        <div className="prereqBox">
          <div className="prereqTitle">
            <Package size={14} />
            <span>{t("drawer.prereqsTitle")}</span>
          </div>
          {prereqs.map((pr) => {
            const actionLabel =
              pr.actionKind === "run_bundled"
                ? pr.status === "missing"
                  ? t("drawer.installRuntime")
                  : t("drawer.runInstaller")
                : pr.actionKind === "open_crossover"
                  ? t("drawer.installCrossOver")
                  : pr.actionKind === "install_rosetta"
                    ? t("drawer.installRosetta")
                    : t("drawer.downloadJava");
            return (
              <div className="prereqRow" key={pr.id}>
                <div className="prereqHead">
                  <strong>{pr.name}</strong>
                  <span className={"prereqPill " + pr.status}>
                    {pr.status === "missing" ? "Missing" : "Bundled"}
                  </span>
                </div>
                <small>{pr.note}</small>
                <button
                  className={pr.status === "missing" ? "primary" : "glass"}
                  disabled={prereqBusy === pr.id}
                  onClick={() => void runPrereq(pr)}
                >
                  {prereqBusy === pr.id ? t("hero.opening") : actionLabel}
                </button>
              </div>
            );
          })}
        </div>
      )}

      {diffs.length > 0 && rec && (
        <div className="compatDiffBox">
          <div className="compatDiffTitle">
            <SlidersHorizontal size={14} />
            <span>{t("drawer.recommendedSetup")}</span>
          </div>
          <div className="compatDiffList">
            {diffs.map((d) => (
              <div className="compatDiffRow" key={d.key}>
                <span className="compatDiffLabel">{d.label}</span>
                <span className="compatDiffValues">
                  <span className="old">{d.currentValue}</span>
                  <ArrowRight size={12} />
                  <span className="new">{d.recommendedValue}</span>
                </span>
              </div>
            ))}
          </div>
          <button
            className="wide primary"
            disabled={busy}
            onClick={() => void applySetup("per_game")}
          >
            {t("drawer.applyGame")}
          </button>
          <button
            className="compatTextAction"
            disabled={busy}
            onClick={() => void applySetup("bottle")}
          >
            {t("drawer.applyBottle")}
          </button>
        </div>
      )}

      <div className="compatFeedback">
        <h4>{t("drawer.onThisMac")}</h4>
        <div className="compatRateRow" role="group" aria-label="Compatibility feedback">
          {(
            [
              ["great", t("drawer.runsGreat")],
              ["playable", t("filter.playable")],
              ["issues", t("drawer.issues")],
            ] as const
          ).map(([rating, label]) => (
            <button
              key={rating}
              aria-pressed={report.userVerdict?.rating === rating}
              onClick={() => void rate(rating)}
            >
              {report.userVerdict?.rating === rating && <Check size={12} />}
              {label}
            </button>
          ))}
        </div>
        <div className="compatExtLinks">
          {report.externalLinks.codeweaversUrl && (
            <button
              className="compatLinkBtn"
              onClick={() =>
                void openExternal(report.externalLinks.codeweaversUrl)
              }
            >
              CodeWeavers DB
              <ArrowUpRight size={13} />
            </button>
          )}
          {report.externalLinks.macGamingDbUrl && (
            <button
              className="compatLinkBtn"
              onClick={() =>
                void openExternal(report.externalLinks.macGamingDbUrl)
              }
            >
              MacGamingDB
              <ArrowUpRight size={13} />
            </button>
          )}
        </div>
      </div>

      {status && (
        <p className="compatStatusMsg" role="status">
          {status}
        </p>
      )}
      {err && <p role="alert">{err}</p>}
    </section>
  );
}
