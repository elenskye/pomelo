// The 模块坞's shared pieces (the 模块坞 itself is the 贴纸簿 now, StickerBook.tsx; B3, 2026-11-08): a module's menu
// (置顶 / 隐藏 / 图标和颜色 / 移到; a made one also 删除…, its open pages close), a category's name that renames in place, a module's row (the 已隐藏 list), and
// each module's line of live text (Rust dock.rs).
import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { Bird, Ellipsis, Eye, EyeOff, Palette, Pin, PinOff, Trash2 } from "@/shared/icons";
import { useCustomMutations } from "@/modules/custom/api";
import { useConfirm, useToast } from "@/shared/feedback";
import { markSvg, YouziBadge } from "@/shared/marks";
import { toneColor, type Dock } from "./dock";
import { pressModule, useDragNow } from "./drag";
import { LookDialog } from "./LookPicker";
import { type MenuAt } from "./Menu";
import { ModuleIcon } from "./ModuleIcon";
import { splitPath } from "./modules";
import { useTabs } from "./tabs";

export const liveKey = ["dock_live"];
export const liveText = () => invoke<Record<string, string>>("dock_live");
export const useDockLive = () => useQuery({ queryKey: liveKey, queryFn: liveText, staleTime: 0, refetchInterval: 3000 });

/** A made module's id (五花八门 list/N, 循序渐进 progress/N) → its number. */
const madeId = (m: string) => (/^(list|progress)\/(\d+)$/.exec(m) ? Number(m.split("/")[1]) : null);

/** 置顶 / 隐藏 / 图标和颜色 / 移到 (and 删除… for a made module) for one module, at the pointer or under a button. Render
 *  `dialog` next to the menu. */
export function useModuleMenu(dock: Dock) {
  const [open, setOpen] = useState<MenuAt | null>(null);
  const [look, setLook] = useState<string | null>(null);
  const [confirm, confirmDialog] = useConfirm();
  const remove = useCustomMutations().remove;
  const tabs = useTabs();
  const toast = useToast();
  const del = async (m: string, id: number) => {
    const name = dock.defs.get(m)?.label ?? "";
    const ok = await confirm({ title: `删除「${name}」？`, message: "里面记的一起删掉", confirmLabel: "删除", danger: true });
    if (!ok) return;
    remove.mutate(id, {
      onSuccess: () => {
        // its pages on the desk go with it (last first, so the indexes hold)
        tabs.tabs.map((t, i) => (splitPath(t.path).module === m ? i : -1)).filter((i) => i >= 0).reverse().forEach((i) => tabs.close(i));
        toast("已删除");
      },
    });
  };
  const rows = (m: string): MenuAt["rows"] => {
    const pinned = dock.layout.pinned.includes(m),
      hidden = dock.hidden.includes(m),
      cur = dock.catOf(m)?.id,
      made = madeId(m);
    return [
      { label: pinned ? "取消置顶" : "置顶", icon: pinned ? <PinOff size={14} /> : <Pin size={14} />, onSelect: () => dock.togglePin(m) },
      { label: hidden ? "取消隐藏" : "隐藏", icon: hidden ? <Eye size={14} /> : <EyeOff size={14} />, onSelect: () => dock.toggleHide(m) },
      ...(m !== "youzi" ? [{ label: "图标和颜色…", icon: <Palette size={14} />, onSelect: () => setLook(m) }] : []),
      "-",
      { head: "移到" },
      ...dock.layout.cats.map((c) => ({ label: c.name, dot: toneColor(c), checked: c.id === cur, onSelect: () => dock.move(m, `cat:${c.id}`) })),
      ...(made !== null ? ["-" as const, { label: "删除…", icon: <Trash2 size={14} />, onSelect: () => void del(m, made) }] : []),
    ];
  };
  const lookDef = look ? dock.defs.get(look) : undefined;
  return {
    open,
    close: () => setOpen(null),
    dialog: (
      <>
        {lookDef && <LookDialog def={lookDef} onClose={() => setLook(null)} />}
        {confirmDialog}
      </>
    ),
    at: (e: React.MouseEvent, m: string) => {
      e.preventDefault();
      setOpen({ x: e.clientX, y: e.clientY, rows: rows(m) });
    },
    below: (el: HTMLElement, m: string) => {
      const r = el.getBoundingClientRect();
      setOpen({ x: r.left, y: r.bottom + 4, rows: rows(m) });
    },
  };
}
type ModuleMenu = ReturnType<typeof useModuleMenu>;

function MoreButton(props: { label: string; onOpen: (el: HTMLElement) => void; className: string }) {
  return (
    <button
      type="button"
      aria-label={`${props.label}的菜单`}
      onPointerDown={(e) => e.stopPropagation()}
      onClick={(e) => {
        e.stopPropagation();
        props.onOpen(e.currentTarget);
      }}
      className={`grid size-[22px] place-items-center rounded-md text-muted-foreground opacity-0 hover:bg-black/5 hover:text-foreground group-hover/m:opacity-100 dark:hover:bg-white/5 ${props.className}`}
    >
      <Ellipsis size={14} />
    </button>
  );
}

/** One module in 已隐藏: icon, name, pin mark, live text. */
export function ModuleRow(props: { id: string; dock: Dock; live?: string; menu: ModuleMenu; onOpen: (id: string) => void }) {
  const def = props.dock.defs.get(props.id);
  const drag = useDragNow();
  if (!def) return null;
  return (
    <div
      data-mod={props.id}
      role="link"
      tabIndex={0}
      onPointerDown={(e) => pressModule(e, props.id, "hidden", props.dock.move)}
      onClick={() => props.onOpen(props.id)}
      onKeyDown={(e) => e.key === "Enter" && props.onOpen(props.id)}
      onContextMenu={(e) => props.menu.at(e, props.id)}
      className={`group/m relative flex min-w-0 cursor-default items-center gap-2.5 rounded-control py-1 pr-8 pl-1.5 outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring opacity-70 ${drag?.mod === props.id ? "opacity-40" : ""}`}
    >
      <ModuleIcon def={def} size={26} />
      <span className="flex shrink-0 items-center gap-1 whitespace-nowrap">
        {def.label}
        {def.assistant && (markSvg("pomelo-normal") ? <YouziBadge size={14} /> : <Bird size={12} style={{ color: "var(--module-youzi)" }} />)}
        {props.dock.layout.pinned.includes(props.id) && <Pin size={11} className="text-muted-foreground" />}
      </span>
      <span className="ml-auto min-w-0 truncate text-xs text-muted-foreground">{props.live}</span>
      <MoreButton label={def.label} onOpen={(el) => props.menu.below(el, props.id)} className="absolute top-1/2 right-1 -translate-y-1/2" />
    </div>
  );
}

/** A category's name: click to rename in place (↩ or leaving saves, Esc keeps the old one). */
export function CatName(props: { name: string; editing?: boolean; onEdited?: () => void; onRename: (name: string) => void }) {
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!props.editing || !ref.current) return;
    ref.current.focus();
    getSelection()?.selectAllChildren(ref.current);
    props.onEdited?.();
  }, [props.editing]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <span
      ref={ref}
      contentEditable="plaintext-only"
      suppressContentEditableWarning
      spellCheck={false}
      role="textbox"
      aria-label="分类名"
      onBlur={(e) => {
        const v = e.currentTarget.textContent ?? "";
        if (v.trim() && v.trim() !== props.name) props.onRename(v);
        else e.currentTarget.textContent = props.name;
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          e.currentTarget.blur();
        } else if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          e.currentTarget.textContent = props.name;
          e.currentTarget.blur();
        }
      }}
      className="cursor-text rounded px-1 outline-none hover:bg-card focus:bg-card"
    >
      {props.name}
    </span>
  );
}
