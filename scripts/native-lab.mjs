// The gates of the native editor (docs/testing.md「原生编辑器」; M03, T22…: the checks' numbers, only names here), with real key presses and the real 拼音: Pomelo Keys posts them,
// Pomelo Editor Lab says what the editor holds in between (scripts/native.sh lab · keys build both).
//   node scripts/native-lab.mjs gate1 [times] [only]     记号、光标、选区、删除（M03–M12、L01–L02）
//   node scripts/native-lab.mjs gate2 [times] [only]     真拼音六处 + 撤销（`--wetype`：微信输入法）
//   node scripts/native-lab.mjs cell [times]             活动格：拼音、Tab、点另一格、和正文一起撤
//   node scripts/native-lab.mjs gate3 [times] [only]     表格：换格、光标、选几格、加删行列、列宽、横滚、大表（T06–T26）
//   node scripts/native-lab.mjs gate4 [times] [only]     一份撤销、没碰的原文不变（每次一轮：改格子 → 加行 → 正文，全撤全重做）
//   node scripts/native-lab.mjs gate5 [times] [only]     查找、粘贴、真鼠标拖动、折叠、晚到的图、6 万字
//   node scripts/native-lab.mjs habits [times] [only]    日常的手：列表的键、⌥⌘ 移行列、点空白、⌘G、⌘A、待办的方框……
//   node scripts/native-lab.mjs keep                     开着不关，手动看
// The keyboard and the mouse are this script's while it runs. `--json <file>`: every result. Exit 1 when any failed.
import { execFileSync } from "node:child_process";
import { connect } from "node:net";
import { homedir, tmpdir } from "node:os";
import { writeFileSync } from "node:fs";
import { longArticle } from "./long-sample.mjs";

const LAB = "com.elenskye.pomelo.editor-lab";
const PINYIN = "com.apple.inputmethod.SCIM.ITABC";
const WETYPE = "com.tencent.inputmethod.wetype.pinyin";
const ABC = "com.apple.keylayout.ABC";
const args = process.argv.slice(2).filter((a, i, all) => !a.startsWith("--") && all[i - 1] !== "--json");
const wetype = process.argv.includes("--wetype");
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** One line in, one line out. */
class Line {
  constructor(sock) {
    this.sock = sock;
    this.waiting = [];
    let buf = "";
    sock.setEncoding("utf8").on("data", (d) => {
      buf += d;
      for (let i; (i = buf.indexOf("\n")) >= 0; buf = buf.slice(i + 1)) this.waiting.shift()?.(buf.slice(0, i));
    });
  }
  /** The answer; it must come within 5 s (an app that quit or hangs ends the run, a wrong answer is only a wrong check). */
  ask(l) {
    return new Promise((r) => {
      const late = setTimeout(() => (console.error(`没有回答：${l.slice(0, 80)}`), process.exit(2)), 5000);
      this.waiting.push((a) => (clearTimeout(late), r(a)));
      this.sock.write(`${l}\n`);
    });
  }
}
async function open(app, file) {
  const path = `${tmpdir()}/${file}`;
  const go = () => new Promise((r) => { const s = connect(path); s.once("connect", () => r(new Line(s))).once("error", () => r(null)); });
  let l = await go();
  if (!l) {
    execFileSync("open", ["-a", `${homedir()}/Applications/${app}.app`]);
    for (let i = 0; i < 40 && !l; i++) (await sleep(150), (l = await go()));
  }
  if (!l) throw new Error(`${app} 没有起来`);
  return l;
}

const CODES = { a: 0, s: 1, d: 2, f: 3, h: 4, g: 5, z: 6, x: 7, c: 8, v: 9, b: 11, q: 12, w: 13, e: 14, r: 15, y: 16, t: 17, 1: 18, 2: 19, 3: 20, 4: 21, 6: 22, 5: 23, "=": 24, 9: 25, 7: 26, "-": 27, 8: 28, 0: 29, "]": 30, o: 31, u: 32, "[": 33, i: 34, p: 35, l: 37, j: 38, "'": 39, k: 40, ";": 41, "\\": 42, ",": 43, "/": 44, n: 45, m: 46, ".": 47, "`": 50, " ": 49, return: 36, tab: 48, delete: 51, esc: 53, left: 123, right: 124, down: 125, up: 126, fdelete: 117 };

export async function start() {
  const keys = await open("Pomelo Keys", "pomelo-keys.sock");
  const line = await open("Pomelo Editor Lab", "pomelo-lab.sock");
  if ((await keys.ask("trusted")) !== "ok true") throw new Error("Pomelo Keys 没有「辅助功能」权限");
  await keys.ask(`target ${LAB}`);
  const L = async (q) => JSON.parse(await line.ask(JSON.stringify(q)));
  lab = L;
  await L({ do: "front" });
  await sleep(300);
  const post = async (l) => {
    let r = await keys.ask(l);
    if (r.startsWith("err front")) {
      await L({ do: "front" });
      await sleep(300);
      r = await keys.ask(l);
    }
    if (!r.startsWith("ok")) throw new Error(`${l}: ${r}`);
  };
  const T = {
    L,
    /** A line as Pomelo Keys takes it. */
    raw: async (l) => (await post(l), await sleep(40)),
    state: () => L({ do: "state" }),
    /** One key, and a moment for it to arrive. */
    key: async (k, mods = "", wait = 22) => (await post(`key ${CODES[k]} ${mods}`), await sleep(wait)),
    type: async (s, wait = 22) => { for (const c of s) await T.key(c, "", wait); },
    click: async (x, y, n = 1, mods = "") => (await post(`click ${x} ${y} ${n} ${mods}`), await sleep(60)),
    drag: async (a, b, mods = "") => (await post(`drag ${a[0]} ${a[1]} ${b[0]} ${b[1]} 12 ${mods}`), await sleep(80)),
    /** Where the mouse is. */
    scroll: async (dy) => (await post(`scroll ${dy} 0`), await sleep(12)),
    source: async (id) => (await L({ do: "source", id }), await sleep(120)),
    load: async (text) => (await L({ do: "load", text }), await sleep(30)),
    /** Until `ok(state)`, or a second has gone by; the last state. */
    until: async (ok, ms = 1000) => {
      const t = Date.now();
      let s;
      do {
        s = await T.state();
        if (ok(s)) return s;
        await sleep(12);
      } while (Date.now() - t < ms);
      return s;
    },
    /** 拼音 letter by letter; the IME must really be composing. */
    compose: async (s) => {
      await T.type(s);
      const now = await T.until((x) => x.marked && x.composing.replace(/[\s']/g, "").length >= s.length);
      if (!now.marked) throw new Error(`没有进入拼字：${s}`);
      return now;
    },
    /** 拼音 and the space that takes the first candidate; what it gave. */
    word: async (s) => {
      const was = await T.state();
      await T.compose(s);
      await T.key(" ");
      const now = await T.until((x) => !x.marked && x.revision !== was.revision);
      return { was, now, got: now.text.slice(was.at, was.at + now.text.length - was.text.length + was.len) };
    },
  };
  return T;
}

// ---------- results ----------

const results = [];
let failed = 0;
/** Asks the lab (set by `start`). */
let lab;
/** `run` n times; it returns null when right, else what was wrong; numbers it pushes into `m` are summed up. */
async function item(id, what, n, run) {
  if (args[2] && !args[2].split(",").some((x) => id.includes(x))) return;
  const m = {};
  const wrong = [];
  for (let k = 0; k < n; k++) {
    let w;
    try {
      w = await run(k, m);
      if (!w && (await lab({ do: "state" })).agree === false) w = "显示的和文档里的不一样";
    } catch (e) {
      w = String(e.message ?? e);
    }
    if (w) wrong.push(`#${k + 1} ${w}`);
  }
  if (wrong.length) failed++;
  const nums = Object.entries(m).map(([k, v]) => `${k} ${Math.min(...v).toFixed(1)}–${Math.max(...v).toFixed(1)}`).join("，");
  results.push({ id, what, times: n, wrong, numbers: m });
  console.log(`${wrong.length ? "✗" : "✓"} ${id} ${what}：${n - wrong.length}/${n}${nums ? `（${nums}）` : ""}`);
  for (const w of wrong.slice(0, 4)) console.log(`    ${w}`);
}
const note = (m, k, v) => (m[k] ??= []).push(v);
const same = (got, want, what = "") => (got === want ? null : `${what}得到 ${JSON.stringify(got)}，应是 ${JSON.stringify(want)}`);

// ---------- gate 1 ----------

const LONG = `https://example.com/${"a".repeat(101)}`;
async function gate1(T, n) {
  await T.source(ABC);
  const P = "甲 **乙丙** 丁 **戊己** 完\n下段第一句话。";
  const box = async (at, len = 1) => T.L({ do: "glyph", at, len });

  await item("M03", "→ ← 穿过两组粗体，每个 * 一站、走开就藏", n, async (k, m) => {
    await T.load(P);
    await T.L({ do: "select", at: 0 });
    const before = [await box(4), await box(P.indexOf("下段"))];
    const stops = [];
    for (let i = 0; i < 20; i++) (await T.key("right"), stops.push((await T.state()).at));
    const line = P.indexOf("\n");
    for (let i = 0; i < 20 && i < line; i++) if (stops[i] !== i + 1) return `第 ${i + 1} 下停在 ${stops[i]}`;
    await T.L({ do: "select", at: 0 });
    await T.key("right"), await T.key("right"); // the outer edge of **乙丙**
    let s = await T.state();
    if (!s.ends.includes(2)) return "碰到外沿没有露出";
    const after = [await box(4), await box(P.indexOf("下段"))];
    note(m, "露出时「乙」右移", after[0].x - before[0].x), note(m, "下段纵移", after[1].y - before[1].y);
    for (let i = 0; i < 7; i++) await T.key("right");
    const away = await box(4);
    note(m, "走开后「乙」", away.x - before[0].x);
    if (Math.abs(away.x - before[0].x) > 0.6) return "走开后没藏回去";
    for (let i = 8; i >= 0; i--) if ((await T.key("left"), (s = await T.state()).at !== i)) return `← 停在 ${s.at}，应是 ${i}`;
    return s.text === P ? null : "字变了";
  });

  await item("M04", "点藏着星号的「乙丙」中间", n, async (k, m) => {
    await T.load(P);
    await T.L({ do: "select", at: P.length });
    const a = await box(4), b = await box(5), d = await box(P.indexOf("下段"));
    await T.click(b.x + (k % 3) - 1, a.y + a.h / 2);
    const s = await T.state();
    const a2 = await box(4), d2 = await box(P.indexOf("下段"));
    note(m, "「乙」右移", a2.x - a.x), note(m, "下段纵移", d2.y - d.y);
    if (s.at !== 5 || s.len) return `光标在 ${s.at}+${s.len}，应是 5`;
    await T.key("delete");
    const t = (await T.state()).text;
    await T.key("z", "cmd");
    return same(t, P.replace("乙丙", "丙"), "⌫ 后") ?? same((await T.state()).text, P, "⌘Z 后");
  });

  await item("M04b", "点「甲 」和「乙」之间的两侧", n, async (k) => {
    await T.load(P);
    await T.L({ do: "select", at: P.length });
    const a = await box(4);
    await T.click(k % 2 ? a.x + 2.5 : a.x - 1.5, a.y + a.h / 2);
    return same((await T.state()).at, k % 2 ? 4 : 2, "光标");
  });

  const link = `前面 [乙丙](${LONG})\n下一段。`;
  await item("M05", "→ 走进链接，地址一站", n, async (k, m) => {
    await T.load(link);
    await T.L({ do: "select", at: 2 });
    const d = await box(link.indexOf("下一"));
    const want = [3, 4, 5, 6, 7, 8, 8 + LONG.length, 9 + LONG.length];
    for (const w of want) if ((await T.key("right"), (await T.state()).at !== w)) return `停在 ${(await T.state()).at}，应是 ${w}`;
    note(m, "下段纵移", (await box(link.indexOf("下一"))).y - d.y);
    for (const w of [...want].reverse().slice(1)) if ((await T.key("left"), (await T.state()).at !== w)) return `← 停在 ${(await T.state()).at}，应是 ${w}`;
    // ⌫ after the closing ) takes only it; the address reads as written
    await T.L({ do: "select", at: 9 + LONG.length });
    await T.key("delete");
    const t = (await T.state()).text;
    await T.key("z", "cmd");
    return same(t, link.replace(")\n", "\n"), "删 ) 后") ?? same((await T.state()).text, link, "⌘Z 后");
  });

  // (the lab has a board of its own: the system's is the user's)
  const clip = async () => (await T.L({ do: "board" })).string;
  for (const [id, back] of [["M06", false], ["M07", true]])
    await item(id, `${back ? "从右往左" : "从左往右"}拖过链接，复制`, n, async () => {
      const text = `前面 [乙丙](${LONG}) 后面\n下一段。`;
      await T.load(text);
      await T.L({ do: "select", at: text.length });
      const a = await box(1), b = await box(text.indexOf("后面"));
      const [p, q] = [[a.x + 1, a.y + a.h / 2], [b.x + b.w - 1, b.y + b.h / 2]];
      await T.drag(...(back ? [q, p] : [p, q]));
      await T.key("c", "cmd", 60);
      const s = await T.state();
      if (s.backward !== back) return "选区的方向不对";
      return same(await clip(), text.slice(1, text.indexOf("后面") + 1));
    });

  await item("M06b", "从粗体中间拖到外面，复制补全", n, async (k) => {
    await T.load(P);
    await T.L({ do: "select", at: P.length });
    const a = await box(5), b = await box(9);
    const [p, q] = [[a.x + 1.5, a.y + a.h / 2], [b.x + b.w - 1, b.y + b.h / 2]];
    await T.drag(...(k % 2 ? [q, p] : [p, q]));
    await T.key("c", "cmd", 60);
    return same(await clip(), "**丙** 丁");
  });

  const H = "上段\n## 乙丙\n下段";
  await item("M08", "进标题：字不动，## 一站", n, async (k, m) => {
    await T.load(H);
    await T.L({ do: "select", at: H.length });
    const a = await box(6);
    await T.key("up");
    const b = await box(6);
    note(m, "标题字横移", b.x - a.x);
    await T.key("left", "cmd");
    const s0 = await T.state();
    await T.L({ do: "select", at: 6 });
    await T.key("left");
    const s = await T.state();
    if (s.at !== 3) return `行首再 ← 停在 ${s.at}，应是 3`;
    await T.key("right");
    if ((await T.state()).at !== 6) return "→ 没有一步过去";
    await T.key("delete");
    const t = (await T.state()).text;
    await T.key("z", "cmd");
    return same(t, "上段\n乙丙\n下段", "⌫") ?? same((await T.state()).text, H, "⌘Z") ?? (s0.at === 3 || s0.at === 6 ? null : `⌘← 到了 ${s0.at}`);
  });

  await item("M09", "选中字打括号", n, async () => {
    await T.load("甲 乙丙 丁");
    await T.L({ do: "select", at: 2, len: 2 });
    await T.key("9", "shift");
    const s = await T.state();
    await T.key("z", "cmd");
    const z = await T.state();
    return same(s.text, "甲 (乙丙) 丁") ?? (s.at === 3 && s.len === 2 ? null : "字没有还选着") ?? same(z.text, "甲 乙丙 丁", "⌘Z") ?? (z.at === 2 && z.len === 2 ? null : "选区没还原");
  });

  const M10 = "第一段末字\n\n8. 八\n9. 九\n   续行\n尾";
  await item("M10", "⇧↓ 一次一个视觉行", n, async () => {
    await T.load(M10);
    await T.L({ do: "select", at: 0 });
    const ends = [];
    for (let i = 0; i < 6; i++) (await T.key("down", "shift"), ends.push((await T.state()).len));
    await T.key("c", "cmd", 60);
    const got = await clip();
    const back = [];
    for (let i = 0; i < 5; i++) (await T.key("up", "shift"), back.push((await T.state()).len));
    if (new Set(ends).size !== 6) return `终点 ${ends}`;
    return same(got, M10) ?? (back[4] === 0 || back[4] < 6 ? null : `退回来 ${back}`);
  });

  await item("M11", "从粗体中间跨段删", n, async () => {
    const t = "甲 **乙丙**\n丁戊";
    await T.load(t);
    await T.L({ do: "select", at: 5, len: 5 });
    await T.key("delete");
    const s = await T.state();
    await T.key("z", "cmd");
    const z = await T.state();
    return same(s.text, "甲 **乙戊") ?? same(s.at, 5, "光标") ?? same(z.text, t, "⌘Z") ?? same(`${z.at}+${z.len}`, "5+5", "选区");
  });

  await item("M12", "⌫ 组合表情一次删掉", n, async () => {
    const t = "甲👩🏽‍💻乙";
    await T.load(t);
    await T.L({ do: "select", at: t.length - 1 });
    await T.key("delete");
    const s = await T.state();
    await T.key("z", "cmd");
    return same(s.text, "甲乙") ?? same((await T.state()).text, t, "⌘Z");
  });

  const L1 = "一二三四五六七八九十\n- 甲乙丙丁戊己庚辛壬癸\n短\n一二三四五六七八九十";
  await item("L01", "↓ 按横坐标落到列表里", n, async (k, m) => {
    await T.load(L1);
    await T.L({ do: "select", at: 6 });
    const x = (await T.L({ do: "place", at: 6 })).x;
    await T.key("down");
    const s = await T.state();
    note(m, "横差", (await T.L({ do: "place", at: s.at })).x - x);
    await T.key("up");
    return same((await T.state()).at, 6, "↑ 回来");
  });
  await item("L02", "经过短行也记得原来的位置", n, async () => {
    await T.load(L1);
    await T.L({ do: "select", at: 6 });
    for (let i = 0; i < 3; i++) await T.key("down");
    const far = (await T.state()).at - L1.lastIndexOf("\n") - 1;
    for (let i = 0; i < 3; i++) await T.key("up");
    return same(far, 6, "第四行") ?? same((await T.state()).at, 6, "回来");
  });
}

// ---------- gate 2 ----------

const PLACES = [
  ["普通段", "甲乙丙。\n尾", 2],
  ["粗体边", "甲 **乙丙** 丁\n尾", 6],
  ["链接边", "甲 [乙丙](https://example.com/x) 丁\n尾", 5],
  ["空列表", "- 上\n- \n尾", 6],
  ["有序项", "8. 甲\n9. 乙\n尾", 4],
  ["表上一行", "\n| 甲 | 乙 |\n| --- | --- |\n| A2 | B2 |\n尾", 0],
];
async function gate2(T, n) {
  const ime = wetype ? WETYPE : PINYIN;
  await T.source(ime);
  for (const [name, text, at] of PLACES)
    await item(`拼音-${name}`, "上屏、退格、Esc、数字、回车、盖选区、切走，轮着来", n, async (k) => {
      await T.load(text);
      await T.L({ do: "select", at });
      const head = text.slice(0, at), tail = text.slice(at);
      const whole = (s, mid) => same(s.text, head + mid + tail);
      const undone = async () => (await T.key("z", "cmd", 40), same((await T.state()).text, text, "⌘Z 后"));
      switch (k % 7) {
        case 0: { // 空格上屏
          const { now, got } = await T.word("zhongwen");
          if (!/^\p{Script=Han}+$/u.test(got)) return `上屏的是 ${JSON.stringify(got)}`;
          return whole(now, got) ?? same(now.at, at + got.length, "光标") ?? (await undone());
        }
        case 1: { // 退掉两个字母再补
          await T.compose("zhongw");
          await T.key("delete");
          await T.type("wen");
          await T.key(" ");
          const s = await T.until((x) => !x.marked && x.text !== text);
          const got = s.text.slice(at, s.text.length - tail.length);
          return whole(s, got) ?? (/^\p{Script=Han}+$/u.test(got) ? null : `上屏的是 ${got}`) ?? (await undone());
        }
        case 2: { // Esc：什么都不留
          await T.compose("shurufa");
          for (let i = 0; i < 3 && (await T.state()).marked; i++) await T.key("esc", "", 50);
          const s = await T.state();
          return same(s.text, text, "Esc 后") ?? same(s.past, 0, "多了空的一步：");
        }
        case 3: { // 数字选词
          await T.compose("zhong");
          await sleep(120);
          await T.key("2");
          const s = await T.until((x) => !x.marked && x.text !== text);
          const got = s.text.slice(at, s.text.length - tail.length);
          return whole(s, got) ?? (got.length ? null : "没有字") ?? (await undone());
        }
        case 4: { // 回车只上屏字母，再一次才换行 / 续项
          await T.compose("zhongwen");
          await T.key("return", "", 60);
          const s = await T.until((x) => !x.marked && x.text !== text);
          const bad = whole(s, "zhongwen");
          if (bad) return bad;
          await T.key("return", "", 40);
          const t = await T.state();
          const next = name === "空列表" ? "\n- " : name === "有序项" ? "\n9. " : "\n";
          const want = head + "zhongwen" + next + (name === "有序项" ? tail.replace("9. 乙", "10. 乙") : tail);
          if (t.text !== want) return same(t.text, want, "第二次回车");
          await T.key("z", "cmd", 40);
          return whole(await T.state(), "zhongwen") ?? (await undone());
        }
        case 5: { // 盖掉选着的字；再 ⌘Z 选区还原
          if (!/[甲乙上]/.test(text[at - 1] ?? "")) return null;
          await T.L({ do: "select", at: at - 1, len: 1 });
          await T.compose("ni");
          await T.key("z", "cmd", 60);
          let s = await T.state();
          if (s.marked || s.text !== text || s.at !== at - 1 || s.len !== 1 || s.past) return `拼字中 ⌘Z：${JSON.stringify([s.marked, s.text, s.at, s.len, s.past])}`;
          await T.compose("ni");
          await T.key(" ");
          s = await T.until((x) => !x.marked && x.text !== text);
          if (s.text.length !== text.length || s.text.slice(at) !== tail) return same(s.text, "盖掉一个字", "");
          return await undone();
        }
        default: { // 切走再回来，拼音还在或已按字母上屏，都不许丢
          await T.compose("zhongwen");
          execFileSync("open", ["-a", "TextEdit"]);
          await sleep(500);
          await T.L({ do: "front" });
          await sleep(400);
          if ((await T.state()).marked) await T.key(" ", "", 80);
          const s = await T.until((x) => !x.marked);
          const got = s.text.slice(at, s.text.length - tail.length);
          return whole(s, got) ?? (got ? null : "拼的字丢了") ?? (await undone());
        }
      }
    });

  const back = async () => (await T.key("z", "cmd", 30), await T.state());
  await item("I06", "拼字中 ⌘Z 只取消拼着的", Math.max(3, Math.ceil(n / 5)), async () => {
    await T.load("甲");
    await T.L({ do: "select", at: 1 });
    const { now } = await T.word("wo");
    await T.compose("ni");
    let s = await back();
    if (s.marked || s.text !== now.text) return `拼字中 ⌘Z 后 ${s.text}（还在拼：${s.marked}）`;
    s = await back();
    return same(s.text, "甲", "再 ⌘Z") ?? (await T.key("z", "cmd,shift", 30), same((await T.state()).text, now.text, "重做"));
  });
  await item("I08", "拼着字点正文别处：留在原处一遍，接着在新地方写", Math.max(4, Math.ceil(n / 5)), async (k) => {
    // (what is clicked is well under the line written: the candidates' window lies on the next few)
    const t = "甲乙丙\n\n\n\n\n\n- 丁戊己\n尾巴";
    await T.load(t);
    await T.L({ do: "select", at: 1 });
    await T.compose("wen");
    const to = [t.indexOf("己"), t.length, 0, t.indexOf("戊")][k % 4];
    const p = await T.L({ do: "place", at: to });
    await T.click(p.x + (to === 0 ? 1 : 0), p.y + p.h / 2);
    await sleep(120);
    const s = await T.state();
    const got = s.text.slice(1, s.text.length - t.length + 1);
    if (!/^(wen|\p{Script=Han}+)$/u.test(got) || s.text !== `甲${got}${t.slice(1)}`) return `成了 ${JSON.stringify(s.text)}`;
    const w = await T.word("wo");
    return same(w.now.text, s.text.slice(0, s.at) + w.got + s.text.slice(s.at), "接着写") ?? (w.got ? null : "没写进去");
  });
  await item("I10", "连着确认 30 次，一次 ⌘Z 只退一段", 2, async (k, m) => {
    await T.load("");
    for (let i = 0; i < 30; i++) await T.word("wo");
    let s = await T.state();
    const full = s.text;
    const left = [];
    while (s.text && left.length < 40) (s = await back()), left.push(s.text.length);
    note(m, "⌘Z 次数", left.length);
    for (let i = 0; i < left.length; i++) await T.key("z", "cmd,shift", 30);
    if (left[0] === 0) return "一次撤光了";
    return same(left.join(), full.length === 30 ? "20,0" : left.join(), "每次剩下") ?? same((await T.state()).text, full, "重做");
  });
  await item("I11", "停 3 秒切开；拼字花的时间不算", 2, async (k) => {
    await T.load("");
    await T.word("wo");
    if (k % 2) {
      await T.compose("ni");
      await sleep(3000);
      await T.key(" ");
      await T.until((x) => !x.marked);
      return same((await back()).text, "", "拼字拼了 3 秒，⌘Z");
    }
    await sleep(3000);
    await T.word("wo");
    return same((await back()).text.length, 1, "停了 3 秒，⌘Z 剩");
  });
  await item("I12", "句号切开，归前一段", 2, async () => {
    await T.load("");
    await T.word("wo");
    await T.key(".", "", 60);
    const s = await T.word("ni");
    if (!s.was.text.endsWith("。")) return `没打出句号：${s.was.text}`;
    return same((await back()).text, s.was.text, "⌘Z");
  });
  await T.source(ABC);
  await item("I13", "英文连打 60 个字母", 2, async (k, m) => {
    await T.load("");
    await T.type("abcdefghijklmnopqrstabcdefghijklmnopqrstabcdefghijklmnopqrst".slice(0, 60), 12);
    let s = await T.until((x) => x.text.length === 60);
    const left = [];
    while (s.text && left.length < 80) (s = await back()), left.push(s.text.length);
    note(m, "⌘Z 次数", left.length);
    return same(left.join(), "40,20,0", "每次剩下");
  });
  await item("I14", "移动光标切开", 2, async () => {
    await T.load("");
    await T.type("ab");
    await T.key("left");
    await T.type("c");
    const s = await back();
    return same(s.text, "ab") ?? same(s.at, 1, "光标") ?? same((await back()).text, "");
  });
}

// ---------- one cell ----------

const TABLE = "前\n| 甲 | 乙 | 丙 |\n| --- | :-: | --- |\n| A2 | B2 | C2 |\n|A3|  | 有\\|竖线 |\n后";
async function cell(T, n) {
  await T.source(wetype ? WETYPE : PINYIN);
  const at = async (row, column) => { const r = await T.L({ do: "cell", row, column }); return [r.x + r.w / 2, r.y + r.h / 2]; };
  await item("T02", "点进格子打拼音，只动那一格", n, async () => {
    await T.load(TABLE);
    await T.click(...(await at(1, 1)));
    await T.key("right", "cmd");
    const { now, got } = await T.word("zhongwen");
    await T.key("z", "cmd", 40);
    return same(now.text, TABLE.replace("B2", `B2${got}`)) ?? same((await T.state()).text, TABLE, "⌘Z");
  });
  await item("T03", "拼完 Tab 到下一格，全选；一直走到加行", n, async () => {
    await T.load(TABLE);
    await T.click(...(await at(1, 0)));
    await T.word("wo");
    const seen = [];
    for (let i = 0; i < 6; i++) (await T.key("tab", "", 40), seen.push((await T.state()).cell?.join("")));
    const s = await T.state();
    for (let i = 0; i < 2; i++) await T.key("z", "cmd", 40);
    return same(seen.join(), "11,12,20,21,22,30") ?? same(s.text.split("\n").length, TABLE.split("\n").length + 1, "行数") ?? same((await T.state()).text, TABLE, "⌘Z 两次");
  });
  await item("T22", "拼着字点另一格：只写一遍、留在原格、接着能写", n, async (k) => {
    await T.load(TABLE);
    await T.click(...(await at(1, 1)));
    await T.key("right", "cmd");
    await T.compose("wen");
    // (not the cell below: the IME's candidates lie over it)
    const [r, c] = [[1, 0], [0, 1], [1, 2]][k % 3];
    await T.click(...(await at(r, c)));
    const s = await T.until((x) => !x.marked && x.text !== TABLE);
    const typed = s.text.split("\n")[3].split("|")[2].trim().slice(2);
    if (!/^(wen|\p{Script=Han})$/u.test(typed)) return `B2 后面写成了 ${typed}：${JSON.stringify({ ...s, text: s.text === TABLE ? "没变" : s.text })}`;
    const one = TABLE.replace("B2", `B2${typed}`);
    if (s.text !== one) return same(s.text, one, "换格后");
    if (s.focus !== "cell" || s.cell?.join() !== `${r},${c}`) return `焦点在 ${s.focus} ${s.cell}`;
    const { was, now, got } = await T.word("wo");
    const row = one.split("\n").slice(0, r ? r + 2 : 1).join("\n").length + 1; // where its row starts
    return same(now.text, one.slice(0, was.at) + got + one.slice(was.at), "接着写") ?? (now.text.indexOf(got, row) === was.at && got ? null : "写到别处了");
  });
  await item("T25", "格里打英文：空格、反斜杠、竖线都在，邻格不动", n, async () => {
    await T.source(ABC);
    await T.load(TABLE);
    await T.click(...(await at(1, 0)));
    await T.key("right", "cmd");
    for (const l of " hi you ") await T.key(l);
    await T.key("\\", "shift");
    await T.key("\\");
    await sleep(60);
    const s = await T.state();
    await T.source(PINYIN);
    return same(s.text, TABLE.replace("| A2 |", "| A2 hi you \\|\\ |"), "打完");
  });
  await item("T24", "改格子 → 加行 → 回正文写，撤三次重做三次", n, async () => {
    await T.load(TABLE);
    await T.click(...(await at(2, 1)));
    const one = (await T.word("wo")).now.text;
    await T.key("tab", "", 40), await T.key("tab", "", 40);
    const two = (await T.state()).text;
    await T.L({ do: "select", at: two.length });
    const three = (await T.word("ni")).now.text;
    const seen = [];
    for (let i = 0; i < 3; i++) (await T.key("z", "cmd", 40), seen.push((await T.state()).text));
    const again = [];
    for (let i = 0; i < 3; i++) (await T.key("z", "cmd,shift", 40), again.push((await T.state()).text));
    return same(JSON.stringify(seen), JSON.stringify([two, one, TABLE]), "撤销") ?? same(JSON.stringify(again), JSON.stringify([one, two, three]), "重做");
  });
}

// ---------- gate 3: a table as one writes in it ----------

/** Text, its rows as cells' words (`\\n`: a break in the cell). */
const rowsOf = (t) => t.split("\n").filter((l) => l.trimStart().startsWith("|")).filter((_, i) => i !== 1).map((l) => l.trim().replace(/^\||\|$/g, "").split(/(?<!\\)\|/).map((x) => x.trim()));
const mid = (r) => [r.x + r.w / 2, r.y + r.h / 2];
const WIDE = `宽表前\n| ${["一", "二", "三", "四", "五", "六", "七", "八"].map((c) => c.repeat(9)).join(" | ")} |\n|${" --- |".repeat(8)}\n${[1, 2, 3].map((r) => `| ${[1, 2, 3, 4, 5, 6, 7, 8].map((c) => `第${r}行第${c}列的几个字`).join(" | ")} |`).join("\n")}\n宽表后`;
const BIG = `大表前\n| 甲 | 乙 | 丙 | 丁 | 戊 | 己 |\n|${" --- |".repeat(6)}\n${Array.from({ length: 600 }, (_, r) => `| ${[1, 2, 3, 4, 5, 6].map((c) => `${r + 1}-${c}`).join(" | ")} |`).join("\n")}\n大表后`;

async function gate3(T, n) {
  await T.source(ABC);
  const cellAt = async (row, column) => mid(await T.L({ do: "cell", row, column }));
  const click = async (row, column, mods) => T.click(...(await cellAt(row, column)), 1, mods);
  const put = (r, c, w, t = TABLE) => { const l = t.split("\n"), i = 1 + (r ? r + 1 : 0); const x = l[i].split(/(?<!\\)\|/); const old = x[c + 1].trim(); x[c + 1] = old ? x[c + 1].replace(old, w) : w; l[i] = x.join("|"); return l.join("\n"); };
  const where = (s) => (s.focus === "cell" ? s.cell?.join() : s.focus);
  const undone = async (times, want = TABLE) => { for (let i = 0; i < times; i++) await T.key("z", "cmd", 40); return same((await T.state()).text, want, `⌘Z ${times} 次`); };
  const pinyin = async (run) => { await T.source(wetype ? WETYPE : PINYIN); try { return await run(); } finally { await T.source(ABC); } };

  await item("G3a", "改左格再点空右格，接着写", n, async (k) => {
    await T.load(TABLE);
    await click(2, 0);
    await T.key("right", "cmd");
    await T.type("ab");
    await click(2, 1);
    const s = await T.until((x) => x.cell?.join() === "2,1");
    if (where(s) !== "2,1") return `焦点在 ${where(s)}`;
    const w = k % 2 ? "cd" : (await pinyin(() => T.word("zhong"))).got;
    if (k % 2) await T.type(w);
    const now = (await T.until((x) => x.text.includes(w))).text;
    return same(JSON.stringify(rowsOf(now)), JSON.stringify([["甲", "乙", "丙"], ["A2", "B2", "C2"], ["A3ab", w, "有\\|竖线"]])) ?? same(now.split("\n")[3], TABLE.split("\n")[3], "没碰的那行");
  });
  await item("G3b", "拼着字换格（点、来回）", n, (k) => pinyin(async () => {
    await T.load(TABLE);
    await click(1, 1);
    await T.key("right", "cmd");
    await T.compose("wen");
    await click(1, 2);
    let s = await T.until((x) => !x.marked && where(x) === "1,2");
    const typed = s.text.split("\n")[3].split("|")[2].trim().slice(2);
    if (!/^(wen|\p{Script=Han})$/u.test(typed)) return `B2 后面写成了 ${typed}`;
    await T.key("right", "cmd");
    await T.compose("ni");
    await click(1, 1);
    s = await T.until((x) => !x.marked && where(x) === "1,1");
    const back = s.text.split("\n")[3].split("|")[3].trim().slice(2);
    if (!/^(ni|\p{Script=Han})$/u.test(back)) return `C2 后面写成了 ${back}`;
    return same(s.text, TABLE.replace("B2", `B2${typed}`).replace("C2", `C2${back}`));
  }));
  await item("G3c", "点折行中间的字，光标就在那个字旁边", n, async (k) => {
    const long = "这一格里有很多很多字会折成好几行好让我们点中间的某个字看看光标落在哪里再写一个字进去试试看行不行";
    const t = TABLE.replace("B2", long);
    await T.load(t);
    const i = 3 + ((k * 7) % (long.length - 6));
    const g = await T.L({ do: "cellGlyph", row: 1, column: 1, at: i, len: 1 });
    await T.click(g.x + 2, g.y + g.h / 2);
    await T.type("x");
    const s = await T.until((x) => x.text !== t);
    return same(s.text, t.replace(long, long.slice(0, i) + "x" + long.slice(i)));
  });
  await item("G3d", "宽表横滚到最右，拼音写进那一格，候选贴着它", n, (k, m) => pinyin(async () => {
    await T.load(WIDE);
    const r = await T.L({ do: "cell", row: 2, column: 7 });
    await T.click(...mid(r));
    await T.key("right", "cmd");
    const c = await T.compose("zhongwen");
    const now = await T.L({ do: "cell", row: 2, column: 7 });
    const dx = c.candidate.x - now.x, dy = c.candidate.y - now.y;
    note(m, "候选离格左", dx), note(m, "候选离格上", dy);
    if (dx < -2 || dx > now.w + 2 || dy < -2 || dy > now.h + 40) return `候选在 ${dx.toFixed(0)},${dy.toFixed(0)}`;
    if (!(c.tableScroll > 0)) return "没横滚";
    await T.key(" ");
    const s = await T.until((x) => !x.marked && x.text !== WIDE);
    const got = s.text.length - WIDE.length;
    return same(s.text, WIDE.replace("第2行第8列的几个字", `第2行第8列的几个字${s.text.split("\n")[4].match(/第8列的几个字(.*?) \|/)[1]}`)) ?? (got > 0 ? null : "没写进去");
  }));
  await item("T04", "⇧Tab 回去并全选；首格不动；末格 Tab 加行", n, async () => {
    await T.load(TABLE);
    await click(1, 0);
    await T.key("tab", "shift", 40);
    const a = await T.state();
    await T.key("tab", "shift", 40), await T.key("tab", "shift", 40), await T.key("tab", "shift", 40);
    const b = await T.state();
    return same(where(a), "0,2") ?? same(a.len, 1, "选中的字数") ?? same(where(b), "0,0") ?? same(b.text, TABLE);
  });
  await item("T06", "⇧↩ 格内换行（存 <br>），行变高，一步撤销", n, async () => {
    await T.load(TABLE);
    const was = await T.L({ do: "cell", row: 1, column: 1 });
    await click(1, 1);
    await T.key("left", "cmd"), await T.key("right");
    await T.key("return", "shift", 50);
    const s = await T.state();
    const now = await T.L({ do: "cell", row: 1, column: 1 });
    if (now.h < was.h + 15) return `行没变高：${was.h} → ${now.h}`;
    await T.key("delete", "", 40);
    return same(s.text, TABLE.replace("B2", "B<br>2")) ?? same((await T.state()).text, TABLE, "⌫") ?? (await undone(2));
  });
  await item("T0R", "↩ 到下一行同一列；末行有字加一行到第一格；空末行退出表格", n, async () => {
    await T.load(TABLE);
    await click(1, 2);
    await T.key("return", "", 40);
    const a = where(await T.state());
    await T.key("return", "", 40);
    const b = await T.state();
    await T.key("return", "", 40);
    const c = await T.state();
    return same(a, "2,2") ?? same(where(b), "3,0") ?? same(b.text.split("\n").length, 7, "行数") ?? same(where(c), "body") ?? same(c.text, TABLE.replace("\n后", "\n\n后")) ?? same(c.at, TABLE.length - 1, "光标") ?? (await undone(2));
  });
  await item("T08", "↓ 先走格内的行，再到下面一格，最后出表；↑ 回来，横坐标不变", n, async () => {
    const t = TABLE.replace("B2", "第一行<br>第二行");
    await T.load(t);
    const g = await T.L({ do: "cellGlyph", row: 1, column: 1, at: 1, len: 1 });
    await T.click(g.x + 1, g.y + g.h / 2);
    const seen = [];
    for (let i = 0; i < 3; i++) { await T.key("down", "", 40); const s = await T.state(); seen.push(where(s)); }
    for (let i = 0; i < 3; i++) { await T.key("up", "", 40); const s = await T.state(); seen.push(where(s)); }
    await T.type("x");
    return same(seen.join(" "), "1,1 2,1 body 2,1 1,1 1,1") ?? same((await T.until((x) => x.text !== t)).text, t.replace("第一行", "第x一行"));
  });
  await item("T09", "格首 ← 、格末 → 到旁边一格；表头表尾走到表边", n, async () => {
    await T.load(TABLE);
    await click(1, 1);
    await T.key("left", "cmd"), await T.key("left", "", 40);
    const a = await T.state();
    await T.key("right", "", 40);
    const b = await T.state();
    await click(0, 0);
    await T.key("left", "cmd"), await T.key("left", "", 40);
    const c = await T.state();
    await T.key("right", "", 40);
    const d = await T.state();
    await click(2, 2);
    await T.key("right", "cmd"), await T.key("right", "", 40);
    const e = await T.state();
    await T.key("left", "", 40);
    const f = await T.state();
    return same([a, b, c, d, e, f].map(where).join(" "), "1,0 1,1 body 0,0 body 2,2") ?? same(c.at, 2, "表左边") ?? same(e.at, TABLE.length - 2, "表右边") ?? same(f.text, TABLE);
  });
  await item("T0E", "表边上：打字另起一行，⌫ 删整张表，一步撤销", n, async () => {
    await T.load(TABLE);
    await T.L({ do: "select", at: TABLE.length - 2 });
    await T.type("x");
    const a = (await T.state()).text;
    const back = await undone(1);
    await T.key("delete", "", 40);
    const b = (await T.state()).text;
    return same(a, TABLE.replace("\n后", "\nx\n后")) ?? back ?? (b.includes("|") ? "表没删掉" : null) ?? (await undone(1));
  });
  await item("T10", "拖着选几格是矩形；复制成整的小表；⌫ 清空；剪切；打字只换起点", n, async (k) => {
    await T.load(TABLE);
    const [a, b] = k % 2 ? [[2, 1], [1, 0]] : [[1, 0], [2, 1]];
    // (a press on words that are selected, as an undo leaves them, would drag them away)
    const pick = async () => (await T.click(...(await cellAt(1, 2))), await T.drag(await cellAt(...a), await cellAt(...b)));
    await pick();
    const s = await T.state();
    await T.key("c", "cmd", 40);
    const board = await T.L({ do: "board" });
    await T.key("delete", "", 40);
    const gone = (await T.state()).text;
    const u = await undone(1);
    await pick();
    await T.key("x", "cmd", 40);
    const cut = await T.L({ do: "board" }), left = (await T.state()).text;
    const u2 = await undone(1);
    await pick();
    await T.type("q");
    const typed = rowsOf((await T.state()).text);
    const want = [["甲", "乙", "丙"], ["A2", "B2", "C2"], ["A3", "", "有\\|竖线"]];
    want[a[0]][a[1]] = "q";
    return same(JSON.stringify(s.picked), "[1,0,2,1]", "选中的") ?? same(board.string, "| A2 | B2 |\n| --- | :---: |\n|A3|  |", "复制") ?? (/<th[^>]*>A2<\/th>/.test(board.html ?? "") && /<td[^>]*>A3<\/td>/.test(board.html) ? null : `HTML：${board.html}`) ?? same(JSON.stringify(rowsOf(gone)), JSON.stringify([["甲", "乙", "丙"], ["", "", "C2"], ["", "", "有\\|竖线"]]), "清空") ?? u ?? same(cut.string, board.string, "剪切") ?? same(left, gone, "剪切后") ?? u2 ?? same(JSON.stringify(typed), JSON.stringify(want), "打字") ?? (await undone(1));
  });
  await item("T10b", "选了几格再拼音：只换起点那格", n, () => pinyin(async () => {
    await T.load(TABLE);
    await T.drag(await cellAt(1, 1), await cellAt(2, 2));
    await T.word("wo");
    const s = await T.state();
    const got = rowsOf(s.text)[1][1];
    return same(s.text, put(1, 1, got)) ?? (/^\p{Script=Han}$/u.test(got) ? null : `写成了 ${got}`) ?? (await undone(1));
  }));
  await item("T13", "⌃⌘ 方向键加行加列，⌃⌘⌫ 删行，⌃⇧⌘⌫ 删列，各一步撤销", n, async (k) => {
    await T.load(TABLE);
    await click(1, 1);
    const [key, mods, to, rows] = [["down", "cmd,ctrl", "2,1", 1], ["up", "cmd,ctrl", "1,1", 1], ["right", "cmd,ctrl", "1,2", 0], ["left", "cmd,ctrl", "1,1", 0], ["delete", "cmd,ctrl", "1,1", -1], ["delete", "cmd,ctrl,shift", "1,1", 0]][k % 6];
    await T.key(key, mods, 60);
    const s = await T.state();
    const cols = rowsOf(s.text)[1].length;
    return same(where(s), to) ?? same(s.text.split("\n").length, 6 + rows, "行数") ?? same(cols, k % 6 === 2 || k % 6 === 3 ? 4 : k % 6 === 5 ? 2 : 3, "列数") ?? (await undone(1));
  });
  await item("T14", "菜单里加一列（⌃ 点按、右键轮着），接着在格里、正文里打拼音：当场看得见，表还在", n, async (k) => {
    await T.load(TABLE);
    await click(1, 1);
    const open = async (p) => (await (k % 2 ? T.raw(`rclick ${p[0]} ${p[1]}`) : T.click(...p, 1, "ctrl")), await sleep(350));
    await open(await cellAt(1, 1));
    for (let i = 0; i < 4; i++) await T.key("down", "", 50);
    await T.key("return", "", 400);
    const s = await T.state();
    const bad = same(where(s), "1,2") ?? same(rowsOf(s.text)[1].length, 4, "列数");
    if (bad) return bad;
    // (keys that lie in the queue never compose: `compose` says so)
    await T.source(wetype ? WETYPE : PINYIN);
    try {
      await T.compose("ceshi");
      await click(0, 0);
      await sleep(80);
      const a = await T.state();
      if (rowsOf(a.text)[1].length !== 4 || !/ce.?shi/.test(a.text)) return `点到别的格：${JSON.stringify(a.text)}`;
      const g = await T.L({ do: "glyph", at: 0, len: 1 });
      await open([g.x + 2, g.y + g.h / 2]);
      await T.key("esc", "", 300);
      await T.compose("ni");
      await T.key(" ", "", 80);
      const b = await T.state();
      return same(where(b), "body") ?? same(rowsOf(b.text)[1].length, 4, "正文里打字后的列数");
    } finally {
      await T.source(ABC);
    }
  });
  await item("T19", "拖列线：只改那一列的横线，重开后宽度差 ≤ 1pt，一步撤销", n, async (k, m) => {
    await T.load(TABLE);
    const l = await T.L({ do: "columnLine", column: k % 3 });
    await T.drag([l.x, l.y], [l.x + 40 + (k % 5) * 13, l.y]);
    await sleep(60);
    const s = await T.state();
    const w = (await T.L({ do: "cell", row: 1, column: k % 3 })).w;
    const rule = (t) => t.split("\n")[2].split("|");
    if (s.text === TABLE) return "没写进去";
    const other = rule(s.text).filter((_, i) => i !== (k % 3) + 1).join("|");
    const u = await undone(1);
    await T.load(s.text);
    const again = (await T.L({ do: "cell", row: 1, column: k % 3 })).w;
    note(m, "差", Math.abs(again - w));
    return same(other, rule(TABLE).filter((_, i) => i !== (k % 3) + 1).join("|"), "别的列") ?? same(s.text.split("\n").filter((_, i) => i !== 2).join("\n"), TABLE.split("\n").filter((_, i) => i !== 2).join("\n"), "别的行") ?? (Math.abs(again - w) > 1 ? `宽 ${w} 重开 ${again}` : null) ?? u;
  });
  await item("T26", "600 行的表：顶上、底下各写一格，光标在点的格，页面不跳", Math.max(2, Math.ceil(n / 5)), async (k, m) => {
    await T.load(BIG);
    const row = k % 2 ? 600 : 1;
    const p = await cellAt(row, 3);
    const was = await T.state();
    await T.click(...p);
    await T.key("right", "cmd");
    const t0 = Date.now();
    await T.type("ab", 0);
    const s = await T.until((x) => x.text !== BIG && x.text.length === BIG.length + 2);
    note(m, "写两个字 ms", Date.now() - t0);
    if (Math.abs(s.scroll - was.scroll) > 1) return `页面滚了 ${s.scroll - was.scroll}`;
    return same(where(s), `${row},3`) ?? same(s.text, BIG.replace(`| ${row}-4 |`, `| ${row}-4ab |`));
  });
}

// ---------- gate 4: one history, nothing else touched ----------

const ODD = "前面一段 [[双链|别名]] 和 `a|b` 的字\n  |甲|  乙  |丙\n  | :--- |:-:|-----:|\n| A2 | `x|y` | C2 |   \n|A3|  | 有\\|竖线\n| 短 |\n\n后面一段  \n- 列表\n";
async function gate4(T, n) {
  await T.source(ABC);
  await item("T24", "改格子 → 加行 → 回正文写，全撤回逐字原文，全重做回来", n, async (k, m) => {
    if (k === 0) await T.load(ODD);
    const base = (await T.state()).text;
    const cells = [[1, 0], [1, 2], [2, 0], [3, 0], [0, 1]][k % 5];
    await T.click(...mid(await T.L({ do: "cell", row: cells[0], column: cells[1] })));
    await T.key("right", "cmd");
    await T.type("ab");
    const one = (await T.until((x) => x.text !== base && !x.marked)).text;
    await T.key("down", "cmd,ctrl", 40);
    const two = (await T.state()).text;
    await T.L({ do: "select", at: two.length });
    await T.type("cd");
    const three = (await T.until((x) => x.text.length === two.length + 2)).text;
    // (the key goes through the window server: what it did is there when it is there, not after so many ms)
    const step = async (mods, want) => { const t = performance.now(); await T.key("z", mods, 5); const got = (await T.until((x) => x.text === want, 600)).text; note(m, "一步 ms", performance.now() - t); return got; };
    const seen = [], again = [];
    for (const want of [two, one, base]) seen.push(await step("cmd", want));
    for (const want of [one, two, three]) again.push(await step("cmd,shift", want));
    let end = "";
    for (const want of [two, one, base]) end = await step("cmd", want);
    return same(JSON.stringify(seen), JSON.stringify([two, one, base]), "撤销") ?? same(JSON.stringify(again), JSON.stringify([one, two, three]), "重做") ?? same(end, base, "再撤") ?? same(three.length, base.length + 4 + two.length - one.length, "多出来的字");
  });
}

// ---------- gate 5: every way of writing, paste, drag, find, folds, a long article ----------

const ALL = `# 全部 写法
一段 **粗体** 和 *斜体*，==高亮== 与 [网址](https://e.com) 之后，\\*不是斜体\\*。
## 小节
- 一项
  - 子项
- 两项

8. 第八
9. 第九

$$
x^2
$$

\`\`\`js
let a = 1
\`\`\`

|甲|乙|
|---|---|
|A2|B2|
|A3|柚子|

最后一段的字。`;
async function gate5(T, n) {
  await T.source(ABC);
  const glyph = (at, len = 1) => T.L({ do: "glyph", at, len });
  const back = async (want, times = 1) => { for (let i = 0; i < times; i++) await T.key("z", "cmd", 40); return same((await T.until((x) => x.text === want, 600)).text, want, `⌘Z ${times} 次`); };
  const found = () => T.L({ do: "findState" });
  const finds = async (ok) => { let f; for (let i = 0; i < 80; i++) { f = await found(); if (ok(f)) return f; await sleep(12); } return f; };

  await item("F1", "⌘F、边打边找、↩ 走下一处、Esc 回正文选着它", n, async () => {
    await T.load("柚子一 abc\n\nABC 二\n\n三 abc 完");
    await T.key("f", "cmd", 80);
    await T.type("abc");
    let f = await finds((x) => x.count === 3);
    if (!f.open || !f.keys || f.count !== 3) return JSON.stringify(f);
    await T.key("return");
    f = await finds((x) => x.current === 1);
    if (f.current !== 1 || !f.keys) return `↩ 后 ${JSON.stringify(f)}`;
    const text = (await T.state()).text;
    await T.key("esc");
    const s = await T.until((x) => x.focus === "body" && x.len === 3);
    return same(s.at, 9, "光标") ?? same(s.len, 3, "选着") ?? same(s.text, text, "原文") ?? same((await found()).open, false, "条还开着");
  });
  await item("F2", "查找框里打拼音：上屏了才找，拼着时 ↩ 不走", n, async () => {
    await T.load("前面 柚子 中间 柚子 后面");
    await T.key("f", "cmd", 80);
    // (what was looked for last stands there, selected)
    const was = (await found()).q;
    await T.source(PINYIN);
    try {
      await T.type("youzi");
      await sleep(80);
      const f = await found();
      if (f.q !== was) return `没上屏就找了 ${JSON.stringify(f.q)}`;
      await T.key(" ");
      const g = await finds((x) => x.q !== was);
      if (!/^\p{Script=Han}+$/u.test(g.q)) return `上屏的是 ${JSON.stringify(g.q)}`;
    } finally {
      await T.source(ABC);
      await T.key("esc");
    }
    return same((await T.state()).text, "前面 柚子 中间 柚子 后面", "原文");
  });
  await item("F3", "替换：格子里、正文里、全部，一步撤销", n, async () => {
    const t = "柚子 一\n\n|甲|乙|\n|---|---|\n|柚子|b|\n\n二 柚子";
    await T.load(t);
    await T.L({ do: "find", q: "柚子", replace: "橙|子" });
    const s = await T.state();
    const bad = same(s.text, "橙|子 一\n\n|甲|乙|\n|---|---|\n|橙\\|子|b|\n\n二 橙|子");
    await T.key("esc");
    return bad ?? back(t);
  });
  await item("E1", "⌘C ⌘V：选着的格式带过去；格子里也行；撤回逐字", n, async () => {
    await T.load(ALL);
    const from = ALL.indexOf("**粗体**");
    await T.L({ do: "select", at: from, len: 6 });
    await T.key("c", "cmd", 60);
    // (a busy app may still have it before it)
    for (let i = 0; i < 80 && (await T.L({ do: "board" })).string !== "**粗体**"; i++) await sleep(12);
    await T.L({ do: "select", at: ALL.length });
    await T.key("v", "cmd", 60);
    let s = await T.until((x) => x.text !== ALL);
    const bad = same(s.text, `${ALL}**粗体**`) ?? same(s.at, ALL.length + 6, "光标");
    if (bad) return bad;
    await T.click(...mid(await T.L({ do: "cell", row: 1, column: 1 })));
    await T.key("right", "cmd");
    await T.key("v", "cmd", 60);
    s = await T.until((x) => x.text.includes("B2**"));
    return same(s.text, `${ALL}**粗体**`.replace("|B2|", "|B2**粗体**|"), "格子") ?? back(ALL, 2);
  });
  await item("E2", "网页粘来的变成 Markdown，不转义的字不加反斜杠", n, async () => {
    await T.load("甲");
    await T.L({ do: "select", at: 1 });
    await T.L({ do: "paste", text: "x", html: "<h2>题</h2><ul><li>一 <b>粗</b></li><li>2*3=6</li></ul>" });
    const s = await T.state();
    return (s.text.startsWith("甲\n## 题\n") && s.text.includes("**粗**") && s.text.includes("2*3=6") ? null : JSON.stringify(s.text)) ?? back("甲");
  });
  await item("D1", "真鼠标拖选中的字：移动、一步撤销", n, async () => {
    const t = "甲乙丙丁 戊己庚辛\n\n第二行 在这里";
    await T.load(t);
    await T.L({ do: "select", at: 5, len: 4 });
    const a = mid(await glyph(6)), b = await glyph(14);
    await T.L({ do: "select", at: 5, len: 4 });
    await T.drag(a, [b.x + 1, b.y + b.h / 2]);
    const s = await T.until((x) => x.text !== t, 1500);
    return same(s.text, "甲乙丙丁 \n\n第二行戊己庚辛 在这里") ?? same(`${s.at},${s.len}`, "10,4", "选着") ?? back(t);
  });
  await item("D2", "真鼠标把字拖进格子、拖出格子", n, async () => {
    const t = "头 拖我 尾\n\n|甲|乙|\n|---|---|\n|A2|B2|\n\n末段";
    await T.load(t);
    await T.L({ do: "select", at: 2, len: 2 });
    const a = mid(await glyph(2)), c = await T.L({ do: "cellGlyph", row: 1, column: 0, at: 1 });
    await T.L({ do: "select", at: 2, len: 2 });
    await T.drag(a, [c.x + c.w - 1, c.y + c.h / 2]);
    const s = await T.until((x) => x.text !== t, 1500);
    return same(s.text, t.replace("头 拖我 尾", "头  尾").replace("|A2|", "|A2拖我|")) ?? back(t);
  });
  await item("O1", "折叠：点三角收起、再点打开；收着时在前后写字", n, async () => {
    await T.load(ALL);
    const at = ALL.indexOf("## 小节");
    const r = async () => (await T.L({ do: "rects" })).triangles.find((x) => x.at === at);
    let q = await r();
    if (!q) return "没有三角";
    await T.click(...mid(q));
    const s = await T.until((x) => !x.shown.includes("一项"));
    if (s.shown.includes("一项")) return "没收起";
    const bad = same(s.text, ALL, "原文");
    if (bad) return bad;
    await T.L({ do: "select", at: 5 });
    await T.type("ab");
    const now = await T.until((x) => x.text.length === ALL.length + 2);
    if (now.shown.includes("一项")) return "写字时自己打开了";
    const fold = (await T.L({ do: "rects" })).triangles.find((x) => x.folded);
    if (!fold) return "三角不见了";
    await T.click(...mid(fold));
    const o = await T.until((x) => x.shown.includes("一项"));
    return (o.shown.includes("一项") ? null : "没打开") ?? back(ALL);
  });
  await item("V1", "图和公式晚到：没有反跳，看着的那行不动", n, async (k, m) => {
    const t = Array.from({ length: 40 }, (_, i) => `$$\nx_{${i}}\n$$\n\n第 ${i} 段的字在这里。`).join("\n\n");
    await T.load(t);
    // (one that came between measuring and scrolling would leave the window its 69 pt short: PreviewTests.swift has every order)
    const still = await T.until((x) => x.coming === 0, 5000);
    if (still.coming !== 0) return `还有 ${still.coming} 张没画好`;
    // (the first line seen is what stays; all above and under it grows)
    const top = (await glyph(0)).y, at = t.indexOf("第 22 段");
    await T.L({ do: "scroll", y: Math.round((await glyph(at)).y - top) });
    const was = await glyph(at);
    if (Math.abs(was.y - top) > 40) return `没滚到：${was.y - top}`;
    await T.L({ do: "renders", delay: 0.01 });
    const late = await T.until((x) => x.coming === 0, 5000);
    if (late.coming !== 0) return `晚到的还有 ${late.coming} 张没画好`;
    const now = await glyph(at);
    note(m, "差 pt", Math.abs(now.y - was.y));
    await T.L({ do: "renders" });
    return Math.abs(now.y - was.y) <= 2 ? null : `挪了 ${(now.y - was.y).toFixed(1)}`;
  });
  const long = longArticle(60000, "plain"), table = longArticle(60000, "table");
  await item("P1", "6 万字：打开、文首文末第一个键", Math.min(n, 10), async (k, m) => {
    const t = performance.now();
    await T.L({ do: "load", text: long });
    note(m, "打开 ms", performance.now() - t);
    for (const at of [long.indexOf("\n") + 2, long.length]) {
      await T.L({ do: "select", at });
      const a = performance.now();
      await T.key("x", "", 0);
      const s = await T.until((x) => x.text.length === long.length + 1);
      note(m, "首键 ms", performance.now() - a);
      const bad = same(s.text, long.slice(0, at) + "x" + long.slice(at));
      if (bad) return "首键后原文不对";
      if (await back(long)) return "撤不回";
    }
    return null;
  });
  await item("P2", "长表最后一格：⌘F 找得到、滚得到、Esc 在那一格接着写", Math.min(n, 5), async () => {
    await T.load(table);
    await T.key("f", "cmd", 80);
    await T.L({ do: "find", q: "末格银杏" });
    const f = await finds((x) => x.count === 1);
    if (f.count !== 1) return JSON.stringify(f).slice(0, 200);
    await T.key("esc", "", 120);
    const s = await T.until((x) => x.focus === "cell");
    if (s.focus !== "cell") return `焦点在 ${s.focus}`;
    await T.key("right");
    await T.type("ok");
    const now = await T.until((x) => x.text.length === table.length + 2);
    return same(now.text, table.replace("末格银杏", "末格银杏ok").slice(0, now.text.length), "原文") && "写错了地方";
  });
  await item("P3", "6 万字快速来回滚 50 轮", 1, async (k, m) => {
    await T.load(long);
    const box = await T.L({ do: "place", at: 0 });
    await T.click(box.x + 20, box.y + box.h / 2);
    for (let i = 0; i < 50; i++) {
      const t = performance.now();
      for (let j = 0; j < 6; j++) await T.scroll(i % 2 ? 2400 : -2400);
      note(m, "一轮 ms", performance.now() - t);
    }
    const s = await T.state();
    return same(s.text, long, "原文") && "原文变了";
  });
}

// ---------- habits: what the hands do all day, and no gate above presses ----------

async function habits(T, n) {
  await T.source(ABC);
  const glyph = (at, len = 1) => T.L({ do: "glyph", at, len });
  const back = async (want, times = 1) => { for (let i = 0; i < times; i++) await T.key("z", "cmd", 40); return same((await T.until((x) => x.text === want, 600)).text, want, `⌘Z ${times} 次`); };
  const at = (i, len = 0) => T.L({ do: "select", at: i, len });
  /** `text`, the caret there, the keys; what it says then (`|` where the caret is), and one ⌘Z gives `text` back. */
  const keys = (id, what, text, press, want, undos = 1) => item(id, what, n, async () => {
    const i = text.indexOf("|"), t = text.replace("|", "");
    await T.load(t);
    await at(i);
    for (const k of press) await T.key(...(Array.isArray(k) ? k : [k]), 40);
    const s = await T.state();
    return same(`${s.text.slice(0, s.at)}|${s.text.slice(s.at)}`, want) ?? (undos ? back(t, undos) : null);
  });

  const P = "甲 **乙丙** 丁 **戊己** 完\n下段第一句话。";
  await item("M02", "拖选第一组粗体的字，松手只露这一组", n, async () => {
    await T.load(P);
    await at(P.length);
    const a = await glyph(4), b = await glyph(5), c = await glyph(9), d = await glyph(13);
    await T.drag([a.x + 1, a.y + a.h / 2], [b.x + b.w - 1, b.y + b.h / 2]);
    const s = await T.state();
    // (what each pair takes: 丁 stands behind the first, 戊 behind the second's front too)
    const y = (await glyph(9)).x - c.x, w = (await glyph(13)).x - d.x - y;
    return same(`${s.at}+${s.len}`, "4+2", "选区") ?? (y < 4 ? "没露出" : Math.abs(w) > 0.6 ? "另一组也露了" : null) ?? same(s.text, P);
  });
  await item("M13", "列表里选中字打双引号", n, async () => {
    await T.load("- 甲 乙丙 丁\n- 完");
    await at(4, 2);
    await T.key("'", "shift", 60);
    const s = await T.state();
    return same(s.text, '- 甲 "乙丙" 丁\n- 完') ?? same(`${s.at}+${s.len}`, "5+2", "选区") ?? back("- 甲 乙丙 丁\n- 完");
  });
  await keys("M14", "⌘B 写 a，再 ⌘B 写 b", "前 |", [["b", "cmd"], "a", ["b", "cmd"], "b"], "前 **a**b|", 0);
  await item("I09", "英文行里拼一个汉字，下一行不动", n, async (k, m) => {
    const t = "Some plain English words here\nnext line";
    await T.load(t);
    await at(5);
    const was = (await glyph(t.indexOf("next"))).y;
    await T.source(PINYIN);
    try {
      const c = await T.compose("ni");
      // (the letters being composed aren't in the text: what is drawn is that much further)
      note(m, "拼着差", Math.abs((await glyph(t.indexOf("next") + c.composing.length)).y - was));
      await T.key(" ");
      const s = await T.until((x) => !x.marked && x.text !== t);
      const d = Math.abs((await glyph(s.text.indexOf("next"))).y - was);
      note(m, "上屏差", d);
      return d > 0.6 ? `挪了 ${d}` : null;
    } finally {
      await T.source(ABC);
    }
  });
  await item("I08", "6 万字末段拼到一半滚半屏，再上屏：字在原处", Math.min(n, 5), async () => {
    const t = longArticle(60000, "plain");
    await T.load(t);
    await at(t.length);
    const g = await glyph(t.length - 1);
    await T.click(g.x + g.w + 1, g.y + g.h / 2);
    await at(t.length);
    await T.source(PINYIN);
    try {
      await T.compose("ni");
      for (let i = 0; i < 6; i++) await T.scroll(60);
      const s = await T.state();
      if (!s.marked) return "滚动把拼音弄没了";
      await T.key(" ");
      const now = await T.until((x) => !x.marked && x.text !== t);
      return same(now.text.slice(0, t.length), t, "原文") && "原文变了" || (/^\p{Script=Han}+$/u.test(now.text.slice(t.length)) ? null : `写成 ${JSON.stringify(now.text.slice(t.length))}`);
    } finally {
      await T.source(ABC);
    }
  });
  await item("P02", "⇧⌥⌘V 粘纯文本", n, async () => {
    await T.load("甲");
    await at(1);
    await T.L({ do: "paste", text: "x", html: "<b>粗</b>" });
    await back("甲");
    await T.key("v", "cmd,opt,shift", 60);
    return same((await T.until((x) => x.text !== "甲")).text, "甲x");
  });
  await item("P06", "选中字粘网址成链接", n, async () => {
    const t = "看 https://e.com/a 和这里";
    await T.load(t);
    await at(2, 15);
    await T.key("c", "cmd", 80);
    await at(19, 2);
    await T.key("v", "cmd", 60);
    return same((await T.until((x) => x.text !== t)).text, "看 https://e.com/a 和[这里](https://e.com/a)") ?? back(t);
  });
  await item("P10", "按住 ⌥ 拖选中的字是复制", n, async () => {
    const t = "甲乙丙丁 戊己庚辛\n\n第二行 在这里";
    await T.load(t);
    await at(5, 4);
    const a = mid(await glyph(6)), b = await glyph(14);
    await at(5, 4);
    await T.drag(a, [b.x + 1, b.y + b.h / 2], "opt");
    return same((await T.until((x) => x.text !== t, 1500)).text, "甲乙丙丁 戊己庚辛\n\n第二行戊己庚辛 在这里") ?? back(t);
  });
  await keys("L05", "子项连按 ↩ 逐级退出", "- 甲\n  - 乙|", ["return", "return", "return"], "- 甲\n  - 乙\n|", 0);
  await keys("L06", "⇧↩ 是普通换行", "- 甲|", [["return", "shift"], "x"], "- 甲\nx|", 0);
  await keys("L07", "Tab 只缩这一项", "- 甲\n- 乙|\n- 丙", ["tab"], "- 甲\n  - 乙|\n- 丙");
  await keys("L08", "⇧Tab 退回", "- 甲\n  - 乙|", [["tab", "shift"]], "- 甲\n- 乙|");
  await keys("L09", "空项 ⌫ 一次去掉记号", "- 甲\n- |", ["delete"], "- 甲\n|");
  await keys("L10", "二级行首 ⌫：记号、缩进、并上去", "- 甲\n  - |乙", ["delete", "delete", "delete"], "- 甲|乙", 0);
  await item("L11", "删掉第 2 项，编号跟着改，一步撤销", n, async () => {
    const t = "1. 甲\n2. 乙\n3. 丙\n4. 丁";
    await T.load(t);
    await at(5, 5);
    await T.key("delete", "", 60);
    return same((await T.state()).text, "1. 甲\n2. 丙\n3. 丁") ?? back(t);
  });
  await keys("L13", "勾过的行 ↩，新项没勾", "- [x] 甲|", ["return"], "- [x] 甲\n- [ ] |");
  await keys("L14", "`- - -` 是分隔线，↩ 是普通换行", "- - -|", ["return"], "- - -\n|");
  await item("L12", "点待办的方框，再点一次，光标不动", n, async () => {
    const t = "- [ ] 甲乙\n完";
    await T.load(t);
    await at(t.length);
    // (the box is drawn where one of the mark's letters is)
    const all = [];
    for (let i = 0; i < 6; i++) all.push(await glyph(i));
    const g = mid(all.reduce((a, b) => (b.w > a.w ? b : a)));
    await T.click(...g);
    const s = await T.state();
    await T.click(...g);
    return same(s.text, "- [x] 甲乙\n完") ?? same(s.at, t.length, "光标") ?? same((await T.state()).text, t, "再点");
  });
  const TABLE = "上面一段\n\n|甲|乙|\n|---|---|\n|A2|B2|\n|A3|B3|\n|A4|B4|\n\n下面一段";
  const cell = async (r, c) => (await T.click(...mid(await T.L({ do: "cell", row: r, column: c }))), await T.until((x) => x.focus === "cell"));
  await item("T01", "⌥⌘T 插一张空表，直接写，两步撤完", n, async () => {
    await T.load("甲");
    await at(1);
    await T.key("t", "cmd,opt", 80);
    const s = await T.until((x) => x.focus === "cell");
    if (s.focus !== "cell" || `${s.cell}` !== "0,0") return `光标在 ${s.focus} ${s.cell}`;
    if (/列/.test(s.text)) return "表头不是空的";
    await T.key("x", "", 60);
    return ((await T.state()).text.includes("x") ? null : "没写进去") ?? back("甲", 2);
  });
  await item("T11", "从表上面拖到表下面，复制连表带字", n, async () => {
    await T.load(TABLE);
    await at(0);
    const a = await glyph(0), b = await glyph(TABLE.length - 1);
    await T.drag([a.x + 1, a.y + a.h / 2], [b.x + b.w - 1, b.y + b.h / 2]);
    await T.key("c", "cmd", 80);
    return same((await T.L({ do: "board" })).string, TABLE);
  });
  await item("T12", "点进格子，正文的选区没了", n, async () => {
    await T.load(TABLE);
    await at(0, 3);
    const s = await cell(1, 0);
    return same(s.focus, "cell") ?? same(s.len, 0, "选着") ?? (s.picked ? "还选着几格" : null);
  });
  await item("T23", "格里拼着字按 Tab 归输入法，不跳格", n, async () => {
    await T.load(TABLE);
    await cell(1, 0);
    await T.source(PINYIN);
    try {
      await T.compose("shi");
      await T.key("tab", "", 80);
      const s = await T.state();
      return same(`${s.cell}`, "1,0", "格子") ?? (s.marked ? null : "拼音没了");
    } finally {
      await T.key("esc", "", 60);
      await T.source(ABC);
    }
  });
  await item("T28", "⌥⌘ 方向键移行移列，表头不动，撤得回", n, async () => {
    await T.load(TABLE);
    await cell(1, 0);
    await T.key("up", "cmd,opt", 60);
    const bad = same((await T.state()).text, TABLE, "第一行再往上");
    await T.key("down", "cmd,opt", 60);
    const s = await T.state();
    await T.key("right", "cmd,opt", 60);
    const r = await T.state();
    return bad ?? same(s.text, TABLE.replace("|A2|B2|\n|A3|B3|", "|A3|B3|\n|A2|B2|")) ?? same(`${s.cell}`, "2,0", "格子") ?? (r.text.includes("|乙|甲|") && r.text.includes("|B2|A2|") ? null : JSON.stringify(r.text)) ?? same(`${r.cell}`, "2,1", "格子") ?? back(TABLE, 2);
  });
  await item("T29", "光标在正文里拖列线、双击列线，光标不跳", n, async () => {
    await T.load(TABLE);
    await at(2);
    const l = await T.L({ do: "columnLine", column: 0 });
    await T.drag([l.x, l.y], [l.x + 60, l.y]);
    await sleep(60);
    let s = await T.state();
    if (s.text === TABLE) return "列宽没写进去";
    if (s.focus !== "body" || s.at !== 2) return `拖完在 ${s.focus} ${s.at}`;
    const m = await T.L({ do: "columnLine", column: 0 });
    await T.click(m.x, m.y, 2);
    s = await T.state();
    if (s.focus !== "body" || s.at !== 2) return `双击完在 ${s.focus} ${s.at}`;
    await T.key("x", "", 60);
    return (await T.state()).text.startsWith("上面x一段") ? null : "字没写在原处";
  });
  await item("T30", "连着删行，光标留在原位置", n, async () => {
    await T.load(TABLE);
    await cell(1, 1);
    await T.key("delete", "cmd,ctrl", 60);
    const s = await T.state();
    return (s.text === TABLE ? "没删" : null) ?? same(s.text, TABLE.replace("|A2|B2|\n", "")) ?? same(`${s.cell}`, "1,1", "格子") ?? back(TABLE);
  });
  await item("B1", "点短文下面的空白，光标到文末；文末是表格就另起一行", n, async (k) => {
    const t = k % 2 ? TABLE.slice(0, TABLE.indexOf("\n\n下面")) : "第一段的字\n\n第二段的字";
    await T.load(t);
    await at(0);
    const g = k % 2 ? await T.L({ do: "cell", row: 3, column: 0 }) : await glyph(t.length - 5);
    await T.click(g.x + 6, g.y + g.h + 90);
    await T.key("x", "", 60);
    return same((await T.state()).text.replace(/\n+x$/, "\nx"), k % 2 ? `${t}\nx` : `${t}x`);
  });
  await item("F02", "⌘F 找，⌘G 下一处、⇧⌘G 上一处", n, async () => {
    await T.load("abc 一\n\nabc 二\n\nabc 三");
    await at(0);
    await T.key("f", "cmd", 80);
    await T.type("abc");
    const f = async () => (await T.L({ do: "findState" })).current;
    await T.until(() => true);
    await sleep(120);
    const a = await f();
    await T.key("g", "cmd", 60);
    const b = await f();
    await T.key("g", "cmd,shift", 60);
    const c = await f();
    await T.key("esc", "", 60);
    return same(b, (a + 1) % 3, "⌘G") ?? same(c, a, "⇧⌘G");
  });
  await item("F05", "搜折着的字：展开；Esc 后折回去", n, async () => {
    const t = "# 题\n## 小节\n藏着的 abc 字\n## 后面\n完";
    await T.load(t);
    await T.L({ do: "fold", at: t.indexOf("## 小节") });
    await T.key("f", "cmd", 80);
    await T.type("abc");
    const s = await T.until((x) => x.shown.includes("藏着"), 1500);
    if (!s.shown.includes("藏着")) return "没展开";
    await T.key("esc", "", 100);
    const o = await T.L({ do: "findState" });
    return same(o.open, false, "条还开着") ?? same((await T.state()).text, t);
  });
  const CODE = "上面\n\n```js\nlet a = 1\nlet b = 2\n```\n\n下面";
  await item("F11", "代码块里 ⌘A 先选代码，再按选整篇；格子里一样", n, async () => {
    await T.load(CODE);
    await at(CODE.indexOf("a = 1"));
    await T.key("a", "cmd", 60);
    const s = await T.state();
    await T.key("a", "cmd", 60);
    const z = await T.state();
    const bad = same(s.text.slice(s.at, s.at + s.len), "let a = 1\nlet b = 2", "第一次") ?? same(z.len, CODE.length, "第二次");
    if (bad) return bad;
    await T.load(TABLE);
    await cell(1, 0);
    await T.key("a", "cmd", 60);
    const c = await T.state();
    await T.key("a", "cmd", 60);
    const d = await T.state();
    return same(c.focus, "cell") ?? same(c.len, 2, "格子") ?? same(d.len, TABLE.length, "再按");
  });
  await item("F10", "光标进出代码块，下面的字不动", n, async () => {
    await T.load(CODE);
    await at(0);
    const y = async () => (await glyph(CODE.indexOf("下面"))).y;
    const was = await y();
    await at(CODE.indexOf("b = 2"));
    const now = await y();
    await at(0);
    return Math.abs(now - was) > 0.6 || Math.abs((await y()) - was) > 0.6 ? `挪了 ${now - was}` : null;
  });
  await keys("H1", "⌥⌘2 设标题，再按一次回正文", "甲乙|", [["2", "cmd,opt"]], "## 甲乙|");
}

const run = { gate1, gate2, cell, gate3, gate4, gate5, habits }[args[0]];
if (run || args[0] === "keep") {
  const T = await start();
  const was = (await T.state()).source;
  try {
    await run?.(T, Number(args[1] ?? 20));
  } finally {
    await T.source(ABC).catch(() => {});
  }
  const j = process.argv.indexOf("--json");
  if (j > 0) writeFileSync(process.argv[j + 1], JSON.stringify(results, null, 1));
  console.log(failed ? `${failed} 项没过` : "全过", was ? "" : "");
  process.exit(failed ? 1 : 0);
}
