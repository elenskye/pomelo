// The gates of the native editor (docs/roadmap.md 2.2.0), with real key presses and the real 拼音: Pomelo Keys posts them,
// Pomelo Editor Lab says what the editor holds in between (scripts/native.sh lab · keys build both).
//   node scripts/native-lab.mjs gate1 [times] [only]     记号、光标、选区、删除（M03–M12、L01–L02）
//   node scripts/native-lab.mjs gate2 [times] [only]     真拼音六处 + 撤销（`--wetype`：微信输入法）
//   node scripts/native-lab.mjs cell [times]             活动格：拼音、Tab、点另一格、和正文一起撤
//   node scripts/native-lab.mjs keep                     开着不关，手动看
// The keyboard and the mouse are this script's while it runs. `--json <file>`: every result. Exit 1 when any failed.
import { execFileSync } from "node:child_process";
import { connect } from "node:net";
import { homedir, tmpdir } from "node:os";
import { writeFileSync } from "node:fs";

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
    state: () => L({ do: "state" }),
    /** One key, and a moment for it to arrive. */
    key: async (k, mods = "", wait = 22) => (await post(`key ${CODES[k]} ${mods}`), await sleep(wait)),
    type: async (s, wait = 22) => { for (const c of s) await T.key(c, "", wait); },
    click: async (x, y, n = 1, mods = "") => (await post(`click ${x} ${y} ${n} ${mods}`), await sleep(60)),
    drag: async (a, b) => (await post(`drag ${a[0]} ${a[1]} ${b[0]} ${b[1]}`), await sleep(80)),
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
  if (args[2] && !id.includes(args[2])) return;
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

  const clip = async () => execFileSync("pbpaste", { encoding: "utf8", env: { ...process.env, LANG: "en_US.UTF-8" } });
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
    const [r, c] = [[1, 0], [2, 1], [1, 2]][k % 3];
    await T.click(...(await at(r, c)));
    const s = await T.until((x) => !x.marked && x.text !== TABLE);
    const typed = s.text.split("\n")[3].split("|")[2].trim().slice(2);
    if (!/^(wen|\p{Script=Han})$/u.test(typed)) return `B2 后面写成了 ${typed}`;
    const one = TABLE.replace("B2", `B2${typed}`);
    if (s.text !== one) return same(s.text, one, "换格后");
    if (s.focus !== "cell" || s.cell?.join() !== `${r},${c}`) return `焦点在 ${s.focus} ${s.cell}`;
    const { was, now, got } = await T.word("wo");
    const row = one.split("\n").slice(0, r + 2).join("\n").length + 1; // where its row starts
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

const run = { gate1, gate2, cell }[args[0]];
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
