import { useState } from "react";
import { invoke, convertFileSrc, isTauri } from "@tauri-apps/api/core";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "framer-motion";
import { RotateCw, Search, Trash2, Check } from "lucide-react";
import { usePrefs, set, message, type Slot, type ArtFitMode, forced } from "./runtime";
import { useT } from "./i18n";
import { Collapsible, EASE, SPRING_PILL } from "./Motion";
import agent from "./tv-ua.txt?raw";

type SgdbCandidate = {
  id: number;
  url: string;
  thumb: string;
  width: number;
  height: number;
  style?: string;
  mime?: string;
  score?: number;
};

export function accent(img: HTMLImageElement) {
  try {
    const c = document.createElement("canvas");
    c.width = c.height = 16;
    const ctx = c.getContext("2d")!;
    ctx.drawImage(img, 0, 0, 16, 16);
    const pixels = ctx.getImageData(0, 0, 16, 16).data;
    const buckets = new Map<number, number[]>();
    for (let i = 0; i < pixels.length; i += 4) {
      const [r, g, b, a] = pixels.slice(i, i + 4);
      const hi = Math.max(r, g, b),
        lo = Math.min(r, g, b);
      if (a < 140 || hi < 45 || lo > 218) continue;
      const k = (r >> 6) * 16 + (g >> 6) * 4 + (b >> 6);
      const v = buckets.get(k) || [0, 0, 0, 0, 0];
      v[0] += 1 + (hi - lo) / 60;
      v[1] += r;
      v[2] += g;
      v[3] += b;
      v[4]++;
      buckets.set(k, v);
    }
    const hit = [...buckets.values()].sort((a, b) => b[0] - a[0])[0];
    if (hit)
      return (
        "rgb(" +
        hit
          .slice(1, 4)
          .map((x) => Math.round(26 + (x / hit[4]) * 0.52))
          .join(",") +
        ")"
      );
  } catch {
    /* The system palette also works for cross-origin covers. */
  }
  return "#40546b";
}
export function nativeQuery(id: string, mock: boolean) {
  return {
    queryKey: ["native", mock, id],
    queryFn: () =>
      invoke<Record<Slot | "icon", string | null> | null>("native_artwork", {
        id,
        preview: mock,
      }),
  };
}
export function useNativeArt(id: string, enabled: boolean) {
  const mock = usePrefs((p) => p.mock) || forced;
  return useQuery({
    ...nativeQuery(id, mock),
    enabled: enabled && isTauri(),
    staleTime: Infinity,
  }).data;
}
export function ArtSettings({ mock }: { mock: boolean }) {
  const p = usePrefs(),
    client = useQueryClient();
  const [input, edit] = useState(""),
    [error, fail] = useState("");
  const saved = useQuery({
    queryKey: ["grid-key"],
    enabled: !mock,
    queryFn: () => invoke<boolean>("grid_key"),
  });
  async function save(value: string) {
    try {
      const exists = await invoke<boolean>("grid_key", { value });
      client.setQueryData(["grid-key"], exists);
      edit("");
      fail("");
      void client.invalidateQueries({
        queryKey: ["native", false],
        refetchType: "all",
      });
      void client.invalidateQueries({
        queryKey: ["rom-art", false],
        refetchType: "all",
      });
    } catch (e) {
      fail(message(e));
    }
  }
  return (
    <>
      {!mock && (
        <div className="settingsField">
          <label>
            SteamGridDB API Key
            <input
              type="password"
              autoComplete="off"
              value={input}
              placeholder={saved.data ? "Saved in Keychain" : "Optional"}
              onChange={(e) => edit(e.target.value)}
            />
          </label>
          <p>
            Look up native and retro games by name. Without a key, Atrium uses
            app icons and obsidian platform cards.
          </p>
          {(saved.data || input.trim()) && (
            <button
              className="settingsInlineBtn"
              onClick={() => void save(input.trim())}
            >
              {input.trim() ? "Save key" : "Remove saved key"}
            </button>
          )}
          {(error || saved.error) && (
            <p role="alert">{error || message(saved.error)}</p>
          )}
        </div>
      )}
      <div className="settingsGroupItem">
        <Collapsible title="Advanced">
          <label>
            YouTube TV User-Agent
            <textarea
              maxLength={512}
              value={p.tvAgent || agent}
              onChange={(e) =>
                set({ tvAgent: e.target.value.replace(/[^\x20-\x7e]/g, "") })
              }
            />
          </label>
          <p>Close and reopen YouTube TV to apply.</p>
          <button
            className="settingsInlineBtn"
            onClick={() => set({ tvAgent: "" })}
          >
            Restore Smart TV default
          </button>
        </Collapsible>
      </div>
    </>
  );
}
export type ArtworkTargetOption = {
  key: string;
  label: string;
  count: number;
};

export function Customize({
  id,
  rawId,
  title,
  mock,
  steamAppId,
  scopePrefix = "",
  folderTargets = [],
  initialTargetKey = "",
  defaultMode = "sgdb",
  onlyTarget = false,
}: {
  id: string;
  rawId: string;
  title: string;
  mock: boolean;
  steamAppId?: string;
  scopePrefix?: string;
  folderTargets?: ArtworkTargetOption[];
  initialTargetKey?: string;
  defaultMode?: "sgdb" | "local";
  onlyTarget?: boolean;
}) {
  const [selectedTargetKey, setSelectedTargetKey] = useState(initialTargetKey);
  const isFolderTarget = !!selectedTargetKey;
  const targetOption = folderTargets.find((f) => f.key === selectedTargetKey);
  const art = usePrefs((p) =>
    isFolderTarget
      ? p.folderArt[scopePrefix + selectedTargetKey]
      : p.customArt[id],
  );
  const fitMode = usePrefs((p) => p.artFit[id] || "auto");
  const { t } = useT();
  const client = useQueryClient();
  const [mode, setMode] = useState<"sgdb" | "local">(defaultMode);
  const [activeSlot, setActiveSlot] = useState<Slot>("poster");
  const [draftQuery, setDraftQuery] = useState(title);
  const [searchTitle, setSearchTitle] = useState(title);
  const [applying, setApplying] = useState<string | null>(null);
  const [clearing, setClearing] = useState(false);
  const [status, setStatus] = useState("");
  const [error, fail] = useState("");

  const candidates = useQuery({
    queryKey: ["sgdb-candidates", searchTitle, activeSlot],
    enabled: !mock && isTauri() && mode === "sgdb" && !!searchTitle.trim(),
    staleTime: 60000,
    queryFn: () =>
      invoke<SgdbCandidate[]>("search_steamgriddb_candidates", {
        title: searchTitle.trim(),
        kind: activeSlot,
      }),
  });

  function invalidateItem() {
    void client.invalidateQueries({
      queryKey: ["native", mock, rawId],
      refetchType: "all",
    });
    void client.invalidateQueries({
      queryKey: ["rom-art", mock, rawId],
      refetchType: "all",
    });
    if (steamAppId) {
      void client.invalidateQueries({
        queryKey: ["art", steamAppId],
        refetchType: "all",
      });
    }
  }

  function saveSlot(slot: Slot, path: string | undefined) {
    if (isFolderTarget) {
      const storeKey = scopePrefix + selectedTargetKey;
      set((p) => {
        const current = { ...(p.folderArt[storeKey] || {}) };
        if (path) current[slot] = path;
        else delete current[slot];
        return { folderArt: { ...p.folderArt, [storeKey]: current } };
      });
      return;
    }
    set((p) => ({
      customArt: {
        ...p.customArt,
        [id]: { ...p.customArt[id], [slot]: path },
      },
    }));
  }

  function statusForSlot(slot: Slot, reset: boolean) {
    if (isFolderTarget && targetOption) {
      return reset
        ? `Reset ${slot} for ${targetOption.label}.`
        : `Applied ${slot} to all ${targetOption.count} items in ${targetOption.label}.`;
    }
    return reset ? `Reset ${slot}.` : `Updated ${slot}.`;
  }

  async function applyCandidate(cand: SgdbCandidate) {
    if (applying) return;
    setApplying(cand.url);
    fail("");
    setStatus("");
    try {
      const path = await invoke<string>("apply_steamgriddb_artwork", {
        id: rawId,
        kind: activeSlot,
        url: cand.url,
      });
      saveSlot(activeSlot, path);
      if (!isFolderTarget) invalidateItem();
      setStatus(statusForSlot(activeSlot, false));
    } catch (e) {
      fail(message(e));
    } finally {
      setApplying(null);
    }
  }

  async function clearCache() {
    if (clearing) return;
    setClearing(true);
    fail("");
    setStatus("");
    try {
      if (isFolderTarget) {
        const storeKey = scopePrefix + selectedTargetKey;
        set((p) => {
          const next = { ...p.folderArt };
          delete next[storeKey];
          return { folderArt: next };
        });
        setStatus("Cleared folder artwork overrides.");
        return;
      }
      if (!mock && isTauri()) {
        await invoke("clear_artwork_cache", { id: rawId });
      }
      set((p) => {
        const next = { ...p.customArt };
        delete next[id];
        return { customArt: next };
      });
      invalidateItem();
      void client.invalidateQueries({ queryKey: ["sgdb-candidates"] });
      setStatus("Artwork cache cleared. Refetching…");
    } catch (e) {
      fail(message(e));
    } finally {
      setClearing(false);
    }
  }

  async function update(slot: Slot, reset = false) {
    try {
      const path = reset
        ? undefined
        : await invoke<string | null>("pick_artwork");
      if (path === null) return;
      saveSlot(slot, path);
      fail("");
      setStatus(statusForSlot(slot, reset));
    } catch (e) {
      fail(message(e));
    }
  }

  return (
    <>
      <h3>{targetOption && onlyTarget ? targetOption.label : title}</h3>
      {folderTargets.length > 0 && !onlyTarget && (
        <label className="applyScope">
          {t("art.applyTo")}
          <select
            value={selectedTargetKey}
            onChange={(e) => {
              setSelectedTargetKey(e.target.value);
              setStatus("");
              fail("");
            }}
          >
            <option value="">{t("art.thisItemOnly")}</option>
            {folderTargets.map((ft) => (
              <option key={ft.key} value={ft.key}>
                {ft.label} ({ft.count})
              </option>
            ))}
          </select>
        </label>
      )}
      {isFolderTarget && targetOption && (
        <p className="applyScopeHint">
          {t("art.folderHint")
            .replace("{name}", targetOption.label)
            .replace("{n}", String(targetOption.count))}
        </p>
      )}
      {!onlyTarget && (
      <div className="row compactRow" style={{ marginBottom: 10 }}>
        <span style={{ fontSize: 13, color: "var(--muted)" }}>
          {t("art.posterScaling")}
        </span>
        <div className="segmented" role="group" aria-label={t("art.posterScaling")}>
          {(
            [
              ["auto", t("art.fitAuto")],
              ["fit", t("art.fitContain")],
              ["fill", t("art.fitCover")],
            ] as const satisfies readonly (readonly [ArtFitMode, string])[]
          ).map(([modeKey, labelText]) => (
            <button
              key={modeKey}
              aria-pressed={fitMode === modeKey}
              onClick={() =>
                set((p) => ({
                  artFit: { ...p.artFit, [id]: modeKey },
                }))
              }
            >
              {fitMode === modeKey && (
                <motion.span
                  className="segPill"
                  layoutId="customize-fit"
                  transition={SPRING_PILL}
                  aria-hidden="true"
                />
              )}
              {labelText}
            </button>
          ))}
        </div>
      </div>
      )}
      <div
        className="segmented customizeTabs"
        role="tablist"
        aria-label="Artwork source"
      >
        {(
          [
            ["sgdb", t("art.browseSgdb")],
            ["local", t("art.localFile")],
          ] as const
        ).map(([key, label]) => (
          <button
            key={key}
            role="tab"
            aria-selected={mode === key}
            aria-pressed={mode === key}
            onClick={() => {
              setMode(key);
              fail("");
              setStatus("");
            }}
          >
            {mode === key && (
              <motion.span
                className="segPill"
                layoutId="customize-mode"
                transition={SPRING_PILL}
                aria-hidden="true"
              />
            )}
            {label}
          </button>
        ))}
      </div>

      <AnimatePresence mode="wait" initial={false}>
        {mode === "sgdb" ? (
          <motion.div
            key="sgdb"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={{ duration: 0.18, ease: EASE }}
          >
            <div
              className="segmented slotTabs"
              role="group"
              aria-label="Artwork slot"
            >
              {(["poster", "hero", "logo"] as const).map((slot) => (
                <button
                  key={slot}
                  aria-pressed={activeSlot === slot}
                  onClick={() => {
                    setActiveSlot(slot);
                    fail("");
                    setStatus("");
                  }}
                >
                  {activeSlot === slot && (
                    <motion.span
                      className="segPill"
                      layoutId="customize-slot"
                      transition={SPRING_PILL}
                      aria-hidden="true"
                    />
                  )}
                  {slot[0].toUpperCase() + slot.slice(1)}
                </button>
              ))}
            </div>

            <form
              className="sgdbSearch"
              onSubmit={(e) => {
                e.preventDefault();
                setSearchTitle(draftQuery.trim());
              }}
            >
              <input
                aria-label="SteamGridDB search title"
                value={draftQuery}
                placeholder="Search SteamGridDB title"
                onChange={(e) => setDraftQuery(e.target.value)}
              />
              <button
                type="submit"
                className="glass iconBtn"
                aria-label="Search SteamGridDB"
                disabled={mock || !isTauri() || candidates.isFetching}
              >
                <Search size={15} />
              </button>
            </form>

            {mock || !isTauri() ? (
              <p>
                Open the Atrium desktop app with a SteamGridDB API key to browse
                candidates.
              </p>
            ) : candidates.isFetching ? (
              <p role="status">Searching SteamGridDB…</p>
            ) : candidates.error ? (
              <p role="alert">{message(candidates.error)}</p>
            ) : (candidates.data || []).length === 0 ? (
              <p>No {activeSlot} candidates found for “{searchTitle}”.</p>
            ) : (
              <div className={"sgdbGrid " + activeSlot}>
                {(candidates.data || []).map((cand) => {
                  const busy = applying === cand.url;
                  const meta = [
                    cand.style,
                    cand.width && cand.height
                      ? `${cand.width}×${cand.height}`
                      : "",
                  ]
                    .filter(Boolean)
                    .join(" · ");
                  return (
                    <button
                      key={cand.id || cand.url}
                      className={
                        "sgdbCard " +
                        activeSlot +
                        (busy ? " busy" : "")
                      }
                      disabled={!!applying}
                      title={meta || cand.url}
                      onClick={() => void applyCandidate(cand)}
                    >
                      <img src={cand.thumb || cand.url} alt="" loading="lazy" />
                      {busy && (
                        <span className="sgdbOverlay" aria-hidden="true">
                          <RotateCw size={16} />
                        </span>
                      )}
                      {meta && <span className="sgdbMeta">{meta}</span>}
                    </button>
                  );
                })}
              </div>
            )}
          </motion.div>
        ) : (
          <motion.div
            key="local"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={{ duration: 0.18, ease: EASE }}
          >
            <p>
              Choose a PNG, JPEG or WebP up to 24 MB. Atrium keeps a cached
              copy.
            </p>
            {(["poster", "hero", "logo"] as const).map((slot) => (
              <div className="row artChoice" key={slot}>
                <button
                  className="glass"
                  disabled={!isTauri()}
                  onClick={() => void update(slot)}
                >
                  {art?.[slot] && (
                    <img
                      src={convertFileSrc(art[slot])}
                      alt=""
                      onError={(e) => (e.currentTarget.hidden = true)}
                    />
                  )}{" "}
                  Choose {slot}…
                </button>
                {art?.[slot] && (
                  <button onClick={() => void update(slot, true)}>Reset</button>
                )}
              </div>
            ))}
            {!isTauri() && <p>Open the Atrium desktop app to choose files.</p>}
          </motion.div>
        )}
      </AnimatePresence>

      <div className="sgdbFooter">
        <button
          className="wide"
          disabled={clearing}
          onClick={() => void clearCache()}
        >
          <Trash2 size={15} />
          {clearing ? "Clearing…" : t("art.clearCache")}
        </button>
        {status && (
          <p className="sgdbStatus" role="status">
            <Check size={14} />
            {status}
          </p>
        )}
        {error && <p role="alert">{error}</p>}
      </div>
    </>
  );
}
