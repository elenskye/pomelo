// 手册 → 工具: Rust's list (youzi/tools/: each tool's group, effect, who gets it, its skill, its fields and parameters); a
// row opens the tool in a dialog. The groups in two columns when the chapter is wide (Columns.tsx). Tools only the 助手 with
// their own 手册 get (nav.ts `OWN_BOOKS`) are listed there instead (AssistantBook.tsx, with the same row and dialog).
import { useState } from "react";
import { CircleCheck, Eye, FilePen, Hammer } from "@/shared/icons";
import { Tip } from "@/shared/handParts";
import { Section } from "@/shared/sections";
import { useHandbook, type HandbookTool, type ToolEffect } from "../api";
import { Columns, ROW, ViewDialog } from "./Columns";
import { inYouziBook } from "./nav";

const EFFECT: Record<ToolEffect, { label: string; color: string; icon: typeof Eye }> = {
  read: { label: "只读", color: "var(--muted-foreground)", icon: Eye },
  own: { label: "自己做", color: "var(--status-doing-fg)", icon: Hammer },
  propose: { label: "提议", color: "var(--status-done-fg)", icon: CircleCheck },
  direct: { label: "直接改文件 · 能撤销", color: "var(--status-doing-fg)", icon: FilePen },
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

const LOAD_ORDER: Record<string, number> = { 常驻: 0, 预带: 1, 按需: 2 };

export function ToolsChapter() {
  const book = useHandbook().data;
  const [open, setOpen] = useState<string | null>(null);
  if (!book) return null;
  const shown = book.tools.find((t) => t.name === open);
  return (
    <>
      <Columns
        items={book.groups.map((g) => {
          const tools = book.tools
            .filter((t) => t.group === g && inYouziBook.tool(t.who))
            .sort((a, b) => (LOAD_ORDER[a.loading ?? ""] ?? 3) - (LOAD_ORDER[b.loading ?? ""] ?? 3));
          return {
            key: g,
            weight: 2 + tools.length,
            node: tools.length > 0 && (
              <Section title={g} actions={<span className="text-xs text-muted-foreground">{tools.length}</span>}>
                {tools.map((t) => (
                  <ToolRow key={t.name} tool={t} onOpen={() => setOpen(t.name)} />
                ))}
              </Section>
            ),
          };
        })}
      />
      {shown && <ToolDialog tool={shown} onClose={() => setOpen(null)} />}
    </>
  );
}

const Chips = (props: { tool: HandbookTool }) => {
  const t = props.tool;
  return (
    <>
      {t.loading && chip(t.loading === "按需" ? "pink" : "yuzu", t.loading)}
      {t.cost && chip("orange", t.cost)}
      {t.gate && chip("sky", t.gate)}
      {t.skill && chip("grape", t.skill)}
      {t.who.map((w) => chip("mint", w))}
    </>
  );
};

export function ToolRow(props: { tool: HandbookTool; onOpen: () => void }) {
  const t = props.tool;
  return (
    <div className="border-b last:border-b-0">
      <button type="button" aria-haspopup="dialog" onClick={props.onOpen} className={ROW}>
        <Effect effect={t.effect} />
        <span className="min-w-28 flex-1 truncate">
          {t.label}
          <span className="ml-2 font-mono text-xs text-muted-foreground">{t.name}</span>
        </span>
        <span className="flex min-w-0 flex-wrap items-center justify-end gap-1.5">
          <Chips tool={t} />
        </span>
      </button>
    </div>
  );
}

/** A tool: what it does, what it needs from me, its parameters. */
export function ToolDialog(props: { tool: HandbookTool; onClose: () => void }) {
  const t = props.tool;
  return (
    <ViewDialog title={t.label} onClose={props.onClose}>
      <div className="space-y-3 text-sm">
        <p className="flex flex-wrap items-center gap-1.5">
          <Effect effect={t.effect} />
          <span className="selectable mr-1 font-mono text-xs text-muted-foreground">{t.name}</span>
          <Chips tool={t} />
        </p>
        <p className="selectable whitespace-pre-wrap">{t.description}</p>
        {t.fields.length > 0 && (
          <p className="flex flex-wrap items-center gap-1.5 text-xs">
            {t.fields.map((f) => (
              <span key={`${f.when ?? ""}:${f.name}`} className="pm-chip pm-cat-sky pm-tip-host">
                {f.when && f.when !== "add|edit" && <span className="mr-1 font-mono text-muted-foreground">{f.when}</span>}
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
                  <td className="w-40 py-1.5 pr-3 font-mono">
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
    </ViewDialog>
  );
}
