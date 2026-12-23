// Editor.tsx's parts: text helpers, the format bar's button and pop-up menu, and 柚子's card (润色 / 续写).
import { useEffect, useRef, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import type { FileInfo } from "@/shared/attachments/api";
import { pad } from "@/shared/dates";
import { useSideStrip } from "@/shared/editor/MdMenu";
import { ChevronRight, Flame, Lightbulb, PenLine, Sparkles, Star, TriangleAlert } from "@/shared/icons";
import { Tip } from "@/shared/handParts";
import { Button } from "@/shared/ui";
import { DiffView } from "@/modules/youzi/Assist";
import { useDragFit, type Anchor } from "@/shared/fit";
import { ADDRESS, TITLE, decodeName } from "./bear";

// ---------- text helpers ----------

export const lineStarts = (text: string) => {
  const out = [0];
  for (let i = 0; i < text.length; i++) if (text[i] === "\n") out.push(i + 1);
  return out;
};
export const lineAt = (text: string, pos: number) => text.slice(0, pos).split("\n").length - 1;

/** Names written into the text (pictures and file links), decoded. */
export function namesIn(text: string): Set<string> {
  const out = new Set<string>();
  for (const m of text.matchAll(new RegExp(String.raw`\]\((${ADDRESS}+)${TITLE}\)`, "g"))) out.add(decodeName(m[1]));
  return out;
}

/** The one of `names` that is this one, whatever its case: export writes an article's files side by side. */
export function sameName(names: Iterable<string>, name: string): string | undefined {
  for (const n of names) if (n.toLowerCase() === name.toLowerCase()) return n;
}

/** A pasted file under a name the article doesn't use yet (a screenshot: 截图 2026-11-13 10.32.05.png). */
export function named(f: File, i: number, taken: Map<string, FileInfo>): File {
  const d = new Date();
  const ext = (/\.[a-z0-9]+$/i.exec(f.name)?.[0] ?? (f.type === "image/jpeg" ? ".jpg" : ".png")).toLowerCase();
  const pasted = !f.name || /^image\.(png|jpe?g|gif|tiff?)$/i.test(f.name);
  const base = pasted ? `截图 ${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}.${pad(d.getMinutes())}.${pad(d.getSeconds())}${i ? ` ${i + 1}` : ""}` : f.name.replace(/\.[^.]+$/, "");
  let name = `${base}${pasted ? ext : (/\.[^.]+$/.exec(f.name)?.[0] ?? "")}`;
  for (let n = 2; sameName(taken.keys(), name) !== undefined; n++) name = `${base} ${n}${pasted ? ext : (/\.[^.]+$/.exec(f.name)?.[0] ?? "")}`;
  return name === f.name ? f : new File([f], name, { type: f.type });
}

// ---------- the bar ----------

export function BarButton(props: { label: string; onClick: (e: ReactMouseEvent<HTMLElement>) => void; children: ReactNode; on?: boolean; keys?: string }) {
  return (
    <button
      type="button"
      aria-label={props.label}
      aria-pressed={props.on}
      onMouseDown={(e) => e.preventDefault()}
      onClick={props.onClick}
      className={`ar-fb pm-tip-host ${props.on ? "on" : ""}`}
    >
      {props.children}
      <Tip>{props.keys ? `${props.label} ${props.keys}` : props.label}</Tip>
    </button>
  );
}

const CALLOUT_ICONS: Record<string, typeof Flame> = { "pen-line": PenLine, lightbulb: Lightbulb, star: Star, "triangle-alert": TriangleAlert, flame: Flame };
/** A callout's icon (bear.ts CALLOUTS) for a menu row. */
export function CalloutIcon(props: { name: string }) {
  const Icon = CALLOUT_ICONS[props.name];
  return Icon ? <Icon size={16} /> : null;
}

type MenuRow = { label: string; keys?: string; run: () => void; swatch?: string | null; icon?: ReactNode };
/** A row, a line, or rows folded into one (提示框) that opens a second strip beside it, as the right-click list does. */
export type MenuItem = MenuRow | { group: string; items: MenuRow[] } | "-";
export function PopMenu(props: { at: { left: number; top: number; up: boolean }; items: MenuItem[]; onClose: () => void; label: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const strip = useRef<HTMLDivElement>(null);
  const side = useSideStrip(strip, props.at);
  useEffect(() => {
    const away = (e: PointerEvent) => !ref.current?.contains(e.target as Node) && props.onClose();
    const key = (e: KeyboardEvent) => e.key === "Escape" && (e.stopPropagation(), side.sub ? side.open(null) : props.onClose());
    window.addEventListener("pointerdown", away, true);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("pointerdown", away, true);
      window.removeEventListener("keydown", key, true);
    };
  });
  // the mark (swatch, icon) sits by its words; the keys go to the far end
  const row = (it: MenuRow, i: number) => (
    <button
      key={i}
      type="button"
      role="menuitem"
      className="pm-menu-item md-menu-item"
      onMouseEnter={(e) => e.currentTarget.closest(".md-sub") || side.rest(null)}
      onClick={() => {
        props.onClose();
        it.run();
      }}
    >
      <span className="flex min-w-0 items-center gap-2">
        {it.swatch !== undefined && <span className={`ar-swatch hl-${it.swatch ?? "def"}`} aria-hidden />}
        {it.icon}
        <span className="truncate">{it.label}</span>
      </span>
      {it.keys && <span className="md-menu-keys">{it.keys}</span>}
    </button>
  );
  const group = side.sub ? props.items.find((it): it is { group: string; items: MenuRow[] } => typeof it === "object" && "group" in it && it.group === side.sub!.name) : undefined;
  return createPortal(
    <div ref={ref} onMouseDown={(e) => e.preventDefault()}>
      <div ref={strip} role="menu" aria-label={props.label} className="pm-menu ar-pop animate-pop-in" style={{ left: props.at.left, ...(props.at.up ? { bottom: window.innerHeight - props.at.top } : { top: props.at.top }) }}>
        {props.items.map((it, i) =>
          it === "-" ? (
            <div key={i} className="md-menu-rule" aria-hidden />
          ) : "group" in it ? (
            <button
              key={i}
              type="button"
              role="menuitem"
              aria-haspopup="true"
              aria-expanded={side.sub?.name === it.group}
              className={`pm-menu-item md-menu-item ${side.sub?.name === it.group ? "on" : ""}`}
              onMouseEnter={(e) => side.rest({ name: it.group, row: e.currentTarget })}
              onClick={(e) => side.open({ name: it.group, row: e.currentTarget })}
            >
              <span>{it.group}</span>
              <ChevronRight size={14} className="md-menu-keys" />
            </button>
          ) : (
            row(it, i)
          ),
        )}
      </div>
      {group && (
        <div ref={side.side} role="menu" aria-label={group.group} className="pm-menu ar-pop md-sub" style={{ left: side.at?.left ?? 0, top: side.at?.top ?? 0, visibility: side.at ? "visible" : "hidden" }} onMouseEnter={side.hold}>
          {group.items.map(row)}
        </div>
      )}
    </div>,
    document.body,
  );
}

// ---------- 柚子's card ----------

export type AssistState = { mode: "polish" | "continue"; from: [number, number]; text: string; after: string; result?: string; error?: string };

export function AssistCard(props: { state: AssistState; at: Anchor; onRun: () => void; onUse: (text: string) => void; onClose: () => void }) {
  const s = props.state;
  const working = s.result === undefined && !s.error;
  const box = useRef<HTMLDivElement>(null);
  const { style: place, grab } = useDragFit(box, props.at);
  const name = s.mode === "polish" ? "柚子润色" : "柚子续写";
  return createPortal(
    // a hand-drawn card like the panels (.pm-float), kept in the window as the reply grows; the reply scrolls inside;
    // dragged by its title or empty parts to see the text under it
    <div ref={box} role="dialog" aria-label={name} className="ar-assist pm-float animate-pop-in" style={place} data-hand="card" data-seed={1547} data-amp="0.8" data-drag="" onMouseDown={grab}>
      <p className="flex shrink-0 items-center gap-1.5 font-bold">
        <Sparkles size={15} className="text-[var(--module-youzi)]" />
        {name}
      </p>
      {(working || s.error || s.result !== undefined) && (
        <div className="-m-1 min-h-0 flex-1 overflow-y-auto p-1">
          {working && <p className="animate-pulse text-sm text-muted-foreground">{s.mode === "polish" ? "正在润色…" : "正在续写…"}</p>}
          {s.error && <p className="text-sm text-destructive">{s.error}</p>}
          {s.result !== undefined && (s.mode === "polish" ? <DiffView from={s.text} to={s.result} /> : <p className="selectable leading-relaxed whitespace-pre-wrap">{s.result}</p>)}
        </div>
      )}
      <div className="flex shrink-0 items-center justify-end gap-2">
        {!working && <Button variant="ghost" onClick={props.onRun}>再来一次</Button>}
        <Button variant="ghost" onClick={props.onClose}>取消</Button>
        {s.result !== undefined && <Button variant="primary" onClick={() => props.onUse(s.result!)}>用这段</Button>}
      </div>
    </div>,
    document.body,
  );
}
