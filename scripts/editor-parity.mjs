// Two readings of an article's Markdown side by side: bear.ts (export, printing, the settings' preview) and the native
// editor's parser (native/editor/Sources/Parse, Document/Folds.swift). docs/editor/plan.md「两套画法怎么不走样」
//   node scripts/editor-parity.mjs            every native/editor/corpus/*.md, 300 texts put together from their lines, and
//                                             corpus/expected/*.json (written by hand) against both
//   node scripts/editor-parity.mjs <sample>   bear.ts's list of one sample, an entry a line (to look at)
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

// ---------- known ----------

/** bear.ts's faults: `mend` gives the entry as it should have been, or null when it isn't this one. `t`: the text. */
const KNOWN = [
  { why: "没收尾的围栏：最后一行代码被当成收尾的围栏藏起来", mend: (b, s, t) => b.kind === "fence" && s.kind === "code" && b.range[1] === t.length ? { ...b, kind: "code", marks: [], content: b.range } : null },
  { why: "带标题的链接：`(地址 \"标题\")` 的标题没画进去，原文少了字", mend: (b, s, t) => (b.kind === "link" || b.kind === "attachment") && b.marks[1][1] < b.range[1] && /^\s+"[^"]*"\)$/.test(t.slice(b.marks[1][1] - 1, b.range[1])) ? { ...b, marks: [b.marks[0], [b.marks[1][0], b.range[1]]] } : null },
  { why: "`[[名字]]` 里写成两个的反斜杠：两个都藏了，该留一个", mend: (b, s, t) => b.kind === "wiki" && b.escapes && t.slice(...b.content).includes("\\\\") ? { ...b, escapes: b.escapes.filter(([a]) => (/\\*$/.exec(t.slice(b.content[0], a))[0].length) % 2 === 0) } : null },
  { why: "分隔线 `* * *` 下面有缩进的行：分隔线也能折", mend: (b) => b.kind === "rule" && b.folds ? { ...b, folds: undefined, shut: undefined } : null },
  { why: "格子里标签后面紧跟 `<br />`：标签吃到空格为止，把 `<br` 当名字，换行没画出来", mend: (b, s, t) => b.kind === "cell" && /#[^\s#]*<br \/?>/i.test(t.slice(...b.content)) && [b, s].map((e) => e.text.replace(/<br ?\/?>/gi, "\n")).every((x, _, all) => x === all[0]) ? { ...b, text: s.text } : null },
  { why: "格子里的反斜杠转义：`\\`` 的反斜杠照画，`\\\\\\|` 的两个反斜杠没并成一个", mend: (b, s, t) => b.kind === "cell" && /\\`|\\\\+\|/.test(t.slice(...b.content)) && b.text.replace(/[\\`]/g, "") === s.text.replace(/[\\`]/g, "") ? { ...b, text: s.text } : null },
];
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
if (process.argv[2]) {
  for (const e of fromBear(samples[process.argv[2]])) console.log(plain(e));
  await vite.close();
  rmSync(dir, { recursive: true });
  process.exit(0);
}
const texts = { ...samples };
// (mulberry32: the same texts on every run)
let state = 20261223;
const random = (n) => {
  state = (state + 0x6d2b79f5) | 0;
  let t = Math.imul(state ^ (state >>> 15), 1 | state);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) % n;
};
const pool = Object.values(samples).flatMap((t) => t.split("\n"));
for (let k = 1; k <= 300; k++) texts[`随机 ${k}`] = Array.from({ length: 5 + random(36) }, () => pool[random(pool.length)]).join("\n");

try {
  writeFileSync(`${dir}/texts.json`, JSON.stringify(texts));
  const swift = JSON.parse(execFileSync("bash", [`${root}scripts/native.sh`, "parity", `${dir}/texts.json`], { maxBuffer: 1 << 30, stdio: ["ignore", "pipe", "inherit"] }));
  let entries = 0;
  const lists = {};
  for (const [name, text] of Object.entries(texts)) {
    lists[name] = fromBear(text);
    entries += lists[name].length;
    const pair = differs(text, lists[name], swift[name], true);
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
  console.log(`editor-parity：${Object.keys(samples).length} 份样本、300 篇随机的，${entries} 条；手写的预期 ${expected.length} 份；${bad ? `${bad} 处不一样` : "都一样"}（bear.ts 已知的 ${KNOWN.length} 处除外，碰到 ${[...met.values()].join("、")} 次）`);
} finally {
  await vite.close();
  rmSync(dir, { recursive: true });
}
process.exit(bad ? 1 : 0);
