// Undo / redo history for LiveText, finer than Bear's on purpose; native/editor/Sources/Document/History.swift has the same rules, change both.
// Pure logic (no React / DOM); tested in dev/edlab.ts (check `undo`).
// Any of these breaks the current run so the next edit starts a new undo step:
// 1. Line break (`\n` inserted) breaks before and after; sentence-ending punctuation (`。！？!?` or `. ` when the space
//    is written) stays in the current run and closes it after.
// 2. Pause >= 2s from the previous write to the next key press (`keyStart`, called at compositionstart for IME so
//    composing time does not count as a pause).
// 3. Switching between inserting and deleting (typing over a selection counts as inserting).
// 4. The user moved the caret or selection (`moved()`, or `before.sel` differs from the previous write's `after.sel`).
// 5. Atomic edits (`"break"`): paste, drop, format, intercept, edit / replaceRange / insertLines, suggest pick.
// 6. The run reaches 20 visible characters (`Intl.Segmenter` graphemes; deleted count for deletes), closing after that
//    edit so one IME commit is never split (e.g. 19 + 2 = 21 in one step).
// Undo / redo restore selection and close the current run; a no-op edit keeps `future` intact.

export type Snap = { text: string; sel: [number, number] };
export type EditHow = "type" | "ime" | "break";

export const HISTORY_LIMIT = 1000;
const PAUSE_MS = 2000;
const RUN_LIMIT = 20;
const SENTENCE_END = /[。！？!?]$/;
const GRAPHEME = new Intl.Segmenter(undefined, { granularity: "grapheme" });

function graphemes(s: string): number {
  let n = 0;
  for (const _ of GRAPHEME.segment(s)) n++;
  return n;
}

/** The replaced / inserted span from `before` to `after`, guided by selections when possible. */
function editSpan(before: Snap, after: Snap): { start: number; removed: string; inserted: string; end: number } {
  const [b0, b1] = before.sel;
  const [a0, a1] = after.sel;
  if (a0 === a1) {
    if (a0 >= b0 && before.text.slice(0, b0) === after.text.slice(0, b0) && before.text.slice(b1) === after.text.slice(a0)) {
      return { start: b0, removed: before.text.slice(b0, b1), inserted: after.text.slice(b0, a0), end: a0 };
    }
    if (b0 === b1 && a0 < b0 && before.text.slice(0, a0) === after.text.slice(0, a0) && before.text.slice(b0) === after.text.slice(a0)) {
      return { start: a0, removed: before.text.slice(a0, b0), inserted: "", end: a0 };
    }
    if (b0 === b1 && a0 === b0 && after.text.length < before.text.length) {
      const del = before.text.length - after.text.length;
      if (before.text.slice(0, a0) === after.text.slice(0, a0) && before.text.slice(a0 + del) === after.text.slice(a0)) {
        return { start: a0, removed: before.text.slice(a0, a0 + del), inserted: "", end: a0 };
      }
    }
  }
  const a = before.text;
  const b = after.text;
  const lim = Math.min(a.length, b.length);
  let p = 0;
  while (p < lim && a.charCodeAt(p) === b.charCodeAt(p)) p++;
  let q = 0;
  while (q < lim - p && a.charCodeAt(a.length - 1 - q) === b.charCodeAt(b.length - 1 - q)) q++;
  return { start: p, removed: a.slice(p, a.length - q), inserted: b.slice(p, b.length - q), end: b.length - q };
}

function endsSentence(inserted: string, text: string, end: number): boolean {
  if (!inserted) return false;
  if (SENTENCE_END.test(inserted)) return true;
  return inserted.endsWith(" ") && end >= 2 && text[end - 2] === ".";
}

type Run = {
  kind: "insert" | "delete";
  count: number;
  lastAt: number;
  lastSel: [number, number];
};

export class History {
  private past: Snap[] = [];
  private future: Snap[] = [];
  private run: Run | null = null;
  private pendingAt: number | null = null;
  private clock: () => number;
  private limit: number;

  constructor(clock: () => number = Date.now, limit: number = HISTORY_LIMIT) {
    this.clock = clock;
    this.limit = limit;
  }

  /** Timestamp when a key press or IME composition began (pause is measured to this moment). */
  keyStart(at: number = this.clock()): void {
    this.pendingAt = at;
  }

  /** Drop a pending key / composition start that produced no edit (e.g. cancelled IME). */
  keyCancel(): void {
    this.pendingAt = null;
  }

  /** Caret or selection was moved by the user or caller: close the current run. */
  moved(): void {
    this.run = null;
  }

  /** Record an edit from `before` to `after` (`raw`: pre-renumber state when list renumbering also ran). */
  record(before: Snap, after: Snap, how: EditHow, at: number = this.clock(), raw?: Snap): void {
    const startedAt = this.pendingAt ?? at;
    this.pendingAt = null;
    if (before.text === after.text) return;
    this.future = [];
    const span = editSpan(before, raw ?? after);
    if (how === "break" || span.inserted.includes("\n")) {
      this.push(before);
      this.run = null;
      return;
    }
    const kind: "insert" | "delete" = span.inserted.length > 0 ? "insert" : "delete";
    const step = graphemes(kind === "insert" ? span.inserted : span.removed);
    const r = this.run;
    const samePlace =
      r !== null &&
      before.sel[0] === r.lastSel[0] &&
      before.sel[1] === r.lastSel[1] &&
      (kind === "insert"
        ? span.start === r.lastSel[0] && span.start + span.removed.length === r.lastSel[1]
        : span.start === r.lastSel[0] || span.start + span.removed.length === r.lastSel[0]);
    const cont = r !== null && r.kind === kind && samePlace && startedAt - r.lastAt < PAUSE_MS;
    if (!cont) this.push(before);
    const count = (cont ? r.count : 0) + step;
    const rawText = (raw ?? after).text;
    const close = count >= RUN_LIMIT || (kind === "insert" && endsSentence(span.inserted, rawText, span.end));
    this.run = close ? null : { kind, count, lastAt: at, lastSel: [after.sel[0], after.sel[1]] };
  }

  undo(now: Snap): Snap | null {
    const snap = this.past.pop();
    if (!snap) return null;
    this.future.push({ text: now.text, sel: [now.sel[0], now.sel[1]] });
    this.run = null;
    this.pendingAt = null;
    return snap;
  }

  redo(now: Snap): Snap | null {
    const snap = this.future.pop();
    if (!snap) return null;
    this.push(now);
    this.run = null;
    this.pendingAt = null;
    return snap;
  }

  clear(): void {
    this.past = [];
    this.future = [];
    this.run = null;
    this.pendingAt = null;
  }

  get canUndo(): boolean {
    return this.past.length > 0;
  }

  get canRedo(): boolean {
    return this.future.length > 0;
  }

  private push(snap: Snap): void {
    this.past.push({ text: snap.text, sel: [snap.sel[0], snap.sel[1]] });
    if (this.past.length > this.limit) this.past.shift();
  }
}
