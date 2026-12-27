// The code's colours as the native editor gets them (src/render/code.ts): the groups are articles.css's, and the ranges
// fall on the words highlight.js marked, in UTF-16.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import hljs from "highlight.js";
import { TONES, toneSpans } from "../src/render/code.ts";
import { allLanguages, colour, languages } from "../src/shared/highlight.ts";

await allLanguages();

// every rule of articles.css that colours code is one group, whole
const css = readFileSync(new URL("../src/modules/articles/articles.css", import.meta.url), "utf8");
const rules = [...css.matchAll(/^((?:\.ar-text \.hljs-[^{]+))\{/gm)].map((m) => new Set([...m[1].matchAll(/\.hljs-([\w-]+)/g)].map((x) => x[1])));
assert.ok(rules.length > 5);
for (const names of rules) {
  const tones = new Set([...names].map((n) => TONES.get(n)));
  assert.equal(tones.size, 1, `articles.css groups ${[...names]} together`);
  assert.deepEqual([...TONES].filter(([, t]) => tones.has(t)).map(([n]) => n).sort(), [...names].sort());
}
assert.equal(TONES.size, rules.reduce((n, r) => n + r.size, 0));

const spans = (src, language) => toneSpans(colour(src, language) ?? "");
const words = (src, language) => spans(src, language).map(([a, b, t]) => `${t}:${src.slice(a, b)}`);

assert.deepEqual(words('const s = "a<b & \'c\'"; // 😀 <注>\nlet n = 12', "js"), ["keyword:const", 'string:"a<b & \'c\'"', "comment:// 😀 <注>", "keyword:let", "number:12"]);
// a comment over several lines is one range; what is inside a group and has none of its own keeps it
assert.deepEqual(words("/* 一\n   二 */\nint x;", "c"), ["comment:/* 一\n   二 */", "keyword:int"]);
assert.deepEqual(words("- old\n+ new", "diff"), ["deletion:- old", "string:+ new"]);
assert.deepEqual(words("`a${b}c`", "js"), ["string:`a${b}c`"]);
// (shared/highlight.ts) in Bash commands are known by where they stand
assert.deepEqual(words("git push origin main", "bash"), ["title:git"]);
assert.deepEqual(words("A=1 pnpm test --port 3 | sh # x", "sh"), ["number:A", "title:pnpm", "meta:--port", "title:sh", "comment:# x"]);
assert.deepEqual(words("for f in *; do rm $f; done", "zsh"), ["keyword:for", "keyword:in", "keyword:do", "title:rm", "number:$f", "keyword:done"]);
assert.deepEqual(words("docker run \\\n  image", "bash"), ["title:docker"]);
assert.deepEqual(words("x = <<EOT\n  one\n  EOT\ny = 1", "tf"), ["meta:x", "string:<<EOT\n  one\n  EOT", "meta:y", "number:1"]);
for (const l of ["zig", "sol", "tf", "vue", "svelte", "astro", "asm", "fish", "env"]) assert.notEqual(colour("a = 1", l), null, l);
assert.equal(colour("a", "没有这种"), null);
for (const [q, first] of [["pyt", "python"], ["c", "c"], ["ht", "html"], ["mer", "mermaid"]]) assert.equal((await languages(q))[0].name, first, q);
// one written out by another name stays, what it is called otherwise comes next
for (const [q, next] of [["py", "python"], ["js", "javascript"], ["JS", "javascript"], ["C++", "cpp"], ["sh", "bash"], ["ts", "typescript"], ["md", "markdown"], ["yml", "yaml"], ["rs", "rust"], ["rb", "ruby"], ["kt", "kotlin"], ["cs", "csharp"], ["tf", "hcl"]]) assert.deepEqual((await languages(q)).slice(0, 2).map((l) => l.name), [q, next], q);
assert.deepEqual((await languages("python")).map((l) => l.name), ["python"]);
assert.deepEqual(await languages("没有这种"), []);
// whatever the language: in order, never empty, never outside
const src = '<a href="x">&amp; 漢</a>\n# 头 & "q"\nfunc f(_ x: Int) -> String { "\\(x)" }\n@media (a) { .b { color: #fff } }';
for (const l of hljs.listLanguages()) {
  let at = 0;
  for (const [a, b] of spans(src, l)) {
    assert.ok(a >= at && b > a && b <= src.length, l);
    at = b;
  }
}
console.log(`render-check: ${TONES.size} 个类名、${hljs.listLanguages().length} 种语言`);
