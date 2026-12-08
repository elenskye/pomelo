// Ordered lists' numbers in the source text, one implementation for every LiveText flavor (念念不忘 / 速记小窗 lite.ts,
// 呦呦漫游 / prompts markdown.ts, 见字如面 bear.ts): LiveText.commit runs `renumberEdit` on every edit (↩, Tab / ⇧Tab,
// typing, deleting, joining, paste, the right-click list), so the renumbering is part of that edit's ⌘Z step; undo,
// redo and a value set from outside are not renumbered (old wrong numbers stay until that list is edited).
// - A list: a run of lines with no plain text between them: items (what the flavor's `line` calls a list), blank lines
//   and indented lines (an item's continuation, an indented code fence). A line of other text (not indented), or an
//   unindented code fence, ends it; the next list starts at the number it is written with.
// - Items of one indent under one parent are a level: the list's top level starts at its first item's number as
//   written, a nested level at 1 (so Tab starts a nested level at 1, ⇧Tab rejoins the outer count); each next item is
//   one more. A bullet item at that indent breaks the count (an ordered item after it starts again, same rule).
// - Only the lists holding the changed lines are renumbered; only an ordered item's digits change (marker `.` / `)`,
//   spacing and a task box stay). `map` moves offsets (the selection) past changed digits.
// `asItems` is the right-click 「列表 / 编号列表 / 待办」 on lines: each keeps its indent, `1. ` numbers by level from 1.
// Tested in dev/edlab.ts (check `list`).
import type { LineKind } from "./LiveText";

type Kind = (line: string) => LineKind | null;
/** One line of a list: an item (`num`: its number when ordered, `at`/`len`: its digits in the line), a gap (blank,
 *  indented, inside an indented fence) or text (ends the list). */
type Row = { item: true; indent: number; num: number | null; at: number; len: number } | { item: false; text: boolean };

const NUM = /^([ \t]*)(\d{1,9})[.)]/;
const FENCE = /^([ \t]*)(`{3,}|~{3,})/;
/** Could be a list item in any flavor (a cheap check before the real one). */
const ITEM_LIKE = /^[ \t]*(?:[-*+]|\d{1,9}[.)])[ \t]/;

/** Each level's wanted numbers, by the rules above; `rows` is one list or several (text between restarts the count). */
function count(rows: Row[]): (number | null)[] {
  let stack: { indent: number; next: number | null }[] = [];
  return rows.map((r) => {
    if (!r.item) {
      if (r.text) stack = [];
      return null;
    }
    while (stack.length && stack[stack.length - 1].indent > r.indent) stack.pop();
    const top = stack[stack.length - 1];
    const same = top?.indent === r.indent;
    if (same && r.num !== null && top.next !== null) return top.next++;
    if (same) stack.pop();
    const want = r.num === null ? null : stack.length ? 1 : r.num;
    stack.push({ indent: r.indent, next: want === null ? null : want + 1 });
    return want;
  });
}

/** Where `a` and `b` differ: [start, end) in `b` (an insertion or deletion only: empty, at the place). */
function changed(a: string, b: string): [number, number] {
  const n = Math.min(a.length, b.length);
  let p = 0;
  while (p < n && a.charCodeAt(p) === b.charCodeAt(p)) p++;
  let q = 0;
  while (q < n - p && a.charCodeAt(a.length - 1 - q) === b.charCodeAt(b.length - 1 - q)) q++;
  return [p, b.length - q];
}

export type Renumbered = { text: string; map: (pos: number) => number };

/** `after` (the text an edit made from `before`) with the lists the edit touched renumbered; null when nothing changes. */
export function renumberEdit(before: string, after: string, kind: Kind): Renumbered | null {
  if (before === after) return null;
  const [from, to] = changed(before, after);
  const lines = after.split("\n");
  const starts: number[] = [0];
  for (let i = 0; i < lines.length - 1; i++) starts.push(starts[i] + lines[i].length + 1);
  const lineAt = (pos: number) => {
    let lo = 0;
    let hi = starts.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (starts[mid] <= pos) lo = mid;
      else hi = mid - 1;
    }
    return lo;
  };
  const a = lineAt(from);
  const b = lineAt(Math.max(from, to));
  // nothing list-like at or next to the change: no list was touched
  let near = false;
  for (let i = Math.max(0, a - 1); i <= Math.min(lines.length - 1, b + 1) && !near; i++) near = ITEM_LIKE.test(lines[i]);
  if (!near) return null;
  // code fences (from the top: whether a line is inside one); 1: an unindented fence (text), 2: an indented one (a gap)
  const fenced = new Uint8Array(lines.length);
  let open: { mark: string; indented: boolean } | null = null;
  for (let i = 0; i < lines.length; i++) {
    const m = FENCE.exec(lines[i]);
    if (open) {
      fenced[i] = open.indented ? 2 : 1;
      if (m && m[2][0] === open.mark[0] && m[2].length >= open.mark.length) open = null;
    } else if (m) {
      open = { mark: m[2], indented: m[1].length > 0 };
      fenced[i] = open.indented ? 2 : 1;
    }
  }
  const row = (i: number): Row => {
    const l = lines[i];
    if (fenced[i]) return { item: false, text: fenced[i] === 1 };
    if (!l.trim()) return { item: false, text: false };
    const li = kind(l);
    if (li?.kind === "list") {
      const m = NUM.exec(l);
      return { item: true, indent: li.indent, num: m ? Number(m[2]) : null, at: m ? m[1].length : 0, len: m ? m[2].length : 0 };
    }
    return { item: false, text: !/^[ \t]/.test(l) };
  };
  const isText = (i: number) => {
    const r = row(i);
    return !r.item && r.text;
  };
  // the touched lines and the lists around them (not past a line of text; a changed line of text touches no list above / below)
  let s = a;
  if (!isText(a)) while (s > 0 && !isText(s - 1)) s--;
  let e = b;
  if (!isText(b)) while (e < lines.length - 1 && !isText(e + 1)) e++;
  const rows: Row[] = [];
  for (let i = s; i <= e; i++) rows.push(row(i));
  const want = count(rows);
  // the digits to rewrite: [offset in the text, old length, new digits]
  const edits: [number, number, string][] = [];
  rows.forEach((r, k) => {
    const w = want[k];
    if (r.item && r.num !== null && w !== null && w !== r.num) edits.push([starts[s + k] + r.at, r.len, String(w)]);
  });
  if (!edits.length) return null;
  let text = "";
  let last = 0;
  for (const [at, len, d] of edits) {
    text += after.slice(last, at) + d;
    last = at + len;
  }
  text += after.slice(last);
  const map = (pos: number) => {
    let shift = 0;
    for (const [at, len, d] of edits) {
      if (pos <= at) break;
      if (pos < at + len) return at + shift + Math.min(pos - at, d.length);
      shift += d.length - len;
    }
    return pos + shift;
  };
  return { text, map };
}

/** Lines made items of `marker` (`- `, `1. `, `- [ ] `): each keeps its indent, its old marker taken off by `strip`;
 *  numbered ones count by level, each level from 1. Blank lines (when there are several lines) stay blank. */
export function asItems(lines: string[], marker: string, strip: (body: string) => string): string[] {
  const numbered = /^\d+[.)] $/.test(marker);
  const keep = (l: string) => !l.trim() && lines.length > 1;
  const indents = lines.map((l) => /^[ \t]*/.exec(l)![0]);
  const rows: Row[] = lines.map((l, i) => (keep(l) ? { item: false, text: false } : { item: true, indent: indents[i].length, num: numbered ? 1 : null, at: 0, len: 0 }));
  const want = count(rows);
  const tail = marker.slice(marker.search(/[.)]/));
  return lines.map((l, i) => (keep(l) ? l : indents[i] + (numbered ? `${want[i]}${tail}` : marker) + strip(l.slice(indents[i].length))));
}

/** The marker ↩ starts the next item with: one more for a number, the same bullet. */
export const nextMarker = (marker: string) => (/^\d/.test(marker) ? `${Number(marker.slice(0, -1)) + 1}${marker.slice(-1)}` : marker);
