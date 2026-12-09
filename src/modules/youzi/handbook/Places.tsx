// 柚子 → 手册 → 每处的预设 (2.0 P8): every place that calls a model, each with its 预设. Each picker reads and writes what
// that place's own page does (same command, same query key), so a change here shows there and back. Left out: 子对话 (per
// conversation) and the 定时任务 (年度总结 included: their only setter saves the whole task). The 子代理 chapter's cards use
// the same pickers (AgentPresets), so the two stay one value. Two columns when the chapter is wide (Columns.tsx).
import type { ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { errorText, useToast } from "@/shared/feedback";
import { Row, Section } from "@/shared/sections";
import { BRIEF_KEY, HANDBOOK_KEY, selectedLabel, useBrief, useHandbook, useRefreshStatus, useYouziStatus, youziApi } from "../api";
import { ProfilePicker, profileOptions } from "../ModelMenu";
import { useTranslator } from "../assistants/translator";
import { PUB2MD_KEY } from "../assistants/Pub2md";
import { AGENT_KEY } from "../assistants/Janitor";
import { janitorApi } from "../assistants/janitorApi";
import { SEEKER_FEATURES } from "../assistants/Seeker";
import { SEEKER_KEY, seekerApi, type SeekerSettings } from "../assistants/seekerApi";
import { flushSeekerDraft } from "../assistants/seekerDraft";
import { useRaterOptions } from "../assistants/Rater";
import { RATER_FEATURES, type RaterChoice, type RaterFeature } from "../assistants/raterApi";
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
          weight: 5,
          node: (
            <Section title="助手">
              <Row label="Translator">
                <TranslatorPicker block />
              </Row>
              <Row label="DevJanitor">
                <JanitorPicker block />
              </Row>
              <Row label="Importer">
                <ImporterPicker block />
              </Row>
            </Section>
          ),
        },
        { key: "pub2md", weight: 5, node: <Pub2mdPickers lay={ROWS} /> },
        { key: "seeker", weight: 3 + SEEKER_FEATURES.flatMap(([, rows]) => rows).length, node: <SeekerPickers lay={ROWS} /> },
        { key: "rater", weight: 3 + RATER_FEATURES.length, node: <RaterPickers lay={ROWS} /> },
      ]}
    />
  );
}

/** How an assistant's several pickers are laid out: this chapter's rows in a section, or lines on a 子代理 card. */
type Lay = { row: (label: string, picker: ReactNode) => ReactNode; group: (title: string, rows: ReactNode) => ReactNode };
const ROWS: Lay = {
  row: (label, picker) => (
    <Row key={label} label={label}>
      {picker}
    </Row>
  ),
  group: (title, rows) => <Section title={title}>{rows}</Section>,
};
const LINES: Lay = {
  row: (label, picker) => (
    <div key={label} className="flex items-center gap-2">
      <span className="w-24 shrink-0 truncate text-xs text-muted-foreground">{label}</span>
      <div className="min-w-0 flex-1">{picker}</div>
    </div>
  ),
  group: (_, rows) => <div className="flex flex-col gap-1.5">{rows}</div>,
};

const PICKED = ["helper-write", "helper-fill", "tidy", "worker", "translate", "janitor", "importer", "pub2md", "seeker", "rater"];
/** Whether a 子代理 card can pick its 预设 here (Atlas can't: 年度总结 is a 定时任务, saved whole). */
export const agentPicks = (id: string) => PICKED.includes(id);

/** 手册 → 子代理: a card's 预设 — the same pickers as this chapter's (same command, same query key). */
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
    case "pub2md":
      return <Pub2mdPickers lay={LINES} />;
    case "seeker":
      return <SeekerPickers lay={LINES} />;
    case "rater":
      return <RaterPickers lay={LINES} />;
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

/** Pub2MD: Worker, Supervisor and the cloud 备用, as its 设置 tab. */
function Pub2mdPickers(props: { lay: Lay }) {
  const qc = useQueryClient();
  const toast = useToast();
  const data = useQuery({ queryKey: PUB2MD_KEY, queryFn: youziApi.pub2md }).data;
  if (!data) return null;
  const s = data.settings;
  const set = (patch: Partial<typeof s>) => void youziApi.pub2mdSettings({ ...s, ...patch }).then((v) => qc.setQueryData(PUB2MD_KEY, v), (e) => toast(errorText(e), "error"));
  const { row, group } = props.lay;
  return group(
    "Pub2MD",
    <>
      {row("Worker", <ProfilePicker block label="Pub2MD · Worker" follow="柚子现在选的" value={s.worker} onChange={(worker) => set({ worker })} />)}
      {row("Supervisor", <ProfilePicker block label="Pub2MD · Supervisor" follow="柚子现在选的" value={s.supervisor} onChange={(supervisor) => set({ supervisor })} />)}
      {row("备用", <ProfilePicker block cloudOnly label="Pub2MD · 备用" follow="不用" value={s.backup || null} onChange={(v) => set({ backup: v ?? "" })} />)}
    </>,
  );
}

type ModelChoice = { model: string | null };
/** One AI function's preset, as the assistants' settings pages' ModelRow: 跟默认 when there is a `fallback`. */
const choicePicker = (name: string, choice: ModelChoice | null, onChange: (c: ModelChoice | null) => void, fallback?: ModelChoice) => (
  <ProfilePicker block label={`${name} · 预设`} follow={fallback ? "跟默认" : "柚子现在选的"} markGone={!!fallback} value={choice?.model ?? null} onChange={(model) => onChange(fallback && !model ? null : { model })} />
);

/** Seeker: 默认, then each function (跟默认 or its own), as its 设置 tab (the draft saved first, as there). */
function SeekerPickers(props: { lay: Lay }) {
  const qc = useQueryClient();
  const toast = useToast();
  const data = useQuery({ queryKey: SEEKER_KEY, queryFn: seekerApi.workspace }).data;
  if (!data) return null;
  const settings = data.catalog.settings;
  const setting = (patch: Partial<SeekerSettings>) =>
    void flushSeekerDraft(qc)
      .then((ok) => (ok ? seekerApi.settings({ ...settings, ...patch }) : Promise.reject("草稿没保存上")))
      .then((v) => qc.setQueryData(SEEKER_KEY, v), (e) => toast(errorText(e), "error"));
  const feature = (kind: string, c: ModelChoice | null) => {
    const features = { ...settings.features };
    if (c) features[kind] = c;
    else delete features[kind];
    setting({ features });
  };
  const { row, group } = props.lay;
  return group(
    "Seeker",
    <>
      {row("默认", choicePicker("Seeker", settings, (c) => setting({ ...c })))}
      {SEEKER_FEATURES.flatMap(([, rows]) => rows).map(([kind, label]) => row(label, choicePicker(label, settings.features[kind] ?? null, (c) => feature(kind, c), settings)))}
    </>,
  );
}

/** Rater: 默认, then each function, with its settings page's own hook. */
function RaterPickers(props: { lay: Lay }) {
  const { options: o, set } = useRaterOptions();
  const setFeature = (f: RaterFeature, choice: RaterChoice | null) => {
    const features = { ...o.features };
    if (choice) features[f] = choice;
    else delete features[f];
    set({ ...o, features });
  };
  const { row, group } = props.lay;
  return group(
    "Rater",
    <>
      {row("默认", choicePicker("Rater", o, (c) => set({ ...o, ...c })))}
      {RATER_FEATURES.map(([f, label]) => row(label, choicePicker(label, o.features[f] ?? null, (c) => setFeature(f, c as RaterChoice | null), o)))}
    </>,
  );
}
