import { useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { AnimatePresence, motion } from "framer-motion";
import { Folder, Layers, Plus, Check, Trash2, Pencil, X, ChevronDown } from "lucide-react";
import { usePrefs, set, resolveCustomArtPath } from "./runtime";
import { useT } from "./i18n";
import { EASE } from "./Motion";
import type { HubItem, UserGroup } from "./library";

export function StatusDropdown<T extends string>({
  value,
  options,
  ariaLabel,
  onChange,
}: {
  value: T;
  options: readonly { value: T; label: string }[];
  ariaLabel: string;
  onChange: (value: T) => void;
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const current = options.find((o) => o.value === value) || options[0];

  useEffect(() => {
    if (!open) return;
    function onDocClick(e: MouseEvent) {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    }
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    }
    document.addEventListener("mousedown", onDocClick);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDocClick);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  return (
    <div className="statusDropdown" ref={rootRef}>
      <button
        type="button"
        className={"statusDropdownTrigger" + (open ? " open" : "")}
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        <span>{current?.label}</span>
        <ChevronDown size={14} className="statusDropdownChevron" aria-hidden="true" />
      </button>
      <AnimatePresence>
        {open && (
          <motion.div
            role="listbox"
            aria-label={ariaLabel}
            className="statusDropdownMenu"
            initial={{ opacity: 0, y: -6, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -4, scale: 0.97 }}
            transition={{ duration: 0.16, ease: EASE }}
          >
            {options.map((opt) => {
              const selected = opt.value === value;
              return (
                <button
                  key={opt.value}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  className={"statusDropdownItem" + (selected ? " active" : "")}
                  onClick={() => {
                    onChange(opt.value);
                    setOpen(false);
                  }}
                >
                  <span>{opt.label}</span>
                  {selected && <Check size={14} aria-hidden="true" />}
                </button>
              );
            })}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

export function createGroup(scope: "games" | "movies", name: string, itemId?: string): UserGroup | null {
  const trimmed = name.trim();
  if (!trimmed) return null;
  const group: UserGroup = {
    id: `grp:${scope}:${Date.now()}:${Math.random().toString(36).slice(2, 7)}`,
    name: trimmed,
    scope,
    itemIds: itemId ? [itemId] : [],
  };
  set((p) => ({ groups: [...p.groups, group] }));
  return group;
}

export function renameGroup(groupId: string, name: string) {
  const trimmed = name.trim();
  if (!trimmed) return;
  set((p) => ({
    groups: p.groups.map((g) => (g.id === groupId ? { ...g, name: trimmed } : g)),
  }));
}

export function deleteGroup(groupId: string) {
  set((p) => ({
    groups: p.groups.filter((g) => g.id !== groupId),
  }));
}

export function toggleGroupItem(groupId: string, itemId: string) {
  set((p) => ({
    groups: p.groups.map((g) => {
      if (g.id !== groupId) return g;
      const has = g.itemIds.includes(itemId);
      return {
        ...g,
        itemIds: has ? g.itemIds.filter((x) => x !== itemId) : [...g.itemIds, itemId],
      };
    }),
  }));
}

export function GroupMembershipControl({
  itemId,
  scope,
}: {
  itemId: string;
  scope: "games" | "movies";
}) {
  const { t } = useT();
  const groups = usePrefs((p) => p.groups).filter((g) => g.scope === scope);
  const [draft, setDraft] = useState("");
  const [open, setOpen] = useState(false);

  const memberCount = groups.filter((g) => g.itemIds.includes(itemId)).length;

  return (
    <div className="groupMembership">
      <button
        type="button"
        className="wide groupToggleBtn"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        <Layers size={16} />
        <span>
          {t("group.manage")}
          {memberCount > 0 ? ` (${memberCount})` : ""}
        </span>
      </button>
      {open && (
        <div className="groupMenu">
          {groups.length > 0 && (
            <div className="groupChecks">
              {groups.map((g) => {
                const checked = g.itemIds.includes(itemId);
                return (
                  <button
                    key={g.id}
                    type="button"
                    className={"groupCheckRow" + (checked ? " active" : "")}
                    onClick={() => toggleGroupItem(g.id, itemId)}
                  >
                    <span className="groupCheckBox" aria-hidden="true">
                      {checked && <Check size={12} />}
                    </span>
                    <span className="truncate">{g.name}</span>
                    <small>{g.itemIds.length}</small>
                  </button>
                );
              })}
            </div>
          )}
          <form
            className="groupCreateRow"
            onSubmit={(e) => {
              e.preventDefault();
              if (createGroup(scope, draft, itemId)) {
                setDraft("");
              }
            }}
          >
            <input
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              placeholder={t("group.newPlaceholder")}
              aria-label={t("group.newPlaceholder")}
            />
            <button
              type="submit"
              className="glass"
              disabled={!draft.trim()}
              aria-label={t("group.create")}
            >
              <Plus size={15} />
            </button>
          </form>
        </div>
      )}
    </div>
  );
}

export function FolderTile({
  name,
  artKey,
  items,
  isGroup = false,
  scopePrefix,
  onOpen,
  onCustomizeArt,
  onRename,
  onDelete,
}: {
  name: string;
  artKey: string;
  items: HubItem[];
  isGroup?: boolean;
  scopePrefix: string;
  onOpen: () => void;
  onCustomizeArt: () => void;
  onRename?: () => void;
  onDelete?: () => void;
}) {
  const { t } = useT();
  const prefs = usePrefs();
  const explicit = prefs.folderArt[scopePrefix + artKey]?.poster;
  const fallbackItem = items.find(
    (it) =>
      resolveCustomArtPath(prefs, it, "poster", scopePrefix) ||
      it.artwork.posterUrl ||
      it.artwork.tileUrl ||
      it.artwork.heroUrl,
  );
  const fallbackCustom = fallbackItem
    ? resolveCustomArtPath(prefs, fallbackItem, "poster", scopePrefix)
    : undefined;
  const rawUrl = explicit
    ? convertFileSrc(explicit)
    : fallbackCustom
      ? convertFileSrc(fallbackCustom)
      : fallbackItem?.artwork.posterUrl ||
        fallbackItem?.artwork.tileUrl ||
        fallbackItem?.artwork.heroUrl;
  const [broken, setBroken] = useState("");
  const imgUrl = rawUrl && rawUrl !== broken ? rawUrl : undefined;

  return (
    <div className="posterWrap folderWrap">
      <button
        type="button"
        className="card folderCard"
        onClick={onOpen}
        onContextMenu={(e) => {
          e.preventDefault();
          onCustomizeArt();
        }}
        aria-label={`${name} (${items.length})`}
      >
        <span className="folderStack" aria-hidden="true" />
        <span className="frame folderFrame">
          <span className={"art poster filmArt" + (imgUrl ? " ready" : "")}>
            {imgUrl ? (
              <img
                src={imgUrl}
                alt=""
                draggable={false}
                onError={() => setBroken(imgUrl)}
              />
            ) : (
              <strong>{name}</strong>
            )}
          </span>
          <span className="folderBadge">
            {isGroup ? <Layers size={12} /> : <Folder size={12} />}
            <span>{items.length}</span>
          </span>
        </span>
        <span className="caption">
          <span className="truncate">{name}</span>
        </span>
        <span className="captionSub">
          {items.length === 1
            ? t("folder.oneItem")
            : t("folder.manyItems").replace("{n}", String(items.length))}
        </span>
      </button>
      <div className="folderOptions">
        <button
          type="button"
          className="options"
          title={t("art.customizeFolder")}
          aria-label={t("art.customizeFolder")}
          onClick={(e) => {
            e.stopPropagation();
            onCustomizeArt();
          }}
        >
          <Plus size={14} />
        </button>
        {onRename && (
          <button
            type="button"
            className="options"
            title={t("group.rename")}
            aria-label={t("group.rename")}
            onClick={(e) => {
              e.stopPropagation();
              onRename();
            }}
          >
            <Pencil size={13} />
          </button>
        )}
        {onDelete && (
          <button
            type="button"
            className="options"
            title={t("group.delete")}
            aria-label={t("group.delete")}
            onClick={(e) => {
              e.stopPropagation();
              onDelete();
            }}
          >
            <Trash2 size={13} />
          </button>
        )}
      </div>
    </div>
  );
}

export function InlineGroupCreator({
  scope,
  onCancel,
  onCreated,
}: {
  scope: "games" | "movies";
  onCancel: () => void;
  onCreated?: (group: UserGroup) => void;
}) {
  const { t } = useT();
  const [name, setName] = useState("");
  return (
    <form
      className="inlineGroupForm"
      onSubmit={(e) => {
        e.preventDefault();
        const g = createGroup(scope, name);
        if (g) {
          setName("");
          onCreated?.(g);
        }
      }}
    >
      <input
        autoFocus
        value={name}
        onChange={(e) => setName(e.target.value)}
        placeholder={t("group.newPlaceholder")}
        aria-label={t("group.newPlaceholder")}
      />
      <button type="submit" className="glass" disabled={!name.trim()}>
        {t("group.create")}
      </button>
      <button
        type="button"
        className="glass round"
        aria-label={t("modal.cancel")}
        onClick={onCancel}
      >
        <X size={14} />
      </button>
    </form>
  );
}
