// What a key writes in LiveText, on the text alone (no React / DOM; tested in dev/edlab.ts, check `edit`): a mark put on or taken
// off, ⌫ at a list's marker or between an empty pair, Tab over several items. The same rules as 见字如面's native editor
// (native/editor/Sources/Document/Formats.swift, Lists.swift), as far as a small box needs them:
// - Marks go round the words of each line by itself, never its `- ` / `# ` / `> `, never the spaces at the ends. Once all the
//   words picked are so, they are taken off those; what else had the marks keeps them. More than what is so: one pair round all.
// - Nothing picked: the caret between a pair; between an empty pair it goes. In words that are so already: at an end the caret
//   steps out, in the middle they are two.
// - A line that wouldn't read so (part of a web address, half of something else) stays as it was.
import { lineStart } from "./editable";

/** A construct with marks in a line: [start, end) with them, and how long each of the two is. */
export type Pair = [number, number, number];
/** A flavor's constructs of a mark in a line, in order. */
export type Pairs = (line: string, mark: string) => Pair[];
export type Edit = { from: number; to: number; text: string; sel: [number, number] };

/** One change in a line: at `at`, `del` characters out, `ins` in. */
type Cut = { at: number; del: number; ins: string };

const runs = (line: string, col: number, c: string): [number, number] => {
  let a = 0;
  while (line[col - 1 - a] === c) a++;
  let b = 0;
  while (line[col + b] === c) b++;
  return [a, b];
};
/** The letters `mark` may be written with. */
const letters = (mark: string) => (mark === "*" ? ["*", "_"] : [mark]);
/** The caret is between an empty pair of `m` (`*` is no half of a `**`). */
const hollow = (line: string, col: number, m: string) => {
  const [a, b] = runs(line, col, m[0]);
  return m.length === 1 ? a % 2 === 1 && b % 2 === 1 : a >= m.length && b >= m.length;
};

function apply(line: string, cuts: Cut[]): { line: string; at: (pos: number, end: boolean) => number } {
  const xs = [...cuts].sort((x, y) => x.at - y.at || x.ins.length - y.ins.length);
  let out = "";
  let last = 0;
  for (const c of xs) {
    out += line.slice(last, c.at) + c.ins;
    last = Math.max(last, c.at + c.del);
  }
  return {
    line: out + line.slice(last),
    // a place moved along: what goes in right at it is before a selection's start, behind its end
    at: (pos, end) => xs.reduce((p, c) => (c.at < pos ? p - Math.min(c.del, pos - c.at) + c.ins.length : c.at === pos && c.ins && !end ? p + c.ins.length : p), pos),
  };
}

/** `[a, b)` of a line made so, or not so; null: it can't be. */
function markLine(line: string, a: number, b: number, mark: string, pairs: Pairs, off: boolean, dim: (i: number) => boolean): { line: string; sel: [number, number] } | null {
  const mine = pairs(line, mark);
  const words = (x: number, y: number) => {
    for (let i = x; i < y; i++) if (!/\s/.test(line[i]) && !dim(i)) return true;
    return false;
  };
  if (off) {
    const cuts: Cut[] = [];
    for (const [p, q, n] of mine) {
      if (q <= a || p >= b) continue;
      const [open, close] = [line.slice(p, p + n), line.slice(q - n, q)];
      // the words before / after the picked ones keep their marks
      if (a > p + n && words(p + n, a)) cuts.push({ at: p + n + line.slice(p + n, a).trimEnd().length, del: 0, ins: close });
      else cuts.push({ at: p, del: n, ins: "" });
      if (b < q - n && words(b, q - n)) cuts.push({ at: q - n - line.slice(b, q - n).trimStart().length, del: 0, ins: open });
      else cuts.push({ at: q - n, del: n, ins: "" });
    }
    const r = apply(line, cuts);
    return { line: r.line, sel: [r.at(a, false), r.at(b, true)] };
  }
  // one pair round these and all that is so and touches them
  let [lo, hi] = [a, b];
  const gone = new Set<Pair>();
  for (let more = true; more; ) {
    more = false;
    for (const x of mine)
      if (!gone.has(x) && x[0] <= hi && x[1] >= lo) {
        gone.add(x);
        lo = Math.min(lo, x[0]);
        hi = Math.max(hi, x[1]);
        more = true;
      }
  }
  const inner = [...gone].flatMap(([p, q, n]): Cut[] => [{ at: p, del: n, ins: "" }, { at: q - n, del: n, ins: "" }]);
  const near = (m: string) => [line[lo - 1], line[lo], line[hi - 1], line[hi]].includes(m[0]);
  for (const m of letters(mark).sort((x, y) => Number(near(x)) - Number(near(y)))) {
    const r = apply(line, [...inner, { at: lo, del: 0, ins: m }, { at: hi, del: 0, ins: m }]);
    // (the opening mark goes in before what is cut at the same place, the closing one behind)
    const [x, y] = [r.at(a, false), r.at(b, true)];
    if (pairs(r.line, mark).some(([p, q, n]) => p + n <= x && q - n >= y)) return { line: r.line, sel: [x, y] };
  }
  return null;
}

/** ⌘B and its like on the selection (or at the caret); null: nothing to do there. `marks`: every mark the flavor has;
 *  `head`: how much of a line is no words (its `- `, `# `). */
export function markEdit(text: string, [s, e]: [number, number], mark: string, pairs: Pairs, marks: string[], head: (line: string) => number): Edit | null {
  const n = mark.length;
  if (s === e) {
    const ls = lineStart(text, s);
    const le = text.indexOf("\n", s) < 0 ? text.length : text.indexOf("\n", s);
    const line = text.slice(ls, le);
    const col = s - ls;
    const out = (to: number): Edit => ({ from: s, to: s, text: "", sel: [ls + to, ls + to] });
    for (const m of letters(mark)) if (hollow(line, col, m)) return { from: s - n, to: s + n, text: "", sel: [s - n, s - n] };
    const p = pairs(line, mark).find(([a, b, k]) => col >= a + k && col <= b - k);
    if (p) {
      const [a, b, k] = p;
      const [left, right] = [line.slice(a + k, col), line.slice(col, b - k)];
      if (!right.trim()) return out(b);
      if (!left.trim()) return out(a);
      const [l, r] = [left.trimEnd(), right.trimStart()];
      const before = line.slice(b - k, b) + left.slice(l.length);
      return { from: ls + a + k + l.length, to: ls + b - k - r.length, text: before + right.slice(0, right.length - r.length) + line.slice(a, a + k), sel: [ls + a + k + l.length + before.length, ls + a + k + l.length + before.length] };
    }
    const m = letters(mark).find((x) => line[col - 1] !== x[0] && line[col] !== x[0]) ?? mark;
    return { from: s, to: s, text: m + m, sel: [s + n, s + n] };
  }
  const from = lineStart(text, s);
  const to = text.indexOf("\n", e) < 0 ? text.length : text.indexOf("\n", e);
  let at = from;
  const rows = text.slice(from, to).split("\n").map((line) => {
    let a = Math.max(head(line), s - at);
    let b = Math.min(line.length, e - at);
    at += line.length + 1;
    while (a < b && /\s/.test(line[a])) a++;
    while (a < b && /\s/.test(line[b - 1])) b--;
    const all = marks.flatMap((m) => pairs(line, m));
    const dim = (i: number) => all.some(([p, q, k]) => (i >= p && i < p + k) || (i >= q - k && i < q));
    const mine = pairs(line, mark);
    let has = false;
    let so = true;
    for (let i = a; i < b; i++) {
      if (/\s/.test(line[i]) || dim(i)) continue;
      has = true;
      if (!mine.some(([p, q, k]) => i >= p + k && i < q - k)) so = false;
    }
    return { line, a, b, dim, has, so };
  });
  const words = rows.filter((r) => r.has);
  if (!words.length) return null;
  const off = words.every((r) => r.so);
  let out = from;
  let sel: [number, number] | null = null;
  let changed = false;
  const lines = rows.map((r) => {
    const x = r.has ? (!off && r.so ? { line: r.line, sel: [r.a, r.b] as [number, number] } : markLine(r.line, r.a, r.b, mark, pairs, off, r.dim)) : null;
    const line = x?.line ?? r.line;
    if (line !== r.line) changed = true;
    if (r.has) {
      const [a, b] = x?.sel ?? [r.a, r.b];
      sel = [sel ? sel[0] : out + a, out + b];
    }
    out += line.length + 1;
    return line;
  });
  return changed ? { from, to, text: lines.join("\n"), sel: sel! } : null;
}

/** ⌫ at the caret where it takes more than the letter before it: a list item's (a quote's) marker behind which it is, an
 *  empty one's whole line, an empty pair of marks. null: the letter. */
export function backEdit(text: string, at: number, item: (line: string) => { kind: "list" | "quote"; indent: number; empty: boolean } | null, head: (line: string) => number, pairs: Pairs, marks: string[]): Edit | null {
  const ls = lineStart(text, at);
  const le = text.indexOf("\n", at) < 0 ? text.length : text.indexOf("\n", at);
  const line = text.slice(ls, le);
  const col = at - ls;
  if (!col) return null;
  const li = item(line);
  if (li && li.empty && col >= head(line)) return { from: ls, to: le, text: "", sel: [ls, ls] };
  if (li && col === head(line)) {
    // a quote in a quote: one level; an item keeps its indent
    const keep = li.kind === "quote" ? line.slice(0, col).replace(/> ?$/, "").length : li.indent;
    return { from: ls + keep, to: at, text: "", sel: [ls + keep, ls + keep] };
  }
  for (const m of [...marks].sort((x, y) => y.length - x.length)) {
    const n = m.length;
    if (hollow(line, col, m) && !marks.some((x) => pairs(line, x).some(([a, b]) => a < col + n && b > col - n))) return { from: at - n, to: at + n, text: "", sel: [at - n, at - n] };
  }
  return null;
}

/** Tab / ⇧Tab over the lines picked: each list item two spaces in or out; null: no item among them. */
export function indentEdit(text: string, [s, e]: [number, number], out: boolean, indentOf: (line: string) => number | null): Edit | null {
  const from = lineStart(text, s);
  const last = e > s && text[e - 1] === "\n" ? e - 1 : e;
  const to = text.indexOf("\n", last) < 0 ? text.length : text.indexOf("\n", last);
  let at = from;
  let any = false;
  let [a, b] = [s, e];
  const lines = text.slice(from, to).split("\n").map((l) => {
    const ls = at;
    at += l.length + 1;
    const indent = indentOf(l);
    if (indent === null) return l;
    any = true;
    const by = out ? -Math.min(2, indent) : 2;
    // (a place in what goes moves to the line's start)
    if (s >= ls) a += out ? Math.max(by, ls - s) : by;
    if (e >= ls && (e > ls || s === e)) b += out ? Math.max(by, ls - e) : by;
    return out ? l.slice(-by) : `  ${l}`;
  });
  return any ? { from, to, text: lines.join("\n"), sel: [a, Math.max(a, b)] } : null;
}
