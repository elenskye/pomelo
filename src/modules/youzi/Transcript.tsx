// 柚子's message area:
// - Both sides render Markdown; the reply being written shows a caret; reasoning folds above a reply.
// - Actions under a message: copy (Markdown source), edit (questions) / regenerate (replies), version
//   switch "‹ 2/3 ›". The newest reply keeps its actions visible; others show them on hover. No branch
//   changes while a reply is being written. A failed / stopped / interrupted last reply offers 重试.
// - "已切换到 X" above a question answered by another model than the one before.
// - 「查了：…」 above a reply that looked things up in Pomelo; unfolds to what each lookup returned. Records
//   the lookups returned are linked where the finished reply names them; a click opens them like 全局搜索.
// - A question asked in the 小窗 shows 「带着：…」 (the page it went with), unfolding to what was sent.
// - Citations: a finished reply's [n] become chips and the sources it cites are listed under it
//   (来源); a record opens like 全局搜索 (a past conversation opens in 柚子), a file or 知识库 passage
//   shows its text with 打开文件.
// - Cards: a reply that proposed writes shows its card under the text: one tick per item (all on);
//   an edit the words fit several records lists them to pick one; long text shows its changes marked.
//   取消 / 确认 once the reply is finished; confirming writes the ticked ones in one ⌘Z step. Afterwards
//   each written item opens its record (已撤销 when it is gone or back to how it was), unticked ones are muted.
// - Skills: a question that asked for some shows them (「/联网搜索」) above it; web
//   sources (联网搜索, 书单 / 影单检索) open in the browser.
// - `compact`: the 小窗's narrow column.
// - Follows new text only while the reader is at the bottom (scrolling up stops it; ↓ comes back).
// - Links open in the browser (Rust); code blocks copy; right-click a formula → 复制 LaTeX; a selection
//   spanning messages or formulas copies as plain text with formulas as written.
// - ⌘F finds in the page with the CSS Custom Highlight API (no DOM changes).
// - The main conversation (`main`): a date line opens each day; only the last question can be edited and only
//   its reply regenerated (no versions kept); a reply joined from elsewhere carries its tag (「定时 · 名称」, a dot until
//   seen); lines queued while it writes show dashed after it (× takes one back); a cut reply (插话, 停下) shows 中断.
//   Earlier pages load when scrolled near the top (the reader stays where they were).
// - The main conversation: 「想起了 10/3 聊的…」 above a reply whose question recalled something from long ago
//   (a click jumps there, loading earlier pages); ⌘F finds in the whole conversation (`findAll`), newest first, each
//   step jumping to its message (`onJump`).
import { useCallback, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type ReactNode, type Ref } from "react";
import { useNavigate } from "react-router";
import { ArrowDown, Hourglass, X } from "@/shared/icons";
import { errorText, useToast } from "@/shared/feedback";
import { Tip } from "@/shared/handParts";
import { api } from "@/shared/ipc";
import { youziApi, type ChatMessage, type Queued, type QueryRecord, type Source } from "./api";
import { MessageFiles } from "./Files";
import { MarkdownView } from "./MarkdownView";
import { Item } from "./TranscriptItem";
import { PassageDialog } from "./TranscriptSources";
import { bodyText, clearFind, FindBar, findRanges, highlights, paintFind } from "./TranscriptFind";

export type TranscriptHandle = { openFind: () => void; closeFind: () => boolean; toBottom: () => void };
const WEEK = "日一二三四五六";
const dayOf = (d: Date) => `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
/** 「今天 · 12 月 4 日 · 周五」 for a message's time (none: being written, today). */
function dayLine(at: string): { key: string; label: string } {
  const d = at ? new Date(at.includes("T") || at.endsWith("Z") ? at : at.replace(" ", "T") + "Z") : new Date();
  const now = new Date();
  const y = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  const pre = dayOf(d) === dayOf(now) ? "今天 · " : dayOf(d) === dayOf(y) ? "昨天 · " : "";
  const year = d.getFullYear() === now.getFullYear() ? "" : `${d.getFullYear()} 年 `;
  return { key: dayOf(d), label: `${pre}${year}${d.getMonth() + 1} 月 ${d.getDate()} 日 · 周${WEEK[d.getDay()]}` };
}

/** "已切换到 X" goes on a question whose reply came from another model than the previous reply. */
function dividers(ms: ChatMessage[]) {
  const out = new Map<number, string>();
  let prev: string | null = null;
  ms.forEach((m, i) => {
    if (m.role !== "user") return;
    const next = ms[i + 1];
    const model = next?.role === "assistant" ? next.model : null;
    if (!model) return;
    if (prev && prev !== model) out.set(m.id, `已切换到 ${model}`);
    prev = model;
  });
  return out;
}

// ---------- the transcript ----------

export function Transcript(props: {
  ref?: Ref<TranscriptHandle>;
  /** Changes when another conversation opens (scrolls to the bottom, closes editors). */
  sessionKey: string;
  messages: ChatMessage[];
  busy: boolean;
  /** What an empty conversation shows. */
  empty?: ReactNode;
  onEdit: (m: ChatMessage, text: string) => void;
  onRegenerate: (m: ChatMessage) => void;
  /** ASK answered after its reply ended: send this as a new message. */
  onAskFollowUp?: (text: string) => void;
  onSwitch: (m: ChatMessage, delta: -1 | 1) => void;
  onOpenFile: (id: number) => void;
  /** Stops the reply being written (from its reading progress). */
  onStop?: () => void;
  /** Jump to a message (a search hit): scroll there, flash it, mark the words for a few seconds. */
  reveal?: { id: number; query: string; key: number } | null;
  /** The 小窗's narrow column. */
  compact?: boolean;
  /** More under each reply (DevJanitor's cards). */
  extra?: (m: ChatMessage, streaming: boolean) => ReactNode;
  /** The main conversation: date lines, only the last question changes. */
  main?: boolean;
  /** Lines waiting to go after the reply being written; × takes one back. */
  queued?: Queued[];
  onUnqueue?: (id: number) => void;
  /** Earlier messages to load (scrolled near the top). */
  more?: boolean;
  onMore?: () => void;
  /** The main conversation: ⌘F over all of it (message ids, oldest first), and a jump to a message (loading earlier pages). */
  findAll?: (q: string) => Promise<number[]>;
  onJump?: (id: number, query: string) => void;
}) {
  const { messages, busy } = props;
  const toast = useToast();
  const scroller = useRef<HTMLDivElement>(null);
  const column = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const [awayFromBottom, setAway] = useState(false);
  const [editing, setEditing] = useState<number | null>(null);
  const [find, setFind] = useState<{ query: string; ranges: Range[]; index: number } | null>(null);
  const [passage, setPassage] = useState<Source | null>(null);

  const distance = () => {
    const el = scroller.current;
    return el ? el.scrollHeight - el.scrollTop - el.clientHeight : 0;
  };
  const toBottom = useCallback(() => {
    following.current = true;
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
    setAway(false);
  }, []);

  // another conversation: start at the bottom, nothing being edited
  useLayoutEffect(() => {
    setEditing(null);
    toBottom();
  }, [props.sessionKey, toBottom]);
  // earlier messages came in above: the reader stays on what they were reading
  const anchor = useRef<{ first: number | undefined; height: number }>({ first: undefined, height: 0 });
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const first = messages[0]?.id;
    const a = anchor.current;
    if (a.first !== undefined && first !== a.first && !following.current && messages.some((m) => m.id === a.first)) el.scrollTop += el.scrollHeight - a.height;
    anchor.current = { first, height: el.scrollHeight };
  });
  // new text: follow only while at the bottom
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && following.current) el.scrollTop = el.scrollHeight;
  });

  // ----- find -----
  const runFind = useCallback((query: string, keep?: number) => {
    const root = column.current;
    if (!root) return;
    const ranges = findRanges(root, query);
    let index = 0;
    if (keep !== undefined) index = Math.min(keep, Math.max(0, ranges.length - 1));
    else {
      const top = scroller.current?.getBoundingClientRect().top ?? 0;
      const firstInView = ranges.findIndex((r) => r.getBoundingClientRect().top >= top);
      index = firstInView < 0 ? 0 : firstInView;
    }
    paintFind(ranges, index);
    setFind({ query, ranges, index });
    return { ranges, index };
  }, []);
  const reveal = (r: Range | undefined) => {
    const el = scroller.current;
    if (!r || !el) return;
    const rect = r.getBoundingClientRect();
    const box = el.getBoundingClientRect();
    following.current = false;
    el.scrollTop += rect.top - box.top - box.height / 2;
    setAway(distance() > 80);
  };
  // the whole main conversation: its matching messages, newest first; a step jumps to the next older one
  const [all, setAll] = useState<{ query: string; ids: number[]; at: number } | null>(null);
  const { findAll, onJump } = props;
  useEffect(() => {
    const q = find?.query.trim() ?? "";
    if (!findAll || !onJump) return;
    if (!q) {
      setAll(null);
      return;
    }
    let alive = true;
    const t = setTimeout(() => {
      void findAll(q)
        .then((ids) => {
          if (!alive) return;
          const newest = [...ids].reverse();
          setAll({ query: q, ids: newest, at: 0 });
          if (newest[0] != null) onJump(newest[0], q);
        })
        .catch(() => alive && setAll(null));
    }, 250);
    return () => {
      alive = false;
      clearTimeout(t);
    };
  }, [find?.query, findAll, onJump]);
  const onQuery = (query: string) => {
    const res = runFind(query);
    if (!findAll) reveal(res?.ranges[res.index]);
  };
  const step = (d: 1 | -1) => {
    if (all && onJump) {
      if (!all.ids.length) return;
      const at = (all.at + d + all.ids.length) % all.ids.length;
      setAll({ ...all, at });
      onJump(all.ids[at], all.query);
      return;
    }
    if (!find || !find.ranges.length) return;
    const index = (find.index + d + find.ranges.length) % find.ranges.length;
    paintFind(find.ranges, index);
    setFind({ ...find, index });
    reveal(find.ranges[index]);
  };
  const closeFind = () => {
    clearFind();
    setFind(null);
    setAll(null);
  };
  // content changed under an open find: re-mark without moving the reader
  const findQuery = find?.query;
  const findIndex = find?.index;
  const contentKey = messages.map((m) => `${m.id}:${m.state}:${m.content.length}:${m.reasoning.length}`).join("|");
  useEffect(() => {
    if (!findQuery) return;
    const t = setTimeout(() => runFind(findQuery, findIndex), 400);
    return () => clearTimeout(t);
  }, [contentKey, findQuery]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => clearFind, []);

  // ----- reveal (search hit): waits until the message is on screen -----
  const revealed = useRef<number | null>(null);
  useEffect(() => {
    const r = props.reveal;
    if (!r || revealed.current === r.key) return;
    const el = column.current?.querySelector<HTMLElement>(`[data-msg="${r.id}"]`);
    if (!el) return;
    revealed.current = r.key;
    following.current = false;
    el.scrollIntoView({ block: "center" });
    setAway(distance() > 80);
    el.classList.remove("youzi-flash");
    void el.offsetWidth;
    el.classList.add("youzi-flash");
    const ranges = r.query ? r.query.split(/\s+/).filter(Boolean).flatMap((w) => findRanges(el, w)) : [];
    if (ranges.length) highlights()?.set("youzi-reveal", new Highlight(...ranges));
    setTimeout(() => {
      highlights()?.delete("youzi-reveal");
      el.classList.remove("youzi-flash");
    }, 6000);
  });

  useImperativeHandle(props.ref, () => ({
    openFind: () => setFind((f) => f ?? { query: "", ranges: [], index: 0 }),
    closeFind: () => {
      if (!find) return false;
      closeFind();
      return true;
    },
    toBottom,
  }));

  // ----- copy: a selection across messages or formulas → plain text, formulas as written -----
  useEffect(() => {
    const onCopy = (e: ClipboardEvent) => {
      const root = column.current;
      const sel = window.getSelection();
      if (!root || !sel || sel.isCollapsed || !sel.rangeCount) return;
      const range = sel.getRangeAt(0);
      if (!root.contains(range.commonAncestorContainer)) return;
      const bodies = [...root.querySelectorAll("[data-body]")].filter((b) => range.intersectsNode(b));
      const math = bodies.some((b) => [...b.querySelectorAll("[data-source]")].some((n) => range.intersectsNode(n)));
      if (bodies.length < 2 && !math) return;
      const text = bodies
        .map((b) => bodyText(range, b, root))
        .filter(Boolean)
        .join("\n\n");
      if (!text) return;
      e.clipboardData?.setData("text/plain", text);
      e.preventDefault();
    };
    document.addEventListener("copy", onCopy);
    return () => document.removeEventListener("copy", onCopy);
  }, []);

  // ----- clicks inside messages: records, links, code copy -----
  const navigate = useNavigate();
  const openHit = (r: QueryRecord) => void navigate(r.module === "home" ? "/" : r.module === "kb" ? "/youzi" : `/${r.module}`, r.kind === "page" ? undefined : { state: { open: { ...r, detail: null, parent: r.parent ?? null, day: r.day ?? null, amount: null, currency: null, flow: null } } });
  const openRecord = (el: HTMLElement) => {
    const r = JSON.parse(el.dataset.record ?? "null") as QueryRecord | null;
    if (r) openHit(r);
  };
  const openSource = (s: Source) => {
    if (s.kind === "passage") return setPassage(s);
    if (s.kind === "web") return void (s.url && api.openLink(s.url).catch((e) => toast(errorText(e), "error")));
    if (!s.module || !s.recordKind || s.id == null) return;
    // a past conversation opens in 柚子 (on the message when it is one)
    if (s.module === "youzi") return openHit({ module: "youzi", kind: "chat", id: s.recordKind === "message" ? (s.parent ?? 0) : s.id, title: s.title, parent: s.recordKind === "message" ? s.id : null });
    openHit({ module: s.module, kind: s.recordKind, id: s.id, title: s.title, parent: s.parent, day: s.day });
  };
  const openCite = (el: HTMLElement) => {
    const s = JSON.parse(el.dataset.cite ?? "null") as Source | null;
    if (s) openSource(s);
  };
  const onKeyDown = (e: React.KeyboardEvent) => {
    const t = e.target as HTMLElement;
    const rec = t.closest?.(".record-link") as HTMLElement | null;
    const cite = t.closest?.(".cite-link") as HTMLElement | null;
    if ((rec || cite) && e.key === "Enter") {
      e.preventDefault();
      if (rec) openRecord(rec);
      else if (cite) openCite(cite);
    }
  };
  const onClick = (e: React.MouseEvent) => {
    const t = e.target as HTMLElement;
    const rec = t.closest(".record-link") as HTMLElement | null;
    if (rec) {
      openRecord(rec);
      return;
    }
    const cite = t.closest(".cite-link") as HTMLElement | null;
    if (cite) {
      openCite(cite);
      return;
    }
    const link = t.closest("a[href]") as HTMLAnchorElement | null;
    if (link && link.closest(".md")) {
      e.preventDefault();
      void api.openLink(link.getAttribute("href")!).catch((err) => toast(errorText(err), "error"));
      return;
    }
    const copy = t.closest('button[data-action="copy-code"]') as HTMLButtonElement | null;
    if (copy) {
      const code = copy.closest(".code-block")?.querySelector("code")?.textContent ?? "";
      void youziApi.copy(code.replace(/\n$/, "")).then(() => {
        const label = copy.querySelector("span");
        if (!label || copy.dataset.done) return;
        copy.dataset.done = "1";
        label.textContent = "已复制";
        setTimeout(() => {
          label.textContent = "复制";
          delete copy.dataset.done;
        }, 1200);
      });
    }
  };

  const divs = dividers(messages);
  const lastReply = [...messages].reverse().find((m) => m.role === "assistant")?.id;
  const lastId = messages[messages.length - 1]?.id;
  const lastAsked = messages.map((m) => m.role).lastIndexOf("user");
  /** The main conversation's last question of mine (a 委派's conclusion joins as a tagged one: not to be changed). */
  const lastQuestion = messages.reduce((at, m, i) => (m.role === "user" && !m.tag ? i : at), -1);
  const days = new Map<number, string>();
  if (props.main) {
    let prev = "";
    for (const m of messages) {
      const d = dayLine(m.createdAt);
      if (d.key !== prev) days.set(m.id, d.label);
      prev = d.key;
    }
  }
  const queued = props.queued ?? [];

  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      {find && <FindBar query={find.query} count={all && all.query === find.query.trim() ? all.ids.length : find.ranges.length} index={all && all.query === find.query.trim() ? all.at : find.index} onQuery={onQuery} onStep={step} onClose={closeFind} />}
      <div
        ref={scroller}
        onScroll={() => {
          const d = distance();
          if (d <= 4) following.current = true;
          else if (d > 60) following.current = false;
          setAway(!following.current && d > 80);
          if (props.more && props.onMore && (scroller.current?.scrollTop ?? 1000) < 160) props.onMore();
        }}
        onWheel={(e) => {
          if (e.deltaY < 0 && distance() > 0) following.current = false;
        }}
        onClick={onClick}
        onKeyDown={onKeyDown}
        className="-m-1 min-h-0 flex-1 overflow-y-auto p-1"
      >
        {messages.length === 0 && !queued.length ? (
          <div className="flex h-full items-center justify-center pb-16 text-lg">{props.empty}</div>
        ) : (
          <div ref={column} className={`relative mx-auto max-w-3xl space-y-6 pt-2 pb-6 ${props.compact ? "px-4" : "px-8"}`}>
            {messages.map((m, i) => (
              <Item
                key={m.id}
                m={m}
                divider={divs.get(m.id) ?? null}
                day={days.get(m.id) ?? null}
                pinned={m.id === lastReply}
                busy={busy}
                last={m.id === lastId}
                editable={!props.main || i === lastQuestion}
                regenerable={!props.main || (i > lastAsked && lastAsked >= 0 && !m.tag)}
                editing={editing === m.id}
                onEdit={() => setEditing(m.id)}
                onCancelEdit={() => setEditing(null)}
                onSubmitEdit={(text) => {
                  setEditing(null);
                  props.onEdit(m, text);
                }}
                onRegenerate={() => props.onRegenerate(m)}
                onSwitch={(d) => props.onSwitch(m, d)}
                onOpenFile={props.onOpenFile}
                onOpenSource={openSource}
                onOpenRecord={openHit}
                onAskFollowUp={props.onAskFollowUp}
                extra={props.extra}
                onStop={props.onStop}
                onRecall={props.onJump ? (id) => props.onJump!(id, "") : undefined}
              />
            ))}
            {queued.map((q) => (
              <div key={`q${q.id}`} className="flex flex-col items-end">
                <MessageFiles files={q.files} onOpen={props.onOpenFile} />
                <div className="yz-queued">
                  <MarkdownView body source={q.content} />
                  <span className="pm-tip-host yz-qmark">
                    <Hourglass size={14} />
                    <Tip>排着</Tip>
                  </span>
                  {props.onUnqueue && (
                    <button type="button" aria-label="撤回" className="pm-tip-host yz-qx" onClick={() => props.onUnqueue!(q.id)}>
                      <X size={12} />
                      <Tip>撤回</Tip>
                    </button>
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
      {awayFromBottom && (
        <button
          type="button"
          aria-label="回到底部"
          title="回到底部"
          onClick={toBottom}
          className="absolute bottom-3 left-1/2 z-10 flex size-8 -translate-x-1/2 items-center justify-center rounded-full border bg-popover text-muted-foreground shadow-md hover:text-foreground"
        >
          <ArrowDown size={15} />
        </button>
      )}
      {passage && <PassageDialog source={passage} onClose={() => setPassage(null)} />}
    </div>
  );
}
