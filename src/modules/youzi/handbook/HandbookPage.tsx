// 柚子手册 (2.0 P1, read only except the settings that moved here): a 列表型 page — the chapters on the left, the chosen
// one on the right. 工具, 提示词 and 子代理 read Rust's lists (`youzi_handbook`: youzi/tools/, prompts.rs), so they are
// what the program really has; 技能 is the old 插件库; 预设, 本机服务, 隐私, 数据 are what was 设置 → 柚子 and 设置 → 模型预设;
// 人格 (2.0 P3) edits the persona; 记忆本 (2.0 P5, Memo.tsx); 子对话模板 and 提示词模板 (2.0 P6: SideTemplates.tsx,
// PromptTemplates.tsx); 看全文 (2.0 P4) shows what the main conversation's next message sends, block by block. The chapter open last is remembered; other pages open
// one with the location's state (nav.ts).
import { useEffect, useState, type CSSProperties, type ReactNode } from "react";
import { useLocation, useNavigate } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { errorText, useToast } from "@/shared/feedback";
import { ChevronDown, ChevronRight, CircleCheck, Eye, Hammer, Lock } from "@/shared/icons";
import { Tip } from "@/shared/handParts";
import { PageHeader, Picked } from "@/shared/ui";
import { Section } from "@/settings/layout";
import { HANDBOOK_KEY, useYouziUi, youziApi, type HandbookAgent, type HandbookPrompt, type HandbookTool, type ToolEffect } from "../api";
import { MemoChapter } from "../Memo";
import { ProfilePicker } from "../ModelMenu";
import { FlowChart, SkillsChapter } from "../Plugins";
import { DataChapter, HelperPicker, PrivacyChapter, ServicesChapter, TidyPicker } from "./Local";
import { PersonaChapter } from "./Persona";
import { PromptTemplatesChapter } from "./PromptTemplates";
import { SideTemplatesChapter } from "./SideTemplates";
import { ProfilesPage } from "./Presets";
import { WholeChapter } from "./Whole";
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
                {c.label}
              </button>
            ))}
          </div>
        </nav>
        {FILL.includes(shown) ? (
          <section className="flex min-w-0 flex-1 flex-col">{shown === "skills" ? <SkillsChapter /> : shown === "sides" ? <SideTemplatesChapter /> : <PromptTemplatesChapter />}</section>
        ) : (
          <section className="-m-1 min-w-0 flex-1 overflow-y-auto p-1">
            {shown === "tools" && <ToolsChapter />}
            {shown === "prompts" && <PromptsChapter />}
            {shown === "persona" && <PersonaChapter />}
            {shown === "memo" && <MemoChapter />}
            {shown === "agents" && <AgentsChapter />}
            {shown === "whole" && <WholeChapter />}
            {shown === "presets" && <ProfilesPage />}
            {shown === "services" && <ServicesChapter />}
            {shown === "privacy" && <PrivacyChapter />}
            {shown === "data" && <DataChapter />}
          </section>
        )}
      </div>
    </div>
  );
}

const useHandbook = () => useQuery({ queryKey: HANDBOOK_KEY, queryFn: youziApi.handbook }).data;

// ---------- 工具 ----------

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

const chip = (tint: string, text: string) => (
  <span key={`${tint}:${text}`} className={`pm-chip pm-cat-${tint} whitespace-nowrap`}>
    {text}
  </span>
);

function ToolsChapter() {
  const book = useHandbook();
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
                <span key={f.name} title={f.ask || undefined} className={`rounded-full border px-2 py-0.5 ${f.required ? "" : "text-muted-foreground"}`}>
                  {f.label}
                  {f.required && <span className="text-destructive"> *</span>}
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

// ---------- 提示词 ----------

function PromptsChapter() {
  const book = useHandbook();
  if (!book) return null;
  return (
    <>
      {book.owners.map((o) => {
        const list = book.prompts.filter((p) => p.owner === o);
        if (!list.length) return null;
        return (
          <Section key={o} title={o}>
            {list.map((p) => (
              <PromptRow key={p.key} prompt={p} />
            ))}
          </Section>
        );
      })}
    </>
  );
}

function PromptText(props: { prompt: HandbookPrompt }) {
  const p = props.prompt;
  return (
    <div className="space-y-2">
      {p.slots.length > 0 && <div className="flex flex-wrap gap-1.5">{p.slots.map((s) => chip("yuzu", s))}</div>}
      <pre className="selectable max-h-[60vh] overflow-y-auto rounded-control bg-muted/50 px-3 py-2 font-mono text-xs leading-relaxed whitespace-pre-wrap">{p.text}</pre>
    </div>
  );
}

function PromptRow(props: { prompt: HandbookPrompt }) {
  const p = props.prompt;
  const [open, setOpen] = useState(false);
  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <div className="border-b last:border-b-0">
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex w-full items-center gap-3 px-4 py-2.5 text-left outline-none hover:bg-muted/40 focus-visible:ring-2 focus-visible:ring-ring">
        <Chevron size={14} className="shrink-0 text-muted-foreground" />
        <span className="min-w-0 flex-1 truncate">{p.name}</span>
        {!p.editable && <Lockish />}
      </button>
      {open && (
        <div className="px-4 pt-1 pb-4 pl-[38px]">
          <PromptText prompt={p} />
        </div>
      )}
    </div>
  );
}

/** 「只读」: a small lock (P8 makes the editable ones editable). */
function Lockish() {
  return (
    <span className="pm-tip-host inline-flex shrink-0 text-muted-foreground" aria-label="只读">
      <Lock size={13} />
      <Tip>只读</Tip>
    </span>
  );
}

// ---------- 子代理 ----------

function AgentsChapter() {
  const book = useHandbook();
  if (!book) return null;
  return (
    <div className="grid gap-4 xl:grid-cols-2">
      {book.agents.map((a) => (
        <AgentCard key={a.id} agent={a} prompts={book.prompts} tools={book.tools} />
      ))}
    </div>
  );
}

function AgentCard(props: { agent: HandbookAgent; prompts: HandbookPrompt[]; tools: HandbookTool[] }) {
  const a = props.agent;
  const [prompt, setPrompt] = useState<string | null>(null);
  const helper = a.id === "helper-write" ? "write" : a.id === "helper-fill" ? "fill" : null;
  const shownPrompt = props.prompts.find((p) => p.key === prompt);
  return (
    <div className="space-y-3 rounded-card border bg-card px-4 py-3 text-sm">
      <p className="font-bold">{a.name}</p>
      <Line label="预设">
        {helper ? (
          <HelperPicker which={helper} />
        ) : a.id === "tidy" ? (
          <TidyPicker />
        ) : a.id === "worker" ? (
          <WorkerPicker value={a.profiles[0]?.code ?? null} />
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
                <button
                  key={k}
                  type="button"
                  aria-pressed={prompt === k}
                  onClick={() => setPrompt(prompt === k ? null : k)}
                  className="pm-chip pm-cat-yuzu outline-none focus-visible:ring-2 focus-visible:ring-ring"
                  style={prompt === k ? ({ boxShadow: "inset 0 0 0 1.6px var(--color-pen)" } as CSSProperties) : undefined}
                >
                  {p?.name ?? k}
                </button>
              );
            })}
          </span>
        </Line>
      )}
      {shownPrompt && <PromptText prompt={shownPrompt} />}
      {a.tools.length > 0 && (
        <Line label="工具">
          <span className="flex flex-wrap gap-1.5">{a.tools.map((n) => chip("mint", props.tools.find((t) => t.name === n)?.label ?? n))}</span>
        </Line>
      )}
      {a.flow.length > 0 && (
        <Line label="流程">
          <FlowChart flow={a.flow} />
        </Line>
      )}
    </div>
  );
}

/** Worker's preset (delegate.rs `WORKER_PREF`; null = 柚子现在选的). */
function WorkerPicker(props: { value: string | null }) {
  const qc = useQueryClient();
  const toast = useToast();
  const set = (m: string | null) => void youziApi.workerProfile(m).then(() => qc.invalidateQueries({ queryKey: HANDBOOK_KEY }), (e) => toast(errorText(e), "error"));
  return <ProfilePicker label="Worker" follow="柚子现在选的" value={props.value} onChange={set} />;
}

function Line(props: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-start gap-3">
      <span className="w-12 shrink-0 pt-0.5 text-xs text-muted-foreground">{props.label}</span>
      <div className="min-w-0 flex-1">{props.children}</div>
    </div>
  );
}
