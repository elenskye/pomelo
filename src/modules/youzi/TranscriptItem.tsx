// One message in Transcript.tsx: the question or reply with what goes above and under it (see Transcript.tsx's header).
import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { AlarmClock, Send, History, ChevronLeft, ChevronRight, Copy, ExternalLink, FileDown, MapPin, NotebookPen, Pencil, RotateCcw, Square } from "@/shared/icons";
import { errorText, useToast } from "@/shared/feedback";
import { ThinkLine, Tip } from "@/shared/handParts";
import { Button } from "@/shared/ui";
import { Menu, type MenuAt, type MenuRow } from "@/app/Menu";
import { youziApi, type ChatMessage, type Note, type Query, type QueryRecord, type ReadingProgress, type Recalled, type Source } from "./api";
import { MessageFiles } from "./Files";
import { AskCard, AskedLines } from "./AskCard";
import { EditCard, EditFileTag, WordDialog } from "./Work";
import { UsedMemories, useMemoBox } from "./Memo";
import { DelegationCards } from "./Delegations";
import { MarkdownView, citedIn } from "./MarkdownView";
import { SourceList } from "./TranscriptSources";
import { ProposalCard } from "./ProposalCard";

const RETRYABLE = new Set(["failed", "cancelled", "interrupted"]);

function thinkingLabel(ms: number | null, live: boolean) {
  if (live) return "正在思考…";
  if (ms == null) return "思考过程";
  const s = Math.max(1, Math.round(ms / 1000));
  return s < 60 ? `已思考 ${s} 秒` : `已思考 ${Math.floor(s / 60)} 分 ${s % 60} 秒`;
}

export function ActionButton(props: { label: string; onClick: () => void; disabled?: boolean; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-label={props.label}
      title={props.label}
      disabled={props.disabled}
      onClick={props.onClick}
      className="inline-flex size-7 items-center justify-center rounded-control text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-30"
    >
      {props.children}
    </button>
  );
}

function CopyButton(props: { text: string }) {
  const [done, setDone] = useState(false);
  const toast = useToast();
  return (
    <ActionButton
      label={done ? "已复制" : "复制"}
      onClick={() =>
        void youziApi.copy(props.text).then(
          () => {
            setDone(true);
            setTimeout(() => setDone(false), 1200);
          },
          (e) => toast(errorText(e), "error"),
        )
      }
    >
      {done ? <span className="text-xs">✓</span> : <Copy size={14} />}
    </ActionButton>
  );
}

function Versions(props: { m: ChatMessage; disabled: boolean; onSwitch: (delta: -1 | 1) => void }) {
  const { m } = props;
  if (m.versionCount <= 1) return null;
  return (
    <span className="inline-flex items-center text-xs text-muted-foreground tabular-nums">
      <ActionButton label="上一个版本" disabled={props.disabled || m.versionIndex <= 1} onClick={() => props.onSwitch(-1)}>
        <ChevronLeft size={14} />
      </ActionButton>
      {m.versionIndex}/{m.versionCount}
      <ActionButton label="下一个版本" disabled={props.disabled || m.versionIndex >= m.versionCount} onClick={() => props.onSwitch(1)}>
        <ChevronRight size={14} />
      </ActionButton>
    </span>
  );
}

function EditBox(props: { initial: string; onCancel: () => void; onSubmit: (text: string) => void }) {
  const [text, setText] = useState(props.initial);
  const ref = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 320)}px`;
  }, [text]);
  useEffect(() => {
    const el = ref.current;
    el?.focus();
    el?.setSelectionRange(el.value.length, el.value.length);
  }, []);
  const submit = () => text.trim() && props.onSubmit(text);
  return (
    <div className="ml-auto w-full max-w-[85%] rounded-card border bg-card p-3 focus-within:ring-2 focus-within:ring-ring">
      <textarea
        ref={ref}
        value={text}
        spellCheck={false}
        aria-label="修改问题"
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            props.onCancel();
          } else if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && e.keyCode !== 229) {
            e.preventDefault();
            submit();
          }
        }}
        className="w-full resize-none bg-transparent font-reading text-[15px] leading-relaxed outline-none"
      />
      <div className="mt-2 flex justify-end gap-2">
        <Button onClick={props.onCancel}>取消</Button>
        <Button variant="primary" disabled={!text.trim()} onClick={submit}>
          发送
        </Button>
      </div>
    </div>
  );
}

function Notice(props: { m: ChatMessage; retry?: () => void }) {
  const { m } = props;
  if (m.state === "interrupted")
    return (
      <div data-find-skip className="mt-1 flex items-center gap-1.5 text-sm text-muted-foreground">
        <Square size={11} className="text-destructive" />
        中断
      </div>
    );
  const text = m.state === "failed" ? `生成失败：${m.error ?? "原因不明"}` : m.state === "cancelled" ? "已停止" : null;
  if (!text) return null;
  return (
    <div data-find-skip className={`mt-1.5 flex items-center gap-3 text-sm ${m.state === "failed" ? "text-destructive" : "text-muted-foreground"}`}>
      <span>{text}</span>
      {props.retry && (
        <button type="button" onClick={props.retry} className="text-primary hover:underline">
          重试
        </button>
      )}
    </div>
  );
}

/** A reply reading material in segments: a progress bar and what it is reading. */
function Reading(props: { r: ReadingProgress; onStop?: () => void }) {
  const { current, total, label } = props.r;
  // 年度总结 reads its year month by month
  const monthly = /^正在读 \d+ 月$/.test(label);
  return (
    <div data-find-skip className="mb-2 max-w-md rounded-card border bg-card px-3 py-2 text-sm">
      <div className="flex items-center gap-2">
        <span className="font-bold">{monthly ? "正在读这一年" : "正在分段阅读"}</span>
        <div className="flex-1" />
        {props.onStop && (
          <button type="button" onClick={props.onStop} className="rounded-control px-1.5 text-xs text-muted-foreground hover:bg-muted hover:text-foreground">
            停止
          </button>
        )}
      </div>
      <div className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-muted" role="progressbar" aria-valuemin={0} aria-valuemax={total} aria-valuenow={current}>
        <div className="h-full bg-primary transition-[width] duration-300" style={{ width: `${(current / Math.max(1, total)) * 100}%` }} />
      </div>
      <p className="mt-1 truncate text-xs text-muted-foreground">
        {current}/{total}{label && ` · ${label}`}
      </p>
    </div>
  );
}

/** 年度总结: Atlas's scenes, folded under the letter (until Atlas has its page). */
function AtlasNote(props: { note: Note }) {
  return (
    <details className="youzi-think group/atlas mt-2" data-find-skip>
      <summary className="inline-flex cursor-default list-none items-center gap-1 text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
        <ChevronRight size={12} className="transition-transform duration-150 group-open/atlas:rotate-90" />
        {props.note.label}
      </summary>
      <MarkdownView className="reasoning mt-1 border-l-2 pl-3" source={props.note.content} />
    </details>
  );
}

/** Notes from reading in segments, folded above the reply. */
function Notes(props: { notes: Note[] }) {
  return (
    <details className="youzi-think group/notes mb-2" data-find-skip>
      <summary className="inline-flex cursor-default list-none items-center gap-1 text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
        <ChevronRight size={12} className="transition-transform duration-150 group-open/notes:rotate-90" />
        {props.notes.every((n) => /^\d+ 月$/.test(n.label)) ? `每月小结 · ${props.notes.length} 个月` : `分段要点 · ${props.notes.length} 段`}
      </summary>
      <div className="mt-1 space-y-2 border-l-2 pl-3">
        {props.notes.map((n, i) => (
          <section key={`${n.label}-${i}`}>
            <p className="text-xs text-muted-foreground">{n.label}</p>
            <MarkdownView className="reasoning" source={n.content} />
          </section>
        ))}
      </div>
    </details>
  );
}

/** Above a reply: what it looked up (one line, cut short when long), unfolding to each and what came back. */
function Queries(props: { queries: Query[] }) {
  const onlyLoad = props.queries.every((q) => q.state === "loaded");
  const head = onlyLoad
    ? props.queries.map((q) => q.label).join("；")
    : `查了${props.queries.length > 1 ? ` ${props.queries.length} 处` : ""}：${props.queries.map((q) => q.label).join("；")}`;
  return (
    <details className="youzi-think group/query mb-2" data-find-skip>
      <summary className="flex max-w-full cursor-default list-none items-center gap-1 text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
        <ChevronRight size={12} className="shrink-0 transition-transform duration-150 group-open/query:rotate-90" />
        <span className="min-w-0 truncate">{head}</span>
      </summary>
      <div className="mt-1 space-y-2 border-l-2 pl-3">
        {props.queries.map((q, i) => (
          <section key={i}>
            <p className="text-xs text-muted-foreground">{q.label}</p>
            {q.result && <p className="selectable mt-0.5 font-reading text-[12.5px] leading-relaxed whitespace-pre-wrap text-muted-foreground">{q.result}</p>}
          </section>
        ))}
      </div>
    </details>
  );
}

/** Under a reply: what it did itself (own.rs 「做了」: a 定时任务 made, a page opened; memory.rs 「记下了」: a memo
 *  written, which opens its box to change or delete it), each opening its place; ⌘Z undoes. */
function DoneLines(props: { queries: Query[]; onOpen: (r: QueryRecord) => void }) {
  const memo = useMemoBox();
  const done = props.queries.filter((q) => q.state === "done");
  if (!done.length) return null;
  return (
    <div className="mt-2 flex max-w-full flex-col items-start gap-0.5 text-xs" data-find-skip>
      {memo.box}
      {done.map((q, i) => {
        const r = q.records[0];
        const Icon = r?.kind === "schedule" ? AlarmClock : r?.kind === "memo" ? NotebookPen : ExternalLink;
        return (
          <button
            key={i}
            type="button"
            disabled={!r}
            onClick={(e) => r && (r.kind === "memo" ? memo.open(r.id, e.currentTarget) : props.onOpen(r))}
            className="flex max-w-full items-center gap-1.5 rounded-control text-left text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          >
            <Icon size={13} className="shrink-0 text-primary" />
            <span className="min-w-0 truncate">{q.label}</span>
          </button>
        );
      })}
    </div>
  );
}

/** Above a question from the 小窗: the page it went with. */
function PageChip(props: { page: Query }) {
  return (
    <details className="youzi-think group/page mb-1 flex max-w-[85%] flex-col items-end" data-find-skip>
      <summary className="flex max-w-full cursor-default list-none items-center gap-1 text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
        <MapPin size={12} className="shrink-0" />
        <span className="min-w-0 truncate">带着：{props.page.label}</span>
      </summary>
      {props.page.result && <p className="selectable mt-1 border-r-2 pr-3 text-right font-reading text-[12.5px] leading-relaxed whitespace-pre-wrap text-muted-foreground">{props.page.result}</p>}
    </details>
  );
}

type ItemProps = {
  m: ChatMessage;
  divider: string | null;
  pinned: boolean;
  busy: boolean;
  last: boolean;
  /** The main conversation: only the last question changes (its reply regenerates); no versions. */
  editable: boolean;
  regenerable: boolean;
  /** A date line before it (a new day). */
  day: string | null;
  editing: boolean;
  onEdit: () => void;
  onCancelEdit: () => void;
  onSubmitEdit: (text: string) => void;
  onRegenerate: () => void;
  onSwitch: (delta: -1 | 1) => void;
  onOpenFile: (id: number) => void;
  onOpenSource: (s: Source) => void;
  onOpenRecord: (r: QueryRecord) => void;
  onAskFollowUp?: (text: string) => void;
  onStop?: () => void;
  /** More under a reply (DevJanitor's cards). */
  extra?: (m: ChatMessage, streaming: boolean) => ReactNode;
  /** The main conversation: jump to a recalled message. */
  onRecall?: (id: number) => void;
};

/** 「10/3」 (with the year when it isn't this one). */
const shortDay = (day: string) => {
  const [y, m, d] = day.split("-").map(Number);
  return `${y === new Date().getFullYear() ? "" : `${y}/`}${m}/${d}`;
};

/** 想起了: what the question recalled from long ago, a segment each (a click jumps there); or why nothing was. */
function RecallLine(props: { recalls: Recalled[]; note?: string | null; onOpen?: (id: number) => void }) {
  const seen = new Set<number | null>();
  const list = props.recalls.filter((r) => !seen.has(r.segmentId) && !!seen.add(r.segmentId));
  if (!list.length && !props.note) return null;
  if (!list.length)
    return (
      <p data-find-skip className="yz-recall">
        <History size={13} />
        <span>没回想 · {props.note}</span>
      </p>
    );
  return (
    <div data-find-skip className="yz-recall">
      <History size={13} />
      <span>想起了</span>
      {list.slice(0, 3).map((r, i) => (
        <Fragment key={`${r.segmentId}-${i}`}>
          {i > 0 && <span className="yz-sep">、</span>}
          <button type="button" className="pm-tip-host" disabled={r.messageId == null || !props.onOpen} onClick={() => r.messageId != null && props.onOpen?.(r.messageId)}>
            {shortDay(r.day)} 聊的{r.topic}
            <Tip>{r.text.length > 80 ? `${r.text.slice(0, 80)}…` : r.text}</Tip>
          </button>
        </Fragment>
      ))}
      {list.length > 3 && <span>等 {list.length} 段</span>}
    </div>
  );
}

export function Item(p: ItemProps) {
  const { m } = p;
  const qc = useQueryClient();
  const [word, setWord] = useState(false);
  const [ctx, setCtx] = useState<MenuAt | null>(null);
  /** Right-click a message: what its buttons do (and 复制 LaTeX on a formula). Picked words keep the system's menu
   *  (copy, look up), as everywhere. */
  const onMenu = (e: React.MouseEvent) => {
    const sel = window.getSelection();
    if (p.editing || (sel && !sel.isCollapsed && sel.toString().trim())) return;
    e.preventDefault();
    const tex = (e.target as HTMLElement).closest?.(".math, .math-display")?.getAttribute("data-tex");
    const copy = (text: string) => () => void youziApi.copy(text);
    const rows: MenuRow[] = [
      ...(tex ? [{ label: "复制 LaTeX", icon: <Copy size={14} />, onSelect: copy(tex) }, "-" as const] : []),
      { label: "复制", icon: <Copy size={14} />, onSelect: copy(m.content) },
      ...(m.role === "user"
        ? p.busy || !p.editable ? [] : [{ label: "修改问题", icon: <Pencil size={14} />, onSelect: p.onEdit }]
        : [
            ...(m.content.trim() && m.state === "complete" ? [{ label: "保存为 Word", icon: <FileDown size={14} />, onSelect: () => setWord(true) }] : []),
            ...(p.busy || !p.regenerable ? [] : [{ label: "重新生成", icon: <RotateCcw size={14} />, onSelect: p.onRegenerate }]),
          ]),
    ];
    setCtx({ x: e.clientX, y: e.clientY, rows });
  };
  const menu = ctx && <Menu {...ctx} onClose={() => setCtx(null)} />;
  const links = useMemo(() => (m.queries ?? []).flatMap((q) => q.records), [m.queries]);
  const streaming = m.state === "streaming";
  const divider = (
    <>
      {p.day && (
        <div data-find-skip className="yz-day">
          <span>{p.day}</span>
        </div>
      )}
      {p.divider && (
        <div data-find-skip className="flex items-center gap-3 text-xs text-muted-foreground">
          <span className="h-px flex-1 bg-border" />
          {p.divider}
          <span className="h-px flex-1 bg-border" />
        </div>
      )}
    </>
  );
  // a 委派's conclusion, back: not a question of mine
  if (m.role === "user" && m.tag)
    return (
      <>
        {divider}
        <div className="group" data-msg={m.id} onContextMenu={onMenu}>
          <div data-find-skip className="yz-tag">
            <Send size={13} />
            <span>{m.tag}</span>
            {m.unseen && <i className="yz-dot" />}
          </div>
          <details className="yz-back group/back">
            <summary className="flex cursor-default list-none items-center gap-1 text-sm text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
              <ChevronRight size={12} className="shrink-0 transition-transform duration-150 group-open/back:rotate-90" />
              <span className="min-w-0 truncate">{m.content.split("\n")[0]}</span>
            </summary>
            <MarkdownView className="mt-1 border-l-2 pl-3" body source={m.content.split("\n").slice(1).join("\n").trim()} />
          </details>
        </div>
        {menu}
      </>
    );
  if (m.role === "user")
    return (
      <>
        {divider}
        <div className="group flex flex-col items-end" data-msg={m.id} onContextMenu={onMenu}>
          {m.page && <PageChip page={m.page} />}
          {(m.skills?.length ?? 0) > 0 && (
            <p data-find-skip className="mb-1 text-xs text-muted-foreground">
              {m.skills!.map((s) => `/${s}`).join(" ")}
            </p>
          )}
          {m.editFile && <EditFileTag target={m.editFile} />}
          <MessageFiles files={m.files ?? []} onOpen={p.onOpenFile} />
          {p.editing ? (
            <EditBox initial={m.content} onCancel={p.onCancelEdit} onSubmit={p.onSubmitEdit} />
          ) : (
            <div className="max-w-[85%] rounded-card bg-accent px-4 py-2.5">
              <MarkdownView body source={m.content} />
            </div>
          )}
          {!p.editing && (
            <div className="msg-actions mt-1 flex items-center opacity-0 transition-opacity duration-150 group-focus-within:opacity-100 group-hover:opacity-100">
              <Versions m={m} disabled={p.busy} onSwitch={p.onSwitch} />
              {p.editable && (
                <ActionButton label="修改问题" disabled={p.busy} onClick={p.onEdit}>
                  <Pencil size={14} />
                </ActionButton>
              )}
              <CopyButton text={m.content} />
            </div>
          )}
          {menu}
        </div>
      </>
    );
  const asks = m.asks ?? [];
  const waiting = asks.filter((a) => a.state === "waiting");
  const writingNow = streaming && !waiting.length;
  const thinkingLive = writingNow && !m.content;
  return (
    <>
    {divider}
    <div className="group" data-msg={m.id} onContextMenu={onMenu}>
      {m.tag && (
        <div data-find-skip className="yz-tag">
          <AlarmClock size={13} />
          <span>{m.tag}</span>
          {m.unseen && <i className="yz-dot" />}
        </div>
      )}
      <RecallLine recalls={m.recalls ?? []} note={m.recallNote} onOpen={p.onRecall} />
      {m.queries?.some((q) => q.state !== "done") && <Queries queries={m.queries.filter((q) => q.state !== "done")} />}
      <AskedLines asks={asks} />
      {(m.notes?.length ?? 0) > 0 && <Notes notes={m.notes} />}
      {m.reading && <Reading r={m.reading} onStop={p.onStop} />}
      {m.reasoning && (
        <details className="youzi-think group/think mb-2" data-find-skip>
          <summary className="inline-flex cursor-default list-none items-center gap-1 text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
            <ChevronRight size={12} className="transition-transform duration-150 group-open/think:rotate-90" />
            {thinkingLabel(m.reasoningMs, thinkingLive)}
          </summary>
          <MarkdownView className="reasoning mt-1 border-l-2 pl-3" source={m.reasoning} streaming={thinkingLive} />
        </details>
      )}
      {(m.content || !streaming) && <MarkdownView body source={m.content} streaming={writingNow} links={streaming ? undefined : links} cites={streaming ? undefined : m.sources} />}
      {waiting.map((a) => <AskCard key={a.id} ask={a} onFollowUp={p.onAskFollowUp} />)}
      {!streaming && m.atlas && <AtlasNote note={m.atlas} />}
      {m.card && <ProposalCard card={m.card} streaming={streaming} onOpen={p.onOpenRecord} />}
      {m.edit && <EditCard edit={m.edit} streaming={streaming} onChanged={() => void qc.invalidateQueries({ queryKey: ["youzi", "messages"] })} />}
      {(m.delegations?.length ?? 0) > 0 && <DelegationCards list={m.delegations!} />}
      {p.extra?.(m, streaming)}
      <DoneLines queries={m.queries ?? []} onOpen={p.onOpenRecord} />
      {!streaming && <SourceList sources={citedIn(m.content, m.sources ?? [])} onOpen={p.onOpenSource} />}
      {writingNow && !m.content && !m.reasoning && !m.reading && (m.queued ? <p className="animate-pulse font-reading text-sm text-muted-foreground">云端忙，稍等…</p> : <ThinkLine>柚子在想…</ThinkLine>)}
      {!streaming && <UsedMemories memories={m.memories ?? []} />}
      <Notice m={m} retry={p.last && p.regenerable && !p.busy && RETRYABLE.has(m.state) && m.state !== "interrupted" ? p.onRegenerate : undefined} />
      {!streaming && (
        <div
          className={`msg-actions mt-1 -ml-1.5 flex items-center transition-opacity duration-150 ${p.pinned ? "" : "opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"}`}
        >
          <CopyButton text={m.content} />
          <ActionButton label="保存为 Word" disabled={!m.content.trim() || m.state !== "complete"} onClick={() => setWord(true)}>
            <FileDown size={14} />
          </ActionButton>
          {p.regenerable && (
            <ActionButton label="重新生成" disabled={p.busy} onClick={p.onRegenerate}>
              <RotateCcw size={14} />
            </ActionButton>
          )}
          <Versions m={m} disabled={p.busy} onSwitch={p.onSwitch} />
        </div>
      )}
      {word && <WordDialog messageId={m.id} onClose={() => setWord(false)} />}
      {menu}
    </div>
    </>
  );
}
