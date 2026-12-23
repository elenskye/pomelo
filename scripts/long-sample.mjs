// The long made-up article the native editor is measured on (docs/editor/plan.md「怎么测」4), the same on every run; Bear is
// recorded on it too. `node scripts/long-sample.mjs [chars] [plain|table|one]` prints it.
//   plain: every way of writing, no big table · table: then a table of 600 × 6 · one: a paragraph of 20,000 characters first
import { fileURLToPath } from "node:url";

const WORDS = "柚子 果园 清晨 雾气 木桌 茶杯 远山 溪水 旧书 灯光 窗台 小路 云影 海风 石阶 纸页 铅笔 雨声 花架 院墙 竹椅 信封 钟楼 渡口 麦田 炉火 风铃 棋盘 帆布 月色".split(" ");
const VERBS = "慢慢靠近 轻轻落在 一直通向 悄悄绕过 正好对着 重新照亮 安静地等着 顺手收好 反复提到 刚刚离开".split(" ");

export function longArticle(chars = 60000, kind = "plain") {
  let s = 20261223;
  const rnd = (n) => ((s = (Math.imul(s ^ (s >>> 15), 0x2c1b3c6d) + 0x9e3779b9) >>> 0), s % n);
  const pick = (a) => a[rnd(a.length)];
  const clause = () => `${pick(WORDS)}${pick(VERBS)}${pick(WORDS)}`;
  const sentence = () => `${clause()}，${clause()}${rnd(3) ? "" : `，${clause()}`}。`;
  const styled = () => pick([() => `**${pick(WORDS)}**`, () => `*${pick(WORDS)}*`, () => `==${pick(WORDS)}==`, () => `~~${pick(WORDS)}~~`, () => `\`code_${rnd(99)}\``, () => `[${pick(WORDS)}](https://example.com/p/${rnd(999)})`, () => `#${pick(WORDS)}`])();
  const para = () => Array.from({ length: 2 + rnd(4) }, () => (rnd(4) ? sentence() : `${clause()} ${styled()} ${clause()}。`)).join("");
  const out = ["# 长文样本 #pomelo实录"];
  let n = 0;
  const add = (t) => { out.push("", t); n += t.length; };
  if (kind === "one") { let t = ""; while (t.length < 20000) t += sentence(); add(t); }
  for (let i = 1; n < chars; i++) {
    if (i % 12 === 1) add(`${"#".repeat(2 + rnd(3))} 第 ${i} 节 ${pick(WORDS)}`);
    const k = rnd(14);
    if (k === 0) add([0, 1, 2, 3].map((j) => `${j === 2 ? "  " : ""}- ${sentence()}`).join("\n"));
    else if (k === 1) add([0, 1, 2].map((j) => `${8 + j}. ${sentence()}`).join("\n"));
    else if (k === 2) add([0, 1, 2].map((j) => `- [${j ? " " : "x"}] ${clause()}`).join("\n"));
    else if (k === 3) add(`> ${sentence()}\n> ${sentence()}`);
    else if (k === 4 && i % 3 === 0) add(`| ${pick(WORDS)} | ${pick(WORDS)} | ${pick(WORDS)} |\n| --- | --- | --- |\n${[0, 1, 2].map(() => `| ${clause()} | ${rnd(3) ? pick(WORDS) : ""} | ${pick(WORDS)} |`).join("\n")}`);
    else if (k === 5 && i % 3 === 0) add("```js\nconst a = 1;\nfunction next(x) {\n  return x + a; // 下一个\n}\n```");
    else add(para());
  }
  if (kind === "table") add(["| 甲 | 乙 | 丙 | 丁 | 戊 | 己 |", "| --- | --- | --- | --- | --- | --- |", ...Array.from({ length: 599 }, (_, r) => `| ${[1, 2, 3, 4, 5, 6].map((c) => (r === 598 && c === 6 ? "末格银杏" : rnd(9) ? `${pick(WORDS)}${r}-${c}` : "")).join(" | ")} |`)].join("\n"));
  return `${out.join("\n")}\n`;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) process.stdout.write(longArticle(Number(process.argv[2]) || 60000, process.argv[3]));
