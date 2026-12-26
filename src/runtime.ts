import { create } from "zustand";
import { persist } from "zustand/middleware";
import { convertFileSrc, invoke, isTauri } from "@tauri-apps/api/core";
import { useQuery } from "@tanstack/react-query";
import { movieFolderKeys, steamId } from "./library";
import type {
  CompatUserVerdict,
  CustomEmulatorPreset,
  CustomSite,
  EmulatorOverride,
  Env,
  HubItem,
  ResolutionOverride,
  RomFolderConfig,
  StreamMode,
  UserGroup,
  WorkAppRule,
} from "./library";
import type { LanguagePref } from "./i18n";
export type Slot = "poster" | "hero" | "logo";
export type ArtFitMode = "auto" | "fit" | "fill";
export type MovieViewMode = "folders" | "all" | "groups";
export type Prefs = {
  language: LanguagePref;
  overlayHotkey: string;
  reduce: boolean;
  autoConsole: boolean;
  dedicatedGameSpace: boolean;
  idleMinutes: number;
  focusOn: string;
  focusOff: string;
  watchConfig: string;
  preferred: Record<string, string>;
  demoOffline: boolean;
  demoPressure: boolean;
  demoNetworkOffline: boolean;
  autoPauseSpotify: boolean;
  tvAgent: string;
  customArt: Record<string, Partial<Record<Slot, string>>>;
  folderArt: Record<string, Partial<Record<Slot, string>>>;
  groups: UserGroup[];
  movieViewMode: MovieViewMode;
  artFit: Record<string, ArtFitMode>;
  playlists: Record<string, { title: string; uri: string }[]>;
  folders: string[];
  iina: string;
  tracks: Record<string, string>;
  mock: boolean;
  muted: boolean;
  custom: string;
  paths: string[];
  pins: Record<string, boolean>;
  recent: Record<string, number>;
  overrides: Record<string, Env>;
  resolutions: Record<string, ResolutionOverride>;
  preview: Env;
  sites: Record<string, CustomSite[]>;
  modes: Record<string, StreamMode>;
  romFolders: RomFolderConfig[];
  emulatorOverrides: Record<string, EmulatorOverride>;
  customEmulators: CustomEmulatorPreset[];
  romOverrides: Record<string, { emulatorId?: string; corePath?: string }>;
  workApps: WorkAppRule[];
  autoRestoreWorkApps: boolean;
  mockVerdicts: Record<string, CompatUserVerdict>;
  onboardingCompleted: boolean;
};
export const usePrefs = create<Prefs>()(
  persist<Prefs>(
    () => ({
      language: "auto",
      overlayHotkey: "Cmd+Shift+G",
      folders: [],
      reduce: false,
      autoConsole: false,
      dedicatedGameSpace: true,
      idleMinutes: 4,
      focusOn: "",
      focusOff: "",
      watchConfig: "",
      preferred: {},
      demoOffline: true,
      demoPressure: false,
      demoNetworkOffline: false,
      autoPauseSpotify: true,
      tvAgent: "",
      customArt: {},
      folderArt: {},
      groups: [],
      movieViewMode: "folders",
      artFit: {},
      playlists: {},
      iina: "",
      tracks: {},
      mock: !isTauri(),
      muted: false,
      custom: "",
      paths: [],
      pins: {},
      recent: {},
      overrides: {},
      resolutions: {},
      preview: {},
      sites: {},
      modes: {},
      romFolders: [],
      emulatorOverrides: {},
      customEmulators: [],
      romOverrides: {},
      workApps: [],
      autoRestoreWorkApps: false,
      mockVerdicts: {},
      onboardingCompleted: false,
    }),
    { name: "atrium-v1" },
  ),
);
export const set = usePrefs.setState;
export const forced = import.meta.env.VITE_MOCK_LIBRARY === "1";

export function resolveCustomArtPath(
  prefs: Pick<Prefs, "customArt" | "folderArt">,
  item: HubItem,
  slot: Slot,
  scopedPrefix: string,
): string | undefined {
  const direct = prefs.customArt[scopedPrefix + item.id]?.[slot];
  if (direct) return direct;
  if (item.kind === "local_movie") {
    for (const fk of movieFolderKeys(item)) {
      const inherited = prefs.folderArt[scopedPrefix + fk]?.[slot];
      if (inherited) return inherited;
    }
  }
  return undefined;
}
const names = {
  hero: "library_hero.jpg",
  logo: "logo.png",
  tile: "header.jpg",
  poster: "library_600x900.jpg",
};
export function useArt(
  item: HubItem,
  kind: keyof typeof names,
  enabled = true,
) {
  const id = steamId(item);
  const local = item.artwork[(kind + "Url") as keyof typeof item.artwork];
  return useQuery({
    queryKey: ["art", id, kind, local],
    enabled: enabled && !!(id || local),
    staleTime: Infinity,
    queryFn: async () => {
      if (local) return local;
      if (!isTauri())
        return (
          "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/" +
          id +
          "/" +
          names[kind]
        );
      const file = await invoke<string | null>("artwork", {
        id: Number(id),
        kind,
      });
      return file ? convertFileSrc(file) : null;
    },
  }).data;
}
let context: AudioContext | undefined;
export function tick(launch = false) {
  if (usePrefs.getState().muted || !window.AudioContext) return;
  context ??= new AudioContext();
  if (context.state === "suspended") {
    if (!navigator.userActivation?.isActive) return;
    void context.resume();
  }
  const o = context.createOscillator(),
    g = context.createGain(),
    t = context.currentTime,
    d = launch ? 0.14 : 0.048;
  o.frequency.setValueAtTime(launch ? 210 : 155, t);
  o.frequency.exponentialRampToValueAtTime(launch ? 310 : 85, t + d);
  g.gain.setValueAtTime(0, t);
  g.gain.linearRampToValueAtTime(0.035, t + 0.005);
  g.gain.exponentialRampToValueAtTime(0.0001, t + d);
  o.connect(g).connect(context.destination);
  o.start();
  o.stop(t + d);
}
export function message(e: unknown) {
  return typeof e === "object" && e && "message" in e
    ? String(e.message)
    : String(e);
}
