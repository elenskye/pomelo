// 见字如面's tables in the writing box, what the text can't hold (bear.ts draws them, table.ts edits their text):
// - A line between two columns, or the frame's right edge, dragged sizes the column on its left (2.5em at least): the rows
//   follow at once (their style), letting go writes the width into the rule line (bear.ts withTableWidths; one ⌘Z step).
//   A double-click puts the column back to auto. The pointer turns into ↔ near such a line (±4px).
// - A table wider than the text scrolls sideways as one: two fingers or ⇧-wheel over it (while it can go that way; the
//   rest of that swipe stays with it, so the page's own sideways swipe, swipe.ts, doesn't fold a column at its end), or
//   the bar under it. How far is the box's --tsx-<table's number> (each row's --tx reads it); the caret is kept in view.
// - ↑ / ↓ into, through and out of a table: WebKit takes a row's cells for lines one under another (↓ went to the next
//   cell), so on a cell's first / last line, or on the line next to a table, the caret goes to the line above / below
//   here, at its x (the cell under it).
import { useEffect, useLayoutEffect, useRef, useState, type MouseEvent as ReactMouseEvent, type ReactNode, type RefObject } from "react";
import { blocks, tableWidths, withTableWidths } from "./bear";
import { offsetOf } from "@/shared/editor/editable";
import type { LiveTextHandle } from "@/shared/editor/LiveText";

const MIN = 2.5;

/** The caret's box (WebKit gives none at a text's start or end: the next letter's left edge, or the last one's right). */
function caretRect(): DOMRect | null {
  const s = window.getSelection();
  if (!s?.rangeCount || !s.focusNode) return null;
  const r = document.createRange();
  r.setStart(s.focusNode, s.focusOffset);
  const own = r.getClientRects()[0];
  if (own && own.height) return own;
  const line = (s.focusNode instanceof Element ? s.focusNode : s.focusNode.parentElement)?.closest(".ln");
  if (!line) return null;
  // the letters around it, skipping what isn't drawn
  const w = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
  let before: Text | null = null;
  let after: Text | null = null;
  for (let t = w.nextNode() as Text | null; t; t = w.nextNode() as Text | null) {
    if (!t.length || t.parentElement?.closest(".tp, [data-pv]")) continue;
    const at = r.comparePoint(t, 0);
    if (t === s.focusNode) {
      if (s.focusOffset < t.length) after = t;
      if (s.focusOffset > 0) before = t;
      if (after) break;
      continue;
    }
    if (at >= 0) {
      after = t;
      break;
    }
    before = t;
  }
  const box = (t: Text, i: number) => {
    const x = document.createRange();
    x.setStart(t, i);
    x.setEnd(t, i + 1);
    return x.getClientRects()[0] ?? null;
  };
  const a = after && box(after, after === s.focusNode ? s.focusOffset : 0);
  if (a) return new DOMRect(a.left, a.top, 0, a.height);
  const b = before && box(before, (before === s.focusNode ? s.focusOffset : before.length) - 1);
  return b ? new DOMRect(b.right, b.top, 0, b.height) : null;
}
const pad = (e: Element) => {
  const cs = getComputedStyle(e);
  return { top: parseFloat(cs.paddingTop) || 0, bottom: parseFloat(cs.paddingBottom) || 0, left: parseFloat(cs.paddingLeft) || 0, right: parseFloat(cs.paddingRight) || 0 };
};
const shown = (e: Element | null) => !!e && getComputedStyle(e).display !== "none";
const numberOf = (row: Element) => Number(/--tsx-(\d+)/.exec(row.getAttribute("style") ?? "")?.[1] ?? -1);
const rowsOf = (root: HTMLElement, k: number) => [...root.children].filter((r): r is HTMLElement => r.classList.contains("tr") && numberOf(r) === k);
const cellsOf = (row: Element) => [...row.children].filter((c): c is HTMLElement => c.classList.contains("td"));

type Bar = { k: number; left: number; top: number; width: number; at: number; size: number };
type Hit = { row: HTMLElement; k: number; c: number };

export function useTableTools(o: { box: RefObject<HTMLDivElement | null>; scroller: RefObject<HTMLDivElement | null>; live: RefObject<LiveTextHandle | null>; readOnly?: boolean; text: string; look: unknown }) {
  const offs = useRef(new Map<number, number>());
  const [bars, setBars] = useState<Bar[]>([]);
  const barsKey = useRef("");
  const drag = useRef<{ k: number; c: number; x: number; w: number; em: number; rows: HTMLElement[]; styles: string[]; moved: boolean } | null>(null);
  const thumb = useRef<{ k: number; x: number; from: number; per: number } | null>(null);
  const [onBar, setOnBar] = useState<number | null>(null);
  const ro = useRef(o.readOnly);
  ro.current = o.readOnly;

  /** Table k: its rows, how wide its columns are together and how much of that shows. */
  const geom = (k: number) => {
    const root = o.box.current;
    if (!root) return null;
    const rows = rowsOf(root, k);
    if (!rows.length) return null;
    const first = rows[0];
    const sum = cellsOf(first).reduce((n, c) => n + c.offsetWidth, 0);
    const vis = first.clientWidth;
    return { rows, sum, vis, max: Math.max(0, sum - vis) };
  };
  const setOff = (k: number, px: number) => {
    const root = o.box.current;
    if (!root) return;
    const v = Math.round(px);
    if (v) offs.current.set(k, v);
    else offs.current.delete(k);
    if (v) root.style.setProperty(`--tsx-${k}`, `${v}px`);
    else root.style.removeProperty(`--tsx-${k}`);
  };
  /** The offsets kept within each table's reach, the bars where the tables are now. */
  const layout = () => {
    const root = o.box.current;
    const sc = o.scroller.current;
    if (!root || !sc) return;
    const seen = new Set<number>();
    for (const r of root.children) if (r.classList.contains("tr")) seen.add(numberOf(r));
    const next: Bar[] = [];
    for (const k of [...offs.current.keys()]) if (!seen.has(k)) setOff(k, 0);
    const sr = sc.getBoundingClientRect();
    for (const k of seen) {
      const g = geom(k);
      if (!g) continue;
      const off = Math.min(offs.current.get(k) ?? 0, g.max);
      if (off !== (offs.current.get(k) ?? 0)) setOff(k, off);
      const last = g.rows[g.rows.length - 1];
      if (g.max <= 0 || !last.getClientRects().length) continue;
      const lr = last.getBoundingClientRect();
      const width = g.vis;
      const size = Math.max(24, (g.vis / g.sum) * width);
      next.push({ k, left: lr.left + last.clientLeft - sr.left + sc.scrollLeft, top: lr.bottom - sr.top + sc.scrollTop + 3, width, size, at: g.max ? (off / g.max) * (width - size) : 0 });
    }
    const key = JSON.stringify(next);
    if (key !== barsKey.current) {
      barsKey.current = key;
      setBars(next);
    }
  };
  const layoutRef = useRef(layout);
  layoutRef.current = layout;
  useLayoutEffect(() => layoutRef.current(), [o.text, o.look]);
  useEffect(() => {
    const root = o.box.current;
    if (!root) return;
    const obs = new ResizeObserver(() => layoutRef.current());
    obs.observe(root);
    return () => obs.disconnect();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  /** Scroll table k by dx: true when it moved. */
  const scrollBy = (k: number, dx: number) => {
    const g = geom(k);
    if (!g || g.max <= 0) return false;
    const off = offs.current.get(k) ?? 0;
    const next = Math.max(0, Math.min(g.max, off + dx));
    if (Math.round(next) === off) return false;
    setOff(k, next);
    layoutRef.current();
    return true;
  };

  // two fingers / ⇧-wheel over a wide table
  useEffect(() => {
    const root = o.box.current;
    if (!root) return;
    let latch: { k: number; t: number } | null = null;
    const onWheel = (e: WheelEvent) => {
      let dx = e.deltaX;
      let dy = e.deltaY;
      if (e.shiftKey && !dx) [dx, dy] = [dy, 0];
      const held = latch && e.timeStamp - latch.t < 250 ? latch.k : null;
      if (Math.abs(dx) <= Math.abs(dy) * 1.2) {
        if (held === null || Math.abs(dy) > 4) latch = null;
        return;
      }
      const row = e.target instanceof Element ? e.target.closest(".ln.tr") : null;
      const k = held ?? (row && root.contains(row) ? numberOf(row) : -1);
      if (k < 0) return;
      const moved = scrollBy(k, dx);
      if (!moved && held === null) return;
      e.preventDefault();
      e.stopPropagation();
      latch = { k, t: e.timeStamp };
    };
    root.addEventListener("wheel", onWheel, { passive: false });
    return () => root.removeEventListener("wheel", onWheel);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // the caret into view (typing, Tab, arrows, a search's jump)
  useEffect(() => {
    const onSel = () => {
      const root = o.box.current;
      const s = window.getSelection();
      if (!root || !s?.rangeCount || !s.focusNode || !root.contains(s.focusNode) || drag.current) return;
      const el = s.focusNode instanceof Element ? s.focusNode : s.focusNode.parentElement;
      const td = el?.closest<HTMLElement>(".td");
      const row = td?.closest<HTMLElement>(".ln.tr");
      if (!td || !row) return;
      const k = numberOf(row);
      const g = geom(k);
      if (!g || g.max <= 0) return;
      const rr = row.getBoundingClientRect();
      const left = rr.left + row.clientLeft;
      const right = left + row.clientWidth;
      const cr = caretRect();
      const tr = td.getBoundingClientRect();
      const [a, b] = cr && cr.height ? [cr.left - 12, cr.right + 12] : [tr.left, Math.min(tr.right, tr.left + row.clientWidth)];
      if (a < left) scrollBy(k, a - left);
      else if (b > right) scrollBy(k, b - right);
    };
    document.addEventListener("selectionchange", onSel);
    return () => document.removeEventListener("selectionchange", onSel);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  /** A column's line near (x, y): the column on its left. */
  const hit = (x: number, y: number): Hit | null => {
    const root = o.box.current;
    if (!root || ro.current) return null;
    let row: HTMLElement | null = null;
    for (const dx of [0, -5, 5]) {
      const r = document.elementFromPoint(x + dx, y)?.closest<HTMLElement>(".ln.tr");
      if (r && root.contains(r)) {
        row = r;
        break;
      }
    }
    if (!row) return null;
    const rr = row.getBoundingClientRect();
    if (x < rr.left || x > rr.right + 5) return null;
    const tds = cellsOf(row);
    let best: Hit | null = null;
    let near = 5;
    tds.forEach((td, c) => {
      const e = td.getBoundingClientRect().right;
      if (e > rr.right + 1 || e < rr.left + 4) return;
      const d = Math.abs(x - e);
      if (d <= 4 && d < near) {
        near = d;
        best = { row: row!, k: numberOf(row!), c };
      }
    });
    return best;
  };

  /** The rule line of table k as it is in the text now: its start and the line. */
  const ruleOf = (k: number) => {
    const t = o.live.current?.text() ?? "";
    const lines = t.split("\n");
    const b = blocks(lines).filter((x) => x.kind === "table")[k];
    if (!b) return null;
    let at = 0;
    for (let i = 0; i <= b.from; i++) at += lines[i].length + 1;
    return { at, sep: lines[b.from + 1] };
  };
  /** Column c of table k at `w` em (null: auto), written into the rule line (the selection kept). */
  const writeWidth = (k: number, c: number, w: number | null) => {
    const live = o.live.current;
    const r = ruleOf(k);
    if (!live || !r) return;
    const ws = tableWidths(r.sep);
    while (ws.length <= c) ws.push(null);
    if (ws[c] === w) return;
    ws[c] = w;
    const next = withTableWidths(r.sep, ws);
    const move = (p: number) => (p > r.at ? p + next.length - r.sep.length : p);
    const [s, e] = live.selection();
    live.edit(r.at, r.at + r.sep.length, next, [move(s), move(e)]);
  };

  const onMove = (e: MouseEvent) => {
    const d = drag.current;
    if (d) {
      e.preventDefault();
      const w = Math.max(MIN, d.w + (e.clientX - d.x) / d.em);
      if (Math.abs(e.clientX - d.x) > 1) d.moved = true;
      for (const r of d.rows) r.style.setProperty(`--w${d.c}`, `${Math.round(w * 100) / 100}em`);
      layoutRef.current();
      return;
    }
    const t = thumb.current;
    if (t) {
      e.preventDefault();
      const g = geom(t.k);
      if (!g) return;
      setOff(t.k, Math.max(0, Math.min(g.max, t.from + (e.clientX - t.x) * t.per)));
      layoutRef.current();
    }
  };
  const onUp = (e: MouseEvent) => {
    const d = drag.current;
    window.removeEventListener("mousemove", onMove, true);
    window.removeEventListener("mouseup", onUp, true);
    thumb.current = null;
    setOnBar(null);
    if (!d) return;
    drag.current = null;
    o.scroller.current?.classList.remove("ar-colhit");
    if (!d.moved) {
      d.rows.forEach((r, i) => r.setAttribute("style", d.styles[i]));
      return;
    }
    const w = Math.max(MIN, d.w + (e.clientX - d.x) / d.em);
    // the width as the rule line holds it (half an em a dash): the rows drawn again from it
    d.rows.forEach((r, i) => r.setAttribute("style", d.styles[i]));
    writeWidth(d.k, d.c, Math.max(5, Math.round(w * 2)) / 2);
  };
  const listen = () => {
    window.addEventListener("mousemove", onMove, true);
    window.addEventListener("mouseup", onUp, true);
  };
  useEffect(() => () => {
    window.removeEventListener("mousemove", onMove, true);
    window.removeEventListener("mouseup", onUp, true);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  /** ↑ / ↓ (true: done here; "end": ↓ on the last line of a table ending the text, a line after it wanted). */
  const arrow = (down: boolean): boolean | "end" => {
    const root = o.box.current;
    const s = window.getSelection();
    if (!root || !s?.rangeCount || !s.isCollapsed || !s.focusNode || !root.contains(s.focusNode)) return false;
    const el = s.focusNode instanceof Element ? s.focusNode : s.focusNode.parentElement;
    let line: Element | null = el;
    while (line && line.parentElement !== root) line = line.parentElement;
    if (!line) return false;
    let next = down ? line.nextElementSibling : line.previousElementSibling;
    while (next && !shown(next)) next = down ? next.nextElementSibling : next.previousElementSibling;
    const inRow = line.classList.contains("tr");
    if (!inRow && !next?.classList.contains("tr")) return false;
    const cr = caretRect();
    const holder = (inRow ? el?.closest(".td") : line) ?? line;
    const hr = holder.getBoundingClientRect();
    const hp = pad(holder);
    const lh = cr?.height || parseFloat(getComputedStyle(holder).lineHeight) || 24;
    // lines left inside the cell (or the line): the browser's own
    if (cr && (down ? hr.bottom - hp.bottom - cr.bottom > lh / 2 : cr.top - (hr.top + hp.top) > lh / 2)) return false;
    if (!next) return inRow && down ? "end" : inRow;
    const x = cr?.left ?? hr.left + hp.left;
    let target: Element = next;
    if (next.classList.contains("tr")) {
      const tds = cellsOf(next);
      target = tds.find((td) => {
        const b = td.getBoundingClientRect();
        return x >= b.left && x < b.right;
      }) ?? tds.reduce((a, b) => (Math.abs(b.getBoundingClientRect().left - x) < Math.abs(a.getBoundingClientRect().left - x) ? b : a));
      if (target.classList.contains("tdx")) target = tds.filter((t) => !t.classList.contains("tdx")).pop() ?? target;
    }
    target.scrollIntoView({ block: "nearest" });
    const tr = target.getBoundingClientRect();
    const tp = pad(target);
    const y = down ? tr.top + tp.top + lh / 2 : tr.bottom - tp.bottom - lh / 2;
    const px = Math.max(tr.left + tp.left + 1, Math.min(tr.right - tp.right - 1, x));
    const hit = document.caretRangeFromPoint?.(px, y);
    let pos: number;
    if (hit && target.contains(hit.startContainer) && !hit.startContainer.parentElement?.closest(".tp")) pos = offsetOf(root, hit.startContainer, hit.startOffset);
    else {
      // not found there: the start of its words going down, their end going up
      const w = document.createTreeWalker(target, NodeFilter.SHOW_TEXT);
      let first: Text | null = null;
      let last: Text | null = null;
      for (let t = w.nextNode() as Text | null; t; t = w.nextNode() as Text | null) {
        if (t.parentElement?.closest(".tp, [data-pv]")) continue;
        first ??= t;
        last = t;
      }
      const end = down ? first : last;
      pos = end ? offsetOf(root, end, down ? 0 : end.length) : offsetOf(root, target, 0);
    }
    o.live.current?.select(pos);
    return true;
  };

  return {
    arrow,
    /** A press on a column's line starts a drag (true: taken, nothing else happens). */
    onMouseDown: (e: ReactMouseEvent): boolean => {
      if (e.button !== 0 || e.detail > 1) return !!(e.button === 0 && e.detail > 1 && hit(e.clientX, e.clientY) && (e.preventDefault(), true));
      const h = hit(e.clientX, e.clientY);
      if (!h) return false;
      e.preventDefault();
      e.stopPropagation();
      const rows = rowsOf(o.box.current!, h.k);
      const td = cellsOf(h.row)[h.c];
      const em = parseFloat(getComputedStyle(h.row).fontSize) || 17;
      drag.current = { k: h.k, c: h.c, x: e.clientX, w: td.offsetWidth / em, em, rows, styles: rows.map((r) => r.getAttribute("style") ?? ""), moved: false };
      listen();
      return true;
    },
    onMouseMove: (e: ReactMouseEvent) => {
      if (drag.current || thumb.current) return;
      o.scroller.current?.classList.toggle("ar-colhit", !!hit(e.clientX, e.clientY));
    },
    /** A double-click on a column's line: the column back to auto. */
    onDoubleClick: (e: ReactMouseEvent): boolean => {
      const h = hit(e.clientX, e.clientY);
      if (!h) return false;
      e.preventDefault();
      writeWidth(h.k, h.c, null);
      return true;
    },
    bars: bars.map(
      (b): ReactNode => (
        <div
          key={b.k}
          className={`ar-tbar ${onBar === b.k ? "on" : ""}`}
          style={{ left: b.left, top: b.top, width: b.width }}
          aria-hidden
          onMouseDown={(e) => {
            e.preventDefault();
            e.stopPropagation();
            const g = geom(b.k);
            if (!g || b.width <= b.size) return;
            const rect = e.currentTarget.getBoundingClientRect();
            const x = e.clientX - rect.left;
            // on the bar beside its thumb: the thumb comes there first
            if (x < b.at || x > b.at + b.size) {
              setOff(b.k, Math.max(0, Math.min(g.max, ((x - b.size / 2) / (b.width - b.size)) * g.max)));
              layoutRef.current();
            }
            thumb.current = { k: b.k, x: e.clientX, from: offs.current.get(b.k) ?? 0, per: g.max / (b.width - b.size) };
            setOnBar(b.k);
            listen();
          }}
        >
          <div className="ar-tbar-thumb" style={{ left: b.at, width: b.size }} />
        </div>
      ),
    ),
  };
}
