// One mount owns one native open number. Rust owns the text and saving; the web only follows receipts and
// asks the user how to resolve a conflict. A stuck open is adopted by a new mount of the original article.
// What is clicked in the text comes back as `native-opened` (Exports.swift) and is opened here (`go`).
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { leaveBusy, useLeaveSave } from "@/app/leave";
import type { LeaveSaver } from "@/app/leaveProtocol";
import { errorText, useToast } from "@/shared/feedback";
import { attachmentsApi } from "@/shared/attachments/api";
import { useDropTarget } from "@/shared/attachments/target";
import { useOpenThing } from "@/shared/links/LinkParts";
import { foundIn, LINKS_KEY, linksApi, linksChanged, shortDay, targetOf, useBacklinks, type Ask, type LinkModule, type Pick } from "@/shared/links/links";
import { api } from "@/shared/ipc";
import { showDialog } from "@/shared/dialog";
import { Button } from "@/shared/ui";
import { ARTICLES_KEY, nativeSaved, oneKey, type Article } from "./api";
import type { EditorHandle, EditorProps } from "./types";
import { NativeBody } from "./NativeBody";
import { NativeTools, type NativeAsk, type NativePicked, type NativeSuggest, type ToolsHandle } from "./NativeTools";

export type Stuck = { kind: "stuck"; open: number; id: number | null; seed: string };
type Opened = { kind: "open"; article: Article | null } | Stuck | { kind: "gone" };
type Target = { open: number } & ({ kind: "web" | "link" | "tag"; to: string } | { kind: "file" | "note"; id: number } | { kind: "record"; module: LinkModule; id: number } | { kind: "fold"; to: number } | { kind: "carry"; on: boolean } | { kind: "pin" } | { kind: "targets"; to: string[] } | NativeAsk | NativeSuggest | NativePicked);
type SaveResult = "ok" | "failed" | "conflict" | "composing";
let sequence = Date.now();

/** (onTurned: it was moved to the trash, or out of it, since it was opened, and not by the page's own buttons) */
export type NativeProps = { adopt?: Stuck; onStuck?: (stuck: Stuck) => void; onGone?: () => void; onShut?: () => void; onFold?: (step: number) => void; onTurned?: (trashed: boolean) => void; readErrorAt?: number };
export const NativeEditor = forwardRef<EditorHandle, EditorProps & NativeProps>(function NativeEditor(props, handle) {
  const qc = useQueryClient();
  const toast = useToast();
  const now = useRef(props);
  now.current = props;
  const active = useRef<number | null>(null);
  const [ready, setReady] = useState<number | null>(null);
  const readyRef = useRef<number | null>(null);
  const gone = useRef(false);
  const leaving = useRef(false);
  const openFailed = useRef(false);
  const opened = useRef<Promise<void>>(Promise.resolve());
  const id = useRef<number | null>(props.adopt?.id ?? props.article?.id ?? null);
  const last = useRef<Article | null>(props.article);
  /** In the trash when it was opened: Rust has it read-only for good. */
  const trashed = useRef(false);
  const lastError = useRef(0);
  const failed = useRef<string | null>(null);
  const pending = useRef<{ promise: Promise<boolean>; resolve: (ok: boolean) => void } | null>(null);
  const answered = useRef({ ok: false });
  const [conflict, setConflict] = useState(false);
  const [resolving, setResolving] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  const report = (e: unknown) => {
    const message = errorText(e);
    if (failed.current !== message) toast(message, "error");
    failed.current = message;
  };
  // A note set into the text is drawn once and kept: drawn again whenever what links show may have changed, but for the
  // saves of this very article (unless they renamed it: a note may link to it).
  const quiet = useRef(false);
  useQuery({ queryKey: [...LINKS_KEY, "native"], queryFn: async () => {
    if (!quiet.current && !leaving.current) await invoke("native_forget_notes").catch(console.error);
    return Date.now();
  } });
  // What the article's links name, asked again with whatever links show; the editor says when they name something else
  // (Tools.swift `aim`). Kept nowhere longer: the article may be encrypted.
  const [targets, setTargets] = useState<string[]>([]);
  const article = props.article?.id ?? props.adopt?.id ?? null;
  const things = useQuery({ queryKey: [...LINKS_KEY, "things", article, ...targets], enabled: ready !== null && targets.length > 0, staleTime: 0, gcTime: 0, queryFn: async () => {
    const from: Ask["from"] = article === null ? null : ["articles", article];
    const found = await linksApi.lookup(targets.map((target) => ({ target, from })));
    return targets.map((to, i) => ({ to, gone: !found[i], hint: found[i]?.module === "notes" ? found[i].title || null : null }));
  } }).data;
  const openThing = useOpenThing();
  /** 书架: the native view has the card now; or Esc put it back. */
  const carried = useRef<((on: boolean) => void) | null>(null);
  const tools = useRef<ToolsHandle | null>(null);
  const send = <T,>(what: object) => active.current === null || readyRef.current !== active.current ? Promise.resolve(null) : invoke<T | null>("native_do", { open: active.current, what });
  const settleRef = useRef<(saved?: string | null) => Promise<void>>(async () => {});
  const go = useRef<(t: Target) => Promise<void>>(async () => {});
  go.current = async (t) => {
    if (t.kind === "web") await api.openLink(/^www\./.test(t.to) ? `https://${t.to}` : t.to);
    else if (t.kind === "tag") now.current.onOpenTag(t.to);
    else if (t.kind === "file") await attachmentsApi.open(t.id);
    else if (t.kind === "record") openThing({ module: t.module, id: t.id, title: "" });
    else if (t.kind === "fold") now.current.onFold?.(t.to);
    else if (t.kind === "pin") now.current.onBar(now.current.look.bar === "always" ? "select" : "always");
    else if (t.kind === "targets") setTargets(t.to);
    else if (t.kind === "ask") tools.current?.ask(t);
    else if (t.kind === "suggest") tools.current?.suggest(t);
    else if (t.kind === "picked") chose({ target: t.to, module: t.module, id: t.id });
    else if (t.kind === "carry") carried.current?.(t.on);
    else if (t.kind === "note") openThing({ module: "notes", id: t.id, title: "" });
    else if (t.kind === "link") {
      const to = t.to.trim();
      const [hit] = await linksApi.lookup([{ target: to, from: id.current !== null ? ["articles", id.current] : null }]);
      if (active.current !== t.open) return;
      if (hit) openThing(hit);
      else toast(`找不到「${targetOf(to).name}」`);
    }
  };
  const ask = () => {
    if (pending.current) return pending.current.promise;
    let resolve!: (ok: boolean) => void;
    const promise = new Promise<boolean>((r) => { resolve = r; });
    pending.current = { promise, resolve };
    setConflict(true);
    return promise;
  };
  const done = (ok: boolean) => {
    if (pending.current) answered.current = { ok };
    pending.current?.resolve(ok);
    pending.current = null;
    setConflict(false);
  };
  const choose = async (mine: boolean) => {
    const open = active.current;
    if (open === null || resolving) return;
    setResolving(true);
    try {
      const result = await invoke<"ok" | "again" | "failed">("native_resolve", { open, mine });
      if (active.current !== open) return;
      if (result === "ok") done(true);
      else if (result === "failed") done(false);
      else {
        dialog.current?.close();
        showDialog(dialog.current);
      }
    } catch (e) { report(e); done(false); }
    finally { if (active.current === open) setResolving(false); }
  };
  useEffect(() => {
    if (conflict) showDialog(dialog.current);
  }, [conflict]);

  useEffect(() => {
    const open = ++sequence;
    active.current = open;
    readyRef.current = null;
    gone.current = false;
    openFailed.current = false;
    const own = (n: number) => active.current === n && n === open;
    const took = (a: Article) => {
      nativeSaved();
      failed.current = null;
      const renamed = last.current?.title !== a.title;
      last.current = a;
      if (id.current !== a.id) {
        id.current = a.id;
        now.current.onCreated(a);
      } else {
        qc.setQueryData<Article>(oneKey(a.id), (old) => old && a);
        now.current.onSaved(a);
      }
      void qc.invalidateQueries({ queryKey: ARTICLES_KEY, predicate: (q) => q.queryKey[1] !== "one" });
      quiet.current = !renamed;
      linksChanged(qc);
      window.setTimeout(() => { quiet.current = false; });
      void settleRef.current(a.content);
    };
    const offs = Promise.all([
      listen<{ open: number; article: Article }>("native-saved", ({ payload: p }) => { if (own(p.open)) took(p.article); }),
      listen<{ open: number; message: string }>("native-failed", ({ payload: p }) => { if (own(p.open)) report(p.message); }),
      listen<{ open: number; message: string }>("native-refused", ({ payload: p }) => { if (own(p.open)) toast(p.message, "error"); }),
      listen<Target>("native-opened", ({ payload: p }) => { if (own(p.open)) void go.current(p).catch((e) => toast(errorText(e), "error")); }),
      listen<{ open: number }>("native-conflict", ({ payload: p }) => { if (own(p.open)) void ask(); }),
      // 芝麻开门 is shut: what was written is saved, the encrypted article out of the editor
      listen<{ open: number }>("native-shut", ({ payload: p }) => {
        if (!own(p.open)) return;
        done(false);
        gone.current = true;
        // (its picture, and the words a box was opened with, at once: not when the page has asked again)
        setReady(null);
        setTargets([]);
        now.current.onShut?.();
      }),
      listen<{ open: number }>("native-gone", ({ payload: p }) => {
        if (!own(p.open)) return;
        gone.current = true;
        void qc.invalidateQueries({ queryKey: ARTICLES_KEY });
        if (!leaving.current) now.current.onGone?.();
      }),
    ]);
    opened.current = offs.then(async () => {
      if (!own(open)) return;
      const p = now.current;
      const seed = p.seed ?? null;
      const end = seed?.indexOf("\n") ?? -1;
      const result = await invoke<Opened>("native_open", { open, id: p.adopt?.id ?? p.article?.id ?? null, seed, adopt: p.adopt?.open ?? null, caret: seed === null ? null : end < 0 ? seed.length : end });
      if (!own(open)) return;
      if (result.kind === "stuck") now.current.onStuck?.(result);
      else if (result.kind === "open") {
        trashed.current = !!result.article?.trashedAt;
        if (result.article) {
          if (id.current === null || result.article.content !== last.current?.content || result.article.updatedAt !== last.current?.updatedAt) took(result.article);
        }
        readyRef.current = open;
        setReady(open);
      } else { void qc.invalidateQueries({ queryKey: ARTICLES_KEY }); now.current.onGone?.(); }
    }).catch((e) => {
      if (own(open)) { openFailed.current = true; report(e); }
    });
    return () => {
      active.current = null;
      pending.current?.resolve(false);
      pending.current = null;
      void offs.then((fs) => fs.forEach((f) => f())).catch(console.error);
      void invoke("native_close", { open }).catch(console.error);
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const a = props.article;
    if (ready === null || gone.current) return;
    const errorAt = props.readErrorAt ?? 0;
    const readFailed = errorAt !== 0 && errorAt !== lastError.current;
    lastError.current = errorAt;
    const changed = a && a.id === id.current && (a.updatedAt !== last.current?.updatedAt || a.content !== last.current?.content);
    if (!readFailed && !changed) return;
    if (changed) last.current = a;
    void invoke("native_refresh", { open: ready }).catch(report);
  }, [ready, props.article?.updatedAt, props.article?.content, props.readErrorAt]); // eslint-disable-line react-hooks/exhaustive-deps

  // Trashed or taken back elsewhere. The page's own ways are inside `leave`, and take this editor away themselves.
  const inTrash = props.article && props.article.id === id.current ? !!props.article.trashedAt : null;
  useEffect(() => {
    if (ready === null || inTrash === null || inTrash === trashed.current) return;
    const turn = () => {
      if (gone.current) return;
      if (leaveBusy()) timer = window.setTimeout(turn, 100);
      else now.current.onTurned?.(inTrash);
    };
    let timer = window.setTimeout(turn);
    return () => window.clearTimeout(timer);
  }, [ready, inTrash]);

  const back = useBacklinks("articles", props.article?.id ?? null).data;
  useEffect(() => {
    if (ready === null) return;
    void send({ act: "links", items: (back ?? []).map((b) => ({ module: b.module, id: b.id, title: b.title, date: shortDay(b.date) })) }).catch(console.error);
  }, [ready, back]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => { if (ready !== null) void send<string[]>({ act: "targets" }).then((t) => { if (t && active.current === ready) setTargets(t); }).catch(console.error); }, [ready]); // eslint-disable-line react-hooks/exhaustive-deps
  // (`targets`: another text was read in, the editor has let go of what it knew)
  useEffect(() => { if (ready !== null && things) void send({ act: "things", things }).catch(console.error); }, [ready, targets, things]); // eslint-disable-line react-hooks/exhaustive-deps
  // Files let go of beside the text: the native view takes those that are let go of in it.
  const root = useRef<HTMLDivElement>(null);
  const dropped = (paths: string[]) => void send({ act: "files", paths }).catch(report);
  const dropping = useDropTarget(root, { paths: dropped, files: (files) => dropped(files.map((f) => f.name)) }, ready !== null && !props.readOnly);

  const save = async (command: "native_leave" | "native_flush") => {
    await opened.current;
    const open = active.current;
    if (open === null || readyRef.current !== open) return openFailed.current ? "failed" as const : "stay" as const;
    leaving.current = command === "native_leave";
    try {
      for (let tries = 0; ; ) {
        if (!leaving.current && gone.current) return "ok" as const;
        const before = answered.current;
        const result = await invoke<SaveResult>(command, { open });
        if (active.current !== open) return "stay" as const;
        if (result === "ok" && leaving.current) {
          await settle(null);
          // its receipt may come once this is gone: the list must know all the same
          void qc.invalidateQueries({ queryKey: ARTICLES_KEY, predicate: (q) => q.queryKey[1] !== "one" });
          linksChanged(qc);
        }
        if (result === "ok" || result === "failed") return result;
        if (result === "composing") {
          // (an IME may need a moment; what can't be finished at all is the user's to give up)
          if (++tries > 3) return "failed" as const;
          await new Promise((r) => window.setTimeout(r, 150));
        } else {
          // The event may have been answered while the command's conflict reply was still in flight.
          const ok = pending.current ? await pending.current.promise : before !== answered.current ? answered.current.ok : await ask();
          if (!ok) return "stay" as const;
        }
      }
    } catch (e) { report(e); return "failed" as const; }
  };
  // Picked from a list: what the link is to is kept with the article, which the name alone may not say (two have it; or that
  // link had lost its thing). It waits for the save the link comes with (never asks for one: that would end what an IME is
  // composing), and is tried at once too: a link taken out and put back leaves the text as it was saved.
  const wanted = useRef<(Pick & { tried?: boolean })[]>([]);
  const settling = useRef(Promise.resolve());
  /** `saved`: this text was just saved (null: the last one, for good, whatever it is). */
  const settle = (saved?: string | null) => {
    settling.current = settling.current.then(async () => {
      if (!wanted.current.length) return;
      // (left before the receipt of its first save came)
      for (let i = 0; saved === null && id.current === null && i < 10; i++) await new Promise((r) => window.setTimeout(r, 50));
      const at = id.current;
      if (at === null) return;
      const has = new Set(foundIn(saved ?? last.current?.content ?? "").map((f) => f.target.trim().toLowerCase()));
      let changed = false;
      for (const p of [...wanted.current]) {
        const there = saved === null || has.has(p.target.trim().toLowerCase());
        if (there) {
          const [t] = await linksApi.lookup([{ target: p.target, from: ["articles", at] }]);
          if (t?.module !== p.module || t.id !== p.id) {
            await linksApi.repick(at, { target: p.target, module: p.module, id: p.id });
            changed = true;
          }
        }
        if (saved !== undefined && (there || p.tried)) wanted.current = wanted.current.filter((x) => x !== p);
        else if (there) p.tried = true;
      }
      if (changed) linksChanged(qc);
    }).catch(report);
    return settling.current;
  };
  settleRef.current = settle;
  const chose = (p: Pick) => {
    const target = foundIn(`[[${p.target}]]`)[0]?.target ?? p.target;
    wanted.current = [...wanted.current.filter((x) => x.target.trim().toLowerCase() !== target.trim().toLowerCase()), { ...p, target }];
    void settle();
  };
  const saver: LeaveSaver = {
    native: true,
    leave: () => save("native_leave"),
    stay: async () => {
      leaving.current = false;
      if (gone.current) now.current.onGone?.();
      else if (active.current !== null) await invoke("native_stay", { open: active.current });
    },
    drop: async () => {
      try { if (active.current !== null) await invoke("native_drop", { open: active.current }); }
      catch (e) { report(e); throw e; }
    },
  };
  useLeaveSave(saver);
  useImperativeHandle(handle, () => ({ ...saver, flush: async () => (await save("native_flush")) === "ok", focus: () => { if (active.current !== null) void invoke("native_focus", { open: active.current, on: true }).catch(console.error); }, carry: {
    start: (box, at, told) => {
      carried.current = told;
      void send({ act: "carry", ...box, gx: at.x, gy: at.y }).catch(console.error);
    },
    end: (at, line, note) => {
      carried.current = null;
      return send<boolean>({ act: "drop", ...at, line }).then((ok) => { if (ok && note) chose(note); return ok === true; });
    },
  } }));
  return (
    <div ref={root} className={`ar-editor ${dropping ? "dropping" : ""}`}>
      {props.head}
      {ready !== null && <NativeBody key={ready} open={ready} look={props.look} />}
      {ready !== null && <NativeTools key={`t${ready}`} open={ready} editor={props} id={() => id.current} save={async () => (await save("native_flush")) === "ok"} send={send} chose={chose} handle={tools} />}
      {conflict && <dialog ref={dialog} onCancel={(e) => { e.preventDefault(); if (!resolving) done(false); }} onClick={(e) => {
        const r = e.currentTarget.getBoundingClientRect();
        if (e.target === e.currentTarget && !resolving && (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom)) done(false);
      }} className="m-auto h-fit w-[380px] rounded-card border bg-popover p-5 text-foreground shadow-xl backdrop:bg-black/30">
        <p className="text-base font-bold">这篇在别处改过</p>
        <div className="mt-5 flex justify-end gap-2">
          <Button disabled={resolving} onClick={() => void choose(true)}>用我写的</Button>
          <Button disabled={resolving} onClick={() => void choose(false)}>用那边的</Button>
        </div>
      </dialog>}
    </div>
  );
});
