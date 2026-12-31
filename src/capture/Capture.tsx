// 速记小窗 (requirements「界面外框」): 笔记 · 待办 · 问柚子 in a small window of its own (⌥Space). The draft
// is written as you type (a moment later) and before the window hides: Esc, ⌘W and the close button give the
// focus back to the app that was in front; a click elsewhere hides it too unless the pin is on.
// The note's text scrolls inside its box, its attachments stay in a row along the box's bottom edge.
// 存为 .md writes the note (and copies of its attachments) to a file of my choosing: not a 念念不忘 note, the draft stays.
// 问柚子 chats right here, 翻译 is 柚子's Translator, 提示词 copies 柚子's 提示词模板 (CaptureChat, CaptureTranslate,
// CapturePrompts; loaded when first opened).
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { save } from "@tauri-apps/plugin-dialog";
import { FileDown, Paperclip, Pin, Send, X } from "@/shared/icons";
import { LiteEditor, type LiveTextHandle } from "@/shared/editor/LiteEditor";
import { liteFileName, liteMarkdown } from "@/shared/editor/lite";
import { AttachmentStrip, pickAttachments, withFiles } from "@/shared/attachments/Attachments";
import { useAttachTarget } from "@/shared/attachments/target";
import type { FileInfo } from "@/shared/attachments/api";
import { DateInput } from "@/shared/DateInput";
import { Dropdown } from "@/shared/Dropdown";
import { errorText } from "@/shared/feedback";
import { Button, IconButton, Segmented, TextInput } from "@/shared/ui";
import { EMPTY, captureApi, type CaptureTab, type Draft, type Snapshot } from "./api";
import { TagIcons } from "@/modules/notes/tagIcons";
import "./capture.css";

const CaptureChat = lazy(() => import("./CaptureChat"));
const CaptureTranslate = lazy(() => import("./CaptureTranslate"));
const CapturePrompts = lazy(() => import("./CapturePrompts"));

/** `modules`: hiding any of them takes the tab away (助手 go with 柚子). */
const TABS: { value: CaptureTab; label: string; modules: string[] }[] = [
  { value: "note", label: "笔记", modules: ["notes"] },
  { value: "todo", label: "待办", modules: ["todo"] },
  { value: "ask", label: "问柚子", modules: ["youzi"] },
  { value: "translate", label: "翻译", modules: ["youzi", "translate"] },
  { value: "prompts", label: "提示词", modules: ["youzi"] },
];
const offered = (hidden: string[] | undefined) => TABS.filter((t) => !t.modules.some((m) => hidden?.includes(m)));
/** Typing settles this long before the draft is written. */
/** 柚子链接 in the note being jotted: nothing to leave out. */
const NO_EXCEPT = { except: null };
const WRITE_MS = 400;
/** 「已记下 · 撤销」 stays this long. */
const SAVED_MS = 5000;

export function Capture() {
  const qc = useQueryClient();
  const [meta, setMeta] = useState<Omit<Snapshot, "draft" | "files" | "pinned"> | null>(null);
  const [d, setD] = useState<Draft>(EMPTY);
  const [files, setFiles] = useState<FileInfo[]>([]);
  // the files as Rust last confirmed them: a drop / pick / × works on this when it is its turn, not on the list it started from
  const filesRef = useRef<FileInfo[]>([]);
  const filesQueue = useRef<Promise<unknown>>(Promise.resolve());
  const putFiles = (v: FileInfo[]) => {
    filesRef.current = v;
    setFiles(v);
  };
  const [pinned, setPinned] = useState(false);
  const [busy, setBusy] = useState(false);
  const statusScope = useRef(0);
  const [status, setStatus] = useState<{ text: string; undo?: boolean; error?: boolean; source?: "draft" | "files" | "pin" } | null>(null);
  const latest = useRef(d);
  const pinnedRef = useRef(pinned);
  pinnedRef.current = pinned;
  const writes = useRef<Promise<void>>(Promise.resolve());
  const timer = useRef<number | undefined>(undefined);
  const statusTimer = useRef<number | undefined>(undefined);
  /** The file picker is open: losing the focus to it doesn't hide the window. */
  const picking = useRef(false);
  const hiding = useRef(false);
  const editor = useRef<LiveTextHandle>(null);
  /** Where the note's caret was when another tab took its place. */
  const left = useRef<[number, number] | null>(null);
  const title = useRef<HTMLInputElement>(null);
  const question = useRef<HTMLTextAreaElement>(null);
  const find = useRef<HTMLInputElement>(null);
  const box = useRef<HTMLDivElement>(null);
  /** The header's place for the chat's model menu. */
  const [slot, setSlot] = useState<HTMLDivElement | null>(null);

  const tabs = offered(meta?.hidden);
  const tab: CaptureTab | null = tabs.find((t) => t.value === d.tab)?.value ?? tabs[0]?.value ?? null;

  const say = (text: string, more: { undo?: boolean; error?: boolean; source?: "draft" | "files" | "pin" } = {}) => {
    window.clearTimeout(statusTimer.current);
    setStatus({ text, ...more });
    if (!more.error) statusTimer.current = window.setTimeout(() => setStatus(null), SAVED_MS);
  };
  const fail = (e: unknown, source?: "draft" | "files" | "pin") => say(errorText(e), { error: true, source });

  /** Writes the draft now (after any write already on its way). */
  const flush = useCallback(() => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
    const next = latest.current;
    const scope = statusScope.current;
    writes.current = writes.current.catch(() => {}).then(() => captureApi.draft(next)).then(() => {
      setStatus((s) => s?.source === "draft" ? null : s);
    }, (e) => {
      if (scope === statusScope.current) fail(e, "draft");
      throw e;
    });
    return writes.current;
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const change = (p: Partial<Draft>) => {
    const next = { ...latest.current, ...p };
    latest.current = next;
    setD(next);
    if (status && !status.error) setStatus(null);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => void flush().catch(() => {}), WRITE_MS);
  };

  const focus = useCallback((t: CaptureTab | null) => {
    requestAnimationFrame(() => {
      if (t === "note") {
        const at = left.current;
        left.current = null;
        if (at) editor.current?.select(...at);
        else editor.current?.focus();
      }
      else if (t === "todo") title.current?.focus();
      else if (t === "ask") question.current?.focus();
      else if (t === "translate") {
        question.current?.focus();
        question.current?.select(); // the next paste replaces the last text
      } else if (t === "prompts") find.current?.focus();
    });
  }, []);

  /** Draft first, then away; `refocus`: back to the app that was in front. */
  const hide = useCallback(
    async (refocus: boolean) => {
      if (hiding.current) return;
      hiding.current = true;
      try {
        if (!await flush().then(() => true, () => false)) return;
        await captureApi.hide(refocus);
      } catch (e) {
        fail(e);
      } finally {
        hiding.current = false;
      }
    },
    [flush], // eslint-disable-line react-hooks/exhaustive-deps
  );

  // the first look brings the draft; each time the window shows again, the groups, tags and today
  const load = useCallback(async (first: boolean) => {
    try {
      const s = await captureApi.load();
      const { draft, files: fs, pinned: pin, ...rest } = s;
      setMeta(rest);
      setPinned(pin);
      if (first) {
        captureApi.restore(draft);
        latest.current = draft;
        setD(draft);
        putFiles(fs);
      }
      const shown = offered(rest.hidden);
      focus(shown.find((t) => t.value === (first ? draft.tab : latest.current.tab))?.value ?? shown[0]?.value ?? null);
    } catch (e) {
      fail(e);
    }
  }, [focus]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    void load(true);
    const off = [
      listen("capture-shown", () => {
        statusScope.current++;
        setStatus((s) => s?.error ? null : s);
        for (const queryKey of [["notes", "overview"], ["links"], ["setting", "ui.module_hidden"], ["youzi", "templates"]]) void qc.invalidateQueries({ queryKey });
        void load(false);
      }),
      listen("capture-close", () => void hide(true)),
      listen("capture-blur", () => {
        if (!pinnedRef.current && !picking.current) void hide(false);
      }),
    ];
    return () => off.forEach((p) => void p.then((f) => f()));
  }, [load, hide, qc]);

  /** One change after another, each from the list the one before left. */
  const editFiles = (change: (have: FileInfo[]) => FileInfo[]) => {
    filesQueue.current = filesQueue.current.catch(() => {}).then(() => captureApi.files(change(filesRef.current).map((f) => f.id))).then((fs) => {
      putFiles(fs);
      setStatus((s) => s?.source === "files" ? null : s);
    }).catch((e) => fail(e, "files"));
    return filesQueue.current;
  };
  const dropping = useAttachTarget(box, (fs) => void editFiles((have) => withFiles(have, fs)), fail, tab === "note" && !busy);
  const pick = async () => {
    picking.current = true;
    try {
      const fs = await pickAttachments();
      if (fs.length) await editFiles((have) => withFiles(have, fs));
    } catch (e) {
      fail(e);
    } finally {
      picking.current = false;
      focus("note");
    }
  };

  const groups = meta?.groups ?? [];
  const group = groups.find((g) => g.id === d.group)?.id ?? groups[0]?.id ?? null;
  const ready = !!meta && !busy;
  const can = ready && (tab === "note" ? !!d.note.trim() : tab === "todo" ? !!d.todo.trim() && group !== null : false);

  const submit = async () => {
    if (!can || (tab !== "note" && tab !== "todo")) return;
    setBusy(true);
    try {
      if (!await flush().then(() => true, () => false)) return;
      if (tab === "note") {
        const sent = latest.current.note;
        // in the files queue: an attach / × started during the save works on the emptied list, never re-adds the saved files
        const run = filesQueue.current.then(async () => {
          await captureApi.note(sent);
          putFiles([]);
        });
        filesQueue.current = run.catch(() => {});
        await run;
        // clear only what was sent: text typed during the round trip stays
        const now = latest.current.note;
        latest.current = { ...latest.current, note: now === sent ? "" : now.startsWith(sent) ? now.slice(sent.length) : now };
        if (now !== sent) void flush().catch(() => {}); // Rust emptied the stored draft
        say("已记下", { undo: true });
      } else {
        const sent = latest.current.todo;
        const sentDue = latest.current.due;
        await captureApi.todo(sent, sentDue, group!);
        // as the note: what was typed (or a date picked) during the round trip stays
        const now = latest.current;
        const todo = now.todo === sent ? "" : now.todo.startsWith(sent) ? now.todo.slice(sent.length).trimStart() : now.todo;
        const due = now.due === sentDue ? null : now.due;
        latest.current = { ...now, todo, due, group };
        if (todo || due) void flush().catch(() => {}); // Rust emptied the stored draft
        say("已记下", { undo: true });
      }
      setD(latest.current);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
      focus(tab);
    }
  };

  /** 存为 .md: the save panel (named from the first line), then the file; the draft stays. */
  const saveMarkdown = async () => {
    if (!ready || !d.note.trim()) return;
    picking.current = true;
    try {
      const path = await save({ defaultPath: `${liteFileName(d.note, `笔记 ${meta?.today ?? ""}`.trim())}.md`, filters: [{ name: "Markdown", extensions: ["md"] }] });
      if (path) say(`已存为「${await captureApi.saveMarkdown(path, liteMarkdown(latest.current.note))}」`);
    } catch (e) {
      fail(e);
    } finally {
      picking.current = false;
      focus("note");
    }
  };

  const undo = async () => {
    try {
      const r = await captureApi.undo();
      say(r.label ? `已撤销：${r.label}` : "没有可撤销的");
    } catch (e) {
      fail(e);
    }
  };

  const togglePin = () => {
    const on = !pinned;
    setPinned(on);
    captureApi.pin(on).then(() => setStatus((s) => s?.source === "pin" ? null : s), (e) => fail(e, "pin"));
  };

  const statusLine = <><span role="status" className={`min-w-0 truncate text-xs ${status?.error ? "text-destructive" : "text-muted-foreground"}`}>{status?.text}</span>{status?.error && <IconButton label="关闭" onClick={() => setStatus(null)}><X size={14} /></IconButton>}</>;

  return (
    <main
      className="cap flex h-screen flex-col gap-3 px-4 pt-3 pb-3 font-sans"
      onKeyDown={(e) => {
        if (e.key !== "Escape" || e.defaultPrevented || e.nativeEvent.isComposing || e.keyCode === 229) return;
        e.preventDefault();
        void hide(true);
      }}
    >
      <TagIcons articles={false} />
      <header className="flex shrink-0 items-center gap-2">
        {tab && tabs.length > 1 && (
          <Segmented
            value={tab}
            options={tabs.map((t) => ({ value: t.value, label: t.label }))}
            onChange={(v) => {
              statusScope.current++;
              setStatus(null);
              if (tab === "note" && v !== "note") left.current = editor.current?.selection() ?? null;
              change({ tab: v });
              focus(v);
            }}
            ariaLabel="记什么"
          />
        )}
        <span className="flex-1" />
        <div ref={setSlot} className="flex min-w-0 items-center" />
        <button
          type="button"
          aria-label="固定"
          title="固定"
          aria-pressed={pinned}
          onClick={togglePin}
          className={`inline-flex shrink-0 items-center justify-center rounded-control p-1.5 outline-none transition-colors duration-150 hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring ${
            pinned ? "text-primary" : "text-muted-foreground hover:text-foreground"
          }`}
        >
          <Pin size={15} className={pinned ? "fill-current" : ""} />
        </button>
      </header>

      {tab === "ask" && meta ? (
        <Suspense fallback={<div className="flex-1" />}>
          <CaptureChat text={d.ask} onText={(ask) => change({ ask })} inputRef={question} slot={slot} />
        </Suspense>
      ) : tab === "translate" && meta ? (
        <Suspense fallback={<div className="flex-1" />}>
          <CaptureTranslate inputRef={question} slot={slot} />
        </Suspense>
      ) : tab === "prompts" && meta ? (
        <Suspense fallback={<div className="flex-1" />}>
          <CapturePrompts
            inputRef={find}
            say={(text, error) => say(text, { error })}
            status={statusLine}
          />
        </Suspense>
      ) : (
        <>
          {tab === "note" && meta && (
            <div ref={box} data-hand="field" data-r="12" data-seed="1301" className={`cap-note flex min-h-0 flex-1 flex-col ${dropping ? "drop" : ""}`}>
              <div
                className="my-1 min-h-0 flex-1 cursor-text overflow-y-auto px-3 py-1"
                onMouseDown={(e) => {
                  // the empty space below the text puts the caret in it
                  if (e.target !== e.currentTarget) return;
                  e.preventDefault();
                  editor.current?.select(editor.current.text().length);
                }}
              >
                <LiteEditor ref={editor} value={d.note} onChange={(note) => change({ note })} onSubmit={() => void submit()} tags={meta.tags} links={NO_EXCEPT} placeholder="现在的想法是……" minRows={2} grow autoFocus />
              </div>
              <AttachmentStrip row files={files} onRemove={(id) => void editFiles((have) => have.filter((f) => f.id !== id))} className="shrink-0 border-t px-3 pb-2" />
            </div>
          )}
          {tab === "todo" && meta && (
            <div className="flex min-h-0 flex-1 flex-col gap-2">
              <TextInput
                ref={title}
                value={d.todo}
                onChange={(e) => change({ todo: e.target.value })}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !e.nativeEvent.isComposing && e.keyCode !== 229) {
                    e.preventDefault();
                    void submit();
                  }
                }}
                placeholder="要做的事"
                aria-label="要做的事"
                maxLength={200}
                autoFocus
              />
              <div className="flex items-center gap-2">
                <DateInput value={d.due ?? meta.today} onChange={(v) => change({ due: v && v !== meta.today ? v : null })} ariaLabel="截止日期" />
                {groups.length > 0 && <Dropdown value={group} options={groups.map((g) => ({ value: g.id as number | null, label: g.name }))} onChange={(g) => change({ group: g })} ariaLabel="分组" />}
              </div>
            </div>
          )}
          {!meta && <div className="flex-1" />}
          <footer className="flex shrink-0 items-center gap-2">
            {tab === "note" && (
              <button
                type="button"
                aria-label="添加附件"
                title="添加附件"
                disabled={!ready}
                onClick={() => void pick()}
                className="inline-flex shrink-0 items-center justify-center rounded-control p-1.5 text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-40"
              >
                <Paperclip size={15} />
              </button>
            )}
            {tab === "note" && (
              <button
                type="button"
                aria-label="存为 .md"
                title="存为 .md"
                disabled={!ready || !d.note.trim()}
                onClick={() => void saveMarkdown()}
                className="inline-flex shrink-0 items-center justify-center rounded-control p-1.5 text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-40"
              >
                <FileDown size={15} />
              </button>
            )}
            {statusLine}
            {status?.undo && (
              <button type="button" onClick={() => void undo()} className="shrink-0 rounded-control px-1 text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
                撤销
              </button>
            )}
            <span className="flex-1" />
            {tab && (
              <Button variant="primary" disabled={!can} onClick={() => void submit()}>
                <Send size={14} /> 记下
              </Button>
            )}
          </footer>
        </>
      )}
      {(tab === "ask" || tab === "translate") && status?.error && <div className="flex shrink-0 items-center gap-2">{statusLine}</div>}
    </main>
  );
}
