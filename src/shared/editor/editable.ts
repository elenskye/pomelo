// A plain-text editable box drawn one block (div) per line: the text is the model, the DOM is redrawn
// from it after each change and the selection put back by offsets in the text. Non-text bits inside a
// line (an image shown under it) count for nothing; so does anything marked `data-pv` (a rendered preview: a
// formula, a diagram, a checkbox drawn in place of its source), text and all. Used by LiveText (the shared editor)
// and Seeker's points.
// Offsets are found line by line without cloning: `starts` (each line's offset in the text, when the caller knows the
// box shows that text) skips counting the lines above; without it they are read from the DOM.

const isPv = (n: Node) => n.nodeType === Node.ELEMENT_NODE && (n as Element).hasAttribute("data-pv");

/** A `<br>` is a line break only with something to write in after it. Ending its block, or with nothing but fixed bits
 * (contenteditable=false) after it, it is the browser's placeholder for a place just emptied: WebKit leaves one where the
 * last words of a table row's last cell were, before the row's closing pipe (read as a break, the row split in two). */
function breaks(br: Node): boolean {
  for (let s = br.nextSibling; s; s = s.nextSibling) {
    if (s.nodeType === Node.TEXT_NODE ? s.textContent : s.nodeType !== Node.ELEMENT_NODE || (s as Element).getAttribute("contenteditable") !== "false") return true;
  }
  return false;
}

/** The text inside one block (or any node), `<br>` ending it being only its placeholder. */
function inline(n: Node): string {
  if (n.nodeType === Node.TEXT_NODE) return n.textContent ?? "";
  if (n.nodeName === "BR") return breaks(n) ? "\n" : "";
  if (isPv(n)) return "";
  let s = "";
  for (let c = n.firstChild; c; c = c.nextSibling) s += inline(c);
  return s;
}

/** The text of a box (or a cloned piece of it): blocks are lines; a `<br>` ending a block is only
 * its placeholder. */
export function serialize(root: Node): string {
  const lines: string[] = [];
  let cur: string | null = null;
  for (const n of Array.from(root.childNodes)) {
    if (isPv(n)) continue;
    if (n.nodeName === "DIV" || n.nodeName === "P") {
      if (cur !== null) lines.push(cur);
      cur = null;
      lines.push(inline(n));
    } else {
      cur = (cur ?? "") + inline(n);
    }
  }
  if (cur !== null) lines.push(cur);
  return lines.join("\n");
}

/** The selection takes in every place the caret can be in the box (⌘A): before its start and after its end there is only
 * what can't be picked (source not shown, drawn bits, fixed units), so it means the whole text, more than its ends say. */
export function picksAll(root: HTMLElement): boolean {
  const sel = window.getSelection();
  if (!sel || !sel.rangeCount || sel.isCollapsed) return false;
  const r = sel.getRangeAt(0);
  if (!root.contains(r.startContainer) || !root.contains(r.endContainer)) return false;
  // where a place of the caret's is (shown text to write in, an empty line's <br>) against the selection: -1 before, 1 after
  const side = (n: Node, end: boolean): number => {
    const p = n.parentElement;
    if (!p || (n.nodeType === Node.TEXT_NODE ? !n.textContent : n.nodeName !== "BR")) return 0;
    if (p.closest('[contenteditable="false"]') || !p.getClientRects().length) return 0;
    return n.nodeType === Node.TEXT_NODE ? r.comparePoint(n, end ? (n.textContent ?? "").length : 0) : r.comparePoint(p, Array.prototype.indexOf.call(p.childNodes, n));
  };
  const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
  for (let n = w.nextNode(); n && r.comparePoint(n, 0) < 0; n = w.nextNode()) if (side(n, false) < 0) return false;
  w.currentNode = root;
  while (w.lastChild());
  for (let n: Node | null = w.currentNode; n && n !== root && r.comparePoint(n, n.nodeType === Node.TEXT_NODE ? (n.textContent ?? "").length : n.childNodes.length) > 0; n = w.previousNode()) if (side(n, true) > 0) return false;
  return true;
}

/** Every top-level node is a line (a div) or a rendered bit: lines and text lines match one to one. */
function lined(root: HTMLElement): boolean {
  for (let c = root.firstChild; c; c = c.nextSibling) if (c.nodeName !== "DIV" && !isPv(c)) return false;
  return true;
}

/** Each line's offset in a text. */
export function lineStartsOf(text: string): number[] {
  const out = [0];
  for (let i = text.indexOf("\n"); i >= 0; i = text.indexOf("\n", i + 1)) out.push(i + 1);
  return out;
}

/** Offset in the text of a DOM position inside `root`. */
export function offsetOf(root: HTMLElement, node: Node, offset: number, starts?: number[]): number {
  if (lined(root)) {
    // the line holding the position, and where it starts
    let line: Node | null = node;
    if (node === root) {
      line = root.childNodes[offset] ?? null;
      if (!line) return serialize(root).length;
    } else while (line && line.parentNode !== root) line = line.parentNode;
    if (line && !isPv(line)) {
      let index = 0;
      let before = 0;
      for (let c = root.firstChild; c && c !== line; c = c.nextSibling) {
        if (isPv(c)) continue;
        if (!starts) before += inline(c).length + 1;
        index++;
      }
      if (starts) before = starts[index] ?? before;
      if (node === root) return before;
      const r = document.createRange();
      r.setStart(line, 0);
      r.setEnd(node, offset);
      return before + inline(r.cloneContents()).length;
    }
  }
  if (node === root) {
    const kids = Array.from(root.childNodes);
    if (offset >= kids.length) return serialize(root).length;
    const before = document.createDocumentFragment();
    kids.slice(0, offset).forEach((k) => before.appendChild(k.cloneNode(true)));
    return offset === 0 ? 0 : serialize(before).length + 1;
  }
  const r = document.createRange();
  r.setStart(root, 0);
  r.setEnd(node, offset);
  return serialize(r.cloneContents()).length;
}

export function selectionIn(root: HTMLElement, starts?: number[]): [number, number] | null {
  const sel = window.getSelection();
  if (!sel || sel.rangeCount === 0 || !root.contains(sel.anchorNode) || !root.contains(sel.focusNode)) return null;
  const a = offsetOf(root, sel.anchorNode!, sel.anchorOffset, starts);
  const f = sel.focusNode === sel.anchorNode && sel.focusOffset === sel.anchorOffset ? a : offsetOf(root, sel.focusNode!, sel.focusOffset, starts);
  return [Math.min(a, f), Math.max(a, f)];
}

/** The DOM position of a text offset (in a box drawn one block per line). */
export function pointAt(root: HTMLElement, pos: number, starts?: number[]): [Node, number] {
  const lines = Array.from(root.children).filter((l) => !l.hasAttribute("data-pv"));
  let p = pos;
  let k = 0;
  if (starts && starts.length === lines.length) {
    // the line by its start (binary search), then only that line is walked
    let lo = 0;
    let hi = starts.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (starts[mid] <= pos) lo = mid;
      else hi = mid - 1;
    }
    k = lo;
    p = pos - starts[lo];
  }
  for (; k < lines.length; k++) {
    const line = lines[k];
    const len = inline(line).length;
    if (p <= len) {
      const walker = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);
      let t: Node | null;
      let last: Node | null = null;
      while ((t = walker.nextNode())) {
        if (t.parentElement?.closest("[data-pv]")) continue;
        const n = t.textContent?.length ?? 0;
        // a unit the caret can't enter (an icon keeping its source inside): before it or after it
        const unit = t.parentElement?.closest<HTMLElement>('[contenteditable="false"]');
        if (unit && line.contains(unit)) {
          if (p <= n) return [unit.parentNode!, Array.prototype.indexOf.call(unit.parentNode!.childNodes, unit) + (p === 0 ? 0 : 1)];
          p -= n;
          last = t;
          continue;
        }
        if (p <= n) return [t, p];
        p -= n;
        last = t;
      }
      const unit = last?.parentElement?.closest<HTMLElement>('[contenteditable="false"]');
      if (unit && line.contains(unit)) return [unit.parentNode!, Array.prototype.indexOf.call(unit.parentNode!.childNodes, unit) + 1];
      return last ? [last, last.textContent?.length ?? 0] : [line, 0];
    }
    p -= len + 1;
  }
  return [root, root.childNodes.length];
}

/** `back`: picked from its end to its start (⇧ and an arrow go on moving that side). */
export function select(root: HTMLElement, start: number, end = start, starts?: number[], back = false) {
  const sel = window.getSelection();
  if (!sel) return;
  const [an, ao] = pointAt(root, start, starts);
  const [fn, fo] = end === start ? [an, ao] : pointAt(root, end, starts);
  if (back) sel.setBaseAndExtent(fn, fo, an, ao);
  else sel.setBaseAndExtent(an, ao, fn, fo);
}

/** The selection was made from its end to its start. */
export function backwards(): boolean {
  const sel = window.getSelection();
  if (!sel || !sel.rangeCount || sel.isCollapsed) return false;
  const r = sel.getRangeAt(0);
  return sel.focusNode === r.startContainer && sel.focusOffset === r.startOffset;
}

/** The caret right behind a drawn icon that has the thing of no width after it (inlineIcon.ts `roomAfter`): only the near side
 * of that is a place. `on`: to its far side, for a key that goes on from there (`grow`: with ⇧); else back to the near one. */
export function besideIcon(root: HTMLElement, on = false, grow = false) {
  const sel = window.getSelection();
  const n = sel?.focusNode;
  if (!sel || !n || n.nodeType !== Node.ELEMENT_NODE || !root.contains(n) || (!on && !sel.isCollapsed)) return;
  const at = sel.focusOffset;
  const room = n.childNodes[on ? at : at - 1];
  if (!room || !isPv(room) || !(room.previousSibling as Element | null)?.classList?.contains("md-ico")) return;
  if (grow) sel.extend(n, at + 1);
  else sel.collapse(n, on ? at + 1 : at - 1);
}

/** `pos` moved past the marks not shown right there: the closing ones after it (`fwd`), else the opening ones before it. Each
 * is stepped over only if `ok` says so of its construct [a, b] (offsets in the text). */
export function pastMarks(root: HTMLElement, pos: number, fwd: boolean, starts: number[], ok: (a: number, b: number) => boolean): number {
  const [node] = pointAt(root, pos, starts);
  let line: Node | null = node;
  while (line && line.parentNode !== root) line = line.parentNode;
  if (!line) return pos;
  const groups = [...(line as Element).querySelectorAll<HTMLElement>(".fx:not(.on)")];
  for (let more = true; more; ) {
    more = false;
    for (const g of fwd ? groups : [...groups].reverse()) {
      const m = (fwd ? g.lastElementChild : g.firstElementChild) as HTMLElement | null;
      if (!m?.classList.contains("md-mark")) continue;
      const [a, b] = [offsetOf(root, g, 0, starts), offsetOf(root, g, g.childNodes.length, starts)];
      const n = m.textContent!.length;
      if ((fwd ? pos === b - n : pos === a + n) && ok(a, b)) {
        pos = fwd ? b : a;
        more = true;
      }
    }
  }
  return pos;
}

/** Where a caret at `pos` stands. */
export function placeRect(root: HTMLElement, pos: number, starts?: number[]): { left: number; top: number; bottom: number } {
  const [node, offset] = pointAt(root, pos, starts);
  const r = document.createRange();
  r.setStart(node, offset);
  const c = r.getClientRects()[0];
  if (c) return c;
  // (an empty line, a place beside an icon have no rect of their own: the line's, at what is before the place)
  let line: Node | null = node;
  while (line && line.parentNode !== root && line !== root) line = line.parentNode;
  const own = (line instanceof HTMLElement ? line : root).getBoundingClientRect();
  const before = node.nodeType === Node.ELEMENT_NODE && offset > 0 ? node.childNodes[offset - 1] : null;
  const near = before instanceof Element ? before.getBoundingClientRect() : null;
  return { left: near?.width ? near.right : own.left, top: near?.height ? near.top : own.top, bottom: near?.height ? near.bottom : Math.min(own.bottom, own.top + 32) };
}

/** The place in the text at a point of the window: beside a drawn unit, not in it; at a line's edge outside the marks not shown. */
export function dropAt(root: HTMLElement, x: number, y: number, starts?: number[]): number {
  const text = serialize(root);
  const r = document.caretRangeFromPoint(x, y);
  const n = r?.startContainer;
  if (!r || !n || !root.contains(n)) return y < root.getBoundingClientRect().top ? 0 : text.length;
  const unit = (n instanceof Element ? n : n.parentElement)?.closest<HTMLElement>('[contenteditable="false"]');
  let pos: number;
  if (unit && root.contains(unit)) {
    const b = unit.getBoundingClientRect();
    const i = Array.prototype.indexOf.call(unit.parentNode!.childNodes, unit);
    pos = offsetOf(root, unit.parentNode!, i + (x > (b.left + b.right) / 2 ? 1 : 0), starts);
  } else pos = offsetOf(root, n, r.startOffset, starts);
  const st = starts ?? lineStartsOf(text);
  const end = pastMarks(root, pos, true, st, () => true);
  if (end === text.length || text[end] === "\n") return end;
  const first = pastMarks(root, pos, false, st, () => true);
  return first === 0 || text[first - 1] === "\n" ? first : pos;
}

/** Scrolls what the box is in (and the box itself) so that its caret shows, a little of what is next to it too: a place set by
 * a script (↩, paste, ⌘Z, the focus) isn't brought into view by the browser as one typed is. */
export function reveal(root: HTMLElement, pos: number, starts?: number[]) {
  let { top, bottom } = placeRect(root, pos, starts);
  for (let e: HTMLElement | null = root; e && e !== document.body; e = e.parentElement) {
    if (e.scrollHeight <= e.clientHeight || !/auto|scroll/.test(getComputedStyle(e).overflowY)) continue;
    const box = e.getBoundingClientRect();
    const gap = Math.min(16, box.height / 4);
    const was = e.scrollTop;
    if (bottom + gap > box.bottom) e.scrollTop += bottom + gap - box.bottom;
    else if (top - gap < box.top) e.scrollTop -= box.top - top + gap;
    top -= e.scrollTop - was;
    bottom -= e.scrollTop - was;
  }
}

export const lineStart = (v: string, i: number) => (i <= 0 ? 0 : v.lastIndexOf("\n", i - 1) + 1);

// ---------- marks shown where the caret is (见字如面's way, after Bear 2) ----------

/** Where the selection's ends are in one line (offsets in it); none when the box isn't focused or it's another line. */
export type Ends = readonly number[];
export const NO_ENDS: Ends = [];

/** The ends of `sel` falling in line `i` (whose start is `start`, length `len`), for a caret-aware flavor's draw. */
export const endsIn = (sel: [number, number] | null | undefined, start: number, len: number): Ends =>
  sel ? [sel[0], sel[1]].filter((e) => e >= start && e <= start + len).map((e) => e - start) : NO_ENDS;

/** One inline construct with marks, [a, b] in its line: `on` (its marks show) while an end of the selection is in it or
 * right next to it; elsewhere it reads as what it means. No offsets in the HTML: typing before it mustn't change how its
 * line is drawn (LiveText keeps a line the browser typed). */
export const fxOpen = (a: number, b: number, ends: Ends) => `<span class="fx${ends.some((e) => e >= a && e <= b) ? " on" : ""}">`;
export const fxGroup = (a: number, b: number, ends: Ends, html: string) => `${fxOpen(a, b, ends)}${html}</span>`;

/** The caret moved within its line (a flavor's `onCaret`): the groups (`.fx`) holding an end of the selection show their
 * marks, the others hide them — the classes the draw would give, so the next draw finds the line as it would draw it.
 * One div per line; the lines it changed. */
export function showGroups(box: HTMLElement, sel: [number, number], starts: number[]): number[] {
  const changed = new Set<Element>();
  const turn = (g: Element, on: boolean) => {
    g.classList.toggle("on", on);
    let line = g;
    while (line.parentElement !== box) line = line.parentElement!;
    changed.add(line);
  };
  const want = new Set<Element>();
  for (const e of sel[0] === sel[1] ? [sel[0]] : sel) {
    let lo = 0;
    let hi = starts.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (starts[mid] <= e) lo = mid;
      else hi = mid - 1;
    }
    box.children[lo]?.querySelectorAll<HTMLElement>(".fx").forEach((g) => {
      if (e >= offsetOf(box, g, 0, starts) && e <= offsetOf(box, g, g.childNodes.length, starts)) want.add(g);
    });
  }
  box.querySelectorAll(".fx.on").forEach((g) => !want.has(g) && turn(g, false));
  want.forEach((g) => !g.classList.contains("on") && turn(g, true));
  return changed.size ? [...box.children].flatMap((l, i) => (changed.has(l) ? [i] : [])) : [];
}

/** A drawn line's HTML with its groups open or shut as they now are in the box: what `paint` compares the next draw with
 * (else a group `showGroups` opened stays open when the next draw has it shut, as the last one did). */
export function groupsNow(line: Element, html: string): string {
  const groups = line.querySelectorAll(".fx");
  let i = 0;
  return html.replace(/<span class="fx(?: on)?">/g, () => `<span class="fx${groups[i++]?.classList.contains("on") ? " on" : ""}">`);
}

// ---------- drawing a box again (LiveText; tested by dev/edlab.ts) ----------

const OPEN = /^<div(?: class="([^"]*)")?(?: style="([^"]*)")?>/;
/** A line's HTML as its own tag's class / style and the rest. */
const parts = (h: string) => {
  const m = OPEN.exec(h);
  return m ? { cls: m[1] ?? null, style: m[2] ?? null, inner: h.slice(m[0].length) } : null;
};
const tpl = typeof document === "undefined" ? null : document.createElement("template");
const nodes = (html: string) => {
  tpl!.innerHTML = html;
  return tpl!.content;
};

/** Brings the box from `prev` (what was drawn) to `next`, touching only lines that differ; true when nodes were replaced. */
export function paint(el: HTMLElement, prev: string[], next: string[]): boolean {
  const kids = Array.from(el.children) as HTMLElement[];
  const n = kids.length;
  if (!prev.length || el.childNodes.length !== n || kids.some((k) => k.nodeName !== "DIV")) {
    el.innerHTML = next.join("");
    return true;
  }
  const lim = Math.min(prev.length, next.length, n);
  let p = 0;
  while (p < lim && prev[p] === next[p]) p++;
  let s = 0;
  while (s < lim - p && prev[prev.length - 1 - s] === next[next.length - 1 - s]) s++;
  if (n === prev.length && n === next.length) {
    let replaced = false;
    for (let i = p; i < n - s; i++) {
      if (prev[i] === next[i]) continue;
      const k = kids[i];
      const a = parts(prev[i]);
      const b = parts(next[i]);
      if (a && b && a.inner === b.inner) {
        // only the line's own class / style: its nodes (and a caret in them) stay
        if (b.cls === null) k.removeAttribute("class");
        else k.className = b.cls;
        if (b.style === null) k.removeAttribute("style");
        else k.setAttribute("style", b.style);
        continue;
      }
      // the browser typed it just so (its own class / style may still be new: a table row's widths follow the words)
      if (b && k.innerHTML + "</div>" === b.inner) {
        if (b.cls === null) k.removeAttribute("class");
        else if (k.className !== b.cls) k.className = b.cls;
        if (b.style === null) k.removeAttribute("style");
        else if (k.getAttribute("style") !== b.style) k.setAttribute("style", b.style);
        continue;
      }
      if (!b && k.outerHTML === next[i]) continue;
      k.replaceWith(nodes(next[i]));
      replaced = true;
    }
    return replaced;
  }
  // lines came or went (↩, a deletion across lines): the middle is drawn again
  const anchor = kids[n - s] ?? null;
  for (let i = p; i < n - s; i++) kids[i].remove();
  el.insertBefore(nodes(next.slice(p, next.length - s).join("")), anchor);
  return true;
}
