// The inline constructs of a line, found in one pass: what bear.ts draws them from. The same reader stands in
// native/editor/Sources/Parse/Scan.swift and src-tauri/src/modules/articles/scan.rs; scripts/editor-parity.mjs holds the
// three together, and this one against the expressions the rules were first written as (`SPEC` there: the rules at a glance).
// A mark that finds no partner must not cost a walk to the line's end each time (a line of 20 000 `[`): whatever is looked
// for ahead (`Next`, the runs of backticks) is remembered, and since openers only move on, each letter is passed once.
// Whoever reads the address after every `](`, in another link's too, asks one `Addresses` for all of them (100 000 of them
// may end at the same `)`), and leaves out what is too long for a name (articles.rs `nameable`) before reading it.
// - At one place the first of these that fits: \x · code · $math$ · picture · [[wiki]] · [^fn] · [text](url) · **b** __b__ ·
//   ~~s~~ · ==hl== · *i* · _i_ · ~u~ · <url> · :pm-icon: · #tag · url. What is in one is read again, by itself (`sub`).
// - A backslash before ASCII punctuation makes it plain: it closes nothing. In code, formulas and addresses it is a letter.
// - An address ends at a `)` that closes nothing in it (one level of pairs) or at a space or tab: a name an older import
//   wrote with a raw no-break space is one name. White space of any kind and a "title" after it are not the address's.
// - `cell`: in a table a `<br>` ends a tag, a backslash before one is only a backslash, and the pipes' and backticks' own
//   backslashes (`cellRead`) are not the address's or the code's.

export type Found = {
  k: "escape" | "code" | "math" | "image" | "wiki" | "footnote" | "link" | "bold" | "strike" | "highlight" | "italic" | "underline" | "autolink" | "icon" | "tag" | "url";
  /** The whole of it, and its words (a link's label, a tag without its `#`): [a, b) and [s, e). */
  a: number; b: number; s: number; e: number;
  /** Where a picture's or link's address ends (it starts at `e + 2`). */
  to?: number;
};

const SPACE = /\s/;
const space = (c: number) => c === 32 || (c >= 9 && c <= 13) || (c > 127 && SPACE.test(String.fromCharCode(c)));
/** A line's end inside a line (U+2028 …): nothing but a label goes past it. */
const ends = (c: number) => c === 10 || c === 13 || c === 0x2028 || c === 0x2029;
const punct = (c: number) => (c > 32 && c < 48) || (c > 57 && c < 65) || (c > 90 && c < 97) || (c > 122 && c < 127);
const digit = (c: number) => c > 47 && c < 58;
const LETTER = /[\p{L}\p{N}_]/u;
const letter = (t: string, p: number) => p < t.length && LETTER.test(String.fromCodePoint(t.codePointAt(p)!));
const letterBefore = (t: string, p: number) => p > 0 && letter(t, p > 1 && (t.charCodeAt(p - 1) & 0xfc00) === 0xdc00 ? p - 2 : p - 1);
const BREAK = /<br ?\/?>/iy;
/** How long the `<br>` at `p` is (0: there is none). */
export const breakAt = (t: string, p: number) => (t[p] === "<" && ((BREAK.lastIndex = p), BREAK.test(t)) ? BREAK.lastIndex - p : 0);
/** Whether a backslash makes the punctuation at `p` plain. */
export function escaped(t: string, p: number): boolean {
  let n = p;
  while (n > 0 && t.charCodeAt(n - 1) === 92) n--;
  return (p - n) % 2 === 1;
}
/** An address (a name) in a cell without the cell's own backslashes: of those before a pipe or a backtick two are one, an
 * odd one makes it plain (CellText.swift). */
export const cellRead = (s: string) => s.replace(/(\\+)([|`])?/g, (all, r: string, c?: string) => (c ? "\\".repeat(r.length >> 1) + c : all));

/** The first place from `q` on that `is`, remembered. */
class Next {
  private from = -1;
  private at = -1;
  constructor(private n: number, private is: (p: number) => boolean) {}
  find(q: number): number {
    if (q >= this.from && q <= this.at) return this.at;
    // (a little back, never far: a highlight's colour is tried as a mark, then as a word)
    const known = q < this.from ? this.from : -1;
    let p = q;
    while (p < this.n && p !== known && !this.is(p)) p++;
    if (p === known) return this.at;
    if (known < 0) [this.from, this.at] = [q, p];
    return p;
  }
}

/** Links' addresses in `t`, asked for from its front to its end. `find`: just after a `](`, where the address ends and where
 * the link does. */
class Addresses {
  /** The last walk: from where, to where, what it found. One starting on its way goes the same way. */
  private last: { from: number; to: number; got: [number, number] | null } = { from: 0, to: -1, got: null };
  constructor(private t: string) {}
  /** The first bracket or white space from `p` on: what says whether a `(` before it has its `)`. */
  private bracket(p: number) {
    while (p < this.t.length && !"() \t\n".includes(this.t[p])) p++;
    return p;
  }
  /** `whole`: the link must end there. */
  find(f: number, whole = -1): [number, number] | null {
    const { from, to, got } = this.last;
    if (whole >= 0 || f < from || f > to) {
      const [found, stop] = this.walk(f, whole);
      if (whole < 0) this.last = { from: f, to: stop, got: found };
      return found;
    }
    // (but for one in a pair of brackets that it went past: that ends in there)
    if (this.t.charCodeAt(this.bracket(f)) === 41) return this.walk(f, whole)[0];
    return got && f <= got[0] ? got : null;
  }
  /** What is there, and where the walk stopped. */
  private walk(f: number, whole: number): [[number, number] | null, number] {
    const { t } = this, n = t.length;
    const ok = (end: number) => whole < 0 || end === whole;
    let i = f, pair = -1, run = -1;
    for (; i < n; i++) {
      const c = t.charCodeAt(i);
      if (c === 41) break;
      if (i >= run && space(c)) {
        run = i + 1;
        while (run < n && space(t.charCodeAt(run))) run++;
        if (t[run] === '"') {
          const close = t.indexOf('"', run + 1);
          if (close > 0 && t.charCodeAt(close + 1) === 41 && ok(close + 2)) return [[i, close + 2], i];
        }
      }
      if (c === 32 || c === 9 || c === 10) break;
      if (c === 40) {
        const j = this.bracket(i + 1);
        if (t.charCodeAt(j) === 41) i = pair = j;
      }
    }
    if (t.charCodeAt(i) === 41 && ok(i + 1)) return [[i, i + 1], i];
    // else the last pair's `)` was the link's own
    return [pair >= 0 && ok(pair + 1) ? [pair, pair + 1] : null, i];
  }
}

/** Code in `t`: where the backticks at `i` (as many as there are) open some, and where it ends. */
class Codes {
  private runs: Map<number, { at: number[]; k: number }> | null = null;
  private stop: Next;
  constructor(private t: string, private cell: boolean) {
    this.stop = new Next(t.length, (p) => ends(t.charCodeAt(p)));
  }
  /** Every run of backticks that can close code, by how many they are. In a cell an escaped one closes none. */
  private all() {
    const { t } = this, out: NonNullable<Codes["runs"]> = new Map();
    for (let p = t.indexOf("`"); p >= 0; ) {
      let q = p + 1;
      while (t.charCodeAt(q) === 96) q++;
      const from = this.cell && escaped(t, p) ? p + 1 : p;
      if (q > from) {
        const l = out.get(q - from);
        if (l) l.at.push(from);
        else out.set(q - from, { at: [from], k: 0 });
      }
      p = t.indexOf("`", q);
    }
    return out;
  }
  /** `n`: how many open it (0: none can here), `e`: where its words end (-1: nothing closes it). */
  open(i: number): { n: number; e: number } {
    const { t } = this;
    if (i > 0 && t.charCodeAt(i - 1) === 96 && !escaped(t, i - 1)) return { n: 0, e: -1 };
    let s = i;
    while (t.charCodeAt(s) === 96) s++;
    const l = (this.runs ??= this.all()).get(s - i);
    if (!l) return { n: s - i, e: -1 };
    while (l.k < l.at.length && l.at[l.k] < s) l.k++;
    const e = l.at[l.k] ?? -1;
    return { n: s - i, e: e < this.stop.find(s) ? e : -1 };
  }
}
/** `t` (a cell's words) with each piece of code as `with_` says. */
export function replaceCode(t: string, with_: (words: string) => string): string {
  const codes = new Codes(t, true);
  let out = "", last = 0;
  for (let i = 0; i < t.length; ) {
    const c = t.charCodeAt(i);
    if (c === 92 && punct(t.charCodeAt(i + 1))) i += 2;
    else if (c !== 96) i++;
    else {
      const { n, e } = codes.open(i);
      if (e < 0) i += n || 1;
      else {
        out += t.slice(last, i) + with_(t.slice(i + n, e));
        i = last = e + n;
      }
    }
  }
  return out + t.slice(last);
}

/** The links and pictures in `t`, whatever is around them, each as `with_` says (null: left). */
export function replaceLinks(t: string, with_: (words: string, picture: boolean) => string | null): string {
  if (!t.includes("](")) return t;
  const label = new Next(t.length, (p) => t.charCodeAt(p) === 93 && !escaped(t, p)), addresses = new Addresses(t);
  let out = "", last = 0;
  for (let i = t.indexOf("["); i >= 0; ) {
    let next = i + 1;
    if (!escaped(t, i)) {
      const e = label.find(i + 1), to = t.charCodeAt(e + 1) === 40 ? addresses.find(e + 2) : null;
      const picture = i > last && t.charCodeAt(i - 1) === 33 && !escaped(t, i - 1);
      const w = to && with_(t.slice(i + 1, e), picture);
      if (to && w !== null) {
        out += t.slice(last, picture ? i - 1 : i) + w;
        next = last = to[1];
      }
    }
    i = t.indexOf("[", next);
  }
  return out + t.slice(last);
}

/** A line that is only a picture: its words and its address. */
export function imageOnly(line: string): [string, string] | null {
  const t = line.trim();
  if (!t.startsWith("![") || !t.endsWith(")")) return null;
  let e = 2;
  while (e < t.length && t.charCodeAt(e) !== 93) e += t.charCodeAt(e) === 92 && punct(t.charCodeAt(e + 1)) ? 2 : 1;
  const to = t.charCodeAt(e + 1) === 40 ? new Addresses(t).find(e + 2, t.length) : null;
  return to && to[0] > e + 2 ? [t.slice(2, e), t.slice(e + 2, to[0])] : null;
}

/** The addresses written into a text that may be a file's name, wherever they are (code too), each with whether its line may
 * be a table's row. A name has 255 letters at most, each at worst four pieces (accents) of twelve in %XX. */
export function* addressesIn(text: string): Generator<[string, boolean]> {
  for (const line of text.split("\n")) {
    const addresses = new Addresses(line), row = /^\s*\|/.test(line);
    for (let i = line.indexOf("]("); i >= 0; i = line.indexOf("](", i + 2)) {
      const to = addresses.find(i + 2);
      if (to && to[0] > i + 2 && to[0] - i <= 4 * 12 * 255 + 4) yield [line.slice(i + 2, to[0]), row];
    }
  }
}

const MAY = /[`$[*_~=<:\\#]|www\./;
const PATCHES = ["🟢", "🔴", "🔵", "🟡", "🟣"];
const NOT_URL = new Set([..."<>\"'，。；！？、）】」』"].map((c) => c.charCodeAt(0)));

export function scan(t: string, cell = false): Found[] {
  const out: Found[] = [];
  if (!MAY.test(t)) return out;
  const n = t.length;
  const at = (p: number) => t.charCodeAt(p); // (NaN past the end: like nothing)
  const next = (is: (p: number) => boolean) => new Next(n, is);
  const codes = new Codes(t, cell), addresses = new Addresses(t);
  const stop = next((p) => ends(at(p)));
  /** A mark's partner: not plain, a word right before it. */
  const partner = (c: number, twice: boolean, more = (_: number) => true) => next((p) => at(p) === c && (!twice || at(p + 1) === c) && p > 0 && !space(at(p - 1)) && !escaped(t, p) && more(p));
  const twice = { 42: partner(42, true), 95: partner(95, true), 126: partner(126, true), 61: partner(61, true) } as Record<number, Next>;
  const star = partner(42, false, (p) => at(p + 1) !== 42 && !(at(p - 1) === 42 && !escaped(t, p - 1)));
  const bar = partner(95, false, (p) => !letter(t, p + 1));
  const tilde = next((p) => at(p) === 126 && !escaped(t, p));
  const dollar = next((p) => at(p) === 36 && !escaped(t, p));
  const bracket = next((p) => at(p) === 93 && !escaped(t, p));
  const label = next((p) => at(p) === 93 && !escaped(t, p));
  const noted = next((p) => at(p) === 93 || space(at(p)));
  const angle = next((p) => at(p) === 62 || at(p) === 60 || space(at(p)));
  /** `[words](address)` whose words start at `s`. */
  const link = (k: "link" | "image", a: number, s: number): Found | null => {
    const e = label.find(s);
    const to = at(e + 1) === 40 ? addresses.find(e + 2) : null;
    return to && { k, a, b: to[1], s, e, to: to[0] };
  };
  /** Words from `s` up to the partner `by` finds, `m` letters long. */
  const pair = (k: Found["k"], a: number, s: number, by: Next, m: number): Found | null => {
    if (s >= n) return null;
    const e = by.find(s + 1);
    return e < n && e < stop.find(s) ? { k, a, b: e + m, s, e } : null;
  };
  const one = (i: number): Found | null => {
    const c = at(i), d = at(i + 1);
    switch (c) {
      case 92: // \
        return punct(d) && !(cell && breakAt(t, i + 1)) ? { k: "escape", a: i, b: i + 2, s: i + 1, e: i + 2 } : null;
      case 96: { // `
        const { n: m, e } = codes.open(i);
        return e < 0 ? null : { k: "code", a: i, b: e + m, s: i + m, e };
      }
      case 36: { // $
        if (i + 1 >= n || space(d)) return null;
        const e = dollar.find(i + 1);
        return e < n && e > i + 1 && !space(at(e - 1)) && !digit(at(e + 1)) ? { k: "math", a: i, b: e + 1, s: i + 1, e } : null;
      }
      case 33: // !
        return d === 91 ? link("image", i, i + 2) : null;
      case 91: // [
        if (d === 91) {
          const e = bracket.find(i + 2);
          if (e > i + 2 && at(e + 1) === 93) return { k: "wiki", a: i, b: e + 2, s: i + 2, e };
        } else if (d === 94) {
          const e = noted.find(i + 2);
          if (e > i + 2 && at(e) === 93) return { k: "footnote", a: i, b: e + 1, s: i + 2, e };
        }
        return link("link", i, i + 1);
      case 42: case 95: case 126: case 61: { // * _ ~ =
        if (d === c && !space(at(i + 2))) {
          const k = c === 126 ? "strike" : c === 61 ? "highlight" : "bold";
          // a highlight's colour is its mark, if there are words after it
          const coloured = c === 61 && PATCHES.some((x) => t.startsWith(x, i + 2)) ? pair(k, i, i + 4, twice[c], 2) : null;
          const got = coloured ?? pair(k, i, i + 2, twice[c], 2);
          if (got) return got;
        }
        if (c === 61 || space(d)) return null;
        if (c === 95) return letterBefore(t, i) ? null : pair("italic", i, i + 1, bar, 1);
        if (d === c) return null;
        if (c === 42) return pair("italic", i, i + 1, star, 1);
        if (i + 1 >= n || at(i - 1) === 126) return null;
        const e = tilde.find(i + 1);
        return e < n && !space(at(e - 1)) && at(e + 1) !== 126 ? { k: "underline", a: i, b: e + 1, s: i + 1, e } : null;
      }
      case 60: { // <
        const m = t.startsWith("https://", i + 1) ? 8 : t.startsWith("http://", i + 1) ? 7 : 0;
        if (!m) return null;
        const e = angle.find(i + 1 + m);
        return e > i + 1 + m && at(e) === 62 ? { k: "autolink", a: i, b: e + 1, s: i + 1, e } : null;
      }
      case 58: { // :
        if (!t.startsWith(":pm-", i)) return null;
        let e = i + 4;
        while ((at(e) > 96 && at(e) < 123) || digit(at(e)) || at(e) === 45) e++;
        return e > i + 4 && at(e) === 58 ? { k: "icon", a: i, b: e + 1, s: i + 4, e } : null;
      }
      case 35: { // #
        if (i > 0 && !space(at(i - 1))) return null;
        let e = i + 1;
        while (e < n && at(e) !== 35 && !space(at(e)) && !(cell && breakAt(t, e))) e++;
        return e > i + 1 ? { k: "tag", a: i, b: e, s: i + 1, e } : null;
      }
      case 104: case 119: { // h w
        const m = c === 119 ? (t.startsWith("www.", i) ? 4 : 0) : t.startsWith("https://", i) ? 8 : t.startsWith("http://", i) ? 7 : 0;
        if (!m || (i > 0 && (at(i - 1) === 47 || (at(i - 1) < 128 && /\w/.test(t[i - 1]))))) return null;
        let e = i + m;
        while (e < n && !NOT_URL.has(at(e)) && !space(at(e))) e++;
        return e > i + m ? { k: "url", a: i, b: e, s: i, e } : null;
      }
    }
    return null;
  };
  for (let i = 0; i < n; ) {
    const f = one(i);
    if (f) out.push(f);
    i = f ? f.b : i + 1;
  }
  return out;
}
