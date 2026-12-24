// Gate 6 of the native editor (docs/roadmap.md 2.2.0): in the packaged app, over made-up data, with real keys (Pomelo Keys).
//   POMELO_DATA_DIR=<temp dir> POMELO_NATIVE=1, 见字如面 open on an article; then
//   node scripts/native-app.mjs <temp dir> <article id> [rounds] [body|cell|sealed]
// A round: ⌘K and Esc (light and dark change under it) · ⌘F, a letter, Esc · a letter, ⌘Z, ⇧⌘Z · the window's bottom left corner pulled (Claude floats over the right one).
// After each a letter is typed with nothing clicked: it must be where the caret was, once. Read from the data, never asked
// of the app. `sealed`: the article is encrypted (its text can't be read here): letters for `rounds` × 10 s, and it must
// still be open at the end (look at it).
// The keyboard and the mouse are this script's while it runs. Exit 1 when a round failed.
import { execFileSync } from "node:child_process";
import { connect } from "node:net";
import { writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";

const [dir, id, rounds = "100", where = "body"] = process.argv.slice(2);
if (!dir || !id || resolve(dir).includes("Application Support")) throw new Error("要一个临时数据目录和一篇文章的编号");
const APP = "com.elenskye.pomelo";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const db = new DatabaseSync(`${dir}/pomelo.db`);
db.exec("PRAGMA busy_timeout = 3000");
const read = () => db.prepare("SELECT content FROM articles WHERE id = ?").get(Number(id)).content;
const theme = (t) => db.prepare("INSERT INTO settings(key, value) VALUES('appearance', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value").run(JSON.stringify({ palette: "blue", theme: t }));

const sock = connect(`${tmpdir()}/pomelo-keys.sock`);
await new Promise((r, no) => sock.once("connect", r).once("error", () => no(new Error("先开 ~/Applications/Pomelo Keys.app"))));
const waiting = [];
let buf = "";
sock.setEncoding("utf8").on("data", (d) => {
  buf += d;
  for (let i; (i = buf.indexOf("\n")) >= 0; buf = buf.slice(i + 1)) waiting.shift()?.(buf.slice(0, i));
});
const ask = async (l) => {
  const a = await new Promise((r) => (waiting.push(r), sock.write(`${l}\n`)));
  if (!a.startsWith("ok")) throw new Error(`${l}: ${a}`);
  return a;
};
const CODES = { a: 0, b: 11, c: 8, d: 2, f: 3, k: 40, q: 12, x: 7, z: 6, esc: 53, down: 125, up: 126, right: 124, delete: 51 };
const key = async (k, mods = "", wait = 60) => (await ask(`key ${CODES[k]} ${mods}`), await sleep(wait));

/** The app's window (the biggest one), in points. */
const frame = `${tmpdir()}/pomelo-frame`;
writeFileSync(`${frame}.swift`, `import AppKit
let pids = NSRunningApplication.runningApplications(withBundleIdentifier: "${APP}").map { Int($0.processIdentifier) }
let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
let b = all.filter { pids.contains($0["kCGWindowOwnerPID"] as! Int) }.map { $0["kCGWindowBounds"] as! [String: Double] }.max { $0["Width"]! * $0["Height"]! < $1["Width"]! * $1["Height"]! }!
print(b["X"]!, b["Y"]!, b["Width"]!, b["Height"]!)`);
execFileSync("swiftc", [`${frame}.swift`, "-o", frame]);
const bounds = () => execFileSync(frame).toString().trim().split(" ").map(Number);
const [x, y, w, h] = bounds();

await ask(`target ${APP}`);
await ask("source com.apple.keylayout.ABC");
/** Until the data has it, or 3 s. */
const until = async (ok) => {
  for (const t = Date.now(); Date.now() - t < 3000; await sleep(50)) if (ok(read())) return true;
  return false;
};
await ask(`click ${x + w * 0.62} ${y + h * 0.86} 1`);
await sleep(200);
await key("up", "cmd");
if (where === "cell") for (let i = 0; i < 5; i++) await key("down");
else await key("down", "cmd");

if (where === "sealed") {
  const t = Date.now();
  let n = 0;
  while (Date.now() - t < Number(rounds) * 10_000) (await key("abcd"[n++ % 4], "", 1500));
  console.log(`写了 ${n} 个字，${Math.round((Date.now() - t) / 1000)} 秒`);
  process.exit(0);
}

let failed = 0;
const before = read();
await key("q");
if (!(await until((s) => s.length === before.length + 1))) throw new Error("第一个字没有进库");
let now = read(), at = 0;
while (now[at] === before[at]) at++;
console.log(`从第 ${at} 个字起，在「${now.slice(Math.max(0, at - 6), at + 1)}」`);
at++;
const times = [];
for (let n = 1; n <= Number(rounds); n++) {
  const steps = [
    ["弹窗和明暗", "a", async () => { theme(n % 2 ? "dark" : "light"); await key("k", "cmd", 450); await key("esc", "", 450); }],
    ["⌘F", "b", async () => { await key("f", "cmd", 200); await key("x", "", 120); await key("esc", "", 200); }],
    ["撤销", "", async () => { await key("c"); await key("z", "cmd"); await key("z", "cmd,shift"); }, "c"],
    ["缩放", "d", async () => {
      const [x, y, w, h] = bounds(), by = w > 1080 ? -90 : 90;
      await ask(`drag ${x + 4} ${y + h - 4} ${x + 4 - by} ${y + h - 4 + by} 8`);
      for (let i = 0; i < 30 && bounds()[2] === w; i++) await sleep(50);
      await sleep(150);
      if (bounds()[2] === w) throw new Error("窗口没有变大小");
    }],
  ];
  for (const [what, letter, run, done] of steps) {
    const t = Date.now();
    await run();
    if (letter) await key(letter);
    const c = letter || done, want = now.slice(0, at) + c + now.slice(at);
    if (await until((s) => s === want)) (now = want), at++;
    else {
      failed++;
      const got = read();
      console.log(`✗ 第 ${n} 轮 ${what}：长度 ${got.length}，应是 ${want.length}；「${got.slice(at - 4, at + 6).replace(/\n/g, "⏎")}」`);
      if (failed > 5) process.exit(1);
      // (goes on from what is there)
      now = got;
      await key("q", "", 1200);
      const s = read();
      for (at = 0; s[at] === got[at] && at < s.length; at++);
      if (s.length !== got.length + 1) (console.log("键盘不在正文里了"), process.exit(1));
      (now = s), at++;
    }
    times.push(Date.now() - t);
  }
  if (n % 20 === 0) console.log(`${n} 轮，${failed} 处不对`);
}
theme("system");
console.log(failed ? `${failed} 处不对` : `全过：${rounds} 轮`);
process.exit(failed ? 1 : 0);
