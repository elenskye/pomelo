// 柚子 → 手册 → 每处的预设 (2.0 P8): every place that calls a model, each with its 预设. Each picker reads and writes what
// that place's own page does (same command, same query key), so a change here shows there and back. Left out: 子对话 (per
// conversation), the 定时任务 (年度总结 included: their only setter saves the whole task) and the 助手 with their own 手册
// (nav.ts `OWN_BOOKS`: Translator's and DevJanitor's pickers are there, AssistantBook.tsx; the others' are on their 手册 page
// already). The 子代理 chapter's cards use the same pickers (AgentPresets), so the two stay one value. Two columns when
// the chapter is wide (Columns.tsx).
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { errorText, useToast } from "@/shared/feedback";
import { Row, Section } from "@/shared/sections";
import { BRIEF_KEY, HANDBOOK_KEY, selectedLabel, useBrief, useHandbook, useRefreshStatus, useYouziStatus, youziApi } from "../api";
import { ProfilePicker, profileOptions } from "../ModelMenu";
import { useTranslator } from "../assistants/translator";
import { AGENT_KEY, janitorApi } from "../assistants/janitorApi";
import { IMPORTER_KEY, importerApi, type ImporterSettings } from "@/modules/finance/importApi";
import { Columns } from "./Columns";
import { HelperPicker, TidyPicker } from "./Local";

export function PlacesChapter() {
  // weights: rows plus the title
  return (
    <Columns
      items={[
        {
          key: "talk",
          weight: 4,
          node: (
            <Section title="对话">
              <Row label="主对话">
                <MainPicker />
              </Row>
              <Row label="整理">
                <TidyPicker block />
              </Row>
            </Section>
          ),
        },
        {
          key: "helpers",
          weight: 4,
          node: (
            <Section title="帮手">
              <Row label="写">
                <HelperPicker which="write" block />
              </Row>
              <Row label="填">
                <HelperPicker which="fill" block />
              </Row>
            </Section>
          ),
        },
        {
          key: "agents",
          weight: 3,
          node: (
            <Section title="子代理">
              <Row label="Worker">
                <Worker block />
              </Row>
            </Section>
          ),
        },
        {
          key: "timed",
          weight: 3,
          node: (
            <Section title="定时">
              <Row label="今日简报">
                <BriefPicker />
              </Row>
            </Section>
          ),
        },
        {
          key: "assistants",
          weight: 3,
          node: (
            <Section title="助手">
              <Row label="Importer">
                <ImporterPicker block />
              </Row>
            </Section>
          ),
        },
      ]}
    />
  );
}

const PICKED = ["helper-write", "helper-fill", "tidy", "worker", "translate", "janitor", "importer"];
/** Whether a 子代理 card (or an assistant's 手册) can pick its 预设 (Atlas can't: 年度总结 is a 定时任务, saved whole). */
export const agentPicks = (id: string) => PICKED.includes(id);

/** 手册 → 子代理: a card's 预设, and an assistant's 手册 (AssistantBook.tsx) — the same pickers as this chapter's (same
 *  command, same query key). */
export function AgentPresets(props: { id: string }) {
  switch (props.id) {
    case "helper-write":
      return <HelperPicker which="write" block />;
    case "helper-fill":
      return <HelperPicker which="fill" block />;
    case "tidy":
      return <TidyPicker block />;
    case "worker":
      return <Worker block />;
    case "translate":
      return <TranslatorPicker block />;
    case "janitor":
      return <JanitorPicker block />;
    case "importer":
      return <ImporterPicker block />;
  }
  return null;
}

/** 柚子现在选的: the top bar's ModelMenu (locked while the local model is starting or stopping, as there). */
function MainPicker() {
  const s = useYouziStatus().data;
  const refresh = useRefreshStatus();
  const toast = useToast();
  if (!s) return null;
  if (s.local.working) return <span className="text-muted-foreground">{selectedLabel(s).title}</span>;
  return <ProfilePicker block label="主对话 · 预设" value={s.selection} onChange={(choice) => choice && void youziApi.select(choice).then(refresh, (e) => toast(errorText(e), "error"))} />;
}

/** Worker's preset (delegate.rs `WORKER_PREF`; null = 柚子现在选的), its value from the 手册's list. */
function Worker(props: { block?: boolean }) {
  const qc = useQueryClient();
  const toast = useToast();
  const book = useHandbook().data;
  if (!book) return null;
  const set = (m: string | null) => void youziApi.workerProfile(m).then(() => qc.invalidateQueries({ queryKey: HANDBOOK_KEY }), (e) => toast(errorText(e), "error"));
  return <ProfilePicker label="Worker · 预设" follow="柚子现在选的" value={book.agents.find((a) => a.id === "worker")?.profiles[0]?.code ?? null} onChange={set} block={props.block} />;
}

/** 今日简报: as 定时's BriefEditor. */
function BriefPicker() {
  const qc = useQueryClient();
  const toast = useToast();
  const b = useBrief().data;
  if (!b) return null;
  return <ProfilePicker block label="今日简报 · 预设" follow="柚子现在选的" value={b.model} onChange={(m) => void youziApi.briefSet(b.enabled, m).then((v) => qc.setQueryData(BRIEF_KEY, v), (e) => toast(errorText(e), "error"))} />;
}

/** Translator: its page's (and the 速记小窗's) own settings hook. */
function TranslatorPicker(props: { block?: boolean }) {
  const { settings, change } = useTranslator();
  if (!settings) return null;
  return <ProfilePicker block={props.block} label="Translator · 预设" follow="柚子现在选的" value={settings.model} onChange={(model) => change({ ...settings, model })} />;
}

/** DevJanitor's Agent: as its Agent tab. */
function JanitorPicker(props: { block?: boolean }) {
  const qc = useQueryClient();
  const toast = useToast();
  const agent = useQuery({ queryKey: AGENT_KEY, queryFn: janitorApi.agent }).data;
  if (!agent) return null;
  return <ProfilePicker block={props.block} label="DevJanitor · 预设" follow="柚子现在选的" value={agent.choice.model} onChange={(model) => void janitorApi.agentSet({ model }).then((v) => qc.setQueryData(AGENT_KEY, v), (e) => toast(errorText(e), "error"))} />;
}

/** Importer (收支 → 导入): cloud presets only; none saved shows the first, as its panel does. */
function ImporterPicker(props: { block?: boolean }) {
  const qc = useQueryClient();
  const toast = useToast();
  const status = useYouziStatus().data;
  const settings = useQuery({ queryKey: IMPORTER_KEY, queryFn: importerApi.settings }).data;
  if (!settings) return null;
  const models = profileOptions(status, true);
  const value = [settings.model].find((m) => m && models.some((x) => x.value === m)) ?? models[0]?.value ?? null;
  const save = (model: string) => {
    const next: ImporterSettings = { ...settings, model };
    qc.setQueryData(IMPORTER_KEY, next);
    importerApi.save(next).then((saved) => qc.setQueryData(IMPORTER_KEY, saved), (e) => toast(errorText(e), "error"));
  };
  return <ProfilePicker block={props.block} cloudOnly label="Importer · 预设" value={value} onChange={(m) => m && save(m)} />;
}
