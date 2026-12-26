// A tool of the 手册 as a row that opens it in a dialog: Rust's list (youzi/tools/: each tool's group, effect, who gets it,
// its fields and parameters). In 技能 (Skills.tsx) and the 手册 of the 助手 with their own (AssistantBook.tsx).
import { CircleCheck, Eye, FilePen, Hammer } from "@/shared/icons";
import { Tip } from "@/shared/handParts";
import type { HandbookTool, ToolEffect } from "../api";
import { ROW, ViewDialog } from "./Columns";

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

/** `brief`: a row's (when it is there); the dialog has them all. */
const Chips = (props: { tool: HandbookTool; brief?: boolean }) => {
  const t = props.tool;
  return (
    <>
      {t.loading && chip(t.loading === "按需" ? "pink" : "yuzu", t.loading)}
      {!props.brief && t.cost && chip("orange", t.cost)}
      {!props.brief && t.gate && chip("sky", t.gate)}
      {!props.brief && t.skill && chip("grape", t.skill)}
      {!props.brief && t.who.map((w) => chip("mint", w))}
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
        <span className="flex shrink-0 items-center gap-1.5">
          <Chips tool={t} brief />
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
