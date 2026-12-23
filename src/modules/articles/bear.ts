// 见字如面's Markdown on LiveText, after Bear: CommonMark plus Bear's own (~underline~, ==highlight== with its colour
// patches 🟢🔴🔵🟡🟣 inside, `> [!NOTE]` callouts, $math$ / $$math$$, ```mermaid, folding), drawn as it will read.
// One div per line (LiveText), the text is the model. Marks show only where the caret is (Bear 2): an inline construct
// (`**b**`, a link, `code`, $math$ …, a `.fx` group) while an end of the selection is in it or right next to it; a block's
// (a quote's `>`, a code fence, a rule) while the caret is in that block; a table's never (see「tables」). Elsewhere they are hidden and a few are drawn as what they mean instead:
// a task's `- [ ]` is a checkbox, a picture's `![](…)` the picture, a formula / diagram its rendering, a link's
// address hidden. A backslash before ASCII punctuation is a mark too (CommonMark): what follows it is only itself (`\*`,
// `\#号`, `1\. `); in code, formulas and addresses it is a letter. Rendered bits are `data-pv` (editable.ts: they count for nothing in the text) and
// contenteditable=false; clicking one puts the caret into its source (Editor.tsx).
// A heading's `#` marks (after Bear 2) sit in the left margin as one unit the caret steps over, drawn as the level
// (lines and its number) on every line, the caret's too; ⌫ right after it takes it whole (the line is text again).
// Folding (headings, list items with children) is the page's state, keyed by the line's text and its occurrence; Bear's
// mark that a line is folded (`<!-- {"fold":true} -->` at its end, brought by 搬家) opens it shut, the mark drawn as a mark.
// 柚子链接 (shared/links): `[[目标]]` the module's sticker and the name, `[[目标|字]]` the words as a Pomelo link, a line that
// is only `![[念念不忘/…]]` the note as a small card (its source shows above it on the caret's line).
import { showGroups } from "@/shared/editor/editable";
import { iconHtml } from "@/shared/editor/inlineIcon";
import { nextMarker } from "@/shared/editor/lists";
import { esc } from "@/shared/editor/markdown";
import type { Flavor, Format, LineKind } from "@/shared/editor/LiveText";
import { KINDS, targetOf, type Thing } from "@/shared/links/links";
import { noteCardHtml } from "@/shared/links/noteHtml";
import { markSvg } from "@/shared/marks";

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
  /** A diagram's SVG once rendered (null: not yet / failed — the Editor draws again when it's ready). */
  mermaid: (src: string) => { svg: string } | { error: string } | null;
  /** Highlighted HTML of a code block, one string per line (null: plain). */
  code: (src: string, lang: string) => string[] | null;
  /** Folded keys (see foldKey). */
  folds: Set<string>;
  /** How wide `text` reads in the body font, in em (a table's auto columns); without it the letters are counted. */
  measure?: (text: string, bold: boolean) => number;
};

// ---------- what the expressions below are made of ----------

/** ASCII punctuation: what a backslash can escape. */
const PUNCT = String.raw`[!-/:-@\[-\x60{-~]`;
/** One step through words: an escape, or any one character but `not` and a line's end (a backslash that escapes nothing is
 * only itself). Stepping so, an escaped mark never closes what is open. */
const step = (not: string, punct = PUNCT, end = String.raw`\n\r\u2028\u2029`) => String.raw`(?:\\${punct}|[^\\${end}${not}]|\\(?!${punct}))`;
const LABEL = `${step("\\]", PUNCT, "")}*`;
/** An address ends at a `)` that closes nothing in it (one level of pairs) or at plain white space (not `\s`: a name an
 * older import wrote with a raw no-break space is one name, as articles.rs `names_in` reads it). */
export const ADDRESS = String.raw`(?:\([^() \t\n]*\)|[^) \t\n])`;
export const TITLE = String.raw`(?:\s+"[^"]*")?`;
/** A cell's line break; a backslash before one is only a backslash (as CellText.swift reads it). */
const BREAK = "<[bB][rR] ?/?>";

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
/** A picture anywhere in a line, its words 1 (print/layout.ts). */
export const PICTURE = new RegExp(String.raw`(?<!(?<!\\)(?:\\\\)*\\)!\[(${LABEL})\]\(${ADDRESS}*${TITLE}\)`, "g");
const IMAGE_ONLY = new RegExp(String.raw`^\s*!\[(${LABEL})\]\((${ADDRESS}+)${TITLE}\)\s*$`);
/** A line that is only a set-in thing: `![[…]]`. */
const EMBED_ONLY = /^\s*!\[\[([^\]\n]+)\]\]\s*$/;
const CALLOUT = /^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]([+-]?)/i;
/** The five callouts: its name (menus, the Word export), its tint and the icon that heads it in the text. */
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
export const HIGHLIGHTS: { patch: string; label: string; tint: string | null }[] = [
  { patch: "", label: "默认", tint: null },
  { patch: "🟢", label: "绿", tint: "mint" },
  { patch: "🔴", label: "红", tint: "pink" },
  { patch: "🔵", label: "蓝", tint: "sky" },
  { patch: "🟡", label: "黄", tint: "yuzu" },
  { patch: "🟣", label: "紫", tint: "grape" },
];

/** A [[link]]'s inside: [target (Bear's \\x escapes undone), alias, the target as written]; the first | not escaped splits. */
function wikiParts(inner: string): [string, string | undefined, string] {
  const raw = WIKI_TARGET.exec(inner)![0];
  return [raw.replace(ESCAPE, "$1"), raw.length === inner.length ? undefined : inner.slice(raw.length + 1), raw];
}
const WIKI_TARGET = new RegExp(`^${step("|", PUNCT, "")}*`);
const ESCAPE = new RegExp(String.raw`\\(${PUNCT})`, "g");
/** Text with each \\x escape's backslash as a mark. */
const escMarks = (s: string) => {
  let html = "", last = 0;
  for (const m of s.matchAll(ESCAPE)) {
    html += esc(s.slice(last, m.index)) + mk("\\") + esc(m[1]);
    last = m.index + 2;
  }
  return html + esc(s.slice(last));
};

export const decodeName = (u: string) => {
  try {
    return decodeURIComponent(u.replace(/^<|>$/g, ""));
  } catch {
    return u;
  }
};
/** A file link's label (articles.rs `file_label`): the name, its [ ] as the full-width ones — a ] would end the label early (the target has the real name). */
export const fileLabel = (n: string) => n.replace(/\[/g, "［").replace(/\]/g, "］");
/** An attachment's name as written in a link (articles.rs `encode_name`). */
export const encodeName = (n: string) => n.replace(/[%\s()#?<>]/g, (c) => ({ "%": "%25", " ": "%20", "(": "%28", ")": "%29", "#": "%23", "?": "%3F", "<": "%3C", ">": "%3E" })[c] ?? encodeURIComponent(c));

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
const escapesIn = (s: string, at: number): Span[] => [...s.matchAll(ESCAPE)].map((x) => [at + x.index, at + x.index + 1]);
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

const URL_RE = /^(?:https?:\/\/|www\.)[^\s<>"'，。；！？、）】」』]+/iu;
/** Backticks open code where none stands before them, an escaped one aside. */
const OPENS = "(?<!(?<!\\\\)(?:\\\\\\\\){0,9}`)(`+)(?!`)";
const CODE_SPAN = `${OPENS}(.+?)(?<!\`)\\1(?!\`)`;
/** In a cell an escaped backtick closes no code either (`codeEnd`, CellText.swift). */
const CELL_CODE = String.raw`${OPENS}((?:\\.|[^\\\x60\n\r\u2028\u2029]|(?!\1(?!\x60))\x60+(?!\x60))+?)\1(?!\x60)`;
const FOOTNOTE_SPAN = /\[\^([^\]\s]+)\]/;
/** \x · code · $math$ · image · [[wiki]] · [^fn] · [text](url) · **b** / __b__ · ~~s~~ · ==hl== · *i* · _i_ · ~u~ · <url> ·
 * :pm-icon: · #tag · url (Inline.swift has the same, in the same order). `cell`: in a table a `<br>` ends a tag. */
const constructs = (cell: boolean) => {
  const punct = cell ? `(?!${BREAK})${PUNCT}` : PUNCT;
  const any = step("", punct), last = step("\\s", punct);
  return new RegExp([
    String.raw`\\${punct}`,
    cell ? CELL_CODE : CODE_SPAN,
    String.raw`\$(?=\S)(${step("$", punct, "\\n")}*?${step("$\\s", punct, "")})\$(?!\d)`,
    String.raw`!\[(${LABEL})\]\((${ADDRESS}*)${TITLE}\)|\[\[([^\]\n]+)\]\]`,
    FOOTNOTE_SPAN.source,
    String.raw`\[(${LABEL})\]\((${ADDRESS}*)${TITLE}\)`,
    String.raw`(\*\*|__)(?=\S)(${any}*?${last})\10|~~(?=\S)(${any}*?${last})~~|==(?=\S)(🟢|🔴|🔵|🟡|🟣)?(${any}*?${last})==`,
    String.raw`\*(?=[^\s*])(${any}*?${step("\\s*", punct)})\*(?!\*)|(?<![\p{L}\p{N}_])_(?=\S)(${any}*?${last})_(?![\p{L}\p{N}_])`,
    String.raw`(?<!~)~(?=[^\s~])(${step("~", punct, "")}*?${step("\\s~", punct, "")})~(?!~)|<(https?:\/\/[^>\s]+)>|:pm-([a-z0-9-]+):`,
    String.raw`(?<=^|\s)#(${cell ? `(?:(?!${BREAK})[^\\s#])+` : "[^\\s#]+"})|(?<![\w/])((?:https?:\/\/|www\.)[^\s<>"'，。；！？、）】」』]+)`,
  ].join("|"), "gu");
};
const INLINE = constructs(false);
const CELL_INLINE = constructs(true);

/** Where the selection's ends are in the line being drawn (offsets in the line); none when the box isn't focused. */
type Ends = readonly number[];
const NO_ENDS: Ends = [];
/** One inline construct with marks, [a, b] in its line: its marks show while an end of the selection is in it or right
 * next to it (Bear 2); elsewhere it reads as what it means. `onCaret` keeps the class right as the caret moves. No
 * offsets in the HTML: typing before it mustn't change how its line is drawn (LiveText keeps a line the browser typed). */
const group = (a: number, b: number, ends: Ends, html: string) => `<span class="fx${ends.some((e) => e >= a && e <= b) ? " on" : ""}">${html}</span>`;

/** `at`: where `text` starts in its line (for the groups' offsets). `cuts`: in a table's cell, all of its units in that line
 * (`cellCuts`). */
function inline(text: string, look: Look, st: St = {}, at = 0, ends: Ends = NO_ENDS, cuts?: Cut[]): string {
  const read = (t: string, from: number) => (cuts ? cellHtml(t, from, cuts) : esc(t));
  const plain = (t: string, from: number) => txt(st, t, read(t, from));
  // what is shown as written (code, an address …): no breaks in it; words whose escapes are their own (a name's, a file's)
  const source = (t: string, from: number) => (cuts ? cellHtml(t, from, cuts.filter((c) => c[1] - c[0] === 1)) : esc(t));
  const named = (t: string, from: number) => (cuts ? cellHtml(t, from, cuts.filter((c) => c[1] - c[0] > 1), escMarks) : escMarks(t));
  const src = (cls: string, t: string, from: number) => (t ? `<span class="${cls}">${source(t, from)}</span>` : "");
  let out = "";
  let last = 0;
  for (const m of text.matchAll(cuts ? CELL_INLINE : INLINE)) {
    out += plain(text.slice(last, m.index), at + last);
    last = m.index + m[0].length;
    const all = m[0];
    const a = at + m.index;
    const fx = (html: string) => group(a, a + all.length, ends, html);
    const sub = (t: string, s2: St, skip: number) => inline(t, look, s2, a + skip, ends, cuts);
    if (all[0] === "\\") {
      // (one its cell reads as its own isn't a mark: the cell's marks never show)
      const own = cuts?.some(([s]) => s === a);
      if (rec && !own) took("escape", a, 2, 1, 0);
      out += own ? plain(all, a) : fx(mk("\\") + txt(st, all[1]));
    } else if (m[1] !== undefined) {
      if (rec) took("code", a, all.length, m[1].length, m[1].length);
      out += fx(mk(m[1]) + src(cls(st, "cd"), m[2], a + m[1].length) + mk(m[1]));
    } else if (m[3] !== undefined) {
      const html = look.math(m[3], false);
      if (rec && html) took("math", a, all.length, 1, 1, { marks: [[rec.at + a, rec.at + a + all.length]] });
      out += html ? fx(src("msrc", all, a) + pv(html, 'class="mrender" data-src="inline"')) : plain(all, a);
    } else if (m[4] !== undefined) {
      const name = decodeName(m[5]);
      const pic = look.image(name);
      if (rec) took("image", a, all.length, 2, all.length - 2 - m[4].length, { name, marks: pic ? [[rec.at + a, rec.at + a + all.length]] : [] });
      out += pic ? fx(src("mk imgsrc", all, a) + pv(`<img src="${esc(pic)}" alt="${esc(m[4])}" draggable="false">`, 'class="img-inline"')) : src(look.file(name) ? "plainsrc" : "missing", all, a);
    } else if (m[6] !== undefined) {
      const [target, alias, raw] = wikiParts(m[6]);
      const t = look.thing(target.trim());
      const dead = t === null ? " dead" : "";
      if (rec && alias !== undefined) took("wiki", a, all.length, 3 + raw.length, 2, { target: target.trim(), alias });
      if (alias !== undefined) out += fx(mk("[[") + src("mk url", `${raw}|`, a + 2) + `<span class="${cls(st, `pm-lkw${dead}`)}" data-link="${esc(target.trim())}">${read(alias, a + 3 + raw.length)}</span>` + mk("]]"));
      else {
        // the module's name is a mark; the sticker draws in front of the name
        const { module } = targetOf(target);
        const label = module === "articles" ? "" : (KINDS.find(([k]) => k === module)?.[1] ?? "");
        const head = label && raw.startsWith(`${label}/`) ? label.length + 1 : 0;
        const mark = look.sticker(module);
        if (rec) {
          took("wiki", a, all.length, 2 + head, 2, { target: target.trim(), escapes: escapesIn(raw.slice(head), rec.at + a + 2 + head) });
        }
        // a note is written as its time: its opening words show on hover
        const hint = t && t.module === "notes" && t.title ? ` title="${esc(t.title)}"` : "";
        out += fx(mk(`[[${raw.slice(0, head)}`) + `<span class="${cls(st, `pm-lk${dead}`)}" data-link="${esc(target.trim())}"${hint}>${mark ? pv(mark, 'class="pm-lk-mk"') : ""}${named(raw.slice(head), a + 2 + head)}</span>` + mk("]]"));
      }
    } else if (m[7] !== undefined) {
      if (rec) took("footnote", a, all.length, 2, 1, { id: m[7] });
      out += fx(`<sup class="fn">${mk("[^")}${source(m[7], a + 2)}${mk("]")}</sup>`);
    } else if (m[9] !== undefined) {
      const name = decodeName(m[9]);
      const own = look.file(name) || look.image(name);
      if (rec) {
        const escapes = own ? escapesIn(m[8], rec.at + a + 1) : [];
        took(own ? "attachment" : "link", a, all.length, 1, all.length - 1 - m[8].length, { ...(own ? { name } : { href: m[9] }), ...(escapes.length ? { escapes } : {}) });
      }
      // the address and its title
      const tail = src("mk url", all.slice(1 + m[8].length), a + 1 + m[8].length);
      if (own) out += fx(mk("[") + `<span class="${cls(st, "att")}" data-file="${esc(name)}">${pv("📎 ", 'class="att-ico"')}${named(m[8], a + 1)}</span>` + tail);
      else out += fx(mk("[") + `<span class="${cls({ ...st, link: true })}" data-href="${esc(m[9])}">${sub(m[8], { ...st, link: true }, 1)}</span>` + tail);
    } else if (m[10] !== undefined) {
      if (rec) took("bold", a, all.length, m[10].length, m[10].length);
      out += fx(mk(m[10]) + sub(m[11], { ...st, b: true }, m[10].length) + mk(m[10]));
    } else if (m[12] !== undefined) {
      if (rec) took("strike", a, all.length, 2, 2);
      out += fx(mk("~~") + sub(m[12], { ...st, s: true }, 2) + mk("~~"));
    } else if (m[14] !== undefined) {
      const tint = HIGHLIGHTS.find((h) => h.patch && h.patch === m[13])?.tint ?? null;
      if (rec) took("highlight", a, all.length, 2 + (m[13]?.length ?? 0), 2, tint ? { tint } : {});
      out += fx(mk(`==${m[13] ?? ""}`) + sub(m[14], { ...st, hl: tint }, 2 + (m[13]?.length ?? 0)) + mk("=="));
    } else if (m[15] !== undefined) {
      if (rec) took("italic", a, all.length, 1, 1);
      out += fx(mk("*") + sub(m[15], { ...st, i: true }, 1) + mk("*"));
    } else if (m[16] !== undefined) {
      if (rec) took("italic", a, all.length, 1, 1);
      out += fx(mk("_") + sub(m[16], { ...st, i: true }, 1) + mk("_"));
    } else if (m[17] !== undefined) {
      if (rec) took("underline", a, all.length, 1, 1);
      out += fx(mk("~") + sub(m[17], { ...st, u: true }, 1) + mk("~"));
    } else if (m[18] !== undefined) {
      if (rec) took("autolink", a, all.length, 1, 1, { href: m[18] });
      out += fx(mk("<") + `<span class="${cls({ ...st, link: true })}" data-href="${esc(m[18])}">${source(m[18], a + 1)}</span>` + mk(">"));
    } else if (m[19] !== undefined) {
      const icon = iconHtml(m[19]);
      if (rec && icon) took("icon", a, all.length, 0, 0, { name: m[19] });
      out += icon ?? plain(all, a);
    } else if (m[20] !== undefined) {
      const tag = m[20].replace(/\/+$/, "");
      // not inside a link's label: `[Report #1.pdf](…)` is words (tags.rs link_spans)
      const is = !st.link && tag && !tag.startsWith("/") && !tag.includes("//") && [...tag].length <= 50;
      if (rec && is) took("tag", a, all.length, 0, 0, { name: tag });
      out += is ? `<span class="pm-hashtag" data-tags="articles" data-tag="${esc(tag)}"><span class="pm-hash">#</span>${read(m[20], a + 1)}</span>` : plain(all, a);
    } else if (m[21] !== undefined && URL_RE.test(m[21])) {
      const url = m[21].replace(/[.,;:!?)\]]+$/, "");
      if (rec) took("url", a, url.length, 0, 0, { href: url });
      out += `<span class="${cls({ ...st, link: true })}" data-href="${esc(url)}">${source(url, a)}</span>` + plain(m[21].slice(url.length), a + url.length);
    } else out += plain(all, a);
  }
  return out + plain(text.slice(last), at + last);
}

// ---------- blocks ----------

/** `open`: a fence nothing closes (its last line is code). */
type Block = { kind: "fence" | "math" | "table" | "quote"; from: number; to: number; lang?: string; open?: boolean; callout?: string; fold?: boolean };

/** Code fences, $$ blocks, tables and quotes (callouts) as line ranges, inclusive. */
/** The lines inside code and math blocks. */
export const fencedLines = (bs: Block[]) => new Set<number>(bs.filter((b) => b.kind === "fence" || b.kind === "math").flatMap((b) => Array.from({ length: b.to - b.from + 1 }, (_, k) => b.from + k)));

/** A fence's code. */
export const codeOf = (lines: string[], b: Block) => lines.slice(b.from + 1, b.open ? b.to + 1 : b.to).join("\n");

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
export function cells(line: string): [number, number][] {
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
// its pipe with the spaces around it as a unit of no size the caret steps over (the last cell the closing one too); the
// rule line under the head isn't drawn. A `\|` in a cell is a pipe, its `\` a unit too. What changes as one types (the
// columns' widths) is only in the row's own style (LiveText keeps the nodes of a line whose words didn't change), as is
// --tx, how far the table is scrolled sideways: the box's --tsx-<table's number> (Editor.tsx).
// Widths: a rule cell of exactly `---` is an auto column (its widest cell, 3–24em); more dashes are a width set by hand,
// half an em each (dragging a line writes it: tableWidths / withTableWidths are the only readers and writers).

/** A rule cell: its alignment (from the colons) and its width set by hand in em (null: auto). */
export type TableCol = { align: "left" | "center" | "right" | null; w: number | null };

/** The columns a table's rule line writes. */
export function tableCols(sep: string): TableCol[] {
  return (sep.match(/:?-+:?/g) ?? []).map((t) => {
    const dashes = (t.match(/-/g) ?? []).length;
    const l = t.startsWith(":");
    const r = t.endsWith(":") && t.length > 1;
    return { align: l && r ? "center" : r ? "right" : l ? "left" : null, w: dashes > 3 ? dashes / 2 : null };
  });
}
/** A rule line for these columns (its indent kept from `sep`). */
export function tableRule(sep: string, cols: TableCol[]): string {
  const cell = (c: TableCol) => {
    const d = "-".repeat(c.w === null ? 3 : Math.max(5, Math.round(c.w * 2)));
    return c.align === "center" ? `:${d}:` : c.align === "right" ? `${d}:` : c.align === "left" ? `:${d}` : d;
  };
  return `${/^\s*/.exec(sep)![0]}| ${cols.map(cell).join(" | ")} |`;
}
/** The columns' widths set by hand (em; null: auto), read from the rule line. */
export const tableWidths = (sep: string): (number | null)[] => tableCols(sep).map((c) => c.w);
/** The rule line with these widths (null: auto; columns past its end added). */
export function withTableWidths(sep: string, widths: (number | null)[]): string {
  const cols = tableCols(sep);
  if (widths.length <= cols.length) {
    let c = 0;
    return sep.replace(/-+/g, (d) => {
      const w = widths[c];
      const old = cols[c++].w;
      return w === undefined || w === old ? d : "-".repeat(w === null ? 3 : Math.max(5, Math.round(w * 2)));
    });
  }
  widths.forEach((w, i) => (cols[i] = { align: cols[i]?.align ?? null, w }));
  return tableRule(sep, cols);
}

/** A table row's cells: [start, end) between the pipes, and [from, to) the words as drawn (the spaces around them go
 * with the pipes; a cell of spaces only keeps them: the caret's place). */
export function cellSpans(line: string): { s: number; e: number; from: number; to: number }[] {
  return cells(line).map(([s, e]) => {
    const t = line.slice(s, e);
    if (!t.trim()) return { s, e, from: s, to: e };
    return { s, e, from: s + (t.length - t.trimStart().length), to: e - (t.length - t.trimEnd().length) };
  });
}

/** A cell's hard breaks, as source offsets; code spans and footnotes keep their literal text. */
const CELL_BREAK = new RegExp(`${FOOTNOTE_SPAN.source}|${BREAK}`, "y");
export function cellBreaks(raw: string): [number, number][] {
  const out: [number, number][] = [];
  for (let i = 0; i < raw.length; ) {
    CELL_BREAK.lastIndex = i;
    const m = raw[i] === "[" || raw[i] === "<" ? CELL_BREAK.exec(raw) : null;
    if (m && raw[i] === "<") out.push([i, i + m[0].length]);
    i = m ? i + m[0].length : raw[i] === "`" ? codeEnd(raw, i) : i + (raw[i] === "\\" && "\\`".includes(raw[i + 1]) ? 2 : 1);
  }
  return out;
}

/** The units in a cell's source: a break, or one backslash the cell reads as its own: of those before a pipe or a backtick
 * two are one, an odd one makes it plain (CellText.swift). */
type Cut = [number, number];
const RUN = /\\+(?=[|`])/g;
function cellCuts(raw: string): Cut[] {
  const slashes = [...raw.matchAll(RUN)].flatMap((m) => Array.from({ length: Math.ceil(m[0].length / 2) }, (_, k): Cut => [m.index + k * 2, m.index + k * 2 + 1]));
  return slashes.length ? [...cellBreaks(raw), ...slashes].sort((a, b) => a[0] - b[0]) : cellBreaks(raw);
}
/** Keep the source in fixed units, and the visual break (even at the end of a cell) out of serialization. */
function cellHtml(raw: string, at: number, cuts: Cut[], draw = esc): string {
  let html = "";
  let from = 0;
  for (const [start, end] of cuts) {
    if (start < at || end > at + raw.length) continue;
    const a = start - at, b = end - at;
    html += draw(raw.slice(from, a)) + (b - a === 1 ? unit("\\") : `<span class="tbr" contenteditable="false"><span class="tp">${esc(raw.slice(a, b))}</span><span data-pv><br>&#8203;</span></span>`);
    from = b;
  }
  return html + draw(raw.slice(from));
}

const LINKS = new RegExp(String.raw`(!?)\[(${LABEL})\]\(${ADDRESS}*${TITLE}\)`, "g");
/** A cell's words as they read (the marks and addresses gone), for its width. */
const cellWords = (t: string) =>
  t
    .replace(/\\\|/g, "|")
    .replace(/\$(?=\S)([^$\n]*?\S)\$/g, (_, x: string) => x.replace(/\\[a-z]+|[{}^_]/gi, "").trim() + "  ")
    .replace(/\[\[([^\]|]*\|)?([^\]]*)\]\]/g, "$2")
    .replace(LINKS, (_, pic: string, words: string) => (pic ? "　".repeat(8) : words))
    // (an escaped letter out of the marks' way until they are gone)
    .replace(ESCAPE, (_, c: string) => String.fromCharCode(0xe000 + c.charCodeAt(0)))
    .replace(/<(https?:\/\/[^>\s]+)>/g, "$1")
    .replace(/(\*\*|__|~~|==[🟢🔴🔵🟡🟣]?|`+)/gu, "")
    .replace(/(^|\s)[*_~]|[*_~](\s|$)/g, "$1$2")
    .replace(/[\ue000-\ue07f]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0xe000));
/** Without a measure: CJK about 1em, the rest about half. */
const countWide = (s: string) => [...s].reduce((n, c) => n + (/[ᄀ-￿]/.test(c) ? 1.05 : 0.6), 0);
const em = (n: number) => `${Math.round(n * 100) / 100}em`;
const CELL_CODES = new RegExp(`\\\\${PUNCT}|${CELL_CODE}`, "g");
/** How wide a cell reads (em): its words in the body font, its inline code in its own (articles.css .cd: mono at 0.86em, 0.25em each side). */
function cellEm(raw: string, bold: boolean, look: Look): number {
  const rows: string[] = [];
  let from = 0;
  for (const [a, b] of cellBreaks(raw)) {
    rows.push(raw.slice(from, a));
    from = b;
  }
  rows.push(raw.slice(from));
  const code = rows.map(() => 0);
  const rest = rows.map((row, i) => row.replace(CELL_CODES, (all, _t: string | undefined, x: string) => {
    if (all[0] === "\\") return all;
    code[i] += countWide(x.replace(RUN, (s) => s.slice(0, s.length >> 1))) * 0.86 + 0.5;
    return " ";
  })).join("\n");
  return cellWords(rest).split("\n").reduce((most, line, i) => {
    const t = line.trim();
    const width = (code[i] ?? 0) + (t ? (look.measure ? look.measure(t, bold) : countWide(t) * (bold ? 1.06 : 1)) : 0);
    return Math.max(most, width);
  }, 0);
}
/** A cell's room around its words (articles.css .td: 0.8em each side), a bit more for the line between. */
const CELL_PAD = 1.7;

type TableLook = { n: number; widths: number[]; aligns: (string | null)[]; head: number; last: number; style: string };
function tableLook(lines: string[], b: Block, k: number, look: Look): TableLook {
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
      most = Math.max(most, cellEm(rows[i].slice(s[c].from, s[c].to), i === 0, look));
    });
    return Math.min(24, Math.max(3, most + CELL_PAD));
  });
  const aligns = Array.from({ length: n }, (_, c) => cols[c]?.align ?? null);
  const style = [...widths.map((w, c) => `--w${c}:${em(w)}`), ...aligns.flatMap((a, c) => (a ? [`--a${c}:${a}`] : [])), `--tx:var(--tsx-${k},0px)`].join(";");
  return { n, widths, aligns, head: b.from, last: b.to === b.from + 1 ? b.from : b.to, style };
}

const unit = (text: string) => (text ? `<span class="tp" contenteditable="false">${esc(text)}</span>` : "");


/** One row of a table (not its rule line). */
function tableRow(l: string, i: number, t: TableLook, look: Look, ends: Ends, hid: string): string {
  const spans = cellSpans(l);
  let html = "";
  let at = 0;
  const td = (c: number, inner: string, cls = "td", attrs = "") => `<span class="${cls}"${attrs} style="width:var(--w${c});text-align:var(--a${c},start)">${inner}</span>`;
  if (!spans.length) html = td(0, unit(l));
  spans.forEach((sp, c) => {
    const raw = l.slice(sp.from, sp.to);
    const cuts = cellCuts(raw).map(([a, b]): Cut => [sp.from + a, sp.from + b]);
    let inner = unit(l.slice(at, sp.from)) + inline(raw, look, {}, sp.from, ends, cuts);
    at = sp.to;
    if (rec) rec.take({ of: "cell", line: i, kind: "cell", range: [rec.at + sp.s, rec.at + sp.e], content: [rec.at + sp.from, rec.at + sp.to], html: inner });
    if (c === spans.length - 1) inner += unit(l.slice(at));
    html += td(c, inner);
  });
  for (let c = Math.max(1, spans.length); c < t.n; c++) html += td(c, "", "td tdx", ' contenteditable="false"');
  const body = i - t.head - 2;
  return `<div class="ln tr${i === t.head ? " th" : ""}${i === t.last ? " tlast" : ""}${body >= 0 && body % 2 ? " tz" : ""}${hid}" style="${t.style}">${html}</div>`;
}

/** Bear's mark that a line is folded, at a heading's or list item's end (articles.rs `without_fold`). */
const FOLD_MARK = /\s*(?<!\\)<!--\s*\{"fold":true\}\s*-->\s*$/;

/** The folds Bear's marks ask for (a new box opens with them shut). */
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
export function foldRange(lines: string[], i: number, fenced: Set<number>, bs?: Block[]): [number, number] | null {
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
 * line of text; `ends`: the selection's ends there. */
function lineHtml(line: string, look: Look, margin = false, at = 0, ends: Ends = NO_ENDS): { cls: string; html: string; style?: string } {
  let m: RegExpExecArray | null;
  if ((m = HEADING.exec(line))) {
    const n = m[1].length;
    const words = at + n + m[2].length;
    if (rec) tookLine("heading", [[at, words]], [words, at + line.length], { level: n });
    const marks = margin ? `<span class="hg" contenteditable="false" data-level="${n}"><span class="hg-src">${esc(m[1] + m[2])}</span></span>` : mk(m[1] + m[2], "hm");
    // an empty heading: a <br> after the margin's unit gives the caret its place at the line's start (WebKit draws a caret
    // right after a non-editable unit that ends the line at the line's far end)
    return { cls: `h h${n}`, html: marks + (m[3] ? inline(m[3], look, {}, at + m[1].length + m[2].length, ends) : margin ? "<br>" : "") };
  }
  if (RULE.test(line)) {
    if (rec) tookLine("rule", [[at, at + line.length]]);
    return { cls: "hr", html: mk(line) };
  }
  if ((m = FOOTDEF.exec(line))) {
    if (rec) tookLine("footnoteDef", [[at, at + m[1].length]], [at + m[1].length + m[2].length, at + line.length], { id: m[1].slice(2, -2) });
    return { cls: "fndef", html: mk(m[1]) + esc(m[2]) + inline(m[3], look, {}, at + m[1].length + m[2].length, ends) };
  }
  if ((m = EMBED_ONLY.exec(line)) && targetOf(wikiParts(m[1])[0]).module === "notes") {
    const target = wikiParts(m[1])[0].trim();
    if (rec) tookLine("embed", [[at, at + line.length]], undefined, { target });
    return { cls: "embline", html: span("mk embsrc", line) + pv(noteCardHtml(look.thing(target), look.sticker), `class="emb" data-emb="${esc(target)}"`, "div") };
  }
  if ((m = IMAGE_ONLY.exec(line))) {
    const name = decodeName(m[2]);
    const src = look.image(name);
    if (src) {
      if (rec) tookLine("image", [[at, at + line.length]], undefined, { alt: m[1], name });
      return { cls: "imgline", html: span("mk imgsrc", line) + pv(`<img src="${esc(src)}" alt="${esc(m[1])}" draggable="false">`, 'class="img"') };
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
    return { cls: `li${done ? " done" : ""}`, style: `--hang:${hang}em`, html: ind + marker + box + inline(m[5], look, {}, at + line.length - m[5].length, ends) };
  }
  if (rec) tookLine("paragraph", [], [at, at + line.length]);
  return { cls: "p", html: inline(line, look, {}, at, ends) };
}

/** A blank line (white space it holds is still the text's). */
const gap = (l: string, i: number, pending: number | null) => `<div class="ln${i === pending ? "" : " gap"}">${esc(l) || "<br>"}</div>`;

/** The whole text, one HTML string per line; `active`: the caret's line (its block shows its marks). */
export function drawDoc(text: string, pending: number | null, active: number | null | undefined, look: Look, sel?: [number, number] | null): string[] {
  const lines = text.split("\n");
  // each line's start, and the selection's ends in the lines holding them (groups there show their marks)
  const startOf: number[] = [];
  for (let i = 0, p = 0; i < lines.length; p += lines[i].length + 1, i++) startOf.push(p);
  const endsOf = (i: number): Ends => (sel && active != null ? [sel[0], sel[1]].filter((e) => e >= startOf[i] && e <= startOf[i] + lines[i].length).map((e) => e - startOf[i]) : NO_ENDS);
  const bs = blocks(lines);
  const blockOf = new Map<number, Block>();
  for (const b of bs) for (let i = b.from; i <= b.to; i++) blockOf.set(i, b);
  // fold keys in one pass (foldKey's rule); a block's source, rendering and widths once per block
  const seen = new Map<string, number>();
  const keys = lines.map((l) => {
    const n = seen.get(l) ?? 0;
    seen.set(l, n + 1);
    return `${n}:${l}`;
  });
  const per = new Map<Block, { code?: string; hl?: string[] | null; math?: string; html?: string | null; table?: TableLook }>();
  // each table's number in the text (its sideways scroll: --tsx-<n>)
  const tableNo = new Map(bs.filter((b) => b.kind === "table").map((b, k) => [b, k]));
  const of = (b: Block) => per.get(b) ?? (per.set(b, {}), per.get(b)!);
  const fenced = fencedLines(bs);
  const curBlock = active != null ? blockOf.get(active) : undefined;
  const isCur = (i: number) => active === i || (!!curBlock && i >= curBlock.from && i <= curBlock.to);
  if (rec) for (const b of bs) {
    const kind = b.kind === "table" ? { cols: tableCols(lines[b.from + 1]) } : b.kind === "fence" ? { lang: b.lang } : b.kind === "quote" && b.callout ? { callout: b.callout, folded: !!b.fold } : {};
    rec.take({ of: "block", line: b.from, kind: b.kind, range: [startOf[b.from], startOf[b.to] + lines[b.to].length], ...kind });
  }
  // folds
  const hidden = new Set<number>();
  const folded = new Set<number>();
  const foldable = new Set<number>();
  for (let i = 0; i < lines.length; i++) {
    if (hidden.has(i)) continue;
    const r = foldRange(lines, i, fenced, bs);
    if (!r) continue;
    foldable.add(i);
    if (rec) rec.take({ of: "line", line: i, folds: [startOf[r[0]], startOf[r[1]] + lines[r[1]].length] });
    if (look.folds.has(keys[i]) && !(active != null && active > r[0] - 1 && active <= r[1])) {
      folded.add(i);
      for (let j = r[0]; j <= r[1]; j++) hidden.add(j);
    }
  }
  const out: string[] = [];
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i];
    const cur = isCur(i) ? " cur" : "";
    const hid = hidden.has(i) ? " hid" : "";
    const b = blockOf.get(i);
    const fold = foldable.has(i) ? pv("", `class="fold${folded.has(i) ? " shut" : ""}" data-fold="${esc(keys[i])}" aria-label="${folded.has(i) ? "展开" : "折叠"}"`) : "";
    const more = folded.has(i) ? pv("…", 'class="folded"') : "";
    if (rec) [rec.line, rec.at] = [i, startOf[i]];
    if (b?.kind === "fence") {
      const edge = i === b.from || (i === b.to && !b.open);
      if (rec) tookLine(edge ? "fence" : "code", edge ? [[0, l.length]] : [], edge ? undefined : [0, l.length]);
      const c = of(b);
      const code = (c.code ??= codeOf(lines, b));
      if (b.lang === "mermaid" && !isCur(i)) {
        if (i === b.from) {
          const r = look.mermaid(code);
          const body = r && "svg" in r ? r.svg : r ? `<span class="pv-err">${esc(r.error)}</span>` : `<span class="pv-wait">正在画图…</span>`;
          out.push(`<div class="ln mm${hid}">${span("srchid", l)}${pv(body, `class="diagram" data-at="${b.from}"`, "div")}</div>`);
        } else out.push(`<div class="ln srcline${hid}">${esc(l) || "<br>"}</div>`);
        continue;
      }
      const r = b.lang === "mermaid" && i === b.to && isCur(i) ? look.mermaid(code) : null;
      const after = r && "svg" in r ? pv(r.svg, 'class="diagram under"', "div") : "";
      if (edge) {
        out.push(`<div class="ln fence${cur}${hid}${i === b.from ? " top" : " bottom"}">${mk(l) || "<br>"}${after}</div>`);
        continue;
      }
      const hl = c.hl === undefined ? (c.hl = look.code(code, b.lang ?? "")) : c.hl;
      const html = hl?.[i - b.from - 1] ?? esc(l);
      out.push(`<div class="ln code${cur}${hid}">${html || "<br>"}${after}</div>`);
      continue;
    }
    if (b?.kind === "math") {
      if (rec) tookLine("math", []);
      const c = of(b);
      const src = (c.math ??= lines.slice(b.from, b.to + 1).join("\n").trim().replace(/^\$\$|\$\$/g, ""));
      const html = c.html === undefined ? (c.html = look.math(src, true)) : c.html;
      if (!isCur(i)) {
        if (i === b.from) out.push(`<div class="ln mm${hid}">${span("srchid", l)}${pv(html ?? `<span class="pv-err">${esc(src)}</span>`, `class="formula" data-at="${b.from}"`, "div")}</div>`);
        else out.push(`<div class="ln srcline${hid}">${esc(l) || "<br>"}</div>`);
        continue;
      }
      const after = i === b.to && html ? pv(html, 'class="formula under"', "div") : "";
      out.push(`<div class="ln mathsrc cur${hid}">${esc(l) || "<br>"}${after}</div>`);
      continue;
    }
    if (b?.kind === "table") {
      const t = (of(b).table ??= tableLook(lines, b, tableNo.get(b)!, look));
      if (rec) tookLine(i === b.from + 1 ? "tableRule" : "tableRow", [], undefined, i === b.from + 1 ? {} : { head: i === b.from });
      out.push(i === b.from + 1 ? `<div class="ln tsep${hid}">${unit(l)}</div>` : tableRow(l, i, t, look, endsOf(i), hid));
      continue;
    }
    if (b?.kind === "quote") {
      const q = QUOTE.exec(l)!;
      const c = b.callout ? CALLOUTS[b.callout] : null;
      const tint = c ? ` co co-${c.tint}` : "";
      // a callout's first line with nothing after `[!TIP]` is only its mark: away from the caret it is not drawn and
      // the icon heads the next line (the box starts there); with the caret in the box it shows, the icon on it
      const bare = !!c && b.to > b.from && !isCur(b.from) && !QUOTE.exec(lines[b.from])![2].replace(CALLOUT, "").trim();
      const first = bare ? b.from + 1 : b.from;
      const edge = `${i === first ? " qtop" : ""}${i === b.to ? " qbottom" : ""}`;
      const head = c && i === first ? calloutHead(c) : "";
      if (rec) tookLine(undefined, [[0, q[1].length]]);
      if (c && i === b.from) {
        const cm = CALLOUT.exec(q[2])!;
        const words = q[1].length + cm[0].length;
        if (rec) tookLine("paragraph", [[q[1].length, words]], [words, l.length]);
        out.push(`<div class="ln q${tint}${bare ? " cohid" : edge}${cur}${hid}">${mk(q[1])}${mk(cm[0], "comark")}${head}${inline(q[2].slice(cm[0].length), look, {}, q[1].length + cm[0].length, endsOf(i))}</div>`);
        continue;
      }
      if (!q[2].trim()) {
        if (rec) tookLine("blank", []);
        out.push(`<div class="ln q${tint}${edge}${cur}${hid}">${mk(q[1])}${head}${esc(q[2])}</div>`);
        continue;
      }
      const { cls: c2, html, style } = lineHtml(q[2], look, false, q[1].length, endsOf(i));
      out.push(`<div class="ln q ${c2}${tint}${edge}${cur}${hid}"${style ? ` style="${style}"` : ""}>${mk(q[1])}${head}${html}</div>`);
      continue;
    }
    if (!l.trim()) {
      if (rec) tookLine("blank", []);
      out.push(hidden.has(i) ? `<div class="ln hid">${esc(l) || "<br>"}</div>` : gap(l, i, pending));
      continue;
    }
    const fm = FOLD_MARK.exec(l);
    if (rec && fm) tookLine(undefined, [[fm.index, l.length]]);
    const { cls: c2, html, style } = lineHtml(fm ? l.slice(0, fm.index) : l, look, true, 0, endsOf(i));
    out.push(`<div class="ln ${c2}${cur}${hid}"${style ? ` style="${style}"` : ""}>${fold}${html}${fm ? mk(fm[0], "foldmk") : ""}${more}</div>`);
  }
  return out;
}

// ---------- writing ----------

/** ↩ continues lists (a task's next one is open; numbers: lists.ts), quotes and callouts; an empty one ends. */
function lineKind(line: string): LineKind | null {
  const li = RULE.test(line) ? null : LIST.exec(line);
  if (li) return { kind: "list", indent: li[1].length, empty: !li[5].trim(), next: li[1] + nextMarker(li[2]) + li[3] + (li[4] ? "[ ] " : "") };
  const q = QUOTE.exec(line);
  return q ? { kind: "quote", indent: 0, empty: !q[2].trim(), next: q[1].endsWith(" ") ? q[1] : `${q[1]} ` } : null;
}

const LINE_PREFIX = /^ *(?:#{1,6} +|[-*+] +(?:\[[ xX]\] +)?|\d+[.)] +|>+ ?)/;

/** The right-click list: Bear's marks, 念念不忘's keys where the two differ. In layers (MdMenu's groups) — the page's
 * own on top (`lead`: 记到念念不忘, 柚子链接…), then 文字 / 段落 / 插入 and what the page adds to them or after them (公式,
 * 提示框, a table's rows and columns, 柚子). */
function formats(extra: Format[]): Format[] {
  const lead = extra.filter((f) => f !== "-" && f.lead);
  const rest = extra.filter((f) => f === "-" || !f.lead);
  return [...lead, ...(lead.length ? ["-" as const] : []), ...BASE, ...rest];
}

const BASE: Format[] = [
  { label: "加粗", keys: "⌘B", wrap: "**", group: "文字" },
  { label: "斜体", keys: "⌘I", wrap: "*", group: "文字" },
  { label: "下划线", keys: "⌘U", wrap: "~", group: "文字" },
  { label: "删除线", keys: "⌘⇧E", wrap: "~~", group: "文字" },
  { label: "高亮", keys: "⌘⇧H", wrap: "==", group: "文字" },
  { label: "行内代码", keys: "⌘⇧C", wrap: "`", group: "文字" },
  { label: "链接", keys: "⌘⇧K", around: ["[", "](https://)"], group: "文字" },
  { label: "大标题", keys: "⌥⌘1", line: "# ", group: "段落" },
  { label: "中标题", keys: "⌥⌘2", line: "## ", group: "段落" },
  { label: "小标题", keys: "⌥⌘3", line: "### ", group: "段落" },
  { label: "列表", line: "- ", group: "段落" },
  { label: "编号列表", line: "1. ", group: "段落" },
  { label: "待办", keys: "⌘⇧L", line: "- [ ] ", group: "段落" },
  { label: "引用", line: "> ", group: "段落" },
  { label: "代码块", around: ["```\n", "\n```"], block: true, group: "插入" },
  { label: "表格", insert: "| 列 1 | 列 2 |\n| --- | --- |\n|  |  |", group: "插入" },
  { label: "分隔线", insert: "---", group: "插入" },
];

/** 见字如面's flavor; `look` is read at every draw (folds, pictures, renders change without a new flavor). `menu`: a
 * right-click's own list (a table's: Editor.tsx). */
export function bearFlavor(look: () => Look, extra: () => Format[], menu?: Flavor["menu"]): Flavor {
  return {
    menu,
    caretAware: true,
    draw: (text, pending, active, sel) => drawDoc(text, pending, active, look(), sel),
    onCaret: showGroups,
    line: lineKind,
    wraps: [
      { key: "b", mark: "**" },
      { key: "i", mark: "*" },
      { key: "u", mark: "~" },
      { key: "e", shift: true, mark: "~~" },
      { key: "h", shift: true, mark: "==" },
      { key: "c", shift: true, mark: "`" },
    ],
    get formats() {
      return formats(extra());
    },
    linePrefix: LINE_PREFIX,
  };
}
