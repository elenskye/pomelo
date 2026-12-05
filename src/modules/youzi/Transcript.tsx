// 柚子's message area:
// - Both sides render Markdown; the reply being written shows a caret; reasoning folds above a reply.
// - Actions under a message: copy (Markdown source), edit (questions) / regenerate (replies), version
//   switch "‹ 2/3 ›". The newest reply keeps its actions visible; others show them on hover. No branch
//   changes while a reply is being written. A failed / stopped / interrupted last reply offers 重试.
// - "已切换到 X" above a question answered by another model than the one before.
// - 「查了：…」 above a reply that looked things up in Pomelo; unfolds to what each lookup returned. Records
//   the lookups returned are linked where the finished reply names them; a click opens them like 全局搜索.
// - A question asked in the 小窗 shows 「带着：…」 (the page it went with), unfolding to what was sent.
// - Citations (v0.4): a finished reply's [n] become chips and the sources it cites are listed under it
//   (来源); a record opens like 全局搜索 (a past conversation opens in 柚子), a file or 知识库 passage
//   shows its text with 打开文件.
// - Cards (v0.4): a reply that proposed writes shows its card under the text: one tick per item (all on);
//   an edit the words fit several records lists them to pick one; long text shows its changes marked.
//   取消 / 确认 once the reply is finished; confirming writes the ticked ones in one ⌘Z step. Afterwards
//   each written item opens its record (已撤销 when it is gone or back to how it was), unticked ones are muted.
// - Skills (v0.4 phase 6): a question that asked for some shows them (「/联网搜索」) above it; web
//   sources (联网搜索, 书单 / 影单检索) open in the browser.
// - `compact`: the 小窗's narrow column.
// - Follows new text only while the reader is at the bottom (scrolling up stops it; ↓ comes back).
// - Links open in the browser (Rust); code blocks copy; right-click a formula → 复制 LaTeX; a selection
//   spanning messages or formulas copies as plain text with formulas as written.
// - ⌘F finds in the page with the CSS Custom Highlight API (no DOM changes).
// - 2.0 P3, the main conversation (`main`): a date line opens each day; only the last question can be edited and only
//   its reply regenerated (no versions kept); a reply joined from elsewhere carries its tag (「定时 · 名称」, a dot until
//   seen); lines queued while it writes show dashed after it (× takes one back); a cut reply (插话, 停下) shows 中断.
//   Earlier pages load when scrolled near the top (the reader stays where they were).
// - 2.0 P4, the main conversation: 「想起了 10/3 聊的…」 above a reply whose question recalled something from long ago
//   (a click jumps there, loading earlier pages); ⌘F finds in the whole conversation (`findAll`), newest first, each
//   step jumping to its message (`onJump`).
import { Fragment, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState, type ReactNode, type Ref } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { AlarmClock, ArrowDown, Send, History, ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Copy, ExternalLink, FileDown, Hourglass, MapPin, NotebookPen, Pencil, RotateCcw, Square, X } from "@/shared/icons";
import { errorText, useToast } from "@/shared/feedback";
import { ThinkLine, Tip } from "@/shared/handParts";
import { api } from "@/shared/ipc";
import { Button } from "@/shared/ui";
import { Menu, type MenuAt, type MenuRow } from "@/app/Menu";
import { youziApi, type Card, type CardField, type ChatMessage, type Queued, type Note, type Query, type QueryRecord, type ReadingProgress, type Recalled, type Source } from "./api";
import { asMessageFile } from "./conversation";
import { MessageFiles, openFile } from "./Files";
import { openKnowledge } from "./Knowledge";
import { AskCard, AskedLines } from "./AskCard";
import { EditCard, EditFileTag, WordDialog } from "./Work";
import { UsedMemories, useMemoBox } from "./Memo";
import { DiffView } from "./Assist";
import { SideItemDialog } from "./SideSetup";
import { DelegationCards } from "./Delegations";
import { MarkdownView, citedIn } from "./MarkdownView";
import { showDialog } from "@/shared/dialog";

export type TranscriptHandle = { openFind: () => void; closeFind: () => boolean; toBottom: () => void };

const RETRYABLE = new Set(["failed", "cancelled", "interrupted"]);
const COPY_SKIP = ".code-head, .caret, .katex-mathml";
const FIND_SKIP = ".code-head, .caret, .katex, button, [data-find-skip]";

function thinkingLabel(ms: number | null, live: boolean) {
  if (live) return "正在思考…";
  if (ms == null) return "思考过程";
  const s = Math.max(1, Math.round(ms / 1000));
  return s < 60 ? `已思考 ${s} 秒` : `已思考 ${Math.floor(s / 60)} 分 ${s % 60} 秒`;
}

function ActionButton(props: { label: string; onClick: () => void; disabled?: boolean; children: ReactNode }) {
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
  return (
    <details className="youzi-think group/query mb-2" data-find-skip>
      <summary className="flex max-w-full cursor-default list-none items-center gap-1 text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
        <ChevronRight size={12} className="shrink-0 transition-transform duration-150 group-open/query:rotate-90" />
        <span className="min-w-0 truncate">查了{props.queries.length > 1 ? ` ${props.queries.length} 处` : ""}：{props.queries.map((q) => q.label).join("；")}</span>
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

/** Under a reply: the sources its text cites, by number (folded until opened). */
function SourceList(props: { sources: Source[]; onOpen: (s: Source) => void }) {
  if (!props.sources.length) return null;
  return (
    <details className="group/sources mt-2 max-w-full text-xs" data-find-skip>
      <summary className="inline-flex cursor-default list-none items-center gap-1 text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
        <ChevronRight size={12} className="transition-transform duration-150 group-open/sources:rotate-90" />
        来源 · {props.sources.length}
      </summary>
      <div className="mt-1 flex max-w-full flex-col items-start gap-0.5">
        {props.sources.map((s) => (
          <button
            key={s.n}
            type="button"
            onClick={() => props.onOpen(s)}
            className="flex max-w-full items-baseline gap-1.5 rounded-control text-left text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          >
            <span className="shrink-0 rounded-full bg-muted px-1.5 tabular-nums">{s.n}</span>
            <span className="min-w-0 truncate">
              {s.detail && <span>{s.detail}：</span>}
              {s.title}
            </span>
          </button>
        ))}
      </div>
    </details>
  );
}

/** One item's lines: a value, 改前 → 改后, or (long text) the new text with the changes marked. */
function CardFields(props: { fields: CardField[] }) {
  return (
    <dl className="mt-0.5 grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5 text-xs">
      {props.fields.map((f) =>
        f.long ? (
          <Fragment key={f.label}>
            <dt className="col-span-2 text-muted-foreground">{f.label}</dt>
            <dd className="col-span-2 min-w-0 text-[13px]">{f.before != null ? <DiffView from={f.before} to={f.after} /> : <p className="max-h-60 overflow-y-auto pr-3 break-words whitespace-pre-wrap">{f.after}</p>}</dd>
          </Fragment>
        ) : (
          <Fragment key={f.label}>
            <dt className="text-muted-foreground">{f.label}</dt>
            <dd className="min-w-0 break-words">
              {f.before != null && <s className="text-muted-foreground">{f.before}</s>}
              {f.before != null && " → "}
              {f.after}
            </dd>
          </Fragment>
        ),
      )}
    </dl>
  );
}

/** Under a reply that proposed writes: one tick per item (several records fit: pick one), then 取消 / 确认. */
function ProposalCard(props: { card: Card; streaming: boolean; onOpen: (r: QueryRecord) => void }) {
  // 开子对话: changed on the card (Rust answers with the card as it is now)
  const [edited, setEdited] = useState<Card | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  useEffect(() => setEdited(null), [props.card]);
  const card = edited ?? props.card;
  const qc = useQueryClient();
  const toast = useToast();
  const [off, setOff] = useState<Set<number>>(() => new Set());
  const [chosen, setChosen] = useState<Map<number, number>>(() => new Map());
  const [busy, setBusy] = useState(false);
  const pending = card.state === "pending";
  const ticked = card.items.filter((i) => !off.has(i.position));
  const unpicked = ticked.some((i) => i.options && !chosen.has(i.position));
  const decide = async (confirm: boolean) => {
    setBusy(true);
    try {
      setEdited(await (confirm ? youziApi.confirmCard(card.runId, ticked.map((i) => ({ position: i.position, option: chosen.get(i.position) ?? null }))) : youziApi.cancelCard(card.runId)));
      await qc.invalidateQueries(); // the records show in their modules too
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      setBusy(false);
    }
  };
  const toggle = (p: number) => setOff((s) => (s.has(p) ? new Set([...s].filter((x) => x !== p)) : new Set(s).add(p)));
  return (
    <div data-find-skip className="mt-2 max-w-md rounded-card border bg-card text-sm">
      <ul className="divide-y">
        {card.items.map((it) => {
          const w = it.written;
          const choosing = pending && it.options;
          const pick = chosen.get(it.position);
          const fields = choosing ? (pick != null ? it.options![pick].fields : []) : it.fields;
          return (
            <li key={it.position} className={`flex items-start gap-2 px-3 py-2 ${!pending && !w ? "text-muted-foreground" : ""}`}>
              <input
                type="checkbox"
                checked={pending ? !off.has(it.position) : it.checked}
                disabled={!pending || busy}
                onChange={() => toggle(it.position)}
                aria-label={`${it.label}：${it.title}`}
                className="mt-1 size-3.5 shrink-0 accent-[var(--primary)]"
              />
              <div className="min-w-0 flex-1">
                <p className="flex items-center gap-1 font-bold">
                  {it.label}
                  {pending && it.side && (
                    <button type="button" aria-label="改" disabled={busy || props.streaming} onClick={() => setEditing(it.position)} className="pm-tip-host rounded-control p-0.5 font-normal text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
                      <Pencil size={12} />
                      <Tip>改</Tip>
                    </button>
                  )}
                </p>
                {it.side && <p className="mt-0.5 text-xs">{it.title}</p>}
                {choosing && (
                  <div role="radiogroup" aria-label={`${it.label}：选是哪一条`} className="mt-1 flex flex-col gap-1 text-xs">
                    {it.options!.map((o, k) => (
                      <label key={k} className="flex items-start gap-1.5">
                        <input
                          type="radio"
                          name={`card-${card.runId}-${it.position}`}
                          checked={pick === k}
                          disabled={busy}
                          onChange={() => setChosen((m) => new Map(m).set(it.position, k))}
                          className="mt-0.5 size-3 shrink-0 accent-[var(--primary)]"
                        />
                        <span className="min-w-0 break-words">{o.title.split("：")[0]}</span>
                      </label>
                    ))}
                  </div>
                )}
                {!pending && it.options && !w && <p className="mt-0.5 text-xs">{it.title}</p>}
                {fields.length > 0 && <CardFields fields={fields} />}
              </div>
              {w &&
                (w.gone ? (
                  <span className="shrink-0 text-xs text-muted-foreground">已撤销</span>
                ) : (
                  <button
                    type="button"
                    onClick={() => props.onOpen(w.kind === "side" ? { module: "youzi", kind: "side", id: w.id, title: it.title, parent: null, day: null } : { module: w.module, kind: w.kind, id: w.id, title: it.title, parent: w.parent, day: w.day })}
                    className="shrink-0 rounded-control text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
                  >
                    {w.kind === "side" ? "打开" : it.fields.some((f) => f.before != null) ? "已改好" : "已记下"}
                  </button>
                ))}
            </li>
          );
        })}
      </ul>
      <div className="flex items-center justify-end gap-2 border-t px-3 py-2">
        {pending ? (
          <>
            <Button disabled={busy || props.streaming} onClick={() => void decide(false)}>
              取消
            </Button>
            <Button variant="primary" disabled={busy || props.streaming || !ticked.length || unpicked} onClick={() => void decide(true)}>
              确认
            </Button>
          </>
        ) : (
          <span className="text-xs text-muted-foreground">{card.state === "confirmed" ? "已确认" : "已取消"}</span>
        )}
      </div>
      {editing != null && card.items.find((i) => i.position === editing)?.side && (
        <SideItemDialog item={card.items.find((i) => i.position === editing)!.side!} onClose={() => setEditing(null)} onSave={(item) => youziApi.cardSideEdit(card.runId, editing, item).then(setEdited)} />
      )}
    </div>
  );
}

/** A cited file or 知识库 passage: its text, and the whole file (a 知识库 one opens where it lives). */
function PassageDialog(props: { source: Source; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const toast = useToast();
  useEffect(() => {
    showDialog(ref.current);
  }, []);
  const s = props.source;
  return (
    <dialog
      ref={ref}
      aria-label={s.title}
      onCancel={(e) => {
        e.preventDefault();
        props.onClose();
      }}
      onClick={(e) => e.target === ref.current && props.onClose()}
      className="m-auto h-fit max-h-[80vh] w-[560px] max-w-[calc(100vw-32px)] rounded-card border bg-popover p-5 text-foreground shadow-xl backdrop:bg-black/30"
    >
      <p className="text-base font-bold">{s.title}</p>
      {s.pdfPage != null ? (
        <PdfPageView source={s as Source & { pdfPage: number }} />
      ) : (
        <p className="selectable -m-1 mt-3 max-h-[56vh] overflow-y-auto p-1 font-reading text-sm leading-relaxed whitespace-pre-wrap">{s.content}</p>
      )}
      <div className="mt-4 flex justify-end gap-2">
        {s.kbSource != null ? (
          <Button onClick={() => openKnowledge(s.kbSource!, s.kbPath ?? "", toast)}>{s.kbPath ? "打开文件" : "打开网页"}</Button>
        ) : (
          s.artifactId != null && <Button onClick={() => openFile(s.artifactId!, toast)}>打开文件</Button>
        )}
        <Button variant="primary" onClick={props.onClose}>
          关闭
        </Button>
      </div>
    </dialog>
  );
}

/** A cited PDF page (pdf_* tools): the page itself, drawn now, with what pdf_find matched marked; the text given under it. */
function PdfPageView(props: { source: Source & { pdfPage: number } }) {
  const s = props.source;
  const page = useQuery({ queryKey: ["youzi", "pdfPage", s.artifactId, s.kbSource, s.kbPath, s.pdfPage, s.pdfRects], queryFn: () => youziApi.pdfPage(s), staleTime: Infinity, retry: false });
  const label = page.data?.label ?? s.pdfLabel;
  return (
    <div className="-m-1 mt-3 max-h-[64vh] overflow-y-auto p-1">
      <p className="text-xs text-muted-foreground">
        第 {s.pdfPage} 页{label && label !== String(s.pdfPage) ? ` · ${label}` : ""}
      </p>
      {page.data ? (
        <div className="relative mt-2 overflow-clip rounded-control border">
          <img src={page.data.image} alt={`第 ${s.pdfPage} 页`} className="block w-full" />
          {page.data.boxes.map(([x, y, w, h], i) => (
            <span key={i} className="pointer-events-none absolute bg-[var(--color-marker)] opacity-50 mix-blend-multiply" style={{ left: `${x * 100}%`, top: `${y * 100}%`, width: `${w * 100}%`, height: `${h * 100}%` }} />
          ))}
        </div>
      ) : (
        <p className="mt-2 text-sm text-muted-foreground">{page.isError ? `这一页画不出来：${errorText(page.error)}` : "正在画这一页…"}</p>
      )}
      {s.content && <p className="selectable mt-3 font-reading text-sm leading-relaxed whitespace-pre-wrap text-muted-foreground">{s.content}</p>}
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

function Item(p: ItemProps) {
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
  // a 委派's conclusion, back (2.0 P7): not a question of mine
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
      {writingNow && !m.content && !m.reasoning && !m.reading && (m.queued ? <p className="animate-pulse font-reading text-sm text-muted-foreground">{m.model?.startsWith("cloud:") ? "云端忙，稍等…" : "排队中…"}</p> : <ThinkLine>柚子在想…</ThinkLine>)}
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

// ---------- selection copy ----------

/** The selected part of one message body as plain text; a partly selected formula counts whole. */
function bodyText(range: Range, body: Element, holderParent: Element) {
  const part = document.createRange();
  part.selectNodeContents(body);
  if (range.compareBoundaryPoints(Range.START_TO_START, part) > 0) part.setStart(range.startContainer, range.startOffset);
  if (range.compareBoundaryPoints(Range.END_TO_END, part) < 0) part.setEnd(range.endContainer, range.endOffset);
  if (part.collapsed) return "";
  const fragment = part.cloneContents();
  fragment.querySelectorAll("[data-source]").forEach((n) => n.replaceWith(document.createTextNode(n.getAttribute("data-source") ?? "")));
  fragment.querySelectorAll(COPY_SKIP).forEach((n) => n.remove());
  const holder = document.createElement("div");
  holder.className = "md";
  holder.style.cssText = "position:absolute;left:-99999px;top:0;width:600px";
  holder.appendChild(fragment);
  holderParent.appendChild(holder);
  const text = holder.innerText;
  holder.remove();
  return text.replace(/\n{3,}/g, "\n\n").trim();
}

// ---------- find ----------

function findRanges(root: HTMLElement, query: string) {
  const out: Range[] = [];
  if (!query) return out;
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode: (n) => (!n.nodeValue || !n.parentElement || n.parentElement.closest(FIND_SKIP) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT),
  });
  const folded = query.toLowerCase();
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const value = n.nodeValue!;
    let hay = value.toLowerCase();
    let needle = folded;
    if (hay.length !== value.length || needle.length !== query.length) [hay, needle] = [value, query];
    for (let at = hay.indexOf(needle); at !== -1; at = hay.indexOf(needle, at + needle.length)) {
      const r = document.createRange();
      r.setStart(n, at);
      r.setEnd(n, at + needle.length);
      out.push(r);
    }
  }
  return out;
}

const highlights = () => ("highlights" in CSS ? CSS.highlights : null);
function paintFind(ranges: Range[], index: number) {
  const h = highlights();
  if (!h) return;
  h.set("youzi-find", new Highlight(...ranges));
  if (ranges[index]) h.set("youzi-find-current", new Highlight(ranges[index]));
  else h.delete("youzi-find-current");
}
function clearFind() {
  highlights()?.delete("youzi-find");
  highlights()?.delete("youzi-find-current");
}

function FindBar(props: { query: string; count: number; index: number; onQuery: (q: string) => void; onStep: (d: 1 | -1) => void; onClose: () => void }) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    ref.current?.focus();
    ref.current?.select();
  }, []);
  return (
    <div className="absolute top-1 right-3 z-20 flex items-center gap-1 rounded-control border bg-popover py-1 pr-1 pl-2.5 shadow-lg">
      <input
        ref={ref}
        value={props.query}
        spellCheck={false}
        aria-label="在对话里查找"
        onChange={(e) => props.onQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            props.onStep(e.shiftKey ? -1 : 1);
          } else if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            props.onClose();
          }
        }}
        className="w-44 bg-transparent text-sm outline-none"
      />
      <span className="min-w-10 text-right text-xs text-muted-foreground tabular-nums">{props.query ? (props.count ? `${props.index + 1}/${props.count}` : "0/0") : ""}</span>
      <ActionButton label="上一个" disabled={!props.count} onClick={() => props.onStep(-1)}>
        <ChevronUp size={14} />
      </ActionButton>
      <ActionButton label="下一个" disabled={!props.count} onClick={() => props.onStep(1)}>
        <ChevronDown size={14} />
      </ActionButton>
      <ActionButton label="关闭查找" onClick={props.onClose}>
        <X size={14} />
      </ActionButton>
    </div>
  );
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
  /** The main conversation (2.0 P3): date lines, only the last question changes. */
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
                <MessageFiles files={q.files.map(asMessageFile)} onOpen={props.onOpenFile} />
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
