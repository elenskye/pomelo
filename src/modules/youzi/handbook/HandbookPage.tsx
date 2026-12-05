// 柚子手册 (2.0 P1, read only except the settings that moved here): a 列表型 page — the chapters on the left, the chosen
// one on the right; this file is only the list and which chapter shows, each chapter has its own file. 工具, 提示词 and
// 子代理 (Tools.tsx, Prompts.tsx, Agents.tsx) read Rust's lists (`youzi_handbook`: youzi/tools/, prompts.rs), so they are
// what the program really has; 技能 (Skills.tsx); 预设 (Presets.tsx), 本机服务, 隐私, 数据 (Local.tsx) are what was 设置 → 柚子;
// 人格 (2.0 P3, Persona.tsx) edits the persona; 记忆本 (2.0 P5, Memo.tsx); 子对话模板 and 提示词模板 (2.0 P6:
// SideTemplates.tsx, PromptTemplates.tsx); 每处的预设 (2.0 P8, Places.tsx); MCP (Mcp.tsx); 看全文 (2.0 P4, Whole.tsx) shows
// what a conversation's next message sends, block by block. The chapter open last is remembered; other pages open one with
// the location's state (nav.ts).
import { useEffect, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { usePageContext } from "@/app/pageContext";
import { PageHeader, Picked } from "@/shared/ui";
import { useHandbook, useYouziUi } from "../api";
import { MemoChapter } from "./Memo";
import { SkillsChapter } from "./Skills";
import { AgentsChapter } from "./Agents";
import { DataChapter, PrivacyChapter, ServicesChapter } from "./Local";
import { McpChapter } from "./Mcp";
import { PersonaChapter } from "./Persona";
import { PlacesChapter } from "./Places";
import { UpgradeDot } from "./PromptEdit";
import { PromptsChapter } from "./Prompts";
import { PromptTemplatesChapter } from "./PromptTemplates";
import { SideTemplatesChapter } from "./SideTemplates";
import { PresetsChapter } from "./Presets";
import { WholeChapter } from "./Whole";
import { ToolsChapter } from "./Tools";
import { CHAPTERS, isChapter, type Chapter, type HandbookRequest } from "./nav";

/** Chapters that fill the room and scroll inside themselves (a list beside a pane). */
const FILL: Chapter[] = ["skills", "sides", "templates"];

export function HandbookPage() {
  const [chapter, setChapter] = useYouziUi<Chapter>("ui.handbook", "tools", isChapter);
  const location = useLocation();
  const navigate = useNavigate();
  const req = (location.state as { handbook?: HandbookRequest } | null)?.handbook;
  useEffect(() => {
    if (!req) return;
    void navigate(location.pathname, { replace: true, state: null });
    setChapter(req.chapter);
  }, [req]); // eslint-disable-line react-hooks/exhaustive-deps
  const shown = req?.chapter ?? chapter;
  const [focus, setFocus] = useState<string | null>(null);
  useEffect(() => {
    if (req?.prompt) setFocus(req.prompt);
  }, [req]);
  const upgraded = useHandbook().data?.prompts.some((p) => p.base != null) ?? false;
  usePageContext({ module: "youzi", page: `手册 · ${CHAPTERS.find((c) => c.value === shown)?.label ?? ""}` });
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader title="手册" />
      <div className="flex min-h-0 flex-1 gap-6 px-8 pb-8">
        <nav aria-label="章" className="side-list flex w-40 shrink-0 flex-col pr-4">
          <div className="-m-1 min-h-0 flex-1 space-y-1 overflow-y-auto p-1">
            {CHAPTERS.map((c, i) => (
              <button
                key={c.value}
                type="button"
                aria-current={c.value === shown}
                onClick={() => setChapter(c.value)}
                className={`side-row w-full px-3 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring ${c.value === shown ? "on" : ""}`}
              >
                {c.value === shown && <Picked seed={1460 + i} />}
                <span className="flex items-center gap-1.5">
                  {c.label}
                  {upgraded && (c.value === "prompts" || c.value === "agents") && <UpgradeDot />}
                </span>
              </button>
            ))}
          </div>
        </nav>
        {FILL.includes(shown) ? (
          <section className="flex min-w-0 flex-1 flex-col">{shown === "skills" ? <SkillsChapter /> : shown === "sides" ? <SideTemplatesChapter /> : <PromptTemplatesChapter />}</section>
        ) : (
          <section className="-m-1 min-w-0 flex-1 overflow-y-auto p-1">
            {shown === "tools" && <ToolsChapter />}
            {shown === "prompts" && <PromptsChapter focus={focus} />}
            {shown === "persona" && <PersonaChapter />}
            {shown === "memo" && <MemoChapter />}
            {shown === "agents" && <AgentsChapter />}
            {shown === "whole" && <WholeChapter />}
            {shown === "presets" && <PresetsChapter />}
            {shown === "places" && <PlacesChapter />}
            {shown === "services" && <ServicesChapter />}
            {shown === "privacy" && <PrivacyChapter />}
            {shown === "mcp" && <McpChapter />}
            {shown === "data" && <DataChapter />}
          </section>
        )}
      </div>
    </div>
  );
}
