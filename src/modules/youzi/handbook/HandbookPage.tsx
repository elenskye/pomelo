// 柚子手册 (read only except the settings that moved here): a 列表型 page — the chapters on the left (ChapterList.tsx:
// icons, order, names, folding), the chosen one on the right; this file is only which chapter shows, each chapter has its own file. 工具, 提示词 and
// 子代理 (Tools.tsx, Prompts.tsx, Agents.tsx) read Rust's lists (`youzi_handbook`: youzi/tools/, prompts.rs), so they are
// what the program really has; 技能 (Skills.tsx); 预设 (Presets.tsx), 隐私 (Local.tsx);
// 人格 (Persona.tsx) edits the persona; 记忆本 (Memo.tsx); 子对话模板 and 提示词模板 (
// SideTemplates.tsx, PromptTemplates.tsx); 每处的预设 (Places.tsx); 服务 (one page: 本机服务 and 柚子的数据 from Local.tsx, then MCP and its log from Mcp.tsx); 看全文 (Whole.tsx) shows
// what a conversation's next message sends, block by block. The chapter open last is remembered; other pages open one with
// the location's state (nav.ts). The 助手 with a 手册 of their own (nav.ts `OWN_BOOKS`, AssistantBook.tsx) are left
// out of 工具, 提示词, 子代理, 每处的预设 and 看全文.
import { useEffect, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { usePageContext } from "@/app/pageContext";
import { PageHeader } from "@/shared/ui";
import { useHandbook, useYouziUi } from "../api";
import { MemoChapter } from "./Memo";
import { SkillsChapter } from "./Skills";
import { AgentsChapter } from "./Agents";
import { DataChapter, PrivacyChapter, ServicesChapter } from "./Local";
import { McpChapter } from "./Mcp";
import { PersonaChapter } from "./Persona";
import { PlacesChapter } from "./Places";
import { PromptsChapter } from "./Prompts";
import { PromptTemplatesChapter } from "./PromptTemplates";
import { SideTemplatesChapter } from "./SideTemplates";
import { PresetsChapter } from "./Presets";
import { WholeChapter } from "./Whole";
import { ToolsChapter } from "./Tools";
import { ChapterList, useChapters } from "./ChapterList";
import { inYouziBook, isChapter, type Chapter, type HandbookRequest } from "./nav";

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
  // only the prompts listed here: the 助手 with their own 手册 show theirs there
  const upgraded = useHandbook().data?.prompts.some((p) => p.base != null && inYouziBook.owner(p.owner)) ?? false;
  const chapters = useChapters();
  usePageContext({ module: "youzi", page: `手册 · ${chapters.list.find((c) => c.value === shown)?.label ?? ""}` });
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader title="手册" />
      <div className="flex min-h-0 flex-1 gap-6 px-8 pb-8">
        <ChapterList chapters={chapters} shown={shown} onPick={setChapter} dot={(c) => upgraded && (c === "prompts" || c === "agents")} />
        {FILL.includes(shown) ? (
          <section className="flex min-w-0 flex-1 flex-col">{shown === "skills" ? <SkillsChapter /> : shown === "sides" ? <SideTemplatesChapter /> : <PromptTemplatesChapter />}</section>
        ) : (
          <section className="-m-1 min-w-0 flex-1 overflow-y-auto p-1">
            {shown === "tools" && <ToolsChapter />}
            {shown === "prompts" && <PromptsChapter focus={focus} onFocused={() => setFocus(null)} />}
            {shown === "persona" && <PersonaChapter />}
            {shown === "memo" && <MemoChapter />}
            {shown === "agents" && <AgentsChapter />}
            {shown === "whole" && <WholeChapter />}
            {shown === "presets" && <PresetsChapter />}
            {shown === "places" && <PlacesChapter />}
            {shown === "services" && (
              <>
                <ServicesChapter />
                <DataChapter />
                <McpChapter />
              </>
            )}
            {shown === "privacy" && <PrivacyChapter />}
          </section>
        )}
      </div>
    </div>
  );
}
