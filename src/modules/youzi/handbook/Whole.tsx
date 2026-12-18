// 柚子 → 手册 → 看全文: what the next message sends before its own words, block by block with its size
// (tidy.rs `whole`): for the main conversation or a 子对话 the system part, the earlier summaries, the recent text as is
// and what the last question recalled; for a 子代理 each of its prompts as sent. The picker in the title switches. A block
// opens in a dialog: the system part and prompts as Markdown, the rest as written. The 助手 with their own 手册 (nav.ts) aren't offered.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Dropdown } from "@/shared/Dropdown";
import { Section } from "@/shared/sections";
import { tokens, useHandbook, useSides, youziApi, type WholeBlock } from "../api";
import { MarkdownView } from "../MarkdownView";
import { ROW, ViewDialog } from "./Columns";
import { inYouziBook } from "./nav";

const NAMES: Record<Exclude<WholeBlock["key"], "prompt">, string> = { system: "底子和人设", earlier: "更早的摘要", raw: "最近的原文", recalled: "上一句想起的" };

const md = (day: string) => {
  const [, m, d] = day.split("-").map(Number);
  return `${m}/${d}`;
};

export function WholeChapter() {
  const [target, setTarget] = useState("main");
  const sides = useSides().data ?? [];
  const agents = useHandbook().data?.agents ?? [];
  const options = [{ value: "main", label: "主对话" }, ...sides.map((s) => ({ value: `side:${s.id}`, label: s.title || "子对话", group: "子对话" })), ...agents.filter((a) => a.prompts.length && inYouziBook.agent(a.id)).map((a) => ({ value: `agent:${a.id}`, label: a.name, group: "子代理" }))];
  // a 子对话 deleted meanwhile: back to the main conversation
  const now = options.some((o) => o.value === target) ? target : "main";
  const whole = useQuery({ queryKey: ["youzi", "whole", now], queryFn: () => youziApi.whole(now), staleTime: 0, refetchOnMount: "always" }).data;
  const [open, setOpen] = useState<number | null>(null);
  if (!whole) return null;
  const total = whole.blocks.reduce((n, b) => n + (b.text ? b.tokens : 0), 0);
  const name = (b: WholeBlock) => (b.key === "prompt" ? (b.label ?? "") : NAMES[b.key]);
  const shown = open == null ? null : whole.blocks[open];
  return (
    <>
      <Section title={`约 ${tokens(total)}`} actions={<Dropdown ariaLabel="看哪一个" value={now} options={options} onChange={(v) => (setTarget(v), setOpen(null))} foldKey="youzi-whole" menuMaxHeight={360} />}>
        {whole.blocks.map((b, i) => (
          <div key={`${now}:${b.key}:${i}`} className="border-b last:border-b-0">
            <button type="button" aria-haspopup="dialog" disabled={!b.text} onClick={() => setOpen(i)} className={`${ROW} min-h-12 disabled:hover:bg-transparent`}>
              <span className="w-28 shrink-0 truncate">{name(b)}</span>
              <span className="text-xs text-muted-foreground tabular-nums">
                {[b.text ? `约 ${tokens(b.tokens)}` : "空", b.key === "earlier" && b.count ? `${b.count} 段${whole.dropped ? ` · 少了最早的 ${whole.dropped} 段` : ""}` : null, b.key === "raw" && b.count ? `${b.count} 条${whole.rawDay ? ` · ${md(whole.rawDay)} 起` : ""}` : null, b.key === "recalled" && b.count ? `${b.count} 段` : null]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
            </button>
          </div>
        ))}
      </Section>
      {shown?.text && (
        <ViewDialog title={name(shown)} onClose={() => setOpen(null)}>
          {shown.key === "system" || shown.key === "prompt" ? <MarkdownView source={shown.text} className="selectable" /> : <p className="selectable font-reading text-[13.5px] leading-relaxed whitespace-pre-wrap">{shown.text}</p>}
        </ViewDialog>
      )}
    </>
  );
}
