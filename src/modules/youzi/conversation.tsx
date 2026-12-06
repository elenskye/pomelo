// One conversation on a page (2.0 P3): the main one (YouziPage), a 子对话 (Sides.tsx) or a temp one (SideChat, 速记's
// 问柚子). It keeps what they share: the saved path (the main one in pages of 40, more as it is scrolled up), the reply
// being written laid over it, 知识库 passages chosen before a question (not in a 子对话), skills, the draft's
// attachments, edits and regenerations. 第一次见面 (2.0 P5): an empty main conversation (and 记忆本) — 柚子 speaks first. The main conversation also queues: Enter while it writes adds the line
// to its queue (kept in youzi.db), ⌘Enter cuts in (插话); when a reply ends the queue goes as one question (Rust sends
// it after a moment too, if no page does). What the pages show of it the same way: the input's 联网 and 知识库
// (ChatTools) and what the transcript does with its messages (transcriptActions). An assistant's own conversation
// (DevJanitor's Agent, Rater's 复盘) has its own draft key and a fixed 知识库 setting instead of the switch.
import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Globe } from "@/shared/icons";
import { errorText, useToast } from "@/shared/feedback";
import { MAIN_KEY, MEMO_KEY, STATUS_KEY, WEB_SKILL, queueKey, youziApi, useYouziStatus, type ChatMessage, type FileInfo, type PageContextPayload, type Query, type Queued } from "./api";
import { toolClass, type ComposerHandle } from "./Composer";
import { openFile } from "./Files";
import { KnowledgeButton, useKnowledge } from "./Knowledge";
import { useYouziNav } from "./handbook/nav";
import { useAskedSkills } from "./skills";
import { activeIn, messagesKey, useLiveReply, usePrepare } from "./useChat";

const EMPTY_QUESTION = "请总结这些附件。";

export type Kind = "main" | "side" | "temp" | "assistant";

/** `draftKey`: the composer's (default s<id>); `knowledge`: fixed on / off (no per-conversation switch); `reload`: refetched on mount. */
export function useConversation(o: { sessionId: number | null; kind: Kind; onStart?: () => void; draftKey?: string; knowledge?: boolean; reload?: boolean }) {
  const qc = useQueryClient();
  const toast = useToast();
  const status = useYouziStatus().data;
  const current = o.sessionId;
  const main = o.kind === "main";
  const composer = useRef<ComposerHandle>(null);
  const [pages, setPages] = useState(1);
  const [more, setMore] = useState(false);
  const [atts, setAtts] = useState<FileInfo[]>([]);
  useEffect(() => {
    setPages(1);
    setMore(false);
    setAtts([]);
  }, [current]);

  const sendQueued = useRef<() => void>(() => {});
  const live = useLiveReply({
    current,
    status,
    onStart: o.onStart,
    // a reply in the main conversation ended (not cut by 插话, which sends on its own): what was queued goes now
    onDone: (sid, state) => {
      if (main && sid === current && state !== "interrupted") sendQueued.current();
      // 柚子 may have written the 记忆本
      if (main) void qc.invalidateQueries({ queryKey: MEMO_KEY });
    },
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
    ...(o.reload ? { refetchOnMount: "always" as const } : {}),
  });
  const queue = useQuery({
    queryKey: queueKey(current),
    queryFn: () => youziApi.queue(current!),
    enabled: main && current != null,
    // Rust sends it on its own a moment after a reply ends, if no page did
    refetchInterval: main && live.busyHere ? 1500 : false,
  });

  const draftKey = o.draftKey ?? `s${current}`;
  const ask = useAskedSkills(draftKey);
  const knowledge = useKnowledge(o.knowledge == null ? current : null);
  const prep = usePrepare({ current, knowledgeOn: o.knowledge ?? knowledge.on });
  const busy = live.busyHere || prep.preparing != null;
  const saved = messages.data ?? [];
  const shown = live.shownWith(saved);

  // 第一次见面: the main conversation loaded empty, nothing queued or writing — Rust checks again (and the 记忆本)
  const greeted = useRef<number | null>(null);
  const empty = main && current != null && messages.isSuccess && !messages.isPlaceholderData && saved.length === 0 && queue.isSuccess && !(queue.data ?? []).length && !live.busyHere;
  useEffect(() => {
    if (!empty || greeted.current === current) return;
    greeted.current = current;
    void live.run("send", [], (on) => youziApi.greet(on));
  }, [empty, current]); // eslint-disable-line react-hooks/exhaustive-deps

  const fail = (e: unknown) => toast(errorText(e), "error");
  const refreshQueue = () => qc.invalidateQueries({ queryKey: queueKey(current) });

  /** A question (with the page it is asked on, the 小窗's pill). False: not sent (the text comes back). */
  const send = async (text: string, page: { ctx: PageContextPayload; shown: Query } | null = null): Promise<boolean> => {
    if (current == null) return false;
    prep.clearFail();
    const got = await prep.prepareFor(text || EMPTY_QUESTION);
    if ("error" in got) {
      prep.failCard(got, () => composer.current?.send());
      return false;
    }
    const files = atts;
    const extras = { attachments: files.map((a) => a.id), passages: got.passages };
    const sent = await live.run("send", [text || EMPTY_QUESTION], (on) => youziApi.send(current, text, extras, page?.ctx ?? null, ask.asked, on), files, page?.shown ?? null);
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
    await live.run("send", lines, (on) => youziApi.interrupt(current, text, files.map((a) => a.id), on), files, null, true);
    void refreshQueue();
    return true;
  };

  sendQueued.current = async () => {
    if (current == null) return;
    const q = await youziApi.queue(current).catch(() => [] as Queued[]);
    if (!q.length) return;
    qc.setQueryData<Queued[]>(queueKey(current), []);
    await live.run("send", q.map((x) => x.content || EMPTY_QUESTION), (on) => youziApi.sendQueued(current, on), q.flatMap((x) => x.files), null, true);
    void refreshQueue();
  };

  const unqueue = (id: number) => void youziApi.unqueue(id).then(refreshQueue, fail);

  /** An edit (text) or a regenerate / retry (null) of `m`, with passages for its question. */
  const versionRun = async (m: ChatMessage, text: string | null) => {
    const q = text != null ? m : saved[saved.findIndex((x) => x.id === m.id) - 1];
    prep.clearFail();
    const got = await prep.prepareFor(text ?? q?.content ?? "");
    if ("error" in got) {
      prep.failCard(got, () => void versionRun(m, text));
      return;
    }
    void live.run("version", [text ?? ""], (on) => (text != null ? youziApi.edit(m.id, text, got.passages, on) : youziApi.regenerate(m.id, got.passages, on)));
  };

  const stop = () => {
    const runId = live.live?.runId ?? activeHere?.run;
    if (runId != null) void youziApi.stop(runId).catch(fail);
  };
  const switchVersion = (m: ChatMessage, delta: -1 | 1) => void youziApi.switchVersion(m.id, delta).then(() => qc.invalidateQueries({ queryKey: messagesKey(current) }), fail);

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
    unqueue,
    busy,
    /** A reply being written here (this page's or one the status still has), the preparation not counted. */
    replying: live.busyHere || !!activeHere,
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
    refresh: () => {
      void qc.invalidateQueries({ queryKey: MAIN_KEY });
      void qc.invalidateQueries({ queryKey: STATUS_KEY });
    },
  };
}

type Conversation = ReturnType<typeof useConversation>;

/** What <Transcript> does with a conversation's messages (edit, regenerate, versions, files, stop, ASK answered late). */
export const transcriptActions = (c: Conversation, toast: ReturnType<typeof useToast>) => ({
  onEdit: (m: ChatMessage, text: string) => void c.versionRun(m, text),
  onRegenerate: (m: ChatMessage) => void c.versionRun(m, null),
  onSwitch: c.switchVersion,
  onOpenFile: (id: number) => openFile(id, toast),
  onStop: c.stop,
  onAskFollowUp: c.followUp,
});

/** By the input: 联网 (when that skill is on) and the 知识库 button (`kb` false: not there). */
export function ChatTools(props: { c: Conversation; kb?: boolean }) {
  const { c } = props;
  const go = useYouziNav();
  const web = c.ask.skills.find((s) => s.key === WEB_SKILL);
  const asked = c.ask.asked.includes(WEB_SKILL);
  return (
    <>
      {web?.enabled && (
        <button type="button" aria-pressed={asked} onClick={() => c.ask.toggle(WEB_SKILL)} className={`${toolClass} ${asked ? "bg-accent text-accent-foreground" : ""}`}>
          <Globe size={14} /> 联网
        </button>
      )}
      {props.kb !== false && <KnowledgeButton kb={c.knowledge} onManage={go.kb} />}
    </>
  );
}
