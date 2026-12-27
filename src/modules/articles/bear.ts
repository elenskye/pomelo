// 见字如面's Markdown as it reads, in HTML, after Bear: CommonMark plus Bear's own (~underline~, ==highlight== with its
// colour patches 🟢🔴🔵🟡🟣 inside, `> [!NOTE]` callouts, $math$ / $$math$$, ```mermaid). It is written in the native editor
// (native/editor), which reads it with a parser of its own: scripts/editor-parity.mjs holds the two together. Drawn here:
// the pages of an export or a print (src/print) and the settings' sample.
// One div per line of the text (`.ln`), every character of it there, the marks hidden by the styles (articles.css) and a
// few drawn as what they mean: a task's `- [ ]` is a checkbox, a picture's `![](…)` the picture, a formula / diagram its
// rendering, a link's address hidden. A backslash before ASCII punctuation is a mark too (CommonMark): what follows it is
// only itself (`\*`, `\#号`, `1\. `); in code, formulas and addresses it is a letter. What isn't the text's own is `data-pv`.
// Bear's mark that a line is folded (`<!-- {"fold":true} -->` at its end, brought by 搬家) is a mark; nothing is drawn folded.
// 柚子链接 (shared/links): `[[目标]]` the module's sticker and the name, `[[目标|字]]` the words as a Pomelo link, a line that
// is only `![[念念不忘/…]]` the note as a small card.
import { iconHtml } from "@/shared/editor/inlineIcon";
import { esc } from "@/shared/editor/markdown";
import { KINDS, targetOf, type Thing } from "@/shared/links/links";
import { noteCardHtml } from "@/shared/links/noteHtml";
import { markSvg } from "@/shared/marks";
import { addressesIn, breakAt, cellRead, imageOnly, replaceCode, replaceLinks, scan } from "./scan";

export type Look = {
  /** A picture written into the text by name → its src (null: not one of the article's pictures). */
  image: (name: string) => string | null;
  /** The name is one of the article's other files. */
  file: (name: string) => boolean;
  /** What a [[link]]'s target names (null: 找不到; undefined: not known yet, drawn as alive). */
  thing: (target: string) => Thing | null | undefined;
  /** A module's sticker as HTML, small (`""`: none). */
  sticker: (module: string) => string;
  /** Rendered formula HTML (null: bad TeX). */
  math: (tex: string, display: boolean) => string | null;
  /** A diagram's SVG once rendered (null: not yet). */
  mermaid: (src: string) => { svg: string } | { error: string } | null;
  /** Highlighted HTML of a code block, one string per line (null: plain). */
  code: (src: string, lang: string) => string[] | null;
};

/** ASCII punctuation: what a backslash can escape. */
const PUNCT = String.raw`[!-/:-@\[-\x60{-~]`;

const span = (cls: string, text: string) => (text ? `<span class="${cls}">${esc(text)}</span>` : "");
const mk = (text: string, extra = "") => span(`mk${extra ? ` ${extra}` : ""}`, text);
const pv = (html: string, attrs = "", tag = "span") => `<${tag} data-pv contenteditable="false" ${attrs}>${html}</${tag}>`;

export const HEADING = /^(#{1,6})([ \t]+)(.*)$/;
export const LIST = /^(\s*)([-*+]|\d{1,9}[.)])([ \t]+)(\[[ xX]\][ \t]+)?(.*)$/;
const QUOTE = /^(\s*(?:>[ \t]?)+)(.*)$/;
const FENCE = /^(\s*)(`{3,}|~{3,})\s*([^`\s]*)?.*$/;
const RULE = /^ {0,3}([-*_])([ \t]*\1){2,}[ \t]*$/;
const TABLE_SEP = /^(?=.*(?:\||--))\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/; // one - is enough beside a | (alone it is a list item)
const FOOTDEF = /^(\[\^[^\]\s]+\]:)([ \t]*)(.*)$/;
/** A line that is only a set-in thing: `![[…]]`. */
const EMBED_ONLY = /^\s*!\[\[((?:\\[!-/:-@[-`{-~]|[^\]\\\n]|\\(?![!-/:-@[-`{-~]))+)\]\]\s*$/;
const CALLOUT = /^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]([+-]?)/i;
/** The five callouts: its name (the Word export), its tint and the icon that heads it in the text. */
export const CALLOUTS: Record<string, { label: string; tint: string; icon: string }> = {
  note: { label: "备注", tint: "sky", icon: "pen-line" },
  tip: { label: "提示", tint: "mint", icon: "lightbulb" },
  important: { label: "重要", tint: "grape", icon: "star" },
  warning: { label: "注意", tint: "orange", icon: "triangle-alert" },
  caution: { label: "小心", tint: "pink", icon: "flame" },
};
/** A callout's head: its icon in its tint (no words; `data-label` keeps the name for the Word export). */
const calloutHead = (c: { label: string; icon: string }) =>
  pv((markSvg(`icons/${c.icon}`) ?? "").replace(/^<svg[^>]*>/, '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true">'), `class="co-head" data-label="${esc(c.label)}"`);
/** Bear's highlighter colours: the patch goes right after `==`. */
const HIGHLIGHTS: Record<string, string> = { "🟢": "mint", "🔴": "pink", "🔵": "sky", "🟡": "yuzu", "🟣": "grape" };

/** A backslash that escapes: in a cell one before a `<br>` is only a backslash (CellText.swift). */
const ESCAPE = new RegExp(String.raw`\\(${PUNCT})`, "g");
const CELL_ESCAPE = new RegExp(String.raw`\\(?!<br ?/?>)(${PUNCT})`, "gi");
/** A [[link]]'s inside: [target (Bear's \\x escapes undone), alias, the target as written]; the first | not escaped splits. */
function wikiParts(inner: string, cell = false): [string, string | undefined, string] {
  const raw = WIKI_TARGET.exec(inner)![0];
  return [raw.replace(cell ? CELL_ESCAPE : ESCAPE, "$1"), raw.length === inner.length ? undefined : inner.slice(raw.length + 1), raw];
}
const WIKI_TARGET = new RegExp(String.raw`^(?:\\${PUNCT}|[^|])*`);
/** Text with each \\x escape's backslash as a mark. */
const escMarks = (s: string) => {
  let html = "", last = 0;
  for (const m of s.matchAll(ESCAPE)) {
    html += esc(s.slice(last, m.index)) + mk("\\") + esc(m[1]);
    last = m.index + 2;
  }
  return html + esc(s.slice(last));
};

const decodeName = (u: string) => {
  const name = u.replace(/^<|>$/g, "");
  try {
    return decodeURIComponent(name);
  } catch {
    return name;
  }
};
/** The names written into a text (pictures and file links), decoded; `names_in` (articles.rs) knows them all, and more. */
export function namesIn(text: string): Set<string> {
  const out = new Set<string>();
  for (const [address, row] of addressesIn(text)) {
    out.add(decodeName(address));
    if (row) out.add(decodeName(cellRead(address)));
  }
  return out;
}
/** An attachment's name as written in a link (articles.rs `encode_name`, Attach.swift): what would end the address, or be a
 * cell's, code's or an escape's. */
export const encodeName = (n: string) => n.replace(/[%\s()#?<>|\\`]/g, (c) => (c < "\x80" ? `%${c.charCodeAt(0).toString(16).toUpperCase().padStart(2, "0")}` : encodeURIComponent(c)));

// ---------- what was drawn ----------
// The branches below say what they took each piece of the text for while `recorded` runs (scripts/editor-parity.mjs holds
// it against what the native editor's parser finds in the same text); otherwise `rec` is null and nothing is made.

type Span = [number, number];
/** `of`: a block of lines, a line (its parts come from more than one branch), a table's cell or an inline construct.
 * Offsets are in the whole text. The rest is what it means (a level, a target, a colour …). */
export type Drawn = { of: "block" | "line" | "cell" | "inline"; line: number; kind?: string; range?: Span; content?: Span; marks?: Span[]; [meaning: string]: unknown };
let rec: { take: (d: Drawn) => void; line: number; at: number } | null = null;
/** Runs `draw` (a drawDoc) and gives what its branches took. */
export function recorded(draw: () => void): Drawn[] {
  const out: Drawn[] = [];
  rec = { take: (d) => out.push(d), line: 0, at: 0 };
  try {
    draw();
  } finally {
    rec = null;
  }
  return out;
}
/** `len` at `a` in the line being drawn; its first `open` and last `close` are marks. */
function took(kind: string, a: number, len: number, open: number, close: number, more?: object) {
  const { line, at, take } = rec!;
  const [s, e] = [at + a, at + a + len];
  take({ of: "inline", line, kind, range: [s, e], content: [s + open, e - close], marks: [...(open ? [[s, s + open] as Span] : []), ...(close ? [[e - close, e] as Span] : [])], ...more });
}
/** The backslashes in `s` (at `at` in the text) that escape what follows. */
const escapesIn = (s: string, at: number, cell: boolean): Span[] => [...s.matchAll(cell ? CELL_ESCAPE : ESCAPE)].map((x) => [at + x.index, at + x.index + 1]);
/** Of the line being drawn: its own marks, and where its words are. */
function tookLine(kind: string | undefined, marks: Span[], content?: Span, more?: object) {
  const { line, at, take } = rec!;
  const abs = ([a, b]: Span): Span => [at + a, at + b];
  take({ of: "line", line, ...(kind ? { kind } : {}), marks: marks.map(abs), ...(content ? { content: abs(content) } : {}), ...more });
}

// ---------- inline ----------

type St = { b?: boolean; i?: boolean; s?: boolean; u?: boolean; hl?: string | null; link?: boolean };
const cls = (st: St, base = "") =>
  [base, st.b && "b", st.i && "i", st.s && "s", st.u && "u", st.hl !== undefined && `hl hl-${st.hl ?? "def"}`, st.link && "lk"].filter(Boolean).join(" ");
const txt = (st: St, t: string, html = esc(t)) => (t ? `<span${cls(st) ? ` class="${cls(st)}"` : ""}>${html}</span>` : "");

/** One inline construct with its marks. */
const fx = (html: string) => `<span class="fx">${html}</span>`;

/** `at`: where `text` starts in its line `cuts`: in a table's cell, all of its units in that line
 * (`cellCuts`). */
function inline(text: string, look: Look, st: St = {}, at = 0, cuts?: Cut[]): string {
  const cell = !!cuts;
  const read = (t: string, from: number) => (cuts ? cellHtml(t, from, cutsIn(cuts, from, from + t.length)) : esc(t));
  const plain = (t: string, from: number) => txt(st, t, read(t, from));
  // what is shown as written (code, an address …): no breaks in it; words whose escapes are their own (a name's, a file's)
  const source = (t: string, from: number) => (cuts ? cellHtml(t, from, cutsIn(cuts, from, from + t.length).filter((c) => c[1] - c[0] === 1)) : esc(t));
  const named = (t: string, from: number) => (cuts ? cellHtml(t, from, cutsIn(cuts, from, from + t.length).filter((c) => c[1] - c[0] > 1), escMarks) : escMarks(t));
  const src = (cls: string, t: string, from: number) => (t ? `<span class="${cls}">${source(t, from)}</span>` : "");
  const address = (t: string) => (cell ? cellRead(t) : t);
  let out = "";
  let last = 0;
  for (const f of scan(text, cell)) {
    if (f.a > last) out += plain(text.slice(last, f.a), at + last);
    last = f.b;
    const all = text.slice(f.a, f.b);
    const words = text.slice(f.s, f.e);
    const a = at + f.a;
    const len = all.length;
    /** How long its marks are, before and after the words. */
    const open = f.s - f.a, close = f.b - f.e;
    const sub = (s2: St) => inline(words, look, s2, at + f.s, cuts);
    /** Marks around words that are read again. */
    const around = (kind: string, s2: St, more?: object) => {
      if (rec) took(kind, a, len, open, close, more);
      out += fx(mk(all.slice(0, open)) + sub(s2) + mk(text.slice(f.e, f.b)));
    };
    switch (f.k) {
      case "escape": {
        // (one its cell reads as its own isn't a mark: the cell's marks never show)
        const own = !!cuts && cutsIn(cuts, a, a + 1).length > 0;
        if (rec && !own) took("escape", a, 2, 1, 0);
        out += own ? plain(all, a) : fx(mk("\\") + txt(st, all[1]));
        break;
      }
      case "code":
        if (rec) took("code", a, len, open, close);
        out += fx(mk(all.slice(0, open)) + src(cls(st, "cd"), words, at + f.s) + mk(all.slice(0, open)));
        break;
      case "math": {
        const html = look.math(words, false);
        if (rec && html) took("math", a, len, 1, 1, { marks: [[rec.at + a, rec.at + a + len]] });
        out += html ? fx(src("msrc", all, a) + pv(html, 'class="mrender" data-src="inline"')) : plain(all, a);
        break;
      }
      case "image": {
        const name = decodeName(address(text.slice(f.e + 2, f.to)));
        const pic = look.image(name);
        if (rec) took("image", a, len, open, close, { name, marks: pic ? [[rec.at + a, rec.at + a + len]] : [] });
        out += pic ? fx(src("mk imgsrc", all, a) + pv(`<img src="${esc(pic)}" alt="${esc(words)}" draggable="false">`, 'class="img-inline"')) : src(look.file(name) ? "plainsrc" : "missing", all, a);
        break;
      }
      case "wiki": {
        const [target, alias, raw] = wikiParts(words, cell);
        const t = look.thing(target.trim());
        const dead = t === null ? " dead" : "";
        if (rec && alias !== undefined) took("wiki", a, len, 3 + raw.length, 2, { target: target.trim(), alias });
        if (alias !== undefined) out += fx(mk("[[") + src("mk url", `${raw}|`, a + 2) + `<span class="${cls(st, `pm-lkw${dead}`)}" data-link="${esc(target.trim())}">${read(alias, a + 3 + raw.length)}</span>` + mk("]]"));
        else {
          // the module's name is a mark; the sticker draws in front of the name
          const { module } = targetOf(target);
          const label = module === "articles" ? "" : (KINDS.find(([k]) => k === module)?.[1] ?? "");
          const head = label && raw.startsWith(`${label}/`) ? label.length + 1 : 0;
          const mark = look.sticker(module);
          if (rec) took("wiki", a, len, 2 + head, 2, { target: target.trim(), escapes: escapesIn(raw.slice(head), rec.at + a + 2 + head, cell) });
          // a note is written as its time: its opening words show on hover
          const hint = t && t.module === "notes" && t.title ? ` title="${esc(t.title)}"` : "";
          out += fx(mk(`[[${raw.slice(0, head)}`) + `<span class="${cls(st, `pm-lk${dead}`)}" data-link="${esc(target.trim())}"${hint}>${mark ? pv(mark, 'class="pm-lk-mk"') : ""}${named(raw.slice(head), a + 2 + head)}</span>` + mk("]]"));
        }
        break;
      }
      case "footnote":
        if (rec) took("footnote", a, len, 2, 1, { id: words });
        out += fx(`<sup class="fn">${mk("[^")}${source(words, a + 2)}${mk("]")}</sup>`);
        break;
      case "link": {
        const href = address(text.slice(f.e + 2, f.to));
        const name = decodeName(href);
        const own = look.file(name) || look.image(name);
        if (rec) {
          const escapes = own ? escapesIn(words, rec.at + a + 1, cell) : [];
          took(own ? "attachment" : "link", a, len, 1, close, { ...(own ? { name } : { href }), ...(escapes.length ? { escapes } : {}) });
        }
        // the address and its title
        const tail = src("mk url", text.slice(f.e, f.b), at + f.e);
        if (own) out += fx(mk("[") + `<span class="${cls(st, "att")}" data-file="${esc(name)}">${pv("📎 ", 'class="att-ico"')}${named(words, a + 1)}</span>` + tail);
        else out += fx(mk("[") + `<span class="${cls({ ...st, link: true })}" data-href="${esc(href)}">${sub({ ...st, link: true })}</span>` + tail);
        break;
      }
      case "bold":
        around("bold", { ...st, b: true });
        break;
      case "strike":
        around("strike", { ...st, s: true });
        break;
      case "highlight": {
        const tint = open > 2 ? (HIGHLIGHTS[all.slice(2, 4)] ?? null) : null;
        around("highlight", { ...st, hl: tint }, tint ? { tint } : {});
        break;
      }
      case "italic":
        around("italic", { ...st, i: true });
        break;
      case "underline":
        around("underline", { ...st, u: true });
        break;
      case "autolink":
        if (rec) took("autolink", a, len, 1, 1, { href: words });
        out += fx(mk("<") + `<span class="${cls({ ...st, link: true })}" data-href="${esc(words)}">${source(words, a + 1)}</span>` + mk(">"));
        break;
      case "icon": {
        const icon = iconHtml(words);
        if (rec && icon) took("icon", a, len, 0, 0, { name: words });
        out += icon ?? plain(all, a);
        break;
      }
      case "tag": {
        const tag = words.replace(/\/+$/, "");
        // not inside a link's label: `[Report #1.pdf](…)` is words (tags.rs)
        const is = !st.link && tag && !tag.startsWith("/") && !tag.includes("//") && [...tag].length <= 50;
        if (rec && is) took("tag", a, len, 0, 0, { name: tag });
        out += is ? `<span class="pm-hashtag" data-tags="articles" data-tag="${esc(tag)}"><span class="pm-hash">#</span>${read(words, a + 1)}</span>` : plain(all, a);
        break;
      }
      case "url": {
        const url = all.replace(/[.,;:!?)\]]+$/, "");
        if (rec) took("url", a, url.length, 0, 0, { href: url });
        out += `<span class="${cls({ ...st, link: true })}" data-href="${esc(url)}">${source(url, a)}</span>` + plain(all.slice(url.length), a + url.length);
      }
    }
  }
  return out + plain(text.slice(last), at + last);
}

// ---------- blocks ----------

/** `open`: a fence nothing closes (its last line is code). */
type Block = { kind: "fence" | "math" | "table" | "quote"; from: number; to: number; lang?: string; open?: boolean; callout?: string; fold?: boolean };

/** The lines inside code and math blocks. */
const fencedLines = (bs: Block[]) => new Set<number>(bs.filter((b) => b.kind === "fence" || b.kind === "math").flatMap((b) => Array.from({ length: b.to - b.from + 1 }, (_, k) => b.from + k)));

/** A fence's code. */
export const codeOf = (lines: string[], b: Block) => lines.slice(b.from + 1, b.open ? b.to + 1 : b.to).join("\n");

/** Code fences, $$ blocks, tables and quotes (callouts) as line ranges, inclusive. */
export function blocks(lines: string[]): Block[] {
  const out: Block[] = [];
  for (let i = 0; i < lines.length; i++) {
    const f = FENCE.exec(lines[i]);
    if (f) {
      const mark = f[2];
      let j = i + 1;
      while (j < lines.length && !(lines[j].trim().startsWith(mark[0].repeat(mark.length)) && lines[j].trim().replace(new RegExp(`^\\${mark[0]}+`), "") === "")) j++;
      out.push({ kind: "fence", from: i, to: Math.min(j, lines.length - 1), lang: (f[3] ?? "").toLowerCase(), ...(j < lines.length ? {} : { open: true }) });
      i = j;
      continue;
    }
    if (lines[i].trim() === "$$" || (lines[i].trim().startsWith("$$") && !lines[i].trim().endsWith("$$"))) {
      let j = i + 1;
      while (j < lines.length && !lines[j].trim().endsWith("$$")) j++;
      if (j < lines.length) {
        out.push({ kind: "math", from: i, to: j });
        i = j;
        continue;
      }
    }
    if (/^\s*\$\$.+\$\$\s*$/.test(lines[i])) {
      out.push({ kind: "math", from: i, to: i });
      continue;
    }
    if (/^\s*\|/.test(lines[i]) && i + 1 < lines.length && TABLE_SEP.test(lines[i + 1])) {
      let j = i + 2;
      while (j < lines.length && /^\s*\|/.test(lines[j])) j++;
      out.push({ kind: "table", from: i, to: j - 1 });
      i = j - 1;
      continue;
    }
    if (QUOTE.test(lines[i])) {
      let j = i;
      while (j + 1 < lines.length && QUOTE.test(lines[j + 1])) j++;
      const c = CALLOUT.exec(QUOTE.exec(lines[i])![2]);
      out.push({ kind: "quote", from: i, to: j, callout: c?.[1].toLowerCase(), fold: c?.[2] === "-" });
      i = j;
    }
  }
  return out;
}

/** Where the code opening with the backticks at `i` ends (as many of them close it), or those backticks do when nothing
 * closes it. In a table an escaped one is only a backtick: it opens and closes nothing (CellText.swift reads them the same). */
function codeEnd(line: string, i: number): number {
  let open = i;
  while (line[open] === "`") open++;
  for (let k = open; k < line.length; ) {
    if (line[k] === "\\") k += 2;
    else if (line[k] !== "`") k++;
    else {
      const from = k;
      while (line[k] === "`") k++;
      if (from > open && k - from === open - i) return k;
    }
  }
  return open;
}

/** A table row's cells as [start, end) offsets in the line (between the pipes). */
function cells(line: string): [number, number][] {
  const out: [number, number][] = [];
  let start = line.indexOf("|") + 1;
  if (start === 0) return out;
  for (let i = start; i < line.length; i++) {
    if (line[i] === "`") {
      i = codeEnd(line, i) - 1;
      continue;
    }
    if (line[i] === "\\") {
      i++;
      continue;
    }
    if (line[i] === "|") {
      out.push([start, i]);
      start = i + 1;
    }
  }
  if (line.slice(start).trim()) out.push([start, line.length]);
  return out;
}

// ---------- tables ----------
// A table is drawn as Bear does (articles.css): a frame, the head row shaded, every other row tinted, lines between the
// cells. Its marks never show: each row is a line drawn as a row of cells; a cell holds its words and, in front of them,
// its pipe with the spaces around it as a unit of no size (the last cell the closing one too); the rule line under the
// head isn't drawn. A `\|` in a cell is a pipe, its `\` a unit too. The columns' widths are in the row's own style.
// Widths: a rule cell of exactly `---` is an auto column (its widest cell, 3–24em); more dashes are a width set by hand,
// half an em each (the native editor writes it as a line is dragged).

/** A rule cell: its alignment (from the colons) and its width set by hand in em (null: auto). */
type TableCol = { align: "left" | "center" | "right" | null; w: number | null };

/** The columns a table's rule line writes. */
function tableCols(sep: string): TableCol[] {
  return (sep.match(/:?-+:?/g) ?? []).map((t) => {
    const dashes = (t.match(/-/g) ?? []).length;
    const l = t.startsWith(":");
    const r = t.endsWith(":") && t.length > 1;
    return { align: l && r ? "center" : r ? "right" : l ? "left" : null, w: dashes > 3 ? dashes / 2 : null };
  });
}
/** A table row's cells: [start, end) between the pipes, and [from, to) the words as drawn (the spaces around them go
 * with the pipes; a cell of spaces only keeps them). */
export function cellSpans(line: string): { s: number; e: number; from: number; to: number }[] {
  return cells(line).map(([s, e]) => {
    const t = line.slice(s, e);
    if (!t.trim()) return { s, e, from: s, to: e };
    return { s, e, from: s + (t.length - t.trimStart().length), to: e - (t.length - t.trimEnd().length) };
  });
}

/** A cell's hard breaks, as source offsets; code spans and footnotes keep their literal text. */
export function cellBreaks(raw: string): [number, number][] {
  const out: [number, number][] = [];
  let shut = -1; // where the first `]` or white space after a `[^` is
  for (let i = 0; i < raw.length; ) {
    const n = breakAt(raw, i);
    if (n) out.push([i, i + n]);
    if (raw.startsWith("[^", i)) {
      if (shut < i + 2) for (shut = i + 2; shut < raw.length && !/[\]\s]/.test(raw[shut]); ) shut++;
      i = shut > i + 2 && raw[shut] === "]" ? shut + 1 : i + 1;
    } else i = n ? i + n : raw[i] === "`" ? codeEnd(raw, i) : i + (raw[i] === "\\" && "\\`".includes(raw[i + 1]) ? 2 : 1);
  }
  return out;
}

/** The units in a cell's source: a break, or one backslash the cell reads as its own: of those before a pipe or a backtick
 * two are one, an odd one makes it plain (CellText.swift). */
type Cut = [number, number];
function cellCuts(raw: string): Cut[] {
  const slashes = [...raw.matchAll(/(\\+)([|`])?/g)].flatMap((m) => Array.from({ length: m[2] ? Math.ceil(m[1].length / 2) : 0 }, (_, k): Cut => [m.index + k * 2, m.index + k * 2 + 1]));
  return slashes.length ? [...cellBreaks(raw), ...slashes].sort((a, b) => a[0] - b[0]) : cellBreaks(raw);
}
/** Those of `cuts` in [a, b). */
function cutsIn(cuts: Cut[], a: number, b: number): Cut[] {
  let lo = 0, hi = cuts.length;
  while (lo < hi) {
    const m = (lo + hi) >> 1;
    if (cuts[m][0] < a) lo = m + 1;
    else hi = m;
  }
  let end = lo;
  while (end < cuts.length && cuts[end][1] <= b) end++;
  return end > lo ? cuts.slice(lo, end) : [];
}
/** Keep the source in fixed units, and the visual break (even at the end of a cell) out of serialization. */
function cellHtml(raw: string, at: number, cuts: Cut[], draw = esc): string {
  let html = "";
  let from = 0;
  for (const [start, end] of cuts) {
    const a = start - at, b = end - at;
    html += draw(raw.slice(from, a)) + (b - a === 1 ? unit("\\") : `<span class="tbr" contenteditable="false"><span class="tp">${esc(raw.slice(a, b))}</span><span data-pv><br>&#8203;</span></span>`);
    from = b;
  }
  return html + draw(raw.slice(from));
}

/** A cell's words as they read (the marks and addresses gone), for its width. */
const cellWords = (t: string) =>
  replaceLinks(
    t
      .replace(/\\\|/g, "|")
      .replace(/\$(?=\S)([^$\n]*?\S)\$/g, (_, x: string) => x.replace(/\\[a-z]+|[{}^_]/gi, "").trim() + "  ")
      .replace(/\[\[((?:\\[!-/:-@[-`{-~]|[^\]])*)(\]\]|\]|$)/g, (all, x: string, end: string) => (end === "]]" ? x.replace(/^[^|]*\|/, "") : all)),
    (words, picture) => (picture ? "　".repeat(8) : words),
  )
    // (an escaped letter out of the marks' way until they are gone)
    .replace(ESCAPE, (_, c: string) => String.fromCharCode(0xe000 + c.charCodeAt(0)))
    .replace(/<(https?:\/\/[^<>\s]+)>/g, "$1")
    .replace(/(\*\*|__|~~|==[🟢🔴🔵🟡🟣]?|`+)/gu, "")
    .replace(/(^|\s)[*_~]|[*_~](\s|$)/g, "$1$2")
    .replace(/[\ue000-\ue07f]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0xe000));
/** How wide the letters are, counted: CJK about 1em, the rest about half. */
const countWide = (s: string) => [...s].reduce((n, c) => n + (/[ᄀ-￿]/.test(c) ? 1.05 : 0.6), 0);
const em = (n: number) => `${Math.round(n * 100) / 100}em`;
/** How wide a cell reads (em): its words, its inline code in its own (articles.css .cd: mono at 0.86em, 0.25em each side). */
function cellEm(raw: string, bold: boolean): number {
  const rows: string[] = [];
  let from = 0;
  for (const [a, b] of cellBreaks(raw)) {
    rows.push(raw.slice(from, a));
    from = b;
  }
  rows.push(raw.slice(from));
  const code = rows.map(() => 0);
  const rest = rows.map((row, i) => replaceCode(row, (x) => {
    code[i] += countWide(cellRead(x)) * 0.86 + 0.5;
    return " ";
  })).join("\n");
  return cellWords(rest).split("\n").reduce((most, line, i) => {
    const t = line.trim();
    const width = (code[i] ?? 0) + countWide(t) * (bold ? 1.06 : 1);
    return Math.max(most, width);
  }, 0);
}
/** A cell's room around its words (articles.css .td: 0.8em each side), a bit more for the line between. */
const CELL_PAD = 1.7;

type TableLook = { n: number; head: number; last: number; style: string };
function tableLook(lines: string[], b: Block): TableLook {
  const rows = lines.slice(b.from, b.to + 1);
  const cols = tableCols(rows[1] ?? "");
  const spans = rows.map((r, i) => (i === 1 ? [] : cellSpans(r)));
  const n = Math.max(1, cols.length, ...spans.map((s) => s.length));
  const widths = Array.from({ length: n }, (_, c) => {
    const set = cols[c]?.w;
    if (set != null) return set;
    let most = 0;
    spans.forEach((s, i) => {
      if (!s[c]) return;
      most = Math.max(most, cellEm(rows[i].slice(s[c].from, s[c].to), i === 0));
    });
    return Math.min(24, Math.max(3, most + CELL_PAD));
  });
  const aligns = Array.from({ length: n }, (_, c) => cols[c]?.align ?? null);
  const style = [...widths.map((w, c) => `--w${c}:${em(w)}`), ...aligns.flatMap((a, c) => (a ? [`--a${c}:${a}`] : []))].join(";");
  return { n, head: b.from, last: b.to === b.from + 1 ? b.from : b.to, style };
}

const unit = (text: string) => (text ? `<span class="tp" contenteditable="false">${esc(text)}</span>` : "");

/** One row of a table (not its rule line). */
function tableRow(l: string, i: number, t: TableLook, look: Look): string {
  const spans = cellSpans(l);
  let html = "";
  let at = 0;
  const td = (c: number, inner: string, cls = "td", attrs = "") => `<span class="${cls}"${attrs} style="width:var(--w${c});text-align:var(--a${c},start)">${inner}</span>`;
  if (!spans.length) html = td(0, unit(l));
  spans.forEach((sp, c) => {
    const raw = l.slice(sp.from, sp.to);
    const cuts = cellCuts(raw).map(([a, b]): Cut => [sp.from + a, sp.from + b]);
    let inner = unit(l.slice(at, sp.from)) + inline(raw, look, {}, sp.from, cuts);
    at = sp.to;
    if (rec) rec.take({ of: "cell", line: i, kind: "cell", range: [rec.at + sp.s, rec.at + sp.e], content: [rec.at + sp.from, rec.at + sp.to], html: inner });
    if (c === spans.length - 1) inner += unit(l.slice(at));
    html += td(c, inner);
  });
  for (let c = Math.max(1, spans.length); c < t.n; c++) html += td(c, "", "td tdx", ' contenteditable="false"');
  const body = i - t.head - 2;
  return `<div class="ln tr${i === t.head ? " th" : ""}${i === t.last ? " tlast" : ""}${body >= 0 && body % 2 ? " tz" : ""}" style="${t.style}">${html}</div>`;
}

/** Bear's mark that a line is folded, at a heading's or list item's end (articles.rs `without_fold`). */
const FOLD_MARK = /\s*(?<!\\)<!--\s*\{"fold":true\}\s*-->\s*$/;

/** The folds Bear's marks ask for (the native editor opens with them shut; editor-parity.mjs asks). */
export function markedFolds(text: string): Set<string> {
  const out = new Set<string>();
  if (!text.includes("<!--")) return out;
  const lines = text.split("\n");
  const bs = blocks(lines);
  const fenced = fencedLines(bs);
  lines.forEach((l, i) => {
    if (FOLD_MARK.test(l) && !fenced.has(i) && foldRange(lines, i, fenced, bs)) out.add(foldKey(lines, i));
  });
  return out;
}

/** The fold key of a line: its text and how many lines with the same text came before. */
export function foldKey(lines: string[], i: number): string {
  let n = 0;
  for (let j = 0; j < i; j++) if (lines[j] === lines[i]) n++;
  return `${n}:${lines[i]}`;
}

const indentOf = (l: string) => l.replace(/\t/g, "    ").match(/^ */)![0].length;

/** Which lines a fold at line `i` hides (a heading: up to the next heading as big; a list item: its deeper lines, a block
 * that starts among them whole). */
function foldRange(lines: string[], i: number, fenced: Set<number>, bs?: Block[]): [number, number] | null {
  const h = HEADING.exec(lines[i]);
  if (h && !fenced.has(i)) {
    let j = i + 1;
    while (j < lines.length && !(fenced.has(j) ? false : (HEADING.exec(lines[j])?.[1].length ?? 7) <= h[1].length)) j++;
    return j > i + 1 ? [i + 1, j - 1] : null;
  }
  if (!fenced.has(i) && LIST.test(lines[i]) && !RULE.test(lines[i])) {
    const base = indentOf(lines[i]);
    let j = i + 1;
    let last = i;
    while (j < lines.length && (lines[j].trim() === "" || indentOf(lines[j]) > base)) {
      if (lines[j].trim()) last = j = (bs ??= blocks(lines)).find((b) => b.from === j)?.to ?? j;
      j++;
    }
    return last > i ? [i + 1, last] : null;
  }
  return null;
}

/** `margin`: a heading's marks go into the left margin as its level (not inside a quote). `at`: where `line` starts in its
 * line of text. */
function lineHtml(line: string, look: Look, margin = false, at = 0): { cls: string; html: string; style?: string } {
  let m: RegExpExecArray | null;
  if ((m = HEADING.exec(line))) {
    const n = m[1].length;
    const words = at + n + m[2].length;
    if (rec) tookLine("heading", [[at, words]], [words, at + line.length], { level: n });
    const marks = margin ? `<span class="hg" contenteditable="false" data-level="${n}"><span class="hg-src">${esc(m[1] + m[2])}</span></span>` : mk(m[1] + m[2], "hm");
    return { cls: `h h${n}`, html: marks + (m[3] ? inline(m[3], look, {}, at + m[1].length + m[2].length) : margin ? "<br>" : "") };
  }
  if (RULE.test(line)) {
    if (rec) tookLine("rule", [[at, at + line.length]]);
    return { cls: "hr", html: mk(line) };
  }
  if ((m = FOOTDEF.exec(line))) {
    if (rec) tookLine("footnoteDef", [[at, at + m[1].length]], [at + m[1].length + m[2].length, at + line.length], { id: m[1].slice(2, -2) });
    return { cls: "fndef", html: mk(m[1]) + esc(m[2]) + inline(m[3], look, {}, at + m[1].length + m[2].length) };
  }
  if ((m = EMBED_ONLY.exec(line)) && targetOf(wikiParts(m[1])[0]).module === "notes") {
    const target = wikiParts(m[1])[0].trim();
    if (rec) tookLine("embed", [[at, at + line.length]], undefined, { target });
    return { cls: "embline", html: span("mk embsrc", line) + pv(noteCardHtml(look.thing(target), look.sticker), `class="emb" data-emb="${esc(target)}"`, "div") };
  }
  const only = imageOnly(line);
  if (only) {
    const name = decodeName(only[1]);
    const src = look.image(name);
    if (src) {
      if (rec) tookLine("image", [[at, at + line.length]], undefined, { alt: only[0], name });
      return { cls: "imgline", html: span("mk imgsrc", line) + pv(`<img src="${esc(src)}" alt="${esc(only[0])}" draggable="false">`, 'class="img"') };
    }
  }
  if ((m = LIST.exec(line))) {
    const level = Math.floor(indentOf(line) / 2);
    const ordered = /\d/.test(m[2]);
    const hang = level * 1.5 + (m[4] ? 1.5 : ordered ? 1.6 + Math.max(0, m[2].length - 2) * 0.5 : 1.2);
    const ind = m[1] ? `<span class="ind" style="width:${level * 1.5}em">${esc(m[1])}</span>` : "";
    const marker = m[4] ? `<span class="bul-hide">${esc(m[2] + m[3])}</span>` : ordered ? span("num", m[2] + m[3]) : `<span class="bul">${esc(m[2])}</span>${esc(m[3])}`;
    const box = m[4]
      ? span("mk task-src", m[4]) + pv(`<span class="box${/x/i.test(m[4]) ? " on" : ""}"></span>`, `class="task" data-task="1" role="checkbox" aria-checked="${/x/i.test(m[4])}"`)
      : "";
    const done = m[4] && /x/i.test(m[4]);
    if (rec) {
      const words = at + line.length - m[5].length;
      const more = { indent: m[1].length, level, marker: m[2], ...(ordered ? { number: parseInt(m[2]) } : {}), ...(m[4] ? { done: !!done } : {}) };
      tookLine("list", [[at + m[1].length, words]], [words, at + line.length], more);
    }
    return { cls: `li${done ? " done" : ""}`, style: `--hang:${hang}em`, html: ind + marker + box + inline(m[5], look, {}, at + line.length - m[5].length) };
  }
  if (rec) tookLine("paragraph", [], [at, at + line.length]);
  return { cls: "p", html: inline(line, look, {}, at) };
}

/** A blank line (white space it holds is still the text's). */
const gap = (l: string) => `<div class="ln gap">${esc(l) || "<br>"}</div>`;

/** The whole text, one HTML string per line. */
export function drawDoc(text: string, look: Look): string[] {
  const lines = text.split("\n");
  const startOf: number[] = [];
  for (let i = 0, p = 0; i < lines.length; p += lines[i].length + 1, i++) startOf.push(p);
  const bs = blocks(lines);
  const blockOf = new Map<number, Block>();
  for (const b of bs) for (let i = b.from; i <= b.to; i++) blockOf.set(i, b);
  // a block's source, rendering and widths once per block
  const per = new Map<Block, { code?: string; hl?: string[] | null; math?: string; html?: string | null; table?: TableLook }>();
  const of = (b: Block) => per.get(b) ?? (per.set(b, {}), per.get(b)!);
  if (rec) for (const b of bs) {
    const kind = b.kind === "table" ? { cols: tableCols(lines[b.from + 1]) } : b.kind === "fence" ? { lang: b.lang } : b.kind === "quote" && b.callout ? { callout: b.callout, folded: !!b.fold } : {};
    rec.take({ of: "block", line: b.from, kind: b.kind, range: [startOf[b.from], startOf[b.to] + lines[b.to].length], ...kind });
  }
  if (rec) {
    const fenced = fencedLines(bs);
    lines.forEach((_, i) => {
      const r = foldRange(lines, i, fenced, bs);
      if (r) rec!.take({ of: "line", line: i, folds: [startOf[r[0]], startOf[r[1]] + lines[r[1]].length] });
    });
  }
  const out: string[] = [];
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    const b = blockOf.get(i);
    if (rec) [rec.line, rec.at] = [i, startOf[i]];
    if (b?.kind === "fence") {
      const edge = i === b.from || (i === b.to && !b.open);
      if (rec) tookLine(edge ? "fence" : "code", edge ? [[0, l.length]] : [], edge ? undefined : [0, l.length]);
      const c = of(b);
      const code = (c.code ??= codeOf(lines, b));
      if (b.lang === "mermaid") {
        if (i === b.from) {
          const r = look.mermaid(code);
          const body = r && "svg" in r ? r.svg : r ? `<span class="pv-err">${esc(r.error)}</span>` : `<span class="pv-wait">正在画图…</span>`;
          out.push(`<div class="ln mm">${span("srchid", l)}${pv(body, `class="diagram"`, "div")}</div>`);
        } else out.push(`<div class="ln srcline">${esc(l) || "<br>"}</div>`);
        continue;
      }
      if (edge) {
        out.push(`<div class="ln fence${i === b.from ? " top" : " bottom"}">${mk(l) || "<br>"}</div>`);
        continue;
      }
      const hl = c.hl === undefined ? (c.hl = look.code(code, b.lang ?? "")) : c.hl;
      const html = hl?.[i - b.from - 1] ?? esc(l);
      out.push(`<div class="ln code">${html || "<br>"}</div>`);
      continue;
    }
    if (b?.kind === "math") {
      if (rec) tookLine("math", []);
      const c = of(b);
      const src = (c.math ??= lines.slice(b.from, b.to + 1).join("\n").trim().replace(/^\$\$|\$\$/g, ""));
      const html = c.html === undefined ? (c.html = look.math(src, true)) : c.html;
      if (i === b.from) out.push(`<div class="ln mm">${span("srchid", l)}${pv(html ?? `<span class="pv-err">${esc(src)}</span>`, 'class="formula"', "div")}</div>`);
      else out.push(`<div class="ln srcline">${esc(l) || "<br>"}</div>`);
      continue;
    }
    if (b?.kind === "table") {
      const t = (of(b).table ??= tableLook(lines, b));
      if (rec) tookLine(i === b.from + 1 ? "tableRule" : "tableRow", [], undefined, i === b.from + 1 ? {} : { head: i === b.from });
      out.push(i === b.from + 1 ? `<div class="ln tsep">${unit(l)}</div>` : tableRow(l, i, t, look));
      continue;
    }
    if (b?.kind === "quote") {
      const q = QUOTE.exec(l)!;
      const c = b.callout ? CALLOUTS[b.callout] : null;
      const tint = c ? ` co co-${c.tint}` : "";
      // a callout's first line with nothing after `[!TIP]` is only its mark: it is not drawn and the icon heads the next
      // line (the box starts there)
      const bare = !!c && b.to > b.from && !QUOTE.exec(lines[b.from])![2].replace(CALLOUT, "").trim();
      const first = bare ? b.from + 1 : b.from;
      const edge = `${i === first ? " qtop" : ""}${i === b.to ? " qbottom" : ""}`;
      const head = c && i === first ? calloutHead(c) : "";
      if (rec) tookLine(undefined, [[0, q[1].length]]);
      if (c && i === b.from) {
        const cm = CALLOUT.exec(q[2])!;
        const words = q[1].length + cm[0].length;
        if (rec) tookLine("paragraph", [[q[1].length, words]], [words, l.length]);
        out.push(`<div class="ln q${tint}${bare ? " cohid" : edge}">${mk(q[1])}${mk(cm[0], "comark")}${head}${inline(q[2].slice(cm[0].length), look, {}, q[1].length + cm[0].length)}</div>`);
        continue;
      }
      if (!q[2].trim()) {
        if (rec) tookLine("blank", []);
        out.push(`<div class="ln q${tint}${edge}">${mk(q[1])}${head}${esc(q[2])}</div>`);
        continue;
      }
      const { cls: c2, html, style } = lineHtml(q[2], look, false, q[1].length);
      out.push(`<div class="ln q ${c2}${tint}${edge}"${style ? ` style="${style}"` : ""}>${mk(q[1])}${head}${html}</div>`);
      continue;
    }
    if (!l.trim()) {
      if (rec) tookLine("blank", []);
      out.push(gap(l));
      continue;
    }
    const fm = FOLD_MARK.exec(l);
    if (rec && fm) tookLine(undefined, [[fm.index, l.length]]);
    const { cls: c2, html, style } = lineHtml(fm ? l.slice(0, fm.index) : l, look, true);
    out.push(`<div class="ln ${c2}"${style ? ` style="${style}"` : ""}>${html}${fm ? mk(fm[0], "foldmk") : ""}</div>`);
  }
  return out;
}
