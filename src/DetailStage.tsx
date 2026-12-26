import { useEffect, useMemo, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { motion } from "framer-motion";
import {
  ArrowLeft,
  Image as ImageIcon,
  Layers,
  Pin,
  Play,
  Radio,
  Settings2,
  SlidersHorizontal,
  Star,
} from "lucide-react";
import {
  formatBytes,
  formatEpisodeCode,
  PLATFORM_LABEL,
  progress,
  sync,
  type CompatibilityReport,
  type HubItem,
  type Movie,
} from "./library";
import { chosen, setMovieTrack } from "./Movies";
import { GroupMembershipControl, StatusDropdown } from "./Groups";
import { resolveCustomArtPath, useArt, usePrefs } from "./runtime";
import { EASE } from "./Motion";

function timePlayed(seconds: number) {
  if (seconds >= 3600) return `${(seconds / 3600).toFixed(1)} hrs played`;
  if (seconds < 60) return "< 1 min played";
  const mins = Math.floor(seconds / 60);
  return `${mins} min${mins === 1 ? "" : "s"} played`;
}

function DetailBackdrop({ item }: { item: HubItem }) {
  const customHero = usePrefs((p) =>
    resolveCustomArtPath(p, item, "hero", p.mock ? "demo:" : ""),
  );
  const customPoster = usePrefs((p) =>
    resolveCustomArtPath(p, item, "poster", p.mock ? "demo:" : ""),
  );
  const steamHero = useArt(item, "hero", !customHero && !item.artwork.heroUrl);
  const url = customHero
    ? convertFileSrc(customHero)
    : item.artwork.heroUrl ||
      steamHero ||
      (customPoster ? convertFileSrc(customPoster) : item.artwork.posterUrl);
  return (
    <div
      className="detailBackdrop"
      style={
        item.artwork.accentColor
          ? { backgroundColor: item.artwork.accentColor }
          : undefined
      }
    >
      {url && <img src={url} alt="" draggable={false} />}
    </div>
  );
}

function EpisodeRow({
  ep,
  active,
  onSelect,
  onPlay,
}: {
  ep: Movie;
  active: boolean;
  onSelect: () => void;
  onPlay: () => void;
}) {
  const m = ep.movieMeta;
  const code = formatEpisodeCode(m.season, m.episode);
  const prog = progress(ep);
  const thumb = usePrefs((p) => {
    const custom = resolveCustomArtPath(p, ep, "hero", p.mock ? "demo:" : "")
      || resolveCustomArtPath(p, ep, "poster", p.mock ? "demo:" : "");
    return custom ? convertFileSrc(custom) : ep.artwork.heroUrl || ep.artwork.posterUrl;
  });

  return (
    <div className={"epCard" + (active ? " active" : "")}>
      <button type="button" className="epThumb" onClick={onPlay} aria-label={`Play ${code || ep.title}`}>
        {thumb ? (
          <img src={thumb} alt="" draggable={false} />
        ) : (
          <span className="epThumbFallback">{code || "EP"}</span>
        )}
        <span className="epThumbPlay" aria-hidden="true">
          <Play size={16} fill="currentColor" />
        </span>
        {prog && (
          <span className="epProgress">
            <span style={{ width: `${Math.min(100, prog.ratio * 100)}%` }} />
          </span>
        )}
      </button>
      <button type="button" className="epMeta" onClick={onSelect}>
        <span className="epCodeLine">
          {code && <span className="epCodeText">{code}</span>}
          {!!m.runtimeMinutes && <span className="epDurText">{m.runtimeMinutes}m</span>}
        </span>
        <strong className="truncate">{m.episodeTitle || ep.title}</strong>
        {m.overview && <span className="epOverview">{m.overview}</span>}
      </button>
    </div>
  );
}

export function DetailStage({
  item,
  allMovies,
  compat,
  mock,
  onClose,
  onSelectItem,
  onPlay,
  onPin,
  onOpenSettings,
  onOpenEngine,
  onOpenCompat,
  onCustomizeArt,
  onWatchTogether,
}: {
  item: HubItem;
  allMovies: Movie[];
  compat?: CompatibilityReport;
  mock: boolean;
  onClose: () => void;
  onSelectItem: (next: HubItem) => void;
  onPlay: (target: HubItem) => void;
  onPin: (target: HubItem) => void;
  onOpenSettings: () => void;
  onOpenEngine: () => void;
  onOpenCompat: () => void;
  onCustomizeArt: () => void;
  onWatchTogether?: (movie: Movie) => void;
}) {
  const isMovie = item.kind === "local_movie";
  const movie = isMovie ? (item as Movie) : undefined;
  const [groupOpen, setGroupOpen] = useState(false);

  // Sibling TV episodes or folder mates
  const { isTvShow, seasonMap, seasonNumbers, folderMates, folderName } = useMemo(() => {
    if (!movie) {
      return {
        isTvShow: false,
        seasonMap: new Map<number, Movie[]>(),
        seasonNumbers: [] as number[],
        folderMates: [] as Movie[],
        folderName: "",
      };
    }
    const m = movie.movieMeta;
    const isTv = m.mediaType === "tv" || typeof m.season === "number";
    const rel = m.relativeFolders || [];
    const showKey = movie.title.toLowerCase().trim();
    const map = new Map<number, Movie[]>();

    if (isTv) {
      const siblings = allMovies.filter((cand) => {
        const cm = cand.movieMeta;
        const candIsTv = cm.mediaType === "tv" || typeof cm.season === "number";
        if (!candIsTv) return false;
        const sameShowFolder =
          rel.length >= 2 &&
          (cm.relativeFolders || []).length >= 1 &&
          cm.relativeFolders![0] === rel[0] &&
          cm.rootFolder === m.rootFolder;
        return (
          sameShowFolder ||
          cand.title.toLowerCase().trim() === showKey ||
          (cm.originalTitle &&
            m.originalTitle &&
            cm.originalTitle.toLowerCase().trim() === m.originalTitle.toLowerCase().trim())
        );
      });
      for (const ep of siblings) {
        const s = typeof ep.movieMeta.season === "number" ? ep.movieMeta.season : 1;
        const list = map.get(s) || [];
        list.push(ep);
        map.set(s, list);
      }
      for (const list of map.values()) {
        list.sort(
          (a, b) =>
            (a.movieMeta.episode ?? 0) - (b.movieMeta.episode ?? 0) ||
            a.title.localeCompare(b.title),
        );
      }
    }
    const seasons = [...map.keys()].sort((a, b) => a - b);

    let mates: Movie[] = [];
    let fName = "";
    if (!isTv && rel.length > 0) {
      fName = rel[rel.length - 1];
      mates = allMovies
        .filter((cand) => {
          const cr = cand.movieMeta.relativeFolders || [];
          return (
            cand.id !== movie.id &&
            cand.movieMeta.rootFolder === m.rootFolder &&
            cr.length === rel.length &&
            rel.every((seg, i) => cr[i] === seg)
          );
        })
        .sort((a, b) => a.title.localeCompare(b.title));
    }

    return {
      isTvShow: isTv && seasons.length > 0,
      seasonMap: map,
      seasonNumbers: seasons,
      folderMates: mates,
      folderName: fName,
    };
  }, [movie, allMovies]);

  const initialSeason =
    movie && typeof movie.movieMeta.season === "number"
      ? movie.movieMeta.season
      : seasonNumbers[0] ?? 1;
  const [activeSeason, setActiveSeason] = useState(initialSeason);
  useEffect(() => {
    setActiveSeason(initialSeason);
  }, [initialSeason, item.id]);
  useEffect(() => {
    setGroupOpen(false);
  }, [item.id]);

  const seasonEpisodes = seasonMap.get(activeSeason) || [];
  const movieProg = movie ? progress(movie) : undefined;
  const epCode = movie
    ? formatEpisodeCode(movie.movieMeta.season, movie.movieMeta.episode)
    : undefined;

  const embedded = movie?.movieMeta.embeddedSubtitles || [];
  const subtitleOptions = movie
    ? [
        { value: "", label: "Automatic · IINA" },
        ...embedded.map((sub) => ({
          value: `sid:${sub.sid}`,
          label: `Embedded · ${sub.language}${sub.title ? ` (${sub.title})` : ""}`,
        })),
        ...movie.movieMeta.subtitlePaths.map((path, i) => ({
          value: path,
          label: `${movie.movieMeta.languages[i] || "Sub"} · ${path.split("/").pop() || path}`,
        })),
      ]
    : [];

  return (
    <motion.div
      className="detailStage"
      role="dialog"
      aria-modal="false"
      aria-label={item.title}
      initial={{ opacity: 0, y: 12 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, y: 8 }}
      transition={{ duration: 0.24, ease: EASE }}
    >
      <div className="detailTopBar">
        <button type="button" className="detailBackBtn" onClick={onClose}>
          <ArrowLeft size={16} />
          <span>Back</span>
        </button>
        <button
          type="button"
          className="detailGearBtn"
          onClick={onOpenSettings}
          aria-label="More options"
        >
          <Settings2 size={16} />
          <span>{isMovie ? "Options" : "Settings"}</span>
        </button>
      </div>

      <section className="detailHero">
        <DetailBackdrop item={item} />
        <div className="detailHeroInner">
          <div className="detailHeading">
            {epCode && movie?.movieMeta.episodeTitle && (
              <span className="detailEyebrow">
                {epCode} · {movie.movieMeta.episodeTitle}
              </span>
            )}
            <h1>{item.title}</h1>
            <div className="detailMetaRow">
              {movie ? (
                <>
                  {epCode && !movie.movieMeta.episodeTitle && (
                    <span className="detailMetaText">{epCode}</span>
                  )}
                  {movieProg && (
                    <span className="detailMetaText">{movieProg.left}m left</span>
                  )}
                  {movie.movieMeta.year && (
                    <span className="detailMetaText">{movie.movieMeta.year}</span>
                  )}
                  {!!movie.movieMeta.runtimeMinutes && (
                    <span className="detailMetaText">
                      {movie.movieMeta.runtimeMinutes >= 60
                        ? `${Math.floor(movie.movieMeta.runtimeMinutes / 60)}h ${movie.movieMeta.runtimeMinutes % 60}m`
                        : `${movie.movieMeta.runtimeMinutes}m`}
                    </span>
                  )}
                  {!!movie.movieMeta.rating && (
                    <span className="detailMetaText detailStar">
                      <Star size={13} fill="currentColor" />
                      {movie.movieMeta.rating.toFixed(1)}
                    </span>
                  )}
                  {movie.movieMeta.resolution && (
                    <span className="detailMetaTag">{movie.movieMeta.resolution}</span>
                  )}
                  {movie.movieMeta.codec && (
                    <span className="detailMetaTag">{movie.movieMeta.codec}</span>
                  )}
                </>
              ) : (
                <>
                  {!!item.played && (
                    <span className="detailMetaText">{timePlayed(item.played)}</span>
                  )}
                  {item.crossoverMeta && (
                    <span className="detailMetaTag">
                      {item.settings?.CX_GRAPHICS_BACKEND || "Auto"} ·{" "}
                      {sync(item.settings || {})} · {item.crossoverMeta.bottleName}
                    </span>
                  )}
                  {item.kind === "emulator_rom" && (
                    <span className="detailMetaTag">
                      {PLATFORM_LABEL[item.emulatorMeta.platform]} ·{" "}
                      {item.emulatorMeta.emulatorId.toUpperCase()}
                    </span>
                  )}
                  {compat && (
                    <button
                      type="button"
                      className="detailMetaTag detailMetaBtn"
                      onClick={onOpenCompat}
                    >
                      <span
                        className={"compatDot tier-" + compat.tier}
                        aria-hidden="true"
                      />
                      <span>
                        {compat.tier === "verified"
                          ? "Verified"
                          : compat.tier === "playable"
                            ? "Playable"
                            : compat.tier === "caution"
                              ? "Caution"
                              : compat.tier === "blocked"
                                ? "Anti-Cheat"
                                : "Unknown"}
                      </span>
                    </button>
                  )}
                </>
              )}
            </div>
            {movie?.movieMeta.overview && (
              <p className="detailSynopsis">{movie.movieMeta.overview}</p>
            )}
          </div>

          <div className="detailActionRow">
            <button
              type="button"
              className="primary detailPlayBtn"
              disabled={!!item.offlineDrive || !!movie?.movieMeta.downloading}
              onClick={() => onPlay(item)}
            >
              <Play size={18} fill="currentColor" />
              <span>
                {movie?.movieMeta.downloading
                  ? "Downloading…"
                  : movieProg
                    ? "Resume"
                    : mock
                      ? "Preview"
                      : "Play"}
              </span>
            </button>

            {movie && onWatchTogether && (
              <button
                type="button"
                className="detailSecondaryBtn"
                disabled={!!movie.offlineDrive || !!movie.movieMeta.downloading}
                onClick={() => onWatchTogether(movie)}
              >
                <Radio size={15} />
                <span>Watch Together</span>
              </button>
            )}

            {movie && subtitleOptions.length > 0 && (
              <StatusDropdown
                ariaLabel="Subtitle track"
                value={chosen(movie)}
                options={subtitleOptions}
                onChange={(val) => setMovieTrack(movie.id, val)}
              />
            )}

            <button
              type="button"
              className="detailIconBtn"
              title={item.pinned ? "Unpin from Home" : "Pin to Home"}
              aria-label={item.pinned ? "Unpin from Home" : "Pin to Home"}
              onClick={() => onPin(item)}
            >
              <Pin size={16} fill={item.pinned ? "currentColor" : "none"} />
            </button>
            <button
              type="button"
              className={"detailIconBtn" + (groupOpen ? " active" : "")}
              title="Add to Group"
              aria-label="Add to Group"
              onClick={() => setGroupOpen((v) => !v)}
            >
              <Layers size={16} />
            </button>
            <button
              type="button"
              className="detailIconBtn"
              title="Customize Artwork"
              aria-label="Customize Artwork"
              onClick={onCustomizeArt}
            >
              <ImageIcon size={16} />
            </button>
            {!isMovie && (
              <button
                type="button"
                className="detailIconBtn"
                title="Engine & Compatibility"
                aria-label="Engine & Compatibility"
                onClick={item.crossoverMeta ? onOpenEngine : onOpenCompat}
              >
                <SlidersHorizontal size={16} />
              </button>
            )}
          </div>

          {groupOpen && (
            <div className="detailGroupPopover">
              <GroupMembershipControl
                itemId={item.id}
                scope={isMovie ? "movies" : "games"}
              />
            </div>
          )}
        </div>
      </section>

      <div className="detailBody">
        {isTvShow && (
          <section className="detailSection">
            <div className="detailSectionHead">
              <h2>Episodes</h2>
              {seasonNumbers.length > 1 && (
                <div className="filterPills" role="tablist" aria-label="Seasons">
                  {seasonNumbers.map((sn) => (
                    <button
                      key={sn}
                      type="button"
                      role="tab"
                      aria-selected={activeSeason === sn}
                      aria-pressed={activeSeason === sn}
                      onClick={() => setActiveSeason(sn)}
                    >
                      {activeSeason === sn && (
                        <motion.span
                          className="filterPillBg"
                          layoutId="detail-season-pill"
                          aria-hidden="true"
                        />
                      )}
                      Season {sn}
                    </button>
                  ))}
                </div>
              )}
            </div>
            <div className="epList">
              {seasonEpisodes.map((ep) => (
                <EpisodeRow
                  key={ep.id}
                  ep={ep}
                  active={ep.id === item.id}
                  onSelect={() => onSelectItem(ep)}
                  onPlay={() => onPlay(ep)}
                />
              ))}
            </div>
          </section>
        )}

        {!isTvShow && folderMates.length > 0 && (
          <section className="detailSection">
            <div className="detailSectionHead">
              <h2>More in {folderName}</h2>
            </div>
            <div className="detailMatesRow">
              {folderMates.map((mate) => (
                <button
                  key={mate.id}
                  type="button"
                  className="detailMateCard"
                  onClick={() => onSelectItem(mate)}
                >
                  <span className="detailMateFrame">
                    {mate.artwork.posterUrl || mate.artwork.heroUrl ? (
                      <img
                        src={mate.artwork.posterUrl || mate.artwork.heroUrl}
                        alt=""
                        draggable={false}
                      />
                    ) : (
                      <strong>{mate.title}</strong>
                    )}
                  </span>
                  <span className="truncate">{mate.title}</span>
                </button>
              ))}
            </div>
          </section>
        )}

        {!isMovie && (
          <section className="detailSection">
            <div className="detailSummaryGrid">
              <div className="detailSummaryCard">
                <small>Library &amp; Time</small>
                <strong>
                  {item.crossoverMeta
                    ? item.crossoverMeta.bottleName
                    : item.emulatorMeta
                      ? PLATFORM_LABEL[item.emulatorMeta.platform]
                      : "macOS Native"}
                </strong>
                <span>
                  {item.played ? timePlayed(item.played) : "Not played yet"}
                  {item.crossoverMeta?.sizeOnDiskBytes
                    ? ` · ${formatBytes(item.crossoverMeta.sizeOnDiskBytes)}`
                    : item.emulatorMeta?.fileSizeBytes
                      ? ` · ${formatBytes(item.emulatorMeta.fileSizeBytes)}`
                      : ""}
                </span>
              </div>

              <button
                type="button"
                className="detailSummaryCard clickable"
                onClick={onOpenCompat}
              >
                <small>Compatibility</small>
                <strong>
                  {compat
                    ? compat.tier === "verified"
                      ? "Verified"
                      : compat.tier === "playable"
                        ? "Playable"
                        : compat.tier === "caution"
                          ? "Caution"
                          : compat.tier === "blocked"
                            ? "Anti-Cheat Blocked"
                            : "Unknown"
                    : "Check Compatibility"}
                </strong>
                <span>
                  {compat?.expectedPerformance || "View recommendations and verdicts"}
                </span>
              </button>

              {item.crossoverMeta && (
                <button
                  type="button"
                  className="detailSummaryCard clickable"
                  onClick={onOpenEngine}
                >
                  <small>Graphics Engine</small>
                  <strong>
                    {(item.settings?.CX_GRAPHICS_BACKEND || "Auto").toUpperCase()}
                  </strong>
                  <span>
                    Sync: {sync(item.settings || {}).toUpperCase()} · Configure display
                    &amp; overrides
                  </span>
                </button>
              )}
            </div>
          </section>
        )}
      </div>
    </motion.div>
  );
}
