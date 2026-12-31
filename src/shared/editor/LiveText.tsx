// The shared live editor (念念不忘, 速记小窗, 呦呦漫游; new modules use LiteEditor or their own Flavor): a
// plain-text editable box drawn one block (div) per line by a Flavor, the text being the model. The
// browser types and deletes inside a line; everything else (↩, paste, drop, shortcuts) edits the text
// here; after each change the lines are drawn again and the caret put back by its offset (editable.ts).
// Own ⌘Z / ⌘⇧Z (the page's ⌘Z skips editables), segmented by history.ts.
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
// - Suggest (e.g. #tags): a list at the caret while `at` finds something being typed; ↑↓, ↩ / Tab, Esc (that word is then
//   left alone). It opens for what is typed, not for a caret that only comes by (its ↑↓ are the text's).
//   It is fixed-positioned (under the typed trigger, or above it when there's no room below) in the
//   page or the dialog around the box, so no scrolling box clips it; in a small window (速记小窗) it takes the roomier
//   side and scrolls inside it, never over the line being written.
// - A right-click opens MdMenu at the pointer: the flavor's formats (applied to the selection, or its lines) and
//   the two icon libraries (an icon goes in at the caret). `:pm-<key>:` is drawn as its icon (inlineIcon.ts).
// - A caret-aware flavor is told the caret's line and selection and drawn again whenever that line changes (not
//   while the mouse is down or an IME composes); moves within the line go to its `onCaret` (classes only), so only the
//   marks of what the caret is in show.
// - What ⌘B, ⌫ at a marker, Tab, a drag and an address pasted over words write is worked out on the text (edits.ts).
// - Words dragged within the box move (⌥: a copy), one step, and stand selected where they fell; from another box or app they
//   are copied, the caret behind them. Nothing here is left to the browser, so the bar where they would fall is ours too.
// - Marks not shown are never left behind: ⌘A, ⌘← / ⌘→, a click beyond a line's words and a selection that has a construct's
//   other mark in it reach past them (`edge`, pastMarks). A caret set here is scrolled to (`reveal`).
// - Ordered lists: every edit (↩, Tab / ⇧Tab, typing, joining, the right-click list) renumbers the lists it touched, in the
//   same ⌘Z step (lists.ts, one implementation for every flavor with `line`).
import {
  forwardRef,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useReducer,
  useRef,
  useState,
  type ClipboardEvent,
  type CompositionEvent,
  type CSSProperties,
  type DragEvent,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import { backwards, besideIcon, dropAt, groupsNow, lineStart, lineStartsOf, paint, pastMarks, picksAll, placeRect, reveal, select, selectionIn, serialize, pointAt } from "./editable";
import { backEdit, carried, dropEdit, indentEdit, markEdit, type Edit, type Pairs } from "./edits";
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
  /** Where a mark's pairs stand in a line (edits.ts): ⌘B and its like take off what is so already. */
  pairs: Pairs;
  /** The place is in code: its `- ` and `> ` are letters. */
  code?: (text: string, pos: number) => boolean;
  /** An address pasted over the words picked: what is written; null: it is pasted as any text. */
  link?: (text: string, sel: [number, number], pasted: string) => Edit | null;
  /** What starts a line as a heading, list item or quote: a `line` format takes its place. */
  linePrefix?: RegExp;
};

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
  /** Replace [start, end) with `text` and put the selection at `sel` (one ⌘Z step). */
  edit: (start: number, end: number, text: string, sel: [number, number]) => void;
  /** A format (as the right-click list has them) on the current selection. */
  applyFormat: (f: Exclude<Format, "-">) => void;
  text: () => string;
  select: (start: number, end?: number) => void;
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
    /** Where a caret goes when the box is focused without one: "end" (default), "start" or a place in the text. */
    focusAt?: "start" | "end" | number;
    className?: string;
    style?: CSSProperties;
    /** The editable element, for callers that need it (a drop target). */
    boxRef?: RefObject<HTMLDivElement | null>;
  }
>(function LiveText(props, handle) {
  const own = useRef<HTMLDivElement>(null);
  const ref = props.boxRef ?? own;
  const start = (v: string): [number, number] => {
    const at = props.focusAt === "start" ? 0 : typeof props.focusAt === "number" ? Math.min(props.focusAt, v.length) : v.length;
    return [at, at];
  };
  const doc = useRef<Snap>({ text: props.value, sel: start(props.value) });
  const [history] = useState(() => new History());
  const composing = useRef(false);
  /** The box shows text not read back yet (an IME composed it). */
  const dirty = useRef(false);
  /** Waiting for the frame after an IME ended to read its text: calls that off. */
  const settling = useRef<(() => void) | null>(null);
  /** An IME at work: the text and selection when it began, and what it has committed since (compositionend's data). */
  const ime = useRef<{ base: Snap; committed: string; dropped?: boolean } | null>(null);
  /** What the box shows: the text, each line's HTML and where each line starts. */
  const drawn = useRef<{ text: string; html: string[]; starts: number[] }>({ text: "", html: [], starts: [0] });
  const pending = useRef<number | null>(null);
  const pressing = useRef(false);
  const [caret, setCaret] = useState(0);
  const [focused, setFocused] = useState(false);
  const [active, setActive] = useState(0);
  const [, again] = useState(0);
  /** Where the word begins that is being typed (the list is for it), and the one Esc put the list away for. */
  const word = useRef<number | null>(null);
  const [dismissed, setDismissed] = useState<number | null>(null);
  const [, redo] = useReducer((n: number) => n + 1, 0);
  const hint = useRef<HTMLDivElement>(null);
  /** Where a key or a click meant the edge of a line's words, not a place in them. */
  const edge = useRef<"start" | "end" | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; sel: [number, number] } | null>(null);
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
    const back = focused && backwards();
    const replaced = paint(el, drawn.current.html, html);
    drawn.current.html = html;
    if (!sel || !focused) return;
    const now = window.getSelection();
    const at = replaced || now?.anchorNode === el || now?.focusNode === el ? null : selectionIn(el, starts);
    if (!at || at[0] !== sel[0] || at[1] !== sel[1]) select(el, sel[0], sel[1], starts, back);
  };
  /** The caret in view (after an edit, ⌘Z or a place set here). */
  const show = () => ref.current && document.activeElement === ref.current && !dirty.current && reveal(ref.current, doc.current.sel[1], known());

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
    show();
    if (hint.current) hint.current.style.visibility = "";
    setCaret(sel[0]);
    setActive(0);
    word.current = sel[0] === sel[1] ? (props.suggest?.at(text, sel[0])?.start ?? null) : null;
    setDismissed((d) => (d !== null && d === word.current && text[d] === before.text[d] ? d : null));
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
    show();
    word.current = null;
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
    settling.current?.(); // (read now: not once more in the next frame, what is typed until then is read as typed)
    dirty.current = false;
    const text = serialize(el);
    const m = ime.current;
    ime.current = null;
    if (m?.dropped && !m.committed) {
      // cancelled before anything was committed: as it was, what was selected (and typed over) too
      history.keyCancel();
      if (hint.current) hint.current.style.visibility = "";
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
    if (hint.current) hint.current.style.visibility = "hidden"; // (what is being composed stands where the placeholder does)
  };
  const onCompositionEnd = (e: CompositionEvent<HTMLDivElement>) => {
    if (ime.current && !ime.current.dropped) ime.current.committed += e.data ?? "";
    composing.current = false;
    dirty.current = true;
    if (settling.current) return;
    const go = () => {
      settling.current?.();
      if (!composing.current) sync();
    };
    const frame = requestAnimationFrame(go);
    const later = window.setTimeout(go, 120);
    settling.current = () => {
      cancelAnimationFrame(frame);
      window.clearTimeout(later);
      settling.current = null;
    };
  };

  // first draw; a value set from outside (cleared after 记下, another note / work) starts afresh
  useLayoutEffect(() => {
    if (props.value === doc.current.text && ref.current?.childNodes.length) return;
    if (!doc.current.text !== !props.value) again((n) => n + 1); // (the placeholder comes or goes with it)
    doc.current = { text: props.value, sel: start(props.value) };
    history.clear();
    word.current = null;
    // what an IME left of the old text goes with it; what it is composing now is written in the new one when it ends
    settling.current?.();
    dirty.current = composing.current;
    ime.current = composing.current ? { base: { ...doc.current }, committed: "" } : null;
    if (composing.current) history.keyStart();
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
      // not in it yet: where it was left (at first `focusAt`), not the start, where the browser puts it
      const at = selectionIn(el, known()) ? null : doc.current.sel;
      el.focus();
      if (at && !dirty.current) select(el, at[0], at[1], known());
      show();
    },
    insertLines,
    selection: () => (flush(), doc.current.sel),
    edit: (from, to, text, sel) => replace(from, to, text, sel),
    applyFormat: (f) => (flush(), format(f, (ref.current && selectionIn(ref.current, known())) ?? doc.current.sel)),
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
      show();
    },
  }));

  useEffect(() => {
    const el = ref.current;
    if (props.autoFocus && el) {
      el.focus();
      const [at] = start(doc.current.text);
      select(el, at, at, known());
      reveal(el, at, known());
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
      let s = selectionIn(el, known());
      if (!s) return;
      const st = known();
      const was = s;
      const back = backwards();
      if (!pressing.current && st) {
        s = whole(el, s, st);
        edge.current = null;
      }
      if (s[0] !== doc.current.sel[0] || s[1] !== doc.current.sel[1]) history.moved();
      doc.current.sel = s;
      setCaret(s[0]);
      if (word.current !== null && (s[0] !== s[1] || props.suggest?.at(doc.current.text, s[0])?.start !== word.current)) {
        word.current = null;
        redo(); // (the list goes, though the caret's place may be the same: ⇧→)
      }
      if (pressing.current) return;
      const line = lineOf(doc.current.text, s[0]);
      // (first, so that a line it leaves or comes to keeps its nodes when drawn again: the caret its column, a selection its side)
      if (props.flavor.onCaret && st) for (const i of props.flavor.onCaret(el, s, st)) drawn.current.html[i] = groupsNow(el.children[i], drawn.current.html[i] ?? "");
      const p = pending.current;
      if ((props.flavor.caretAware && line !== drawnLine.current) || (p !== null && (s[0] !== s[1] || line !== p))) redraw.current(s, false);
      // (last: WebKit takes no place in a mark that doesn't show yet)
      if (s !== was && (s[0] !== was[0] || s[1] !== was[1])) select(el, s[0], s[1], st, back);
      besideIcon(el);
    };
    /** `s` with the marks that go with it and don't show: all of them for everything picked, a construct's other mark when one
     *  is in it, those between the caret and the edge it was meant to go to. */
    const whole = (el: HTMLElement, s: [number, number], st: number[]): [number, number] => {
      const text = doc.current.text;
      if (s[0] !== s[1]) {
        if (picksAll(el)) return [0, text.length];
        const b = pastMarks(el, s[1], true, st, (a) => a >= s[0]);
        return [pastMarks(el, s[0], false, st, (_, x) => x <= b), b];
      }
      if (!edge.current) return s;
      const end = edge.current === "end";
      const to = pastMarks(el, s[0], end, st, () => true);
      return to === text.length || to === 0 || text[end ? to : to - 1] === "\n" ? [to, to] : s;
    };
    const up = (e: PointerEvent) => {
      if (!pressing.current) return;
      pressing.current = false;
      // a click beyond a line's words means its end
      const at = window.getSelection();
      const r = at?.rangeCount && at.isCollapsed ? at.getRangeAt(0).getClientRects()[0] : null;
      edge.current = r && e.clientX > r.right && e.clientY >= r.top && e.clientY <= r.bottom ? "end" : null;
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
  const items = typing && typing.start === word.current && dismissed !== typing.start ? props.suggest!.items(typing.query) : [];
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

  const head = (l: string) => props.flavor.linePrefix?.exec(l)?.[0].length ?? 0;
  const marks = () => (props.flavor.formats ?? []).flatMap((f) => (f !== "-" && "wrap" in f ? [f.wrap] : []));
  /** What edits.ts worked out; one that only moves the caret isn't a step of ⌘Z. */
  const put = (e: Edit | null) => {
    const el = ref.current;
    if (!e || !el) return;
    if (e.from !== e.to || e.text) return replace(e.from, e.to, e.text, e.sel);
    history.moved();
    doc.current.sel = e.sel;
    select(el, e.sel[0], e.sel[1], known());
  };

  const wrap = (mark: string, at?: [number, number]) => {
    flush();
    const v = doc.current.text;
    const [s, e] = at ?? selectionIn(ref.current!, known()) ?? doc.current.sel;
    put(markEdit(v, [s, e], mark, props.flavor.pairs, marks(), head));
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
      // the caret stays with its letter (behind the marker at least), after several lines it is at their end
      const at = lines.length > 1 || s !== e ? ls + out.length : ls + out.length - Math.min(le - s, off ? out.length : out.length - head(out));
      return replace(ls, le, out, [at, at]);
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
        setDismissed(typing!.start);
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
    edge.current = null;
    const w = e.metaKey && !e.altKey ? props.flavor.wraps?.find((x) => x.key === k && !!x.shift === e.shiftKey) : undefined;
    if (w) {
      e.preventDefault();
      wrap(w.mark);
      return;
    }
    const v = doc.current.text;
    const [s, end] = reached(selectionIn(e.currentTarget, known()) ?? doc.current.sel);
    const ls = lineStart(v, s);
    const le = v.indexOf("\n", ls) < 0 ? v.length : v.indexOf("\n", ls);
    const inCode = !!props.flavor.code?.(v, s); // (there `- ` and `> ` are letters)
    const li = inCode ? null : (props.flavor.line?.(v.slice(ls, le)) ?? null);
    if (e.key === "Enter" && !e.metaKey) {
      e.preventDefault();
      if (li && s === end && !e.shiftKey && s - ls >= head(v.slice(ls, le))) {
        if (!li.empty) replace(s, s, `\n${li.next}`);
        else if (li.kind === "list" && li.indent >= 2) replace(ls, ls + 2, "", [s - 2, s - 2]); // an empty nested item: one level up
        else replace(ls, le, ""); // empty: the list / quote ends
      } else replace(s, end, "\n");
      return;
    }
    if (e.key === "Tab" && !e.altKey && !e.ctrlKey && !e.metaKey && props.flavor.line && !inCode) {
      const t = indentEdit(v, [s, end], e.shiftKey, (l) => {
        const x = props.flavor.line!(l);
        return x?.kind === "list" ? x.indent : null;
      });
      if (t) {
        e.preventDefault();
        if (t.text !== v.slice(t.from, t.to)) replace(t.from, t.to, t.text, t.sel);
        return;
      }
    }
    if (e.key === "Home" || e.key === "End" || (e.metaKey && !e.altKey && (e.key === "ArrowLeft" || e.key === "ArrowRight")) || (e.ctrlKey && (k === "a" || k === "e"))) edge.current = e.key === "Home" || e.key === "ArrowLeft" || k === "a" ? "start" : "end";
    if (e.key === "ArrowRight" || e.key === "Delete" || (e.ctrlKey && (k === "f" || k === "d"))) if (s === end || e.shiftKey) besideIcon(ref.current!, true, e.shiftKey);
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
        const text = (e.dataTransfer?.getData("text/plain") ?? e.data ?? "").replace(/\r\n?/g, "\n");
        const link = s !== end && e.inputType === "insertFromPaste" ? props.flavor.link?.(doc.current.text, [s, end], text) : null;
        if (link) put(link);
        else replace(s, end, text);
        break;
      }
      case "insertText":
      case "deleteContentForward":
      case "deleteWordBackward":
      case "deleteWordForward":
      case "deleteSoftLineBackward":
      case "deleteSoftLineForward":
      case "deleteContentBackward": {
        const f = props.flavor;
        if (dirty.current || settling.current || (e.inputType === "insertText" && e.data === null)) break;
        const [s, end] = reached(selectionIn(el, known()) ?? doc.current.sel);
        if (s !== end) {
          // over what is picked: on the text (the browser leaves the marks at its ends that don't show)
          e.preventDefault();
          const v = doc.current.text;
          const data = e.inputType === "insertText" ? e.data! : "";
          commit(v.slice(0, s) + data + v.slice(end), [s + data.length, s + data.length], "type");
          break;
        }
        if (e.inputType !== "deleteContentBackward" || !f.line || f.code?.(doc.current.text, s)) break;
        const b = backEdit(doc.current.text, s, f.line, head, f.pairs, marks());
        if (!b) break;
        e.preventDefault();
        put(b);
        break;
      }
      case "deleteByDrag":
        e.preventDefault(); // dropped in another box: a copy (within this one: `onDrop`)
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
   * is picked (⌘A; its ends leave out what can't be picked: a drawn icon). */
  const reached = (sel: [number, number]): [number, number] => (sel[0] !== sel[1] && ref.current && picksAll(ref.current) ? [0, doc.current.text.length] : sel);

  const copy = (e: ClipboardEvent<HTMLDivElement>, cut: boolean) => {
    flush();
    const [s, end] = reached(selectionIn(e.currentTarget, known()) ?? [0, 0]);
    if (s === end) return;
    e.preventDefault();
    e.clipboardData.setData("text/plain", doc.current.text.slice(s, end));
    if (cut) replace(s, end, "");
  };

  // ---------- words dragged ----------

  /** What is being dragged out of the box, good while its text is the same. */
  const dragged = useRef<{ text: string; sel: [number, number]; words: string } | null>(null);
  const bar = useRef<HTMLDivElement>(null);
  const noBar = () => bar.current && (bar.current.style.display = "none");
  const onDragStart = (e: DragEvent<HTMLDivElement>) => {
    pressing.current = false; // (no pointerup comes)
    if (composing.current) return e.preventDefault();
    flush();
    const sel = reached(selectionIn(e.currentTarget, known()) ?? [0, 0]);
    if (props.readOnly || sel[0] === sel[1]) return;
    const text = doc.current.text;
    const words = carried(text, sel, props.flavor.pairs, marks(), props.flavor.code);
    dragged.current = { text, sel, words };
    e.dataTransfer.clearData(); // (what the page shows, its fonts and colours)
    e.dataTransfer.setData("text/plain", words);
    e.dataTransfer.effectAllowed = "copyMove";
  };
  useEffect(() => {
    const end = () => ((dragged.current = null), noBar());
    window.addEventListener("dragend", end);
    return () => window.removeEventListener("dragend", end);
  }, []);
  /** Words (files are attachments/target.ts's). */
  const takes = (e: DragEvent) => !props.readOnly && !e.dataTransfer.types.includes("Files") && (!!dragged.current || ["text/plain", "text/uri-list"].some((t) => e.dataTransfer.types.includes(t)));
  /** ⌥ is held: the system then allows a copy only (the page isn't always told of the key). */
  const copies = (e: DragEvent) => !dragged.current || e.altKey || e.dataTransfer.effectAllowed === "copy";
  const onDragOver = (e: DragEvent<HTMLDivElement>) => {
    if (!takes(e)) return;
    e.preventDefault();
    const only = e.dataTransfer.effectAllowed;
    e.dataTransfer.dropEffect = only === "link" || only === "move" ? only : copies(e) ? "copy" : "move";
    const el = e.currentTarget;
    const at = composing.current || dirty.current ? null : dropAt(el, e.clientX, e.clientY, known());
    if (!bar.current || at === null) return;
    const r = placeRect(el, at, known());
    const box = el.parentElement!.getBoundingClientRect();
    Object.assign(bar.current.style, { display: "", left: `${r.left - box.left - 1}px`, top: `${r.top - box.top}px`, height: `${r.bottom - r.top}px` });
  };
  const onDrop = (e: DragEvent<HTMLDivElement>) => {
    const copy = copies(e);
    const taken = takes(e);
    const d = dragged.current;
    dragged.current = null;
    noBar();
    if (!taken) return;
    e.preventDefault();
    if (composing.current) return;
    flush();
    const el = e.currentTarget;
    const to = dropAt(el, e.clientX, e.clientY, known());
    const v = doc.current.text;
    const mine = d?.text === v ? d : null;
    const words = mine ? "" : (e.dataTransfer.getData("text/plain") || e.dataTransfer.getData("text/uri-list")).replace(/\r\n?/g, "\n");
    const edit = mine ? dropEdit(v, mine.sel, to, mine.words, copy) : words ? { from: to, to, text: words, sel: [to + words.length, to + words.length] as [number, number] } : null;
    if (!edit) return;
    el.focus();
    edge.current = null;
    history.moved();
    doc.current.sel = mine ? mine.sel : [to, to]; // (⌘Z: what was picked is again)
    put(edit);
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
          word.current = null; // (coming back isn't typing)
          flush();
          if (props.flavor.caretAware && drawnLine.current !== null) draw(undefined, false);
        }}
        onPointerDown={() => ((pressing.current = true), (dragged.current = null))}
        onDragStart={onDragStart}
        onDragOver={onDragOver}
        onDragLeave={noBar}
        onDrop={onDrop}
        onContextMenu={(e) => {
          if (props.readOnly) return;
          e.preventDefault();
          pressing.current = false;
          flush();
          const sel = selectionIn(e.currentTarget, known()) ?? doc.current.sel;
          setMenu({ x: e.clientX, y: e.clientY, sel });
        }}
        style={props.style}
        className={`block w-full leading-relaxed break-words whitespace-pre-wrap outline-none ${props.className ?? ""}`}
      />
      <div ref={bar} className="pointer-events-none absolute w-0.5 bg-[var(--color-pen)]" style={{ display: "none" }} />
      {!value && props.placeholder && <div ref={hint} className="pointer-events-none absolute top-0 left-0 leading-relaxed text-muted-foreground">{props.placeholder}</div>}
      {menu && (
        <MdMenu
          x={menu.x}
          y={menu.y}
          formats={props.flavor.formats ?? []}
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
