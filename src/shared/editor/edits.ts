// What a key, a drag or a paste writes in LiveText, on the text alone (no React / DOM; tested in dev/edlab.ts, check `edit`): a mark put on or taken
// off, ⌫ at a list's marker or between an empty pair, Tab over several items. The same rules as 见字如面's native editor
// (native/editor/Sources/Document/Formats.swift, Lists.swift, Copy.swift, View/Dragging.swift), as far as a small box needs them:
// - Marks go round the words of each line by itself, never its `- ` / `# ` / `> `, never the spaces at the ends. Once all the
//   words picked are so, they are taken off those; what else had the marks keeps them. More than what is so: one pair round all.
// - Nothing picked: the caret between a pair; between an empty pair it goes. In words that are so already: at an end the caret
//   steps out, in the middle they are two.
// - A line that wouldn't read as meant then (part of a web address, half of something else, a mark the flavor doesn't take in the
//   middle of a word) stays as it was: every line made is read again (`keeps`).
// - Words dragged take the marks along that they start or end in the middle of; what stays behind keeps its own.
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

/** Each place of a line: the marks its letter is in; null where a mark itself stands. (`""`: a link, its closing mark `](address)`.) */
function readAs(line: string, pairs: Pairs, marks: string[]): (Set<string> | null)[] {
  const out: (Set<string> | null)[] = Array.from({ length: line.length }, () => new Set<string>());
  for (const [p, x, y, q, m] of constructs(line, pairs, marks)) {
    for (let i = x; i < y; i++) out[i]?.add(m);
    for (let i = p; i < q; i++) if (i < x || i >= y) out[i] = null;
  }
  return out;
}
/** Everything with marks in a line: [start, its words' start, their end, end, the mark]. */
const constructs = (line: string, pairs: Pairs, marks: string[]) =>
  [...marks, ""].flatMap((m) => pairs(line, m).map(([p, q, n]): [number, number, number, number, string] => [p, p + n, m ? q - n : line.indexOf("](", p), q, m]));

/** `now` says what `line` does, but for `mark` at the places `turned`. (The letters' own marks only: a space may go either way.) */
function keeps(line: string, now: string, pairs: Pairs, marks: string[], mark = "", turned: (i: number) => boolean = () => false): boolean {
  const told = (l: string, turn: (i: number) => boolean) =>
    readAs(l, pairs, marks).flatMap((set, i) => {
      if (!set) return [];
      if (/\s/.test(l[i])) return [" "];
      const mine = new Set(set);
      if (turn(i)) mine[mine.has(mark) ? "delete" : "add"](mark);
      return [l[i] + [...mine].sort().join(" ")];
    });
  return told(line, turned).join("\n") === told(now, () => false).join("\n");
}

/** `[a, b)` of a line made so, or not so; null: it can't be. Tried in a few ways (round what is inside with its own marks; italics
 *  written with the other letter, as `***a***` is no bold italic; a pair for each piece): the first that reads as meant is it. */
function markLine(line: string, a: number, b: number, mark: string, pairs: Pairs, marks: string[], off: boolean): { line: string; sel: [number, number] } | null {
  const was = readAs(line, pairs, marks);
  // (an end in the middle of a mark: that mark isn't picked)
  for (const [p, x, y, q] of constructs(line, pairs, marks)) {
    a = a > p && a < x ? x : a >= y && a < q ? q : a;
    b = b > p && b <= x ? p : b > y && b < q ? y : b;
  }
  const words = (x: number, y: number) => {
    for (let i = x; i < y; i++) if (was[i] && !/\s/.test(line[i])) return true;
    return false;
  };
  if (a >= b) return null;
  const turned = (i: number) => i >= a && i < b && was[i]!.has(mark) === off;
  const others = constructs(line, pairs, marks).filter((c) => c[4] !== mark);
  /** `[x, y)` with the marks of what is in it whole, as long as they lie in `[lo, hi)`; `part`: not of what is round all of it. */
  const whole = (x: number, y: number, lo: number, hi: number, part = false): [number, number] => {
    const all = others.filter((c) => c[0] >= lo && c[3] <= hi && !(part && c[1] <= x && c[2] >= y));
    for (let more = true; more; ) {
      more = false;
      for (const [p, s, e, q] of all) {
        if (s === x && (q <= y || e === y)) ((x = p), (more = true));
        if (e === y && (p >= x || s === x)) ((y = q), (more = true));
      }
    }
    return [x, y];
  };
  const good = (l: string, cuts: Cut[]) => {
    const r = apply(l, cuts);
    // (the opening mark goes in before what is cut at the same place, the closing one behind)
    return keeps(line, r.line, pairs, marks, mark, turned) ? { line: r.line, sel: [r.at(a, false), r.at(b, true)] as [number, number] } : null;
  };
  const italics = mark === "*" ? [] : pairs(line, "*").filter(([p, q]) => p <= b && q >= a);
  const lines = new Set([line, ...["_", "*"].map((c) => italics.reduce((l, [p, q]) => l.slice(0, p) + c + l.slice(p + 1, q - 1) + c + l.slice(q), line))]);
  for (const l of lines) {
    const mine = pairs(l, mark);
    if (off) {
      const cuts: Cut[] = [];
      for (const [p, q, n] of mine) {
        if (q <= a || p >= b) continue;
        const [open, close] = [l.slice(p, p + n), l.slice(q - n, q)];
        const [x, y] = whole(Math.max(a, p + n), Math.min(b, q - n), p + n, q - n);
        // the words before / after the picked ones keep their marks
        if (words(p + n, x)) cuts.push({ at: p + n + l.slice(p + n, x).trimEnd().length, del: 0, ins: close });
        else cuts.push({ at: p, del: n, ins: "" });
        if (words(y, q - n)) cuts.push({ at: q - n - l.slice(y, q - n).trimStart().length, del: 0, ins: open });
        else cuts.push({ at: q - n, del: n, ins: "" });
      }
      const r = good(l, cuts);
      if (r) return r;
      continue;
    }
    for (const [x, y] of [whole(a, b, 0, l.length, true), [a, b], whole(a, b, 0, l.length)]) {
      // one pair round these and all that is so and touches them
      let [lo, hi] = [x, y];
      const gone = new Set<Pair>();
      for (let more = true; more; ) {
        more = false;
        for (const c of mine)
          if (!gone.has(c) && c[0] <= hi && c[1] >= lo) {
            gone.add(c);
            lo = Math.min(lo, c[0]);
            hi = Math.max(hi, c[1]);
            more = true;
          }
      }
      const inner = [...gone].flatMap(([p, q, n]): Cut[] => [{ at: p, del: n, ins: "" }, { at: q - n, del: n, ins: "" }]);
      const near = (m: string) => [l[lo - 1], l[lo], l[hi - 1], l[hi]].includes(m[0]);
      for (const m of letters(mark).sort((g, h) => Number(near(g)) - Number(near(h)))) {
        const r = good(l, [...inner, { at: lo, del: 0, ins: m }, { at: hi, del: 0, ins: m }]);
        if (r) return r;
      }
    }
    // picked from the middle of something else's words on: a pair inside its marks, one outside
    let parts: [number, number][] = [[a, b]];
    for (const [p, x, y, q] of others)
      parts = parts.flatMap(([g, h]): [number, number][] => (g > x && g < y && h >= q ? [[g, y], [q, h]] : h > x && h < y && g <= p ? [[g, p], [x, h]] : [[g, h]]));
    parts = parts.map(([g, h]): [number, number] => [g + l.slice(g, h).search(/\S|$/), g + l.slice(g, h).trimEnd().length]).filter(([g, h]) => g < h);
    if (!parts.length || mine.some(([p, q]) => p < b && q > a)) continue;
    for (const m of letters(mark)) {
      const r = good(l, parts.flatMap(([g, h]) => [{ at: g, del: 0, ins: m }, { at: h, del: 0, ins: m }]));
      if (r) return r;
    }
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
      const [from, to] = [a + k + l.length, b - k - r.length];
      const two = before + right.slice(0, right.length - r.length) + line.slice(a, a + k);
      // (in the middle of a word some marks can't end)
      return keeps(line, line.slice(0, from) + two + line.slice(to), pairs, marks) ? { from: ls + from, to: ls + to, text: two, sel: [ls + from + before.length, ls + from + before.length] } : null;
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
    const read = readAs(line, pairs, marks);
    let has = false;
    let so = true;
    for (let i = a; i < b; i++) {
      if (/\s/.test(line[i]) || !read[i]) continue;
      has = true;
      if (!read[i]!.has(mark)) so = false;
    }
    return { line, a, b, has, so };
  });
  const words = rows.filter((r) => r.has);
  if (!words.length) return null;
  const off = words.every((r) => r.so);
  let out = from;
  let sel: [number, number] | null = null;
  let changed = false;
  const lines = rows.map((r) => {
    const x = r.has ? (!off && r.so ? { line: r.line, sel: [r.a, r.b] as [number, number] } : markLine(r.line, r.a, r.b, mark, pairs, marks, off)) : null;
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
  const all = constructs(line, pairs, marks);
  for (const m of marks.flatMap(letters).sort((x, y) => y.length - x.length)) {
    const n = m.length;
    // (not marks that belong to something, not `_` in the middle of a name)
    const taken = all.some(([p, x, y, q]) => (p < col + n && x > col - n && !(p === col - n && q === col + n)) || (y < col + n && q > col - n && !(p === col - n && q === col + n)));
    if (hollow(line, col, m) && !taken && !(m === "_" && /\w/.test(line[col - 2] ?? "") && /\w/.test(line[col + 1] ?? ""))) return { from: at - n, to: at + n, text: "", sel: [at - n, at - n] };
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

/** The words `[s, e)` as they go elsewhere: the marks of what they start or end in the middle of made whole (「丙 丁」 of
 *  `**乙丙** 丁` is `**丙** 丁`); both ends in the same words: the words only. `code`: the place is in code, where marks are letters. */
export function carried(text: string, [s, e]: [number, number], pairs: Pairs, marks: string[], code?: (text: string, pos: number) => boolean): string {
  let [from, to, head, tail] = [s, e, "", ""];
  /** What has marks in the line of `pos` with `pos` inside, the outer ones first: [start, words' start, words' end, end). */
  const around = (pos: number) => {
    if (code?.(text, pos)) return [];
    const ls = lineStart(text, pos);
    const le = text.indexOf("\n", pos) < 0 ? text.length : text.indexOf("\n", pos);
    const line = text.slice(ls, le);
    const all = constructs(line, pairs, marks).map((c) => c.slice(0, 4).map((x) => ls + (x as number)));
    return all.filter(([a, , , b]) => pos > a && pos < b).sort((x, y) => x[0] - y[0] || y[3] - x[3]);
  };
  for (const [a, x, y, b] of around(s)) {
    if (s >= x && s <= y && e >= x && e <= y) continue;
    if (s <= x) from = Math.min(from, a); // in its opening mark: with it
    else if (s >= y) from = Math.max(from, b); // only (part of) its closing one: without
    else head += text.slice(a, x);
  }
  for (const [a, x, y, b] of around(e)) {
    if (s >= x && s <= y && e >= x && e <= y) continue;
    if (e >= y) to = Math.max(to, b);
    else if (e <= x) to = Math.min(to, a);
    else tail = text.slice(y, b) + tail;
  }
  return head + text.slice(from, Math.max(from, to)) + tail;
}

/** The words `[s, e)` dropped at `to`, written there as `words` and selected; `copy`: they stay where they were too. null: on
 *  themselves. */
export function dropEdit(text: string, [s, e]: [number, number], to: number, words: string, copy: boolean): Edit | null {
  if ((to > s && to < e) || (!copy && (to === s || to === e))) return null;
  if (copy) return { from: to, to, text: words, sel: [to, to + words.length] };
  if (to < s) return { from: to, to: e, text: words + text.slice(to, s), sel: [to, to + words.length] };
  const at = to - (e - s);
  return { from: s, to, text: text.slice(e, to) + words, sel: [at, at + words.length] };
}
