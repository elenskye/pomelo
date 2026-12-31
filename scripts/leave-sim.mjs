// The leave handshake, with frames and user answers supplied by the test.
import assert from "node:assert/strict";
import { LeaveProtocol } from "../src/app/leaveProtocol.ts";

const cases = [];
function test(name, run) { cases.push([name, run]); }
function setup(result = "ok", answer = true) {
  const calls = [];
  const saver = { leave: async () => { calls.push("leave"); if (result instanceof Error) throw result; return result; }, stay: () => calls.push("stay"), drop: () => calls.push("drop") };
  const protocol = new LeaveProtocol();
  protocol.savers.add(saver);
  const run = (go = () => { calls.push("go"); protocol.savers.delete(saver); }) => protocol.run(go, () => false, async () => { calls.push("ask"); return answer; }, async () => {});
  return { calls, saver, protocol, run };
}
test("two requests", async () => {
  const { calls, run } = setup();
  await Promise.all([run(), run()]);
  assert.deepEqual(calls, ["leave", "go"]);
});
test("failed, canceled", async () => {
  const { calls, run } = setup("failed", false);
  await run();
  assert.deepEqual(calls, ["leave", "ask", "stay"]);
});
test("failed, discarded", async () => {
  const { calls, run } = setup("failed");
  await run();
  assert.deepEqual(calls, ["leave", "ask", "drop", "go"]);
});
test("stayed", async () => {
  const { calls, run } = setup("stay");
  await run();
  assert.deepEqual(calls, ["leave", "stay"]);
});
test("still mounted", async () => {
  const { calls, run } = setup();
  await run(() => calls.push("go"));
  assert.deepEqual(calls, ["leave", "go", "stay"]);
});
test("thrown saver", async () => {
  const { calls, run } = setup(new Error("save"), false);
  await run();
  assert.deepEqual(calls, ["leave", "ask", "stay"]);
});
test("nested navigation", async () => {
  const { calls, protocol, saver, run } = setup();
  await run(() => { assert.equal(protocol.passing, true); calls.push("go"); void run(() => { calls.push("nested"); protocol.savers.delete(saver); }); });
  assert.deepEqual(calls, ["leave", "go", "nested"]);
  assert.equal(protocol.passing, false);
});
test("other guard", async () => {
  const { calls, protocol } = setup();
  await protocol.run(() => calls.push("go"), () => true, async () => { calls.push("ask"); return false; }, async () => {});
  assert.deepEqual(calls, ["leave", "ask", "stay"]);
});
for (const [name, run] of cases) { await run(); console.log("ok", name); }

const { calls, protocol, saver, run } = setup();
let release;
const handoff = protocol.run(() => calls.push("go"), () => false, async () => true, () => new Promise((r) => { release = r; }));
while (!release) await Promise.resolve();
assert.equal(protocol.passing, false);
assert.equal(await run(), false);
release();
await handoff;
assert.deepEqual(calls, ["leave", "go", "stay"]);
protocol.savers.delete(saver);
console.log("ok busy through handoff");

const all = setup("failed");
all.protocol.savers.add({ leave: async () => "stay", stay: () => all.calls.push("second stay"), drop: () => assert.fail("drop") });
await all.run();
assert.deepEqual(all.calls, ["leave", "stay", "second stay"]);
console.log("ok stay takes precedence over failure");

const drop = setup("failed");
drop.saver.drop = () => { throw new Error("drop"); };
await assert.rejects(drop.run(), /drop/);
assert.deepEqual(drop.calls, ["leave", "ask", "stay"]);
assert.equal(drop.protocol.busy, false);
console.log("ok drop failure releases handshake");

// Test the browser's mock command surface without listening on a port or opening a browser.
const { mockIPC } = await import("@tauri-apps/api/mocks");
const { listen } = await import("@tauri-apps/api/event");
const { invoke } = await import("@tauri-apps/api/core");
globalThis.window = globalThis;
const rows = new Map();
let next = 0;
const article = {
  article_get: ({ id }) => { if (!rows.has(id)) throw new Error("missing"); return rows.get(id); },
  article_create: ({ patch }) => {
    const a = { id: ++next, createdAt: String(next), content: patch.content, trashedAt: null };
    rows.set(a.id, a);
    return a;
  },
  article_update: ({ id, patch }) => {
    const a = { ...rows.get(id), ...patch };
    rows.set(id, a);
    return a;
  },
  article_trash: ({ id }) => { rows.delete(id); },
};
globalThis.location = { search: "?mock" };
const { nativeHandlers } = await import("../src/dev/nativeMock.ts");
let mock = nativeHandlers(() => article);
mockIPC((cmd, a) => mock[cmd](a), { shouldMockEvents: true });
const receipts = [];
await listen("native-saved", ({ payload }) => receipts.push(payload));
const args = { open: 1, id: null, seed: "# ", adopt: null, caret: 2 };
assert.equal((await invoke("native_open", args)).kind, "open");
await invoke("native_mock_edit", { open: 1, text: "# A" });
assert.equal(await invoke("native_leave", { open: 1 }), "ok");
assert.equal(receipts[0].article.content, "# A");
assert.equal((await invoke("native_mock_read", { open: 1 })).frozen, true);
await invoke("native_mock_edit", { open: 1, text: "ignored" });
await invoke("native_stay", { open: 1 });
await invoke("native_mock_edit", { open: 1, text: "# A\nmore" });
assert.equal(await invoke("native_flush", { open: 1 }), "ok");
assert.equal(receipts[1].article.content, "# A\nmore");
assert.equal((await invoke("native_mock_read", { open: 1 })).frozen, false);
await invoke("native_close", { open: 1 });
assert.equal((await invoke("native_open", args)).kind, "gone");
console.log("ok native mock open, create, save, freeze, thaw, stale open");

globalThis.location = { search: "?mock&nativefail" };
mock = (await import("../src/dev/nativeMock.ts?fail")).nativeHandlers(() => article);
assert.equal((await invoke("native_open", args)).kind, "open");
await invoke("native_mock_edit", { open: 1, text: "# failed" });
assert.equal(await invoke("native_leave", { open: 1 }), "failed");
await invoke("native_close", { open: 1 });
assert.equal((await invoke("native_open", { ...args, open: 2 })).kind, "stuck");
assert.equal((await invoke("native_open", { ...args, open: 3, adopt: 1 })).kind, "open");
assert.equal((await invoke("native_mock_read", { open: 3 })).text, "# failed");
await invoke("native_drop", { open: 3 });
await invoke("native_close", { open: 3 });
assert.equal(await invoke("native_mock_read", { open: 3 }), null);
console.log("ok native mock failed save, stuck, adopt, drop");

globalThis.location = { search: "?mock&nativeconflict" };
mock = (await import("../src/dev/nativeMock.ts?conflict")).nativeHandlers(() => article);
assert.equal((await invoke("native_open", { ...args, id: 1 })).kind, "open");
await invoke("native_mock_edit", { open: 1, text: "# mine" });
assert.equal(await invoke("native_leave", { open: 1 }), "conflict");
article.article_update({ id: 1, patch: { content: "# newer" } });
assert.equal(await invoke("native_resolve", { open: 1, mine: false }), "again");
assert.equal(await invoke("native_resolve", { open: 1, mine: false }), "ok");
assert.equal((await invoke("native_mock_read", { open: 1 })).text, "# newer");
assert.equal(await invoke("native_leave", { open: 1 }), "ok");
await invoke("native_close", { open: 1 });
console.log("ok native mock external conflict, again, resolve, leave");

// Exercise the actual component callbacks with controlled refs, IPC replies, and frames, without mounting a window.
const { readFileSync } = await import("node:fs");
const { default: ts } = await import("typescript");
const source = (file) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");
const part = (s, start, end) => s.slice(s.indexOf(start), s.indexOf(end, s.indexOf(start)));
const evaluate = (code, scope, result) => new Function(...Object.keys(scope), ts.transpile(`${code}\nreturn ${result};`, { target: ts.ScriptTarget.ES2022 }))(...Object.values(scope));
const ref = (current) => ({ current });
const tick = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
const extra = [];
const check = (name, run) => extra.push([name, run]);

check("quit replies while page frames are blocked", async () => {
  const { protocol, saver } = setup();
  let release;
  const job = protocol.run(() => protocol.savers.delete(saver), () => false, async () => true, () => new Promise((r) => { release = r; }));
  while (!release) await Promise.resolve();
  const replies = [];
  const quit = evaluate(`let live = true, quitting = null, quitPending = false;`, {
    protocol, leaveJob: job, asking: false, saveAll: async () => [], invoke: async (_, a) => replies.push(a), window,
  }, part(source("src/app/leave.tsx"), "async ({ payload: { n } }) => {", "),\n      listen(\"quit-stay\"") );
  const reply = quit({ payload: { n: 1 } });
  await tick();
  try { assert.deepEqual(replies, [{ n: 1, ok: true }]); }
  finally { release(); await job; await reply; }
});
check("quit replies false while discard is awaiting an answer", async () => {
  const { protocol } = setup("failed");
  let answer;
  const job = protocol.run(() => assert.fail("go"), () => false, () => new Promise((r) => { answer = r; }), async () => {});
  while (!answer) await Promise.resolve();
  const replies = [];
  const quit = evaluate(`let live = true, quitting = null, quitPending = false;`, {
    protocol, leaveJob: job, asking: true, saveAll: async () => ["failed"], invoke: async (_, a) => replies.push(a), window,
  }, part(source("src/app/leave.tsx"), "async ({ payload: { n } }) => {", "),\n      listen(\"quit-stay\"") );
  const reply = quit({ payload: { n: 2 } });
  await tick();
  try { assert.deepEqual(replies, [{ n: 2, ok: false }]); }
  finally { answer(false); await job; await reply; }
});
check("late conflict reply retries after an event was resolved, again reopens", async () => {
  const src = source("src/modules/articles/NativeEditor.tsx");
  const dialogs = [], calls = [];
  let release, resolution = "again", shown = false;
  const callbacks = evaluate(`${part(src, "const ask =", "  useEffect(() => {")}\n${part(src, "const save =", "  // Picked from a list")}`, {
    settle: async () => {},
    pending: ref(null), answered: ref({ ok: false }), active: ref(1), readyRef: ref(1), gone: ref(false), leaving: ref(false), openFailed: ref(false), opened: ref(Promise.resolve()), resolving: false,
    dialog: ref({ open: true, close: () => dialogs.push("close") }), showDialog: () => dialogs.push("open"), setConflict: (v) => { shown = v; }, setResolving: () => {}, report: (e) => { throw e; },
    invoke: async (cmd) => { calls.push(cmd); if (cmd === "native_resolve") return resolution; return calls.filter((c) => c === cmd).length === 1 ? new Promise((r) => { release = r; }) : "ok"; },
    qc: { invalidateQueries: () => {} }, ARTICLES_KEY: [], linksChanged: () => {}, window,
  }, "{ ask, choose, save }");
  const job = callbacks.save("native_leave");
  while (!release) await Promise.resolve();
  void callbacks.ask();
  await callbacks.choose(true);
  const again = [...dialogs];
  assert.equal(shown, true);
  resolution = "ok";
  await callbacks.choose(true);
  release("conflict");
  await tick();
  assert.equal(shown, false);
  assert.equal(await job, "ok");
  assert.deepEqual(again, ["close", "open"]);
  assert.deepEqual(calls, ["native_leave", "native_resolve", "native_resolve", "native_leave"]);
  void callbacks.ask();
  assert.equal(shown, true);
  await callbacks.choose(false);
});
check("a thing picked from the list is kept once its link is saved, on the way out too", async () => {
  const src = source("src/modules/articles/NativeEditor.tsx");
  const make = (id, content) => {
    const s = { id: ref(id), last: ref({ content }), to: 1, picked: [], fail: false };
    Object.assign(s, evaluate(part(src, "  const wanted =", "  const saver:"), {
      useRef: ref, id: s.id, last: s.last, settleRef: ref(null), window, qc: {}, linksChanged: () => {}, report: () => {},
      foundIn: (text) => [...text.matchAll(/\[\[(.+?)\]\]/g)].map((m) => ({ target: m[1] })),
      linksApi: { lookup: async () => [{ module: "articles", id: s.to }], repick: async (at, p) => { if (s.fail) throw new Error("no"); s.picked.push([at, p.id]); s.to = p.id; } },
    }, "{ chose, settle, wanted }"));
    return s;
  };
  const pick = { target: "测试", module: "articles", id: 2 };
  let s = make(7, "");
  s.chose(pick);
  await s.settle("别的字");
  assert.deepEqual([s.picked, s.wanted.current.length], [[], 1]); // the save without it: still waiting
  s.fail = true;
  await s.settle("[[测试]]");
  assert.equal(s.wanted.current.length, 1); // couldn't be kept: the next save tries again
  s.fail = false;
  await s.settle("[[测试]]");
  assert.deepEqual([s.picked, s.wanted.current.length], [[[7, 2]], 0]);
  s = make(7, "[[测试]]"); // the text as it was saved: no save will come
  s.chose(pick);
  await s.settle();
  assert.deepEqual(s.picked, [[7, 2]]);
  s = make(null, ""); // a new one left at once, its receipt a little later
  s.chose(pick);
  window.setTimeout(() => { s.id.current = 9; }, 60);
  await s.settle(null);
  assert.deepEqual(s.picked, [[9, 2]]);
});
check("pin and unpin keep the selected article first", async () => {
  const calls = [];
  let kept = false;
  const act = evaluate(part(source("src/modules/articles/ArticlesPage.tsx"), "const act =", "  // right-click on a row"), {
    selRef: ref(1), kept: async () => { calls.push("save"); return kept; }, m: { update: { mutateAsync: async ({ patch }) => calls.push(patch.pinned) } },
    leave: () => assert.fail("leave"),
  }, "act");
  act({ id: 1, title: "A" }, "pin");
  await tick();
  assert.deepEqual(calls, ["save"]);
  kept = true;
  act({ id: 1, title: "A" }, "unpin");
  await tick();
  assert.deepEqual(calls, ["save", "save", false]);
});
check("refresh preserves the conflict version originally shown", async () => {
  globalThis.location = { search: "?mock&nativeconflict" };
  mock = (await import("../src/dev/nativeMock.ts?refresh")).nativeHandlers(() => article);
  await invoke("native_open", { ...args, id: 1 });
  await invoke("native_mock_edit", { open: 1, text: "# edited" });
  assert.equal(await invoke("native_leave", { open: 1 }), "conflict");
  article.article_update({ id: 1, patch: { content: "# third" } });
  await invoke("native_refresh", { open: 1 });
  assert.equal(await invoke("native_resolve", { open: 1, mine: true }), "again");
  assert.equal(article.article_get({ id: 1 }).content, "# third");
  assert.equal(await invoke("native_resolve", { open: 1, mine: true }), "ok");
});
check("adopt after a successful delayed close reloads the saved draft", async () => {
  for (const closeFirst of [true, false]) {
    globalThis.location = { search: "?mock" };
    let fail = true;
    const delayed = { ...article, article_create: (a) => { if (fail) throw new Error("disk"); return article.article_create(a); } };
    mock = (await import(`../src/dev/nativeMock.ts?delayed=${closeFirst}`)).nativeHandlers(() => delayed);
    await invoke("native_open", args);
    await invoke("native_mock_edit", { open: 1, text: "# delayed" });
    assert.equal((await invoke("native_open", { ...args, open: 2 })).kind, "stuck");
    fail = false;
    if (closeFirst) await invoke("native_close", { open: 1 });
    assert.equal((await invoke("native_open", { ...args, open: 3, adopt: 1 })).kind, "open");
    if (!closeFirst) await invoke("native_close", { open: 1 });
    assert.equal((await invoke("native_mock_read", { open: 3 })).text, "# delayed");
    await invoke("native_close", { open: 3 });
  }
});
/** React's state and effects, by hand: `draw(f)` runs f until nothing changes. */
const hooks = () => {
  const cells = [];
  let i = 0, again = true;
  const cell = (make) => cells[i++] ??= make(), later = [];
  const changed = (a, b) => !a || a.some((x, k) => !Object.is(x, b[k]));
  return {
    useRef: (v) => cell(() => ref(v)),
    useState: (v) => {
      const c = cell(() => ({ v, set: (n) => { if (!Object.is(n, c.v)) c.v = n, again = true; } }));
      return [c.v, c.set];
    },
    useEffect: (run, deps) => {
      const c = cell(() => ({}));
      if (changed(c.deps, deps)) later.push(() => { c.off?.(); c.off = run(); });
      c.deps = deps;
    },
    draw: (f) => {
      let out;
      for (again = true; again; ) { again = false; i = 0; out = f(); for (const run of later.splice(0)) run(); }
      return out;
    },
  };
};
/** ArticlesPage.tsx `Writer`. */
const writer = (o) => {
  const cache = new Map(), toasts = [], h = hooks(), props = { article: { id: 1, createdAt: "1", title: "A", trashedAt: null }, ...o.props };
  const src = source("src/modules/articles/ArticlesPage.tsx");
  const scope = {
    ...h, articlesApi: { kept: async (a) => { if (o.fail) throw o.fail; return (o.kept ?? []).includes(a.id); } },
    vaultApi: { status: async () => o.vault }, VAULT_STATUS_KEY: ["vault"], useVaultStatus: () => ({ data: cache.get("vault") }), errorText: String,
    useQueryClient: () => ({ setQueryData: (k, v) => void cache.set(k.join(), v) }), useToast: () => (m) => toasts.push(m), forwardRef: (f) => f,
    NativeEditor: "native", Shut: "gate", React: { createElement: (type, p, ...kids) => type ?? kids.find((k) => k) ?? null, Fragment: null },
  };
  const { Writer } = evaluate(ts.transpile(part(src, "async function keptShut(", "function Shut("), { target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.React }, "a.tsx"), scope, "{ Writer }");
  return { cache, toasts, shown: () => h.draw(() => Writer(props, null)) };
};
check("an article opens in the editor; a new one, or one taken over, at once", async () => {
  const w = writer({});
  assert.equal(w.shown(), null);
  await tick();
  assert.equal(w.shown(), "native");
  assert.equal(writer({ props: { adopt: {} } }).shown(), "native");
  assert.equal(writer({ props: { article: null } }).shown(), "native");
});
check("whether something of it was kept couldn't be asked: said, and it opens", async () => {
  const w = writer({ fail: "读不到" });
  w.shown();
  await tick();
  assert.equal(w.shown(), "native");
  assert.deepEqual(w.toasts, ["读不到"]);
});
check("what the editor has kept waits behind the lock while it is shut", async () => {
  const w = writer({ kept: [1], vault: { state: "locked" } });
  w.shown();
  await tick();
  assert.equal(w.shown(), "gate");
  w.cache.set("vault", { state: "open" });
  assert.equal(w.shown(), "native");
  w.cache.set("vault", { state: "locked" });
  assert.equal(w.shown(), "native", "shut again: the open one stays");
  for (const o of [{ vault: { state: "open" } }, { vault: { state: "new" } }, { vault: { state: "locked" }, props: { article: { id: 1, createdAt: "1", trashedAt: "x" } } }]) {
    const v = writer({ kept: [1], ...o });
    v.shown();
    await tick();
    assert.equal(v.shown(), "native");
  }
});
check("trashed or taken back elsewhere: the page is told once, and not while something else leaves", async () => {
  const src = source("src/modules/articles/NativeEditor.tsx");
  for (const was of [false, true]) {
    const h = hooks(), told = [], timers = new Map();
    let busy = false, n = 0;
    const props = { article: { id: 1, trashedAt: was ? "x" : null }, onTurned: (t) => told.push(t) };
    const gone = ref(false), wait = () => { for (const [k, f] of [...timers]) { timers.delete(k); f(); } };
    const scope = { ...h, props, now: ref(props), id: ref(1), gone, trashed: ref(was), ready: 1, leaveBusy: () => busy, window: { setTimeout: (f) => (timers.set(++n, f), n), clearTimeout: (k) => timers.delete(k) } };
    const draw = () => h.draw(() => evaluate(part(src, "const inTrash =", "  const back ="), scope, "null"));
    draw(); wait();
    assert.deepEqual(told, []);
    props.article = { id: 1, trashedAt: was ? null : "x" };
    busy = true;
    draw(); wait(); wait();
    assert.deepEqual(told, [], "the page's own");
    busy = false;
    wait(); wait(); draw(); wait();
    assert.deepEqual(told, [!was]);
    // back as it was before anything was done
    props.article = { id: 1, trashedAt: was ? "x" : null };
    draw(); wait();
    assert.deepEqual(told, [!was]);
  }
});
for (const [name, run] of extra) {
  try { await run(); console.log("ok", name); }
  catch (e) { console.error("FAILED", name, e); process.exitCode = 1; }
}
