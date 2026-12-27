// The input: Enter sends, Shift+Enter is a new line, Enter while composing Chinese only confirms.
// Drafts are kept per conversation while the app runs (not saved: gone after quitting). While a reply is
// being written the next question can be typed; sending waits until it's done (the button stops it).
// Templates (slots.ts): a "/filter" word at the cursor opens the "/" menu — at the start
// or after other text (↑↓, Enter / Tab, Esc closes it for that text; mid-text only while something matches);
// choosing replaces that word, the 模板 menu inserts at the cursor. `{{名称}}` places are tinted (a mirror behind the transparent textarea) and Tab / Shift-Tab
// step through them. Inserting goes through the editor's own insert so ⌘Z in the field still works.
// ↑ in an empty box brings back the question asked last (`askAgain`; the 速记小窗's 问柚子 too).
// The page holds a handle to send the draft again (after a failed preparation) and to focus the box.
import { forwardRef, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { useQueryClient } from "@tanstack/react-query";
import { useFit, type Anchor } from "@/shared/fit";
import { ArrowUp, CornerDownRight, FileText, Square } from "@/shared/icons";
import { Tip } from "@/shared/handParts";
import { Dropdown, type DropdownOption } from "@/shared/Dropdown";
import { TEMPLATES_KEY, youziApi, type Template } from "./api";
import { nextSlot, slashAt, slashMatches, slots } from "./slots";

const drafts = new Map<string, string>();

export type ComposerHandle = { send: () => void; focus: () => void };

/** A button beside the text that leaves the caret in it. */
const stay = (e: MouseEvent) => e.preventDefault();

/** ↑ in an empty question: the one asked last is in it again, through the box's own insert (⌘Z takes it away). True: done. */
export function askAgain(e: KeyboardEvent<HTMLTextAreaElement>, last: string, set: (text: string) => void): boolean {
  const el = e.currentTarget;
  if (e.key !== "ArrowUp" || e.shiftKey || e.altKey || e.metaKey || e.ctrlKey || e.nativeEvent.isComposing || e.keyCode === 229 || el.value || !last) return false;
  e.preventDefault();
  if (!document.execCommand("insertText", false, last) || el.value !== last) set(last);
  return true;
}

const toolClass =
  "flex shrink-0 items-center gap-1 whitespace-nowrap rounded-control px-2 py-1 text-xs text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-40";

export const Composer = forwardRef<
  ComposerHandle,
  {
    /** Which conversation the draft belongs to ("new" = not saved yet). */
    draftKey: string;
    busy: boolean;
    templates: Template[];
    onManageTemplates: () => void;
    /** More buttons in the bottom row: before 模板 (attachments) and after it (指令, 资料). */
    before?: ReactNode;
    tools?: ReactNode;
    /** Files going with the question (shown above the text). */
    chips?: ReactNode;
    /** The question may be empty (it has attachments). */
    allowEmpty?: boolean;
    /** Files are being dragged over the window. */
    dropping?: boolean;
    /** ⌘V with images (they become attachments instead of text). */
    onPasteFiles?: (files: File[]) => void;
    /** Resolves false when the question was not sent (the text comes back). */
    onSend: (text: string) => Promise<boolean>;
    onStop: () => void;
    /** The question asked last in this conversation ("": none). */
    last: string;
    /** The main conversation: while a reply is being written Enter queues the line (answered together after it)
     *  and ⌘Enter cuts in (插话: the reply stops and it rethinks with this line). Without them, nothing goes while busy. */
    onQueue?: (text: string) => Promise<boolean>;
    onCut?: (text: string) => Promise<boolean>;
    placeholder?: string;
    /** Something sits left of the box (the big pomelo). */
    aside?: ReactNode;
  }
>(function Composer(props, ref) {
  const qc = useQueryClient();
  const [text, setText] = useState(() => drafts.get(props.draftKey) ?? "");
  const [sel, setSel] = useState<[number, number]>([0, 0]);
  /** The "/" menu was closed (Esc) for exactly this text. */
  const [dismissed, setDismissed] = useState<string | null>(null);
  const [active, setActive] = useState(0);
  const area = useRef<HTMLTextAreaElement>(null);
  const mirror = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const card = useRef<HTMLDivElement>(null);
  const pendingSel = useRef<[number, number] | null>(null);
  /** The conversation shown now (a send that fails may come back in another one). */
  const shown = useRef(props.draftKey);
  shown.current = props.draftKey;

  useEffect(() => {
    setText(drafts.get(props.draftKey) ?? "");
    setSel([0, 0]);
    setDismissed(null);
  }, [props.draftKey]);

  const change = (v: string) => {
    setText(v);
    setActive(0);
    if (v) drafts.set(props.draftKey, v);
    else drafts.delete(props.draftKey);
  };

  const slash = dismissed === text || sel[0] !== sel[1] ? null : slashAt(text, sel[0]);
  const query = slash?.query ?? null;
  const found = query == null ? null : slashMatches(props.templates, query);
  const items = found ? [...found.pinned, ...found.others] : [];
  const menuOpen = slash != null && (slash.start === 0 || items.length > 0);

  const send = async (cut = false) => {
    const t = text.trim();
    if (!t && !props.allowEmpty) return;
    const go = !props.busy ? props.onSend : cut ? props.onCut : props.onQueue;
    if (!go) return;
    const key = props.draftKey;
    change("");
    if (!(await go(t)) && !drafts.get(key)) {
      drafts.set(key, text);
      if (key === shown.current) setText(text);
    }
  };

  const select = (a: number, b: number) => {
    const el = area.current;
    if (!el) return;
    el.focus();
    el.setSelectionRange(a, b);
    setSel([a, b]);
  };

  const insert = (t: Template) => {
    const el = area.current;
    if (!el) return;
    const [a, b] = slash ? [slash.start, slash.end] : [el.selectionStart, el.selectionEnd];
    const next = text.slice(0, a) + t.body + text.slice(b);
    const first = slots(next).find((s) => s.start >= a && s.start < a + t.body.length);
    pendingSel.current = first ? [first.start, first.end] : [a + t.body.length, a + t.body.length];
    el.focus();
    el.setSelectionRange(a, b);
    // the editor's own insert keeps ⌘Z working in the field; fall back to setting the text
    if (!document.execCommand("insertText", false, t.body) || el.value !== next) change(next);
    setDismissed(null);
    void youziApi.templateUsed(t.id).then(
      () => qc.invalidateQueries({ queryKey: TEMPLATES_KEY }),
      () => {},
    );
  };

  useImperativeHandle(ref, () => ({ send: () => void send(), focus: () => area.current?.focus() }));

  // after an insert: select the first place to fill
  useLayoutEffect(() => {
    const p = pendingSel.current;
    if (!p) return;
    pendingSel.current = null;
    select(p[0], p[1]);
  }, [text]); // eslint-disable-line react-hooks/exhaustive-deps

  // grows with its text (up to ~8 lines), and as its width changes. The box keeps its height while measuring (nothing above
  // moves) and its scrolling; the mirror's lines are as wide as the textarea's, without its scrollbar
  const fit = () => {
    const el = area.current;
    if (!el) return;
    const box = el.parentElement!;
    const top = el.scrollTop;
    box.style.minHeight = `${box.offsetHeight}px`;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 200)}px`;
    box.style.minHeight = "";
    el.scrollTop = top;
    if (!mirror.current) return;
    mirror.current.style.paddingRight = `${el.offsetWidth - el.clientWidth}px`;
    mirror.current.scrollTop = el.scrollTop;
  };
  useLayoutEffect(fit, [text]);
  useEffect(() => {
    const el = area.current!;
    let w = el.offsetWidth;
    const ro = new ResizeObserver(() => {
      if (el.offsetWidth === w) return;
      w = el.offsetWidth;
      fit();
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // the "/" menu hangs over the box (fit.ts: below only when there is no room above)
  const [menuAt, setMenuAt] = useState<Anchor | null>(null);
  useLayoutEffect(() => {
    const r = menuOpen ? card.current?.getBoundingClientRect() : null;
    setMenuAt((p) => (!r ? null : p && p.left === r.left && p.top === r.top ? p : { left: r.left, top: r.top, bottom: window.innerHeight }));
  }, [menuOpen, text]);

  useEffect(() => {
    menu.current?.querySelector(`[data-index="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [active, query]);

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    const composing = e.nativeEvent.isComposing || e.keyCode === 229;
    if (composing) return;
    if (menuOpen) {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setDismissed(text);
        return;
      }
      if (items.length && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
        e.preventDefault();
        setActive((i) => (i + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length);
        return;
      }
      if ((items.length && e.key === "Enter" && !e.shiftKey) || (e.key === "Tab" && !e.altKey && !e.metaKey && !e.ctrlKey)) {
        e.preventDefault();
        if (items.length && !e.shiftKey) insert(items[Math.min(active, items.length - 1)]);
        return;
      }
    }
    if (e.key === "Tab" && !e.altKey && !e.metaKey && !e.ctrlKey) {
      const el = e.currentTarget;
      const s = nextSlot(slots(text), el.selectionStart, el.selectionEnd, e.shiftKey);
      if (s) {
        e.preventDefault();
        select(s.start, s.end);
      }
      return;
    }
    if (!props.allowEmpty && askAgain(e, props.last, change)) return;
    if (e.key !== "Enter" || e.shiftKey) return;
    e.preventDefault();
    void send(e.metaKey);
  };

  const marks = slots(text);
  // the button: the pinned ones only (「/」 finds every template)
  const menuOptions: DropdownOption<number>[] = props.templates.filter((t) => t.pinned).map((t) => ({ value: t.id, label: t.title }));

  return (
    <div className={props.aside ? "relative flex items-end gap-1" : "relative"}>
      {props.aside}
      <div className={props.aside ? "relative min-w-0 flex-1" : "contents"}>
      {menuOpen && menuAt && (
        <SlashMenu box={menu} at={menuAt}>
          {!items.length && <p className="px-2 py-1.5 text-muted-foreground">{props.templates.length ? "没有匹配的模板" : "暂无模板"}</p>}
          {found &&
            (
              [
                ["置顶", found.pinned, 0],
                ["全部", found.others, found.pinned.length],
              ] as const
            ).map(
              ([title, list, offset]) =>
                list.length > 0 && (
                  <div key={title}>
                    <p className="px-2 pt-1 pb-0.5 text-xs text-muted-foreground">{title}</p>
                    {list.map((t, i) => (
                      <button
                        key={t.id}
                        type="button"
                        role="option"
                        aria-selected={offset + i === active}
                        data-index={offset + i}
                        onMouseDown={(e) => e.preventDefault()}
                        onClick={() => insert(t)}
                        onMouseMove={() => setActive(offset + i)}
                        className={`flex h-7 w-full items-center gap-2 rounded-control px-2 text-left ${offset + i === active ? "bg-accent" : ""}`}
                      >
                        <span className="min-w-0 flex-1 truncate">{t.title}</span>
                        {t.category && <span className="shrink-0 text-xs text-muted-foreground">{t.category}</span>}
                      </button>
                    ))}
                  </div>
                ),
            )}
        </SlashMenu>
      )}
      <div ref={card} className={`pm-composer rounded-card border bg-card ${props.dropping ? "ring-2 ring-primary/60" : ""}`}>
        {props.chips}
        <div className="relative px-4 pt-2">
          {marks.length > 0 && (
            <div
              ref={mirror}
              aria-hidden
              className="pointer-events-none absolute inset-x-4 top-2 bottom-0 overflow-hidden py-1 font-reading text-[15px] leading-relaxed break-words whitespace-pre-wrap text-transparent"
            >
              {marks.map((m, i) => {
                const prev = i === 0 ? 0 : marks[i - 1].end;
                const current = sel[0] < m.end && sel[1] > m.start ? true : sel[0] === sel[1] && sel[0] >= m.start && sel[0] <= m.end;
                return (
                  <span key={m.start}>
                    {text.slice(prev, m.start)}
                    <mark className={`rounded-sm text-transparent ${current ? "bg-primary/30" : "bg-primary/15"}`}>{text.slice(m.start, m.end)}</mark>
                  </span>
                );
              })}
              {text.slice(marks[marks.length - 1].end)}
              {"​"}
            </div>
          )}
          <textarea
            ref={area}
            rows={1}
            value={text}
            spellCheck={false}
            aria-label="问题"
            placeholder={props.placeholder ?? "想问点什么……"}
            onChange={(e) => {
              change(e.target.value);
              setSel([e.target.selectionStart, e.target.selectionEnd]); // the caret, also where no select event follows typing
            }}
            onSelect={(e) => setSel([e.currentTarget.selectionStart, e.currentTarget.selectionEnd])}
            onPaste={(e) => {
              const images = [...e.clipboardData.files].filter((f) => f.type.startsWith("image/"));
              if (images.length && props.onPasteFiles) {
                e.preventDefault();
                props.onPasteFiles(images);
              }
            }}
            onScroll={(e) => mirror.current && (mirror.current.scrollTop = e.currentTarget.scrollTop)}
            onKeyDown={onKeyDown}
            className="relative block min-h-7 w-full resize-none bg-transparent py-1 font-reading text-[15px] leading-relaxed outline-none placeholder:text-muted-foreground"
          />
        </div>
        {/* tools wrap onto a second line when narrow; send stays at the right */}
        <div className="flex items-end gap-0.5 px-2 pt-1 pb-2">
          <div className="flex min-w-0 flex-1 flex-wrap items-center gap-0.5">
            {props.before}
            <Dropdown<number | null>
              plain
              ariaLabel="模板"
              value={null}
              options={menuOptions}
              actions={[{ label: "管理模板…", onSelect: props.onManageTemplates }]}
              onChange={(id) => {
                const t = props.templates.find((x) => x.id === id);
                if (t) insert(t);
              }}
              menuMaxHeight={320}
              renderTrigger={() => (
                <span className="flex items-center gap-1">
                  <FileText size={14} /> 模板
                </span>
              )}
              triggerClassName={toolClass}
            />
            {props.tools}
          </div>
          {props.busy && props.onQueue ? (
            <div className="flex shrink-0 items-center gap-0.5">
              {props.onCut && (
                <button type="button" aria-label="插话" disabled={!text.trim()} onMouseDown={stay} onClick={() => void send(true)} className={`pm-tip-host ${toolClass} disabled:opacity-30`}>
                  <CornerDownRight size={15} />
                  <Tip>插话</Tip>
                </button>
              )}
              <button type="button" aria-label="停止" onClick={props.onStop} className={`pm-tip-host ${toolClass}`}>
                <Square size={12} fill="currentColor" />
                <Tip>停止</Tip>
              </button>
              <button
                type="button"
                aria-label="排在后面"
                disabled={!text.trim()}
                onMouseDown={stay}
                onClick={() => void send()}
                className="pm-tip-host flex size-8 items-center justify-center rounded-full bg-primary text-primary-foreground hover:opacity-90 disabled:opacity-30"
              >
                <ArrowUp size={16} />
                <Tip>排在后面</Tip>
              </button>
            </div>
          ) : props.busy ? (
            <button type="button" aria-label="停止" onClick={props.onStop} className="pm-tip-host flex size-8 shrink-0 items-center justify-center rounded-full bg-foreground text-background hover:opacity-80">
              <Square size={12} fill="currentColor" />
              <Tip>停止</Tip>
            </button>
          ) : (
            <button
              type="button"
              aria-label="发送"
              disabled={!text.trim() && !props.allowEmpty}
              onMouseDown={stay}
              onClick={() => void send()}
              className="pm-tip-host flex size-8 shrink-0 items-center justify-center rounded-full bg-primary text-primary-foreground hover:opacity-90 disabled:opacity-30"
            >
              <ArrowUp size={16} />
              <Tip>发送</Tip>
            </button>
          )}
        </div>
      </div>
      </div>
    </div>
  );
});

/** The "/" menu: a floating card over the input (keys stay in the text box; its rows keep the focus there). */
function SlashMenu(props: { box: RefObject<HTMLDivElement | null>; at: Anchor; children: ReactNode }) {
  const place = useFit(props.box, props.at);
  return createPortal(
    <div ref={props.box} role="listbox" aria-label="模板" className="pm-float w-80 text-sm" style={{ ...place, padding: "8px" }} data-hand="card" data-seed={1613} data-amp="0.8">
      <div className="-m-1 min-h-0 max-h-72 overflow-y-auto p-1">{props.children}</div>
    </div>,
    document.body,
  );
}

export { toolClass };
