// 柚子 → 手册 → 看全文 (2.0 P4): what the main conversation's next message sends before its own words, block by block
// with its size (tidy.rs `whole`): the floor and persona, the earlier summaries, the recent text as is, and what the
// last question recalled. P8 extends it to 子对话 and 子代理.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ChevronRight } from "@/shared/icons";
import { Section } from "@/settings/layout";
import { youziApi, type WholeBlock } from "../api";
import { tokens } from "./Presets";

const NAMES: Record<WholeBlock["key"], string> = { system: "底子和人设", earlier: "更早的摘要", raw: "最近的原文", recalled: "上一句想起的" };

const md = (day: string) => {
  const [, m, d] = day.split("-").map(Number);
  return `${m}/${d}`;
};

export function WholeChapter() {
  const whole = useQuery({ queryKey: ["youzi", "main-whole"], queryFn: youziApi.mainWhole, refetchOnMount: "always" }).data;
  const [open, setOpen] = useState<string[]>([]);
  if (!whole) return null;
  const total = whole.blocks.reduce((n, b) => n + (b.text ? b.tokens : 0), 0);
  return (
    <Section title={`主对话 · 约 ${tokens(total)}`}>
      {whole.blocks.map((b) => (
        <details key={b.key} className="group/whole border-b last:border-b-0" onToggle={(e) => setOpen((o) => ((e.target as HTMLDetailsElement).open ? [...o, b.key] : o.filter((k) => k !== b.key)))}>
          <summary className="flex min-h-12 cursor-default list-none items-center gap-3 px-4 py-2.5 outline-none focus-visible:ring-2 focus-visible:ring-ring">
            <ChevronRight size={14} className="shrink-0 text-muted-foreground transition-transform duration-150 group-open/whole:rotate-90" />
            <span className="w-28 shrink-0">{NAMES[b.key]}</span>
            <span className="text-xs text-muted-foreground tabular-nums">
              {[b.text ? `约 ${tokens(b.tokens)}` : "空", b.key === "earlier" && b.count ? `${b.count} 段${whole.dropped ? ` · 少了最早的 ${whole.dropped} 段` : ""}` : null, b.key === "raw" && b.count ? `${b.count} 条${whole.rawDay ? ` · ${md(whole.rawDay)} 起` : ""}` : null, b.key === "recalled" && b.count ? `${b.count} 段` : null]
                .filter(Boolean)
                .join(" · ")}
            </span>
          </summary>
          {b.text && open.includes(b.key) && <pre className="selectable mx-4 mb-3 font-reading text-[12.5px] leading-relaxed whitespace-pre-wrap text-muted-foreground">{b.text}</pre>}
        </details>
      ))}
    </Section>
  );
}
