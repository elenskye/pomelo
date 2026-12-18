// What the 柚子 page and the 小窗 share about conversations:
// - useLiveReply: replies being written are laid over their saved paths as they stream (a new question
//   shows at once). Each conversation has its own (several write side by side; a reply waiting to retry a busy
//   cloud service shows 云端忙); at most ~25 repaints a second; when the stream is lost (reload) the
//   reading progress and the queue come from the status and the saved checkpoints are polled.
// - usePrepare: 知识库 passages chosen before a question is saved (through 8081 when there are any); if
//   8081 can't be used a card asks: send without, retry or cancel (PrepNotices).
// Every conversation exists before its first question (the main one, a 子对话, a temp one), so a reply always
// knows its session; lines queued in the main conversation go as one question (several bubbles), and 插话 starts its
// reply while the cut one is still ending.
import { useCallback, useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { errorText, useToast } from "@/shared/feedback";
import { Button } from "@/shared/ui";
import type { JanitorCard } from "./assistants/janitorApi";
import { MAIN_KEY, SIDES_KEY, STATUS_KEY, youziApi, type ActiveRun, type Ask, type ChatMessage, type FileInfo, type Note, type Passage, type YouziStatus, type Query, type ReadingProgress, type Sent, type Source, type StreamEvent, type Card, type FileEdit, type UsedMemory, type Recalled, type Delegation } from "./api";

export const messagesKey = (id: number | null) => ["youzi", "messages", id];

type Live = {
  /** send: a new question (shown at once); version: an edit / regenerate (shown once the path has it). */
  kind: "send" | "version";
  /** A new question's lines (several: queued ones sent together). */
  prompts: string[];
  sessionId: number;
  messageId: number | null;
  runId: number | null;
  content: string;
  reasoning: string;
  reasoningStart: number | null;
  reasoningMs: number | null;
  done: boolean;
  /** Waiting to retry a busy cloud service. */
  queued: boolean;
  /** A new question's files and page (shown at once with it). */
  files: FileInfo[];
  page: Query | null;
  reading: ReadingProgress | null;
  notes: Note[];
  /** Lookups in Pomelo so far. */
  queries: Query[];
  /** Numbered sources so far (the whole list each time). */
  sources: Source[];
  /** What it proposed to write so far. */
  card: Card | null;
  /** 改文件: the changes it proposed. */
  edit: FileEdit | null;
  /** ASK: what it asked me. */
  asks: Ask[];
  /** DevJanitor: its cards so far. */
  janitor: JanitorCard[] | null;
  delegations: Delegation[] | null;
  /** The main conversation: what the question recalled. */
  recalled: { list: Recalled[]; note: string | null; memories: UsedMemory[] } | null;
};

const MOODS = ["开心", "调皮", "惊讶", "担心", "困", "平常"];
const MOOD_EDGE = /^[*_「」（）()]+|[*_「」（）()]+$/g;
/** The reply without its 「心情：…」 line, as Rust's talk.rs split_mood leaves it (looked for among the last three filled
 *  lines); `writing`: a last line that may still become it is hidden too (no flash before Rust takes it away). */
function hideMood(text: string, writing: boolean): string {
  const lines = text.trimEnd().split("\n");
  const filled = lines.flatMap((l, i) => (l.trim() ? [i] : [])).slice(-3).reverse();
  for (const i of filled) {
    const line = lines[i].trim().replace(MOOD_EDGE, "");
    const word = line.startsWith("心情") ? line.slice(2).replace(/^[：: ]+/, "").trim() : null;
    const coming = writing && i === filled[0] && (word == null ? line !== "" && "心情".startsWith(line) : MOODS.some((m) => m.startsWith(word)));
    if (!coming && (word == null || !MOODS.includes(word))) continue;
    const head = lines.slice(0, i).join("\n").trimEnd();
    const tail = lines.slice(i + 1).join("\n");
    return (tail.trim() ? `${head}\n${tail.replace(/^\n+/, "")}` : head).replace(/^\n+/, "");
  }
  return text;
}

/** What the status says is being written in `session` (a reply or a summary). */
export const activeIn = (status: YouziStatus | undefined, session: number | null): ActiveRun | null => (session == null ? null : (status?.active.find((a) => a.session === session) ?? null));

/** `onDone`: a reply in a session ended (its state) — the main conversation sends what was queued meanwhile. */
export function useLiveReply(opts: { current: number | null; status: YouziStatus | undefined; onStart?: () => void; onDone?: (sessionId: number, state: string) => void }) {
  const qc = useQueryClient();
  const toast = useToast();
  const [lives, setLives] = useState<Live[]>([]);
  const livesRef = useRef<Live[]>([]);
  const paintTimer = useRef(0);
  const { current, status } = opts;

  const repaint = useCallback(() => setLives(livesRef.current.map((l) => ({ ...l }))), []);
  // at most ~25 repaints a second while text streams in (a timer: animation frames pause when hidden)
  const paint = useCallback(() => {
    if (paintTimer.current) return;
    paintTimer.current = window.setTimeout(() => {
      paintTimer.current = 0;
      repaint();
    }, 40);
  }, [repaint]);
  useEffect(() => () => clearTimeout(paintTimer.current), []);

  // replies this page didn't start (a 定时任务, or from before a reload) ended: show how they ended
  const lastActive = useRef<ActiveRun[]>([]);
  const activeKey = (status?.active ?? []).map((a) => a.run).join();
  useEffect(() => {
    const now = status?.active ?? [];
    const ended = lastActive.current.filter((a) => !now.some((x) => x.run === a.run));
    ended.forEach((a) => void qc.invalidateQueries({ queryKey: messagesKey(a.session) }));
    if (ended.length) {
      void qc.invalidateQueries({ queryKey: MAIN_KEY });
      void qc.invalidateQueries({ queryKey: ["youzi", "main-days"] });
    }
    lastActive.current = now;
  }, [activeKey]); // eslint-disable-line react-hooks/exhaustive-deps

  const finishLive = useCallback(
    async (l: Live) => {
      await qc.invalidateQueries({ queryKey: messagesKey(l.sessionId) });
      void qc.invalidateQueries({ queryKey: SIDES_KEY });
      void qc.invalidateQueries({ queryKey: MAIN_KEY });
      void qc.invalidateQueries({ queryKey: ["youzi", "main-days"] });
      void qc.invalidateQueries({ queryKey: STATUS_KEY });
      if (livesRef.current.includes(l)) {
        livesRef.current = livesRef.current.filter((x) => x !== l);
        repaint();
      }
    },
    [qc, repaint],
  );

  /** The events of one reply, into its own live state. */
  const handler = (l: Live) => (e: StreamEvent) => {
    if (!livesRef.current.includes(l)) return;
    if (e.kind === "reasoning") {
      l.queued = false;
      l.reasoningStart ??= Date.now();
      l.reasoning += e.text;
    } else if (e.kind === "content") {
      l.queued = false;
      if (l.reasoningStart != null && l.reasoningMs == null) l.reasoningMs = Date.now() - l.reasoningStart;
      l.content += e.text;
    } else if (e.kind === "queued") {
      l.queued = e.on;
    } else if (e.kind === "reading") {
      l.reading = e.total > 0 ? { current: e.current, total: e.total, label: e.label } : null;
    } else if (e.kind === "note") {
      const i = l.notes.findIndex((n) => n.label === e.label);
      if (i >= 0) l.notes[i] = { label: e.label, content: e.content };
      else l.notes.push({ label: e.label, content: e.content });
    } else if (e.kind === "query") {
      const { kind: _, ...q } = e;
      l.queries.push(q);
    } else if (e.kind === "sources") {
      l.sources = e.list;
    } else if (e.kind === "card") {
      l.card = e.card;
    } else if (e.kind === "earlierCard") {
      // the message that has it, in the saved path (reloaded once the reply ends anyway)
      qc.setQueriesData<ChatMessage[]>({ queryKey: messagesKey(l.sessionId) }, (list) => list?.map((m) => (m.card?.runId === e.card.runId ? { ...m, card: e.card } : m)));
    } else if (e.kind === "edit") {
      l.edit = e.edit;
    } else if (e.kind === "ask") {
      l.asks = [...l.asks.filter((a) => a.id !== e.ask.id), e.ask];
    } else if (e.kind === "janitor") {
      l.janitor = e.cards;
    } else if (e.kind === "delegations") {
      l.delegations = e.list;
    } else if (e.kind === "recalled") {
      l.recalled = { list: e.list, note: e.note, memories: e.memories };
    } else {
      l.done = true;
      l.queued = false;
      l.reasoningMs = e.reasoningMs ?? l.reasoningMs;
      opts.onDone?.(l.sessionId, e.state);
      if (l.messageId != null) void finishLive(l); // else: run() finishes once it knows the ids
    }
    paint();
  };

  /** The reply being written in the open conversation (the newest: a cut one may still be ending). */
  const live = [...lives].reverse().find((l) => l.sessionId === current && (!l.done || l.messageId == null)) ?? lives.find((l) => l.sessionId === current) ?? null;
  /** The open conversation is writing (here, or per the status). */
  const busyHere = lives.some((l) => l.sessionId === current && !l.done) || activeIn(status, current) != null;

  /** Starts a reply (send / edit / regenerate) and lays it over the path as it streams. `cut`: 插话 — the reply being
   *  written here is ending, this one starts anyway. The call may send nothing (null: the queue was empty). */
  const run = async (kind: Live["kind"], prompts: string[], call: (on: (e: StreamEvent) => void) => Promise<Sent | null>, files: FileInfo[] = [], page: Query | null = null, cut = false): Promise<Sent | null> => {
    if (current == null) return null;
    if (!cut && (livesRef.current.some((l) => l.sessionId === current && !l.done) || activeIn(status, current))) return null;
    const l: Live = { kind, prompts, sessionId: current, messageId: null, runId: null, asks: [], janitor: null, delegations: null, recalled: null, content: "", reasoning: "", reasoningStart: null, reasoningMs: null, done: false, queued: false, files, page, reading: null, notes: [], queries: [], sources: [], card: null, edit: null };
    livesRef.current = [...livesRef.current, l];
    repaint();
    opts.onStart?.();
    try {
      const sent = await call(handler(l));
      if (!sent) {
        livesRef.current = livesRef.current.filter((x) => x !== l);
        repaint();
        return null;
      }
      Object.assign(l, { messageId: sent.messageId, runId: sent.runId });
      repaint(); // the ids now, before the saved path (which has these messages) comes back
      await qc.invalidateQueries({ queryKey: messagesKey(sent.sessionId) });
      void qc.invalidateQueries({ queryKey: ["youzi", "main-days"] });
      void qc.invalidateQueries({ queryKey: SIDES_KEY });
      void qc.invalidateQueries({ queryKey: STATUS_KEY });
      if (l.done) void finishLive(l);
      else paint();
      return sent;
    } catch (err) {
      toast(errorText(err), "error");
      livesRef.current = livesRef.current.filter((x) => x !== l);
      repaint();
      return null;
    }
  };

  /** The saved path with the reply being written laid over it. */
  const shownWith = (saved: ChatMessage[]): ChatMessage[] => {
    let shown = saved;
    if (live) {
      const overlay = (m: ChatMessage): ChatMessage => ({
        ...m,
        content: hideMood(live.content, !live.done),
        reasoning: live.reasoning,
        reasoningMs: live.reasoningMs,
        state: live.done ? m.state : "streaming",
        queued: !live.done && live.queued,
        reading: live.done ? null : live.reading,
        notes: live.notes.length ? live.notes : m.notes,
        queries: live.queries.length ? [...live.queries] : m.queries,
        sources: live.sources.length ? live.sources : m.sources,
        card: live.card ?? m.card,
        edit: live.edit ?? m.edit,
        asks: live.asks.length ? live.asks : m.asks,
        janitor: live.janitor ?? m.janitor,
        delegations: live.delegations ?? m.delegations,
        recalls: live.recalled?.list ?? m.recalls,
        recallNote: live.recalled ? live.recalled.note : m.recallNote,
        memories: live.recalled?.memories ?? m.memories,
      });
      if (live.messageId != null && saved.some((m) => m.id === live.messageId)) shown = saved.map((m) => (m.id === live.messageId ? overlay(m) : m));
      else if (live.kind === "send") {
        const base = { createdAt: "", model: null, error: null, reasoning: "", reasoningMs: null, versionIndex: 1, versionCount: 1, notes: [], memories: [], queries: [], sources: [], card: null, page: null };
        shown = [
          ...saved,
          ...live.prompts.map((p, i): ChatMessage => ({ ...base, id: -1 - i, role: "user", content: p, state: "complete", files: i === live.prompts.length - 1 ? live.files : [], page: live.page })),
          overlay({ ...base, id: -100, role: "assistant", content: "", state: "streaming", files: [] }),
        ];
      }
    }
    // the stream was lost (the page reloaded meanwhile): the reading progress and the queue come from the status
    const a = activeIn(status, current);
    if (!live && a) shown = shown.map((m) => (m.role === "assistant" && m.state === "streaming" ? { ...m, reading: a.reading, queued: a.queued } : m));
    return shown;
  };

  /** Conversations writing now (this page's and the status's): the dots in the list. */
  const writing = [...new Set([...lives.flatMap((l) => (!l.done ? [l.sessionId] : [])), ...(status?.active ?? []).map((a) => a.session)])];

  /** ASK answered after its reply ended: the answer goes on as a new message. */
  const followUp = (text: string) => current != null && void run("send", [text], (on) => youziApi.send(current, text, { attachments: [], passages: [] }, null, [], on));
  return { live, busyHere, run, shownWith, writing, followUp };
}

type PrepFail = { title: string; message: string; without: () => void; retry: () => void };
/** `retrieval`: 知识库 when it was searched. (The 记忆本 is Rust's: nothing to pick here.) */
type Prepared = { passages: Passage[] } | { error: string; retrieval: string | null };

/** `knowledgeOn`: the conversation's 知识库 switch (Rust reads its libraries). */
export function usePrepare(opts: { current: number | null; knowledgeOn: boolean }) {
  const [preparing, setPreparing] = useState<string | null>(null);
  const [prepFail, setPrepFail] = useState<PrepFail | null>(null);
  const skipNext = useRef(false);
  const { current, knowledgeOn } = opts;

  /** Passages for a question (through 8081 when there are any); an error = 8081 couldn't be used. */
  const prepareFor = async (question: string): Promise<Prepared> => {
    if (skipNext.current) {
      skipNext.current = false;
      return { passages: [] };
    }
    let retrieval: string | null = null;
    try {
      const rp = knowledgeOn ? await youziApi.retrievalPlan(current, null) : null;
      const kb = rp?.knowledge ?? null;
      retrieval = kb && kb.ready + kb.pending > 0 ? "知识库" : null;
      if (!retrieval) return { passages: [] };
      setPreparing(`正在检索${retrieval}…`);
      const passages = await youziApi.retrieve(current, question, null);
      return { passages };
    } catch (e) {
      return { error: errorText(e), retrieval };
    } finally {
      setPreparing(null);
    }
  };
  /** Shows the card for a failed preparation; `again` repeats the send (once without, or as is). */
  const failCard = (f: { error: string; retrieval: string | null }, again: () => void) =>
    setPrepFail({
      title: `无法检索${f.retrieval ?? ""}`,
      message: f.error,
      without: () => {
        skipNext.current = true;
        again();
      },
      retry: again,
    });
  return { prepareFor, failCard, preparing, prepFail, clearFail: () => setPrepFail(null) };
}

/** 「正在检索知识库…」 and the card when 8081 couldn't be used. */
export function PrepNotices(props: { prep: ReturnType<typeof usePrepare> }) {
  const { preparing, prepFail, clearFail } = props.prep;
  return (
    <>
      {prepFail && (
        <div className="rounded-card border bg-card px-3 py-2 text-sm">
          <p className="font-bold text-destructive">{prepFail.title}</p>
          <p className="mt-0.5 text-muted-foreground">{prepFail.message}</p>
          <div className="mt-2 flex flex-wrap gap-2">
            <Button
              className="py-1"
              onClick={() => {
                clearFail();
                prepFail.without();
              }}
            >
              直接发送
            </Button>
            <Button
              className="py-1"
              onClick={() => {
                clearFail();
                prepFail.retry();
              }}
            >
              重试
            </Button>
            <Button variant="ghost" className="py-1" onClick={clearFail}>
              取消
            </Button>
          </div>
        </div>
      )}
      {preparing && <p className="animate-pulse px-1 text-xs text-muted-foreground">{preparing}</p>}
    </>
  );
}
