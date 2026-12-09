// 手册 → 子代理: a card each (Rust handbook.rs): its 预设 (picked here when Places.tsx has it), its prompts (each opens its
// dialog, PromptEdit.tsx), tools and flow. Two columns when the chapter is wide enough for the flow charts (Columns.tsx).
// The 助手 with their own 手册 (nav.ts `OWN_BOOKS`) are left out: the same is there (AssistantBook.tsx).
import { useState, type ReactNode } from "react";
import { useHandbook, type HandbookAgent, type HandbookPrompt, type HandbookTool } from "../api";
import { FlowChart } from "../FlowChart";
import { Pick } from "../SideSetup";
import { AgentPresets, agentPicks } from "./Places";
import { Columns } from "./Columns";
import { PromptDialog, UpgradeDot } from "./PromptEdit";
import { chip } from "./Tools";
import { inYouziBook } from "./nav";

export function AgentsChapter() {
  const book = useHandbook().data;
  if (!book) return null;
  return (
    <Columns
      roomy
      items={book.agents.filter((a) => inYouziBook.agent(a.id)).map((a) => ({
        key: a.id,
        // about rows: name and 预设, its prompts and tools, two a flow step
        weight: 3 + a.profiles.length + (a.prompts.length ? 1 : 0) + Math.ceil(a.tools.length / 5) + 2 * a.flow.length,
        node: <AgentCard agent={a} prompts={book.prompts} tools={book.tools} />,
      }))}
    />
  );
}

function AgentCard(props: { agent: HandbookAgent; prompts: HandbookPrompt[]; tools: HandbookTool[] }) {
  const a = props.agent;
  const [prompt, setPrompt] = useState<string | null>(null);
  const shownPrompt = props.prompts.find((p) => p.key === prompt);
  return (
    <>
      <div className="mb-4 space-y-3 rounded-card border bg-card px-4 py-3 text-sm">
        <p className="font-bold">{a.name}</p>
        <Line label="预设">
          {agentPicks(a.id) ? (
            <AgentPresets id={a.id} />
          ) : (
            <span className="flex flex-wrap gap-x-4 gap-y-1">
              {a.profiles.map((p) => (
                <span key={p.label}>
                  {a.profiles.length > 1 && <span className="mr-1.5 text-xs text-muted-foreground">{p.label}</span>}
                  {p.profile ?? <span className="text-muted-foreground">柚子现在选的</span>}
                </span>
              ))}
            </span>
          )}
        </Line>
        {a.prompts.length > 0 && (
          <Line label="提示词">
            <span className="flex flex-wrap gap-1.5">
              {a.prompts.map((k) => {
                const p = props.prompts.find((x) => x.key === k);
                return (
                  <Pick
                    key={k}
                    small
                    on={prompt === k}
                    onClick={() => setPrompt(k)}
                    label={
                      <span className="flex items-center gap-1">
                        {p?.name ?? k}
                        {p?.base != null && <UpgradeDot />}
                        {p?.changed && <span className="size-1.5 rounded-full bg-current opacity-50" aria-label="改过" />}
                      </span>
                    }
                  />
                );
              })}
            </span>
          </Line>
        )}
        {a.tools.length > 0 && (
          <Line label="工具">
            <span className="flex flex-wrap gap-1.5">{a.tools.map((n) => chip("mint", props.tools.find((t) => t.name === n)?.label ?? n))}</span>
          </Line>
        )}
        {a.flow.length > 0 && (
          <div aria-label="流程" className="border-t pt-3">
            <FlowChart flow={a.flow} />
          </div>
        )}
      </div>
      {shownPrompt && <PromptDialog key={shownPrompt.key} prompt={shownPrompt} onClose={() => setPrompt(null)} />}
    </>
  );
}

function Line(props: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-start gap-3">
      <span className="w-12 shrink-0 pt-0.5 text-xs text-muted-foreground">{props.label}</span>
      <div className="min-w-0 flex-1">{props.children}</div>
    </div>
  );
}
