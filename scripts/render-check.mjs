// The code's colours as the native editor gets them (src/render/code.ts): the groups are articles.css's, and the ranges
// fall on the words highlight.js marked, in UTF-16.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import hljs from "highlight.js/lib/common";
import { TONES, toneSpans } from "../src/render/code.ts";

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

const spans = (src, language) => toneSpans(hljs.highlight(src, { language, ignoreIllegals: true }).value);
const words = (src, language) => spans(src, language).map(([a, b, t]) => `${t}:${src.slice(a, b)}`);

assert.deepEqual(words('const s = "a<b & \'c\'"; // 😀 <注>\nlet n = 12', "js"), ["keyword:const", 'string:"a<b & \'c\'"', "comment:// 😀 <注>", "keyword:let", "number:12"]);
// a comment over several lines is one range; what is inside a group and has none of its own keeps it
assert.deepEqual(words("/* 一\n   二 */\nint x;", "c"), ["comment:/* 一\n   二 */", "keyword:int"]);
assert.deepEqual(words("- old\n+ new", "diff"), ["deletion:- old", "string:+ new"]);
assert.deepEqual(words("`a${b}c`", "js"), ["string:`a${b}c`"]);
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
