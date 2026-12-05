// 柚子 → 手册 → 看全文 (2.0 P4, P8): what the next message sends before its own words, block by block with its size
// (tidy.rs `whole`): for the main conversation or a 子对话 the system part, the earlier summaries, the recent text as is
// and what the last question recalled; for a 子代理 each of its prompts as sent. The picker in the title switches.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ChevronRight } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { Section } from "@/settings/layout";
import { HANDBOOK_KEY, useSides, youziApi, type WholeBlock } from "../api";
import { tokens } from "./Presets";

const NAMES: Record<Exclude<WholeBlock["key"], "prompt">, string> = { system: "底子和人设", earlier: "更早的摘要", raw: "最近的原文", recalled: "上一句想起的" };

const md = (day: string) => {
  const [, m, d] = day.split("-").map(Number);
  return `${m}/${d}`;
};

export function WholeChapter() {
  const [target, setTarget] = useState("main");
  const sides = useSides().data ?? [];
  const agents = useQuery({ queryKey: HANDBOOK_KEY, queryFn: youziApi.handbook }).data?.agents ?? [];
  const options = [{ value: "main", label: "主对话" }, ...sides.map((s) => ({ value: `side:${s.id}`, label: s.title || "子对话", group: "子对话" })), ...agents.filter((a) => a.prompts.length).map((a) => ({ value: `agent:${a.id}`, label: a.name, group: "子代理" }))];
  // a 子对话 deleted meanwhile: back to the main conversation
  const now = options.some((o) => o.value === target) ? target : "main";
  const whole = useQuery({ queryKey: ["youzi", "whole", now], queryFn: () => youziApi.whole(now), refetchOnMount: "always" }).data;
  const [open, setOpen] = useState<string[]>([]);
  if (!whole) return null;
  const total = whole.blocks.reduce((n, b) => n + (b.text ? b.tokens : 0), 0);
  const id = (b: WholeBlock, i: number) => `${now}:${b.key}:${i}`;
  return (
    <Section title={`约 ${tokens(total)}`} actions={<Dropdown ariaLabel="看哪一个" value={now} options={options} onChange={(v) => (setTarget(v), setOpen([]))} foldKey="youzi-whole" menuMaxHeight={360} />}>
      {whole.blocks.map((b, i) => (
        <details key={id(b, i)} className="group/whole border-b last:border-b-0" onToggle={(e) => setOpen((o) => ((e.target as HTMLDetailsElement).open ? [...o, id(b, i)] : o.filter((k) => k !== id(b, i))))}>
          <summary className="flex min-h-12 cursor-default list-none items-center gap-3 px-4 py-2.5 outline-none focus-visible:ring-2 focus-visible:ring-ring">
            <ChevronRight size={14} className="shrink-0 text-muted-foreground transition-transform duration-150 group-open/whole:rotate-90" />
            <span className="w-28 shrink-0 truncate">{b.key === "prompt" ? b.label : NAMES[b.key]}</span>
            <span className="text-xs text-muted-foreground tabular-nums">
              {[b.text ? `约 ${tokens(b.tokens)}` : "空", b.key === "earlier" && b.count ? `${b.count} 段${whole.dropped ? ` · 少了最早的 ${whole.dropped} 段` : ""}` : null, b.key === "raw" && b.count ? `${b.count} 条${whole.rawDay ? ` · ${md(whole.rawDay)} 起` : ""}` : null, b.key === "recalled" && b.count ? `${b.count} 段` : null]
                .filter(Boolean)
                .join(" · ")}
            </span>
          </summary>
          {b.text && open.includes(id(b, i)) && <pre className="selectable mx-4 mb-3 font-reading text-[12.5px] leading-relaxed whitespace-pre-wrap text-muted-foreground">{b.text}</pre>}
        </details>
      ))}
    </Section>
  );
}
