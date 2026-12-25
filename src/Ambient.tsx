import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { convertFileSrc, invoke, isTauri } from "@tauri-apps/api/core";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Music2 } from "lucide-react";
import { steamId, type HubItem } from "./library";
import { usePrefs } from "./runtime";

export function useAmbient(
  mock: boolean,
  blocked: boolean,
  notify: (s: string) => void,
) {
  const mins = usePrefs((p) => p.idleMinutes);
  const [idle, show] = useState(false);
  const active = useRef(false),
    epoch = useRef(0),
    timer = useRef(0);
  const locked = useRef(blocked);
  locked.current = blocked;
  function schedule() {
    clearTimeout(timer.current);
    if (mins && document.hasFocus() && !document.hidden)
      timer.current = window.setTimeout(() => void begin(false), mins * 60000);
  }
  async function begin(manual = true) {
    if (!document.hasFocus() || document.hidden || active.current) return;
    const ticket = ++epoch.current;
    clearTimeout(timer.current);
    const allowed =
      (manual || !locked.current) &&
      (!isTauri() ||
        (await invoke<boolean>("ambient_allowed").catch(() => false)));
    if (ticket !== epoch.current) return;
    if (!allowed || document.hidden || !document.hasFocus()) {
      if (manual)
        notify("Ambient Mode is unavailable during playback or a game.");
      schedule();
      return;
    }
    active.current = true;
    show(true);
  }
  function wake() {
    const was = active.current;
    epoch.current++;
    active.current = false;
    if (was) show(false);
    schedule();
    return was;
  }
  const gamepad = useRef(wake);
  gamepad.current = wake;
  useEffect(() => {
    function input(e: Event) {
      if ((e.type === "blur" || e.type === "focus") && e.target !== window)
        return;
      const was = wake();
      if (was) {
        if (e.cancelable) e.preventDefault();
        e.stopImmediatePropagation();
        return;
      }
      if (
        e instanceof KeyboardEvent &&
        (e.metaKey || e.ctrlKey) &&
        e.shiftKey &&
        e.key.toLowerCase() === "i" &&
        !locked.current
      ) {
        e.preventDefault();
        e.stopImmediatePropagation();
        void begin();
      }
    }
    const events = [
      "keydown",
      "pointermove",
      "pointerdown",
      "wheel",
      "blur",
      "focus",
    ];
    for (const name of events) window.addEventListener(name, input, true);
    document.addEventListener("visibilitychange", input);
    schedule();
    return () => {
      clearTimeout(timer.current);
      epoch.current++;
      for (const name of events) window.removeEventListener(name, input, true);
      document.removeEventListener("visibilitychange", input);
    };
  }, [mock, mins]);
  return { idle, begin, gamepad };
}
export function Ambient({
  items,
  mock,
  reduce,
}: {
  items: HubItem[];
  mock: boolean;
  reduce: boolean;
}) {
  const [now, time] = useState(new Date()),
    [index, next] = useState(0);
  const [failed, exclude] = useState<string[]>([]);
  const client = useQueryClient();
  const art = usePrefs((p) => p.customArt);
  const { data: track } = useQuery<{
    trackName: string;
    artist: string;
    isPlaying: boolean;
  }>({ queryKey: ["spotify", mock], enabled: false });
  const { data: disk } = useQuery({
    queryKey: ["cached-scenes", mock],
    staleTime: 0,
    enabled: isTauri(),
    queryFn: () => invoke<Record<string, string>>("cached_scenes"),
  });
  const scenes = items.flatMap((item) => {
    if (item.streamingMeta) return [];
    const path = art[(mock ? "demo:" : "") + item.id]?.hero;
    const id = steamId(item);
    const cache =
      client.getQueryData<{ hero?: string }>(["native", mock, item.id])?.hero ||
      client.getQueryData<{ hero?: string }>(["rom-art", mock, item.id])?.hero;
    const file = path || cache || (id && disk?.[id]);
    const src = file
      ? convertFileSrc(file)
      : item.artwork.heroUrl ||
        client.getQueryData<string>(["art", id, "hero", undefined]);
    return src && !failed.includes(src) ? [{ title: item.title, src }] : [];
  });
  const current = scenes[index % scenes.length];
  useEffect(() => {
    const clock = setInterval(() => time(new Date()), 10000);
    const rotate = setInterval(() => next((n) => n + 1), 18000);
    return () => {
      clearInterval(clock);
      clearInterval(rotate);
    };
  }, []);
  return (
    <motion.aside
      className="ambientView"
      aria-label="Ambient Mode"
      initial={{ opacity: 0 }}
      animate={{ opacity: 1, transition: { duration: reduce ? 0 : 0.7 } }}
      exit={{ opacity: 0, transition: { duration: reduce ? 0 : 0.35 } }}
    >
      <AnimatePresence mode="sync">
        {current && (
          <motion.img
            key={current.src}
            alt=""
            src={current.src}
            onError={() => exclude((old) => [...old, current.src])}
            initial={{ opacity: 0, scale: 1 }}
            animate={{
              opacity: 1,
              scale: reduce ? 1 : 1.07,
              x: reduce ? 0 : "-1%",
              transition: {
                opacity: { duration: reduce ? 0 : 1.1 },
                scale: { duration: 18, ease: "linear" },
                x: { duration: 18, ease: "linear" },
              },
            }}
            exit={{ opacity: 0, transition: { duration: reduce ? 0 : 1.1 } }}
          />
        )}
      </AnimatePresence>
      <div className="ambientMeta">
        <div>
          <time>
            {now.toLocaleTimeString("en-US", {
              hour: "numeric",
              minute: "2-digit",
              hour12: false,
            })}
          </time>
          <div>
            {now.toLocaleDateString("en-US", {
              weekday: "long",
              month: "long",
              day: "numeric",
            })}
          </div>
          {track?.isPlaying && (
            <div className="playing glass">
              <Music2 size={16} />
              <span className="truncate">
                {track.trackName} · {track.artist}
              </span>
            </div>
          )}
        </div>
        <span className="truncate">{current?.title || "Atrium"}</span>
      </div>
    </motion.aside>
  );
}
