import { useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { useQuery } from "@tanstack/react-query";
import { AnimatePresence, motion } from "framer-motion";
import { FolderOpen, FolderPlus, Pin, Play, Plus, Trash2, X } from "lucide-react";
import { Collapsible, EASE, SmoothCollapse, SPRING_PILL } from "./Motion";
import { CompatSection } from "./Compat";
import { GroupMembershipControl } from "./Groups";
import {
  formatBytes,
  PLATFORM_BADGE,
  type CompatibilityReport,
  type CustomEmulatorPreset,
  type EmulatorPlatform,
  type EmulatorPresetInfo,
  type RetroArchCore,
  type RomItem,
} from "./library";
import { forced, message, set, usePrefs, type Slot } from "./runtime";
import { useT } from "./i18n";

type PresetsPayload = {
  presets: EmulatorPresetInfo[];
  cores: RetroArchCore[];
};

const MOCK_PRESETS: PresetsPayload = {
  presets: [
    {
      id: "dolphin",
      name: "Dolphin",
      platforms: ["gamecube", "wii"],
      extensions: ["iso", "rvz", "gcz", "wbfs"],
      defaultArgsTemplate: '--batch --exec="{rom}"',
      detectedPath: "/Applications/Dolphin.app/Contents/MacOS/Dolphin",
      needsCore: false,
    },
    {
      id: "pcsx2",
      name: "PCSX2",
      platforms: ["ps2"],
      extensions: ["iso", "chd", "cso"],
      defaultArgsTemplate: '-fullscreen -batch "{rom}"',
      detectedPath: "/Applications/PCSX2.app/Contents/MacOS/PCSX2",
      needsCore: false,
    },
    {
      id: "ppsspp",
      name: "PPSSPP",
      platforms: ["psp"],
      extensions: ["iso", "cso", "chd"],
      defaultArgsTemplate: '--fullscreen "{rom}"',
      detectedPath: null,
      needsCore: false,
    },
    {
      id: "ryujinx",
      name: "Ryujinx",
      platforms: ["switch"],
      extensions: ["nsp", "xci"],
      defaultArgsTemplate: '--fullscreen "{rom}"',
      detectedPath: "/Applications/Ryujinx.app/Contents/MacOS/Ryujinx",
      needsCore: false,
    },
    {
      id: "retroarch",
      name: "RetroArch",
      platforms: ["gba", "snes", "n64", "ps1", "nds"],
      extensions: ["gba", "sfc", "smc", "z64", "n64", "nds", "chd", "cue"],
      defaultArgsTemplate: '-f -L "{core}" "{rom}"',
      detectedPath: "/Applications/RetroArch.app/Contents/MacOS/RetroArch",
      needsCore: true,
    },
  ],
  cores: [
    {
      name: "mgba_libretro",
      path: "~/Library/Application Support/RetroArch/cores/mgba_libretro.dylib",
    },
    {
      name: "bsnes_libretro",
      path: "~/Library/Application Support/RetroArch/cores/bsnes_libretro.dylib",
    },
  ],
};

const PLATFORM_OPTIONS: { value: EmulatorPlatform; label: string }[] = [
  { value: "switch", label: "Nintendo Switch" },
  { value: "ps2", label: "PlayStation 2" },
  { value: "gamecube", label: "GameCube" },
  { value: "wii", label: "Wii" },
  { value: "psp", label: "PSP" },
  { value: "ps1", label: "PlayStation 1" },
  { value: "gba", label: "Game Boy Advance" },
  { value: "snes", label: "SNES" },
  { value: "n64", label: "Nintendo 64" },
  { value: "nds", label: "Nintendo DS" },
  { value: "custom", label: "Custom" },
];

export function useEmulatorPresets(mock: boolean) {
  return useQuery({
    queryKey: ["emulator-presets", mock],
    staleTime: mock ? Infinity : 30000,
    queryFn: () =>
      mock || !isTauri()
        ? MOCK_PRESETS
        : invoke<PresetsPayload>("emulator_presets"),
  });
}

export function romArtQuery(id: string, mock: boolean) {
  return {
    queryKey: ["rom-art", mock, id],
    queryFn: () =>
      invoke<Partial<Record<Slot, string | null>> | null>("rom_artwork", {
        id,
        preview: mock,
      }),
  };
}

export function useRomArt(id: string, enabled: boolean) {
  const mock = usePrefs((p) => p.mock) || forced;
  return useQuery({
    ...romArtQuery(id, mock),
    enabled: enabled && isTauri() && !mock,
    staleTime: Infinity,
  }).data;
}

export function emulatorDisplayName(
  id: string,
  presets: EmulatorPresetInfo[],
  custom: CustomEmulatorPreset[],
) {
  const builtin = presets.find((x) => x.id === id);
  if (builtin) return builtin.name.toUpperCase();
  const extra = custom.find((x) => x.id === id);
  if (extra) return extra.name.toUpperCase();
  return id.toUpperCase();
}

export function EmulatorSettings({
  mock,
  refresh,
}: {
  mock: boolean;
  refresh: () => void;
}) {
  const p = usePrefs();
  const { data } = useEmulatorPresets(mock);
  const presets = data?.presets || MOCK_PRESETS.presets;
  const cores = data?.cores || [];
  const allEmus = [
    ...presets.map((x) => ({ id: x.id, name: x.name, needsCore: x.needsCore })),
    ...p.customEmulators.map((x) => ({
      id: x.id,
      name: x.name,
      needsCore: false,
    })),
  ];

  const [folderPath, setFolderPath] = useState("");
  const [platform, setPlatform] = useState<EmulatorPlatform>("ps2");
  const [emulatorId, setEmulatorId] = useState("pcsx2");
  const [corePath, setCorePath] = useState("");
  const [error, setError] = useState("");

  const [customName, setCustomName] = useState("");
  const [customExts, setCustomExts] = useState("3ds, cci");
  const [customBin, setCustomBin] = useState("");
  const [customTemplate, setCustomTemplate] = useState('{bin} --fullscreen "{rom}"');

  function defaultEmuForPlatform(plat: EmulatorPlatform) {
    if (plat === "gamecube" || plat === "wii") return "dolphin";
    if (plat === "ps2") return "pcsx2";
    if (plat === "psp") return "ppsspp";
    if (plat === "switch") return "ryujinx";
    if (["gba", "snes", "n64", "ps1", "nds"].includes(plat)) return "retroarch";
    return allEmus[0]?.id || "custom";
  }

  async function browseFolder() {
    setError("");
    try {
      const picked = await invoke<string | null>("pick_rom_folder");
      if (picked) setFolderPath(picked);
    } catch (e) {
      setError(message(e));
    }
  }

  async function browseBinary(onPick: (path: string) => void) {
    setError("");
    try {
      const picked = await invoke<string | null>("pick_emulator_binary");
      if (picked) onPick(picked);
    } catch (e) {
      setError(message(e));
    }
  }

  function addRomFolder() {
    const trimmed = folderPath.trim();
    if (!trimmed) {
      setError("Choose a ROM folder first.");
      return;
    }
    if (emulatorId === "retroarch" && !corePath.trim()) {
      setError("Select a RetroArch core (.dylib).");
      return;
    }
    const id = `${platform}:${trimmed}`;
    const entry = {
      id,
      path: trimmed,
      platform,
      emulatorId,
      corePath: emulatorId === "retroarch" ? corePath.trim() : undefined,
    };
    set({
      romFolders: [...p.romFolders.filter((f) => f.id !== id), entry],
    });
    setFolderPath("");
    setError("");
    refresh();
  }

  function addCustomPreset() {
    const name = customName.trim();
    const bin = customBin.trim();
    const tpl = customTemplate.trim();
    const exts = customExts
      .split(",")
      .map((x) => x.trim().replace(/^\./, "").toLowerCase())
      .filter(Boolean);
    if (!name || !bin || !tpl.includes("{rom}")) {
      setError("Provide a name, binary path, and template containing {rom}.");
      return;
    }
    const id =
      "custom-" +
      name
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-|-$/g, "");
    const next: CustomEmulatorPreset = {
      id: id || "custom-" + Date.now(),
      name,
      binaryPath: bin,
      extensions: exts,
      argsTemplate: tpl,
    };
    set({
      customEmulators: [
        ...p.customEmulators.filter((x) => x.id !== next.id),
        next,
      ],
    });
    setCustomName("");
    setCustomBin("");
    setError("");
    refresh();
  }

  return (
    <Collapsible title="Retro Emulators & ROMs">
      <h3>ROM Folders</h3>
      <AnimatePresence initial={false}>
        {p.romFolders.map((folder) => {
          const coreName = folder.corePath?.split("/").pop();
          return (
            <motion.div
              className="romFolderRow"
              key={folder.id}
              layout
              initial={{ opacity: 0, height: 0, scale: 0.97 }}
              animate={{ opacity: 1, height: "auto", scale: 1 }}
              exit={{ opacity: 0, height: 0, scale: 0.97 }}
              transition={{ duration: 0.2, ease: EASE }}
              style={{ overflow: "hidden" }}
            >
              <div className="romFolderMeta">
                <div className="romFolderTop">
                  <span className="miniBadge">
                    {PLATFORM_BADGE[folder.platform]}
                  </span>
                  <span className="miniEmu">
                    {emulatorDisplayName(
                      folder.emulatorId,
                      presets,
                      p.customEmulators,
                    )}
                  </span>
                  {coreName && <small className="truncate">{coreName}</small>}
                </div>
                <span className="romFolderPath">{folder.path}</span>
              </div>
              <button
                aria-label={"Remove ROM folder " + folder.path}
                onClick={() => {
                  set({
                    romFolders: p.romFolders.filter((f) => f.id !== folder.id),
                  });
                  refresh();
                }}
              >
                <X size={16} />
              </button>
            </motion.div>
          );
        })}
      </AnimatePresence>
      {!p.romFolders.length && (
        <p>Map folders (including external SSDs) to a console and emulator.</p>
      )}

      <div className="emuBox">
        <div className="row compactRow">
          <input
            value={folderPath}
            onChange={(e) => setFolderPath(e.target.value)}
            placeholder="/Volumes/Game SSD/ROMs/PS2"
          />
          {!mock && (
            <button
              className="glass iconBtn"
              aria-label="Browse ROM folder"
              onClick={() => void browseFolder()}
            >
              <FolderPlus size={16} />
            </button>
          )}
        </div>
        <div className="emuGrid">
          <select
            aria-label="ROM Platform"
            value={platform}
            onChange={(e) => {
              const next = e.target.value as EmulatorPlatform;
              setPlatform(next);
              setEmulatorId(defaultEmuForPlatform(next));
            }}
          >
            {PLATFORM_OPTIONS.map((opt) => (
              <option key={opt.value} value={opt.value}>
                {opt.label}
              </option>
            ))}
          </select>
          <select
            aria-label="ROM Emulator"
            value={emulatorId}
            onChange={(e) => setEmulatorId(e.target.value)}
          >
            {allEmus.map((emu) => (
              <option key={emu.id} value={emu.id}>
                {emu.name}
              </option>
            ))}
          </select>
        </div>
        <SmoothCollapse show={emulatorId === "retroarch"}>
          <select
            aria-label="RetroArch Core"
            value={corePath}
            onChange={(e) => setCorePath(e.target.value)}
            style={{ width: "100%" }}
          >
            <option value="">Select RetroArch core (.dylib)…</option>
            {cores.map((c) => (
              <option key={c.path} value={c.path}>
                {c.name}
              </option>
            ))}
          </select>
        </SmoothCollapse>
        <button className="wide" onClick={addRomFolder}>
          <Plus size={16} />
          Add ROM Folder
        </button>
      </div>

      <Collapsible title="Detected Emulators & Overrides">
        {presets.map((preset) => {
          const ov = p.emulatorOverrides[preset.id] || {};
          return (
            <div className="emuPresetCard" key={preset.id}>
              <div className="row compactRow">
                <strong>{preset.name}</strong>
                <span
                  className={
                    "detectPill " + (preset.detectedPath ? "found" : "")
                  }
                >
                  {preset.detectedPath ? "Detected" : "Not found"}
                </span>
              </div>
              <div className="row compactRow">
                <input
                  value={ov.binaryPath || ""}
                  placeholder={
                    preset.detectedPath || `/Applications/${preset.name}.app`
                  }
                  onChange={(e) =>
                    set({
                      emulatorOverrides: {
                        ...p.emulatorOverrides,
                        [preset.id]: { ...ov, binaryPath: e.target.value },
                      },
                    })
                  }
                />
                {!mock && (
                  <button
                    className="glass iconBtn"
                    aria-label={"Browse " + preset.name + " binary"}
                    onClick={() =>
                      void browseBinary((path) =>
                        set({
                          emulatorOverrides: {
                            ...p.emulatorOverrides,
                            [preset.id]: { ...ov, binaryPath: path },
                          },
                        }),
                      )
                    }
                  >
                    <FolderOpen size={15} />
                  </button>
                )}
              </div>
              <input
                value={ov.argsTemplate || ""}
                placeholder={preset.defaultArgsTemplate}
                onChange={(e) =>
                  set({
                    emulatorOverrides: {
                      ...p.emulatorOverrides,
                      [preset.id]: { ...ov, argsTemplate: e.target.value },
                    },
                  })
                }
              />
            </div>
          );
        })}
        <p>
          Override paths or arguments for forks (e.g. Ryujinx forks). Use{" "}
          <code>{"{rom}"}</code> and <code>{"{core}"}</code>.
        </p>
      </Collapsible>

      <Collapsible title="Custom Emulator Presets">
        <AnimatePresence initial={false}>
          {p.customEmulators.map((preset) => (
            <motion.div
              className="romFolderRow"
              key={preset.id}
              layout
              initial={{ opacity: 0, height: 0, scale: 0.97 }}
              animate={{ opacity: 1, height: "auto", scale: 1 }}
              exit={{ opacity: 0, height: 0, scale: 0.97 }}
              transition={{ duration: 0.2, ease: EASE }}
              style={{ overflow: "hidden" }}
            >
              <div className="romFolderMeta">
                <strong>{preset.name}</strong>
                <span className="romFolderPath">
                  {preset.extensions.join(", ")} · {preset.binaryPath}
                </span>
              </div>
              <button
                aria-label={"Remove preset " + preset.name}
                onClick={() =>
                  set({
                    customEmulators: p.customEmulators.filter(
                      (x) => x.id !== preset.id,
                    ),
                  })
                }
              >
                <Trash2 size={15} />
              </button>
            </motion.div>
          ))}
        </AnimatePresence>
        <input
          value={customName}
          onChange={(e) => setCustomName(e.target.value)}
          placeholder="Preset name (e.g. Azahar)"
        />
        <input
          value={customExts}
          onChange={(e) => setCustomExts(e.target.value)}
          placeholder="Extensions (comma-separated, e.g. 3ds, cci)"
        />
        <div className="row compactRow">
          <input
            value={customBin}
            onChange={(e) => setCustomBin(e.target.value)}
            placeholder="/Applications/CustomEmu.app"
          />
          {!mock && (
            <button
              className="glass iconBtn"
              aria-label="Browse custom emulator binary"
              onClick={() => void browseBinary(setCustomBin)}
            >
              <FolderOpen size={15} />
            </button>
          )}
        </div>
        <input
          value={customTemplate}
          onChange={(e) => setCustomTemplate(e.target.value)}
          placeholder='{bin} --fullscreen "{rom}"'
        />
        <button className="wide" onClick={addCustomPreset}>
          <Plus size={16} />
          Add Custom Preset
        </button>
      </Collapsible>

      {error && <p role="alert">{error}</p>}
    </Collapsible>
  );
}

export function EmulatorDetailDrawer({
  game,
  mock,
  close,
  scope,
  compatSummary,
  refresh,
  onPlay,
  initialTab = "overview",
  onCustomizeArt,
}: {
  game: RomItem;
  mock: boolean;
  close: () => void;
  scope: string;
  compatSummary?: CompatibilityReport;
  refresh: () => void;
  onPlay?: () => void;
  initialTab?: "overview" | "compat";
  onCustomizeArt?: () => void;
}) {
  const p = usePrefs();
  const { t } = useT();
  const { data } = useEmulatorPresets(mock);
  const presets = data?.presets || MOCK_PRESETS.presets;
  const cores = data?.cores || [];
  const ov = p.romOverrides[scope] || {};
  const currentEmu = ov.emulatorId || game.emulatorMeta.emulatorId;
  const currentCore = ov.corePath ?? game.emulatorMeta.corePath ?? "";
  const [activeTab, setActiveTab] = useState<"overview" | "compat">(initialTab);
  const [error, setError] = useState("");
  const [uninstallConfirm, setUninstallConfirm] = useState(false);
  const [uninstallBusy, setUninstallBusy] = useState(false);
  const [uninstallMsg, setUninstallMsg] = useState("");

  const allEmus = [
    ...presets.map((x) => ({ id: x.id, name: x.name })),
    ...p.customEmulators.map((x) => ({ id: x.id, name: x.name })),
  ];

  async function reveal() {
    setError("");
    try {
      await invoke("reveal", { id: game.id });
    } catch (e) {
      setError(message(e));
    }
  }

  return (
    <>
      <div className="romDrawerMeta">
        <span className="miniBadge">
          {PLATFORM_BADGE[game.emulatorMeta.platform]}
        </span>
        <span className="miniEmu">
          {emulatorDisplayName(currentEmu, presets, p.customEmulators)}
        </span>
        {game.emulatorMeta.fileSizeBytes > 0 && (
          <span className="miniEmu">
            {formatBytes(game.emulatorMeta.fileSizeBytes)}
          </span>
        )}
      </div>
      <div className="drawerTabs" role="tablist" aria-label="ROM details sections">
        {(["overview", "compat"] as const).map((tabId) => (
          <button
            key={tabId}
            role="tab"
            data-detail-tab={tabId}
            aria-selected={activeTab === tabId}
            onClick={() => setActiveTab(tabId)}
          >
            {activeTab === tabId && (
              <motion.span
                className="drawerTabPill"
                layoutId="emu-drawer-tab"
                transition={SPRING_PILL}
                aria-hidden="true"
              />
            )}
            <span>
              {tabId === "overview"
                ? t("drawer.tabOverview")
                : t("drawer.tabCompat")}
            </span>
          </button>
        ))}
      </div>
      <AnimatePresence mode="wait" initial={false}>
        {activeTab === "overview" ? (
          <motion.div
            key="emu-overview"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={{ duration: 0.16, ease: EASE }}
          >
      {game.subtitle && <p>{game.subtitle}</p>}
      <div style={{ marginTop: 10, marginBottom: 12 }}>
        <GroupMembershipControl itemId={game.id} scope="games" />
      </div>
      {onPlay && (
        <button
          className="wide primary"
          disabled={!!game.offlineDrive}
          onClick={onPlay}
        >
          <Play size={16} fill="currentColor" />
          {t("hero.play")}
        </button>
      )}
      <button
        className="wide"
        onClick={() => set({ pins: { ...p.pins, [scope]: !game.pinned } })}
      >
        <Pin size={16} />
        {game.pinned ? t("drawer.unpinHome") : t("drawer.pinHome")}
      </button>
      {onCustomizeArt && (
        <button className="wide" onClick={onCustomizeArt}>
          Customize Artwork…
        </button>
      )}
      <h3>Emulator &amp; Core</h3>
      <label className="row">
        Emulator
        <select
          value={currentEmu}
          onChange={(e) =>
            set({
              romOverrides: {
                ...p.romOverrides,
                [scope]: { ...ov, emulatorId: e.target.value },
              },
            })
          }
        >
          {allEmus.map((emu) => (
            <option key={emu.id} value={emu.id}>
              {emu.name}
            </option>
          ))}
        </select>
      </label>
      <SmoothCollapse show={currentEmu === "retroarch"}>
        <label>
          RetroArch Core (.dylib)
          <select
            value={currentCore}
            onChange={(e) =>
              set({
                romOverrides: {
                  ...p.romOverrides,
                  [scope]: { ...ov, corePath: e.target.value },
                },
              })
            }
          >
            <option value="">Select core…</option>
            {cores.map((c) => (
              <option key={c.path} value={c.path}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
      </SmoothCollapse>
      <button className="wide" disabled={mock} onClick={() => void reveal()}>
        Reveal ROM in Finder
        <FolderOpen size={16} />
      </button>
      {uninstallConfirm ? (
        <div className="uninstallBox">
          <p role="alert">
            {t("drawer.uninstallConfirm", {
              title: game.title,
              size: formatBytes(game.emulatorMeta.fileSizeBytes) || "ROM",
            })}
          </p>
          <button
            className="wide danger"
            disabled={uninstallBusy}
            onClick={() => {
              setUninstallBusy(true);
              setError("");
              if (mock || !isTauri()) {
                setUninstallMsg(`Preview · Moved ${game.title} to Trash.`);
                setUninstallConfirm(false);
                setUninstallBusy(false);
                return;
              }
              void invoke<{ freedBytes: number; message: string }>(
                "uninstall_game",
                { id: game.id, mode: "trash", custom: p.custom },
              )
                .then((res) => {
                  setUninstallMsg(res.message);
                  setUninstallConfirm(false);
                  refresh();
                  close();
                })
                .catch((e) => setError(message(e)))
                .finally(() => setUninstallBusy(false));
            }}
          >
            <Trash2 size={15} />
            {t("drawer.uninstallTrash")}
          </button>
          <button
            className="wide"
            disabled={uninstallBusy}
            onClick={() => setUninstallConfirm(false)}
          >
            {t("modal.cancel")}
          </button>
        </div>
      ) : (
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
      )}
      {uninstallMsg && <p role="status">{uninstallMsg}</p>}
      <p className="romFolderPath mt-4">{game.emulatorMeta.romPath}</p>
      {error && <p role="alert">{error}</p>}
          </motion.div>
        ) : (
          <motion.div
            key="emu-compat"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={{ duration: 0.16, ease: EASE }}
          >
      <CompatSection
        item={game}
        mock={mock}
        scope={scope}
        summary={compatSummary}
        refresh={refresh}
      />
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}
