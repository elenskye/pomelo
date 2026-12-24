// The browser stand-in for Rust's one open document. Only this mock accepts text from the web.
import { emit } from "@tauri-apps/api/event";
import type { Article } from "@/modules/articles/api";
import type { Args } from "./mockCore";

type Open = { open: number; id: number | null; createdAt?: string; seed: string; base: string; text: string; frozen: boolean; readOnly: boolean; dropped: boolean; conflict: Article | null | undefined };
let doc: Open | null = null;
let timer: number | undefined;
let closed = 0;
let asked = 0;
const recent = new Map<number, { id: number; createdAt?: string } | null>();
const flags = new URLSearchParams(location.search);
let forceConflict = flags.has("nativeconflict");

export function nativeHandlers(articles: () => Record<string, (a: Args) => unknown>): Record<string, (a: Args) => unknown> {
  const get = (a: Args) => doc?.open === a.open ? doc : null;
  const read = (id: number) => {
    try { return articles().article_get({ id }) as Article; } catch { return null; }
  };
  const current = (d: { id: number | null; createdAt?: string }) => {
    const a = d.id === null ? null : read(d.id);
    return a?.createdAt === d.createdAt ? a : null;
  };
  const aim = (d: Open) => [...new Set([...d.text.matchAll(/(?<!!)\[\[([^\]\n|]+)/g)].map((m) => m[1].trim()))];
  const notify = (name: string, d: Open, extra: Args = {}) => void emit(name, { open: d.open, ...extra });
  const write = (d: Open) => {
    const a = (d.id === null
      ? articles().article_create({ patch: { content: d.text } })
      : articles().article_update({ id: d.id, patch: { content: d.text } })) as Article;
    d.id = a.id;
    d.createdAt = a.createdAt;
    d.base = d.text;
    notify("native-saved", d, { article: a });
    return a;
  };
  const save = (d: Open) => {
    if (d.dropped || d.readOnly) return "ok";
    if (d.conflict !== undefined) { notify("native-conflict", d); return "conflict"; }
    if (d.text === d.base) return "ok";
    if (d.id === null && (d.text === d.seed || !d.text.replace(/^#{1,6}[ \t]*$/gm, "").trim())) return "ok";
    if (flags.has("nativefail")) {
      notify("native-failed", d, { message: "模拟存盘失败" });
      return "failed";
    }
    if (d.id !== null) {
      if (forceConflict) {
        forceConflict = false;
        articles().article_update({ id: d.id, patch: { content: d.base + "\n别处改了" } });
      }
      const theirs = current(d);
      if (theirs?.content !== d.base) {
        d.conflict = theirs;
        notify("native-conflict", d);
        return "conflict";
      }
    }
    try { write(d); return "ok"; } catch (e) {
      notify("native-failed", d, { message: String(e) });
      return "failed";
    }
  };
  const leave = (a: Args, flush = false) => {
    const d = get(a);
    if (!d) return "ok";
    window.clearTimeout(timer);
    const result = save(d);
    d.frozen = result === "ok" && !flush;
    return result;
  };
  const handlers: Record<string, (a: Args) => unknown> = {
    native_open: (a) => {
      const open = Number(a.open);
      asked = Math.max(asked, open);
      if (open < asked || open <= closed) return { kind: "gone" };
      if (doc && doc.open === a.adopt) {
        doc.open = open;
        doc.frozen = false;
        return { kind: "open", article: current(doc) };
      }
      if (doc && save(doc) !== "ok") {
        doc.frozen = false;
        return { kind: "stuck", open: doc.open, id: doc.id, seed: doc.seed };
      }
      window.clearTimeout(timer);
      let id = a.id == null ? null : Number(a.id);
      let article = id === null ? null : read(id);
      if (a.adopt != null) {
        const who = recent.get(Number(a.adopt));
        if (who === undefined) return { kind: "gone" };
        id = who?.id ?? null;
        article = who ? current(who) : null;
      }
      if (id !== null && !article) return { kind: "gone" };
      const seed = String(a.seed ?? "");
      const text = article?.content ?? seed;
      doc = { open, id, createdAt: article?.createdAt, seed, base: text, text, frozen: false, readOnly: !!article?.trashedAt, dropped: false, conflict: undefined };
      return { kind: "open", article };
    },
    native_kept: () => false,
    native_close: (a) => {
      closed = Math.max(closed, Number(a.open));
      const d = get(a);
      if (d && save(d) === "ok") {
        window.clearTimeout(timer);
        recent.set(d.open, d.id === null ? null : { id: d.id, createdAt: d.createdAt });
        if (recent.size > 8) recent.delete(recent.keys().next().value!);
        doc = null;
      }
    },
    native_leave: (a) => leave(a),
    native_flush: (a) => leave(a, true),
    native_stay: (a) => { const d = get(a); if (d) { d.frozen = false; d.dropped = false; } },
    native_drop: (a) => {
      const d = get(a);
      if (d) {
        if (d.conflict !== undefined) throw "这篇在别处改过";
        d.frozen = d.dropped = true;
        window.clearTimeout(timer);
      }
    },
    native_refresh: (a) => {
      const d = get(a);
      if (!d || d.id === null || d.dropped || d.conflict !== undefined) return;
      const theirs = current(d);
      if (theirs?.content === d.base) return;
      if (d.text !== d.base) { d.conflict = theirs; notify("native-conflict", d); }
      else if (theirs) d.base = d.text = theirs.content;
      else notify("native-gone", d);
    },
    native_resolve: (a) => {
      const d = get(a);
      if (!d || d.conflict === undefined) return "ok";
      const theirs = current(d);
      if (theirs?.content !== d.conflict?.content || theirs?.createdAt !== d.conflict?.createdAt) { d.conflict = theirs; return "again"; }
      if (flags.has("nativefail")) return "failed";
      d.conflict = undefined;
      if (!theirs) d.id = null;
      const mine = write(d);
      if (!a.mine) {
        if (theirs) { d.text = theirs.content; write(d); }
        else { articles().article_trash({ id: mine.id }); notify("native-gone", d); }
      }
      return "ok";
    },
    native_frame: () => null,
    native_wear: () => null,
    // (Does.swift: the bar and the menus are the native view's; what the page writes back is put in here)
    native_do: (a) => {
      const d = get(a), w = a.what as { act: string; from?: number; to?: number; text?: string; line?: string | null; paths?: string[] };
      if (!d) return null;
      const put = (text: string) => { (handlers.native_mock_edit as (a: Args) => void)({ open: d.open, text }); return true; };
      if (w.act === "sizes") return [[557, 40], [464, 40], [361, 40], [341, 38]];
      if (w.act === "targets") return aim(d);
      if (w.act === "files") return !!w.paths?.length && !d.frozen && !d.readOnly && put(`${d.text.replace(/\n+$/, "")}\n\n${w.paths.map((n) => `[${n}](${encodeURIComponent(n)})`).join("\n")}\n`);
      if (w.act === "write") return !d.frozen && !d.readOnly && put(d.text.slice(0, w.from) + w.text + d.text.slice(w.to));
      if (w.act === "drop") return !!w.line && !d.frozen && !d.readOnly && put(`${d.text.replace(/\n+$/, "")}\n\n${w.line}`);
      return null;
    },
    native_forget_notes: () => null,
    native_focus: () => null,
    native_cover: () => null,
    native_hide: () => null,
    native_mock_read: (a) => { const d = get(a); return d ? { text: d.text, frozen: d.frozen || d.readOnly } : null; },
    native_mock_edit: (a) => {
      const d = get(a);
      if (!d || d.frozen || d.readOnly) return;
      const was = aim(d).join("\n");
      d.text = String(a.text);
      if (aim(d).join("\n") !== was) notify("native-opened", d, { kind: "targets", to: aim(d) });
      window.clearTimeout(timer);
      timer = window.setTimeout(() => { if (doc === d && d.conflict === undefined) save(d); }, 600);
    },
    quit_listen: () => null,
    quit_saved: () => null,
  };
  return handlers;
}
