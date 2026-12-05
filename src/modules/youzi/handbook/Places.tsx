// 柚子 → 手册 → 每处的预设 (2.0 P8): every place that calls a model, each with its 模型预设. Each picker reads and writes what
// that place's own page does (same command, same query key), so a change here shows there and back. Left out: 子对话 (per
// conversation) and the 定时任务 (年度总结 included: their only setter saves the whole task).
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { errorText, useToast } from "@/shared/feedback";
import { Row, Section } from "@/settings/layout";
import { BRIEF_KEY, HANDBOOK_KEY, selectedLabel, useBrief, useRefreshStatus, useYouziStatus, youziApi } from "../api";
import { ProfilePicker, profileOptions } from "../ModelMenu";
import { useTranslator } from "../assistants/translator";
import { PUB2MD_KEY } from "../assistants/Pub2md";
import { AGENT_KEY } from "../assistants/Janitor";
import { janitorApi } from "../assistants/janitorApi";
import { ModelRow } from "../assistants/ModelRow";
import { SEEKER_FEATURES } from "../assistants/Seeker";
import { SEEKER_KEY, seekerApi, type SeekerSettings } from "../assistants/seekerApi";
import { flushSeekerDraft } from "../assistants/seekerDraft";
import { useRaterOptions } from "../assistants/Rater";
import { RATER_FEATURES, type RaterChoice, type RaterFeature } from "../assistants/raterApi";
import { IMPORTER_KEY, importerApi, type ImporterSettings } from "@/modules/finance/importApi";
import { WorkerPicker } from "./HandbookPage";
import { HelperPicker, TidyPicker } from "./Local";

export function PlacesChapter() {
  return (
    <>
      <Section title="对话">
        <Row label="主对话">
          <MainPicker />
        </Row>
        <Row label="整理">
          <TidyPicker block />
        </Row>
      </Section>
      <Section title="帮手">
        <Row label="写">
          <HelperPicker which="write" block />
        </Row>
        <Row label="填">
          <HelperPicker which="fill" block />
        </Row>
      </Section>
      <Section title="子代理">
        <Row label="Worker">
          <Worker />
        </Row>
      </Section>
      <Section title="定时">
        <Row label="今日简报">
          <BriefPicker />
        </Row>
      </Section>
      <Section title="助手">
        <Row label="Translator">
          <TranslatorPicker />
        </Row>
        <Row label="DevJanitor">
          <JanitorPicker />
        </Row>
        <Row label="Importer">
          <ImporterPicker />
        </Row>
      </Section>
      <Pub2mdSection />
      <SeekerSection />
      <RaterSection />
    </>
  );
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

/** Worker: the 子代理 chapter's picker (its value from the 手册's list). */
function Worker() {
  const book = useQuery({ queryKey: HANDBOOK_KEY, queryFn: youziApi.handbook }).data;
  if (!book) return null;
  return <WorkerPicker block value={book.agents.find((a) => a.id === "worker")?.profiles[0]?.code ?? null} />;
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
function TranslatorPicker() {
  const { settings, change } = useTranslator();
  if (!settings) return null;
  return <ProfilePicker block label="Translator · 预设" follow="柚子现在选的" value={settings.model} onChange={(model) => change({ ...settings, model })} />;
}

/** DevJanitor's Agent: as its Agent tab. */
function JanitorPicker() {
  const qc = useQueryClient();
  const toast = useToast();
  const agent = useQuery({ queryKey: AGENT_KEY, queryFn: janitorApi.agent }).data;
  if (!agent) return null;
  return <ProfilePicker block label="DevJanitor · 预设" follow="柚子现在选的" value={agent.choice.model} onChange={(model) => void janitorApi.agentSet({ model }).then((v) => qc.setQueryData(AGENT_KEY, v), (e) => toast(errorText(e), "error"))} />;
}

/** Importer (收支 → 导入): cloud presets only; none saved shows the first, as its panel does. */
function ImporterPicker() {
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
  return <ProfilePicker block cloudOnly label="Importer · 预设" value={value} onChange={(m) => m && save(m)} />;
}

/** Pub2MD: Worker, Supervisor and the cloud 备用, as its 设置 tab. */
function Pub2mdSection() {
  const qc = useQueryClient();
  const toast = useToast();
  const data = useQuery({ queryKey: PUB2MD_KEY, queryFn: youziApi.pub2md }).data;
  if (!data) return null;
  const s = data.settings;
  const set = (patch: Partial<typeof s>) => void youziApi.pub2mdSettings({ ...s, ...patch }).then((v) => qc.setQueryData(PUB2MD_KEY, v), (e) => toast(errorText(e), "error"));
  return (
    <Section title="Pub2MD">
      <Row label="Worker">
        <ProfilePicker block label="Pub2MD · Worker" follow="柚子现在选的" value={s.worker} onChange={(worker) => set({ worker })} />
      </Row>
      <Row label="Supervisor">
        <ProfilePicker block label="Pub2MD · Supervisor" follow="柚子现在选的" value={s.supervisor} onChange={(supervisor) => set({ supervisor })} />
      </Row>
      <Row label="备用">
        <ProfilePicker block cloudOnly label="Pub2MD · 备用" follow="不用" value={s.backup || null} onChange={(v) => set({ backup: v ?? "" })} />
      </Row>
    </Section>
  );
}

/** Seeker: 默认, then each function (跟默认 or its own), as its 设置 tab (the draft saved first, as there). */
function SeekerSection() {
  const qc = useQueryClient();
  const toast = useToast();
  const data = useQuery({ queryKey: SEEKER_KEY, queryFn: seekerApi.workspace }).data;
  if (!data) return null;
  const settings = data.catalog.settings;
  const setting = (patch: Partial<SeekerSettings>) =>
    void flushSeekerDraft(qc)
      .then((ok) => (ok ? seekerApi.settings({ ...settings, ...patch }) : Promise.reject("草稿没保存上")))
      .then((v) => qc.setQueryData(SEEKER_KEY, v), (e) => toast(errorText(e), "error"));
  return (
    <Section title="Seeker">
      <ModelRow label="默认" name="Seeker" choice={settings} onChange={(c) => setting({ ...c })} />
      {SEEKER_FEATURES.flatMap(([, rows]) => rows).map(([kind, label]) => (
        <ModelRow
          key={kind}
          label={label}
          choice={settings.features[kind] ?? null}
          fallback={settings}
          onChange={(c) => {
            const features = { ...settings.features };
            if (c) features[kind] = c;
            else delete features[kind];
            setting({ features });
          }}
        />
      ))}
    </Section>
  );
}

/** Rater: 默认, then each function, with its settings page's own hook. */
function RaterSection() {
  const { options: o, set } = useRaterOptions();
  const setFeature = (f: RaterFeature, choice: RaterChoice | null) => {
    const features = { ...o.features };
    if (choice) features[f] = choice;
    else delete features[f];
    set({ ...o, features });
  };
  return (
    <Section title="Rater">
      <ModelRow label="默认" name="Rater" choice={o} onChange={(c) => set({ ...o, ...c })} />
      {RATER_FEATURES.map(([f, label]) => (
        <ModelRow key={f} label={label} choice={o.features[f] ?? null} fallback={o} onChange={(c) => setFeature(f, c)} />
      ))}
    </Section>
  );
}
