import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { Globe, RefreshCw, ArrowUpRight, Pin } from "lucide-react";
import type { Stream, StreamMode, CustomSite } from "./library";
import { usePrefs, set, message } from "./runtime";

const presets = [
  {
    id: "web:youtube",
    title: "YouTube",
    url: "https://www.youtube.com/",
    logo: "youtube-wordmark-dark",
  },
  {
    id: "web:netflix",
    title: "Netflix",
    url: "https://www.netflix.com/",
    logo: "netflix-wordmark",
  },
  {
    id: "web:disneyplus",
    title: "Disney+",
    url: "https://www.disneyplus.com/",
    logo: "disneyplus",
  },
  {
    id: "web:spotify",
    title: "Spotify",
    url: "https://open.spotify.com/",
    logo: "spotify",
  },
];
const modeLabels: Record<StreamMode, string> = {
  safari_webapp: "Safari Web App",
  external_url: "Default browser",
  embedded_webview: "YouTube TV",
};
export function streamLabel(g: Stream) {
  if (g.id === "web:spotify") return "Music player";
  return modeLabels[g.streamingMeta.launchMode];
}
export function needsSetup(g: Stream) {
  return (
    g.streamingMeta.launchMode === "safari_webapp" &&
    !g.streamingMeta.safariAppPath
  );
}
const host = (url: string) =>
  new URL(url).hostname.replace(/^www\./, "").replace(/\.$/, "");
export function useStreaming(mock: boolean) {
  const { sites, modes } = usePrefs();
  const installed = useQuery({
    queryKey: ["safari-apps", mock],
    queryFn: () =>
      mock
        ? ({ "youtube.com": "Preview" } as Record<string, string>)
        : invoke<Record<string, string>>("safari_apps"),
    refetchOnWindowFocus: "always",
  });
  const group = mock ? "demo" : "live";
  const custom = sites[group] || [];
  const services: Stream[] = [...presets, ...custom].map((site) => {
    const path = installed.data?.[host(site.url)];
    const youtube = site.id === "web:youtube";
    const logo = "logo" in site ? "/brands/" + site.logo + ".svg" : undefined;
    const mode = youtube
      ? (modes[group] ?? "embedded_webview")
      : logo && site.id !== "web:spotify"
        ? "safari_webapp"
        : "external_url";
    return {
      id: site.id,
      title: site.title,
      kind: "streaming_web",
      artwork: { logoUrl: logo, tileUrl: logo },
      pinned: mock && site.id === "web:netflix",
      streamingMeta: { url: site.url, launchMode: mode, safariAppPath: path },
    };
  });
  function save(site: CustomSite, remove = false) {
    const entries = remove
      ? custom.filter((x) => x.id !== site.id)
      : custom.some((x) => x.id === site.id)
        ? custom.map((x) => (x.id === site.id ? site : x))
        : [...custom, site];
    set({ sites: { ...sites, [group]: entries } });
  }
  return {
    services,
    installed,
    save,
    changeMode: (mode: StreamMode) =>
      set({ modes: { ...modes, [group]: mode } }),
  };
}
export async function launchStream(g: Stream, setup = false) {
  const mode = setup ? "setup" : g.streamingMeta.launchMode;
  if (mode === "embedded_webview")
    return invoke<void>("open_youtube_tv", {
      userAgent: usePrefs.getState().tvAgent,
    });
  const url = g.streamingMeta.url;
  await invoke("launch_stream", { url, mode });
}
export function SetupGuide({
  game,
  refresh,
}: {
  game: Stream;
  refresh: () => void;
}) {
  return (
    <div className="setupGuide">
      <ol aria-label={"Set up " + game.title}>
        <li>Open in Safari</li>
        <li>
          Choose <b>File → Add to Dock</b>
        </li>
      </ol>
      <button
        className="round glass"
        title="Check again"
        aria-label="Check again"
        onClick={refresh}
      >
        <RefreshCw size={15} />
      </button>
    </div>
  );
}
export function ServicePanel({
  game,
  changeMode,
  pin,
  close,
  save,
}: {
  game?: Stream;
  changeMode: (mode: StreamMode) => void;
  pin: () => void;
  close: () => void;
  save: (site: CustomSite, remove?: boolean) => void;
}) {
  const [name, rename] = useState(game?.title || ""),
    [url, edit] = useState(game?.streamingMeta.url || ""),
    [error, fail] = useState(""),
    [remove, confirm] = useState(false);
  const builtin = presets.some((site) => site.id === game?.id);
  return (
    <>
      {game && (
        <>
          <p>{host(game.streamingMeta.url)}</p>
          <button className="wide" onClick={pin}>
            <Pin size={16} />
            {game.pinned ? "Unpin from Home" : "Pin to Home"}
          </button>
        </>
      )}
      {builtin && game ? (
        game.id === "web:youtube" ? (
          <>
            <h3>Open YouTube with</h3>
            {Object.entries(modeLabels).map(([mode, title]) => (
              <label key={mode} className="row">
                {title}
                <input
                  type="radio"
                  name="launch"
                  checked={game.streamingMeta.launchMode === mode}
                  onChange={() => changeMode(mode as StreamMode)}
                />
              </label>
            ))}
            <p>
              {game.streamingMeta.launchMode === "embedded_webview"
                ? "Use the D-pad or arrow keys in YouTube TV. Press ⌘W to return to Atrium."
                : game.streamingMeta.launchMode === "external_url"
                  ? "Uses your default macOS browser."
                  : needsSetup(game)
                    ? "Follow the two steps on Media to add the web app."
                    : "Opens the installed YouTube web app."}
            </p>
            <button className="primary wide" onClick={close}>
              Done
            </button>
          </>
        ) : (
          <>
            <h3>Safari Web App</h3>
            <p>
              {needsSetup(game)
                ? "Open in Safari, then choose File → Add to Dock."
                : game.streamingMeta.safariAppPath}
            </p>
            <p className="mt-4">
              Playback quality depends on your display, subscription and the
              service.
            </p>
          </>
        )
      ) : (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            try {
              const site = new URL(url.trim());
              if (
                !name.trim() ||
                site.protocol !== "https:" ||
                site.username ||
                site.password
              )
                throw Error(
                  "Enter a name and an HTTPS address without credentials.",
                );
              if (
                presets.some(
                  (p) =>
                    host(site.href) === host(p.url) ||
                    host(site.href).endsWith("." + host(p.url)),
                )
              )
                throw Error("Choose the built-in service for this website.");
              save({
                id: game?.id ?? "web:custom:" + crypto.randomUUID(),
                title: name.trim(),
                url: site.href,
              });
            } catch (e) {
              fail(
                e instanceof TypeError
                  ? "Enter a valid HTTPS address."
                  : message(e),
              );
            }
          }}
        >
          <label>
            Service name
            <input
              required
              maxLength={42}
              value={name}
              onChange={(e) => rename(e.target.value)}
              placeholder="Vimeo"
            />
          </label>
          <label>
            Website
            <input
              required
              type="url"
              maxLength={2048}
              value={url}
              onChange={(e) => edit(e.target.value)}
              placeholder="https://vimeo.com"
            />
          </label>
          <p>
            Opens in your default browser. Use a public link without sign-in
            tokens.
          </p>
          {error && <p role="alert">{error}</p>}
          <button className="primary wide" type="submit">
            {game ? "Save changes" : "Add service"}
            <ArrowUpRight size={16} />
          </button>
          {game && (
            <button
              type="button"
              className="danger wide"
              onClick={() =>
                remove
                  ? save(
                      {
                        id: game.id,
                        title: game.title,
                        url: game.streamingMeta.url,
                      },
                      true,
                    )
                  : confirm(true)
              }
            >
              {remove ? "Confirm removal" : "Remove service"}
            </button>
          )}
        </form>
      )}
    </>
  );
}

export function BrandScene({ game }: { game: Stream }) {
  const brand = game.id.split(":")[1];
  return (
    <div aria-hidden className={"ambient " + brand}>
      {brand === "spotify" ? (
        <img className="record" src="/brands/spotify.svg" alt="" />
      ) : brand === "youtube" ? (
        <div className="playSculpture">
          <img src="/brands/youtube.svg" alt="" />
        </div>
      ) : brand === "netflix" ? (
        <img className="monogram" src="/brands/netflix-icon.svg" alt="" />
      ) : brand === "disneyplus" ? (
        <>
          <div className="orbit" />
          <div className="stars" />
        </>
      ) : (
        <Globe strokeWidth={0.45} />
      )}
    </div>
  );
}
