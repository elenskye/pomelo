// 见字如面's tables as one writes in them (bear.ts draws them): keys, typing, deleting, pasting and the right-click list,
// as plain functions on the text (Editor.tsx wires them into LiveText; dev/edlab.ts checks every rule). The caret's
// places in a row are its cells' words (bear.ts cellSpans); a row's pipes and the rule line are never typed into or
// deleted one by one.
// - Tab / ⇧Tab: the next / previous cell (its words selected); Tab after the last adds a row. ↩: the cell below; on the
//   last row a new row; on an empty last row the row goes and the caret is out under the table (as an empty list item
//   ends a list). ⇧↩ does nothing.
// - ⌫ at a cell's start, ⌦ at its end: nothing; a cell of spaces only keeps them (the caret's place), and a cell whose
//   last words are deleted is left as spaces. A typed `|` is `\|`;
//   pasted into a cell, line breaks are spaces and pipes escaped.
// - A selection over several cells of one table: deleting / typing clears what's picked in each, the table stays. One end
//   in a table, the other out of it: the table's end widens to whole rows, to the whole table when that takes in its head.
// - A selection's ends are where the caret can be, inside a row's pipes: one that leaves its table from a row's first or
//   last place takes the row's unseen pipes in (tableReach), for copying and for every edit (the whole text picked, ⌘A,
//   is LiveText's to find).
// Every change is one ⌘Z step (LiveText).
import { blocks, cellBreaks, cellSpans, cells, tableCols, tableRule } from "./bear";

export type Sel = [number, number];
/** A new text and selection, a new selection only, or "skip": swallow the key / input, nothing changes. */
export type Change = { text?: string; sel: Sel } | "skip";

type Doc = { text: string; lines: string[]; starts: number[] };
type Tbl = { from: number; to: number };

function docOf(text: string): Doc {
  const lines = text.split("\n");
  const starts: number[] = [];
  for (let i = 0, p = 0; i < lines.length; p += lines[i].length + 1, i++) starts.push(p);
  return { text, lines, starts };
}
function lineOf(d: Doc, pos: number): number {
  let lo = 0;
  let hi = d.starts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (d.starts[mid] <= pos) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}
const endOf = (d: Doc, i: number) => d.starts[i] + d.lines[i].length;
/** The table holding line `i`. */
function tableAt(d: Doc, i: number): Tbl | null {
  if (!/^\s*\|/.test(d.lines[i] ?? "")) return null;
  const b = blocks(d.lines).find((x) => x.kind === "table" && i >= x.from && i <= x.to);
  return b ? { from: b.from, to: b.to } : null;
}
/** The line holding `pos` could be a table's (starts with a pipe): the quick way out for every keystroke elsewhere. */
function rowish(text: string, pos: number): boolean {
  const ls = text.lastIndexOf("\n", pos - 1) + 1;
  return /^[ \t]*\|/.test(text.slice(ls, ls + 64));
}
const columns = (d: Doc, t: Tbl) => Math.max(1, ...d.lines.slice(t.from, t.to + 1).map((l) => cells(l).length));
const blankRow = (n: number) => `|${"  |".repeat(n)}`;
const isEmptyRow = (l: string) => cellSpans(l).every((c) => !l.slice(c.s, c.e).trim());
/** A cell of spaces only (or of nothing). */
const blank = (l: string, c: { s: number; e: number }) => !l.slice(c.s, c.e).trim();
/** The cell of `p` (an offset in the line): the one whose pipes it is between (before the first: the first). */
function cellIndex(line: string, p: number): number {
  const sp = cellSpans(line);
  if (!sp.length) return -1;
  const k = sp.findIndex((c) => p >= c.s && p <= c.e);
  return k >= 0 ? k : p < sp[0].s ? 0 : sp.length - 1;
}
/** Where the caret goes in cell `c` of line `i`: its words selected; a cell of spaces, inside them. */
function cellCaret(d: Doc, i: number, c: number): Sel {
  const sp = cellSpans(d.lines[i]);
  const x = sp[Math.min(c, sp.length - 1)];
  if (!x) return [endOf(d, i), endOf(d, i)];
  if (blank(d.lines[i], x)) {
    const at = d.starts[i] + x.s + Math.min(1, x.e - x.s);
    return [at, at];
  }
  return [d.starts[i] + x.from, d.starts[i] + x.to];
}
/** Text going into a cell: on one line, its pipes escaped. */
export const cellData = (s: string) => s.replace(/\r\n?|\n/g, " ").replace(/(?<!\\)\|/g, "\\|");

const splice = (text: string, a: number, b: number, ins: string) => text.slice(0, a) + ins + text.slice(b);
const danglingSlash = /(?<!\\)(?:\\\\)*\\$/;

// ---------- keys ----------

export type KeyLike = { key: string; shiftKey?: boolean; metaKey?: boolean; altKey?: boolean; ctrlKey?: boolean };

/** Tab, ⇧Tab, ↩, ⇧↩ with the caret in a table (null: not in one, the key is someone else's). */
export function tableKey(text: string, sel: Sel, k: KeyLike): Change | null {
  if (k.metaKey || k.altKey || k.ctrlKey || (k.key !== "Tab" && k.key !== "Enter") || !rowish(text, sel[0])) return null;
  const d = docOf(text);
  const i = lineOf(d, sel[0]);
  const t = tableAt(d, i);
  if (!t) return null;
  if (i === t.from + 1) return "skip";
  const c = Math.max(0, cellIndex(d.lines[i], sel[0] - d.starts[i]));
  const n = columns(d, t);
  /** A blank row after the table's last line, the caret in its first cell. */
  const addRow = (): Change => {
    const end = endOf(d, t.to);
    const next = splice(text, end, end, `\n${blankRow(n)}`);
    return { text: next, sel: [end + 3, end + 3] };
  };
  if (k.key === "Tab") {
    const all: [number, number][] = [];
    for (let r = t.from; r <= t.to; r++) if (r !== t.from + 1) cellSpans(d.lines[r]).forEach((_, j) => all.push([r, j]));
    const at = all.findIndex(([r, j]) => r === i && j === c);
    const go = all[at + (k.shiftKey ? -1 : 1)];
    if (go) return { sel: cellCaret(d, go[0], go[1]) };
    return k.shiftKey ? "skip" : addRow();
  }
  if (k.shiftKey) return "skip";
  if (i > t.from + 1 && i === t.to && isEmptyRow(d.lines[i])) {
    // an empty last row: it goes, the caret out under the table on a line of its own
    return { text: splice(text, d.starts[i], endOf(d, i), ""), sel: [d.starts[i], d.starts[i]] };
  }
  const below = i === t.from ? t.from + 2 : i + 1;
  if (below > t.to) return addRow();
  return { sel: cellCaret(d, below, c) };
}

// ---------- typing, deleting, pasting ----------

/** A selection as its ends mean it. The caret's first place in a row is after its opening pipe, its last before the
 * closing one (the pipes are not shown), so a selection into a table up to a row's last place, or out of one from a
 * row's first, leaves them out: copied, the row is no row. Such an end takes the pipe in (the rule line too, under a
 * head with no rows) when the other end is out of that table. */
export function tableReach(text: string, sel: Sel): Sel {
  const [a0, b0] = sel;
  if (a0 >= b0 || (!rowish(text, a0) && !rowish(text, b0))) return sel;
  const d = docOf(text);
  const la = lineOf(d, a0);
  const lb = lineOf(d, b0);
  const ta = tableAt(d, la);
  const tb = tableAt(d, lb);
  // An endpoint inside a source tag picks the whole break, even for a selection within one cell.
  const edge = (i: number, p: number, end: boolean) => {
    const ls = d.starts[i];
    for (const c of cellSpans(d.lines[i])) {
      if (p < ls + c.from || p > ls + c.to) continue;
      for (const [a, b] of cellBreaks(d.lines[i].slice(c.from, c.to))) {
        const start = ls + c.from + a, stop = ls + c.from + b;
        if (start < p && p < stop) return end ? stop : start;
      }
    }
    return p;
  };
  let a = ta ? edge(la, a0, false) : a0;
  let b = tb ? edge(lb, b0, true) : b0;
  if (la === lb || ta && tb && ta.from === tb.from) return [a, b];
  if (ta) {
    const sp = cellSpans(d.lines[la]);
    if (!sp.length || a0 - d.starts[la] <= sp[0].from) a = d.starts[la];
  }
  if (tb) {
    const sp = cellSpans(d.lines[lb]);
    if (!sp.length || b0 - d.starts[lb] >= sp[sp.length - 1].to) b = lb === tb.from && tb.to === tb.from + 1 ? endOf(d, tb.to) : endOf(d, lb);
  }
  return a === a0 && b === b0 ? sel : [a, b];
}

export type Input = { kind: "insert"; data: string } | { kind: "delete"; range?: Sel };

/** Typing / pasting (`insert`) or deleting (`range`: what the browser would delete when nothing is selected) where a
 * table is involved (null: none is, the browser's or LiveText's own way). */
export function tableInput(text: string, sel: Sel, input: Input): Change | null {
  const [a0, b0] = tableReach(text, sel);
  const collapsed = a0 === b0;
  const r = input.kind === "delete" && collapsed ? (input.range ?? sel) : sel;
  const a = Math.min(r[0], a0);
  const b = Math.max(r[1], b0);
  if (!rowish(text, a) && !rowish(text, b)) return null;
  const d = docOf(text);
  const la = lineOf(d, a);
  const lb = lineOf(d, b);
  const ta = tableAt(d, la);
  const tb = tableAt(d, lb);
  if (!ta && !tb) return null;
  const data = input.kind === "insert" ? input.data : "";
  if (collapsed) {
    const lc = lineOf(d, a0);
    const tc = tableAt(d, lc);
    if (!tc) {
      // the caret out of a table, ⌫ / ⌦ reaching into it (the line before or after): an empty line goes as usual;
      // otherwise ⌫ puts the caret at the end of the row above, ⌦ does nothing (a paragraph never joins a row)
      if (input.kind !== "delete" || !d.lines[lc].trim()) return null;
      if (r[1] > a0) return "skip";
      const row = d.lines[la];
      const sp = cellSpans(row);
      const at = d.starts[la] + (sp.length ? sp[sp.length - 1].to : row.length);
      return { sel: [at, at] };
    }
    if (lc === tc.from + 1) return "skip";
    const row = d.lines[lc];
    const ls = d.starts[lc];
    const sp = cellSpans(row)[cellIndex(row, a0 - ls)];
    if (!sp) return input.kind === "insert" ? { text: splice(text, a0, a0, cellData(data)), sel: [a0 + cellData(data).length, a0 + cellData(data).length] } : "skip";
    const spaces = blank(row, sp);
    const [f, t] = [ls + sp.from, ls + sp.to];
    const breaks = cellBreaks(row.slice(sp.from, sp.to)).map(([a, b]) => [f + a, f + b]);
    if (input.kind === "delete") {
      if (spaces) return "skip";
      let x = Math.max(r[0], f);
      let y = Math.min(r[1], t);
      let atomic = false;
      for (const [a, b] of breaks) {
        if (x < b && y > a) {
          x = Math.min(x, a);
          y = Math.max(y, b);
          atomic = true;
        }
      }
      if (x >= y) return "skip";
      // all its words: done here, the cell left as spaces (the browser's own way leaves a <br> for them, see editable.ts)
      if (x === f && y === t) {
        const [s, e] = [ls + sp.s, ls + sp.e];
        return { text: splice(text, s, e, " ".repeat(Math.max(2, e - s - (t - f)))), sel: [s + 1, s + 1] };
      }
      if (y === ls + sp.e && row[sp.e] === "|" && danglingSlash.test(text.slice(f, x))) {
        return { text: splice(text, x, y, " "), sel: [x, x] };
      }
      if (!atomic && x === r[0] && y === r[1]) return null;
      return { text: splice(text, x, y, ""), sel: [x, x] };
    }
    const ins = cellData(data);
    let at = Math.max(f, Math.min(t, a0));
    for (const [a, b] of breaks) if (a < at && at < b) at = b;
    if (spaces && t - f >= 2 && (at === f || at === t)) at = f + 1;
    // At a fixed break the browser has no editable text node to type into; write beside the unit.
    if (at === a0 && ins === data && !breaks.some(([a, b]) => a <= at && at <= b)) return null;
    return { text: splice(text, at, at, ins), sel: [at + ins.length, at + ins.length] };
  }
  // a selection
  if (ta && tb && ta.from === tb.from) {
    if (a0 <= d.starts[ta.from] && b0 >= endOf(d, ta.to)) return null; // the whole table: as any text
    return clearCells(d, ta, a0, b0, cellData(data));
  }
  // one end in a table, the other out of it: whole rows; the whole table when its head is in
  let s = a0;
  let e = b0;
  if (ta) s = la <= ta.from + 1 ? d.starts[ta.from] : d.starts[la];
  if (tb) e = endOf(d, tb.to);
  return { text: splice(text, s, e, data), sel: [s + data.length, s + data.length] };
}

/** What's picked in each cell of one table cleared (`ins` typed into the first cell picked), its pipes and rule line
 * as they were; a cell left empty keeps two spaces. */
function clearCells(d: Doc, t: Tbl, a: number, b: number, ins: string): Change {
  let la = Math.max(lineOf(d, a), t.from);
  if (la === t.from + 1) la++;
  const lb = Math.min(lineOf(d, b), t.to);
  if (la > lb) return "skip";
  // the first cell: where the selection starts
  const fc = Math.max(0, cellIndex(d.lines[la], a - d.starts[la]));
  let caret = -1;
  const out: string[] = [];
  let at = d.starts[la];
  for (let i = la; i <= lb; i++) {
    const line = d.lines[i];
    const ls = d.starts[i];
    let row = "";
    let last = 0;
    cellSpans(i === t.from + 1 ? "" : line).forEach((c, j) => {
      row += line.slice(last, c.s);
      last = c.e;
      let inner = line.slice(c.s, c.e);
      const x = Math.max(a, ls + c.from);
      const y = Math.min(b, ls + c.to);
      const first = i === la && j === fc;
      if (x < y) inner = inner.slice(0, x - ls - c.s) + inner.slice(y - ls - c.s);
      if (first) {
        // where the selection started, inside the cell's words
        const put = Math.max(c.from, Math.min(c.to, a - ls)) - c.s;
        if (!inner.trim()) {
          inner = ins ? ` ${ins} ` : inner.length >= 2 ? inner : "  ";
          caret = at + row.length + (ins ? 1 + ins.length : Math.min(1, inner.length));
        } else {
          inner = inner.slice(0, put) + ins + inner.slice(put);
          caret = at + row.length + put + ins.length;
        }
      } else if (x < y && !inner.trim()) inner = inner.length >= 2 ? inner : "  ";
      if (line[c.e] === "|" && danglingSlash.test(inner)) inner += " ";
      row += inner;
    });
    row += line.slice(last);
    out.push(row);
    at += row.length + 1;
  }
  if (caret < 0) return "skip";
  return { text: splice(d.text, d.starts[la], endOf(d, lb), out.join("\n")), sel: [caret, caret] };
}

// ---------- the right-click list ----------

export type TableOp = { label: string; run: () => Change } | "-";

type Row = { lead: string; cells: string[]; tail: string };
function splitRow(line: string): Row {
  const cs = cells(line);
  const first = line.indexOf("|");
  if (!cs.length) return { lead: line.slice(0, Math.max(0, first)), cells: [], tail: "" };
  const last = cs[cs.length - 1];
  return { lead: line.slice(0, cs[0][0] - 1), cells: cs.map(([s, e]) => line.slice(s, e)), tail: last[1] < line.length ? line.slice(last[1] + 1) : "" };
}
const joinRow = (r: Row) => `${r.lead}|${r.cells.join("|")}|${r.tail}`;
const padded = (r: Row, n: number) => ({ ...r, cells: [...r.cells, ...Array.from({ length: Math.max(0, n - r.cells.length) }, () => "  ")] });

/** What the right-click list offers with the caret (or the click) at `pos` in a table (null: not in one). */
export function tableOps(text: string, pos: number): TableOp[] | null {
  if (!rowish(text, pos)) return null;
  const d = docOf(text);
  const i = lineOf(d, pos);
  const t = tableAt(d, i);
  if (!t) return null;
  const k = i === t.from + 1 ? 0 : i - t.from;
  const c = Math.max(0, cellIndex(d.lines[i === t.from + 1 ? t.from : i], pos - d.starts[i]));
  const n = columns(d, t);
  const rows = d.lines.slice(t.from, t.to + 1);
  const from = d.starts[t.from];
  const to = endOf(d, t.to);
  /** The table as `next`, the caret in cell `cc` of row `kk`. */
  const put = (next: string[], kk: number, cc: number): Change => {
    const body = next.join("\n");
    const nd = docOf(splice(text, from, to, body));
    return { text: nd.text, sel: cellCaret(nd, t.from + Math.min(kk, next.length - 1), cc) };
  };
  /** Only the rule line changes: the caret stays where it was. */
  const rule = (cols: Parameters<typeof tableRule>[1]): Change => {
    const sep = d.lines[t.from + 1];
    const next = tableRule(sep, cols);
    const at = d.starts[t.from + 1];
    const move = (p: number) => (p > at ? p + next.length - sep.length : p);
    return { text: splice(text, at, at + sep.length, next), sel: [move(pos), move(pos)] };
  };
  const cols = () => {
    const cs = tableCols(rows[1]);
    while (cs.length < n) cs.push({ align: null, w: null });
    return cs;
  };
  const blank = blankRow(n);
  const addCol = (at: number): Change =>
    put(
      rows.map((r, j) => {
        const x = padded(splitRow(r), at);
        x.cells.splice(at, 0, j === 1 ? " --- " : "  ");
        return joinRow(x);
      }),
      k,
      at,
    );
  const align = (a: "left" | "center" | "right") => () => rule(cols().map((x, j) => (j === c ? { ...x, align: a } : x)));
  const ops: TableOp[] = [
    { label: "上面加一行", run: () => put(k === 0 ? [blank, rows[1], rows[0], ...rows.slice(2)] : [...rows.slice(0, k), blank, ...rows.slice(k)], k, c) },
    { label: "下面加一行", run: () => put([...rows.slice(0, Math.max(2, k + 1)), blank, ...rows.slice(Math.max(2, k + 1))], Math.max(2, k + 1), c) },
    { label: "左边加一列", run: () => addCol(c) },
    { label: "右边加一列", run: () => addCol(c + 1) },
    "-",
    { label: "左对齐", run: align("left") },
    { label: "居中", run: align("center") },
    { label: "右对齐", run: align("right") },
  ];
  if (tableCols(rows[1]).some((x) => x.w !== null)) ops.push("-", { label: "自动列宽", run: () => rule(cols().map((x) => ({ ...x, w: null }))) });
  ops.push("-");
  if (k >= 2) ops.push({ label: "删掉这一行", run: () => put(rows.filter((_, j) => j !== k), rows.length - 1 > 2 ? Math.min(k, rows.length - 2) : 0, c) });
  if (n > 1)
    ops.push({
      label: "删掉这一列",
      run: () =>
        put(
          rows.map((r) => {
            const x = splitRow(r);
            if (c < x.cells.length) x.cells.splice(c, 1);
            return x.cells.length ? joinRow(x) : r;
          }),
          k,
          Math.max(0, Math.min(c, n - 2)),
        ),
    });
  ops.push({
    label: "删掉表格",
    run: () => {
      const [x, y] = to < text.length ? [from, to + 1] : from > 0 ? [from - 1, to] : [from, to];
      return { text: splice(text, x, y, ""), sel: [x, x] };
    },
  });
  return ops;
}

// ---------- for the editor ----------

/** `pos` is in a table (its head, rule line or a row). */
export function inTable(text: string, pos: number): boolean {
  if (!rowish(text, pos)) return false;
  const d = docOf(text);
  return !!tableAt(d, lineOf(d, pos));
}
/** The end of the table holding `pos` (null: not in one). */
export function tableEnd(text: string, pos: number): number | null {
  if (!rowish(text, pos)) return null;
  const d = docOf(text);
  const t = tableAt(d, lineOf(d, pos));
  return t ? endOf(d, t.to) : null;
}
/** The smallest edit taking `a` to `b` (what LiveText's edit wants: only the lines that changed are drawn again). */
export function asEdit(a: string, b: string): { from: number; to: number; insert: string } {
  let p = 0;
  const n = Math.min(a.length, b.length);
  while (p < n && a.charCodeAt(p) === b.charCodeAt(p)) p++;
  let q = 0;
  while (q < n - p && a.charCodeAt(a.length - 1 - q) === b.charCodeAt(b.length - 1 - q)) q++;
  return { from: p, to: a.length - q, insert: b.slice(p, b.length - q) };
}
/** A change made in the box: the text (one ⌘Z step, only what changed) or only the selection. */
export function runChange(live: { text: () => string; edit: (from: number, to: number, text: string, sel: Sel) => void; select: (from: number, to?: number) => void } | null, c: Change | null) {
  if (!live || !c || c === "skip") return;
  if (c.text === undefined) return live.select(c.sel[0], c.sel[1]);
  const x = asEdit(live.text(), c.text);
  live.edit(x.from, x.to, x.insert, c.sel);
}
