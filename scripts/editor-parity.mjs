// Two readings of an article's Markdown side by side: bear.ts (export, printing, the settings' preview) and the native
// editor's parser (native/editor/Sources/Parse, Document/Folds.swift). docs/architecture.md「见字如面的写字框（原生）」
//   node scripts/editor-parity.mjs            every native/editor/corpus/*.md, 300 texts put together from their lines, and
//                                             corpus/expected/*.json (written by hand) against both
//   node scripts/editor-parity.mjs <sample>   bear.ts's list of one sample, an entry a line (to look at)
//   node scripts/editor-parity.mjs --write    corpus/found.json again (see below)
// Rust reads tags, links and files' names out of the same texts (articles/scan.rs, articles.rs `names_in`). Its tests hold it to
//   corpus/found.json: the tags and [[links]] bear.ts finds in every sample, and those a note with that text has (links.ts
//     `foundIn`); here it is only checked to be up to date;
//   corpus/names.json: files' names, how each is written now and was before, where (in a cell some differ), what may follow;
//     `asked`: which of `files` a name stands for (attachments.rs `Names`).
// scan.ts itself is held against the expressions its rules can be written as (SPEC) on 40 000 lines of marks.
// A list has an entry for each block, line, cell and inline construct, in the order of the text:
//   kind; range, content (its words), marks (what is hidden or drawn as something else): [start, end) in the whole text's
//   UTF-16; up: what it is in (`bold@12`: the bold starting at 12); then what it means (level, marker, number, done, tint,
//   target, alias, href, lang, name, id, callout and folded, a table's cols, a cell's text as it reads …); of a line that
//   folds, `folds`: what it hides; `shut`: Bear's mark says it is folded.
// bear.ts's comes from its own branches (`recorded`); Swift's from native/editor/Tests/Manifest.swift (`native.sh parity`).
// Where bear.ts is known to be wrong is in KNOWN, each with why; one that no longer happens fails too.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { createServer } from "vite";

const root = new URL("..", import.meta.url).pathname;
const corpus = `${root}native/editor/corpus/`;

// ---------- bear.ts ----------

const dir = mkdtempSync(`${tmpdir()}/editor-parity-`);
// (its own cache: with the usual one, the next Vite to start, editor-lab's, would have to bundle its dependencies again)
const vite = await createServer({ root, cacheDir: `${dir}/vite`, logLevel: "error", appType: "custom", server: { middlewareMode: true, hmr: false, ws: false, watch: null }, optimizeDeps: { noDiscovery: true } });
const bear = await vite.ssrLoadModule("/src/modules/articles/bear.ts");
(await vite.ssrLoadModule("/src/shared/editor/inlineIcon.ts")).setIconDrawer(() => "<path/>");

const { foundIn } = await vite.ssrLoadModule("/src/shared/links/links.ts");
const scanner = await vite.ssrLoadModule("/src/modules/articles/scan.ts");

/** The article's own files, in the samples: the same rule as in Manifest.swift. */
const own = (name) => !name.includes("://") && /\.(png|jpg|pdf)$/.test(name);
const LOOK = {
  image: (n) => (own(n) ? "x" : null), file: () => false, thing: () => undefined, sticker: () => "",
  math: () => "<i></i>", mermaid: () => null, code: () => null, folds: new Set(),
};
const unesc = (s) => s.replace(/&(amp|lt|gt|quot|#39|#8203);/g, (_, k) => ({ amp: "&", lt: "<", gt: ">", quot: '"', "#39": "'", "#8203": "" })[k]);
/** What a cell's HTML reads as: its breaks as line breaks, no units, marks, sources or rendered bits. */
const reads = (html) => unesc(html
  .replace(/<span data-pv><br>&#8203;<\/span>/g, "\n")
  .replace(/<span data-pv[^>]*>.*?<\/span>/g, "")
  .replace(/<span class="tp"[^>]*>[^<]*<\/span>/g, "")
  .replace(/<span class="(?:mk|msrc)(?: [^"]*)?">[^<]*<\/span>/g, "")
  .replace(/<[^>]*>/g, ""));

const RANK = { block: 0, line: 1, cell: 2, inline: 3 };
function fromBear(text) {
  const drawn = bear.recorded(() => bear.drawDoc(text, null, null, LOOK));
  const lines = text.split("\n");
  const starts = [];
  for (let i = 0, p = 0; i < lines.length; p += lines[i++].length + 1) starts.push(p);
  const shut = bear.markedFolds(text);
  // a line's parts, together
  const whole = lines.map((l, i) => ({ of: "line", range: [starts[i], starts[i] + l.length], marks: [], ...(shut.has(bear.foldKey(lines, i)) ? { shut: true } : {}) }));
  const out = [];
  for (const { line, ...d } of drawn) {
    if (d.of !== "line") out.push(d.html === undefined ? d : { ...d, marks: [], html: undefined, text: reads(d.html) });
    else {
      const w = whole[line];
      w.marks = [...w.marks, ...(d.marks ?? [])].sort((a, b) => a[0] - b[0]);
      Object.assign(w, { ...d, marks: w.marks });
    }
  }
  out.push(...whole);
  out.sort((a, b) => a.range[0] - b.range[0] || RANK[a.of] - RANK[b.of] || b.range[1] - a.range[1]);
  // what each is in: the last one before it that holds it
  const open = [];
  return out.map(({ of, html, ...d }) => {
    while (open.length && !(open.at(-1).range[1] >= d.range[1] && RANK[open.at(-1).of] <= RANK[of])) open.pop();
    const up = open.at(-1);
    open.push({ of, ...d });
    return up ? { ...d, up: `${up.kind}@${up.range[0]}` } : d;
  });
}

// ---------- the rules as expressions ----------

const SPEC = (() => {
  const PUNCT = String.raw`[!-/:-@\[-\x60{-~]`, BREAK = "<[bB][rR] ?/?>", END = String.raw`\n\r\u2028\u2029`;
  /** One step through words: an escape, or any one character but `not` and a line's end. */
  const step = (not, punct = PUNCT, end = END) => String.raw`(?:\\${punct}|[^\\${end}${not}]|\\(?!${punct}))`;
  const LABEL = `${step("\\]", PUNCT, "")}*`;
  const PAIR = String.raw`\([^() \t\n]*\)`, FREE = String.raw`[^) \t\n]`;
  // up to the first white space with a "title" after it; else as far as it goes, back to its last pair of brackets
  const LINK = String.raw`\[(${LABEL})\]\((?:((?:${PAIR}|(?!${PAIR})${FREE})*?)\s+"[^"]*"|((?:${PAIR}|${FREE})*))\)`;
  const OPENS = "(?<!(?<!\\\\)(?:\\\\\\\\)*`)(`+)(?!`)";
  return [false, true].map((cell) => {
    const punct = cell ? `(?!${BREAK})${PUNCT}` : PUNCT;
    const any = step("", punct), last = step("\\s", punct);
    const parts = {
      escape: String.raw`\\${punct}`,
      code: OPENS + (cell ? String.raw`((?:\\.|[^\\\x60${END}]|(?!\2(?!\x60))\x60+(?!\x60))+?)\2(?!\x60)` : "(.+?)(?<!`)\\2(?!`)"),
      math: String.raw`\$(?=\S)(${step("$", punct, "\\n")}*?${step("$\\s", punct, "")})\$(?!\d)`,
      image: "!" + LINK,
      wiki: String.raw`\[\[(${step("\\]", PUNCT, "\\n")}+)\]\]`,
      footnote: String.raw`\[\^([^\]\s]+)\]`,
      link: LINK,
      bold: String.raw`(\*\*|__)(?=\S)(${any}*?${last})\2`,
      strike: String.raw`~~(?=\S)(${any}*?${last})~~`,
      highlight: String.raw`==(?=\S)(?:🟢|🔴|🔵|🟡|🟣)?(${any}*?${last})==`,
      italic: String.raw`\*(?=[^\s*])(${any}*?${step("\\s*", punct)})\*(?!\*)|(?<![\p{L}\p{N}_])_(?=\S)(${any}*?${last})_(?![\p{L}\p{N}_])`,
      underline: String.raw`(?<!~)~(?=[^\s~])(${step("~", punct, "")}*?${step("\\s~", punct, "")})~(?!~)`,
      autolink: String.raw`<(https?:\/\/[^<>\s]+)>`,
      icon: ":pm-([a-z0-9-]+):",
      tag: String.raw`(?<=^|\s)#(${cell ? `(?:(?!${BREAK})[^\\s#])+` : "[^\\s#]+"})`,
      url: String.raw`(?<![\w/])((?:https?:\/\/|www\.)[^\s<>"'，。；！？、）】」』]+)`,
    };
    return Object.entries(parts).map(([k, x]) => [k, new RegExp(`(${x})`, "duy")]);
  });
})();
/** What a line's constructs are by the expressions: the first that fits at each place, the leftmost first. */
function bySpec(t, cell) {
  const out = [];
  for (let i = 0; i < t.length; ) {
    let got = null;
    for (const [k, x] of SPEC[+cell]) {
      x.lastIndex = i;
      const m = x.exec(t);
      if (!m) continue;
      const groups = m.indices.slice(2).filter(Boolean), link = k === "image" || k === "link";
      const [s, e] = k === "escape" ? [i + 1, i + 2] : link ? groups[0] : groups.at(-1);
      got = { k, a: i, b: i + m[0].length, s, e, ...(link ? { to: groups[1][1] } : {}) };
      break;
    }
    if (got) out.push(got);
    // (a place inside a letter of two units starts nothing)
    i = got ? got.b : i + (t.codePointAt(i) > 0xffff ? 2 : 1);
  }
  return out;
}

// ---------- known ----------

/** bear.ts's faults: `mend` gives the entry as it should have been, or null when it isn't this one. `t`: the text. */
const KNOWN = [];
const met = new Map(KNOWN.map((k) => [k, 0]));

// ---------- comparing ----------

const plain = (e) => JSON.stringify(e && Object.fromEntries(Object.entries(e).filter(([, v]) => v !== undefined).sort(([a], [b]) => (a < b ? -1 : 1))));
/** The first entry that differs: its number and the two. */
function differs(text, b, s, known) {
  for (let i = 0; i < Math.max(b.length, s.length); i++) {
    let mine = b[i];
    if (known && mine && s[i] && plain(mine) !== plain(s[i])) for (const k of KNOWN) {
      const mended = k.mend(mine, s[i], text);
      if (mended) (mine = mended), met.set(k, met.get(k) + 1);
    }
    if (plain(mine) !== plain(s[i])) return [mine, s[i]];
  }
  return null;
}
let bad = 0;
function report(name, text, names, pair) {
  if (++bad > 8) return;
  const at = Math.min(...pair.filter(Boolean).map((e) => e.range[0]));
  const line = text.slice(0, at).split("\n").length;
  console.error(`✗ ${name} 第 ${line} 行：${JSON.stringify(text.split("\n")[line - 1])}\n    ${names[0]}：${plain(pair[0]) ?? "没有"}\n    ${names[1]}：${plain(pair[1]) ?? "没有"}`);
}

// ---------- the texts ----------

const samples = Object.fromEntries(readdirSync(corpus).filter((f) => f.endsWith(".md")).sort().map((f) => [f.slice(0, -3), readFileSync(corpus + f, "utf8")]));
const write = process.argv[2] === "--write";
if (process.argv[2] && !write) {
  for (const e of fromBear(samples[process.argv[2]])) console.log(plain(e));
  await vite.close();
  rmSync(dir, { recursive: true });
  process.exit(0);
}
// (marks that find no partner: a line of them is one pass. The editor's half: ParserTests, long-lines)
let slowest = [0, ""];
for (const bit of ["[", "![", "[[", "**a ", "*a ", "~~", "~a ", "==", "==🟢a ", "`", "`a``b```c", "$", "$a ", "\\", "\\`", "\\|", "](", "[a](b ", "[^", "(", "<https://", "_a ", "__a ", "　\""]) {
  const long = bit.repeat(20000 / bit.length);
  for (const text of [long, `| ${long} |\n| --- |`, `| a |\n| --- |\n| ${long} |`]) {
    let ms = Infinity;
    for (let k = 0; k < 5 && ms > 25; k++) {
      const from = performance.now();
      bear.drawDoc(text, null, null, LOOK);
      ms = Math.min(ms, performance.now() - from);
    }
    if (ms > slowest[0]) slowest = [ms, text.slice(0, 12)];
    if (ms > 50) bad++, console.error(`✗ 两万字的 ${JSON.stringify(text.slice(0, 12))} 画了 ${ms.toFixed(0)} ms`);
  }
}
// (every `](` of a long article, read for the names and the titles: the walks go through each other. ParserTests, and
// articles/tests.rs `long_lines_of_links`, for the others)
for (const bit of ["](", "](a", "](()", "](a()b", "](x](a)", "](<", "](%41", "](\\", "](　", "](　\"", "![](a", "[](", "[a](b)"]) for (const end of ["", ")", "(a)", " \"t\")"]) {
  const text = `甲 ${bit.repeat(200000 / bit.length)}${end}`;
  let ms = Infinity;
  for (let k = 0; k < 3 && ms > 300; k++) {
    const from = performance.now();
    bear.namesIn(text);
    scanner.replaceLinks(text, () => null);
    ms = Math.min(ms, performance.now() - from);
  }
  if (ms > 300) bad++, console.error(`✗ 二十万字的 ${JSON.stringify(bit)}（${JSON.stringify(end)} 结尾）找附件名花了 ${ms.toFixed(0)} ms`);
}
const texts = { ...samples };
/** What Rust has to find too: the tags, and [target, the words shown] (a `![[…]]`'s are never shown: only the target);
 *  for a note [target as written, target, the words shown, with a `!`]. */
const found = Object.fromEntries(Object.entries(samples).map(([name, text]) => {
  const all = fromBear(text);
  const links = all.filter((e) => (e.kind === "wiki" || e.kind === "embed") && e.target).map((e) => (e.kind === "embed" ? [e.target] : [e.target, e.alias?.trim() || null]));
  return [name, { tags: all.filter((e) => e.kind === "tag").map((e) => e.name), links, note: foundIn(text).map((f) => [text.slice(f.inner[0], f.inner[1]), f.target, f.alias, f.embed]) }];
}));
const foundJson = `{\n${Object.entries(found).map(([k, v]) => `${JSON.stringify(k)}: ${JSON.stringify(v)}`).join(",\n")}\n}\n`;
if (write) writeFileSync(`${corpus}found.json`, foundJson);
else if (readFileSync(`${corpus}found.json`, "utf8") !== foundJson) bad++, console.error("✗ corpus/found.json 旧了：看过没问题就 --write");
// (every name, however and wherever it is written)
const table = JSON.parse(readFileSync(`${corpus}names.json`, "utf8"));
const wanted = {};
for (const { name, now, old = [], cell = old } of table.names) {
  if (bear.encodeName(name) !== now) bad++, console.error(`✗ encodeName ${name}：${bear.encodeName(name)}`);
  for (const [where, forms] of [["text", [now, ...old]], ["cell", [now, ...cell]]]) for (const place of table.places[where]) for (const title of table.titles) for (const form of forms) {
    const text = place.replace("@", () => form + title);
    wanted[(texts[`名字 ${name} ${JSON.stringify(text)}`] = text)] = name;
  }
}
const { fileNamed } = await vite.ssrLoadModule("/src/shared/attachments/api.ts");
const files = new Map(table.files.map((name) => [name, { name }]));
for (const [name, want] of table.asked) if ((fileNamed(files, name)?.name ?? null) !== want) bad++, console.error(`✗ fileNamed ${name}：${fileNamed(files, name)?.name}`);
// (mulberry32: the same texts on every run)
let state = 20261223;
const random = (n) => {
  state = (state + 0x6d2b79f5) | 0;
  let t = Math.imul(state ^ (state >>> 15), 1 | state);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) % n;
};
const pool = Object.values(samples).flatMap((t) => t.split("\n"));
// lines of marks thrown together, most with no partner
const BITS = ["*", "**", "_", "__", "~", "~~", "=", "==", "==🟢", "`", "``", "```", "$", "\\", "\\\\", "[", "[[", "![", "]", "]]", "](", "[^", "(", ")", "|", "\\|", "<", ">", "<br>", "<BR />", "#", "#标", " ", " ", " ", "　", "\u00a0", "\"", " \"题\"", "　\"第 一\"", "a", "b1", "甲", "乙", "🟢", "𠮷", "é", "https://a.b", "www.", "<https://x>", ":pm-", ":pm-star:", "a.png", "%7C", "%", "\u2028", "!", "-", "/"];
const soup = (n) => Array.from({ length: n }, () => BITS[random(BITS.length)]).join("");
let soups = 0;
for (; soups < 40000; soups++) {
  const t = soup(1 + random(soups % 50 ? 24 : 300)), cell = soups % 2 === 1;
  const [mine, spec] = [scanner.scan(t, cell), bySpec(t, cell)].map((x) => JSON.stringify(x));
  if (mine !== spec && ++bad <= 8) console.error(`✗ scan.ts${cell ? "（格子）" : ""} ${JSON.stringify(t)}\n    读出来 ${mine}\n    规则   ${spec}`);
}
// the addresses of a line, read together, are those each `](` leads to by itself
const INNER = ["](", "](", "](", "](", "(", ")", "()", "(a)", "a", "图", "%41", "\\", " ", "　", "\u00a0", "\"", " \"题\")", "　\"题\")"];
for (let k = 0; k < 20000; k++) {
  const few = k % 3 === 0; // (hardly a blank: long walks)
  const t = Array.from({ length: 1 + random(k % 50 ? 24 : 300) }, () => INNER[random(few && random(20) ? 12 : INNER.length)]).join("");
  const alone = [];
  for (let i = t.indexOf("]("); i >= 0; i = t.indexOf("](", i + 2)) {
    const f = scanner.scan(`[${t.slice(i)}`)[0];
    if (f?.a === 0 && f.to > 3) alone.push(t.slice(i + 2, i + f.to - 1));
  }
  const together = [...scanner.addressesIn(t)].map(([a]) => a);
  if (JSON.stringify(together) !== JSON.stringify(alone) && ++bad <= 8) console.error(`✗ 地址 ${JSON.stringify(t)}\n    一起读 ${JSON.stringify(together)}\n    分开读 ${JSON.stringify(alone)}`);
}
for (let k = 1; k <= 200; k++) texts[`乱记号 ${k}`] = Array.from({ length: 12 }, () => soup(4 + random(20))).concat("", "| 甲 | 乙 |", "| --- | --- |", ...Array.from({ length: 6 }, () => `| ${soup(4 + random(12))} | ${soup(3 + random(12))} |`)).join("\n");
for (let k = 1; k <= 300; k++) texts[`随机 ${k}`] = Array.from({ length: 5 + random(36) }, () => pool[random(pool.length)]).join("\n").replace(/^\ufeff/, ""); // (Foundation's JSON drops one there)

try {
  writeFileSync(`${dir}/texts.json`, JSON.stringify(texts));
  const swift = JSON.parse(execFileSync("bash", [`${root}scripts/native.sh`, "parity", `${dir}/texts.json`], { maxBuffer: 1 << 30, stdio: ["ignore", "pipe", "inherit"] }));
  let entries = 0;
  const lists = {};
  for (const [name, text] of Object.entries(texts)) {
    lists[name] = fromBear(text);
    entries += lists[name].length;
    const pair = differs(text, lists[name], swift[name], true);
    const file = name.startsWith("名字 ") && wanted[text];
    if (file && !(lists[name].filter((e) => e.kind === "image" || e.kind === "attachment").map((e) => e.name).join() === file && bear.namesIn(text).has(file)) && ++bad <= 8) console.error(`✗ 没认出「${file}」：${JSON.stringify(text)}`);
    if (pair) report(name, text, ["bear.ts", "Swift"], pair);
  }
  const expected = readdirSync(`${corpus}expected`).filter((f) => f.endsWith(".json"));
  for (const f of expected) {
    const name = f.slice(0, -5);
    const want = JSON.parse(readFileSync(`${corpus}expected/${f}`, "utf8"));
    for (const [who, got] of [["bear.ts", lists[name]], ["Swift", swift[name]]]) {
      const pair = differs(samples[name], got, want, false);
      if (pair) report(name, samples[name], [who, "预期"], pair);
    }
  }
  for (const [k, n] of met) if (!n) bad++, console.error(`✗ 这个例外没碰到，改好了就删掉：${k.why}`);
  console.log(`editor-parity：${Object.keys(samples).length} 份样本、300 篇随机的，${entries} 条；附件名 ${Object.keys(wanted).length} 种写法；两万字没配对的记号最慢 ${slowest[0].toFixed(0)} ms；手写的预期 ${expected.length} 份；${bad ? `${bad} 处不一样` : "都一样"}${KNOWN.length ? `（bear.ts 已知的 ${KNOWN.length} 处除外，碰到 ${[...met.values()].join("、")} 次）` : ""}`);
} finally {
  await vite.close();
  rmSync(dir, { recursive: true });
}
process.exit(bad ? 1 : 0);
