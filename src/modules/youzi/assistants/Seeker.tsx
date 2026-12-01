import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Plus, Sparkles, Trash2, X } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { InlineMd } from "@/shared/InlineMd";
import { Modal } from "@/shared/Modal";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { Button, EmptyState, Field, RefreshButton, SearchInput, Segmented, TextArea, TextInput } from "@/shared/ui";
import { ModelRow } from "./ModelRow";
import { useYouziStatus } from "../api";
import { SeekerApplications, SeekerDossiers, SeekerImportDialog, SeekerMaterials, SeekerRules, choosable } from "./SeekerLibrary";
import { SeekerHistory } from "./SeekerHistory";
import { SeekerExportDialog } from "./SeekerOutput";
import { ResumeEditor, ResumePreview } from "./SeekerResume";
import { SUMMARY, SeekerDiff, SeekerSort, draftText, recordText } from "./SeekerParts";
import { SeekerJobPicker, SeekerKnowledgeSettings } from "./SeekerJob";
import { useSeekerFiles } from "./SeekerFiles";
import { flushSeekerDraft, queueSeekerDraft, useSeekerDraft } from "./seekerDraft";
import { SeekerJobLine, dropSeekerJob, seekerJobKey, startSeekerJob, useSeekerJobs } from "./seekerJobs";
import { ON_DRAFT, SEEKER_FILES_KEY, SEEKER_JOB_RESUMES_KEY, groupName, SEEKER_KEY, SEEKER_KNOWLEDGE_KEY, deskOf, draftLang, pageLang, seekerApi, type SeekerCatalog, type SeekerEdit, type SeekerEntry, type SeekerForm, type SeekerHeader, type SeekerImport, type SeekerLang, type SeekerReviewed, type SeekerSelection, type SeekerWorkspace, type SourceChange } from "./seekerApi";
import { useSubNav, useSubPage } from "@/app/subpage";
import { Row, Section } from "@/settings/layout";
import { Switch } from "@/shared/ui";
import { PickRow } from "./select";

type Tab = "resume" | "library" | "dossiers" | "rules" | "apply" | "history" | "settings";
/** The sub-pages that follow 中文 / English (档案 and 网申 are both languages'). */
const BY_LANG: Tab[] = ["resume", "library", "rules", "history", "settings"];
const entryText = (e: SeekerEntry) => [e.time, e.name, e.role, e.location, e.note, ...e.points.map((p) => p.text)].filter(Boolean).join("\n");
const EMPTY: SeekerCatalog = { records: [], revisions: [], groups: [], settings: { model: null, features: {}, cloudAllowed: false } };
/** 设置: each AI function by where it is (Rust model.rs `FUNCTIONS`); each follows the default or has its own. */
const SEEKER_FEATURES: [string, [string, string][]][] = [["简历", [["select", "按 JD 推荐素材"], ["review", "审查整份简历"], ["polish", "润色要点"], ["summary", "按 JD 改写 Summary"]]], ["素材", [["material", "润色一条素材"]]]];
/** What a 审查 / 润色要点 / Summary left, for its line. */
function reviewed(kind: string, r: SeekerReviewed): string {
  const skipped = r.skipped ? `（${r.skipped} 条对不上，略过了）` : "";
  if (kind === "review") return `审查好了：${r.added ? `${r.added} 条批注` : "没有要改的地方"}${skipped}`;
  if (kind === "polish") return `润色好了：${r.added ? `${r.added} 张修改卡片` : "这几条不用改"}${skipped}`;
  return r.added ? "改写好了，卡片在 Summary 下面" : "Summary 不用改";
}

export function SeekerPage() {
  const qc = useQueryClient();
  const toast = useToast();
  const [confirm, confirmDialog] = useConfirm();
  const view = useQuery({ queryKey: SEEKER_KEY, queryFn: seekerApi.workspace });
  const files = useSeekerFiles();
  const local = useSeekerDraft();
  const [tab, setTab] = useSubPage<Tab>("seeker");
  const [mode, setMode] = useState<"edit" | "diff" | "preview">("edit");
  const [drawer, setDrawer] = useState<"materials" | "assistant" | null>(null);
  const [busy, setBusy] = useState(false);
  const lock = useRef(false);
  const [edit, setEdit] = useState<SeekerEdit | null>(null);
  const [headers, setHeaders] = useState<SeekerHeader[] | null>(null);
  const [editError, setEditError] = useState<string | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [selections, setSelections] = useState<SeekerSelection[]>([]);
  const [filter, setFilter] = useState("");
  const [category, setCategory] = useState("全部");
  const [preview, setPreview] = useState<SeekerImport | null>(null);
  const [sourceChanges, setSourceChanges] = useState<SourceChange[] | null>(null);
  const jobs = useSeekerJobs();
  // the job whose 选材 / 润色 result is open
  const [viewing, setViewing] = useState<string | null>(null);
  // the 批注 whose edits go in on 确认修改
  const [picks, setPicks] = useState<Set<string>>(new Set());
  const [request, setRequest] = useState("");
  const [exporting, setExporting] = useState(false);
  const data = view.data;
  const lang = pageLang(data);
  const desk = data ? deskOf(data, lang) : null;
  // typed text not saved yet belongs to the draft of its own language
  const draft = (local.draft && draftLang(local.draft) === lang ? local.draft : null) ?? desk?.draft ?? null;
  const catalog = data?.catalog ?? EMPTY;
  const settings = catalog.settings;
  const profiles = useYouziStatus().data?.profiles.length ?? 0;
  const hasModel = (_kind: string) => profiles > 0;
  const flush = () => flushSeekerDraft(qc);
  // its pages are the folder tabs on the paper's top edge (the draft is saved first)
  useSubNav("seeker", (v) => {
    void flush();
    setTab(v as Tab);
    setDrawer(null);
  });
  /** ↻: what the page shows from the folder (cv/, material/, knowledge/: files, companies, a job's résumés),
   * read again; the draft is saved first. */
  const reread = async () => {
    if (!(await flush())) return toast("草稿没保存上，请重试", "error");
    await Promise.all([SEEKER_FILES_KEY, SEEKER_KNOWLEDGE_KEY, SEEKER_JOB_RESUMES_KEY, ["youzi", "seeker", "company"]].map((queryKey) => qc.invalidateQueries({ queryKey })));
    await qc.invalidateQueries({ queryKey: SEEKER_KEY, exact: true });
  };
  useEffect(() => () => { void flushSeekerDraft(qc); }, [qc]);
  useEffect(() => { setSelected(new Set()); }, [desk?.draft]);
  useEffect(() => { setSelections([]); setCategory("全部"); setMode("edit"); setViewing(null); setPicks(new Set()); }, [lang]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.metaKey && e.key.toLowerCase() === "s") { e.preventDefault(); void flushSeekerDraft(qc); }
      // Flush before the app handles undo; pending typed text must not overwrite the undone result.
      if (e.metaKey && e.key.toLowerCase() === "z" && !["INPUT", "TEXTAREA"].includes((e.target as HTMLElement).tagName) && !(e.target as HTMLElement).isContentEditable && (local.saving || local.error)) {
        e.preventDefault(); e.stopImmediatePropagation(); void flushSeekerDraft(qc).then((ok) => ok && toast("草稿已保存，再按一次撤销"));
      }
    };
    window.addEventListener("keydown", key, true);
    const leaving = (e: BeforeUnloadEvent) => { if (local.saving || local.error) { e.preventDefault(); e.returnValue = ""; void flushSeekerDraft(qc); } };
    window.addEventListener("beforeunload", leaving);
    return () => { window.removeEventListener("keydown", key, true); window.removeEventListener("beforeunload", leaving); };
  }, [qc, local.saving, local.error, toast]);
  const write = async (action: () => Promise<SeekerWorkspace>) => {
    if (lock.current) return false;
    lock.current = true; setBusy(true);
    try {
      if (!await flush()) { toast("草稿没保存上，请先点上面的「重试保存」", "error"); return false; }
      const next = await action(); qc.setQueryData(SEEKER_KEY, next); return true;
    } catch (e) { toast(errorText(e), "error"); return false; }
    finally { lock.current = false; setBusy(false); }
  };
  const begin = (value: SeekerEdit) => { setEditError(null); setEdit(value); };
  const create = async () => {
    if (draft && !await confirm({ title: "新建简历？", message: lang === "en" ? "从基本信息、Summary 和教育重新开始，当前草稿会被替换。" : "从基本信息和教育重新开始，当前草稿会被替换。" })) return;
    if (await write(() => seekerApi.newDraft(lang))) { setMode("edit"); setSelections([]); }
  };
  const assemble = async (replace: boolean) => {
    if (replace && draft && !await confirm({ title: "重新组装整份草稿？", message: "用所选素材重新组装，当前草稿会被替换。" })) return;
    if (await write(() => seekerApi.assemble(selections, replace, lang))) { setMode("edit"); setDrawer(null); }
  };
  // 润色要点: the points chosen on the page, by themselves or with their entry or section
  const chosen = draft ? draft.sections.flatMap((s) => s.entries.flatMap((e) => e.points.filter((p) => selected.has(s.id) || selected.has(e.id) || selected.has(p.id)).map((p) => p.id))) : [];
  const job = (kind: string, recordId: string | null = null) => jobs.find((j) => j.key === seekerJobKey(kind, lang, recordId));
  const running = (kind: string, recordId: string | null = null) => job(kind, recordId)?.state === "running";
  // runs on in the background (seekerJobs): leaving the page doesn't stop it or lose what comes back
  const run = async (kind: string, recordId: string | null = null) => {
    const points = kind === "polish" ? chosen : [];
    if (!await flush()) { toast("草稿没保存上，请先点上面的「重试保存」", "error"); return; }
    const ask = request;
    startSeekerJob({ kind, lang, recordId }, async () => {
      if (!ON_DRAFT.includes(kind)) return { message: kind === "select" ? "推荐好了" : "润色好了", suggestion: await seekerApi.suggest(kind, ask, lang, recordId) };
      const r = await seekerApi.review(kind, ask, lang, points);
      qc.setQueryData(SEEKER_KEY, r.workspace);
      return { message: reviewed(kind, r) };
    });
  };
  const importPreview = async () => {
    if (busy) return;
    setBusy(true);
    try { setPreview(await seekerApi.previewImport()); }
    catch (e) { toast(errorText(e), "error"); }
    finally { setBusy(false); }
  };
  if (view.isError) return <EmptyState title="Seeker 暂时打不开" hint={errorText(view.error)} action={<Button onClick={() => void view.refetch()}>重试</Button>} />;
  if (!data) return <EmptyState title="正在读取 Seeker…" />;
  const materials = catalog.records.filter((r) => r.kind === "material" && r.enabled && (r.lang ?? "cn") === lang);
  const isSummary = (id: string) => materials.some((r) => r.id === id && r.category === SUMMARY);
  // one Summary: choosing one lets go of the other
  const choose = (id: string) => setSelections(selections.some((s) => s.recordId === id) ? selections.filter((s) => s.recordId !== id) : [...selections.filter((s) => !(isSummary(id) && isSummary(s.recordId))), { recordId: id, pointIds: defaults(id) }]);
  const switchLang = (next: SeekerLang) => { if (next !== lang) void write(() => seekerApi.settings({ ...settings, lang: next })); };
  const defaults = (id: string) => data.choices?.find((s) => s.recordId === id)?.pointIds ?? [];
  const materialPanel = <><strong>选材</strong><SearchInput aria-label="搜索素材" value={filter} onChange={(e) => setFilter(e.target.value)} /><Dropdown block ariaLabel="素材类别" value={category} options={["全部", ...new Set(materials.map((r) => r.category))].map((c) => ({ value: c, label: c === "全部" ? c : groupName(catalog, "material", lang, c) }))} onChange={setCategory} /><div className="-m-1 min-h-0 flex-1 space-y-3 overflow-auto p-1">
    {!materials.length && <p className="py-5 text-sm text-muted-foreground">还没有素材</p>}{materials.filter((r) => (category === "全部" || r.category === category) && `${r.title} ${r.text} ${r.points.map((p) => p.text).join(" ")}`.toLowerCase().includes(filter.toLowerCase())).map((r) => { const picked = selections.find((s) => s.recordId === r.id); return <div key={r.id} className="space-y-1 rounded-control p-1" data-hand="field" data-seed={1419} data-sw={picked ? "2.4" : undefined}><PickRow on={!!picked} disabled={busy} onClick={() => choose(r.id)} className="items-center px-2 py-1.5 font-bold">{r.title}</PickRow>{picked && choosable(r).map((p) => <PickRow key={p.id} on={picked.pointIds.includes(p.id)} disabled={busy} onClick={() => setSelections(selections.map((s) => s.recordId !== r.id ? s : { ...s, pointIds: s.pointIds.includes(p.id) ? s.pointIds.filter((id) => id !== p.id) : [...s.pointIds, p.id] }))} className="px-2 py-1 text-xs"><span className="min-w-0"><InlineMd text={p.text} /></span></PickRow>)}</div>; })}</div><div className="flex flex-wrap gap-1"><Button variant="ghost" disabled={busy} onClick={() => setSelections([...selections.filter((s) => isSummary(s.recordId)), ...materials.filter((r) => r.category !== SUMMARY).map((r) => ({ recordId: r.id, pointIds: defaults(r.id) }))])}>全选</Button><Button variant="ghost" onClick={() => setSelections([])}>清空选材</Button></div><div className="flex gap-2"><Button disabled={busy || !selections.length} onClick={() => void assemble(false)}>增加</Button><Button disabled={busy || !selections.length} onClick={() => void assemble(true)}>重新组装</Button></div></>;
  const setting = (patch: Partial<typeof settings>) => void write(() => seekerApi.settings({ ...settings, ...patch }));
  const line = (kind: string, doing: string, failed: string) => <SeekerJobLine job={job(kind)} running={doing} failed={failed} view={() => setViewing(seekerJobKey(kind, lang))} retry={() => void run(kind)} />;
  const assistantPanel = <div className="flex flex-col gap-4">
    <strong>岗位与建议</strong>
    <SeekerJobPicker lang={lang} draft={draft} busy={busy} write={write} />
    <Field label="目标 JD"><TextArea aria-label="目标 JD" rows={6} value={draft?.jd ?? ""} disabled={!draft || busy} onChange={(e) => draft && queueSeekerDraft({ ...draft, jd: e.target.value }, qc)} /></Field>
    <fieldset disabled={busy} className="flex flex-col gap-4 border-t pt-4">
      <div className="flex flex-col gap-1"><Button className="justify-center" disabled={!draft || !hasModel("select") || !materials.length || running("select")} onClick={() => void run("select")}><Sparkles size={14} />按 JD 推荐素材</Button>{line("select", "正在推荐素材…", "推荐没成")}</div>
    </fieldset>
    <fieldset disabled={busy} className="flex flex-col gap-4 border-t pt-4">
      <Field label="本次要求"><TextArea aria-label="本次要求" rows={3} value={request} onChange={(e) => setRequest(e.target.value)} /></Field>
      <div className="flex flex-col gap-2">
        <div className="flex flex-col gap-1"><Button className="justify-center" disabled={!draft || !hasModel("review") || running("review")} onClick={() => void run("review")}>审查整份简历</Button>{line("review", "正在审查…", "审查没成")}</div>
        <div className="flex flex-col gap-1"><Button className="justify-center" disabled={!draft || !hasModel("polish") || !chosen.length || running("polish")} onClick={() => void run("polish")}>{chosen.length ? `润色所选要点（${chosen.length}）` : "润色要点"}</Button>{line("polish", "正在润色…", "润色没成")}</div>
        {lang === "en" && <div className="flex flex-col gap-1"><Button className="justify-center" disabled={!draft || !hasModel("summary") || !draft.sections.some((s) => s.category === SUMMARY && s.entries.length) || running("summary")} onClick={() => void run("summary")}>按 JD 改写 Summary</Button>{line("summary", "正在改写 Summary…", "改写没成")}</div>}
      </div>
    </fieldset>
  </div>;
  const notes = desk?.draft?.notes ?? [];
  const edits = notes.filter((n) => n.edit != null);
  const taking = edits.filter((n) => picks.has(n.id));
  const polishLine = (id: string) => <SeekerJobLine job={job("material", id)} running="正在润色…" failed="润色没成" view={() => setViewing(seekerJobKey("material", lang, id))} retry={() => void run("material", id)} />;
  const shown = viewing ? jobs.find((j) => j.key === viewing)?.suggestion : undefined;
  return <div className="relative flex min-h-0 min-w-0 flex-1 flex-col px-6 pb-4">
    <div className="flex flex-wrap items-center gap-4 border-b pb-3"><span className="flex-1" />{BY_LANG.includes(tab) && <Segmented<SeekerLang> ariaLabel="简历语言" value={lang} onChange={switchLang} options={[{ value: "cn", label: "中文" }, { value: "en", label: "English" }]} />}{data.folder && <RefreshButton label="重新读 Seeker 文件夹" onRefresh={reread} />}</div>
    {local.error && <div role="alert" className="flex items-center gap-2 py-2 text-sm text-destructive"><span>{local.error}；输入仍保留</span><Button onClick={() => void flush()}>重试保存</Button></div>}
    {tab === "resume" ? <>
      <div className="flex flex-wrap items-center gap-2 py-3"><Button className="xl:hidden" onClick={() => setDrawer("materials")}>选材</Button><Button disabled={busy} onClick={() => void create()}>新建</Button><Button disabled={!draft || busy} onClick={() => void flush().then((ok) => { if (ok) setExporting(true); })}>导出</Button><span className="flex-1" /><span role="status" className="text-xs text-muted-foreground">{local.error ? "保存失败" : busy || local.saving ? "正在保存…" : desk?.updatedAt ? "草稿已保存" : "尚无草稿"}</span><Button className="xl:hidden" onClick={() => setDrawer("assistant")}>助手</Button></div>
      <div className="flex min-h-0 flex-1 gap-4"><aside aria-label="选材" className="hidden w-56 shrink-0 flex-col gap-2 rounded-card border bg-card p-4 xl:flex">{materialPanel}</aside><section className="flex min-h-0 min-w-0 flex-1 flex-col rounded-card border bg-card">
        <div className="flex flex-wrap items-center gap-1 border-b p-3"><strong className="text-sm">{draft?.name || (lang === "en" ? "英文简历" : "中文简历")}</strong>{lang === "en" && draft && <span className="ml-2 flex items-center gap-2"><Segmented<SeekerForm> ariaLabel="Resume 或 CV" value={draft.form === "cv" ? "cv" : "resume"} onChange={(form) => queueSeekerDraft({ ...draft, form }, qc)} options={[{ value: "resume", label: "Resume" }, { value: "cv", label: "CV" }]} /><span className="text-xs text-muted-foreground">{draft.form === "cv" ? "两页，必要时三页" : "一页"}</span></span>}<span className="flex-1" /><Button disabled={!draft || busy} variant="ghost" onClick={() => draft && begin({ title: "姓名", fields: [{ label: "姓名", value: draft.name }], apply: (d, v) => { d.name = v[0]; } })}>姓名</Button><Button disabled={!draft || busy} variant="ghost" onClick={() => draft && setHeaders(structuredClone(draft.header))}>页首字段</Button><Button disabled={!draft || busy} variant="ghost" onClick={() => begin({ title: "新增章节", fields: [{ label: "章节名称", value: "" }], apply: (d, v) => { d.sections.push({ id: crypto.randomUUID(), title: v[0], category: "", entries: [] }); } })}><Plus size={13} />章节</Button><Button disabled={!draft || busy} variant="ghost" onClick={() => { void flush().then(async (ok) => { if (ok) setSourceChanges(await seekerApi.sources(lang)); }).catch((e) => toast(errorText(e), "error")); }}>来源差异</Button><Segmented value={mode} onChange={setMode} options={[{ value: "edit", label: "编辑" }, { value: "diff", label: "修改差异" }, { value: "preview", label: "预览" }]} /></div>
        {(desk?.warnings ?? []).map((warning) => <p key={warning} className="px-3 py-1 text-xs text-muted-foreground">{warning}</p>)}
        {!draft ? <EmptyState title="还没有简历草稿" action={<Button disabled={busy} onClick={() => void create()}>新建简历</Button>} /> : mode === "edit" ? <ResumeEditor draft={draft} busy={busy} selected={selected} setSelected={setSelected} edit={begin} remove={() => void write(() => seekerApi.deleteBlocks([...selected], lang))} onDraft={(d) => queueSeekerDraft(d, qc)} reorder={(kind, parent, ids) => void write(() => seekerApi.reorder(kind, parent, ids, lang))} notes={notes} picks={picks} pick={(id) => setPicks((s) => { const n = new Set(s); if (n.has(id)) n.delete(id); else n.add(id); return n; })} done={(id) => void write(() => seekerApi.notesSettle(lang, [], [id]))} /> : mode === "diff" ? <div className="-m-1 flex-1 overflow-auto p-4"><SeekerDiff before={draftText(desk?.baseline)} after={draftText(draft)} /></div> : <div className="-m-1 flex-1 overflow-auto p-4"><ResumePreview draft={draft} second={lang === "cn"} /></div>}
        {taking.length > 0 && mode === "edit" && <div className="flex items-center gap-2 border-t bg-card p-3"><span className="mr-auto text-sm">已选 {taking.length} / {edits.length} 条修改</span>{taking.length < edits.length && <Button variant="ghost" onClick={() => setPicks(new Set(edits.map((n) => n.id)))}>全选</Button>}<Button variant="ghost" onClick={() => setPicks(new Set())}>取消选择</Button><Button variant="primary" disabled={busy} onClick={() => void write(() => seekerApi.notesSettle(lang, taking.map((n) => n.id), [])).then((ok) => { if (ok) setPicks(new Set()); })}>确认修改</Button></div>}
        {selected.size > 0 && mode === "edit" && <div className="flex items-center gap-2 border-t bg-card p-3"><span className="mr-auto text-sm">已选 {selected.size} 项</span><Button variant="ghost-danger" disabled={busy} onClick={() => void write(() => seekerApi.deleteBlocks([...selected], lang))}><Trash2 size={14} />删除所选</Button><Button variant="ghost" onClick={() => setSelected(new Set())}>取消选择</Button></div>}
      </section><aside aria-label="岗位与建议" className="hidden w-60 shrink-0 flex-col rounded-card border bg-card xl:flex"><div className="flex min-h-0 flex-1 flex-col gap-2 overflow-auto p-4">{assistantPanel}</div></aside></div>
    </> : tab === "library" ? <SeekerMaterials lang={lang} catalog={catalog} busy={busy} write={write} polish={{ run: (id) => void run("material", id), running: (id) => running("material", id), line: polishLine }} tools={data.folder && files.data?.transfer ? <Button variant="ghost" disabled={busy} onClick={() => void importPreview()}>从 transfer/ 导入</Button> : undefined} />
    : tab === "dossiers" ? <SeekerDossiers lang={lang} catalog={catalog} busy={busy} write={write} />
    : tab === "rules" ? <SeekerRules lang={lang} catalog={catalog} busy={busy} write={write} />
    : tab === "apply" ? <SeekerApplications lang={lang} catalog={catalog} busy={busy} write={write} polish={{ run: (id) => void run("material", id), running: (id) => running("material", id), line: polishLine }} />
    : tab === "history" ? <SeekerHistory lang={lang} output={data.output} catalog={catalog} busy={busy} write={write} />
    : <div className="-m-1 flex-1 overflow-y-auto p-1"><div className="mx-auto max-w-3xl py-5">
      <Section title="Seeker 文件夹"><Row label="位置" actions={<><Button disabled={busy} onClick={() => void openDialog({ directory: true, multiple: false, title: "选择 Seeker 文件夹" }).then((path) => { if (typeof path === "string") void write(() => seekerApi.folder(path)).then(() => { void qc.invalidateQueries({ queryKey: SEEKER_KNOWLEDGE_KEY }); void qc.invalidateQueries({ queryKey: SEEKER_FILES_KEY }); }); }).catch((e) => toast(errorText(e), "error"))}>{data.folder ? "换一个" : "选择"}</Button>{data.folder && <>{files.data?.transfer && <Button disabled={busy} onClick={() => void importPreview()}>从 transfer/ 导入</Button>}<Button variant="ghost" disabled={busy} onClick={() => void write(() => seekerApi.folder("")).then(() => { void qc.invalidateQueries({ queryKey: SEEKER_KNOWLEDGE_KEY }); void qc.invalidateQueries({ queryKey: SEEKER_FILES_KEY }); })}>清除</Button></>}</>}>{data.folder ? <span className="break-all font-mono text-xs">{data.folder}</span> : <span className="text-muted-foreground">未选择</span>}</Row></Section>
      <SeekerKnowledgeSettings folder={data.folder} busy={busy} />
      <Section title="模型">
        <Row label="允许发给云端"><Switch label="允许发给云端" checked={settings.cloudAllowed} onChange={(on) => setting({ cloudAllowed: on })} /></Row>
        <ModelRow label="默认" choice={settings} onChange={(c) => setting({ ...c })} />
      </Section>
      {SEEKER_FEATURES.map(([title, rows]) => <Section key={title} title={title}>{rows.map(([kind, label]) => <ModelRow key={kind} label={label} choice={settings.features[kind] ?? null} fallback={settings} onChange={(c) => { const features = { ...settings.features }; if (c) features[kind] = c; else delete features[kind]; setting({ features }); }} />)}</Section>)}
    </div></div>}
    {drawer && tab === "resume" && <div className="absolute inset-0 z-20 flex justify-end xl:hidden" onClick={() => setDrawer(null)}><aside className="pm-panel my-1 mr-1 flex w-80 max-w-full animate-slide-in flex-col" data-hand="card" data-seed="1502" data-amp="0.8" onClick={(e) => e.stopPropagation()}><div className="flex min-h-0 flex-1 flex-col gap-2 overflow-auto p-4"><Button className="self-end" variant="ghost" aria-label="关闭面板" onClick={() => setDrawer(null)}><X size={16} /></Button>{drawer === "materials" ? materialPanel : assistantPanel}</div></aside></div>}
    {exporting && <SeekerExportDialog lang={lang} folder={data.folder} job={draft?.job} flush={flush} saved={(next) => qc.setQueryData(SEEKER_KEY, next)} close={() => setExporting(false)} />}
    {preview && <SeekerImportDialog preview={preview} busy={busy} write={write} close={() => setPreview(null)} />}
    {edit && draft && <Modal wide title={edit.title} error={editError} onClose={() => { if (!busy) setEdit(null); }} submitLabel="应用到草稿" submitDisabled={busy} onSubmit={(e) => { e.preventDefault(); const next = structuredClone(draft); edit.apply(next, edit.fields.map((f) => f.value)); void write(() => seekerApi.save(next)).then((ok) => ok ? setEdit(null) : setEditError("未保存，请重试")); }}><div className="space-y-4">{edit.fields.map((field, i) => <Field key={i} label={field.label}>{field.label === "正文" ? <TextArea autoFocus rows={6} value={field.value} disabled={busy} onChange={(e) => setEdit({ ...edit, fields: edit.fields.map((f, j) => i === j ? { ...f, value: e.target.value } : f) })} /> : <TextInput autoFocus={i === 0} value={field.value} disabled={busy} onChange={(e) => setEdit({ ...edit, fields: edit.fields.map((f, j) => i === j ? { ...f, value: e.target.value } : f) })} />}</Field>)}</div></Modal>}
    {headers && draft && <Modal size="xl" title="页首字段" error={null} onClose={() => { if (!busy) setHeaders(null); }} submitLabel="保存" submitDisabled={busy} onSubmit={(e) => { e.preventDefault(); void write(() => seekerApi.save({ ...draft, header: headers })).then((ok) => { if (ok) setHeaders(null); }); }}><div className="max-h-[55vh] overflow-auto"><SeekerSort items={headers} disabled={busy} onSort={(ids) => setHeaders(ids.map((id) => headers.find((h) => h.id === id)!))}>{(h, grip) => <div className="mb-2 flex items-center gap-2">{grip}<Switch label={`显示「${h.label || "字段"}」`} checked={h.visible} onChange={(visible) => setHeaders(headers.map((v) => v.id === h.id ? { ...v, visible } : v))} /><TextInput aria-label="字段名" value={h.label} onChange={(e) => setHeaders(headers.map((v) => v.id === h.id ? { ...v, label: e.target.value } : v))} /><TextInput aria-label="字段值" value={h.value} onChange={(e) => setHeaders(headers.map((v) => v.id === h.id ? { ...v, value: e.target.value } : v))} /><Button variant="ghost-danger" onClick={() => setHeaders(headers.filter((v) => v.id !== h.id))}>删除</Button></div>}</SeekerSort><Button onClick={() => setHeaders([...headers, { id: crypto.randomUUID(), label: "", value: "", visible: true }])}>自定义字段</Button></div></Modal>}
    {sourceChanges && <Modal size="xl" title="来源差异" error={null} onClose={() => setSourceChanges(null)} submitLabel="完成" onSubmit={(e) => { e.preventDefault(); setSourceChanges(null); }}><div className="max-h-[58vh] space-y-4 overflow-auto">{!sourceChanges.length && <p>当前来源没有新版</p>}{sourceChanges.map((change) => <div key={change.entryId} className="space-y-2"><strong>{change.title}</strong><SeekerDiff before={entryText(change.before)} after={entryText(change.after)} /><div className="flex gap-2"><Button disabled={busy} onClick={() => void write(() => seekerApi.sourceApply(change, lang)).then((ok) => { if (ok) setSourceChanges(sourceChanges.filter((c) => c.entryId !== change.entryId)); })}>更新这段经历</Button><Button onClick={() => setSourceChanges(sourceChanges.filter((c) => c.entryId !== change.entryId))}>保留原稿</Button></div></div>)}</div></Modal>}
    {shown && viewing && <Modal size="xl" title={shown.kind === "select" ? "推荐的素材" : "润色建议"} error={null} onClose={() => setViewing(null)} submitDisabled={busy} submitLabel={shown.kind === "select" ? "采用选材" : "接受修改"} onSubmit={(e) => { e.preventDefault(); if (shown.kind === "select") { setSelections(shown.selections); dropSeekerJob(viewing); setViewing(null); setTab("resume"); setDrawer("materials"); return; } if (shown.afterRecord) void write(() => seekerApi.recordSave(shown.afterRecord!)).then((ok) => { if (ok) { dropSeekerJob(viewing); setViewing(null); } }); }}><div className="max-h-[60vh] space-y-3 overflow-auto"><p className="text-xs text-muted-foreground">{shown.model} {shown.note}</p><p className="whitespace-pre-wrap text-sm">{shown.advice}</p>{shown.kind === "select" && shown.selections.map((s) => <div key={s.recordId} className="rounded-control border p-2 text-sm"><strong>{catalog.records.find((r) => r.id === s.recordId)?.title}</strong>{s.pointIds.map((id) => <p key={id}>• <InlineMd text={catalog.records.find((r) => r.id === s.recordId)?.points.find((p) => p.id === id)?.text ?? ""} /></p>)}</div>)}{shown.afterRecord && <SeekerDiff before={recordText(shown.beforeRecord)} after={recordText(shown.afterRecord)} />}</div></Modal>}
    {confirmDialog}
  </div>;
}
