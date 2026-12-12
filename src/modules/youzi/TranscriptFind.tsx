// Transcript.tsx's text tools: a selection copied as plain text (formulas as written) and ⌘F (CSS Custom Highlight API, no DOM changes).
import { useEffect, useRef } from "react";
import { ChevronDown, ChevronUp, X } from "@/shared/icons";
import { ActionButton } from "./TranscriptItem";

const COPY_SKIP = ".code-head, .caret, .katex-mathml";
const FIND_SKIP = ".code-head, .caret, .katex, button, [data-find-skip]";

// ---------- selection copy ----------

/** The selected part of one message body as plain text; a partly selected formula counts whole. */
export function bodyText(range: Range, body: Element, holderParent: Element) {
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

export function findRanges(root: HTMLElement, query: string) {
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

export const highlights = () => ("highlights" in CSS ? CSS.highlights : null);
export function paintFind(ranges: Range[], index: number) {
  const h = highlights();
  if (!h) return;
  h.set("youzi-find", new Highlight(...ranges));
  if (ranges[index]) h.set("youzi-find-current", new Highlight(ranges[index]));
  else h.delete("youzi-find-current");
}
export function clearFind() {
  highlights()?.delete("youzi-find");
  highlights()?.delete("youzi-find-current");
}

export function FindBar(props: { query: string; count: number; index: number; onQuery: (q: string) => void; onStep: (d: 1 | -1) => void; onClose: () => void }) {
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
