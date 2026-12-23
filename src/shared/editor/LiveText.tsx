// The shared live editor (念念不忘, 速记小窗, 呦呦漫游; new modules use LiteEditor or their own Flavor): a
// plain-text editable box drawn one block (div) per line by a Flavor, the text being the model. The
// browser types and deletes inside a line; everything else (↩, paste, drop, shortcuts) edits the text
// here; after each change the lines are drawn again and the caret put back by its offset (editable.ts).
// Own ⌘Z / ⌘⇧Z (the page's ⌘Z skips editables), segmented by history.ts (docs/editor/bear.md 「结论 · 撤销」).
// - Only lines that changed are touched: the flavor draws one HTML string per line, compared with what was drawn last;
//   a line that only gained or lost a class keeps its nodes (the caret stays put), a line the browser already typed
//   just so is left alone, and the caret is put back only when its place moved.
// - An IME (拼音) owns the box while it composes: nothing is drawn or read back, and nothing is drawn with text not read
//   back yet (`dirty`). Its text is read the frame after it ends (an IME may commit part and go on composing at once),
//   checked against what it committed where it began, and if WebKit left the DOM otherwise, the text wins (drawn again).
//   Keys, edits and the page's own redraws first read back what the IME left.
// - The blank line the caret is on right after an edit is drawn as the line about to be written
//   (`pending`: its full height and the gap it will have), so ↩ shows the new paragraph at once instead
//   of when its first character arrives. It is drawn as a blank line again once the caret leaves it
//   (not while the mouse is down: redrawing would break a drag-selection).
// - Suggest (e.g. #tags): a list at the caret while `at` finds something being typed; ↑↓, ↩ / Tab, Esc.
//   It is fixed-positioned (under the typed trigger, or above it when there's no room below) in the
//   page or the dialog around the box, so no scrolling box clips it; in a small window (速记小窗) it takes the roomier
//   side and scrolls inside it, never over the line being written.
// - A right-click opens MdMenu at the pointer: the flavor's formats (applied to the selection, or its lines) and
//   the two icon libraries (an icon goes in at the caret); a flavor may give a spot its own list instead (`menu`).
// - `intercept`: the caller sees typing, pasting, deleting and cutting first and may do it its own way (见字如面's tables);
//   `reach`: it may widen the selection those and copying work on. `:pm-<key>:` is drawn as its icon (inlineIcon.ts).
// - A caret-aware flavor (见字如面) is told the caret's line and selection and drawn again whenever that line changes (not
//   while the mouse is down or an IME composes); moves within the line go to its `onCaret` (classes only), so only the
//   marks of what the caret is in show.
// - Ordered lists: every edit (↩, Tab / ⇧Tab, typing, joining, the right-click list) renumbers the lists it touched, in the
//   same ⌘Z step (lists.ts, one implementation for every flavor with `line`).
import {
  forwardRef,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type ClipboardEvent,
  type CompositionEvent,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import { groupsNow, lineStart, lineStartsOf, offsetOf, paint, picksAll, select, selectionIn, serialize, pointAt } from "./editable";
import { History, type EditHow, type Snap } from "./history";
import { asItems, renumberEdit } from "./lists";
import { MdMenu } from "./MdMenu";

/** What ↩ continues on a line: a list item or a quote; `next` starts the new line (indent + marker). */
export type LineKind = { kind: "list" | "quote"; indent: number; empty: boolean; next: string };

/** One row of the right-click list (`"-"`: a line between groups): `wrap` puts a mark around the selection (again =
 *  off), `line` starts each selected line with it (again = off; `1. ` counts up), `around` puts the selection between
 *  two pieces (`block`: on lines of their own), `insert` adds a line of its own. `keys`: its shortcut, shown. */
export type Format = "-" | ({ label: string; keys?: string; /** Bold (记到念念不忘, 柚子链接…). */ lead?: boolean; icon?: ReactNode; /** The row it folds into with the others of this name (文字, 段落…: a second strip beside the list). */ group?: string } & ({ wrap: string } | { line: string } | { around: [string, string]; block?: boolean } | { insert: string } | { act: (sel: [number, number]) => void }));

export type Flavor = {
  /** The box's HTML, one div per line (every character drawn once), one string each. `pending`: the blank line to draw
   * as a line about to be written. */
  draw: (text: string, pending: number | null, active?: number | null, sel?: [number, number] | null) => string[];
  /** Drawn again when the caret moves to another line (`active` = its line, `sel` the selection; null when the box isn't
   * focused). */
  caretAware?: boolean;
  /** The caret moved within its line (no redraw): the flavor may restyle what is drawn (classes only, so the next draw
   * with this selection comes out the same); returns the lines it changed. */
  onCaret?: (box: HTMLElement, sel: [number, number], starts: number[]) => number[];
  /** ↩ continues lists / quotes (an empty one ends, a nested empty item goes up a level); Tab / ⇧Tab
   * indent list items by 2 spaces. */
  line?: (line: string) => LineKind | null;
  /** ⌘-shortcuts wrapping the selection in a mark (again = unwrap): key (lowercase), with ⇧ or not. */
  wraps?: { key: string; shift?: boolean; mark: string }[];
  /** The right-click list's formats. */
  formats?: Format[];
  /** What starts a line as a heading, list item or quote: a `line` format takes its place. */
  linePrefix?: RegExp;
  /** A right-click on `target` that gets a list of its own (见字如面's tables): its formats only, the icon libraries
   * given (none: no libraries), and the selection its rows act on (`sel`: where it was clicked). Null: the usual list. */
  menu?: (target: Element, sel: [number, number]) => { formats: Format[]; libraries?: ("pomelo" | "site")[]; sel?: [number, number] } | null;
};

/** Typing, pasting or deleting about to happen (`range`: what a deletion with nothing selected takes), offered to the
 * caller first: null leaves it to the box, "skip" swallows it, a text (and selection) is put in its place. */
export type Intercept = (text: string, sel: [number, number], input: { kind: "insert"; data: string } | { kind: "delete"; range?: [number, number] }) => { text?: string; sel: [number, number] } | "skip" | null;

export type Suggest = {
  label: string;
  /** What is being typed right before the caret: where it starts (the trigger) and the query. */
  at: (text: string, caret: number) => { start: number; query: string } | null;
  items: (query: string) => string[];
  show?: (item: string) => ReactNode;
  /** The text replacing [start, caret); `after` is the text after the caret. */
  insert: (item: string, after: string) => string;
};

export type LiveTextHandle = {
  focus: () => void;
  /** Lines in as their own paragraph at the caret (else at the end). */
  insertLines: (lines: string[]) => void;
  /** The last selection in the box (offsets in the text). */
  selection: () => [number, number];
  replaceRange: (start: number, end: number, text: string) => void;
  /** Replace [start, end) with `text` and put the selection at `sel` (one ⌘Z step). */
  edit: (start: number, end: number, text: string, sel: [number, number]) => void;
  /** A format (as the right-click list has them) on the current selection. */
  applyFormat: (f: Exclude<Format, "-">) => void;
  /** Draw again (the flavor's look changed: folds, a picture loaded). */
  redraw: () => void;
  text: () => string;
  select: (start: number, end?: number) => void;
  /** Read back text an IME left (before saving). */
  flush: () => void;
  /** Let the IME finish before leaving; false if it still owns the box. */
  finishComposition: () => Promise<boolean>;
};

const NON_EDIT_KEY = new Set(["Shift", "Control", "Alt", "Meta", "CapsLock", "Escape", "Tab", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"]);

/** The line index of `pos` when that line is blank. */
function blankAt(text: string, pos: number): number | null {
  const ls = lineStart(text, pos);
  const le = text.indexOf("\n", pos);
  if (text.slice(ls, le < 0 ? text.length : le).trim()) return null;
  return text.slice(0, ls).split("\n").length - 1;
}

export const LiveText = forwardRef<
  LiveTextHandle,
  {
    value: string;
    onChange: (v: string) => void;
    flavor: Flavor;
    label: string;
    onSubmit?: () => void;
    onCancel?: () => void;
    suggest?: Suggest;
    placeholder?: string;
    autoFocus?: boolean;
    readOnly?: boolean;
    /** Where a caret goes when the box is focused without one: "end" (default) or "start". */
    focusAt?: "start" | "end";
    className?: string;
    style?: CSSProperties;
    /** The editable element, for callers that need it (a drop target). */
    boxRef?: RefObject<HTMLDivElement | null>;
    /** Keys of the caller's own (before the box's); true = handled. */
    onKey?: (e: KeyboardEvent<HTMLDivElement>) => boolean;
    /** Typing, pasting, deleting and cutting, offered to the caller first (见字如面's tables). */
    intercept?: Intercept;
    /** The selection an edit or a copy works on, when it is more than the box can show picked (见字如面: a table row's
     * unseen pipes at an end of a selection that leaves the table). */
    reach?: (text: string, sel: [number, number]) => [number, number];
  }
>(function LiveText(props, handle) {
  const own = useRef<HTMLDivElement>(null);
  const ref = props.boxRef ?? own;
  const start = (v: string): [number, number] => (props.focusAt === "start" ? [0, 0] : [v.length, v.length]);
  const doc = useRef<Snap>({ text: props.value, sel: start(props.value) });
  const [history] = useState(() => new History());
  const composing = useRef(false);
  /** The box shows text not read back yet (an IME composed it). */
  const dirty = useRef(false);
  /** Waiting for the frame after an IME ended to read its text. */
  const settling = useRef(false);
  /** An IME at work: the text and selection when it began, and what it has committed since (compositionend's data). */
  const ime = useRef<{ base: Snap; committed: string; dropped?: boolean } | null>(null);
  /** What the box shows: the text, each line's HTML and where each line starts. */
  const drawn = useRef<{ text: string; html: string[]; starts: number[] }>({ text: "", html: [], starts: [0] });
  const pending = useRef<number | null>(null);
  const pressing = useRef(false);
  const [caret, setCaret] = useState(0);
  const [focused, setFocused] = useState(false);
  const [active, setActive] = useState(0);
  const [dismissed, setDismissed] = useState<number | null>(null); // caret where Esc closed the list
  const [menu, setMenu] = useState<{ x: number; y: number; sel: [number, number]; formats?: Format[]; libraries?: ("pomelo" | "site")[] } | null>(null);
  const drawnLine = useRef<number | null>(null);
  /** The line of `pos` in the text the box shows (else counted). */
  const lineOf = (text: string, pos: number) => {
    if (drawn.current.text !== text) return text.slice(0, lineStart(text, pos)).split("\n").length - 1;
    const st = drawn.current.starts;
    let lo = 0;
    let hi = st.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (st[mid] <= pos) lo = mid;
      else hi = mid - 1;
    }
    return lo;
  };
  /** Line starts when the box shows the model's text (the fast way to offsets), else undefined. */
  const known = () => (!dirty.current && drawn.current.text === doc.current.text ? drawn.current.starts : undefined);

  /** Draw the text; `mark`: a blank line holding the (collapsed) caret is drawn as pending. Never under an IME, never
   * over text not read back (that is read first, which draws). */
  const draw = (sel?: [number, number], mark = true) => {
    const el = ref.current;
    if (!el || composing.current) return;
    if (dirty.current) return void (!settling.current && sync());
    const text = doc.current.text;
    pending.current = mark && sel && sel[0] === sel[1] ? blankAt(text, sel[0]) : null;
    const focused = document.activeElement === el;
    const starts = drawn.current.text === text ? drawn.current.starts : lineStartsOf(text);
    drawn.current = { ...drawn.current, text, starts };
    const active = props.flavor.caretAware && focused ? lineOf(text, (sel ?? doc.current.sel)[0]) : null;
    drawnLine.current = active;
    const html = props.flavor.draw(text, pending.current, active, active === null ? null : (sel ?? doc.current.sel));
    const replaced = paint(el, drawn.current.html, html);
    drawn.current.html = html;
    if (!sel || !focused) return;
    const now = window.getSelection();
    const at = replaced || now?.anchorNode === el || now?.focusNode === el ? null : selectionIn(el, starts);
    if (!at || at[0] !== sel[0] || at[1] !== sel[1]) select(el, sel[0], sel[1], starts);
  };

  /** A new text: its touched ordered lists renumbered (lists.ts, the same ⌘Z step), remembered for ⌘Z, drawn, reported. */
  const commit = (text: string, sel: [number, number], how: EditHow = "break") => {
    if (ref.current?.contentEditable === "false") return;
    const before = doc.current;
    const raw: Snap = { text, sel };
    const re = props.flavor.line ? renumberEdit(before.text, text, props.flavor.line) : null;
    if (re) {
      text = re.text;
      sel = [re.map(sel[0]), re.map(sel[1])];
    }
    const after: Snap = { text, sel };
    history.record(before, after, how, undefined, re ? raw : undefined);
    const changed = text !== before.text;
    doc.current = after;
    draw(sel);
    setCaret(sel[0]);
    setActive(0);
    if (changed) props.onChange(text);
  };

  /** Text an IME left and not read back yet: read it now (before an edit of ours works on the text). */
  const flush = () => {
    if (dirty.current && !composing.current) sync();
  };

  /** Replace [start, end) with `text`; the caret after it unless given. */
  const replace = (from: number, to: number, text: string, sel?: [number, number]) => {
    flush();
    const v = doc.current.text;
    const at = from + text.length;
    commit(v.slice(0, from) + text + v.slice(to), sel ?? [at, at], "break");
  };

  const travel = (back: boolean) => {
    if (ref.current?.contentEditable === "false") return;
    flush();
    const snap = back ? history.undo(doc.current) : history.redo(doc.current);
    if (!snap) return;
    doc.current = snap;
    draw(snap.sel);
    setCaret(snap.sel[0]);
    props.onChange(snap.text);
  };

  // the browser typed or deleted: read the text back. After an IME the text is what it committed where it began: WebKit
  // sometimes leaves its DOM otherwise (on a line with no text yet it took a heading's marks and the line break with it,
  // or added a line break after) — then that is drawn again from the text.
  function sync() {
    const el = ref.current;
    if (!el) return;
    if (composing.current) return void (dirty.current = true);
    dirty.current = false;
    const text = serialize(el);
    const m = ime.current;
    ime.current = null;
    if (m?.dropped && !m.committed) {
      // cancelled before anything was committed: as it was, what was selected (and typed over) too
      history.keyCancel();
      drawn.current.html = [];
      doc.current = m.base;
      return draw(m.base.sel);
    }
    if (m) {
      doc.current = m.base;
      const [s0, s1] = m.base.sel;
      const meant = m.base.text.slice(0, s0) + m.committed + m.base.text.slice(s1);
      if (text !== meant) {
        drawn.current.html = [];
        const at = s0 + m.committed.length;
        commit(meant, [at, at], "ime");
        return;
      }
    }
    commit(text, selectionIn(el, lineStartsOf(text)) ?? [text.length, text.length], m ? "ime" : "type");
  }
  const onInput = () => {
    if (composing.current || settling.current) dirty.current = true;
    else sync();
  };
  // an IME: hands off while it composes; its text is read the frame after it ends (or a moment later when no frame
  // comes: a hidden window), unless it has started composing again by then
  const onCompositionStart = () => {
    // a new run of composing (not the next piece of one still being read back): where it begins, the text read first
    if (!ime.current) {
      if (dirty.current && !settling.current) sync();
      const el = ref.current;
      const sel = (el && !dirty.current && selectionIn(el, known())) || doc.current.sel;
      if (sel[0] !== doc.current.sel[0] || sel[1] !== doc.current.sel[1]) {
        history.moved();
        doc.current.sel = sel;
      }
      ime.current = { base: { text: doc.current.text, sel }, committed: "" };
      history.keyStart();
    }
    composing.current = true;
    dirty.current = true;
  };
  const onCompositionEnd = (e: CompositionEvent<HTMLDivElement>) => {
    if (ime.current && !ime.current.dropped) ime.current.committed += e.data ?? "";
    composing.current = false;
    dirty.current = true;
    if (settling.current) return;
    settling.current = true;
    let done = false;
    const go = () => {
      if (done) return;
      done = true;
      settling.current = false;
      if (!composing.current) sync();
    };
    requestAnimationFrame(go);
    window.setTimeout(go, 120);
  };

  // first draw; a value set from outside (cleared after 记下, another note / work) starts afresh
  useLayoutEffect(() => {
    if (props.value === doc.current.text && ref.current?.childNodes.length) return;
    doc.current = { text: props.value, sel: start(props.value) };
    history.clear();
    if (!composing.current) dirty.current = false;
    draw(doc.current.sel);
  }, [props.value]); // eslint-disable-line react-hooks/exhaustive-deps

  const insertLines = (lines: string[]) => {
    if (!lines.length) return;
    flush();
    const v = doc.current.text;
    const el = ref.current;
    const [s, e] = (el && selectionIn(el, known())) ?? (document.activeElement === el ? doc.current.sel : [v.length, v.length]);
    const before = s === 0 || v[s - 1] === "\n" ? (s >= 2 && v[s - 2] !== "\n" ? "\n" : "") : "\n\n";
    const after = e >= v.length ? "\n" : v[e] === "\n" ? (v[e + 1] === "\n" ? "" : "\n") : "\n\n";
    const block = lines.join("\n\n");
    const at = s + before.length + block.length;
    el?.focus();
    replace(s, e, before + block + after, [at, at]);
  };

  useImperativeHandle(handle, () => ({
    focus: () => {
      const el = ref.current;
      if (!el) return;
      el.focus();
      if (!selectionIn(el, known())) select(el, props.focusAt === "start" ? 0 : doc.current.text.length, undefined, known());
    },
    insertLines,
    selection: () => (flush(), doc.current.sel),
    replaceRange: (from, to, text) => replace(from, to, text, [from, from + text.length]),
    edit: (from, to, text, sel) => replace(from, to, text, sel),
    applyFormat: (f) => (flush(), format(f, (ref.current && selectionIn(ref.current, known())) ?? doc.current.sel)),
    redraw: () => draw(doc.current.sel, false),
    text: () => (flush(), doc.current.text),
    select: (from, to) => {
      const el = ref.current;
      if (!el || composing.current) return;
      flush();
      el.focus();
      history.moved();
      doc.current.sel = [from, to ?? from];
      draw(doc.current.sel, false);
      select(el, from, to ?? from, known());
    },
    flush,
    finishComposition: async () => {
      if (composing.current) ref.current?.blur();
      if (composing.current || settling.current) await new Promise<void>((resolve) => {
        if (!document.hidden) requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
        window.setTimeout(resolve, 120);
      });
      if (composing.current || settling.current) return false;
      flush();
      return true;
    },
  }));

  useEffect(() => {
    const el = ref.current;
    if (props.autoFocus && el) {
      el.focus();
      const at = props.focusAt === "start" ? 0 : doc.current.text.length;
      select(el, at, at, known());
    }
  }, [props.autoFocus]); // eslint-disable-line react-hooks/exhaustive-deps

  // the caret: for the suggestions, and a pending line goes back to blank once the caret leaves it
  const redraw = useRef(draw);
  redraw.current = draw;
  useEffect(() => {
    const onSel = () => {
      const el = ref.current;
      if (!el || composing.current) return;
      // an IME's text not read back: the offsets would be off (and a redraw would wipe it)
      if (dirty.current) return void (!settling.current && el.contains(window.getSelection()?.anchorNode ?? null) && sync());
      const s = selectionIn(el, known());
      if (!s) return;
      if (s[0] !== doc.current.sel[0] || s[1] !== doc.current.sel[1]) history.moved();
      doc.current.sel = s;
      setCaret(s[0]);
      if (pressing.current) return;
      const line = lineOf(doc.current.text, s[0]);
      if (props.flavor.caretAware && line !== drawnLine.current) return void redraw.current(s, false);
      const p = pending.current;
      if (p !== null && (s[0] !== s[1] || line !== p)) return void redraw.current(s, false);
      const st = known();
      if (props.flavor.onCaret && st) for (const i of props.flavor.onCaret(el, s, st)) drawn.current.html[i] = groupsNow(el.children[i], drawn.current.html[i] ?? "");
    };
    const up = () => {
      if (!pressing.current) return;
      pressing.current = false;
      onSel();
    };
    document.addEventListener("selectionchange", onSel);
    window.addEventListener("pointerup", up);
    return () => {
      document.removeEventListener("selectionchange", onSel);
      window.removeEventListener("pointerup", up);
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // ---------- suggestions ----------

  const value = doc.current.text;
  const typing = focused && props.suggest ? props.suggest.at(value, caret) : null;
  const items = typing && dismissed !== caret ? props.suggest!.items(typing.query) : [];
  const listed = items.length > 0;
  const list = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number; maxHeight: number } | null>(null);
  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }, [active, listed]);
  useLayoutEffect(() => {
    if (!listed || !typing) return setPos(null);
    const place = () => {
      const el = ref.current;
      const box = list.current;
      if (!el || !box) return;
      const r = document.createRange();
      const [n, o] = pointAt(el, typing.start, known());
      const [n2, o2] = pointAt(el, Math.min(typing.start + 1, doc.current.text.length), known());
      r.setStart(n, o);
      r.setEnd(n2, o2);
      let b = r.getBoundingClientRect();
      if (!b.height) b = el.getBoundingClientRect();
      // its whole height (it may be capped already), the room under and over the line
      const full = box.scrollHeight + box.offsetHeight - box.clientHeight;
      const w = box.offsetWidth;
      const [under, over] = [window.innerHeight - 8 - (b.bottom + 4), b.top - 4 - 8];
      const below = full <= under || under >= over;
      const room = Math.max(80, below ? under : over);
      setPos({ left: Math.max(8, Math.min(b.left - 4, window.innerWidth - w - 8)), top: below ? b.bottom + 4 : b.top - 4 - Math.min(full, room), maxHeight: room });
    };
    place();
    window.addEventListener("scroll", place, true);
    window.addEventListener("resize", place);
    return () => {
      window.removeEventListener("scroll", place, true);
      window.removeEventListener("resize", place);
    };
  }, [listed, typing?.start, caret, items.length]); // eslint-disable-line react-hooks/exhaustive-deps

  const pick = (item: string) => {
    if (!typing || !props.suggest || dirty.current) return;
    replace(typing.start, caret, props.suggest.insert(item, doc.current.text.slice(caret)));
  };

  const wrap = (mark: string, at?: [number, number]) => {
    flush();
    const v = doc.current.text;
    const [s, e] = at ?? selectionIn(ref.current!, known()) ?? doc.current.sel;
    const n = mark.length;
    if (v.slice(s - n, s) === mark && v.slice(e, e + n) === mark) replace(s - n, e + n, v.slice(s, e), [s - n, e - n]); // wrapped → unwrap
    else replace(s, e, mark + v.slice(s, e) + mark, [s + n, e + n]);
  };

  /** A format from the right-click list, on the selection it was opened over. */
  const format = (f: Exclude<Format, "-">, [s, e]: [number, number]) => {
    flush();
    const v = doc.current.text;
    ref.current?.focus();
    if ("wrap" in f) return wrap(f.wrap, [s, e]);
    if ("insert" in f) return insertLines([f.insert]);
    if ("act" in f) return f.act([s, e]);
    // whole lines: from the start of the first selected line to the end of the last
    const ls = lineStart(v, s);
    const last = e > s && v[e - 1] === "\n" ? e - 1 : e;
    const le = v.indexOf("\n", last) < 0 ? v.length : v.indexOf("\n", last);
    if ("line" in f) {
      const strip = (l: string) => (props.flavor.linePrefix ? l.replace(props.flavor.linePrefix, "") : l);
      const numbered = /^\d+[.)] $/.test(f.line);
      const has = (l: string) => (numbered ? /^ *\d+[.)] /.test(l) : l.trimStart().startsWith(f.line));
      const lines = v.slice(ls, le).split("\n");
      const off = lines.every((l) => !l.trim() || has(l)) && lines.some((l) => l.trim());
      // a list's marker goes after each line's indent (numbered by level); a heading's / quote's at the start
      const list = /^(?:[-*+]|\d+[.)])(?: \[[ xX]\])? $/.test(f.line);
      const out = (off ? lines.map(strip) : list ? asItems(lines, f.line, strip) : lines.map((l) => (!l.trim() && lines.length > 1 ? l : f.line + strip(l)))).join("\n");
      return replace(ls, le, out, [ls + out.length, ls + out.length]);
    }
    const [a, b] = f.around;
    if (f.block) return replace(ls, le, a + v.slice(ls, le) + b, [ls + a.length + (le - ls), ls + a.length + (le - ls)]);
    // nothing selected: the caret between the two pieces; else the selection stays selected inside them
    replace(s, e, a + v.slice(s, e) + b, [s + a.length, e + a.length]);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.nativeEvent.isComposing || e.keyCode === 229 || composing.current) {
      // ⌘Z while composing: only what is being composed goes (what the IME already committed stays; no step of its own).
      // The caret taken away ends it; after this key, which 系统拼音 would type as a z.
      if (e.metaKey && !e.shiftKey && !e.altKey && !e.ctrlKey && e.code === "KeyZ" && ime.current) {
        e.preventDefault();
        e.stopPropagation();
        ime.current.dropped = true;
        window.setTimeout(() => composing.current && window.getSelection()?.removeAllRanges());
      }
      return;
    }
    flush();
    if (!listed && props.onKey?.(e)) return;
    const k = e.key.toLowerCase();
    if (e.metaKey && !e.altKey && !e.ctrlKey && k === "z") {
      e.preventDefault();
      e.stopPropagation();
      travel(!e.shiftKey);
      return;
    }
    if (listed) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        setActive((a) => (a + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length);
        return;
      }
      if ((e.key === "Enter" && !e.metaKey) || e.key === "Tab") {
        e.preventDefault();
        pick(items[Math.min(active, items.length - 1)]);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setDismissed(caret);
        return;
      }
    }
    if (e.metaKey && e.key === "Enter" && props.onSubmit) {
      e.preventDefault();
      props.onSubmit();
      return;
    }
    if (e.key === "Escape" && props.onCancel) {
      e.preventDefault();
      e.stopPropagation();
      props.onCancel();
      return;
    }
    const w = e.metaKey && !e.altKey ? props.flavor.wraps?.find((x) => x.key === k && !!x.shift === e.shiftKey) : undefined;
    if (w) {
      e.preventDefault();
      wrap(w.mark);
      return;
    }
    const v = doc.current.text;
    const [s, end] = selectionIn(e.currentTarget, known()) ?? doc.current.sel;
    const ls = lineStart(v, s);
    const le = v.indexOf("\n", ls) < 0 ? v.length : v.indexOf("\n", ls);
    const li = props.flavor.line?.(v.slice(ls, le)) ?? null;
    if (e.key === "Enter" && !e.metaKey) {
      e.preventDefault();
      if (li && s === end && !e.shiftKey) {
        if (!li.empty) replace(s, s, `\n${li.next}`);
        else if (li.kind === "list" && li.indent >= 2) replace(ls, ls + 2, "", [s - 2, s - 2]); // an empty nested item: one level up
        else replace(ls, le, ""); // empty: the list / quote ends
      } else replace(s, end, "\n");
      return;
    }
    if (e.key === "Tab" && li?.kind === "list") {
      e.preventDefault();
      if (e.shiftKey) {
        if (li.indent >= 2) replace(ls, ls + 2, "", [s - 2, end - 2]);
      } else replace(ls, ls, "  ", [s + 2, end + 2]);
      return;
    }
    if (!NON_EDIT_KEY.has(e.key) && !(e.metaKey && e.key !== "Backspace" && e.key !== "Delete")) history.keyStart();
  };

  // what the browser would do in its own way: done here, on the text
  const onBeforeInput = (e: InputEvent) => {
    if (composing.current) return;
    const el = ref.current!;
    if (!dirty.current && !settling.current) {
      const cur = selectionIn(el, known());
      if (cur && (cur[0] !== doc.current.sel[0] || cur[1] !== doc.current.sel[1])) {
        history.moved();
        doc.current.sel = cur;
      }
    }
    const at = (): [number, number] => (flush(), reached(selectionIn(el, known()) ?? doc.current.sel));
    // (not over an IME's text not read back yet: that is read in its own time)
    if (props.intercept && !dirty.current && !settling.current && offer(e, selectionIn(el, known()) ?? doc.current.sel)) return;
    switch (e.inputType) {
      case "insertParagraph":
      case "insertLineBreak": {
        e.preventDefault();
        const [s, end] = at();
        replace(s, end, "\n");
        break;
      }
      case "insertFromPaste":
      case "insertFromDrop":
      case "insertFromYank": {
        e.preventDefault();
        const [s, end] = at();
        replace(s, end, (e.dataTransfer?.getData("text/plain") ?? e.data ?? "").replace(/\r\n?/g, "\n"));
        break;
      }
      case "deleteByDrag":
        e.preventDefault(); // a dragged piece is copied, not moved
        break;
      case "historyUndo":
      case "historyRedo":
        e.preventDefault();
        travel(e.inputType === "historyUndo");
        break;
      case "formatBold":
      case "formatItalic":
      case "formatUnderline":
        e.preventDefault();
        break;
    }
  };
  useEffect(() => {
    const el = ref.current!;
    el.addEventListener("beforeinput", onBeforeInput);
    return () => el.removeEventListener("beforeinput", onBeforeInput);
  });

  /** The selection an edit or a copy works on (the text read back first): the whole text when every place of the caret's
   * is picked (⌘A; its ends leave out what can't be picked: a table's pipes, a picture's line, folded lines at the end),
   * else as the caller's `reach` widens it. */
  const reached = (sel: [number, number]): [number, number] => {
    if (sel[0] === sel[1]) return sel;
    if (ref.current && picksAll(ref.current)) return [0, doc.current.text.length];
    return props.reach?.(doc.current.text, sel) ?? sel;
  };

  /** An input offered to `intercept`: true when it took it (the browser's own way stopped). */
  const offer = (e: InputEvent, picked: [number, number]) => {
    const sel = reached(picked);
    const t = e.inputType;
    let input: Parameters<Intercept>[2] | null = null;
    if (t === "insertText" || t === "insertReplacementText") input = { kind: "insert", data: e.data ?? e.dataTransfer?.getData("text/plain") ?? "" };
    else if (t === "insertFromPaste" || t === "insertFromDrop" || t === "insertFromYank") input = { kind: "insert", data: (e.dataTransfer?.getData("text/plain") ?? e.data ?? "").replace(/\r\n?/g, "\n") };
    else if (t === "insertParagraph" || t === "insertLineBreak") input = { kind: "insert", data: "\n" };
    else if (t.startsWith("delete") && t !== "deleteByDrag" && t !== "deleteByCut") {
      const r = e.getTargetRanges?.()[0];
      const el = ref.current!;
      let range: [number, number] | undefined;
      if (r && el.contains(r.startContainer) && el.contains(r.endContainer)) range = [offsetOf(el, r.startContainer, r.startOffset, known()), offsetOf(el, r.endContainer, r.endOffset, known())];
      else if (sel[0] === sel[1]) range = /Forward$/.test(t) ? [sel[0], sel[0] + 1] : [Math.max(0, sel[0] - 1), sel[0]];
      input = { kind: "delete", range };
    }
    if (!input) return false;
    const r = props.intercept!(doc.current.text, sel, input);
    if (r === null) {
      // a widened selection: done on the text (the browser's own way only takes what the box shows picked)
      if (sel[0] === picked[0] && sel[1] === picked[1]) return false;
      e.preventDefault();
      replace(sel[0], sel[1], input.kind === "insert" ? input.data : "");
      return true;
    }
    e.preventDefault();
    if (r === "skip") return true;
    if (r.text === undefined) {
      history.moved();
      doc.current.sel = r.sel;
      select(ref.current!, r.sel[0], r.sel[1], known());
    } else commit(r.text, r.sel, input.kind === "insert" && sel[0] === sel[1] && !input.data.includes("\n") ? "type" : "break");
    return true;
  };

  const copy = (e: ClipboardEvent<HTMLDivElement>, cut: boolean) => {
    flush();
    const [s, end] = reached(selectionIn(e.currentTarget, known()) ?? [0, 0]);
    if (s === end) return;
    e.preventDefault();
    e.clipboardData.setData("text/plain", doc.current.text.slice(s, end));
    if (!cut) return;
    const r = props.intercept?.(doc.current.text, [s, end], { kind: "delete" }) ?? null;
    if (r === null) replace(s, end, "");
    else if (r !== "skip") {
      if (r.text === undefined) {
        history.moved();
        doc.current.sel = r.sel;
        select(e.currentTarget, r.sel[0], r.sel[1], known());
      } else commit(r.text, r.sel, "break");
    }
  };

  const host = listed ? (ref.current?.closest("dialog") ?? document.body) : null;
  return (
    <div className="relative">
      <div
        ref={ref}
        role="textbox"
        aria-multiline
        aria-label={props.label}
        contentEditable={props.readOnly ? false : "plaintext-only"}
        suppressContentEditableWarning
        spellCheck={false}
        autoCorrect="off"
        autoCapitalize="off"
        onInput={onInput}
        onCompositionStart={onCompositionStart}
        onCompositionEnd={onCompositionEnd}
        onKeyDown={onKeyDown}
        onCopy={(e) => copy(e, false)}
        onCut={(e) => copy(e, true)}
        onFocus={() => {
          setFocused(true);
          if (props.flavor.caretAware) requestAnimationFrame(() => ref.current && !pressing.current && !composing.current && document.activeElement === ref.current && draw(selectionIn(ref.current, known()) ?? doc.current.sel, false));
        }}
        onBlur={() => {
          setFocused(false);
          flush();
          if (props.flavor.caretAware && drawnLine.current !== null) draw(undefined, false);
        }}
        onPointerDown={() => (pressing.current = true)}
        onContextMenu={(e) => {
          if (props.readOnly) return;
          e.preventDefault();
          pressing.current = false;
          flush();
          const sel = selectionIn(e.currentTarget, known()) ?? doc.current.sel;
          const own = props.flavor.menu?.(e.target as Element, sel) ?? null;
          setMenu({ x: e.clientX, y: e.clientY, sel: own?.sel ?? sel, formats: own?.formats, libraries: own ? (own.libraries ?? []) : undefined });
        }}
        style={props.style}
        className={`block w-full leading-relaxed break-words whitespace-pre-wrap outline-none ${props.className ?? ""}`}
      />
      {!value && props.placeholder && <div className="pointer-events-none absolute top-0 left-0 leading-relaxed text-muted-foreground">{props.placeholder}</div>}
      {menu && (
        <MdMenu
          x={menu.x}
          y={menu.y}
          formats={menu.formats ?? props.flavor.formats ?? []}
          libraries={menu.libraries}
          host={ref.current?.closest("dialog") ?? document.body}
          onFormat={(f) => format(f, menu.sel)}
          onInsert={(text) => {
            ref.current?.focus();
            replace(menu.sel[0], menu.sel[1], text);
          }}
          onClose={() => setMenu(null)}
        />
      )}
      {host &&
        createPortal(
          <div
            ref={list}
            role="listbox"
            aria-label={props.suggest!.label}
            onMouseDown={(e) => e.preventDefault()}
            style={pos ?? { left: 0, top: 0, visibility: "hidden" }}
            className="fixed z-50 max-w-80 min-w-48 animate-pop-in overflow-y-auto rounded-card border bg-popover p-1 text-foreground shadow-lg"
          >
            {items.map((t, i) => (
              <div
                key={t}
                role="option"
                aria-selected={i === active}
                onMouseEnter={() => setActive(i)}
                onClick={() => pick(t)}
                className={`cursor-default truncate rounded-md px-3 py-1 text-sm ${i === active ? "bg-muted" : ""}`}
              >
                {props.suggest!.show?.(t) ?? t}
              </div>
            ))}
          </div>,
          host,
        )}
    </div>
  );
});
