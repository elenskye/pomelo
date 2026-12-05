// 手册 → 子代理: a card each (Rust handbook.rs): its 预设 (picked here when Places.tsx has it), its prompts, tools and flow.
import { useState, type ReactNode } from "react";
import { useHandbook, type HandbookAgent, type HandbookPrompt, type HandbookTool } from "../api";
import { FlowChart } from "../FlowChart";
import { Pick } from "../SideSetup";
import { AgentPresets, agentPicks } from "./Places";
import { PromptBody, UpgradeDot } from "./PromptEdit";
import { chip } from "./Tools";

export function AgentsChapter() {
  const book = useHandbook().data;
  if (!book) return null;
  return (
    <div className="grid items-start gap-4 2xl:grid-cols-2">
      {book.agents.map((a) => (
        <AgentCard key={a.id} agent={a} prompts={book.prompts} tools={book.tools} />
      ))}
    </div>
  );
}

function AgentCard(props: { agent: HandbookAgent; prompts: HandbookPrompt[]; tools: HandbookTool[] }) {
  const a = props.agent;
  const [prompt, setPrompt] = useState<string | null>(null);
  const shownPrompt = props.prompts.find((p) => p.key === prompt);
  return (
    <div className="space-y-3 rounded-card border bg-card px-4 py-3 text-sm">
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
                  onClick={() => setPrompt(prompt === k ? null : k)}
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
      {shownPrompt && <PromptBody prompt={shownPrompt} />}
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
