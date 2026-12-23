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
    const a = { id: ++next, content: patch.content, trashedAt: null };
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
globalThis.location = { search: "?mock&native" };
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

globalThis.location = { search: "?mock&native&nativefail" };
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

globalThis.location = { search: "?mock&native&nativeconflict" };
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
