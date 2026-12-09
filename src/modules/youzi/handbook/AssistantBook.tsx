// An assistant's own 手册 (2.1.0 P3; which ones: nav.ts `OWN_BOOKS`): what 柚子's 手册 had for it, the same on each of
// them, under what its 手册 page already had. Its 预设 (`presets`: the pickers of Places.tsx, or by name when it can't pick
// here — Atlas's 年度总结 is a 定时任务, saved whole), its prompts (a row opens PromptEdit.tsx's dialog), its tools (Tools.tsx's
// row and dialog) and its flow. Another page asks for a prompt with nav.ts `bookState`: its dialog opens, the state cleared.
import { useEffect, useState, type ReactNode } from "react";
import { useLocation, useNavigate } from "react-router";
import { Row, Section } from "@/shared/sections";
import { useHandbook } from "../api";
import { FlowChart } from "../FlowChart";
import { AgentPresets, agentPicks } from "./Places";
import { PromptDialog } from "./PromptEdit";
import { PromptRow } from "./Prompts";
import { ToolDialog, ToolRow } from "./Tools";
import type { BookId } from "./nav";

export function AssistantBook(props: { id: BookId; presets?: boolean; promptActions?: ReactNode }) {
  const book = useHandbook().data;
  const location = useLocation();
  const navigate = useNavigate();
  const asked = (location.state as { bookPrompt?: string } | null)?.bookPrompt;
  const [prompt, setPrompt] = useState<string | null>(null);
  const [tool, setTool] = useState<string | null>(null);
  useEffect(() => {
    if (!asked) return;
    void navigate(location.pathname, { replace: true, state: null });
    setPrompt(asked);
  }, [asked]); // eslint-disable-line react-hooks/exhaustive-deps
  const a = book?.agents.find((x) => x.id === props.id);
  if (!book || !a) return null;
  const prompts = a.prompts.flatMap((k) => book.prompts.filter((p) => p.key === k));
  const tools = a.tools.flatMap((n) => book.tools.filter((t) => t.name === n));
  const shownPrompt = prompts.find((p) => p.key === prompt);
  const shownTool = tools.find((t) => t.name === tool);
  return (
    <>
      {props.presets && (
        <Section title="预设">
          {agentPicks(a.id) ? (
            <Row label={a.profiles[0]?.label ?? a.name}>
              <AgentPresets id={a.id} />
            </Row>
          ) : (
            a.profiles.map((p) => (
              <Row key={p.label} label={p.label}>
                {p.profile ?? <span className="text-muted-foreground">柚子现在选的</span>}
              </Row>
            ))
          )}
        </Section>
      )}
      {prompts.length > 0 && (
        <Section title="提示词" actions={props.promptActions}>
          {prompts.map((p) => (
            <PromptRow key={p.key} prompt={p} onOpen={() => setPrompt(p.key)} />
          ))}
        </Section>
      )}
      {tools.length > 0 && (
        <Section title="工具" actions={<span className="text-xs text-muted-foreground">{tools.length}</span>}>
          {tools.map((t) => (
            <ToolRow key={t.name} tool={t} onOpen={() => setTool(t.name)} />
          ))}
        </Section>
      )}
      {a.flow.length > 0 && (
        <Section title="流程">
          <div className="px-4 py-3">
            <FlowChart flow={a.flow} />
          </div>
        </Section>
      )}
      {shownPrompt && <PromptDialog key={shownPrompt.key} prompt={shownPrompt} onClose={() => setPrompt(null)} />}
      {shownTool && <ToolDialog tool={shownTool} onClose={() => setTool(null)} />}
    </>
  );
}
