// 手册's left column (2.1.0 P2): the chapters, each with its icon (nav.ts gives the first one, the library changes it), dragged
// to reorder, renamed in place and given another icon from the right-click menu, which also puts all three back. The whole
// column folds into a strip of icons by dragging its dividing line (the grip covers the list's scrollbar too; left of `FOLD_AT` folds it; ← → on the line too). Both are youzi.db `ui.` preferences, outside undo: `ui.handbook.chapters` (what was
// changed; a chapter a later version adds goes at the end) and `ui.handbook.rail`.
import { useRef, useState, type KeyboardEvent, type MouseEvent as ReactMouseEvent } from "react";
import { Menu, type MenuAt } from "@/app/Menu";
import { Pencil, RotateCcw, Shapes } from "@/shared/icons";
import { IconDialog, StoredIcon } from "@/shared/iconLibrary";
import { InlineName } from "@/shared/InlineName";
import { Tip } from "@/shared/handParts";
import { useSortable } from "@/shared/sortable";
import { Picked } from "@/shared/ui";
import { useYouziUi } from "../api";
import { CHAPTERS, isChapter, type Chapter } from "./nav";

type Own = { order?: Chapter[]; names?: Partial<Record<Chapter, string>>; icons?: Partial<Record<Chapter, string>> };

const isOwn = (v: unknown): v is Own => typeof v === "object" && v !== null && !Array.isArray(v);
const isBool = (v: unknown): v is boolean => typeof v === "boolean";

const INDEX = new Map(CHAPTERS.map((c, i) => [c.value, i]));
/** Dragging the dividing line left of this (px from the column's left edge: halfway between the two widths) folds it. */
const FOLD_AT = 104;

/** The chapters as I set them: order, name, icon (`i:<key>`). */
export function useChapters() {
  const [own, setOwn] = useYouziUi<Own>("ui.handbook.chapters", {}, isOwn);
  const saved = (own.order ?? []).filter((v, i, a) => isChapter(v) && a.indexOf(v) === i);
  const order = [...saved, ...CHAPTERS.map((c) => c.value).filter((v) => !saved.includes(v))];
  const list = order.map((v) => {
    const c = CHAPTERS[INDEX.get(v)!];
    const icon = own.icons?.[v];
    return { value: v, label: own.names?.[v] || c.label, icon: icon ?? `i:${c.icon}`, ownIcon: icon ?? null, ownName: !!own.names?.[v] };
  });
  const changed = !!(own.order?.length || Object.keys(own.names ?? {}).length || Object.keys(own.icons ?? {}).length);
  const put = (key: "names" | "icons", v: Chapter, value: string | null) => {
    const next: Partial<Record<Chapter, string>> = { ...own[key] };
    if (value) next[v] = value;
    else delete next[v];
    setOwn({ ...own, [key]: next });
  };
  return {
    list,
    changed,
    reorder: (ids: number[]) => setOwn({ ...own, order: ids.map((i) => CHAPTERS[i].value) }),
    rename: (v: Chapter, name: string | null) => put("names", v, name),
    setIcon: (v: Chapter, icon: string | null) => put("icons", v, icon),
    reset: () => setOwn({}),
  };
}

export type Chapters = ReturnType<typeof useChapters>;

export function ChapterList(props: { chapters: Chapters; shown: Chapter; onPick: (c: Chapter) => void; dot: (c: Chapter) => boolean }) {
  const ch = props.chapters;
  const [rail, setRail] = useYouziUi<boolean>("ui.handbook.rail", false, isBool);
  const [menu, setMenu] = useState<MenuAt | null>(null);
  const [renaming, setRenaming] = useState<Chapter | null>(null);
  const [iconFor, setIconFor] = useState<Chapter | null>(null);
  const sort = useSortable(ch.reorder);
  const picking = ch.list.find((c) => c.value === iconFor);
  const navRef = useRef<HTMLElement>(null);
  const drag = (e: ReactMouseEvent) => {
    if (e.button !== 0 || !navRef.current) return;
    e.preventDefault();
    const left = navRef.current.getBoundingClientRect().left;
    let now = rail;
    const move = (m: MouseEvent) => {
      const fold = m.clientX - left < FOLD_AT;
      if (fold !== now) setRail((now = fold));
    };
    const cursor = document.body.style.cursor;
    document.body.style.cursor = "col-resize";
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", () => (window.removeEventListener("mousemove", move), (document.body.style.cursor = cursor)), { once: true });
  };
  const nudge = (e: KeyboardEvent) => {
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") setRail(e.key === "ArrowLeft");
  };
  const rows = (c: (typeof ch.list)[number]): MenuAt["rows"] => [
    ...(rail ? [] : [{ label: "改名", icon: <Pencil size={14} />, onSelect: () => setRenaming(c.value) }]),
    { label: "换图标…", icon: <Shapes size={14} />, onSelect: () => setIconFor(c.value) },
    ...(ch.changed ? ["-" as const, { label: "恢复默认", icon: <RotateCcw size={14} />, onSelect: ch.reset }] : []),
  ];
  return (
    <nav ref={navRef} aria-label="章" className={`side-list relative flex shrink-0 flex-col ${rail ? "w-12 pr-2" : "w-40 pr-4"}`}>
      <div ref={sort.listRef} className="-m-1 min-h-0 flex-1 space-y-1 overflow-y-auto p-1">
        {ch.list.map((c) => {
          const on = c.value === props.shown;
          const i = INDEX.get(c.value)!;
          return (
            <div key={c.value} {...sort.item(i)} {...sort.handle(i)} className={`side-row ${on ? "on" : ""}`} onContextMenu={(e) => (e.preventDefault(), setMenu({ x: e.clientX, y: e.clientY, rows: rows(c) }))}>
              {on && <Picked seed={1460 + i} />}
              {renaming === c.value ? (
                <span className="flex min-w-0 flex-1 items-center gap-2 px-2">
                  <StoredIcon icon={c.icon} size={16} color="var(--color-pen)" />
                  <InlineName initial={c.label} label="章名" max={8} clearable onDone={(n) => (setRenaming(null), n !== null && ch.rename(c.value, n))} />
                </span>
              ) : (
                <button
                  type="button"
                  aria-current={on}
                  aria-label={rail ? c.label : undefined}
                  onClick={() => props.onPick(c.value)}
                  className={`flex min-w-0 flex-1 items-center rounded-control py-1.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring ${rail ? "pm-tip-host relative justify-center" : "gap-2 px-2.5"}`}
                >
                  <StoredIcon icon={c.icon} size={16} color="var(--color-pen)" />
                  {rail ? (
                    <>
                      {props.dot(c.value) && <span className="absolute top-1 right-1 size-1.5 rounded-full bg-primary" />}
                      <Tip>{c.label}</Tip>
                    </>
                  ) : (
                    <>
                      <span className="min-w-0 flex-1 truncate">{c.label}</span>
                      {props.dot(c.value) && <span aria-label="内置的更新了" className="size-2 shrink-0 rounded-full bg-primary" />}
                    </>
                  )}
                </button>
              )}
            </div>
          );
        })}
      </div>
      <div role="separator" aria-orientation="vertical" aria-label="章栏" aria-valuenow={rail ? 0 : 1} aria-valuemin={0} aria-valuemax={1} tabIndex={0} onMouseDown={drag} onKeyDown={nudge} className={`group absolute inset-y-0 -right-2 ${rail ? "w-6" : "w-8"} cursor-col-resize rounded-control outline-none focus-visible:ring-2 focus-visible:ring-ring`}>
        <span aria-hidden className="pointer-events-none absolute inset-y-3 right-2 w-0.5 rounded-full bg-border opacity-0 transition-opacity group-hover:opacity-100 group-active:opacity-100" />
      </div>
      {menu && <Menu {...menu} onClose={() => setMenu(null)} />}
      {picking && <IconDialog title={picking.label} icon={picking.ownIcon} color="var(--color-pen)" onPick={(icon) => ch.setIcon(picking.value, icon)} onClose={() => setIconFor(null)} />}
    </nav>
  );
}
