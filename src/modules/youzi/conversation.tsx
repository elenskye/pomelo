// One conversation on a page (2.0 P3): the main one (YouziPage), a 子对话 (Sides.tsx) or a temp one (SideChat, 速记's
// 问柚子). It keeps what they share: the saved path (the main one in pages of 40, more as it is scrolled up), the reply
// being written laid over it, memories and 知识库 passages chosen before a question (not in a 子对话), skills, the
// draft's attachments, edits and regenerations. The main conversation also queues: Enter while it writes adds the line
// to its queue (kept in youzi.db), ⌘Enter cuts in (插话); when a reply ends the queue goes as one question (Rust sends
// it after a moment too, if no page does).
import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { errorText, useToast } from "@/shared/feedback";
import { MAIN_KEY, MEMORIES_KEY, STATUS_KEY, parseRemember, queueKey, youziApi, useYouziStatus, type ChatMessage, type FileInfo, type MessageFile, type PageContextPayload, type Query, type Queued } from "./api";
import type { ComposerHandle } from "./Composer";
import { useKnowledge } from "./Knowledge";
import { useAskedSkills } from "./Plugins";
import { activeIn, messagesKey, useLiveReply, usePrepare } from "./useChat";

export const EMPTY_QUESTION = "请总结这些附件。";
export const asMessageFile = (f: FileInfo): MessageFile => ({ ...f, fileId: null, version: null, label: null });

export type Kind = "main" | "side" | "temp";

export function useConversation(o: { sessionId: number | null; kind: Kind; onStart?: () => void }) {
  const qc = useQueryClient();
  const toast = useToast();
  const status = useYouziStatus().data;
  const current = o.sessionId;
  const main = o.kind === "main";
  const composer = useRef<ComposerHandle>(null);
  const [pages, setPages] = useState(1);
  const [more, setMore] = useState(false);
  const [atts, setAtts] = useState<FileInfo[]>([]);
  const [remember, setRemember] = useState<{ entries: string[]; remainder: string } | null>(null);
  /** 「本条使用记忆」 (back on after each question and in another conversation). */
  const [memoryOn, setMemoryOn] = useState(true);
  useEffect(() => {
    setPages(1);
    setMore(false);
    setAtts([]);
    setMemoryOn(true);
  }, [current]);

  const sendQueued = useRef<() => void>(() => {});
  const live = useLiveReply({
    current,
    status,
    onStart: o.onStart,
    // a reply in the main conversation ended (not cut by 插话, which sends on its own): what was queued goes now
    onDone: (sid, state) => main && sid === current && state !== "interrupted" && sendQueued.current(),
  });
  const activeHere = activeIn(status, current);

  const messages = useQuery({
    queryKey: [...messagesKey(current), main ? pages : 0],
    queryFn: async (): Promise<ChatMessage[]> => {
      if (current == null) return [];
      if (!main) return youziApi.messages(current);
      let all: ChatMessage[] = [];
      let before: number | null = null;
      let rest = false;
      for (let i = 0; i < pages; i++) {
        const p = await youziApi.page(current, before);
        all = [...p.messages, ...all];
        rest = p.more;
        if (!p.more || !p.messages.length) break;
        before = p.messages[0].id;
      }
      setMore(rest);
      return all;
    },
    // more pages: the shown ones stay while the earlier ones load
    placeholderData: (prev, q) => (q?.queryKey[2] === current ? prev : undefined),
    // reloaded while a reply is being written: follow the saved checkpoints
    refetchInterval: activeHere && !live.live ? 1000 : false,
  });
  const queue = useQuery({
    queryKey: queueKey(current),
    queryFn: () => youziApi.queue(current!),
    enabled: main && current != null,
    // Rust sends it on its own a moment after a reply ends, if no page did
    refetchInterval: main && live.busyHere ? 1500 : false,
  });

  const draftKey = `s${current}`;
  const ask = useAskedSkills(draftKey);
  const knowledge = useKnowledge(current);
  const prep = usePrepare({ current, memory: o.kind !== "side", knowledge: null, knowledgeOn: knowledge.on });
  const busy = live.busyHere || prep.preparing != null;
  const memoryPlan = useQuery({
    queryKey: [...MEMORIES_KEY, "plan", current, memoryOn, status?.selection],
    queryFn: () => youziApi.memoryPlan(current, null, false, !memoryOn),
    enabled: o.kind !== "side" && current != null,
  });
  const saved = messages.data ?? [];
  const shown = live.shownWith(saved);

  const fail = (e: unknown) => toast(errorText(e), "error");
  const refreshQueue = () => qc.invalidateQueries({ queryKey: queueKey(current) });

  /** A question (with the page it is asked on, the 小窗's pill). False: not sent (the text comes back). */
  const send = async (text: string, page: { ctx: PageContextPayload; shown: Query } | null = null): Promise<boolean> => {
    if (current == null) return false;
    const r = o.kind !== "side" ? parseRemember(text) : null;
    if (r) {
      setRemember(r);
      return false; // the draft stays until the card is saved
    }
    prep.clearFail();
    const got = await prep.prepareFor(text || EMPTY_QUESTION, [], !memoryOn);
    if ("error" in got) {
      prep.failCard(got, () => composer.current?.send());
      return false;
    }
    setMemoryOn(true);
    const files = atts;
    const extras = { attachments: files.map((a) => a.id), passages: got.passages, memories: got.memories };
    const sent = await live.run("send", [text || EMPTY_QUESTION], (on) => youziApi.send(current, text, extras, page?.ctx ?? null, ask.asked, on), files.map(asMessageFile), page?.shown ?? null);
    if (!sent) return false;
    ask.clear(draftKey);
    setAtts([]);
    return true;
  };

  /** Enter while the main conversation writes: the line waits for the reply to end. */
  const enqueue = async (text: string): Promise<boolean> => {
    if (current == null) return false;
    try {
      await youziApi.queueAdd(current, text, atts.map((a) => a.id));
      setAtts([]);
      await refreshQueue();
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  };

  /** ⌘Enter: 插话 — the reply stops (kept, marked) and the queue with this line goes at once. */
  const cut = async (text: string): Promise<boolean> => {
    if (current == null) return false;
    const files = atts;
    const lines = [...(queue.data ?? []).map((q) => q.content || EMPTY_QUESTION), text || EMPTY_QUESTION];
    setAtts([]);
    qc.setQueryData<Queued[]>(queueKey(current), []);
    await live.run("send", lines, (on) => youziApi.interrupt(current, text, files.map((a) => a.id), on), files.map(asMessageFile), null, true);
    void refreshQueue();
    return true;
  };

  sendQueued.current = async () => {
    if (current == null) return;
    const q = await youziApi.queue(current).catch(() => [] as Queued[]);
    if (!q.length) return;
    qc.setQueryData<Queued[]>(queueKey(current), []);
    await live.run("send", q.map((x) => x.content || EMPTY_QUESTION), (on) => youziApi.sendQueued(current, on), q.flatMap((x) => x.files.map(asMessageFile)), null, true);
    void refreshQueue();
  };

  const unqueue = (id: number) => void youziApi.unqueue(id).then(refreshQueue, fail);

  /** An edit (text) or a regenerate / retry (null) of `m`, with passages for its question. */
  const versionRun = async (m: ChatMessage, text: string | null) => {
    const q = text != null ? m : saved[saved.findIndex((x) => x.id === m.id) - 1];
    prep.clearFail();
    const got = await prep.prepareFor(text ?? q?.content ?? "", [], false);
    if ("error" in got) {
      prep.failCard(got, () => void versionRun(m, text));
      return;
    }
    void live.run("version", [text ?? ""], (on) => (text != null ? youziApi.edit(m.id, text, got.passages, got.memories, on) : youziApi.regenerate(m.id, got.passages, got.memories, on)));
  };

  const stop = () => {
    const runId = live.live?.runId ?? activeHere?.run;
    if (runId != null) void youziApi.stop(runId).catch(fail);
  };
  const switchVersion = (m: ChatMessage, delta: -1 | 1) => void youziApi.switchVersion(m.id, delta).then(() => qc.invalidateQueries({ queryKey: messagesKey(current) }), fail);

  /** /记住 confirmed: save, then send the rest of the draft. */
  const saveRemember = async (entries: string[], _project: number | null, localOnly: boolean) => {
    const rest = remember?.remainder ?? "";
    await youziApi.remember(entries, null, localOnly, current);
    void qc.invalidateQueries({ queryKey: MEMORIES_KEY });
    setRemember(null);
    toast(entries.length > 1 ? `记住了 ${entries.length} 条` : "记住了");
    composer.current?.setText(rest);
    if (rest) setTimeout(() => composer.current?.send());
  };

  const addFiles = (files: FileInfo[]) => setAtts((have) => [...have, ...files.filter((f) => !have.some((h) => h.id === f.id))]);
  const removeFile = (id: number) => setAtts((have) => have.filter((a) => a.id !== id));

  return {
    status,
    composer,
    current,
    saved,
    shown,
    more: main && more,
    loadMore: () => setPages((p) => p + 1),
    loading: messages.isFetching,
    queued: queue.data ?? [],
    memory: { plan: memoryPlan.data ?? null, on: memoryOn, setOn: setMemoryOn },
    unqueue,
    busy,
    live: live.live,
    activeHere,
    followUp: live.followUp,
    ask,
    knowledge,
    prep,
    atts,
    addFiles,
    removeFile,
    send,
    enqueue,
    cut,
    versionRun,
    stop,
    switchVersion,
    remember,
    setRemember,
    saveRemember,
    refresh: () => {
      void qc.invalidateQueries({ queryKey: MAIN_KEY });
      void qc.invalidateQueries({ queryKey: STATUS_KEY });
    },
  };
}
