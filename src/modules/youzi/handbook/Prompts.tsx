// 手册 → 提示词: Rust's list (prompts.rs) by owner; a row opens on the prompt (PromptEdit.tsx). `focus`: one another page
// asked for (nav.ts), opened and scrolled to.
import { useEffect, useRef, useState } from "react";
import { ChevronDown, ChevronRight } from "@/shared/icons";
import { Section } from "@/shared/sections";
import { useHandbook, type HandbookPrompt } from "../api";
import { PromptBody, PromptMarks } from "./PromptEdit";

export function PromptsChapter(props: { focus: string | null }) {
  const book = useHandbook().data;
  if (!book) return null;
  return (
    <>
      {book.owners.map((o) => {
        const list = book.prompts.filter((p) => p.owner === o);
        if (!list.length) return null;
        return (
          <Section key={o} title={o}>
            {list.map((p) => (
              <PromptRow key={p.key} prompt={p} focus={props.focus === p.key} />
            ))}
          </Section>
        );
      })}
    </>
  );
}

function PromptRow(props: { prompt: HandbookPrompt; focus: boolean }) {
  const p = props.prompt;
  const [open, setOpen] = useState(props.focus);
  const row = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!props.focus) return;
    setOpen(true);
    requestAnimationFrame(() => row.current?.scrollIntoView({ block: "start" }));
  }, [props.focus]);
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <div ref={row} className="border-b last:border-b-0">
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex w-full items-center gap-3 px-4 py-2.5 text-left outline-none hover:bg-muted/40 focus-visible:ring-2 focus-visible:ring-ring">
        <Chevron size={14} className="shrink-0 text-muted-foreground" />
        <span className="min-w-0 flex-1 truncate">{p.name}</span>
        <PromptMarks prompt={p} />
      </button>
      {open && (
        <div className="px-4 pt-1 pb-4 pl-[38px]">
          <PromptBody prompt={p} />
        </div>
      )}
    </div>
  );
}
