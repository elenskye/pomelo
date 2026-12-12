// 投石问路 (jobs): mirrors jobs.rs loosely (own steps per application, current = last checked, follow-up)
import { seekerMock } from "./seekerMock";
import { undoable, newId, addKind, itemsUsing, mockToday, now, kindId, dayOffset, type Args, reorderPart, isoWeekday } from "./mockCore";
import { parseYmd, addDays } from "@/shared/dates";
type JStage = "wish" | "applied" | "active" | "got" | "closed";
type JStatus = { id: number; name: string; stage: JStage; sortOrder: number };
type JStep = { statusId: number; done: boolean; doneOn: string | null };
type JRow = {
  id: number; company: string; position: string | null; location: string | null; link: string | null; kindId: number | null;
  resume: string | null; note: string | null; followedOn: string | null; steps: JStep[]; createdAt: string; updatedAt: string;
};
export let jb = { statuses: [] as JStatus[], jobs: [] as JRow[] };
seekerMock.job = (id) => jb.jobs.find((j) => j.id === id);
seekerMock.wrap = (label, f) => undoable(label, () => f())({}) as ReturnType<typeof f>;
(
  [["想投", "wish"], ["已投递", "applied"], ["网申测评 / 笔试", "active"], ["面试", "active"], ["Offer", "got"], ["已接受", "got"], ["被拒", "closed"]] as const
).forEach(([name, stage], i) => jb.statuses.push({ id: newId(), name, stage, sortOrder: i + 1 }));
["官网", "内推", "Boss 直聘", "牛客", "LinkedIn", "学校", "其他"].forEach((n) => addKind("job_channel", n));
itemsUsing.job_channel = () => jb.jobs as never;
export const jSorted = () => [...jb.statuses].sort((a, b) => a.sortOrder - b.sortOrder);
export const jStatus = (id: number) => jb.statuses.find((x) => x.id === id)!;
export const jStatusNamed = (n: string) => jb.statuses.find((x) => x.name === n)!;
const jOrder = (id: number) => jSorted().findIndex((s) => s.id === id);
export const jobOut = (j: JRow) => {
  const steps = [...j.steps].sort((a, b) => jOrder(a.statusId) - jOrder(b.statusId));
  const last = steps.filter((s) => s.done).pop();
  const statusId = last?.statusId ?? jSorted().find((s) => s.stage === "wish")?.id ?? null;
  const stage = statusId !== null ? jStatus(statusId).stage : "wish";
  const appliedOn = steps.filter((s) => s.done && s.doneOn).map((s) => s.doneOn!).sort()[0] ?? null;
  const since = [last?.doneOn, j.followedOn].filter(Boolean).sort().pop() ?? null;
  const waitingDays = stage === "applied" && since ? Math.round((parseYmd(mockToday()).getTime() - parseYmd(since).getTime()) / 86400000) : null;
  return { ...j, steps, statusId, stage, appliedOn, waitingDays, followUp: waitingDays !== null && waitingDays >= 14 };
};
export const jDefaultSteps = (): JStep[] => jSorted().filter((s) => s.stage !== "wish" && s.stage !== "closed").map((s) => ({ statusId: s.id, done: false, doneOn: null }));
const jobSave = (j: JRow, p: Partial<JRow>) => {
  Object.assign(j, p, { updatedAt: now() });
  if (!j.company?.trim()) throw "公司不能为空";
  j.company = j.company.trim();
  for (const s of j.steps) {
    const st = jb.statuses.find((x) => x.id === s.statusId);
    if (!st) throw "找不到这个状态，可能已经被删除了";
    if (st.stage === "wish") throw `「${st.name}」是准备阶段，不能放进时间线`;
    if (!s.done) s.doneOn = null;
  }
};
{
  const ch = (n: string) => kindId("job_channel", n);
  const step = (name: string, doneOn: string | null | false = false) => ({ statusId: jStatusNamed(name).id, done: doneOn !== false, doneOn: doneOn || null });
  const rest = (...names: string[]) => names.map((n) => step(n));
  const add = (p: Partial<JRow>) => {
    const j: JRow = { id: newId(), company: "", position: null, location: null, link: null, kindId: null, resume: null, note: null, followedOn: null, steps: jDefaultSteps(), createdAt: now(), updatedAt: now() };
    jobSave(j, p);
    jb.jobs.push(j);
  };
  add({ company: "KeyReply", position: "软件开发实习", location: "新加坡", kindId: ch("学校"), resume: "~/Documents/Seeker/cv/en/template-it-cv-v1.docx", note: "CV 阶段被拒",
    steps: [step("已投递", dayOffset(-60)), ...rest("网申测评 / 笔试", "面试", "Offer", "已接受"), step("被拒", dayOffset(-45))] });
  add({ company: "中国银行新加坡分行", position: "Application Development Assistant（实习）", location: "新加坡", kindId: ch("学校"), resume: "~/Documents/Seeker/cv/en/template-it-cv-v1.docx", note: "2026-09-07 入职，金融科技部",
    steps: [step("已投递", "2026-07-20"), step("面试", "2026-08-13"), step("Offer", "2026-08-20"), step("已接受", null)] });
  add({ company: "NUS-ISS 学院代投", position: "实习（学院转投）", location: "新加坡", kindId: ch("学校"), resume: "~/Documents/Seeker/cv/en/seek-it-iss-cv-v3.docx",
    steps: [step("已投递", dayOffset(-30)), ...rest("面试", "Offer", "已接受")] });
  add({ company: "腾讯", position: "后台开发", location: "深圳", kindId: ch("官网"), link: "https://join.qq.com",
    steps: [step("已投递", dayOffset(-9)), step("网申测评 / 笔试", dayOffset(-4)), step("面试", dayOffset(-1)), ...rest("Offer", "已接受")] });
  add({ company: "字节跳动", position: "后端开发", location: "北京", kindId: ch("内推"), steps: [step("已投递", dayOffset(-16)), ...rest("面试", "Offer", "已接受")] });
  add({ company: "美团", position: "Java 开发", location: "北京", kindId: ch("牛客"), steps: [step("已投递", dayOffset(-5)), step("网申测评 / 笔试", dayOffset(-2)), ...rest("面试", "Offer", "已接受")] });
  add({ company: "阿里巴巴", position: "Java 开发", location: "杭州", kindId: ch("官网") });
  add({ company: "招商银行", position: "信息技术岗", location: "深圳", kindId: ch("官网"),
    steps: [step("已投递", dayOffset(-20)), step("网申测评 / 笔试", dayOffset(-12)), ...rest("面试", "Offer", "已接受"), step("被拒", dayOffset(-8))] });
}
const jCount = (id: number) => jb.jobs.filter((j) => jobOut(j).statusId === id).length;
const jUsing = (id: number) => jb.jobs.filter((j) => j.steps.some((s) => s.statusId === id)).length;
export const jobHandlers: Record<string, (a: Args) => unknown> = {
  job_statuses: () => jSorted().map((st) => ({ ...st, count: jCount(st.id), used: jUsing(st.id) })),
  job_status_create: undoable("添加状态", (a) => {
    const name = String(a.name).trim();
    if (!name) throw "状态名不能为空";
    if (jb.statuses.some((x) => x.name === name)) throw `已经有「${name}」这个状态了`;
    const st = { id: newId(), name, stage: (a.stage as JStage | undefined) ?? "active", sortOrder: jb.statuses.length + 1 };
    jb.statuses.push(st);
    return { ...st, count: 0, used: 0 };
  }),
  job_status_update: undoable("修改状态", (a) => {
    const st = jStatus(a.id as number);
    if (a.stage === "wish" && st.stage !== "wish" && jUsing(st.id)) throw `有 ${jUsing(st.id)} 条投递的时间线上有「${st.name}」，不能改成准备阶段`;
    if (a.name != null) st.name = String(a.name).trim();
    if (a.stage != null) st.stage = a.stage as JStage;
    return { ...st, count: jCount(st.id), used: jUsing(st.id) };
  }),
  job_status_delete: undoable("删除状态", (a) => {
    const st = jStatus(a.id as number);
    if (jCount(st.id)) throw `还有 ${jCount(st.id)} 条投递是「${st.name}」，先把它们改成别的状态`;
    if (jUsing(st.id)) throw `还有 ${jUsing(st.id)} 条投递的时间线上有「${st.name}」，先从这些投递里去掉它`;
    jb.statuses = jb.statuses.filter((x) => x.id !== a.id);
    return null;
  }),
  job_statuses_reorder: undoable("调整顺序", (a) => reorderPart(jb.statuses, a.ids as number[])),
  jobs_list: () => {
    const moved = (j: ReturnType<typeof jobOut>) => j.steps.map((s) => s.doneOn ?? "").sort().pop() || j.createdAt.slice(0, 10);
    const ord = (j: ReturnType<typeof jobOut>) => (j.statusId === null ? 999 : jOrder(j.statusId));
    return jb.jobs.map(jobOut).sort((x, y) => ord(x) - ord(y) || moved(y).localeCompare(moved(x)) || y.id - x.id);
  },
  /** jobs.rs stats_of */
  job_stats: () => {
    const today = mockToday();
    const week0 = addDays(today, 1 - isoWeekday(today));
    const js = jb.jobs.map(jobOut);
    const sts = jSorted().map((st) => ({ ...st, count: jCount(st.id), used: jUsing(st.id) }));
    const between = (from: string, to: string) => js.filter((j) => j.appliedOn && j.appliedOn >= from && j.appliedOn <= to).length;
    const started = js.filter((j) => j.steps.some((x) => x.done));
    const firstGot = sts.find((x) => x.stage === "got")?.id;
    const funnel = sts
      .filter((x) => x.stage === "applied" || x.stage === "active" || x.id === firstGot)
      .map((x) => {
        const mine = started.flatMap((j) => j.steps.filter((y) => y.statusId === x.id));
        return { statusId: x.id, name: x.name, have: mine.length, done: mine.filter((y) => y.done).length };
      });
    return {
      today,
      applied: js.filter((j) => j.appliedOn).length,
      thisWeek: js.filter((j) => j.appliedOn && j.appliedOn >= week0).length,
      ongoing: js.filter((j) => j.stage === "applied" || j.stage === "active").length,
      got: js.filter((j) => j.stage === "got").length,
      funnel,
      days: Array.from({ length: 30 }, (_, i) => addDays(today, i - 29)).map((d) => ({ from: d, to: d, count: between(d, d) })),
      weeks: Array.from({ length: 12 }, (_, i) => addDays(week0, (i - 11) * 7)).map((d) => ({ from: d, to: addDays(d, 6), count: between(d, addDays(d, 6)) })),
      statuses: sts,
    };
  },
  job_create: undoable("添加投递", (a) => {
    const j: JRow = { id: newId(), company: "", position: null, location: null, link: null, kindId: null, resume: null, note: null, followedOn: null, steps: jDefaultSteps(), createdAt: now(), updatedAt: now() };
    jobSave(j, a.patch as Partial<JRow>);
    jb.jobs.push(j);
    return jobOut(j);
  }),
  job_update: undoable("修改投递", (a) => {
    const j = jb.jobs.find((x) => x.id === a.id);
    if (!j) throw "找不到这个投递，可能已经被删除了";
    const copy = { ...j, steps: j.steps.map((s) => ({ ...s })) };
    jobSave(copy, a.patch as Partial<JRow>);
    Object.assign(j, copy);
    return jobOut(j);
  }),
  job_follow_up: undoable("已跟进", (a) => {
    const j = jb.jobs.find((x) => x.id === a.id)!;
    j.followedOn = mockToday();
    return jobOut(j);
  }),
  job_delete: undoable("删除投递", (a) => {
    jb.jobs = jb.jobs.filter((x) => x.id !== a.id);
    return null;
  }),
};

/** mockIpc.ts: undo snapshots put this back. */
export function setJobs(s: typeof jb) {
  jb = s;
}
