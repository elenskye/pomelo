// 手册 → 提示词: Rust's list (prompts.rs) by owner, in two columns when the chapter is wide (Columns.tsx); a row opens the
// prompt's dialog (PromptEdit.tsx). `focus`: one another page asked for (nav.ts), its dialog opened; `onFocused` tells the
// page it was, so coming back to this chapter doesn't open it again. The 助手 with their own 手册 (nav.ts `OWN_BOOKS`) are
// left out: their prompts are there.
import { useEffect, useState } from "react";
import { Section } from "@/shared/sections";
import { useHandbook, type HandbookPrompt } from "../api";
import { Columns, ROW } from "./Columns";
import { PromptDialog, PromptMarks } from "./PromptEdit";
import { inYouziBook } from "./nav";

export function PromptsChapter(props: { focus: string | null; onFocused?: () => void }) {
  const book = useHandbook().data;
  const [open, setOpen] = useState<string | null>(props.focus);
  useEffect(() => {
    if (!props.focus) return;
    setOpen(props.focus);
    props.onFocused?.();
  }, [props.focus]); // eslint-disable-line react-hooks/exhaustive-deps
  if (!book) return null;
  const shown = book.prompts.find((p) => p.key === open);
  return (
    <>
      <Columns
        items={book.owners.filter(inYouziBook.owner).map((o) => {
          const list = book.prompts.filter((p) => p.owner === o);
          return {
            key: o,
            weight: 2 + list.length,
            node: list.length > 0 && (
              <Section title={o}>
                {list.map((p) => (
                  <PromptRow key={p.key} prompt={p} onOpen={() => setOpen(p.key)} />
                ))}
              </Section>
            ),
          };
        })}
      />
      {shown && <PromptDialog key={shown.key} prompt={shown} onClose={() => setOpen(null)} />}
    </>
  );
}

export function PromptRow(props: { prompt: HandbookPrompt; onOpen: () => void }) {
  const p = props.prompt;
  return (
    <div className="border-b last:border-b-0">
      <button type="button" aria-haspopup="dialog" onClick={props.onOpen} className={ROW}>
        <span className="min-w-0 flex-1 truncate">{p.name}</span>
        <PromptMarks prompt={p} />
      </button>
    </div>
  );
}
