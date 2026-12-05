// 手册 → 工具: Rust's list (youzi/tools/: each tool's group, effect, who gets it, its skill, its fields and parameters).
import { useState } from "react";
import { ChevronDown, ChevronRight, CircleCheck, Eye, Hammer } from "@/shared/icons";
import { Tip } from "@/shared/handParts";
import { Section } from "@/shared/sections";
import { useHandbook, type HandbookTool, type ToolEffect } from "../api";

const EFFECT: Record<ToolEffect, { label: string; color: string; icon: typeof Eye }> = {
  read: { label: "只读", color: "var(--muted-foreground)", icon: Eye },
  own: { label: "自己做", color: "var(--status-doing-fg)", icon: Hammer },
  propose: { label: "提议", color: "var(--status-done-fg)", icon: CircleCheck },
};

function Effect(props: { effect: ToolEffect }) {
  const e = EFFECT[props.effect];
  const Icon = e.icon;
  return (
    <span className="pm-tip-host inline-flex shrink-0" style={{ color: e.color }} aria-label={e.label}>
      <Icon size={15} />
      <Tip>{e.label}</Tip>
    </span>
  );
}

export const chip = (tint: string, text: string) => (
  <span key={`${tint}:${text}`} className={`pm-chip pm-cat-${tint} whitespace-nowrap`}>
    {text}
  </span>
);

export function ToolsChapter() {
  const book = useHandbook().data;
  if (!book) return null;
  return (
    <>
      {book.groups.map((g) => {
        const tools = book.tools.filter((t) => t.group === g);
        if (!tools.length) return null;
        return (
          <Section key={g} title={g} actions={<span className="text-xs text-muted-foreground">{tools.length}</span>}>
            {tools.map((t) => (
              <ToolRow key={t.name} tool={t} />
            ))}
          </Section>
        );
      })}
    </>
  );
}

function ToolRow(props: { tool: HandbookTool }) {
  const t = props.tool;
  const [open, setOpen] = useState(false);
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <div className="border-b last:border-b-0">
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex w-full items-center gap-3 px-4 py-2.5 text-left outline-none hover:bg-muted/40 focus-visible:ring-2 focus-visible:ring-ring">
        <Chevron size={14} className="shrink-0 text-muted-foreground" />
        <Effect effect={t.effect} />
        <span className="min-w-28 flex-1 truncate">
          {t.label}
          <span className="ml-2 font-mono text-xs text-muted-foreground">{t.name}</span>
        </span>
        <span className="flex min-w-0 flex-wrap items-center justify-end gap-1.5">
          {t.cost && chip("orange", t.cost)}
          {t.gate && chip("sky", t.gate)}
          {t.skill && chip("grape", t.skill)}
          {t.who.map((w) => chip("mint", w))}
        </span>
      </button>
      {open && (
        <div className="space-y-3 px-4 pt-1 pb-4 pl-[58px] text-sm">
          <p className="selectable whitespace-pre-wrap">{t.description}</p>
          {t.fields.length > 0 && (
            <p className="flex flex-wrap items-center gap-1.5 text-xs">
              {t.fields.map((f) => (
                <span key={f.name} className="pm-chip pm-cat-sky pm-tip-host">
                  {f.label}
                  {f.required && <span className="text-destructive">*</span>}
                  {f.ask && <Tip>{f.ask}</Tip>}
                </span>
              ))}
            </p>
          )}
          {t.params.length > 0 && (
            <table className="w-full table-fixed text-xs">
              <tbody>
                {t.params.map((p) => (
                  <tr key={p.name} className="border-t border-dashed align-top">
                    <td className="w-36 py-1.5 pr-3 font-mono">
                      {p.name}
                      {p.required && <span className="text-destructive"> *</span>}
                    </td>
                    <td className="w-20 py-1.5 pr-3 text-muted-foreground">{p.type}</td>
                    <td className="selectable py-1.5">{p.description}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      )}
    </div>
  );
}
