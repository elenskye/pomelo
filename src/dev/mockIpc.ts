import type { ImportBatch, ImportRow, ImportDraft } from "@/modules/finance/importApi";
// DEV-ONLY in-memory backend so the UI can be exercised in a plain browser: `pnpm dev` → http://localhost:1420/?mock
// Mirrors the Rust command surface loosely (not the source of truth — Rust rules/tests are).
// Keep in sync when adding commands. Never imported in production builds (guarded in main.tsx).
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { nextOnOrAfter } from "@/modules/finance/money";
import { excerpt } from "@/modules/notes/NoteBody";
import { tagSpans } from "@/shared/editor/lite";
import { addDays, pad, parseYmd, toYmd } from "@/shared/dates";
import type { SeekerWorkspace } from "@/modules/youzi/assistants/seekerApi";
import { janitorLive } from "./janitorMock";
import { atlasHandlers } from "./atlasMock";
import { bm, bookmarkHandlers, bookmarksHome } from "./bookmarksMock";
import { ar, articleHandlers, initArticles } from "./articlesMock";
import { linkHandlers } from "./linksMock";
import { youziArticlesHandlers, youziArticlesMock } from "./youziArticlesMock";
import { seekerMock } from "./seekerMock";
import { P_NO_PROFILE, initYouzi, pChatSearch, pDataCloud, pky, pMemo, pOnCloud, pProfileOf, pRoute, pSeed, pTemp, youziHandlers } from "./youziMock";

type Args = Record<string, unknown>;
export type Row = Record<string, unknown> & { id: number; title: string; status: string };

const now = () => new Date().toISOString();
const month = () => now().slice(0, 7);
const settings = new Map<string, unknown>();
/** notify.rs `times`: each daily kind's own, else the old shared notify.at, else 09:00. */
const notifyTimes = () => {
  const own = (settings.get("notify.times") as Record<string, string> | undefined) ?? {};
  const base = (settings.get("notify.at") as string | undefined) ?? "09:00";
  return Object.fromEntries(["days", "jobs", "todo"].map((k) => [k, own[k] ?? base]));
};
let nextId = 1;

// ---- kinds ----
type Kind = { id: number; module: string; name: string; sortOrder: number };
let kinds: Kind[] = [];
const addKind = (module: string, name: string) => {
  const k = { id: nextId++, module, name, sortOrder: kinds.filter((x) => x.module === module).length + 1 };
  kinds.push(k);
  return k;
};
(
  [
    ["books", ["虚构", "非虚构", "漫画", "其他"]],
    ["films", ["电影", "剧集", "动漫"]],
    ["games", ["动作", "冒险", "角色扮演", "解谜", "剧情", "模拟经营", "休闲"]],
    ["game_platform", ["Switch", "PS5", "PC", "手机"]],
    ["drawing", ["正课", "DLC 跟画", "LIVE 辅导"]],
    ["packing", ["重要物品", "随身", "护理", "兴趣"]],
  ] as const
).forEach(([m, names]) => names.forEach((n) => addKind(m, n)));
const kindId = (module: string, name: string) => kinds.find((k) => k.module === module && k.name === name)!.id;
const itemsUsing: Record<string, () => { kindId: unknown }[]> = {};

/** 完成时间: finishedMonth (随意画画) or finishedYear (书 / 影), auto-filled on → done unless given. */
function applyPatch<T extends Row>(old: T, patch: Args, titleLabel = "名称", finished: "finishedMonth" | "finishedYear" = "finishedMonth"): T {
  const r = { ...old, ...patch, updatedAt: now() } as T;
  if (!r.title?.trim()) throw `${titleLabel}不能为空`;
  r.title = r.title.trim();
  if (r.status === "done" && old.status !== "done" && !r[finished] && !(finished in patch))
    (r as Row)[finished] = finished === "finishedYear" ? month().slice(0, 4) : month();
  return r;
}

/** books / films rows by prefix (for undo snapshots). */
const colls: Record<string, { rows: () => Row[]; set: (r: Row[]) => void }> = {};

/** In-memory `<prefix>_list/_create/_update/_delete` with the Rust patch semantics (incl. auto month). */
function collection(prefix: string, defaults: Record<string, unknown>, seed: Record<string, unknown>[]) {
  const make = (p: Record<string, unknown>): Row =>
    ({ id: nextId++, title: "", status: "unmarked", rating: null, finishedYear: null, note: null, rereads: [], country: null, kindId: null, ...defaults, createdAt: now(), updatedAt: now(), ...p }) as Row;
  let rows = seed.map(make);
  itemsUsing[prefix] = () => rows as never;
  colls[prefix] = { rows: () => rows, set: (r) => (rows = r) };
  return {
    [`${prefix}_list`]: () => [...rows].sort((a, b) => a.id - b.id),
    [`${prefix}_create`]: (a: Args) => {
      const r = applyPatch({ ...make({}), status: "unmarked" }, a.patch as Args, "名称", "finishedYear");
      rows.push(r);
      return r;
    },
    [`${prefix}_update`]: (a: Args) => {
      const i = rows.findIndex((r) => r.id === a.id);
      if (i < 0) throw "找不到这条记录，可能已经被删除了";
      rows[i] = applyPatch(rows[i], a.patch as Args, "名称", "finishedYear");
      return rows[i];
    },
    [`${prefix}_delete`]: (a: Args) => {
      rows = rows.filter((r) => r.id !== a.id);
      return null;
    },
    [`${prefix}__count`]: () => rows.length,
    [`${prefix}__replace`]: (a: Args) => {
      rows = (a.rows as Record<string, unknown>[]).map(make);
      return rows.length;
    },
  };
}

// ---- drawing ----
type Course = { id: number; name: string; note: string | null; sortOrder: number; createdAt: string; updatedAt: string };
let courses: Course[] = [];
let lessons: Row[] = [];
itemsUsing.drawing = () => lessons as never;
const addCourse = (name: string, note: string | null = null) => {
  const c = { id: nextId++, name, note, sortOrder: courses.length + 1, createdAt: now(), updatedAt: now() };
  courses.push(c);
  return c;
};
const addLesson = (courseId: number, p: Record<string, unknown>) => {
  const l = {
    id: nextId++, courseId, code: null, kindId: kindId("drawing", "正课"), title: "", status: "todo", finishedMonth: null, note: null,
    sortOrder: lessons.filter((x) => x.courseId === courseId).length + 1, createdAt: now(), updatedAt: now(), ...p,
  } as Row;
  lessons.push(l);
  return l;
};
const withCounts = (c: Course) => {
  const ls = lessons.filter((l) => l.courseId === c.id);
  return { ...c, total: ls.length, done: ls.filter((l) => l.status === "done").length, doing: ls.filter((l) => l.status === "doing").length };
};
{
  const a = addCourse("示例课程 A");
  ["绘画大地图", "工具介绍", "线条 - 控笔", "线条 - 排线"].forEach((t, i) =>
    addLesson(a.id, { title: t, code: String(i), status: i === 0 ? "done" : i === 1 ? "doing" : "todo", finishedMonth: i === 0 ? "2026-08" : null }),
  );
  addLesson(a.id, { title: "跟画：种子", kindId: kindId("drawing", "DLC 跟画"), status: "todo" });
  addLesson(a.id, { title: "辅导 - 运笔", kindId: kindId("drawing", "LIVE 辅导"), status: "todo" });
  const b = addCourse("示例课程 B", "下半年再学");
  addLesson(b.id, { title: "人体比例", code: "1", status: "todo" });
  addCourse("空课程");
}

// ---- packing ----
type Tpl = { id: number; name: string; note: string | null; sortOrder: number; createdAt: string; updatedAt: string };
type TripRow = { id: number; name: string; templateId: number | null; departOn: string | null; note: string | null; createdAt: string; updatedAt: string };
export type PItem = { id: number; parentId: number; kindId: number | null; name: string; note: string | null; packed?: boolean; sortOrder: number; createdAt: string; updatedAt: string };
let tpls: Tpl[] = [];
let tripRows: TripRow[] = [];
let tplItems: PItem[] = [];
let tripItems: PItem[] = [];
itemsUsing.packing = () => [...tplItems, ...tripItems] as never;
const pk = (name: string) => kindId("packing", name);
const addTpl = (name: string, note: string | null = null) => {
  const t = { id: nextId++, name, note, sortOrder: tpls.length + 1, createdAt: now(), updatedAt: now() };
  tpls.push(t);
  return t;
};
const addPItem = (rows: PItem[], parentId: number, p: Partial<PItem>) => {
  const it = { id: nextId++, parentId, kindId: null, name: "", note: null, sortOrder: rows.filter((r) => r.parentId === parentId).length + 1, createdAt: now(), updatedAt: now(), ...p };
  rows.push(it);
  return it;
};
const tplOut = (t: Tpl) => ({ ...t, itemCount: tplItems.filter((i) => i.parentId === t.id).length });
const tripOut = (t: TripRow) => {
  const its = tripItems.filter((i) => i.parentId === t.id);
  return { ...t, templateName: tpls.find((x) => x.id === t.templateId)?.name ?? null, total: its.length, packed: its.filter((i) => i.packed).length };
};
const createTripRow = (patch: Args, templateId: number | null) => {
  if (!String(patch.name ?? "").trim()) throw "出行名称不能为空";
  const t = { id: nextId++, name: String(patch.name).trim(), templateId, departOn: (patch.departOn as string) ?? null, note: (patch.note as string) ?? null, createdAt: now(), updatedAt: now() };
  tripRows.push(t);
  tplItems.filter((i) => i.parentId === templateId).forEach((i) => addPItem(tripItems, t.id, { kindId: i.kindId, name: i.name, note: i.note, packed: false }));
  return t;
};
{
  const home = addTpl("回家");
  [["身份证", "重要物品"], ["家钥匙 🔑", "重要物品"], ["充电宝", "随身"], ["画纸 & 画笔", "兴趣"], ["纸巾", "护理"]].forEach(([n, k]) => addPItem(tplItems, home.id, { name: n, kindId: pk(k) }));
  const abroad = addTpl("出国", "护照有效期要半年以上");
  addPItem(tplItems, abroad.id, { name: "护照 / 签证", kindId: pk("重要物品") });
  addPItem(tplItems, abroad.id, { name: "护肤品", kindId: pk("护理"), note: "随身最多 1L" });
  const t = createTripRow({ name: "2026 国庆 · 回家", departOn: "2026-10-01" }, home.id);
  tripItems.filter((i) => i.parentId === t.id).slice(0, 2).forEach((i) => (i.packed = true));
}
const pItemHandlers = (list: "template" | "trip") => {
  const rows = () => (list === "template" ? tplItems : tripItems);
  const parentKey = list === "template" ? "templateId" : "tripId";
  const check = (p: Args) => {
    if (p.name !== undefined && !String(p.name).trim()) throw "物品不能为空";
  };
  return {
    [`packing_${list}_items`]: (a: Args) => rows().filter((i) => i.parentId === a[parentKey]).sort((x, y) => x.sortOrder - y.sortOrder),
    [`packing_${list}_item_create`]: (a: Args) => {
      const p = a.patch as Args;
      check({ name: p.name ?? "" });
      return addPItem(rows(), a[parentKey] as number, { ...(p as Partial<PItem>), name: String(p.name).trim(), ...(list === "trip" ? { packed: !!p.packed } : {}) });
    },
    [`packing_${list}_item_update`]: (a: Args) => {
      check(a.patch as Args);
      const it = rows().find((i) => i.id === a.id)!;
      Object.assign(it, a.patch, { updatedAt: now() });
      return it;
    },
    [`packing_${list}_item_delete`]: (a: Args) => {
      if (list === "template") tplItems = tplItems.filter((i) => i.id !== a.id);
      else tripItems = tripItems.filter((i) => i.id !== a.id);
      return null;
    },
  };
};

// ---- backups (file names mirror backup.rs; restore only records the safety copy) ----
type Backup = { fileName: string; store: "pomelo" | "youzi"; label: string; createdAt: string; size: number };
const stamp = (d: Date) => `${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}-${pad(d.getHours())}${pad(d.getMinutes())}${pad(d.getSeconds())}`;
const mkBackup = (label: string, d = new Date(), store: Backup["store"] = "pomelo"): Backup => {
  const s = stamp(d);
  return {
    fileName: `${store}-${s}-${label}.db`,
    store,
    label,
    createdAt: `${s.slice(0, 4)}-${s.slice(4, 6)}-${s.slice(6, 8)} ${s.slice(9, 11)}:${s.slice(11, 13)}:${s.slice(13, 15)}`,
    size: 98304 + Math.floor(Math.random() * 4096),
  };
};
let backups: Backup[] = [
  ...Array.from({ length: 10 }, (_, i) => mkBackup("daily", new Date(Date.now() - (i + 1) * 86400000))),
  mkBackup("before-v7", new Date(Date.now() - 2 * 86400000 + 60000)),
  mkBackup("before-import", new Date(Date.now() - 3 * 86400000 + 120000)),
  mkBackup("manual", new Date(Date.now() - 5 * 86400000 + 180000)),
  ...Array.from({ length: 3 }, (_, i) => mkBackup("daily", new Date(Date.now() - (i + 1) * 86400000 + 1000), "youzi")),
];
const addBackup = (label: string) => {
  const b = mkBackup(label);
  backups = [b, ...backups];
  return b;
};

// ---- 一步一步 (todo): mirrors todo.rs rules loosely (placement, cascade, types, 今天 / 已过期) ----
type TGroup = { id: number; name: string; icon: string | null; sortOrder: number; createdAt: string; updatedAt: string };
type TGoal = { id: number; groupId: number; name: string; icon: string | null; status: string; startDate: string | null; endDate: string | null; note: string | null; review: string | null; sortOrder: number; createdAt: string; updatedAt: string };
export type TTask = {
  id: number; groupId: number; goalId: number | null; parentId: number | null; title: string; note: string | null; link: string | null;
  planDate: string | null; startDate: string | null; dueDate: string | null; done: boolean; doneAt: string | null; collapsed: boolean;
  sortOrder: number; createdAt: string; updatedAt: string;
  taskType: "normal" | "repeat" | "checkin" | "progress"; repeatRule: string | null; repeatTotal: number | null; repeatUntil: string | null;
  target: number | null; unit: string | null; period: string | null; doneBefore: number; fromNote: number | null;
};
type TLog = { id: number; taskId: number; day: string; amount: number; createdAt: string };
let tGroups: TGroup[] = [];
let tGoals: TGoal[] = [];
let tTasks: TTask[] = [];
let tLogs: TLog[] = [];
const ymd = toYmd;
const mockToday = () => ymd(new Date());
const dayOffset = (n: number) => addDays(mockToday(), n);
const isoWeekday = (d: string) => ((parseYmd(d).getDay() + 6) % 7) + 1;
const isLeaf = (t: TTask) => !tTasks.some((c) => c.parentId === t.id);
const logsOf = (id: number) => tLogs.filter((l) => l.taskId === id);
const tGroupOut = (g: TGroup) => ({ ...g, open: tTasks.filter((t) => t.groupId === g.id && !t.done && isLeaf(t)).length });
const tGoalOut = (g: TGoal) => {
  const ls = tTasks.filter((t) => t.goalId === g.id && isLeaf(t));
  return { ...g, total: ls.length, done: ls.filter((t) => t.done).length };
};
const ruleNext = (rule: string, anchor: string, completed: string): string => {
  const [kind, arg = ""] = rule.split(":");
  if (kind === "daily") return addDays(anchor, 1);
  if (kind === "weekly") {
    const ds = arg.split(",").map(Number);
    for (let i = 1; i <= 7; i++) if (ds.includes(isoWeekday(addDays(anchor, i)))) return addDays(anchor, i);
  }
  if (kind === "monthly") {
    const d = parseYmd(anchor);
    const ds = arg.split(",").map(Number).sort((x, y) => x - y);
    for (let k = 0; k < 24; k++) {
      const last = new Date(d.getFullYear(), d.getMonth() + k + 1, 0).getDate();
      for (const day of ds) {
        const c = ymd(new Date(d.getFullYear(), d.getMonth() + k, Math.min(day, last)));
        if (c > anchor) return c;
      }
    }
  }
  if (kind === "yearly") {
    const [md, every = "1"] = arg.split("/");
    const [m, day] = md.split("-").map(Number);
    const on = (y: number) => ymd(new Date(y, m - 1, Math.min(day, new Date(y, m, 0).getDate())));
    const y = Number(anchor.slice(0, 4));
    return on((on(y) > anchor ? y : y + 1) + Number(every) - 1);
  }
  const n = Number(arg.slice(0, -1));
  if (kind === "every") return addDays(anchor, arg.endsWith("w") ? 7 * n : n);
  const u = arg.slice(-1); // after
  if (u === "m" || u === "y") {
    const d = parseYmd(completed);
    const k = u === "y" ? 12 * n : n;
    return ymd(new Date(d.getFullYear(), d.getMonth() + k, Math.min(d.getDate(), new Date(d.getFullYear(), d.getMonth() + k + 1, 0).getDate())));
  }
  return addDays(completed, u === "w" ? 7 * n : n);
};
const counted = (rule: string | null) => !!rule && !rule.startsWith("after");
const firstFrom = (rule: string, day: string) =>
  /^(weekly|monthly)/.test(rule) ? ruleNext(rule, addDays(day, -1), day) : rule.startsWith("yearly:") ? ruleNext(rule.split("/")[0], addDays(day, -1), day) : day;
const scheduled = (rule: string | null, d: string) => rule === "daily" || (!!rule?.startsWith("weekly:") && rule.slice(7).split(",").map(Number).includes(isoWeekday(d)));
const tTaskOut = (t: TTask) => {
  const today = mockToday();
  const ls = logsOf(t.id);
  const total = ls.reduce((n, l) => n + l.amount, 0);
  let streak = 0;
  if (t.taskType === "checkin") {
    const days = new Set(ls.map((l) => l.day));
    for (let i = 0; i < 400; i++) {
      const d = addDays(today, -i);
      if (t.startDate && d < t.startDate) break;
      if (!scheduled(t.repeatRule, d)) continue;
      if (days.has(d)) streak++;
      else if (i > 0) break;
    }
  }
  const count = t.taskType === "progress" ? total : t.taskType === "normal" ? 0 : t.doneBefore + ls.length;
  let lastDate: string | null = null;
  if (t.taskType === "repeat" && counted(t.repeatRule) && t.repeatTotal && !t.done && t.dueDate && t.repeatTotal - count - 1 >= 0) {
    lastDate = t.dueDate;
    for (let i = 0; i < t.repeatTotal - count - 1; i++) lastDate = ruleNext(t.repeatRule!, lastDate, lastDate);
  }
  return { ...t, count, lastDate, totalAmount: total, loggedToday: ls.some((l) => l.day === today), streak };
};
const subtree = (id: number): TTask[] => tTasks.filter((t) => t.parentId === id).flatMap((t) => [t, ...subtree(t.id)]);
const reopenUp = (t: TTask) => {
  for (let p = tTasks.find((x) => x.id === t.parentId); p; p = tTasks.find((x) => x.id === p!.parentId)) Object.assign(p, { done: false, doneAt: null });
};
const markDone = (t: TTask) => {
  for (const x of [t, ...subtree(t.id)]) if (!x.done) Object.assign(x, { done: true, doneAt: now() });
  for (let c = t; c.parentId; ) {
    const p = tTasks.find((x) => x.id === c.parentId)!;
    if (tTasks.some((x) => x.parentId === p.id && !x.done)) break;
    Object.assign(p, { done: true, doneAt: p.doneAt ?? now() });
    c = p;
  }
};
/** Check-in: every scheduled day from the start (or the day it was added) to the end is checked. */
const allChecked = (t: TTask) => {
  const days: string[] = [];
  for (let d = t.startDate ?? toYmd(new Date(t.createdAt)); d <= t.dueDate! && days.length < 3700; d = addDays(d, 1)) if (scheduled(t.repeatRule, d)) days.push(d);
  return days.length > 0 && days.every((d) => logsOf(t.id).some((l) => l.day === d));
};
const settle = (t: TTask) => {
  const o = tTaskOut(t);
  const reached =
    t.taskType === "repeat"
      ? t.repeatTotal
        ? o.count >= t.repeatTotal
        : null
      : t.taskType === "checkin"
        ? t.dueDate
          ? t.dueDate < mockToday() || allChecked(t)
          : null
        : t.taskType === "progress"
          ? o.totalAmount >= (t.target ?? Infinity)
          : null;
  if (reached === true && !t.done) markDone(t);
  if (reached === false && t.done) Object.assign(t, { done: false, doneAt: null });
};
const advance = (t: TTask, completed: string) => {
  const anchor = t.dueDate!;
  const next = ruleNext(t.repeatRule!, anchor > completed ? anchor : completed, completed);
  if ((t.repeatTotal && t.doneBefore + logsOf(t.id).length >= t.repeatTotal) || (t.repeatUntil && next > t.repeatUntil)) return markDone(t);
  t.dueDate = next;
};
/** Mirrors TaskFields::validated: clears what doesn't belong to the type (mutates, may throw). */
const normalize = (t: TTask) => {
  if (!t.title.trim()) throw "标题不能为空";
  if (t.taskType !== "repeat") t.doneBefore = 0;
  if (t.taskType === "normal" || t.taskType === "progress") {
    if (t.planDate) {
      if (!t.startDate && (!t.dueDate || t.planDate <= t.dueDate)) t.startDate = t.planDate;
      t.dueDate ??= t.planDate;
      t.planDate = null;
    }
    Object.assign(t, { repeatRule: null, repeatTotal: null, repeatUntil: null });
    if (t.taskType === "normal") Object.assign(t, { target: null, unit: null, period: null });
    else if (!t.target) throw "请设置目标数量（1～100000）";
    else t.period = "all";
  } else if (t.taskType === "repeat") {
    if (!t.repeatRule) throw "请设置重复规则";
    if (counted(t.repeatRule)) t.planDate = null;
    else t.repeatTotal = null;
    Object.assign(t, { startDate: null, repeatUntil: null, target: null, unit: null, period: null });
  } else {
    Object.assign(t, { planDate: null, repeatTotal: null, repeatUntil: null, target: null, unit: null, period: null });
  }
  if (t.startDate && !t.dueDate) throw "时间段要有结束日期";
};
const firstDue = (t: TTask) => {
  const today = mockToday();
  const d = firstFrom(t.repeatRule!, t.planDate && t.planDate > today ? t.planDate : today);
  if (t.repeatUntil && d > t.repeatUntil) throw "时间段里没有要做的日子";
  return d;
};
const setDoneCount = (t: TTask, n: number | undefined) => {
  const logged = logsOf(t.id).length;
  if (n !== undefined) {
    if (n < logged) throw `已经记了 ${logged} 次，不能少于这个数`;
    t.doneBefore = n - logged;
  }
  if (t.repeatTotal && t.doneBefore + logged > t.repeatTotal) throw "已经做了的次数不能多于一共几次";
};
const addLog = (taskId: number, day: string, amount = 1) => tLogs.push({ id: nextId++, taskId, day, amount, createdAt: now() });
const addTGroup = (name: string, icon: string | null = null) => {
  const g = { id: nextId++, name, icon, sortOrder: tGroups.length + 1, createdAt: now(), updatedAt: now() };
  tGroups.push(g);
  return g;
};
const addTGoal = (groupId: number, name: string, p: Partial<TGoal> = {}) => {
  const g = { id: nextId++, groupId, name, icon: null, status: "active", startDate: null, endDate: null, note: null, review: null, sortOrder: tGoals.filter((x) => x.groupId === groupId).length + 1, createdAt: now(), updatedAt: now(), ...p };
  tGoals.push(g);
  return g;
};
const addTTask = (p: Partial<TTask> & { title: string; doneCount?: number }) => {
  let place = { groupId: p.groupId ?? 0, goalId: p.goalId ?? null, parentId: p.parentId ?? null };
  if (p.parentId) {
    const parent = tTasks.find((t) => t.id === p.parentId);
    if (!parent) throw "找不到上一层任务，可能已经被删除了";
    if (parent.taskType !== "normal") throw "重复、打卡、进度条任务下面不能加子任务";
    place = { groupId: parent.groupId, goalId: parent.goalId, parentId: parent.id };
  } else if (p.goalId) {
    place = { groupId: tGoals.find((g) => g.id === p.goalId)!.groupId, goalId: p.goalId, parentId: null };
  } else if (!tGroups.some((g) => g.id === place.groupId)) throw "请选择分组";
  const sibs = tTasks.filter((t) => t.groupId === place.groupId && t.goalId === place.goalId && t.parentId === place.parentId);
  const { doneCount, ...fields } = p;
  const t: TTask = {
    note: null, link: null, planDate: null, startDate: null, dueDate: null, done: false, doneAt: null, collapsed: false, createdAt: now(), updatedAt: now(),
    taskType: "normal", repeatRule: null, repeatTotal: null, repeatUntil: null, target: null, unit: null, period: null, doneBefore: 0, fromNote: null,
    ...fields, ...place, id: nextId++, title: p.title.trim(), sortOrder: sibs.length + 1,
  };
  normalize(t);
  if (t.taskType === "repeat") {
    t.doneBefore = doneCount ?? 0;
    setDoneCount(t, undefined);
    t.dueDate = firstDue(t);
  }
  tTasks.push(t);
  reopenUp(t);
  settle(t);
  return t;
};
const placedOut = (t: TTask) => ({
  ...tTaskOut(t),
  groupName: tGroups.find((g) => g.id === t.groupId)?.name ?? "",
  goalName: tGoals.find((g) => g.id === t.goalId)?.name ?? null,
  parentTitle: tTasks.find((x) => x.id === t.parentId)?.title ?? null,
});
const placeKey = (t: TTask) => {
  const g = tGroups.find((x) => x.id === t.groupId)!;
  const o = tGoals.find((x) => x.id === t.goalId);
  return [g.sortOrder, o ? o.sortOrder : -1, t.sortOrder, t.id];
};
const byPlace = (a: TTask, b: TTask) => {
  const [x, y] = [placeKey(a), placeKey(b)];
  for (let i = 0; i < x.length; i++) if (x[i] !== y[i]) return x[i] - y[i];
  return 0;
};
/** Mirrors common::reorder: `ids` (part of one list) swap among the slots they hold; others stay put. */
const reorderPart = <T extends { id: number; sortOrder: number }>(scope: T[], ids: number[]) => {
  const order = [...scope].sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
  if (new Set(ids).size !== ids.length || !ids.every((id) => order.some((r) => r.id === id))) throw "列表已经变了，请刷新后再拖";
  const queue = [...ids];
  const next = order.map((r) => (ids.includes(r.id) ? queue.shift()! : r.id));
  next.forEach((id, i) => (order.find((r) => r.id === id)!.sortOrder = i + 1));
};
const doneItems = (from: string, to: string) => {
  const out = tTasks
    .filter((t) => t.done && t.doneAt && ymd(new Date(t.doneAt)) >= from && ymd(new Date(t.doneAt)) <= to)
    .map((t) => ({ ...placedOut(t), day: ymd(new Date(t.doneAt!)), at: t.doneAt!, detail: t.taskType === "normal" ? null : "全部完成" }));
  for (const l of tLogs.filter((x) => x.day >= from && x.day <= to)) {
    const t = tTasks.find((x) => x.id === l.taskId);
    if (!t) continue;
    const nth = t.doneBefore + logsOf(t.id).filter((x) => x.day < l.day || (x.day === l.day && x.id <= l.id)).length;
    const detail = t.taskType === "repeat" ? `第 ${nth} 次` : t.taskType === "checkin" ? "打卡" : `+${l.amount}${t.unit ? ` ${t.unit}` : ""}`;
    out.push({ ...placedOut(t), day: l.day, at: l.createdAt, detail });
  }
  return out.sort((a, b) => (a.day + a.at).localeCompare(b.day + b.at));
};
{
  const study = addTGroup("学业", "i:graduation");
  const proj = addTGroup("个人项目", "i:pushpin");
  const later = addTGroup("📈 长期");
  addTTask({ groupId: study.id, title: "交 **课程报告** 第一版", done: true, doneAt: new Date(Date.now() - 2 * 86400000).toISOString() });
  addTTask({ groupId: study.id, title: "**周五** 交实验记录", dueDate: dayOffset(-2) });
  addTTask({ groupId: study.id, title: "和导师约进度会", dueDate: dayOffset(0), link: "https://example.com" });
  addTTask({ groupId: study.id, title: "报告提交窗口", startDate: dayOffset(-1), dueDate: dayOffset(2) });
  const weekly = addTTask({ groupId: study.id, title: "交 Weekly Progress Report", taskType: "repeat", repeatRule: "weekly:6", repeatTotal: 20, doneCount: 2 });
  for (let i = 1; i <= 6; i++) addLog(weekly.id, dayOffset(-7 * i));
  const before = addTTask({ groupId: study.id, title: "**答辩前**提交：" });
  ["最终报告", "个人总结", "展示 PPT"].forEach((t, i) => addTTask({ parentId: before.id, title: t, done: i === 0, doneAt: i === 0 ? now() : null }));
  const site = addTGoal(proj.id, "个人网站上线", { icon: "i:globe", startDate: dayOffset(-10), endDate: dayOffset(40), note: "先做简单版" });
  ["选框架", "写首页", "买域名"].forEach((t, i) => addTTask({ goalId: site.id, title: t, done: i === 0, doneAt: i === 0 ? now() : null, dueDate: i === 1 ? dayOffset(0) : null }));
  const jp = addTGoal(proj.id, "学日语");
  const words = addTTask({ goalId: jp.id, title: "背单词", taskType: "checkin", repeatRule: "daily", startDate: dayOffset(-10), dueDate: dayOffset(20) });
  [1, 2, 3, 5, 6].forEach((i) => addLog(words.id, dayOffset(-i)));
  const read = addTTask({ groupId: proj.id, title: "今年读 20 本书", taskType: "progress", target: 20, unit: "本", startDate: `${mockToday().slice(0, 4)}-01-01`, dueDate: `${mockToday().slice(0, 4)}-12-31` });
  addLog(read.id, dayOffset(-20), 5);
  addLog(read.id, dayOffset(-3), 2);
  const apply = addTTask({ groupId: proj.id, title: "投简历", taskType: "progress", target: 5, unit: "份", startDate: dayOffset(-2), dueDate: dayOffset(4) });
  addLog(apply.id, dayOffset(0), 1);
  addTTask({ groupId: proj.id, title: "整理照片", dueDate: dayOffset(-3), note: "挑 20 张" });
  addTTask({ groupId: proj.id, title: "交房租", taskType: "repeat", repeatRule: "monthly:1,15", planDate: dayOffset(0) });
  addTTask({ groupId: later.id, title: "办护照" });
}
// Undo / redo mock: whole-state snapshots of the module tables around each edit (a step inside
// another one — 柚子's card — folds into it).
type Snap = { label: string; before: string; after: string };
// Maps (念念不忘's tag pins and icons) survive the round trip
const keepMaps = (_: string, v: unknown) => (v instanceof Map ? { __map: [...v] } : v);
const readMaps = (_: string, v: unknown) => (v && typeof v === "object" && "__map" in v ? new Map((v as { __map: [unknown, unknown][] }).__map) : v);
const snapState = () =>
  JSON.stringify({ tGroups, tGoals, tTasks, tLogs, fin, jb, nt, dy, cm, aLinks, seeker: seekerMock.workspace, rater: seekerMock.rater, practice: seekerMock.practice, interviews: seekerMock.interviews, vItems: vt.items, vCats: vt.cats, courses, lessons, tpls, tripRows, tplItems, tripItems, books: colls.books?.rows(), films: colls.films?.rows(), games: colls.games?.rows(), bookmarks: bm.rows, articles: { rows: ar.rows, meta: ar.meta, next: ar.next } }, keepMaps);
const loadState = (s: string) => {
  let seeker: SeekerWorkspace;
  let rater: typeof seekerMock.rater;
  let practice: typeof seekerMock.practice;
  let interviews: typeof seekerMock.interviews;
  let vItems: VRow[];
  let vCats: VCat[];
  let books: Row[] | undefined;
  let films: Row[] | undefined;
  let games: Row[] | undefined;
  let bookmarks: typeof bm.rows | undefined;
  let articles: typeof ar | undefined;
  ({ tGroups, tGoals, tTasks, tLogs, fin, jb, nt, dy, cm, aLinks, seeker, rater, practice, interviews, vItems, vCats, courses, lessons, tpls, tripRows, tplItems, tripItems, books, films, games, bookmarks, articles } = JSON.parse(s, readMaps));
  if (bookmarks) bm.rows = bookmarks;
  if (articles) Object.assign(ar, articles);
  seekerMock.workspace = seeker;
  seekerMock.rater = rater;
  seekerMock.practice = practice ?? [];
  seekerMock.interviews = interviews ?? { preps: [], reviews: [] };
  vt.items = vItems;
  vt.cats = vCats;
  if (books) colls.books.set(books);
  if (films) colls.films.set(films);
  if (games) colls.games.set(games);
};
let undoStack: Snap[] = [];
let redoStack: Snap[] = [];
let undoDepth = 0;
let bearMoved = false;
const undoable = (label: string, f: (a: Args) => unknown) => (a: Args) => {
  const before = snapState();
  undoDepth++;
  let out: unknown;
  try {
    out = f(a);
  } finally {
    undoDepth--;
  }
  const after = snapState();
  if (undoDepth === 0 && after !== before) {
    undoStack.push({ label, before, after });
    redoStack = [];
  }
  return out;
};
/** Runs `f` and puts everything back (柚子's trial writes). */
const pTrial = <T,>(f: () => T): T => {
  const s = snapState();
  const [u, r] = [undoStack, redoStack];
  [undoStack, redoStack] = [[...u], [...r]];
  try {
    return f();
  } finally {
    loadState(s);
    [undoStack, redoStack] = [u, r];
  }
};
const todoHandlers: Record<string, (a: Args) => unknown> = {
  todo_groups: () => [...tGroups].sort((a, b) => a.sortOrder - b.sortOrder).map(tGroupOut),
  todo_group_create: undoable("添加分组", (a) => {
    const name = String(a.name).trim();
    if (!name) throw "分组名不能为空";
    if (tGroups.some((g) => g.name === name)) throw `已经有叫「${name}」的分组了`;
    return tGroupOut(addTGroup(name, (a.icon as string | null) || null));
  }),
  todo_group_rename: undoable("修改分组", (a) => {
    const g = tGroups.find((x) => x.id === a.id)!;
    g.name = String(a.name).trim();
    if (a.icon !== undefined && a.icon !== null) g.icon = (a.icon as string) || null;
    return tGroupOut(g);
  }),
  todo_group_delete: undoable("删除分组", (a) => {
    tGroups = tGroups.filter((g) => g.id !== a.id);
    tGoals = tGoals.filter((g) => g.groupId !== a.id);
    tTasks = tTasks.filter((t) => t.groupId !== a.id);
    return null;
  }),
  todo_goals: () => [...tGoals].sort((a, b) => a.sortOrder - b.sortOrder).map(tGoalOut),
  todo_goal_create: undoable("添加目标", (a) => {
    const { attachments, ...p } = a.patch as Partial<TGoal> & { attachments?: number[] };
    if (!p.groupId) throw "请选择分组";
    if (!p.name?.trim()) throw "目标名不能为空";
    const g = addTGoal(p.groupId, p.name.trim(), p);
    aSet("goal", g.id, attachments);
    return tGoalOut(g);
  }),
  todo_goal_update: undoable("修改目标", (a) => {
    const g = tGoals.find((x) => x.id === a.id)!;
    const { attachments, ...p } = a.patch as Partial<TGoal> & { attachments?: number[] };
    aSet("goal", g.id, attachments);
    if (p.groupId && p.groupId !== g.groupId) tTasks.filter((t) => t.goalId === g.id).forEach((t) => (t.groupId = p.groupId!));
    Object.assign(g, p, { updatedAt: now() });
    return tGoalOut(g);
  }),
  todo_goal_delete: undoable("删除目标", (a) => {
    tGoals = tGoals.filter((g) => g.id !== a.id);
    tTasks = tTasks.filter((t) => t.goalId !== a.id);
    return null;
  }),
  todo_tasks: (a) =>
    tTasks
      .filter((t) => (a.goalId ? t.goalId === a.goalId : t.groupId === a.groupId && t.goalId === null))
      .sort((x, y) => x.sortOrder - y.sortOrder || x.id - y.id)
      .map(tTaskOut),
  todo_task_create: undoable("添加任务", (a) => {
    const { attachments, ...p } = a.patch as TTask & { doneCount?: number; attachments?: number[] };
    const t = addTTask(p);
    aSet("task", t.id, attachments);
    return tTaskOut(t);
  }),
  todo_task_update: undoable("修改任务", (a) => {
    const t = tTasks.find((x) => x.id === a.id);
    if (!t) throw "找不到这个任务，可能已经被删除了";
    const { groupId, goalId, doneCount, attachments, ...p } = a.patch as Partial<TTask> & { doneCount?: number; attachments?: number[] };
    aSet("task", t.id, attachments);
    if ((goalId !== undefined && goalId !== t.goalId) || (groupId !== undefined && groupId !== t.groupId)) {
      if (t.parentId) throw "子任务跟着上一层任务走，不能单独移动";
      const g = goalId ? tGoals.find((x) => x.id === goalId)!.groupId : (groupId ?? t.groupId);
      for (const x of [t, ...subtree(t.id)]) Object.assign(x, { groupId: g, goalId: goalId ?? null });
    }
    if (p.taskType && p.taskType !== "normal" && tTasks.some((x) => x.parentId === t.id)) throw "有子任务的任务只能是普通任务";
    const next: TTask = { ...t, ...p, updatedAt: now() };
    normalize(next);
    if (next.taskType === "repeat") {
      setDoneCount(next, doneCount);
      if (t.taskType !== "repeat" || next.repeatRule !== t.repeatRule || next.planDate !== t.planDate || !next.dueDate) next.dueDate = firstDue(next);
    }
    Object.assign(t, next);
    settle(t);
    return tTaskOut(t);
  }),
  todo_task_set_done: undoable("勾选任务", (a) => {
    const t = tTasks.find((x) => x.id === a.id)!;
    const today = mockToday();
    if (t.taskType === "normal") {
      if (a.done) markDone(t);
      else Object.assign(t, { done: false, doneAt: null }), reopenUp(t);
    } else if (t.taskType === "repeat") {
      if (a.done && !t.done) addLog(t.id, today), advance(t, today);
      else if (!a.done && t.done) Object.assign(t, { done: false, doneAt: null });
    } else if (t.taskType === "checkin") {
      if (a.done && !logsOf(t.id).some((l) => l.day === today)) addLog(t.id, today);
      if (!a.done) tLogs = tLogs.filter((l) => !(l.taskId === t.id && l.day === today));
      settle(t);
    } else if (a.done && !t.done) {
      addLog(t.id, today);
      settle(t);
    } else if (!a.done && t.done) Object.assign(t, { done: false, doneAt: null });
    return null;
  }),
  todo_task_skip: undoable("跳过一次", (a) => {
    advance(tTasks.find((x) => x.id === a.id)!, mockToday());
    return null;
  }),
  todo_logs: (a) => logsOf(a.taskId as number).sort((x, y) => y.day.localeCompare(x.day) || y.id - x.id),
  todo_log: undoable("记录", (a) => {
    const t = tTasks.find((x) => x.id === a.taskId)!;
    const day = (a.day as string) ?? mockToday();
    if (day > mockToday()) throw "不能记未来的日子";
    if (t.taskType === "checkin") {
      const had = logsOf(t.id).some((l) => l.day === day);
      if (had) tLogs = tLogs.filter((l) => !(l.taskId === t.id && l.day === day));
      else addLog(t.id, day);
    } else addLog(t.id, day, (a.amount as number) ?? 1);
    settle(t);
    return null;
  }),
  todo_log_delete: undoable("删除记录", (a) => {
    const l = tLogs.find((x) => x.id === a.id)!;
    tLogs = tLogs.filter((x) => x.id !== a.id);
    settle(tTasks.find((t) => t.id === l.taskId)!);
    return null;
  }),
  todo_task_delete: undoable("删除任务", (a) => {
    const gone = new Set([a.id as number, ...subtree(a.id as number).map((t) => t.id)]);
    tTasks = tTasks.filter((t) => !gone.has(t.id));
    tLogs = tLogs.filter((l) => !gone.has(l.taskId));
    return null;
  }),
  todo_groups_reorder: undoable("调整顺序", (a) => reorderPart(tGroups, a.ids as number[])),
  todo_goals_reorder: undoable("调整顺序", (a) => reorderPart(tGoals.filter((g) => g.groupId === a.groupId), a.ids as number[])),
  todo_tasks_reorder: undoable("调整顺序", (a) => {
    const first = tTasks.find((t) => t.id === (a.ids as number[])[0])!;
    reorderPart(tTasks.filter((t) => t.groupId === first.groupId && t.goalId === first.goalId && t.parentId === first.parentId), a.ids as number[]);
  }),
  todo_agenda: (a) => {
    const today = String(a.today);
    const active = (t: TTask) => !t.goalId || tGoals.find((g) => g.id === t.goalId)?.status === "active";
    const hit = (t: TTask) => (t.dueDate !== null && t.dueDate <= today) || (t.startDate !== null && t.startDate <= today && today <= t.dueDate!);
    const late = (t: TTask) => t.dueDate !== null && t.dueDate < today;
    const overdue: ReturnType<typeof placedOut>[] = [];
    const due: ReturnType<typeof placedOut>[] = [];
    const doneToday: ReturnType<typeof placedOut>[] = [];
    for (const t of tTasks.filter((x) => !x.done && active(x)).sort(byPlace)) {
      const o = placedOut(t);
      const started = (!t.startDate || t.startDate <= today) && (!t.dueDate || today <= t.dueDate);
      if (t.taskType === "checkin") {
        if (o.loggedToday) doneToday.push(o);
        else if (started && scheduled(t.repeatRule, today)) due.push(o);
      } else {
        if (o.loggedToday) doneToday.push(o);
        if (hit(t)) (late(t) ? overdue : due).push(o);
      }
    }
    const key = (t: TTask) => t.dueDate ?? "";
    overdue.sort((x, y) => key(x).localeCompare(key(y)));
    for (const t of tTasks.filter((t) => t.done && t.doneAt && ymd(new Date(t.doneAt)) === today)) if (!doneToday.some((d) => d.id === t.id)) doneToday.push(placedOut(t));
    return { today, overdue, due, doneToday };
  },
  todo_done_between: (a) => doneItems(String(a.from), String(a.to)),
  todo_month: (a) => {
    const [from, to] = [String(a.from), String(a.to)];
    const out: object[] = [];
    const inside = (d: string | null) => !!d && d >= from && d <= to;
    for (const t of tTasks.filter((x) => !x.done && x.taskType !== "checkin")) {
      const o = placedOut(t);
      if (t.startDate && t.dueDate) for (let d = t.startDate; d <= t.dueDate; d = addDays(d, 1)) inside(d) && out.push({ ...o, day: d, what: "range", detail: null });
      else if (inside(t.dueDate)) out.push({ ...o, day: t.dueDate, what: "due", detail: null });
      if (t.taskType === "repeat") {
        let anchor = t.dueDate!;
        for (let k = 1; k <= 62; k++) {
          const next = ruleNext(t.repeatRule!, anchor, anchor);
          const n = o.count + k + 1;
          if (next > to || (t.repeatTotal && n > t.repeatTotal) || (t.repeatUntil && next > t.repeatUntil)) break;
          if (inside(next)) out.push({ ...o, day: next, what: "next", detail: `第 ${n} 次` });
          anchor = next;
        }
      }
    }
    for (const d of doneItems(from, to)) out.push({ ...d, what: "done" });
    return out;
  },
  undo_last: () => {
    const s = undoStack.pop();
    if (!s) return { label: null };
    loadState(s.before);
    redoStack.push(s);
    return { label: s.label };
  },
  redo_last: () => {
    const s = redoStack.pop();
    if (!s) return { label: null };
    loadState(s.after);
    undoStack.push(s);
    return { label: s.label };
  },
  open_link: (a) => {
    const link = String(a.link).trim();
    if (link.startsWith("/") || link.startsWith("~/")) throw `找不到这个文件：${link}`;
    window.open(/^[a-z][a-z0-9+-]+:(?!\d)/i.test(link) ? link : `https://${link}`, "_blank");
  },
};

// ---- 钱来钱往 (finance): mirrors finance.rs loosely (dated snapshots, periods, posting 固定支出, totals) ----
export type Cur = "CNY" | "SGD" | "HKD" | "USD";
type FAccount = { id: number; name: string; kind: string; currency: Cur; closed: boolean; note: string | null; sortOrder: number; createdAt: string; updatedAt: string };
export type FEntry = { isRefund: boolean; refundOf: number | null; id: number; flow: "out" | "in"; amount: number; currency: Cur; day: string; endDay: string | null; kindId: number | null; fixedId: number | null; note: string | null; createdAt: string; updatedAt: string };
type FFixed = { id: number; name: string; flow: "out" | "in"; amount: number; currency: Cur; kindId: number | null; rule: string; nextDay: string; stopped: boolean; note: string | null; sortOrder: number; createdAt: string; updatedAt: string };
type FHolding = { id: number; accountId: number; day: string; name: string; quantity: number; price: number };
/** Each 导入账单 pick in the mock is another file. */
let finPicks = 0;
// the other file pickers' turns (plugin:dialog|open)
let pPickCount = 0;
let p2Picks = 0;
let fin = {
  imports: [] as ImportBatch[],
  accounts: [] as FAccount[],
  balances: [] as { accountId: number; day: string; amount: number }[],
  rates: [] as { day: string; currency: Cur; rate: number }[],
  holdings: [] as FHolding[],
  fixed: [] as FFixed[],
  entries: [] as FEntry[],
  budgets: [] as { kindId: number; currency: Cur; amount: number }[],
};
(
  [
    ["fin_out", ["餐饮", "交通", "购物", "住房", "通讯", "订阅", "学习", "娱乐", "医疗", "旅行", "其他"]],
    ["fin_in", ["工资", "津贴", "奖学金", "家里", "投资收益", "其他"]],
  ] as const
).forEach(([m, names]) => names.forEach((n) => addKind(m, n)));
itemsUsing.fin_out = () => [...fin.entries, ...fin.fixed] as never;
itemsUsing.fin_in = () => [...fin.entries, ...fin.fixed] as never;
const finAccount = (id: number) => {
  const a = fin.accounts.find((x) => x.id === id);
  if (!a) throw "找不到这个账户，可能已经被删除了";
  return a;
};
const byDay = <T extends { day: string }>(rows: T[]) => [...rows].sort((a, b) => a.day.localeCompare(b.day));
const accountOut = (a: FAccount) => {
  const last = byDay(fin.balances.filter((b) => b.accountId === a.id)).pop();
  return { ...a, lastDay: last?.day ?? null, lastAmount: last?.amount ?? null };
};
const checkKind = (flow: string, kindId: number | null) => {
  if (kindId !== null && kinds.find((k) => k.id === kindId)?.module !== (flow === "in" ? "fin_in" : "fin_out")) throw "选择的分类不存在，或者不是这一类（支出 / 收入）的";
};
const checkEntry = (e: FEntry) => {
  if (!(e.amount > 0)) throw "金额要大于 0";
  if (!/^\d{4}-\d{2}-\d{2}$/.test(e.day)) throw "日期不对";
  if (e.endDay === e.day) e.endDay = null;
  if (e.endDay !== null && e.endDay < e.day) throw "结束日期不能早于开始日期";
  checkKind(e.flow, e.kindId);
};
const newEntry = (p: Partial<FEntry>): FEntry => ({
  isRefund: false, refundOf: null, id: nextId++, flow: "out", amount: 0, currency: "CNY", day: mockToday(), endDay: null, kindId: null, fixedId: null, note: null, createdAt: now(), updatedAt: now(), ...p,
});
const postDue = (today: string) => {
  let n = 0;
  for (const f of fin.fixed.filter((x) => !x.stopped && x.nextDay <= today)) {
    for (let k = 0; k < 240 && f.nextDay <= today; k++) {
      fin.entries.push(newEntry({ flow: f.flow, amount: f.amount, currency: f.currency, day: f.nextDay, kindId: f.kindId, fixedId: f.id, note: f.name }));
      f.nextDay = nextOnOrAfter(f.rule, addDays(f.nextDay, 1));
      n++;
    }
  }
  return n;
};
/** Total on each day with a balance: latest balance per account × latest rate, up to that day. */
const assetsOut = () => {
  const balances = byDay(fin.balances).sort((a, b) => a.day.localeCompare(b.day) || a.accountId - b.accountId);
  const rates = byDay(fin.rates);
  const days = [...new Set(balances.map((b) => b.day))];
  const accounts = [...fin.accounts].sort((a, b) => a.sortOrder - b.sortOrder);
  const totals = days.map((day) => {
    let sum = 0;
    const missing: Cur[] = [];
    for (const a of accounts) {
      const mine = balances.filter((b) => b.accountId === a.id);
      const upto = mine.filter((b) => b.day <= day).pop();
      if (!upto || (a.closed && mine[mine.length - 1].day < day)) continue;
      const r = a.currency === "CNY" ? 1 : rates.filter((x) => x.currency === a.currency && x.day <= day).pop()?.rate;
      if (r === undefined) {
        if (!missing.includes(a.currency)) missing.push(a.currency);
      } else sum += Math.round(upto.amount * r);
    }
    return { day, totalCny: missing.length ? null : sum, missing };
  });
  return { balances, rates, totals };
};
const holdingOut = (h: FHolding) => ({ ...h, value: Math.round(h.quantity * h.price * 100) });
const dayNo = (d: string) => Date.UTC(Number(d.slice(0, 4)), Number(d.slice(5, 7)) - 1, Number(d.slice(8, 10))) / 864e5;
/** finance.rs spread: a period's amount by month, in proportion to its days there. */
const spread = (amount: number, day: string, end: string) => {
  const days = dayNo(end) - dayNo(day) + 1;
  const out: [string, number][] = [];
  let [cur, covered, given] = [day, 0, 0];
  while (cur <= end) {
    const monthEnd = `${cur.slice(0, 7)}-${String(new Date(Number(cur.slice(0, 4)), Number(cur.slice(5, 7)), 0).getDate()).padStart(2, "0")}`;
    const to = monthEnd < end ? monthEnd : end;
    covered += dayNo(to) - dayNo(cur) + 1;
    const upto = Math.floor((2 * amount * covered + days) / (2 * days));
    out.push([cur.slice(0, 7), upto - given]);
    given = upto;
    cur = addDays(to, 1);
  }
  return out;
};
{
  const fk = (n: string) => kindId("fin_out", n);
  const ik = (n: string) => kindId("fin_in", n);
  const mk = (name: string, kind: string, currency: Cur) => {
    const a: FAccount = { id: nextId++, name, kind, currency, closed: false, note: null, sortOrder: fin.accounts.length + 1, createdAt: now(), updatedAt: now() };
    fin.accounts.push(a);
    return a;
  };
  const cmb = mk("招行", "bank", "CNY");
  const dbs = mk("DBS", "bank", "SGD");
  const ali = mk("支付宝", "wallet", "CNY");
  const ib = mk("嘉信", "broker", "USD");
  const today = mockToday();
  // irregular update days: a week apart, a few days in a row, a couple of months apart
  [-170, -120, -113, -70, -69, -68, -40, -12, -5].forEach((back, i) => {
    const day = addDays(today, back);
    fin.balances.push(
      { accountId: cmb.id, day, amount: 2_850_000 + i * 120_000 },
      { accountId: dbs.id, day, amount: 1_240_000 - i * 45_000 + (i % 2) * 90_000 },
      { accountId: ali.id, day, amount: 180_000 + i * 15_000 },
      { accountId: ib.id, day, amount: 420_000 + i * 18_000 },
    );
    fin.rates.push({ day, currency: "SGD", rate: 5.31 + i * 0.02 }, { day, currency: "USD", rate: 7.18 - i * 0.01 });
  });
  fin.balances.push({ accountId: dbs.id, day: addDays(today, -90), amount: 1_100_000 }); // only DBS that day
  [-170, -113, -68, -40, -5].forEach((back, i) => {
    const day = addDays(today, back);
    const h = (name: string, quantity: number, price: number) => fin.holdings.push({ id: nextId++, accountId: ib.id, day, name, quantity, price });
    h("VOO", i < 3 ? 4 : 5, 480 + i * 12.5);
    h("AAPL", 6, 210 + (i % 2 ? -8 : 6) + i * 3);
    if (i >= 2) h("QQQ", 2, 440 + i * 9);
    h("现金", 1, 1000 - i * 120);
  });
  const fx = (name: string, amount: number, currency: Cur, kind: number, rule: string) =>
    fin.fixed.push({ id: nextId++, name, flow: "out", amount, currency, kindId: kind, rule, nextDay: nextOnOrAfter(rule, addDays(today, -95)), stopped: false, note: null, sortOrder: fin.fixed.length + 1, createdAt: now(), updatedAt: now() });
  fx("房租", 150_000, "SGD", fk("住房"), "monthly:1");
  fx("话费", 3_000, "CNY", fk("通讯"), "monthly:20");
  fx("iCloud", 299, "USD", fk("订阅"), "monthly:5");
  postDue(today);
  // 小额 as weekly periods (Monday … Sunday) for the last ~3 months
  const mon = addDays(today, -((parseYmd(today).getDay() + 6) % 7) - 91);
  for (let w = 0; w < 13; w++) {
    const day = addDays(mon, w * 7);
    const endDay = addDays(day, 6);
    if (endDay > today) break;
    fin.entries.push(
      newEntry({ day, endDay, amount: 9_000 + (w % 4) * 2_300, currency: "SGD", kindId: fk("餐饮") }),
      newEntry({ day, endDay, amount: 3_200 + (w % 3) * 700, currency: "SGD", kindId: fk("交通") }),
    );
  }
  const thisM = today.slice(0, 7);
  const ym = (k: number) => toYmd(new Date(Number(thisM.slice(0, 4)), Number(thisM.slice(5)) - 1 + k, 1)).slice(0, 7);
  for (let k = -3; k <= 0; k++) {
    const day = (d: number) => `${ym(k)}-${String(d).padStart(2, "0")}`;
    const add = (d: number, p: Partial<FEntry>) => day(d) <= today && fin.entries.push(newEntry({ day: day(d), ...p }));
    add(1, { flow: "in", amount: 200_000, currency: "SGD", kindId: ik("津贴"), note: "实习津贴" });
    add(12, { amount: 38_900 - (k + 3) * 5_000, currency: "SGD", kindId: fk("购物"), note: "显示器支架" });
    add(16, { amount: 45_000, currency: "CNY", kindId: fk("餐饮"), note: "请客" });
    if (k === -2) add(3, { flow: "in", amount: 300_000, currency: "CNY", kindId: ik("家里") });
    if (k === -1) add(9, { amount: 128_000, currency: "SGD", kindId: fk("旅行"), note: "机票" });
  }
  fin.budgets.push({ kindId: fk("餐饮"), currency: "SGD", amount: 60_000 }, { kindId: fk("交通"), currency: "SGD", amount: 15_000 }, { kindId: fk("购物"), currency: "SGD", amount: 30_000 });
}
const finEntry = (id: unknown) => {
  const e = fin.entries.find((x) => x.id === id);
  if (!e) throw "找不到这个记录，可能已经被删除了";
  return e;
};
const finScreenshotPreview = "data:image/svg+xml;charset=utf-8," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="600" height="700"><rect width="600" height="700" fill="#f5f2eb"/><g font-family="sans-serif" font-size="24" fill="#242424"><text x="30" y="60">Screenshot preview (test)</text><text x="30" y="180">Cafe</text><text x="410" y="180">-12.50</text><text x="30" y="400">Shop</text><text x="410" y="400">-8.00</text></g></svg>');
/** importer.rs `route`: a cloud 预设 (another code: 柚子现在选的), while 钱来钱往 · 收支 may go to the cloud; its name. */
const finModel = (model: unknown) => {
  const prof = pProfileOf(typeof model === "string" ? model : null);
  if (!prof) throw P_NO_PROFILE;
  if (!prof.model.startsWith("cloud:")) throw "Importer 要用云端模型（本地模型看不了图片），换一个预设";
  if (!pDataCloud().find((x) => x.module === "finance/flow")?.allowed) throw "钱来钱往 · 收支设成了不发给云端（柚子 → 手册 → 隐私），用不了 Importer";
  return pRoute(`profile:${prof.id}`).modelName;
};
/** A new 账单 goes on top of the list. */
const finTop = () => Math.min(1, ...fin.imports.map((b) => b.summary.sortOrder)) - 1;
/** The model takes a moment. */
const finLater = <T,>(v: T) => new Promise<T>((r) => setTimeout(() => r(v), 400));
let finImporter: { model: string | null; points: { text: string; on: boolean }[] } = { model: null, points: [] };
const finHandlers: Record<string, (a: Args) => unknown> = {
  fin_range: (a) => {
    const from = String(a.from), to = String(a.to);
    if (!from || !to || from > to) throw "请检查开始和结束日期";
    const entries = fin.entries.filter((e) => e.day <= to && (e.endDay ?? e.day) >= from && (!a.flow || e.flow === a.flow) && (!a.currency || e.currency === a.currency) && (!a.kind || a.kind === "all" || (a.kind === "none" ? e.kindId === null : e.kindId === Number(a.kind)))).sort((x, y) => y.day.localeCompare(x.day) || y.id - x.id);
    const totals = entries.map((e) => {
      const day = (d: string) => Date.parse(d + "T00:00:00Z") / 86400000;
      const first = day(e.day), last = day(e.endDay ?? e.day), days = last - first + 1;
      const before = Math.max(first, day(from)) - first, through = Math.min(last, day(to)) - first + 1;
      const amount = (Math.round(e.amount * through / days) - Math.round(e.amount * before / days)) * (e.isRefund ? -1 : 1);
      return { month: from.slice(0, 7), currency: e.currency, flow: e.flow, kindId: e.kindId, amount, count: 1 };
    });
    return { entries, totals };
  },
  youzi_importer: () => finImporter,
  youzi_importer_save: (a) => {
    const v = a.settings as typeof finImporter;
    finImporter = { model: v.model, points: v.points.map((p) => ({ ...p, text: p.text.trim() })).filter((p) => p.text) };
    return finImporter;
  },
  // importer.rs: a file → a batch, read by the model. A screenshot has a preview; &finance=dbs is a PDF with a same-amount entry.
  youzi_importer_extract: undoable("导入账单", (a) => {
    const model = finModel(a.model);
    const dbs = new URLSearchParams(location.search).get("finance") === "dbs";
    const name = dbs ? "DBS 示例账单.pdf" : String(a.path).split("/").pop()!;
    const shot = /\.(png|jpe?g)$/i.test(name);
    if (dbs) fin.entries.push(newEntry({ flow: "out", amount: 2500, currency: "SGD", day: mockToday(), note: "已手动记录的消费" }));
    const data: [string, number, ImportDraft["treatment"], string | null, string[]][] = shot ? [["Cafe", 1250, "out", "餐饮", []], ["Shop", 800, "out", null, ["看不清月份，请核对"]]] : [["午饭", 2500, "out", "餐饮", []], ["充值", 10000, "neutral", null, []], ["退款", 500, "refund", "餐饮", ["退款：请核对原支出"]], ["金额看不清", 0, "out", null, ["没有金额，请补上"]]];
    const rows: ImportRow[] = data.map(([note, amount, treatment, category, issues], i) => {
      const draft: ImportDraft = { day: i === 1 && shot ? "" : mockToday(), amount: amount || null, currency: dbs || shot ? "SGD" : "CNY", treatment, category, note, refundOf: null };
      return { id: nextId++, draft, ai: { model, duplicate: "", reason: "" }, source: { sheet: shot ? "截图" : dbs ? "PDF" : "账单", rowNumber: i + 1, tradeId: shot ? "" : "demo-" + i, time: draft.day, status: "", draft: { ...draft }, issues, raw: shot ? [["原文", note]] : [["交易类型", note], ["金额", amount ? String(amount / 100) : "待核对"]] }, state: "pending", entryId: null, resolution: null, candidates: [] };
    });
    const b: ImportBatch = { summary: { id: nextId++, name, title: null, sortOrder: finTop(), source: dbs ? "dbs" : shot ? "wise" : "alipay", createdAt: now(), count: rows.length, pending: rows.length }, rows };
    fin.imports.push(b);
    return finLater({ batch: b, preview: shot ? finScreenshotPreview : null, errors: [] });
  }),
  // candidates → 要你看; the rest 不是重复
  youzi_importer_match: undoable("Importer 查重", (a) => {
    const model = finModel(a.model);
    let review = 0;
    for (const b of fin.imports.filter((b) => (a.ids as number[]).includes(b.summary.id))) {
      finHandlers.fin_import_batch({ id: b.summary.id });
      for (const r of b.rows.filter((r) => ["pending", "ready"].includes(r.state) && r.draft.treatment !== "neutral" && r.draft.amount && r.draft.day)) {
        const same = r.candidates.length > 0;
        r.ai = { ...r.ai, model, duplicate: same ? "review" : "distinct", reason: same ? "同额日期接近，请核对商户" : "" };
        if (same) review++;
        else r.resolution = "new";
      }
    }
    return finLater({ tidied: 0, linked: 0, review, errors: [] });
  }),
  // 再整理 under the 清单: the points in force go into the 备注, so it shows
  youzi_importer_tidy: undoable("Importer 再整理", (a) => {
    const model = finModel(a.model);
    const only = a.rows as number[] | null;
    const said = finImporter.points.filter((p) => p.on).map((p) => p.text)[0];
    let tidied = 0, review = 0;
    for (const b of fin.imports.filter((b) => (a.ids as number[]).includes(b.summary.id))) {
      for (const r of b.rows.filter((r) => r.state === "pending" && (!only || only.includes(r.id)))) {
        const doubt = r.source.issues.length > 0;
        if (said) r.draft.note = said;
        r.ai = { ...r.ai, model, duplicate: r.ai?.duplicate ?? "", reason: r.ai?.reason ?? "", settled: !doubt, why: doubt ? "模拟整理：要你看一下" : null };
        tidied++;
        if (doubt) review++;
      }
    }
    return finLater({ tidied, linked: 0, review, errors: [] });
  }),
  fin_import_set_category: undoable("批量改分类", (a) => {
    let n = 0;
    for (const r of fin.imports.flatMap((b) => b.rows).filter((r) => (a.ids as number[]).includes(r.id) && ["pending", "ready"].includes(r.state) && r.draft.treatment !== "neutral" && !r.draft.refundOf)) {
      r.draft.category = (a.category as string | null) ?? null;
      r.ai = { model: r.ai?.model ?? "", duplicate: r.ai?.duplicate ?? "", reason: r.ai?.reason ?? "", ...r.ai, myCategory: true };
      n++;
    }
    return n;
  }),
  fin_import_link_pending: undoable("关联待入账来源", (a) => {
    const rows = fin.imports.flatMap((b) => b.rows); const row = rows.find((r) => r.id === a.id), target = rows.find((r) => r.id === a.target);
    if (!row || !target) throw "候选已不存在";
    row.state = "duplicate"; row.entryId = target.entryId; row.resolution = "linked"; row.ai = { model: "", duplicate: "duplicate", reason: "人工关联", duplicateRow: target.id };
  }),
  fin_imports: () => [...fin.imports].sort((x, y) => x.summary.sortOrder - y.summary.sortOrder || y.summary.id - x.summary.id).map((b) => ({ ...b.summary, count: b.rows.length, pending: b.rows.filter((r) => ["pending", "ready"].includes(r.state)).length })),
  fin_import_rename: undoable("账单改名", (a) => {
    const b = fin.imports.find((b) => b.summary.id === a.id);
    if (!b) throw "这份账单已经删了";
    const t = String(a.title).trim();
    b.summary.title = t && t !== b.summary.name ? t : null;
  }),
  fin_import_delete: undoable("删除账单", (a) => {
    if (!fin.imports.some((b) => b.summary.id === a.id)) throw "这份账单已经删了";
    fin.imports = fin.imports.filter((b) => b.summary.id !== a.id);
  }),
  fin_imports_reorder: undoable("账单排序", (a) => {
    (a.ids as number[]).forEach((id, i) => { const b = fin.imports.find((b) => b.summary.id === id); if (b) b.summary.sortOrder = i + 1; });
  }),
  fin_import_batch: (a) => {
    const b = fin.imports.find((b) => b.summary.id === a.id);
    if (!b) return null;
    for (const r of b.rows) r.candidates = ["pending", "ready"].includes(r.state) && r.draft.treatment !== "neutral" ? fin.entries.filter((e) => e.amount === r.draft.amount && e.currency === r.draft.currency && e.flow === (r.draft.treatment === "in" ? "in" : "out") && !!e.isRefund === (r.draft.treatment === "refund") && !e.endDay && Math.abs(Date.parse(e.day) - Date.parse(r.draft.day)) <= 7 * 86400000).map((entry) => ({ entry, sources: [] })) : [];
    return b;
  },
  fin_import_preview: () => finScreenshotPreview,
  fin_import_add: undoable("补录账单明细", (a) => {
    const b = fin.imports.find((b) => b.summary.id === a.id);
    if (!b) throw "导入记录不存在";
    const draft: ImportDraft = { day: "", amount: null, currency: b.rows[0]?.draft.currency ?? "CNY", treatment: "out", category: null, note: "", refundOf: null };
    const id = nextId++;
    b.rows.push({ id, source: { sheet: "手动补录", rowNumber: b.rows.length+1, raw: [], tradeId: "", time: "", status: "待核对", draft: { ...draft }, issues: ["对照原件补录，请填写日期与金额"] }, draft, state: "pending", entryId: null, resolution: null, candidates: [] }); return id;
  }),
  fin_import_ignore: undoable("忽略／恢复账单明细", (a) => {
    const r = fin.imports.flatMap((b) => b.rows).find((r) => r.id === a.id);
    if (!r) throw "明细不存在";
    r.state = a.ignored ? "ignored" : "pending"; r.resolution = null; return null;
  }),
  fin_import_save: undoable("核对账单明细", (a) => {
    const r = fin.imports.flatMap((b) => b.rows).find((r) => r.id === a.id);
    if (!r || !["pending", "ready"].includes(r.state)) throw "该明细已处理";
    const draft = a.draft as ImportDraft;
    if (!draft.amount || draft.amount <= 0) throw "请核对金额";
    if (!/^\d{4}-\d{2}-\d{2}$/.test(draft.day)) throw "请核对日期";
    r.draft = { ...draft }; r.state = "ready"; r.resolution = null; r.ai = null; return null;
  }),
  fin_import_resolve: undoable("核对重复交易", (a) => {
    const r = fin.imports.flatMap((b) => b.rows).find((r) => r.id === a.id);
    if (!r || !["pending", "ready"].includes(r.state)) throw "该明细已处理";
    if (a.target != null) {
      if (!r.candidates.some((c) => c.entry.id === a.target)) throw "候选记录已变化";
      r.state = "duplicate"; r.entryId = Number(a.target); r.resolution = "linked";
    } else r.resolution = "new";
    return null;
  }),
  fin_import_unlink: undoable("解除账单关联", (a) => {
    const r = fin.imports.flatMap((b) => b.rows).find((r) => r.id === a.id);
    if (!r || r.resolution !== "linked") throw "这笔来源没有人工关联";
    r.state = "pending"; r.entryId = null; r.resolution = "new"; return null;
  }),
  fin_import_commit: undoable("确认账单", (a) => {
    const b = fin.imports.find((b) => b.summary.id === a.id);
    if (!b) throw "导入记录不存在";
    const rows = b.rows.filter((r) => (a.ids as number[]).includes(r.id) && ["pending", "ready"].includes(r.state));
    if (rows.some((r) => !r.draft.amount || r.draft.amount <= 0)) throw "请核对金额";
    if (rows.some((r) => r.draft.treatment !== "neutral" && r.candidates.length && r.resolution !== "new")) throw "可能已记过，请先核对";
    let posted = 0, neutral = 0;
    for (const r of rows) {
      if (r.draft.treatment === "neutral") { r.state = "neutral"; neutral++; continue; }
      const d = r.draft;
      const e = newEntry({ flow: d.treatment === "in" ? "in" : "out", isRefund: d.treatment === "refund", refundOf: d.refundOf, amount: d.amount!, currency: d.currency, day: d.day, kindId: kinds.find((k) => k.name === d.category && k.module === (d.treatment === "in" ? "fin_in" : "fin_out"))?.id ?? null, note: d.note });
      checkEntry(e); fin.entries.push(e); r.state = "posted"; r.entryId = e.id; posted++;
    }
    return { posted, neutral };
  }),
  fin_entry_sources: (a) => fin.imports.flatMap((b) => b.rows.filter((r) => r.entryId === a.id).map((r) => ({ ...r, fileName: b.summary.name }))),
  fin_refund_candidates: (a) => fin.entries.filter((e) => !e.isRefund && e.flow === "out" && !e.endDay && e.currency === a.currency && e.day <= String(a.day)),
  fin_accounts: () => [...fin.accounts].sort((a, b) => a.sortOrder - b.sortOrder).map(accountOut),
  fin_account_create: undoable("添加账户", (a) => {
    const p = a.patch as Partial<FAccount>;
    const name = (p.name ?? "").trim();
    if (!name) throw "账户名不能为空";
    if (fin.accounts.some((x) => x.name === name)) throw `已经有叫「${name}」的账户了`;
    if (!p.currency) throw "请选择币种";
    const acc: FAccount = { id: nextId++, name, kind: p.kind ?? "bank", currency: p.currency, closed: p.closed ?? false, note: p.note ?? null, sortOrder: fin.accounts.length + 1, createdAt: now(), updatedAt: now() };
    fin.accounts.push(acc);
    return accountOut(acc);
  }),
  fin_account_update: undoable("修改账户", (a) => {
    const acc = finAccount(a.id as number);
    const p = a.patch as Partial<FAccount>;
    const used = fin.balances.some((b) => b.accountId === acc.id) || fin.holdings.some((h) => h.accountId === acc.id);
    if (p.currency && p.currency !== acc.currency && used) throw "这个账户已经有记录了，不能改币种；可以新建一个账户";
    Object.assign(acc, p, { name: (p.name ?? acc.name).trim(), updatedAt: now() });
    return accountOut(acc);
  }),
  fin_account_delete: undoable("删除账户", (a) => {
    fin.accounts = fin.accounts.filter((x) => x.id !== a.id);
    fin.balances = fin.balances.filter((b) => b.accountId !== a.id);
    fin.holdings = fin.holdings.filter((h) => h.accountId !== a.id);
    return null;
  }),
  fin_accounts_reorder: undoable("调整顺序", (a) => reorderPart(fin.accounts, a.ids as number[])),
  fin_assets: () => assetsOut(),
  fin_balances_save: undoable("更新余额", (a) => {
    const day = String(a.day);
    if (!/^\d{4}-\d{2}-\d{2}$/.test(day)) throw "日期不对";
    for (const b of a.balances as { accountId: number; amount: number | null }[]) {
      fin.balances = fin.balances.filter((x) => !(x.accountId === b.accountId && x.day === day));
      if (b.amount !== null) fin.balances.push({ accountId: b.accountId, day, amount: b.amount });
    }
    for (const r of a.rates as { currency: Cur; rate: number | null }[]) {
      if (r.rate !== null && !(r.rate > 0)) throw "汇率要大于 0";
      fin.rates = fin.rates.filter((x) => !(x.day === day && x.currency === r.currency));
      if (r.rate !== null) fin.rates.push({ day, currency: r.currency, rate: r.rate });
    }
    return null;
  }),
  fin_holdings: () => byDay(fin.holdings).sort((a, b) => a.accountId - b.accountId || a.day.localeCompare(b.day)).map(holdingOut),
  fin_holdings_save: undoable("更新持仓", (a) => {
    if (finAccount(a.accountId as number).kind !== "broker") throw "只有券商账户能记持仓";
    const rows = a.rows as { name: string; quantity: number; price: number }[];
    for (const r of rows) {
      if (!(r.quantity > 0)) throw `「${r.name}」的数量要大于 0`;
      if (!(r.price >= 0)) throw `「${r.name}」的单价不对`;
    }
    fin.holdings = fin.holdings.filter((h) => !(h.accountId === a.accountId && h.day === a.day));
    for (const r of rows) fin.holdings.push({ id: nextId++, accountId: a.accountId as number, day: String(a.day), name: r.name.trim(), quantity: r.quantity, price: r.price });
    return null;
  }),
  fin_entry_create: undoable("记一笔", (a) => {
    const e = newEntry(a.patch as Partial<FEntry>);
    checkEntry(e);
    fin.entries.push(e);
    return e;
  }),
  fin_entry_update: undoable("修改记录", (a) => {
    const e = finEntry(a.id);
    const next = { ...e, ...(a.patch as Partial<FEntry>), updatedAt: now() };
    checkEntry(next);
    Object.assign(e, next);
    return e;
  }),
  fin_entry_delete: undoable("删除记录", (a) => void (fin.entries = fin.entries.filter((e) => e.id !== a.id))),
  fin_entries_update: undoable("修改几笔记录", (a) => {
    const ids = a.ids as number[];
    if (ids.length === 0) throw "没有选中的记录";
    const next = ids.map((id) => ({ ...finEntry(id), ...(a.patch as Partial<FEntry>), updatedAt: now() }));
    next.forEach(checkEntry); // all or nothing
    next.forEach((n) => Object.assign(finEntry(n.id), n));
    return ids.length;
  }),
  fin_entries_delete: undoable("删除几笔记录", (a) => {
    const ids = a.ids as number[];
    ids.forEach(finEntry);
    fin.entries = fin.entries.filter((e) => !ids.includes(e.id));
    return ids.length;
  }),
  fin_fixed: () => [...fin.fixed].sort((a, b) => a.sortOrder - b.sortOrder),
  fin_fixed_create: undoable("添加固定支出", (a) => {
    const p = a.patch as Partial<FFixed>;
    const name = (p.name ?? "").trim();
    if (!name) throw "名称不能为空";
    if (fin.fixed.some((f) => f.name === name)) throw `已经有叫「${name}」的固定支出了`;
    const f: FFixed = { id: nextId++, flow: "out", amount: 0, currency: "CNY", kindId: null, rule: "monthly:1", stopped: false, note: null, sortOrder: fin.fixed.length + 1, createdAt: now(), updatedAt: now(), ...p, name, nextDay: p.nextDay ?? nextOnOrAfter(p.rule ?? "monthly:1", mockToday()) } as FFixed;
    if (!(f.amount > 0)) throw "金额要大于 0";
    checkKind(f.flow, f.kindId);
    fin.fixed.push(f);
    postDue(mockToday());
    return f;
  }),
  fin_fixed_update: undoable("修改固定支出", (a) => {
    const f = fin.fixed.find((x) => x.id === a.id)!;
    const next = { ...f, ...(a.patch as Partial<FFixed>), updatedAt: now() };
    if (!(next.amount > 0)) throw "金额要大于 0";
    checkKind(next.flow, next.kindId);
    Object.assign(f, next);
    postDue(mockToday());
    return f;
  }),
  fin_fixed_delete: undoable("删除固定支出", (a) => {
    fin.fixed = fin.fixed.filter((f) => f.id !== a.id);
    for (const e of fin.entries) if (e.fixedId === a.id) e.fixedId = null;
    return null;
  }),
  fin_fixed_reorder: undoable("调整顺序", (a) => reorderPart(fin.fixed, a.ids as number[])),
  fin_budgets: () => [...fin.budgets],
  fin_budgets_save: undoable("设预算", (a) => {
    for (const r of a.rows as { kindId: number; amount: number | null }[]) {
      fin.budgets = fin.budgets.filter((b) => !(b.kindId === r.kindId && b.currency === a.currency));
      if (r.amount !== null) fin.budgets.push({ kindId: r.kindId, currency: a.currency as Cur, amount: r.amount });
    }
    return null;
  }),
  fin_totals: () => {
    const m = new Map<string, { month: string; currency: Cur; flow: string; kindId: number | null; amount: number; count: number }>();
    for (const e of fin.entries) {
      for (const [month, part] of e.endDay ? spread(e.amount, e.day, e.endDay) : [[e.day.slice(0, 7), e.amount] as [string, number]]) {
        const k = `${month}|${e.currency}|${e.flow}|${e.kindId}`;
        const t = m.get(k) ?? { month, currency: e.currency, flow: e.flow, kindId: e.kindId, amount: 0, count: 0 };
        t.amount += part * (e.isRefund ? -1 : 1);
        t.count += 1;
        m.set(k, t);
      }
    }
    return [...m.values()].sort((a, b) => a.month.localeCompare(b.month));
  },
  daily_sweep: () => {
    const today = mockToday();
    let closed = 0;
    for (const t of tTasks) if (t.taskType === "checkin" && !t.done && t.dueDate && (t.dueDate < today || allChecked(t))) (markDone(t), closed++);
    return { closed, posted: postDue(today) };
  },
};

// ---- 投石问路 (jobs): mirrors jobs.rs loosely (own steps per application, current = last checked, follow-up) ----
type JStage = "wish" | "applied" | "active" | "got" | "closed";
type JStatus = { id: number; name: string; stage: JStage; sortOrder: number };
type JStep = { statusId: number; done: boolean; doneOn: string | null };
type JRow = {
  id: number; company: string; position: string | null; location: string | null; link: string | null; kindId: number | null;
  resume: string | null; note: string | null; followedOn: string | null; steps: JStep[]; createdAt: string; updatedAt: string;
};
let jb = { statuses: [] as JStatus[], jobs: [] as JRow[] };
seekerMock.job = (id) => jb.jobs.find((j) => j.id === id);
seekerMock.wrap = (label, f) => undoable(label, () => f())({}) as ReturnType<typeof f>;
(
  [["想投", "wish"], ["已投递", "applied"], ["网申测评 / 笔试", "active"], ["面试", "active"], ["Offer", "got"], ["已接受", "got"], ["被拒", "closed"]] as const
).forEach(([name, stage], i) => jb.statuses.push({ id: nextId++, name, stage, sortOrder: i + 1 }));
["官网", "内推", "Boss 直聘", "牛客", "LinkedIn", "学校", "其他"].forEach((n) => addKind("job_channel", n));
itemsUsing.job_channel = () => jb.jobs as never;
const jSorted = () => [...jb.statuses].sort((a, b) => a.sortOrder - b.sortOrder);
const jStatus = (id: number) => jb.statuses.find((x) => x.id === id)!;
const jStatusNamed = (n: string) => jb.statuses.find((x) => x.name === n)!;
const jOrder = (id: number) => jSorted().findIndex((s) => s.id === id);
const jobOut = (j: JRow) => {
  const steps = [...j.steps].sort((a, b) => jOrder(a.statusId) - jOrder(b.statusId));
  const last = steps.filter((s) => s.done).pop();
  const statusId = last?.statusId ?? jSorted().find((s) => s.stage === "wish")?.id ?? null;
  const stage = statusId !== null ? jStatus(statusId).stage : "wish";
  const appliedOn = steps.filter((s) => s.done && s.doneOn).map((s) => s.doneOn!).sort()[0] ?? null;
  const since = [last?.doneOn, j.followedOn].filter(Boolean).sort().pop() ?? null;
  const waitingDays = stage === "applied" && since ? Math.round((parseYmd(mockToday()).getTime() - parseYmd(since).getTime()) / 86400000) : null;
  return { ...j, steps, statusId, stage, appliedOn, waitingDays, followUp: waitingDays !== null && waitingDays >= 14 };
};
const jDefaultSteps = (): JStep[] => jSorted().filter((s) => s.stage !== "wish" && s.stage !== "closed").map((s) => ({ statusId: s.id, done: false, doneOn: null }));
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
    const j: JRow = { id: nextId++, company: "", position: null, location: null, link: null, kindId: null, resume: null, note: null, followedOn: null, steps: jDefaultSteps(), createdAt: now(), updatedAt: now() };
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
const jobHandlers: Record<string, (a: Args) => unknown> = {
  job_statuses: () => jSorted().map((st) => ({ ...st, count: jCount(st.id), used: jUsing(st.id) })),
  job_status_create: undoable("添加状态", (a) => {
    const name = String(a.name).trim();
    if (!name) throw "状态名不能为空";
    if (jb.statuses.some((x) => x.name === name)) throw `已经有「${name}」这个状态了`;
    const st = { id: nextId++, name, stage: (a.stage as JStage | undefined) ?? "active", sortOrder: jb.statuses.length + 1 };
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
    const j: JRow = { id: nextId++, company: "", position: null, location: null, link: null, kindId: null, resume: null, note: null, followedOn: null, steps: jDefaultSteps(), createdAt: now(), updatedAt: now() };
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

// ---- 念念不忘 (notes): mirrors notes.rs loosely (inline tags incl. sub-tags, refs both ways, rename) ----
// ---- 附件: copies kept in memory; images get a drawn preview (or the pasted bytes as a blob URL) ----
type AFile = { id: number; name: string; kind: "image" | "file"; bytes: number; missing: boolean };
const aFiles = new Map<number, { info: AFile; src: string }>();
/** "note:12" → file ids, in order (part of the undo snapshot, like the records). */
let aLinks: Record<string, number[]> = {};
const IMAGE_EXT = /\.(png|jpe?g|gif|webp|heic|heif|tiff?|bmp|avif)$/i;
const aPreview = (name: string, hue: number) =>
  "data:image/svg+xml;utf8," +
  encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" width="480" height="320"><rect width="480" height="320" fill="hsl(${hue} 45% 82%)"/><circle cx="380" cy="80" r="40" fill="hsl(${hue} 50% 92%)"/><path d="M0 320 L150 170 L260 260 L340 200 L480 320 Z" fill="hsl(${hue} 35% 62%)"/><text x="24" y="44" font-size="22" font-family="sans-serif" fill="hsl(${hue} 30% 30%)">${name.replace(/[<&]/g, "")}</text></svg>`,
  );
const aAdd = (name: string, bytes: number, src?: string): AFile => {
  const kind = IMAGE_EXT.test(name) ? "image" : "file";
  const info: AFile = { id: nextId++, name, kind, bytes, missing: false };
  aFiles.set(info.id, { info, src: src ?? (kind === "image" ? aPreview(name, (info.id * 47) % 360) : "") });
  return info;
};
const aOf = (owner: string, id: number) => (aLinks[`${owner}:${id}`] ?? []).map((f) => aFiles.get(f)?.info).filter((x): x is AFile => !!x);
const aSet = (owner: string, id: number, ids: number[] | undefined) => {
  if (ids === undefined) return;
  for (const f of ids) if (!aFiles.has(f)) throw "找不到这个附件";
  if (ids.length) aLinks[`${owner}:${id}`] = [...new Set(ids)];
  else delete aLinks[`${owner}:${id}`];
};
(window as unknown as { __pomeloFileSrc: (id: number) => string }).__pomeloFileSrc = (id) => aFiles.get(id)?.src ?? "";
const aUsed = () => new Set(Object.values(aLinks).flat());
const attachmentHandlers: Record<string, (a: Args) => unknown> = {
  attachments_add_paths: (a) => (a.paths as string[]).map((p) => aAdd(p.split("/").pop() || "附件", 120_000 + p.length * 1000)),
  attachments_add_bytes: (a) => {
    const bytes = a as unknown as Uint8Array;
    const head = Array.from(bytes.slice(0, 4));
    const png = head[0] === 0x89 && head[1] === 0x50;
    const jpg = head[0] === 0xff && head[1] === 0xd8;
    const gif = head[0] === 0x47 && head[1] === 0x49;
    const name = png ? "粘贴的图片.png" : jpg ? "粘贴的图片.jpg" : gif ? "粘贴的图片.gif" : "附件";
    return aAdd(name, bytes.length, png || jpg || gif ? URL.createObjectURL(new Blob([new Uint8Array(bytes)])) : "");
  },
  attachments_of: (a) => aOf(String(a.owner), Number(a.record)),
  attachment_open: () => null,
  attachments_usage: () => {
    const used = aUsed();
    const all = [...aFiles.values()].map((x) => x.info).filter((x) => !x.missing);
    const unused = all.filter((x) => !used.has(x.id));
    return { files: all.length, bytes: all.reduce((n, x) => n + x.bytes, 0), unused: unused.length, unusedBytes: unused.reduce((n, x) => n + x.bytes, 0), dir: "/mock/Pomelo OS Dev/attachments" };
  },
  attachments_clean: () => {
    const used = aUsed();
    const gone = [...aFiles.keys()].filter((id) => !used.has(id));
    gone.forEach((id) => aFiles.delete(id));
    return gone.length;
  },
};

type NRow = { id: number; content: string; pinned: boolean; refs: number[]; createdAt: string; updatedAt: string };
type NMeta = { pin: number | null; icon: string | null; order: number | null };
let nt = { notes: [] as NRow[], meta: new Map<string, NMeta>() };
const nTags = (c: string) => [...new Set(c.split("\n").flatMap((l) => tagSpans(l).map((t) => t.value)))];
const nUnder = (t: string, root: string) => t === root || t.startsWith(`${root}/`);
const nBrief = (n: NRow) => ({ id: n.id, createdAt: n.createdAt, excerpt: excerpt(n.content) });
const nOut = (n: NRow) => ({
  ...n,
  attachments: aOf("note", n.id),
  tags: nTags(n.content),
  refs: n.refs.map((r) => nt.notes.find((x) => x.id === r)).filter((x): x is NRow => !!x).map(nBrief),
  backrefs: nt.notes.filter((x) => x.refs.includes(n.id)).sort((a, b) => a.createdAt.localeCompare(b.createdAt)).map(nBrief),
  linked: links().backlinks("notes", n.id),
  tasks: tTasks.filter((t) => t.fromNote === n.id).sort((a, b) => a.id - b.id).map((t) => ({ id: t.id, title: t.title, done: t.done, groupId: t.groupId, goalId: t.goalId })),
});
const nClean = (c: unknown) => {
  const v = String(c ?? "").replace(/\r\n?/g, "\n").trim();
  if (!v) throw "笔记不能是空的";
  return v;
};
{
  const at = (daysAgo: number, hm: string) => {
    const d = parseYmd(dayOffset(-daysAgo));
    const [h, m] = hm.split(":").map(Number);
    d.setHours(h, m, Math.floor(Math.random() * 60));
    return d.toISOString();
  };
  const add = (daysAgo: number, hm: string, content: string, extra: Partial<NRow> = {}) => {
    const n: NRow = { id: nextId++, content, pinned: false, refs: [], createdAt: at(daysAgo, hm), updatedAt: at(daysAgo, hm), ...extra };
    nt.notes.push(n);
    return n;
  };
  const a = add(80, "21:10", "#读书/摘抄 \n「真正的发现之旅不在于寻找新风景，而在于拥有新眼光。」\n——普鲁斯特");
  add(64, "09:30", "#工作/会议 周会\n- 下周一交 **需求文档**\n  - 先给组长看一眼\n- 整理 ==上线清单==\n1. 测试\n2. 发布");
  const c = add(41, "23:02", "#想法 每天花五分钟回看今天记下的东西，比记更多东西有用。");
  add(30, "19:40", "#生活 周末去看了两套租房的公寓，中介说押一付三，月租 4500，离地铁十分钟。");
  add(40, "08:15", "#想法 关于 C++ 和 Rust 的一点 ++随想++：工具只是工具。", { refs: [c.id] });
  add(33, "12:40", "#读书/书单 想读：《置身事内》《枪炮、病菌与钢铁》 https://book.douban.com/");
  add(20, "19:05", "#生活/新加坡 周末去植物园，雨后很凉快。");
  add(12, "22:30", "#读书/摘抄 \n" + Array.from({ length: 14 }, (_, i) => `第 ${i + 1} 段：很长的摘抄，用来看折叠效果。这一段写得长一点，让卡片超过折叠的高度。`).join("\n"), { refs: [a.id] });
  add(3, "10:00", "#想法 #工作 把「念念不忘」当收件箱：想到就记，周末再整理。", { pinned: true });
  const park = add(21, "11:20", "#生活/新加坡 植物园拍的几张，雨后的颜色特别好。");
  aSet("note", park.id, [aAdd("植物园-1.jpg", 2_400_000).id, aAdd("植物园-2.jpg", 1_900_000).id, aAdd("路线图.pdf", 380_000).id]);
  add(1, "16:20", "随手记一句，没有标签。");
  // 那年今日: last year's and the year before's today
  const yearsAgo = (n: number, hm: string) => {
    const d = parseYmd(dayOffset(0));
    d.setFullYear(d.getFullYear() - n);
    const [h, m] = hm.split(":").map(Number);
    d.setHours(h, m, 0);
    return d.toISOString();
  };
  for (const [n, hm, content] of [[1, "19:20", "#生活 第一次自己做了红烧肉，比想象中简单。"], [1, "22:40", "#想法 慢一点也没关系，记下来就好。"], [2, "21:10", "#读书/摘抄 读完了《置身事内》第一章。"]] as const) {
    nt.notes.push({ id: nextId++, content, pinned: false, refs: [], createdAt: yearsAgo(n, hm), updatedAt: yearsAgo(n, hm) });
  }
  add(0, "09:05", "#生活 今天早点睡。");
}
const noteHandlers: Record<string, (a: Args) => unknown> = {
  notes_list: (a) => {
    const f = (a.filter ?? {}) as { tag?: string; day?: string; q?: string; id?: number };
    const words = (f.q ?? "").toLowerCase().split(/\s+/).filter(Boolean);
    const filtered = f.tag || f.day || words.length || f.id != null;
    return nt.notes
      .filter((n) => f.id == null || n.id === f.id)
      .filter((n) => !f.tag || nTags(n.content).some((t) => nUnder(t, f.tag!.replace(/^#/, ""))))
      .filter((n) => !f.day || toYmd(new Date(n.createdAt)) === f.day)
      .filter((n) => words.every((w) => n.content.toLowerCase().includes(w)))
      .sort((x, y) => (filtered ? 0 : Number(y.pinned) - Number(x.pinned)) || y.createdAt.localeCompare(x.createdAt))
      .map(nOut);
  },
  notes_overview: () => {
    const days = new Map<string, number>();
    const under = new Map<string, Set<number>>();
    for (const n of nt.notes) {
      const d = toYmd(new Date(n.createdAt));
      days.set(d, (days.get(d) ?? 0) + 1);
      for (const t of nTags(n.content)) {
        const segs = t.split("/");
        segs.forEach((_, i) => {
          const p = segs.slice(0, i + 1).join("/");
          under.set(p, (under.get(p) ?? new Set()).add(n.id));
        });
      }
    }
    return {
      total: nt.notes.length,
      days: [...days].sort().map(([day, count]) => ({ day, count })),
      tags: [...under].sort().map(([tag, ids]) => ({ tag, count: ids.size, icon: nt.meta.get(tag)?.icon ?? null, order: nt.meta.get(tag)?.order ?? null })),
      pinned: [...nt.meta].filter(([t, m]) => m.pin !== null && !t.includes("/") && under.has(t)).sort((a, b) => a[1].pin! - b[1].pin!).map(([t]) => t),
    };
  },
  notes_tag_set: undoable("标签设置", (a) => {
    const tag = String(a.tag).replace(/^#/, "");
    if (!nt.notes.some((n) => nTags(n.content).some((t) => nUnder(t, tag)))) throw `没有笔记用到「#${tag}」`;
    const p = a.patch as { pinned?: boolean; icon?: string | null };
    if (p.pinned === true && tag.includes("/")) throw "只能置顶第一级标签";
    const m = { ...(nt.meta.get(tag) ?? { pin: null, icon: null, order: null }) };
    if (p.pinned === true && m.pin === null) m.pin = Math.max(0, ...[...nt.meta.values()].map((x) => x.pin ?? 0)) + 1;
    if (p.pinned === false) m.pin = null;
    if ("icon" in p) m.icon = p.icon?.trim() || null;
    nMetaPut(tag, m);
    return null;
  }),
  note_create: undoable("添加笔记", (a) => {
    const p = a.patch as { content?: string; pinned?: boolean; refs?: number[]; attachments?: number[] };
    const n: NRow = { id: nextId++, content: nClean(p.content), pinned: !!p.pinned, refs: [...new Set(p.refs ?? [])], createdAt: now(), updatedAt: now() };
    nt.notes.push(n);
    aSet("note", n.id, p.attachments);
    return nOut(n);
  }),
  note_update: undoable("修改笔记", (a) => {
    const n = nt.notes.find((x) => x.id === a.id);
    if (!n) throw "找不到这条笔记，可能已经被删除了";
    const p = a.patch as { content?: string; pinned?: boolean; refs?: number[]; attachments?: number[] };
    if (p.content !== undefined) Object.assign(n, { content: nClean(p.content), updatedAt: now() });
    aSet("note", n.id, p.attachments);
    if (p.refs) {
      if (p.refs.includes(n.id)) throw "笔记不能引用它自己";
      n.refs = [...new Set(p.refs)];
    }
    if (p.pinned !== undefined) n.pinned = p.pinned;
    return nOut(n);
  }),
  note_delete: undoable("删除笔记", (a) => {
    nt.notes = nt.notes.filter((x) => x.id !== a.id);
    for (const n of nt.notes) n.refs = n.refs.filter((r) => r !== a.id);
    delete aLinks[`note:${a.id}`];
    for (const t of tTasks) if (t.fromNote === a.id) t.fromNote = null;
    return null;
  }),
  notes_tag_rename: undoable("标签改名", (a) => nRename(String(a.from), String(a.to))),
  notes_tag_place: undoable("移动标签", (a) => {
    const tag = String(a.tag).replace(/^#/, "");
    const parent = a.parent ? String(a.parent).replace(/^#/, "") : null;
    if (parent && nUnder(parent, tag)) throw "不能移到它自己下面";
    const to = (parent ? `${parent}/` : "") + tag.split("/").pop();
    const moved = to === tag ? 0 : nRename(tag, to);
    let place = 0;
    for (const t of new Set((a.order as string[]).map((x) => x.replace(/^#/, "")))) {
      if ((t.includes("/") ? t.slice(0, t.lastIndexOf("/")) : null) !== parent) throw `「#${t}」不在同一层`;
      nMetaPut(t, { ...(nt.meta.get(t) ?? { pin: null, icon: null, order: null }), order: ++place });
    }
    return moved;
  }),
  notes_tag_pins: undoable("置顶标签排序", (a) => {
    (a.order as string[]).forEach((t, i) => {
      const m = nt.meta.get(t);
      if (m) m.pin = i + 1;
    });
    return null;
  }),
  notes_tag_delete: undoable("删除标签", (a) => {
    const tag = String(a.tag).replace(/^#/, "");
    const hit = nt.notes.filter((n) => nTags(n.content).some((t) => nUnder(t, tag)));
    if (!hit.length) throw `没有笔记用到「#${tag}」`;
    let kept = 0;
    if (a.notes) {
      const gone = new Set(hit.map((n) => n.id));
      nt.notes = nt.notes.filter((n) => !gone.has(n.id));
      for (const n of nt.notes) n.refs = n.refs.filter((r) => !gone.has(r));
    } else {
      for (const n of hit) {
        const next = n.content
          .split("\n")
          .flatMap((l) => {
            const spans = tagSpans(l).filter((t) => nUnder(t.value, tag));
            if (!spans.length) return [l];
            let out = "";
            let last = 0;
            for (const t of spans) {
              let end = t.end;
              while (l[end] && !/\s/.test(l[end])) end++;
              let start = t.start;
              if (/\s/.test(l[end] ?? "")) end++;
              else if (start > last && /\s/.test(l[start - 1])) start--;
              out += l.slice(last, start);
              last = end;
            }
            out = (out + l.slice(last)).trimEnd();
            return /^\s*(?:[-*]|\d+[.)])?\s*$/.test(out) ? [] : [out];
          })
          .join("\n")
          .trim();
        if (next) Object.assign(n, { content: next, updatedAt: now() });
        else kept++;
      }
    }
    const used = new Set(nt.notes.flatMap((n) => nTags(n.content).flatMap((t) => t.split("/").map((_, i, a) => a.slice(0, i + 1).join("/")))));
    for (const t of [...nt.meta.keys()]) if (nUnder(t, tag) && !used.has(t)) nt.meta.delete(t);
    return [hit.length - kept, kept];
  }),
};

function nMetaPut(tag: string, m: NMeta) {
  if (m.pin === null && m.icon === null && m.order === null) nt.meta.delete(tag);
  else nt.meta.set(tag, m);
}

function nRename(fromRaw: string, toRaw: string): number {
    const from = fromRaw.replace(/^#/, "");
    const to = toRaw.trim().replace(/^#/, "").replace(/\/+$/, "");
    if (!to) throw "标签不能为空";
    if (/[\s#]/.test(to)) throw "标签里不能有空格或 #";
    if (to === from) return 0;
    if (nUnder(to, from)) throw "不能改成它自己下面的标签";
    let k = 0;
    for (const n of nt.notes) {
      if (!nTags(n.content).some((t) => nUnder(t, from))) continue;
      n.content = n.content
        .split("\n")
        .map((l) => {
          let out = "";
          let last = 0;
          for (const t of tagSpans(l)) {
            if (!nUnder(t.value, from)) continue;
            out += l.slice(last, t.start + 1) + to + t.value.slice(from.length);
            last = t.end;
          }
          return out + l.slice(last);
        })
        .join("\n");
      k++;
    }
    if (!k) throw `没有笔记用到「#${from}」`;
    const parentOf = (t: string) => (t.includes("/") ? t.slice(0, t.lastIndexOf("/")) : null);
    for (const [t, m] of [...nt.meta]) {
      if (!nUnder(t, from)) continue;
      nt.meta.delete(t);
      const target = to + t.slice(from.length);
      const old = nt.meta.get(target);
      const order = old?.order ?? (t === from && parentOf(from) !== parentOf(to) ? null : m.order);
      nMetaPut(target, { pin: target.includes("/") ? null : (old?.pin ?? m.pin), icon: old?.icon ?? m.icon, order });
    }
    return k;
}

// ---- 芝麻开门 (vault): no crypto here — a known test master password and plain rows. URL:
// `&vault=new|open` picks the start (default locked), `&touch=fail|none` how Touch ID behaves.
type VRow = { id: number; name: string; link: string | null; username: string | null; account: string | null; password: string | null; note: string | null; categoryId: number | null; archived: boolean; createdAt: string; updatedAt: string; sortOrder: number };
type VCat = { id: number; name: string; sortOrder: number };
const vParams = new URLSearchParams(location.search);
const vt = {
  master: vParams.get("vault") === "new" ? null : ("mock-master-1" as string | null),
  open: vParams.get("vault") === "open",
  failed: false,
  touch: vParams.get("touch") !== "none",
  items: [] as VRow[],
  cats: [] as VCat[],
};
{
  const cat = (name: string) => {
    vt.cats.push({ id: nextId++, name, sortOrder: vt.cats.length + 1 });
    return vt.cats[vt.cats.length - 1].id;
  };
  const [work, life] = [cat("工作"), cat("生活")];
  const add = (p: Partial<VRow>) =>
    vt.items.push({ id: nextId++, name: "", link: null, username: null, account: null, password: null, note: null, categoryId: null, archived: false, createdAt: now(), updatedAt: now(), sortOrder: 0, ...p });
  add({ name: "GitHub", link: "https://github.com/login", username: "pomelo-dev", account: "me@example.com", password: "kfwmqa-Pzhtdv-xr4ena", categoryId: work });
  add({ name: "网易云音乐", link: "music.163.com", account: "138 0000 0000", password: "示例密码 123", categoryId: life });
  add({ name: "学校 VPN", username: "e1234567", password: "abc", note: "每学期要改一次", categoryId: work, archived: true });
  add({ name: "Wi-Fi 家里", password: "home-wifi-2026" });
}
const vStatus = () =>
  vt.master === null
    ? { state: "new", touch: false, reason: null }
    : vt.open
      ? { state: "open", touch: false, reason: null }
      : { state: "locked", touch: vt.touch && !vt.failed, reason: !vt.touch ? "none" : vt.failed ? "failed" : null };
const vOpen = () => {
  if (!vt.open) throw "芝麻开门已经锁上了";
};
// 见字如面 (articlesMock.ts): its files are the attachments here, its locked ones open with the vault
initArticles({ aAdd, aOf, aSet, vaultOpen: () => vt.open });
youziArticlesMock.article = (id) => {
  const r = ar.rows.find((x) => x.id === id);
  return r && { locked: r.locked, trashed: !!r.trashedAt };
};
const vFields = (f: Partial<VRow>) => {
  const t = (s: unknown) => (typeof s === "string" && s.trim() ? s.trim() : null);
  if (!String(f.name ?? "").trim()) throw "名称不能为空";
  return { name: String(f.name).trim(), link: t(f.link), username: t(f.username), account: t(f.account), password: f.password || null, note: t(f.note) };
};
const vCat = (id: unknown) => {
  if (id == null) return null;
  if (!vt.cats.some((c) => c.id === id)) throw "找不到这个分类，可能已经被删除了";
  return id as number;
};
const vCatName = (name: unknown, except: number | null) => {
  const n = String(name ?? "").trim();
  if (!n) throw "分类名称不能为空";
  if ([...n].length > 20) throw "分类名称太长了（最多 20 个字）";
  if (vt.cats.some((c) => c.name === n && c.id !== except)) throw `已经有「${n}」这个分类了`;
  return n;
};
const vaultHandlers: Record<string, (a: Args) => unknown> = {
  vault_status: vStatus,
  vault_setup: (a) => {
    if (vt.master !== null) throw "已经设置过主密码了";
    if (String(a.password).length < 8) throw "主密码至少要 8 个字符";
    vt.master = String(a.password);
    vt.open = true;
    return vStatus();
  },
  vault_unlock: (a) => {
    if (a.password !== vt.master) throw "主密码不对";
    Object.assign(vt, { open: true, failed: false });
    return vStatus();
  },
  vault_unlock_touch: async () => {
    await new Promise((r) => setTimeout(r, 600)); // the system prompt
    if (vParams.get("touch") === "fail") {
      vt.failed = true;
      throw "Touch ID 没有通过，请输入主密码";
    }
    vt.open = true;
    return vStatus();
  },
  vault_lock: () => void (vt.open = false),
  vault_touch: () => vt.open,
  vault_change_password: (a) => {
    if (a.old !== vt.master) throw "原来的主密码不对";
    if (String(a.new).length < 8) throw "主密码至少要 8 个字符";
    if (a.old === a.new) throw "新主密码和原来的一样";
    Object.assign(vt, { master: String(a.new), open: true, failed: false });
    return vStatus();
  },
  vault_list: () => {
    vOpen();
    return [...vt.items].sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id).map(({ password, note, createdAt: _c, ...r }) => ({ ...r, hasPassword: !!password, hasNote: !!note }));
  },
  vault_get: (a) => {
    vOpen();
    const r = vt.items.find((x) => x.id === a.id);
    if (!r) throw "找不到这条密码，可能已经被删除了";
    return { ...r };
  },
  vault_create: undoable("添加密码", (a) => {
    vOpen();
    const top = Math.max(0, ...vt.items.map((x) => x.sortOrder));
    const r: VRow = { id: nextId++, ...vFields(a.fields as Partial<VRow>), categoryId: vCat(a.category), archived: false, createdAt: now(), updatedAt: now(), sortOrder: top > 0 ? top + 1 : 0 };
    vt.items.push(r);
    return r;
  }),
  vault_update: undoable("修改密码", (a) => {
    vOpen();
    const r = vt.items.find((x) => x.id === a.id)!;
    Object.assign(r, vFields(a.fields as Partial<VRow>), { categoryId: vCat(a.category), updatedAt: now() });
    return r;
  }),
  vault_archive: (a) =>
    undoable(a.archived ? "归档密码" : "取消归档", () => {
      vOpen();
      const r = vt.items.find((x) => x.id === a.id);
      if (!r) throw "找不到这条密码，可能已经被删除了";
      r.archived = !!a.archived;
      return null;
    })(a),
  vault_categories: () => {
    vOpen();
    return [...vt.cats].sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
  },
  vault_category_create: undoable("新建分类", (a) => {
    vOpen();
    const c: VCat = { id: nextId++, name: vCatName(a.name, null), sortOrder: Math.max(0, ...vt.cats.map((c) => c.sortOrder)) + 1 };
    vt.cats.push(c);
    return c;
  }),
  vault_category_rename: undoable("分类改名", (a) => {
    vOpen();
    const c = vt.cats.find((x) => x.id === a.id);
    if (!c) throw "找不到这个分类，可能已经被删除了";
    c.name = vCatName(a.name, c.id);
    return c;
  }),
  vault_category_delete: undoable("删除分类", (a) => {
    vOpen();
    vt.cats = vt.cats.filter((c) => c.id !== a.id);
    vt.items.forEach((r) => r.categoryId === a.id && (r.categoryId = null));
    return null;
  }),
  vault_category_reorder: undoable("分类排序", (a) => {
    vOpen();
    reorderPart(vt.cats, a.ids as number[]);
    return null;
  }),
  vault_reorder: undoable("排序", (a) => {
    vOpen();
    const ids = a.ids as number[];
    if (!vt.items.some((x) => x.sortOrder > 0) && ids.length !== vt.items.length) throw "列表已经变了，请刷新后再拖";
    reorderPart([...vt.items].sort((x, y) => x.sortOrder - y.sortOrder || x.id - y.id), ids);
    return null;
  }),
  vault_delete: undoable("删除密码", (a) => {
    vOpen();
    vt.items = vt.items.filter((x) => x.id !== a.id);
    return null;
  }),
  vault_copy: (a) => {
    vOpen();
    const r = vt.items.find((x) => x.id === a.id)!;
    (window as unknown as { __mockClipboard: unknown }).__mockClipboard = r[a.field as "password"];
    return null;
  },
  vault_generate: () => "kfwmqa-Pzhtdv-xr4ena",
};

// ---- 来日方长 (days): mirrors days.rs loosely (next occurrence, 还有 / 已经, 周年 / 岁, soon, order, one pinned) ----
type DKind = "day" | "birthday" | "document";
type DGift = { year: string; gift: string };
type DRow = { id: number; kind: DKind; name: string; date: string; repeat: string; remind: number[]; pinned: boolean; note: string | null; ideas: string | null; gifts: DGift[]; createdAt: string; updatedAt: string };
let dy: DRow[] = [];
const dOn = (y: number, m: number, d: number) => `${y}-${String(m).padStart(2, "0")}-${String(Math.min(d, new Date(y, m, 0).getDate())).padStart(2, "0")}`;
function dayOut(r: DRow) {
  const today = mockToday();
  const [m, d] = [Number(r.date.slice(-5, -3)), Number(r.date.slice(-2))];
  const y0 = r.date.startsWith("--") ? null : Number(r.date.slice(0, 4));
  const ty = Number(today.slice(0, 4));
  const yearly = () => (dOn(ty, m, d) >= today ? dOn(ty, m, d) : dOn(ty + 1, m, d));
  let [next, nth] = [r.date, null as number | null];
  if (r.kind === "birthday") {
    next = yearly();
    nth = y0 !== null && Number(next.slice(0, 4)) >= y0 ? Number(next.slice(0, 4)) - y0 : null;
  } else if (r.kind === "day" && r.date < today) {
    if (r.repeat === "year") [next, nth] = [yearly(), Number(yearly().slice(0, 4)) - y0!];
    else if (r.repeat === "week") next = addDays(today, (parseYmd(r.date).getDay() - parseYmd(today).getDay() + 7) % 7);
    else if (r.repeat === "month")
      for (let k = 0; ; k++) {
        const first = new Date(ty, Number(today.slice(5, 7)) - 1 + k, 1);
        const c = dOn(first.getFullYear(), first.getMonth() + 1, d);
        if (c >= today) {
          next = c;
          break;
        }
      }
  }
  const days = Math.round((parseYmd(next).getTime() - parseYmd(today).getTime()) / 86400000);
  const lead = r.remind[0];
  return { ...r, next, days, nth, soon: (r.kind === "document" && days < 0) || (lead !== undefined && days >= 0 && days <= lead), today: r.remind.length > 0 && days >= 0 && (days === 0 || r.remind.includes(days)) };
}
const dRank = (x: ReturnType<typeof dayOut>) => (x.kind === "document" && x.days < 0 ? [0, x.days] : x.days >= 0 ? [1, x.days] : [2, -x.days]);
const daysList = () => dy.map(dayOut).sort((a, b) => dRank(a)[0] - dRank(b)[0] || dRank(a)[1] - dRank(b)[1] || a.id - b.id);
/** The row with `p` applied and checked (throws before anything changes). */
function dChecked(r: DRow, p: Partial<DRow>): DRow {
  const x = { ...r, ...p, remind: [...new Set(p.remind ?? r.remind)].sort((a, b) => b - a) };
  x.name = (x.name ?? "").trim();
  if (!x.name) throw "名称不能为空";
  if (!/^(\d{4}|-)-?\d{2}-\d{2}$/.test(x.date ?? "")) throw "日期格式不对";
  if (x.date.startsWith("--") && x.kind !== "birthday") throw "只有生日可以不记年份";
  if (x.remind.length > 5) throw "提醒最多设 5 个";
  if (x.kind === "birthday") x.repeat = "year";
  if (x.kind === "document") x.repeat = "none";
  if (x.kind !== "birthday") [x.ideas, x.gifts] = [null, []];
  if (x.gifts.some((g) => !g.gift.trim())) throw "送了什么不能为空";
  x.gifts = [...x.gifts].sort((a, b) => b.year.localeCompare(a.year));
  return x;
}
const dPin = (id: number) => dy.forEach((x) => x.id !== id && (x.pinned = false));
const addDay = (p: Partial<DRow>) => {
  const r = dChecked({ id: nextId++, kind: "day", name: "", date: "", repeat: "none", remind: [], pinned: false, note: null, ideas: null, gifts: [], createdAt: now(), updatedAt: now() }, p);
  if (r.pinned) dPin(r.id);
  dy.push(r);
  return r;
};
{
  const t = mockToday();
  const md = (n: number) => addDays(t, n).slice(5);
  addDay({ kind: "day", name: "在一起", date: `2019-${md(50)}`, repeat: "year", remind: [7], pinned: true });
  addDay({ kind: "birthday", name: "妈妈", date: `1965-${md(5)}`, remind: [7], ideas: "她说过想要一条羊绒围巾", gifts: [{ year: "2025", gift: "保温杯" }, { year: "2024", gift: "按摩仪" }] });
  addDay({ kind: "birthday", name: "小柚", date: `--${md(90)}`, remind: [7], ideas: "拼图" });
  addDay({ kind: "document", name: "护照", date: addDays(t, 40), remind: [60, 30] });
  addDay({ kind: "document", name: "驾照", date: addDays(t, -3), remind: [30] });
  addDay({ kind: "day", name: "雅思考试", date: addDays(t, 20), remind: [7, 1] });
  addDay({ kind: "day", name: "搬到新家", date: addDays(t, -120) });
  addDay({ kind: "day", name: "交房租", date: addDays(t, -40), repeat: "month", remind: [3] });
}
const dayHandlers: Record<string, (a: Args) => unknown> = {
  days_list: () => daysList(),
  day_create: undoable("添加日子", (a) => dayOut(addDay(a.patch as Partial<DRow>))),
  day_update: undoable("修改日子", (a) => {
    const i = dy.findIndex((x) => x.id === a.id);
    if (i < 0) throw "找不到这个日子，可能已经被删除了";
    const p = a.patch as Partial<DRow>;
    dy[i] = { ...dChecked(dy[i], p), updatedAt: now() };
    if (p.pinned) dPin(dy[i].id);
    return dayOut(dy[i]);
  }),
  day_delete: undoable("删除日子", (a) => {
    dy = dy.filter((x) => x.id !== a.id);
    return null;
  }),
};

// ---- 五花八门 / 循序渐进 (custom.rs, lists.rs, progress.rs): made modules "list/<id>" / "progress/<id>" ----
type CMod = { id: number; template: "list" | "progress"; name: string; icon: string; courseWord: string; lessonWord: string; createdAt: string; updatedAt: string };
type CField = { id: number; moduleId: number; name: string; type: string; options: string[]; shown: boolean; sortOrder: number };
type CItem = { id: number; moduleId: number; name: string; values: Record<string, unknown>; sortOrder: number; createdAt: string; updatedAt: string };
type CCourse = { id: number; moduleId: number; name: string; note: string | null; sortOrder: number; createdAt: string; updatedAt: string };
type CLesson = { id: number; courseId: number; code: string | null; kindId: number | null; title: string; status: string; finishedMonth: string | null; note: string | null; sortOrder: number; createdAt: string; updatedAt: string };
let cm = { mods: [] as CMod[], fields: [] as CField[], items: [] as CItem[], courses: [] as CCourse[], lessons: [] as CLesson[], seq: 0 };
const C_TAKEN = ["首页", "设置", "一步一步", "摸鱼读读", "好奇看看", "随意画画", "出门走走", "钱来钱往", "投石问路", "念念不忘", "来日方长", "芝麻开门", "柚子", "五花八门", "循序渐进"];
const cKey = (m: CMod) => `${m.template}/${m.id}`;
const cModOut = (m: CMod) => ({ ...m, key: cKey(m), count: m.template === "list" ? cm.items.filter((i) => i.moduleId === m.id).length : cm.courses.filter((c) => c.moduleId === m.id).length });
const cCourseOut = (c: CCourse) => {
  const ls = cm.lessons.filter((l) => l.courseId === c.id);
  return { ...c, total: ls.length, done: ls.filter((l) => l.status === "done").length, doing: ls.filter((l) => l.status === "doing").length };
};
const cNext = <T extends { sortOrder: number }>(xs: T[]) => Math.max(0, ...xs.map((x) => x.sortOrder)) + 1;
function cModCheck(p: Partial<CMod>, except?: number) {
  const name = (p.name ?? "").trim();
  if (!name) throw "名称不能为空";
  if (C_TAKEN.includes(name)) throw `「${name}」已经是柚儿园里的名字了，换一个吧`;
  if (cm.mods.some((m) => m.name === name && m.id !== except)) throw `已经有叫「${name}」的模块了`;
  if (p.template === "progress" && (!p.courseWord?.trim() || !p.lessonWord?.trim())) throw "叫法不能为空";
  if (p.template === "progress" && p.courseWord!.trim() === p.lessonWord!.trim()) throw "两层的叫法不能一样";
  return name;
}
function cValue(f: CField, v: unknown): unknown {
  if (v === null || v === undefined || v === "" || v === false) return undefined;
  if (f.type === "number") {
    const n = Number(v);
    if (!Number.isFinite(n)) throw `「${f.name}」要填数字`;
    return n;
  }
  if (f.type === "select" && !f.options.includes(String(v))) throw `「${f.name}」没有「${v}」这个选项`;
  if (f.type === "multi") {
    const xs = (v as string[]).filter((x) => f.options.includes(x));
    return xs.length ? f.options.filter((o) => xs.includes(o)) : undefined;
  }
  if (f.type === "rating" && !(Number(v) >= 1 && Number(v) <= 5)) throw "评分只能是 1～5 星";
  if (f.type === "year") {
    const y = String(v).trim().slice(0, 4);
    if (!/^\d{4}$/.test(y) || +y < 1900 || +y > 2100) throw `「${f.name}」要填 2026 这样的年份`;
    return y;
  }
  return typeof v === "string" ? v.trim() || undefined : v;
}
function cMerge(moduleId: number, old: Record<string, unknown>, patch?: Record<string, unknown>) {
  const out = { ...old };
  for (const [k, v] of Object.entries(patch ?? {})) {
    const f = cm.fields.find((x) => x.id === Number(k) && x.moduleId === moduleId);
    if (!f) throw "找不到这个字段，可能已经被删除了";
    const x = cValue(f, v);
    if (x === undefined) delete out[k];
    else out[k] = x;
  }
  return out;
}
const cAddMod = (p: Partial<CMod>) => {
  const name = cModCheck(p);
  const m: CMod = { id: ++cm.seq, template: p.template!, name, icon: p.icon ?? "shapes", courseWord: p.template === "progress" ? p.courseWord!.trim() : "", lessonWord: p.template === "progress" ? p.lessonWord!.trim() : "", createdAt: now(), updatedAt: now() };
  cm.mods.push(m);
  return m;
};
const cAddField = (moduleId: number, p: { name: string; type: string; options?: { name: string }[]; shown?: boolean }) => {
  const name = p.name?.trim();
  if (!name) throw "字段名不能为空";
  if (name === "名称") throw "「名称」每个清单都有，换一个字段名吧";
  if (cm.fields.some((f) => f.moduleId === moduleId && f.name === name)) throw `已经有叫「${name}」的字段了`;
  const f: CField = { id: nextId++, moduleId, name, type: p.type, options: (p.options ?? []).map((o) => o.name.trim()).filter(Boolean), shown: p.shown ?? true, sortOrder: cNext(cm.fields.filter((x) => x.moduleId === moduleId)) };
  cm.fields.push(f);
  return f;
};
const cAddItem = (moduleId: number, name: string, values: Record<string, unknown> = {}) => {
  if (!name?.trim()) throw "名称不能为空";
  const it: CItem = { id: nextId++, moduleId, name: name.trim(), values: cMerge(moduleId, {}, values), sortOrder: cNext(cm.items.filter((x) => x.moduleId === moduleId)), createdAt: now(), updatedAt: now() };
  cm.items.push(it);
  return it;
};
const cAddCourse = (moduleId: number, name: string, note: string | null = null) => {
  const m = cm.mods.find((x) => x.id === moduleId)!;
  if (!name?.trim()) throw `${m.courseWord}名不能为空`;
  if (cm.courses.some((c) => c.moduleId === moduleId && c.name === name.trim())) throw `已经有叫「${name.trim()}」的${m.courseWord}了`;
  const c: CCourse = { id: nextId++, moduleId, name: name.trim(), note, sortOrder: cNext(cm.courses.filter((x) => x.moduleId === moduleId)), createdAt: now(), updatedAt: now() };
  cm.courses.push(c);
  return c;
};
const cLessonSave = (l: CLesson, p: Partial<CLesson>, wasDone: boolean) => {
  Object.assign(l, p);
  if (!l.title?.trim()) throw "名称不能为空";
  l.title = l.title.trim();
  if (l.status === "unmarked") l.status = "todo";
  if (l.status === "done" && !wasDone && !l.finishedMonth && !("finishedMonth" in p)) l.finishedMonth = month();
};
const cAddLesson = (courseId: number, p: Partial<CLesson>) => {
  const l: CLesson = { id: nextId++, courseId, code: null, kindId: null, title: "", status: "todo", finishedMonth: null, note: null, sortOrder: cNext(cm.lessons.filter((x) => x.courseId === courseId)), createdAt: now(), updatedAt: now() };
  cLessonSave(l, p, false);
  cm.lessons.push(l);
  return l;
};
{
  const games = cAddMod({ template: "list", name: "游戏", icon: "gamepad-2" });
  const plat = cAddField(games.id, { name: "平台", type: "select", options: [{ name: "Switch" }, { name: "PC" }, { name: "PS5" }] });
  const tags = cAddField(games.id, { name: "标签", type: "multi", options: [{ name: "解谜" }, { name: "冒险" }, { name: "独立" }, { name: "种田" }] });
  const rate = cAddField(games.id, { name: "评分", type: "rating" });
  const done = cAddField(games.id, { name: "通关", type: "check" });
  const hours = cAddField(games.id, { name: "时长", type: "number" });
  const year = cAddField(games.id, { name: "玩过", type: "year" });
  cAddField(games.id, { name: "感想", type: "longtext", shown: false });
  cAddItem(games.id, "塞尔达传说 王国之泪", { [plat.id]: "Switch", [tags.id]: ["冒险", "解谜"], [rate.id]: 5, [done.id]: true, [hours.id]: 120, [year.id]: "2024" });
  cAddItem(games.id, "星露谷物语", { [plat.id]: "PC", [tags.id]: ["种田", "独立"], [rate.id]: 4, [hours.id]: 60 });
  cAddItem(games.id, "纪念碑谷", { [tags.id]: ["解谜"], [rate.id]: 4, [done.id]: true });
  cAddItem(games.id, "艾尔登法环", { [plat.id]: "PS5" });
  const jp = cAddMod({ template: "progress", name: "日语", icon: "languages", courseWord: "课程", lessonWord: "课节" });
  const n5 = cAddCourse(jp.id, "N5 入门");
  const jk = ["发音", "会话", "语法"].map((n) => addKind(`progress/${jp.id}`, n).id);
  ["五十音", "问候", "数字", "时间", "购物"].forEach((t, i) => cAddLesson(n5.id, { code: String(i + 1), title: t, kindId: [jk[0], jk[1], null, jk[2], jk[1]][i], status: i < 2 ? "done" : i === 2 ? "doing" : "todo", finishedMonth: i < 2 ? `2026-0${8 + i}` : null }));
  const n4 = cAddCourse(jp.id, "N4 进阶");
  ["动词变形", "て形"].forEach((t, i) => cAddLesson(n4.id, { code: String(i + 1), title: t }));
}
const customHandlers: Record<string, (a: Args) => unknown> = {
  custom_list: () => cm.mods.map(cModOut),
  custom_create: undoable("新建模块", (a) => cModOut(cAddMod(a.patch as Partial<CMod>))),
  custom_update: undoable("修改模块", (a) => {
    const m = cm.mods.find((x) => x.id === a.id);
    if (!m) throw "找不到这个模块，可能已经被删除了";
    const p = { ...m, ...(a.patch as Partial<CMod>) };
    p.name = cModCheck(p, m.id);
    Object.assign(m, p, { updatedAt: now() });
    return cModOut(m);
  }),
  custom_delete: undoable("删除模块", (a) => {
    kinds = kinds.filter((k) => k.module !== `progress/${a.id}`);
    const courses = cm.courses.filter((c) => c.moduleId === a.id).map((c) => c.id);
    cm = { ...cm, mods: cm.mods.filter((m) => m.id !== a.id), fields: cm.fields.filter((f) => f.moduleId !== a.id), items: cm.items.filter((i) => i.moduleId !== a.id), courses: cm.courses.filter((c) => c.moduleId !== a.id), lessons: cm.lessons.filter((l) => !courses.includes(l.courseId)) };
    return null;
  }),
  list_fields: (a) => cm.fields.filter((f) => f.moduleId === a.moduleId).sort((x, y) => x.sortOrder - y.sortOrder),
  list_field_create: undoable("添加字段", (a) => cAddField(Number(a.moduleId), a.patch as never)),
  list_field_update: undoable("修改字段", (a) => {
    const f = cm.fields.find((x) => x.id === a.id)!;
    const p = a.patch as { name?: string; shown?: boolean; options?: { name: string; was?: string | null }[] };
    if (p.name !== undefined) {
      const name = p.name.trim();
      if (!name) throw "字段名不能为空";
      if (cm.fields.some((x) => x.moduleId === f.moduleId && x.name === name && x.id !== f.id)) throw `已经有叫「${name}」的字段了`;
      f.name = name;
    }
    if (p.shown !== undefined) f.shown = p.shown;
    if (p.options && (f.type === "select" || f.type === "multi")) {
      const renamed = new Map(p.options.filter((o) => o.was).map((o) => [o.was!, o.name.trim()]));
      f.options = p.options.map((o) => o.name.trim()).filter(Boolean);
      for (const it of cm.items.filter((i) => i.moduleId === f.moduleId)) {
        const v = it.values[f.id];
        if (v === undefined) continue;
        const next = Array.isArray(v) ? (v as string[]).map((x) => renamed.get(x)).filter((x): x is string => !!x) : renamed.get(String(v));
        if (!next || (Array.isArray(next) && !next.length)) delete it.values[f.id];
        else it.values[f.id] = next;
      }
    }
    return f;
  }),
  list_field_delete: undoable("删除字段", (a) => {
    const f = cm.fields.find((x) => x.id === a.id)!;
    cm.fields = cm.fields.filter((x) => x.id !== f.id);
    cm.items.filter((i) => i.moduleId === f.moduleId).forEach((i) => delete i.values[f.id]);
    return null;
  }),
  list_fields_reorder: undoable("调整顺序", (a) => (a.ids as number[]).forEach((id, i) => (cm.fields.find((f) => f.id === id)!.sortOrder = i + 1))),
  list_items: (a) => cm.items.filter((i) => i.moduleId === a.moduleId).sort((x, y) => x.sortOrder - y.sortOrder),
  list_item_create: undoable("添加条目", (a) => {
    const p = a.patch as { name: string; values?: Record<string, unknown> };
    return cAddItem(Number(a.moduleId), p.name, p.values);
  }),
  list_item_update: undoable("修改条目", (a) => {
    const it = cm.items.find((x) => x.id === a.id)!;
    const p = a.patch as { name?: string; values?: Record<string, unknown> };
    if (p.name !== undefined && !p.name.trim()) throw "名称不能为空";
    Object.assign(it, { name: p.name?.trim() ?? it.name, values: cMerge(it.moduleId, it.values, p.values), updatedAt: now() });
    return it;
  }),
  list_item_delete: undoable("删除条目", (a) => {
    cm.items = cm.items.filter((x) => x.id !== a.id);
    return null;
  }),
  list_items_reorder: undoable("调整顺序", (a) => {
    const all = cm.items.filter((i) => i.moduleId === a.moduleId).sort((x, y) => x.sortOrder - y.sortOrder);
    const slots = all.filter((i) => (a.ids as number[]).includes(i.id)).map((i) => i.sortOrder);
    (a.ids as number[]).forEach((id, k) => (cm.items.find((i) => i.id === id)!.sortOrder = slots[k]));
  }),
  progress_courses: (a) => cm.courses.filter((c) => c.moduleId === a.moduleId).sort((x, y) => x.sortOrder - y.sortOrder).map(cCourseOut),
  progress_course_create: undoable("添加", (a) => {
    const p = a.patch as { name: string; note?: string | null };
    return cCourseOut(cAddCourse(Number(a.moduleId), p.name, p.note ?? null));
  }),
  progress_course_update: undoable("修改", (a) => {
    const c = cm.courses.find((x) => x.id === a.id)!;
    Object.assign(c, a.patch as object, { updatedAt: now() });
    return cCourseOut(c);
  }),
  progress_course_delete: undoable("删除", (a) => {
    cm.courses = cm.courses.filter((x) => x.id !== a.id);
    cm.lessons = cm.lessons.filter((l) => l.courseId !== a.id);
    return null;
  }),
  progress_courses_reorder: undoable("调整顺序", (a) => (a.ids as number[]).forEach((id, i) => (cm.courses.find((c) => c.id === id)!.sortOrder = i + 1))),
  progress_lessons: (a) => cm.lessons.filter((l) => l.courseId === a.courseId).sort((x, y) => x.sortOrder - y.sortOrder),
  progress_lesson_create: undoable("添加", (a) => cAddLesson(Number(a.courseId), a.patch as Partial<CLesson>)),
  progress_lesson_update: undoable("修改", (a) => {
    const l = cm.lessons.find((x) => x.id === a.id)!;
    cLessonSave(l, a.patch as Partial<CLesson>, l.status === "done");
    l.updatedAt = now();
    return l;
  }),
  progress_lesson_delete: undoable("删除", (a) => {
    cm.lessons = cm.lessons.filter((x) => x.id !== a.id);
    return null;
  }),
  progress_lessons_reorder: undoable("调整顺序", (a) => (a.ids as number[]).forEach((id, i) => (cm.lessons.find((l) => l.id === id)!.sortOrder = i + 1))),
};

// ---- 全局搜索: mirrors search.rs loosely (all words in the text, ≤ 6 per kind, 芝麻开门 never) ----
type MHit = { module: string; kind: string; id: number; title: string; detail?: string | null; parent?: number | null; day?: string | null; amount?: number | null; currency?: string | null; flow?: string | null };
type MDoc = { module: string; kind: string; hay: string; hit: MHit };
/** Every searchable record (search/sources.rs, loosely), in ⌘K's group order. */
function mockDocs(): MDoc[] {
  const out: MDoc[] = [];
  const add = (module: string, kind: string, rows: { hay: string; hit: Omit<MHit, "module" | "kind"> }[]) =>
    out.push(...rows.map((r) => ({ module, kind, hay: r.hay, hit: { detail: null, parent: null, day: null, amount: null, currency: null, flow: null, ...r.hit, module, kind } })));
  const t = (...xs: unknown[]) => xs.filter(Boolean).join(" ");
  add("todo", "group", tGroups.map((g) => ({ hay: g.name, hit: { id: g.id, title: g.name } })));
  add("todo", "goal", tGoals.map((g) => ({ hay: t(g.name, g.note, g.review), hit: { id: g.id, title: g.name, detail: tGroups.find((x) => x.id === g.groupId)?.name, parent: g.groupId } })));
  add("todo", "task", tTasks.map((x) => ({ hay: t(x.title, x.note), hit: { id: x.id, title: x.title.replace(/\*\*/g, ""), detail: (tGoals.find((g) => g.id === x.goalId)?.name ?? tGroups.find((g) => g.id === x.groupId)?.name ?? "") + (x.done ? " · 已完成" : ""), parent: x.goalId ? -x.goalId : x.groupId, day: x.dueDate } })));
  for (const [m, k, c] of [["books", "book", "author"], ["films", "film", "director"]] as const)
    add(m, k, (itemsUsing[m]() as unknown as Row[]).map((r) => ({ hay: t(r.title, r[c], r.country, r.note), hit: { id: r.id, title: r.title, detail: r[c] as string | null } })));
  add("drawing", "course", courses.map((c) => ({ hay: t(c.name, c.note), hit: { id: c.id, title: c.name } })));
  add("drawing", "lesson", lessons.map((l) => ({ hay: t(l.code, l.title, l.note), hit: { id: l.id, title: t(l.code, l.title), detail: courses.find((c) => c.id === l.courseId)?.name, parent: l.courseId as number } })));
  add("packing", "trip", tripRows.map((r) => ({ hay: t(r.name, r.note), hit: { id: r.id, title: r.name, day: r.departOn } })));
  add("packing", "template", tpls.map((r) => ({ hay: t(r.name, r.note), hit: { id: r.id, title: r.name, detail: "模板" } })));
  add("packing", "trip_item", tripItems.map((i) => ({ hay: t(i.name, i.note), hit: { id: i.id, title: i.name, detail: tripRows.find((r) => r.id === i.parentId)?.name, parent: i.parentId } })));
  add("packing", "template_item", tplItems.map((i) => ({ hay: t(i.name, i.note), hit: { id: i.id, title: i.name, detail: `模板 · ${tpls.find((r) => r.id === i.parentId)?.name}`, parent: i.parentId } })));
  const kname = (id: number | null) => kinds.find((k) => k.id === id)?.name ?? null;
  add("finance", "entry", fin.entries.map((e) => ({ hay: t(e.note, kname(e.kindId)), hit: { id: e.id, title: e.note ?? kname(e.kindId) ?? "未分类", detail: kname(e.kindId), day: e.day, amount: e.amount, currency: e.currency, flow: e.flow } })));
  add("finance", "fixed", fin.fixed.map((f) => ({ hay: t(f.name, f.note), hit: { id: f.id, title: f.name, detail: "固定支出" } })));
  add("finance", "account", fin.accounts.map((a) => ({ hay: t(a.name, a.note), hit: { id: a.id, title: a.name, detail: "账户" } })));
  add("jobs", "job", jb.jobs.map((j) => ({ hay: t(j.company, j.position, j.location, j.note), hit: { id: j.id, title: j.position ? `${j.company} · ${j.position}` : j.company, detail: j.location } })));
  add("notes", "note", nt.notes.map((n) => ({ hay: n.content, hit: { id: n.id, title: excerpt(n.content), day: toYmd(new Date(n.createdAt)) } })));
  for (const m of cm.mods) {
    const key = cKey(m);
    if (m.template === "list") add(key, "list_item", cm.items.filter((i) => i.moduleId === m.id).map((i) => ({ hay: t(i.name, ...Object.values(i.values).flat().filter((v) => typeof v === "string")), hit: { id: i.id, title: i.name } })));
    else {
      const cs = cm.courses.filter((c) => c.moduleId === m.id);
      add(key, "progress_course", cs.map((c) => ({ hay: t(c.name, c.note), hit: { id: c.id, title: c.name } })));
      add(key, "progress_lesson", cm.lessons.filter((l) => cs.some((c) => c.id === l.courseId)).map((l) => ({ hay: t(l.code, l.title, l.note), hit: { id: l.id, title: t(l.code, l.title), detail: cs.find((c) => c.id === l.courseId)?.name, parent: l.courseId } })));
    }
  }
  add("days", "day", dy.map((r) => ({ hay: r.kind === "document" ? r.name : t(r.name, r.note, r.ideas), hit: { id: r.id, title: r.name, detail: { day: "纪念日", birthday: "生日", document: "证件" }[r.kind] } })));
  add("bookmarks", "bookmark", bm.rows.map((b) => ({ hay: t(b.title, b.url), hit: { id: b.id, title: b.title, detail: b.kind === "folder" ? "文件夹" : b.url, parent: b.parentId } })));
  return out;
}

function searchAllMock(q: string) {
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const docs = mockDocs();
  const out: MHit[] = [];
  for (const group of [...new Set(docs.map((d) => `${d.module}.${d.kind}`))])
    out.push(
      ...docs
        .filter((d) => `${d.module}.${d.kind}` === group && words.every((w) => d.hay.toLowerCase().includes(w)))
        .sort((a, b) => Number(b.hit.title.toLowerCase().startsWith(words[0])) - Number(a.hit.title.toLowerCase().startsWith(words[0])) || b.hit.id - a.hit.id)
        .slice(0, 6)
        .map((d) => d.hit),
    );
  return out;
}

/** Meaning search, mocked (search/query.rs, Way::Meaning): records sharing enough characters with the question. */
const mockChars = (t: string) => new Set([...t.toLowerCase()].filter((c) => /[\p{L}\p{N}]/u.test(c)));
function similarMock(q: string, modules: string[] = [], limit = 8) {
  const want = mockChars(q);
  if (!want.size) return [];
  const hidden = (settings.get("ui.module_hidden") as string[] | undefined) ?? [];
  return mockDocs()
    .filter((d) => !hidden.includes(d.module) && (!modules.length || modules.includes(d.module)))
    .map((d) => {
      const have = mockChars(d.hay);
      return { d, score: [...want].filter((c) => have.has(c)).length / want.size };
    })
    .filter((x) => x.score >= 0.3)
    .sort((a, b) => b.score - a.score || b.d.hit.id - a.d.hit.id)
    .slice(0, limit)
    .map((x) => ({ ...x.d.hit, snippet: x.d.hay.replace(/\s+/g, " ").slice(0, 60), score: x.score }));
}

// ---- 模块坞的实时小字: mirrors dock.rs loosely ----
function dockLiveMock() {
  const today = mockToday();
  const out: Record<string, string> = {};
  const due = tTasks.filter((t) => !t.done && t.dueDate !== null && t.dueDate <= today).length;
  if (due) out.todo = `今天 ${due} 件`;
  const shelf = (rows: Row[], doing: string, todo: string, unit: string) => {
    const a = rows.filter((r) => r.status === "doing").length, b = rows.filter((r) => r.status === "todo").length;
    return a ? `${doing} ${a} ${unit}` : b ? `${todo} ${b} ${unit}` : null;
  };
  const b = shelf(handlers.books_list({}) as Row[], "在读", "想读", "本");
  if (b) out.books = b;
  const f = shelf(handlers.films_list({}) as Row[], "在看", "想看", "部");
  if (f) out.films = f;
  if (lessons.length) out.drawing = `${lessons.filter((l) => l.status === "done").length} / ${lessons.length} 节`;
  const trip = tripRows.filter((t) => t.departOn && t.departOn >= today).sort((x, y) => x.departOn!.localeCompare(y.departOn!))[0];
  if (trip) out.packing = `${trip.name} ${trip.departOn!.slice(5, 7)} / ${trip.departOn!.slice(8)}`;
  const jobs = handlers.jobs_list({}) as ReturnType<typeof jobOut>[];
  const follow = jobs.filter((j) => j.followUp).length;
  if (follow) out.jobs = `该跟进 ${follow}`;
  else if (jobs.length) out.jobs = `共 ${jobs.length} 个`;
  out.vault = vStatus().state === "open" ? "已打开" : "已锁上";
  out.translate = "中英互译";
  if (seekerMock.workspace.draft || seekerMock.workspace.en?.draft) out.seeker = "有草稿";
  if (seekerMock.rater.questions.length) out.rater = `${seekerMock.rater.questions.length} 道题`;
  const janitor = janitorLive();
  if (janitor) out.janitor = janitor;
  const links = bm.rows.filter((b) => b.kind === "link").length;
  if (links) out.bookmarks = `${links} 个网址`;
  return out;
}

// ---- 首页: mirrors home.rs loosely ----
// 月历 (calendar.rs): the same rules on the mock's data — 待办 from todo_month (a range on its due date only,
// daily repeats and check-ins left out), 来日方长 every occurrence, 出行 on departure, 进行中 / 拿到 steps checked.
function calendarMock(from: string, to: string, hidden: string[]) {
  const shown = (m: string) => !hidden.includes(m);
  const inside = (d: string | null | undefined) => !!d && d >= from && d <= to;
  const hit = (module: string, kind: string, id: number, title: string, detail: string | null, parent: number | null, day: string) =>
    ({ module, kind, id, title, detail, parent, day, amount: null, currency: null, flow: null });
  const out: (ReturnType<typeof hit> & { source: string; state: string; note: string | null })[] = [];
  const md = (d: string) => `${d.slice(5, 7)}/${d.slice(8, 10)}`;
  if (shown("todo")) {
    type Item = { day: string; what: string; detail: string | null; id: number; title: string; groupId: number; goalId: number | null; groupName: string; goalName: string | null; taskType: string; repeatRule: string | null; startDate: string | null; dueDate: string | null };
    for (const x of handlers.todo_month({ from, to }) as Item[]) {
      if (x.taskType === "checkin") continue;
      let state = x.what, note = x.detail;
      if (x.what === "range") {
        if (x.dueDate !== x.day) continue;
        state = "due";
        note = x.taskType !== "repeat" && x.startDate ? `${md(x.startDate)} 起` : null;
      } else if (x.what === "next" && (x.repeatRule === "daily" || x.repeatRule === "every:1d")) continue;
      else if (x.what === "done" && note === "全部完成") note = null;
      out.push({ source: "todo", state, note, ...hit("todo", "task", x.id, x.title.replace(/\*\*/g, ""), x.goalName ?? x.groupName, x.goalId ? -x.goalId : x.groupId, x.day) });
    }
  }
  if (shown("days")) {
    const days: typeof out = [];
    for (const r of dy) {
      const known = !r.date.startsWith("--");
      const [m, d] = (known ? r.date.slice(5) : r.date.slice(2)).split("-").map(Number);
      const push = (on: string, state: string, note: string | null) => inside(on) && days.push({ source: "day", state, note, ...hit("days", "day", r.id, r.name, null, null, on) });
      if (r.kind === "birthday" || r.repeat === "year") {
        for (let y = Number(from.slice(0, 4)); y <= Number(to.slice(0, 4)); y++) {
          const nth = known ? y - Number(r.date.slice(0, 4)) : null;
          if (nth !== null && nth < 0) continue;
          push(dOn(y, m, d), r.kind === "birthday" ? "birthday" : "day", r.kind === "birthday" ? (nth === null ? null : `${nth} 岁`) : nth ? `第 ${nth} 周年` : null);
        }
      } else if (r.repeat === "month") {
        for (let f = `${from.slice(0, 7)}-01`; f <= to; f = toYmd(new Date(Number(f.slice(0, 4)), Number(f.slice(5, 7)), 1))) {
          const on = dOn(Number(f.slice(0, 4)), Number(f.slice(5, 7)), d);
          if (on >= r.date) push(on, "day", null);
        }
      } else if (r.repeat === "week") {
        for (let on = addDays(from, (isoWeekday(r.date) - isoWeekday(from) + 7) % 7); on <= to; on = addDays(on, 7)) if (on >= r.date) push(on, "day", null);
      } else push(r.date, r.kind === "document" ? "document" : "day", r.kind === "document" ? "证件到期" : null);
    }
    out.push(...days.sort((a, b) => a.day.localeCompare(b.day)));
  }
  if (shown("packing")) for (const t of tripRows.filter((t) => inside(t.departOn)).sort((a, b) => a.departOn!.localeCompare(b.departOn!) || a.id - b.id)) out.push({ source: "trip", state: "depart", note: null, ...hit("packing", "trip", t.id, t.name, null, null, t.departOn!) });
  if (shown("jobs"))
    for (const j of jb.jobs)
      for (const st of j.steps.filter((s) => s.done && inside(s.doneOn))) {
        const status = jStatus(st.statusId);
        if (status.stage !== "active" && status.stage !== "got") continue;
        out.push({ source: "job", state: status.stage, note: status.name, ...hit("jobs", "job", j.id, j.position ? `${j.company} · ${j.position}` : j.company, j.location, null, st.doneOn!) });
      }
  return out.sort((a, b) => a.day.localeCompare(b.day));
}

function homeMock(hidden: string[]) {
  const shown = (m: string) => !hidden.includes(m);
  const today = mockToday();
  const year = today.slice(0, 4);
  const hit = (module: string, kind: string, id: number, title: string, detail: string | null = null, parent: number | null = null) =>
    ({ module, kind, id, title, detail, parent, day: null as string | null, amount: null as number | null, currency: null as string | null, flow: null as string | null });
  const books = handlers.books_list({}) as Row[];
  const films = handlers.films_list({}) as Row[];
  const read = (rows: Row[]) => rows.filter((r) => (r.status === "done" && r.finishedYear === year) || (r.rereads as { year: string | null }[]).some((x) => x.year === year)).length;
  const jobs = handlers.jobs_list({}) as ReturnType<typeof jobOut>[];
  const week0 = addDays(today, 1 - isoWeekday(today));
  const jobLine = (j: ReturnType<typeof jobOut>) => ({
    ...hit("jobs", "job", j.id, j.position ? `${j.company} · ${j.position}` : j.company, j.location),
    status: j.statusId !== null ? jStatus(j.statusId).name : "",
    stage: j.stage,
    waitingDays: j.waitingDays,
  });
  const recent = [
    ...nt.notes.map((n) => ({ ...hit("notes", "note", n.id, excerpt(n.content)), at: n.createdAt, done: false })),
    ...tTasks.filter((t) => t.done && t.doneAt).map((t) => ({ ...hit("todo", "task", t.id, t.title.replace(/\*\*/g, ""), (t.goalId ? tGoals.find((g) => g.id === t.goalId)?.name : tGroups.find((g) => g.id === t.groupId)?.name) ?? null, t.goalId ? -t.goalId : t.groupId), at: t.doneAt!, done: true })),
    ...books.map((b) => ({ ...hit("books", "book", b.id, b.title, (b.author as string) ?? null), at: b.createdAt as string, done: false })),
    ...films.map((f) => ({ ...hit("films", "film", f.id, f.title, (f.director as string) ?? null), at: f.createdAt as string, done: false })),
    ...courses.map((c) => ({ ...hit("drawing", "course", c.id, c.name), at: c.createdAt, done: false })),
    ...tripRows.map((t) => ({ ...hit("packing", "trip", t.id, t.name), at: t.createdAt, done: false })),
    ...jb.jobs.map((j) => ({ ...hit("jobs", "job", j.id, j.position ? `${j.company} · ${j.position}` : j.company, j.location), at: j.createdAt, done: false })),
    ...fin.entries.map((e) => ({
      ...hit("finance", "entry", e.id, e.note ?? kinds.find((k) => k.id === e.kindId)?.name ?? "未分类", kinds.find((k) => k.id === e.kindId)?.name ?? null),
      day: e.day, amount: e.amount, currency: e.currency, flow: e.flow, at: e.createdAt, done: false,
    })),
  ]
    .filter((r) => shown(r.module))
    .sort((a, b) => b.at.localeCompare(a.at))
    .slice(0, 8);
  return {
    today,
    year: {
      year,
      books: shown("books") ? read(books) : null,
      films: shown("films") ? read(films) : null,
      lessons: shown("drawing") ? lessons.filter((l) => l.status === "done" && String(l.finishedMonth ?? "").startsWith(year)).length : null,
      todos: shown("todo") ? tTasks.filter((t) => t.done && t.doneAt?.startsWith(year)).length + tLogs.filter((l) => l.day.startsWith(year)).length : null,
      notes: shown("notes") ? nt.notes.filter((n) => n.createdAt.startsWith(year)).length : null,
      jobs: shown("jobs") ? jobs.filter((j) => j.appliedOn?.startsWith(year)).length : null,
    },
    assets: shown("finance")
      ? (handlers.fin_assets({}) as { totals: { day: string; totalCny: number | null }[] }).totals.filter((t) => t.totalCny !== null).map((t) => ({ day: t.day, total: t.totalCny }))
      : null,
    jobs: shown("jobs")
      ? {
          total: jobs.length,
          thisWeek: jobs.filter((j) => j.appliedOn && j.appliedOn >= week0).length,
          ongoing: jobs.filter((j) => j.stage === "applied" || j.stage === "active").length,
          got: jobs.filter((j) => j.stage === "got").length,
          follow: jobs.filter((j) => j.followUp).sort((a, b) => (b.waitingDays ?? 0) - (a.waitingDays ?? 0)).map(jobLine),
          active: jobs.filter((j) => j.stage === "active").map(jobLine),
        }
      : null,
    reading:
      shown("books") || shown("films")
        ? [
            ...(shown("books") ? books.filter((b) => b.status === "doing").map((b) => hit("books", "book", b.id, b.title, (b.author as string) ?? null)) : []),
            ...(shown("films") ? films.filter((f) => f.status === "doing").map((f) => hit("films", "film", f.id, f.title, (f.director as string) ?? null)) : []),
          ]
        : null,
    drawing: shown("drawing")
      ? (handlers.drawing_courses({}) as ReturnType<typeof withCounts>[])
          .filter((c) => c.total > 0 && c.done < c.total)
          .map((c) => {
            const ls = lessons.filter((l) => l.courseId === c.id && l.status !== "done").sort((a, b) => Number(b.status === "doing") - Number(a.status === "doing") || (a.sortOrder as number) - (b.sortOrder as number));
            const n = ls[0];
            return { id: c.id, name: c.name, total: c.total, done: c.done, doing: c.doing, next: n ? hit("drawing", "lesson", n.id, `${n.code ? `${n.code} ` : ""}${n.title}`, c.name, c.id) : null };
          })
      : null,
    days: shown("days") ? daysList().filter((d) => d.soon) : null,
    bookmarks: shown("bookmarks") ? bookmarksHome() : null,
    then: (() => {
      const md = today.slice(5);
      const local = (iso: string) => toYmd(new Date(iso));
      const on = (d: string | null | undefined) => !!d && d.slice(5) === md && d.slice(0, 4) < year;
      const items = [
        ...(shown("notes") ? nt.notes.filter((n) => on(local(n.createdAt))).sort((a, b) => a.createdAt.localeCompare(b.createdAt)).map((n) => ({ ...hit("notes", "note", n.id, excerpt(n.content)), day: local(n.createdAt) })) : []),
        ...(shown("todo") ? tGoals.filter((g) => g.status === "done" && on(g.endDate)).map((g) => ({ ...hit("todo", "goal", g.id, g.name, tGroups.find((x) => x.id === g.groupId)?.name ?? null, g.groupId), day: g.endDate })) : []),
        ...(shown("todo") ? tTasks.filter((t) => t.done && t.doneAt && on(local(t.doneAt))).map((t) => ({ ...hit("todo", "task", t.id, t.title.replace(/\*\*/g, ""), null, t.goalId ? -t.goalId : t.groupId), day: local(t.doneAt!) })) : []),
        ...(shown("packing") ? tripRows.filter((t) => on(t.departOn)).map((t) => ({ ...hit("packing", "trip", t.id, t.name), day: t.departOn })) : []),
      ];
      const years = [...new Set(items.map((i) => i.day!.slice(0, 4)))].sort().reverse();
      return years.map((y) => ({ year: y, items: items.filter((i) => i.day!.startsWith(y)) }));
    })(),
    recent,
    month: calendarMock(`${today.slice(0, 7)}-01`, toYmd(new Date(Number(year), Number(today.slice(5, 7)), 0)), hidden),
    months: (() => {
      const per = (days: (string | null | undefined)[]) => Array.from({ length: 12 }, (_, i) => days.filter((d) => d?.startsWith(`${year}-${String(i + 1).padStart(2, "0")}`)).length);
      const local = (iso: string) => toYmd(new Date(iso));
      return {
        lessons: shown("drawing") ? per(lessons.filter((l) => l.status === "done").map((l) => l.finishedMonth as string | null)) : null,
        todos: shown("todo") ? per([...tTasks.filter((t) => t.done && t.doneAt).map((t) => local(t.doneAt!)), ...tLogs.map((l) => l.day)]) : null,
        notes: shown("notes") ? per(nt.notes.map((n) => local(n.createdAt))) : null,
        jobs: shown("jobs") ? per(jobs.map((j) => j.appliedOn)) : null,
      };
    })(),
    note: (() => {
      if (!shown("notes")) return null;
      const out = (n: NRow) => ({ id: n.id, content: n.content, day: toYmd(new Date(n.createdAt)), pinned: n.pinned });
      const pinned = nt.notes.filter((n) => n.pinned).sort((a, b) => b.createdAt.localeCompare(a.createdAt))[0];
      if (pinned) return out(pinned);
      const older = nt.notes.filter((n) => toYmd(new Date(n.createdAt)) < today).sort((a, b) => a.createdAt.localeCompare(b.createdAt));
      if (!older.length) return null;
      const k = Math.floor(parseYmd(today).getTime() / 86400000);
      return out(older[(k * 2654435761) % older.length]);
    })(),
  };
}

// ---- 柚子 (youziMock.ts): what it reads and writes of the data above ----
const youziDeps = {
  id: () => nextId++,
  now, mockToday, isoWeekday, settings, colls, undoable, pTrial, searchAllMock, similarMock,
  assetsOut, cCourseOut, cKey, dayOut, daysList, jobHandlers, jobOut, jStatus, jStatusNamed, jSorted, jDefaultSteps, tTaskOut, tripOut,
  get handlers() { return handlers; },
  get fin() { return fin; },
  get cm() { return cm; },
  get kinds() { return kinds; },
  get tGroups() { return tGroups; },
  get tGoals() { return tGoals; },
  get tTasks() { return tTasks; },
  get tLogs() { return tLogs; },
  get courses() { return courses; },
  get lessons() { return lessons; },
  get jb() { return jb; },
  get nt() { return nt; },
  get tpls() { return tpls; },
  get tripRows() { return tripRows; },
  get tripItems() { return tripItems; },
};
export type YouziDeps = typeof youziDeps;
initYouzi(youziDeps);

// ---- 呦呦漫游 (site/): a pretend website. ?mock&site=sandbox (开发版，还没副本) | missing | clean | big (a file too big) | ahead (an unpushed commit)
const siteParam = new URLSearchParams(location.search).get("site") ?? "";
const svgUrl = (fill: string, text: string) =>
  "data:image/svg+xml;base64," + btoa(unescape(encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="320" height="200"><rect width="320" height="200" fill="${fill}"/><text x="160" y="108" font-size="22" text-anchor="middle" fill="#fff">${text}</text></svg>`)));
type SiteJob = { id: number; step: "check" | "push" | "deploy"; state: "running" | "done" | "failed"; since: number; subject: string; sha: string | null; error: string | null; log: string[]; deployUrl: string | null; unknown: boolean };
const site = {
  sandbox: siteParam === "sandbox",
  hasCopy: siteParam !== "sandbox",
  missing: siteParam === "missing",
  server: { state: "stopped" as "stopped" | "starting" | "running", ours: false },
  job: null as SiteJob | null,
  jobs: 0,
  files: (siteParam === "clean"
    ? []
    : [
        { path: "public/assets/images/spring-walk-2.jpg", action: "add", kind: "content", label: "图片 spring-walk-2.jpg", size: 820_000 },
        ...(siteParam === "big" ? [{ path: "public/assets/images/spring-walk-raw.png", action: "add", kind: "content", label: "图片 spring-walk-raw.png", size: 2_516_582, blocked: "图片有 2.4 MB，网站规定不超过 1.5 MB" }] : []),
        { path: "public/assets/images/spring-walk-cover.webp", action: "modify", kind: "content", label: "图片 spring-walk-cover.webp", size: 96_000 },
        { path: "src/content/now/2026-10.en.md", action: "add", kind: "content", label: "Now 2026-10 English", size: 2_100 },
        { path: "src/content/wander/spring-walk.zh.md", action: "modify", kind: "content", label: "作品《春天的散步》中文", size: 3_180 },
        { path: "src/data/now-status.json", action: "modify", kind: "content", label: "当下状态", size: 48 },
        { path: "src/components/WanderWall.astro", action: "modify", kind: "code", label: "src/components/WanderWall.astro", size: 6_400 },
      ]
  ).map((f) => ({ from: null, blocked: null, ...f })) as Record<string, unknown>[],
  ahead: siteParam === "ahead" ? [{ sha: "a1b2c3d", subject: "fix: 页脚链接", time: Math.floor(Date.now() / 1000) - 3600 }] : [],
  history: Array.from({ length: 6 }, (_, i) => ({
    sha: `${(9 - i).toString(16)}e5f${i}`,
    subject: ["content: 春天的散步", "content: Now 2026-09", "fix: 卡片间距", "content: 外部链接", "content: 关于我", "initial commit"][i],
    time: Math.floor(Date.now() / 1000) - (i + 1) * 86400 * 2,
    state: i === 0 ? "pending" : "success",
    url: `https://vercel.com/team/site/dep${i}`,
  })),
};
const siteToken = () => `t${site.files.length}-${site.ahead.length}-${site.jobs}`;
const siteProblem = () =>
  site.missing ? { kind: "missing", text: "找不到网站文件夹：/Users/me/Documents/Forge/personal-website" } : site.sandbox && !site.hasCopy ? { kind: "no-sandbox", text: "开发版用网站的副本，还没有建" } : null;
const siteOverview = () => ({
  mode: site.sandbox ? "sandbox" : "real",
  folder: site.sandbox ? "/Users/me/Library/Application Support/Pomelo OS Dev/site-sandbox/website" : "/Users/me/Documents/Forge/personal-website",
  isDefault: true,
  problem: siteProblem(),
  siteUrl: "https://elenskye.com",
  githubUrl: site.sandbox || siteProblem() ? null : "https://github.com/elenskye/elenskye-website",
  server: { ...site.server, url: `http://127.0.0.1:${site.sandbox ? 4338 : 4328}/`, error: null },
  job: site.job ? { ...site.job, log: site.job.state === "running" && site.job.step === "check" ? ["> astro build"] : site.job.log } : null,
});
const siteChanges = () => ({ files: site.files, ahead: site.ahead, token: siteToken() });
const siteRun = (message: string) => {
  const id = ++site.jobs;
  const subject = message.trim().split("\n")[0] ?? "";
  site.job = { id, step: "check", state: "running", since: Date.now(), subject, sha: null, error: null, log: [], deployUrl: null, unknown: false };
  const at = (ms: number, f: (j: SiteJob) => void) => setTimeout(() => site.job?.id === id && f(site.job), ms);
  if (message.includes("失败测试"))
    return at(2500, (j) => Object.assign(j, { state: "failed", error: "网站的检查没有通过，什么都没提交。", log: ["> astro build", "[InvalidContentEntryDataError] wander → spring-walk.zh data does not match collection schema.", "  month: Invalid input", "npm error Lifecycle script `build:site` failed with error:", "npm error code 1"] }));
  at(2500, (j) => Object.assign(j, { step: "push", since: Date.now() }));
  at(3500, (j) => {
    Object.assign(j, { step: "deploy", since: Date.now(), sha: "f00d123", deployUrl: "https://vercel.com/team/site/depnew" });
    site.history.unshift({ sha: "f00d123", subject: subject || site.ahead[0]?.subject || "", time: Math.floor(Date.now() / 1000), state: "pending", url: "https://vercel.com/team/site/depnew" });
    site.files = [];
    site.ahead = [];
  });
  at(6500, (j) => {
    const failed = message.includes("上线失败");
    Object.assign(j, failed ? { state: "failed", error: "Vercel 没有上线这次的改动，线上还是原来的样子。" } : { state: "done" });
    site.history[0].state = failed ? "failure" : "success";
  });
};
// ---------- 有板有眼 (canvas.rs): a pretend bench; the frame points at 127.0.0.1:4321, where a real `dw serve` shows if one runs ----------
let cvRunning = false;
let cvFolder = "/Users/me/Documents/Forge/visual-atelier";
const CV_DEFAULT = cvFolder;
const cvOverview = () => ({ folder: cvFolder, isDefault: cvFolder === CV_DEFAULT, problem: new URLSearchParams(location.search).get("canvas") === "missing" ? `找不到 visual-atelier 文件夹：${cvFolder}` : null, state: cvRunning ? "running" : "stopped", ours: cvRunning, url: "http://127.0.0.1:4321", error: null });
// the bench's four lists (GET /api/index)
type CvItem = { name: string; title: string; kind: string; sub: string; boards: number; pages: { id: string; name: string }[]; route?: string };
const CV_SECTIONS: { id: string; title: string; items: CvItem[] }[] = [
  {
    id: "ds",
    title: "Design System",
    items: [
      { name: "pomelo", title: "Pomelo 柚儿园", kind: "ds", sub: "schemes · pomelo", boards: 0, pages: [] },
      { name: "vermilion", title: "Vermilion 朱红", kind: "ds", sub: "schemes · vermilion", boards: 0, pages: [] },
    ],
  },
  { id: "motion", title: "Motion Deck", items: [{ name: "pomelo", title: "Pomelo 柚儿园", kind: "motion", sub: "39 个零件", boards: 0, pages: [] }] },
  {
    id: "explore",
    title: "Explore Deck",
    items: [
      { name: "pomelo-explore", title: "Pomelo Explore", kind: "canvas", sub: "7 张板 · 3 页", boards: 7, pages: [{ id: "x1", name: "探索 1 · 三种画法" }, { id: "frame", name: "优化 · 外框" }, { id: "marks", name: "优化 · 柚子和贴纸" }] },
      { name: "vermilion-explore", title: "Vermilion Explore", kind: "canvas", sub: "3 张板", boards: 3, pages: [] },
    ],
  },
  { id: "questionnaire", title: "Questionnaire", items: [{ name: "v1-phase1-questionnaire", title: "Phase 1 验收", kind: "page", sub: "问卷页", boards: 0, pages: [] }] },
  { id: "checks", title: "Checks", items: [{ name: "all", title: "npm run all", kind: "checks", sub: "全过 · 11-15 10:20", boards: 0, pages: [], route: "/qa/all" }] },
];
type CvReview = { status: "proposed" | "approved" | "rejected"; note: string | null; changed: boolean };
const CV_BOARDS: Record<string, { file: string; title: string; page: string | null; review?: CvReview | null }[]> = {
  "pomelo-explore": [
    { file: "X1-Sticker.dc.html", title: "贴纸", page: "x1", review: { status: "approved", note: null, changed: false } },
    { file: "X1-Offprint.dc.html", title: "错版线描", page: "x1", review: { status: "rejected", note: "线太乱，换一种", changed: true } },
    { file: "Frame-Main.dc.html", title: "桌面", page: "frame", review: { status: "proposed", note: null, changed: false } },
    { file: "Frame-Page.dc.html", title: "模块页", page: "frame" },
    { file: "Frame-Bloom.dc.html", title: "柚子瓣", page: "frame" },
    { file: "Marks-Main.dc.html", title: "柚子 · 8 个表情", page: "marks" },
    { file: "Marks-Library.dc.html", title: "通用贴纸", page: "marks" },
  ],
  "vermilion-explore": [
    { file: "X1-Overview.dc.html", title: "五个方向 · 浅色", page: null },
    { file: "X2-Fusion.dc.html", title: "笔势 × 剪纸", page: null },
    { file: "X3-Rules.dc.html", title: "规则", page: null },
  ],
};
const CV_ROWS = CV_SECTIONS.flatMap((s) => s.items);
// 改名、删除、撤销（bench 的 /api/canvases/<名字>/rename … 和回收处）：在上面这几份数据上照着做
type CvRow = (typeof CV_SECTIONS)[number]["items"][number];
const cvTrash = new Map<string, { put: () => void; canvas: string; page: string | null; file: string | null; title: string }>();
const cvRow = (name: unknown) => {
  const r = CV_SECTIONS.flatMap((s) => s.items).find((x) => x.name === name && (x.kind === "canvas" || x.kind === "page"));
  if (!r) throw `没有画布 ${String(name)}`;
  return r as CvRow;
};
const canvasHandlers: Record<string, (a: Args) => unknown> = {
  canvas_overview: cvOverview,
  canvas_start: async () => {
    await new Promise((r) => setTimeout(r, 500));
    if (cvOverview().problem) throw cvOverview().problem;
    cvRunning = true;
    return cvOverview();
  },
  canvas_stop: () => {
    cvRunning = false;
    return cvOverview();
  },
  canvas_list: () => {
    if (!cvRunning) throw "连不上画布服务";
    return CV_SECTIONS;
  },
  canvas_boards: (a) => ({ name: a.name, pages: CV_ROWS.find((r) => r.name === a.name)?.pages ?? [], boards: CV_BOARDS[a.name as string] ?? [] }),
  canvas_rename: (a) => {
    const r = cvRow(a.name);
    const title = String(a.title ?? "").trim();
    if (!title) throw "名字不能是空的";
    if (a.board) {
      const b = (CV_BOARDS[r.name] ?? []).find((x) => x.file === a.board);
      if (!b) throw `没有这张画板：${String(a.board)}`;
      b.title = title;
      return { id: null, canvas: r.name, page: b.page, file: b.file, title };
    }
    if (a.page) {
      const p = r.pages.find((x) => x.id === a.page);
      if (!p) throw `没有这一页：${String(a.page)}`;
      p.name = title;
    } else r.title = title;
    return { id: null, canvas: r.name, page: (a.page as string) ?? null, file: null, title };
  },
  canvas_delete: (a) => {
    const r = cvRow(a.name);
    const id = `mock-${Date.now()}`;
    if (a.board) {
      const all = CV_BOARDS[r.name] ?? [];
      const i = all.findIndex((x) => x.file === a.board);
      if (i < 0) throw `没有这张画板：${String(a.board)}`;
      const [b] = all.splice(i, 1);
      r.boards -= 1;
      const put = () => {
        (CV_BOARDS[r.name] ??= []).splice(i, 0, b);
        r.boards += 1;
      };
      cvTrash.set(id, { put, canvas: r.name, page: b.page, file: b.file, title: b.title });
      return { id, canvas: r.name, page: b.page, file: b.file, title: b.title };
    }
    if (a.page) {
      if (r.pages.length < 2) throw "只剩这一页了";
      const i = r.pages.findIndex((x) => x.id === a.page);
      if (i < 0) throw `没有这一页：${String(a.page)}`;
      const [p] = r.pages.splice(i, 1);
      const all = CV_BOARDS[r.name] ?? [];
      const gone = all.filter((b) => b.page === p.id);
      CV_BOARDS[r.name] = all.filter((b) => b.page !== p.id);
      r.boards -= gone.length;
      const put = () => {
        r.pages.splice(i, 0, p);
        CV_BOARDS[r.name] = [...(CV_BOARDS[r.name] ?? []), ...gone];
        r.boards += gone.length;
      };
      cvTrash.set(id, { put, canvas: r.name, page: p.id, file: null, title: p.name });
      return { id, canvas: r.name, page: p.id, file: null, title: p.name };
    }
    const sec = CV_SECTIONS.find((s) => s.items.includes(r))!;
    const i = sec.items.indexOf(r);
    sec.items.splice(i, 1);
    cvTrash.set(id, { put: () => sec.items.splice(i, 0, r), canvas: r.name, page: null, file: null, title: r.title });
    return { id, canvas: r.name, page: null, file: null, title: r.title };
  },
  // a Design System's or Motion Deck's name in the bench (bench/names.json): schemeTitle keeps the scheme's own
  canvas_name: (a) => {
    const r = CV_SECTIONS.flatMap((x) => x.items).find((x) => x.kind === a.kind && x.name === a.name) as (CvRow & { schemeTitle?: string | null }) | undefined;
    if (!r) throw `没有 ${a.kind === "ds" ? "Design System" : "Motion Deck"}「${String(a.name)}」`;
    const own = r.schemeTitle ?? r.title;
    const title = String(a.title ?? "").trim();
    r.title = title || own;
    r.schemeTitle = title && title !== own ? own : null;
    return { id: null, canvas: r.name, page: null, file: null, title: title || "" };
  },
  canvas_restore: (a) => {
    const t = cvTrash.get(String(a.id));
    if (!t) throw `回收处没有 ${String(a.id)}`;
    t.put();
    cvTrash.delete(String(a.id));
    return { id: null, canvas: t.canvas, page: t.page, file: t.file, title: t.title };
  },
  canvas_set_folder: (a) => {
    cvRunning = false;
    cvFolder = (a.folder as string) || CV_DEFAULT;
    return cvOverview();
  },
};

const siteHandlers: Record<string, (a: Args) => unknown> = {
  site_overview: () => siteOverview(),
  site_changes: () => {
    if (siteProblem()) throw siteProblem()!.text;
    return siteChanges();
  },
  site_diff: (a) => {
    const f = site.files.find((x) => x.path === a.path);
    if (!f) throw "这个文件已经没有改动了";
    if (String(f.path).match(/\.(jpe?g|png|webp)$/)) return { type: "image", before: f.action === "add" ? null : svgUrl("#9a6b4a", "以前"), after: svgUrl("#3a8a5c", "现在") };
    if (f.kind === "code") return { type: "text", truncated: false, lines: [{ t: "hunk", s: "<section class=\"wall\">" }, { t: "ctx", s: "  <ul class=\"cards\">" }, { t: "del", s: "    {works.slice(0, 50).map((w) => (" }, { t: "add", s: "    {works.slice(0, LIMIT).map((w) => (" }, { t: "ctx", s: "      <Card work={w} />" }] };
    return {
      type: "text",
      truncated: false,
      lines: [
        { t: "hunk", s: "" },
        { t: "ctx", s: "---" },
        { t: "ctx", s: "title: 春天的散步" },
        { t: "del", s: "month: '2026-03'" },
        { t: "add", s: "month: '2026-04'" },
        { t: "ctx", s: "---" },
        { t: "del", s: "沿着河边走了一圈。" },
        { t: "add", s: "沿着河边走了一圈，樱花开了一半，风里还有一点凉。" },
        { t: "add", s: "" },
        { t: "add", s: "![](/assets/images/spring-walk-2.jpg)" },
      ],
    };
  },
  site_prepare: async () => {
    await new Promise((r) => setTimeout(r, 700));
    if (site.job?.state === "running") throw "正在发布，等这次发完";
    return siteChanges();
  },
  site_publish: (a) => {
    if (a.token !== siteToken()) throw "改动和确认框里的不一样了，再点一次「发布…」";
    if (site.files.some((f) => f.blocked)) throw "有文件超过了网站规定的大小，不能发布";
    if (site.files.length && !String(a.message).trim()) throw "写好 commit 文本再发布";
    siteRun(String(a.message));
    return siteOverview();
  },
  site_dismiss: () => {
    if (site.job?.state !== "running") site.job = null;
    return siteOverview();
  },
  site_history: () => ({ items: site.history.slice(0, 10), vercelUrl: site.sandbox ? null : "https://vercel.com/team/site" }),
  site_server_start: async () => {
    site.server = { state: "starting", ours: true };
    await new Promise((r) => setTimeout(r, 1200));
    site.server = { state: "running", ours: true };
    return siteOverview().server;
  },
  site_server_stop: () => {
    site.server = { state: "stopped", ours: false };
    return siteOverview().server;
  },
  site_sandbox: async () => {
    await new Promise((r) => setTimeout(r, 900));
    site.hasCopy = true;
    return siteOverview();
  },
  site_set_folder: (a) => {
    if (a.folder && !String(a.folder).startsWith("/")) throw `找不到这个文件夹：${a.folder}`;
    return siteOverview();
  },
};

// ---- 呦呦漫游 · 作品 (site/wander.rs): pretend works in the pretend site
type MVersion = { title: string; summary: string; body: string; englishTitle: string; englishSummary: string };
type MGallery = { image: string; altZh: string; captionZh: string; altEn: string; captionEn: string };
type MWork = { slug: string; category: string; topics: string[]; month: string; cover: string | null; gallery: MGallery[]; zh: MVersion | null; en: MVersion | null; prints: { zh: string | null; en: string | null } };
const mV = (title: string, body = "", extra: Partial<MVersion> = {}): MVersion => ({ title, summary: "", body, englishTitle: "", englishSummary: "", ...extra });
const siteBlobs = new Map<string, string>();
const siteColors = ["#3a8a5c", "#c4503b", "#3a7fba", "#b07a10", "#8466c4", "#9a6b4a"];
(window as unknown as { __pomeloSiteSrc: (url: string) => string }).__pomeloSiteSrc = (url) =>
  siteBlobs.get(url) ?? svgUrl(siteColors[[...url].reduce((n, c) => n + c.charCodeAt(0), 0) % siteColors.length], url.split("/").pop() ?? "");
const siteTax = {
  categories: [
    { slug: "notes", zh: "写作", en: "Notes" },
    { slug: "project", zh: "项目", en: "Projects" },
    { slug: "gallery", zh: "画廊", en: "Gallery" },
    { slug: "literature", zh: "创作", en: "Literature" },
  ],
  topics: [
    { slug: "travelogue", zh: "游记", en: "Travelogue" },
    { slug: "essays", zh: "随笔", en: "Essays" },
    { slug: "learning-methods", zh: "学习方法", en: "Learning Methods" },
  ],
};
let sitePrint = 1;
const mPrints = (w: MWork) => ({ zh: w.zh ? `p${sitePrint++}` : null, en: w.en ? `p${sitePrint++}` : null });
const siteWorks: MWork[] = [
  {
    slug: "spring-walk",
    category: "notes",
    topics: ["travelogue"],
    month: "2026-04",
    cover: "public/assets/images/spring-walk-cover.webp",
    gallery: [],
    zh: mV(
      "春天的散步",
      "## 河边\n\n沿着河边走了一圈，樱花开了一半，风里还有一点凉。**最好看**的是桥下那一段，*水很清*。\n\n![](/assets/images/spring-walk-river.jpg)\n\n- 早上七点出门\n- 带了 `相机` 和一本书\n  - 书没看几页\n\n> 春天是走出来的。\n\n更多照片见[相册](https://example.com/album)。\n",
      { englishTitle: "A Spring Walk", englishSummary: "A walk along the river." },
    ),
    en: mV("A Spring Walk", "## By the river\n\nA loop along the river; the cherry blossoms were half out.\n\n![](/assets/images/spring-walk-river.jpg)\n"),
    prints: { zh: null, en: null },
  },
  {
    slug: "photo-set-1",
    category: "gallery",
    topics: [],
    month: "2025-09",
    cover: null,
    gallery: [
      { image: "public/assets/images/photo-set-1-1.jpg", altZh: "黑白照片中，窗外的楼群", captionZh: "", altEn: "", captionEn: "" },
      { image: "public/assets/images/photo-set-1-2.jpg", altZh: "雨里的两把伞", captionZh: "第二张", altEn: "", captionEn: "" },
      { image: "public/assets/images/photo-set-1-3.jpg", altZh: "", captionZh: "", altEn: "", captionEn: "" },
    ],
    zh: mV("摄影集：其一", "这一组共三张。\n", { englishTitle: "Photo Set I" }),
    en: null,
    prints: { zh: null, en: null },
  },
  { slug: "notes-on-tools", category: "project", topics: ["learning-methods"], month: "2025-05", cover: null, gallery: [], zh: null, en: mV("Notes on Tools", "Short notes.\n"), prints: { zh: null, en: null } },
];
siteWorks.forEach((w) => (w.prints = mPrints(w)));
const mWork = (slug: unknown) => {
  const w = siteWorks.find((x) => x.slug === slug);
  if (!w) throw "找不到这个作品，可能已经删掉或改名了";
  return w;
};
const mCheck = (w: MWork, prints: { zh: string | null; en: string | null }) => {
  if (w.prints.zh !== prints.zh || w.prints.en !== prints.en) throw "中文版在别处被改过了（编辑器或 git），先重新读取再改";
};
const mTouched = (w: MWork, action = "modify") => {
  for (const l of ["zh", "en"] as const) {
    if (!w[l] && action !== "delete") continue;
    const path = `src/content/wander/${w.slug}.${l}.md`;
    if (!site.files.some((f) => f.path === path))
      site.files.push({ path, from: null, action, kind: "content", label: `作品《${w[l]?.title ?? w.slug}》${l === "zh" ? "中文" : "English"}`, size: 2048, blocked: null });
  }
};
const mValidSlug = (s: string) => /^[a-z0-9]+(-[a-z0-9]+)*$/.test(s);
const workHandlers: Record<string, (a: Args) => unknown> = {
  site_works: () => ({
    works: [...siteWorks]
      .sort((a, b) => b.month.localeCompare(a.month) || a.slug.localeCompare(b.slug))
      .map((w) => ({ slug: w.slug, title: (w.zh ?? w.en)!.title, month: w.month, category: w.category, topics: w.topics, langs: (["zh", "en"] as const).filter((l) => w[l]) })),
    taxonomy: siteTax,
    broken: [],
  }),
  site_work: (a) => structuredClone(mWork(a.slug)),
  site_work_save: (a) => {
    const n = a.work as MWork;
    const w = mWork(n.slug);
    mCheck(w, n.prints);
    if (n.month && !/^\d{4}-(0[1-9]|1[0-2])$/.test(n.month)) throw "年月要写成 2025-05 这样";
    if (n.zh && !n.zh.title.trim()) throw "中文标题不能空着";
    if (n.en && !n.en.title.trim()) throw "英文标题不能空着";
    const norm = (v: MVersion | null) => v && { ...v, title: v.title.trim(), summary: v.summary.trimEnd(), body: v.body.trim() ? (v.body.endsWith("\n") ? v.body : v.body + "\n") : "" };
    Object.assign(w, structuredClone({ ...n, zh: norm(n.zh), en: norm(n.en) }));
    w.prints = mPrints(w);
    mTouched(w);
    return structuredClone(w);
  },
  site_work_create: (a) => {
    const slug = String(a.slug);
    if (!mValidSlug(slug)) throw "slug 只能用小写英文字母、数字和短横线，比如 big-fish";
    if (siteWorks.some((w) => w.slug === slug)) throw `已经有叫 ${slug} 的作品了`;
    const v = mV(String(a.title).trim());
    const w: MWork = { slug, category: "", topics: [], month: month(), cover: null, gallery: [], zh: a.lang === "zh" ? v : null, en: a.lang === "en" ? v : null, prints: { zh: null, en: null } };
    w.prints = mPrints(w);
    siteWorks.push(w);
    mTouched(w, "add");
    return structuredClone(w);
  },
  site_work_add_version: (a) => {
    const w = mWork(a.slug);
    mCheck(w, a.prints as MWork["prints"]);
    if (a.lang === "en") w.en = mV(w.zh!.englishTitle || w.zh!.title, "", { summary: w.zh!.englishSummary });
    else w.zh = mV(w.en!.title);
    w.prints = mPrints(w);
    mTouched(w, "add");
    return structuredClone(w);
  },
  site_work_rename: (a) => {
    const w = mWork(a.slug);
    mCheck(w, a.prints as MWork["prints"]);
    const to = String(a.to);
    if (!mValidSlug(to)) throw "slug 只能用小写英文字母、数字和短横线，比如 big-fish";
    if (siteWorks.some((x) => x.slug === to)) throw `已经有叫 ${to} 的作品了`;
    mTouched(w, "delete");
    w.slug = to;
    mTouched(w, "add");
    return structuredClone(w);
  },
  site_work_delete: (a) => {
    const w = mWork(a.slug);
    mCheck(w, a.prints as MWork["prints"]);
    siteWorks.splice(siteWorks.indexOf(w), 1);
    mTouched(w, "delete");
    return null;
  },
  site_image_bytes: (a) => {
    const bytes = a as unknown as Uint8Array;
    const url = mAdd("asset:image", `pasted-${siteBlobs.size + 1}.png`);
    siteBlobs.set(url, URL.createObjectURL(new Blob([new Uint8Array(bytes)])));
    return url;
  },
  site_assets: (a) => regs.filter((r) => r.kind === (a.kind ?? "image")).map((r) => ({ slug: r.slug, title: r.title, path: r.file, url: r.file.slice("public".length), alt: r.note, usage: r.usage })),
  site_preview: () => null,
};

// ---- 呦呦漫游 · 柚子 (assist.rs youzi_site_english, assistants/site.rs): the mock model
type MDraft = { slug: string | null; running: boolean; title: string; summary: string; body: string; status: string | null; error: string | null; modelName: string | null; note: string | null; token: number };
const sDraft: MDraft = { slug: null, running: false, title: "", summary: "", body: "", status: null, error: null, modelName: null, note: null, token: 0 };
const sDraftView = () => ({ ...sDraft, token: undefined });
const siteCloudCheck = () => {
  if (pOnCloud() && !pDataCloud().find((m) => m.module === "site")!.allowed) throw "选了云端模型：呦呦漫游不发给云端。换成本地模型再用。";
};
const siteAssistHandlers: Record<string, (a: Args) => unknown> = {
  youzi_site_english: async (a) => {
    await new Promise((r) => setTimeout(r, 700));
    siteCloudCheck();
    if (!String(a.title).trim() && !String(a.body).trim()) throw "先写中文的标题或正文";
    return { title: `[Mock] ${String(a.title).trim()}`, summary: "A mock summary of this piece." };
  },
  youzi_site_draft: () => sDraftView(),
  youzi_site_draft_run: (a) => {
    if (sDraft.running) throw "正在起草另一个英文版，等它写完或先停止。";
    siteCloudCheck();
    const token = ++sDraft.token;
    Object.assign(sDraft, { slug: a.slug, running: true, title: "", summary: "", body: "", status: "正在准备…", error: null, modelName: "Mock", note: null });
    const parts: [keyof MDraft & ("title" | "summary" | "body"), string, string][] = [
      ["title", "标题", String(a.title)],
      ["summary", "摘要", String(a.summary)],
      ["body", "正文", String(a.body)],
    ];
    const chunks = parts.filter(([, , t]) => t.trim()).flatMap(([k, label, t]) => {
      const out = `[Mock English] ${t.trim()}`;
      const n = k === "body" ? Math.max(1, Math.ceil(out.length / 60)) : 1;
      return Array.from({ length: n }, (_, i) => ({ k, label: n > 1 ? `${label} · 正在翻译 ${i + 1}/${n}` : `${label} · 正在翻译…`, text: out.slice(Math.floor((i * out.length) / n), Math.floor(((i + 1) * out.length) / n)) }));
    });
    const step = (i: number) => {
      if (sDraft.token !== token || !sDraft.running) return;
      if (i >= chunks.length) return Object.assign(sDraft, { running: false, status: null });
      const c = chunks[i];
      sDraft.status = c.label;
      sDraft[c.k] += c.text;
      setTimeout(() => step(i + 1), 350);
    };
    setTimeout(() => step(0), 300);
    return sDraftView();
  },
  youzi_site_draft_stop: () => {
    Object.assign(sDraft, { running: false, status: null });
    return sDraftView();
  },
  youzi_site_draft_clear: () => {
    if (!sDraft.running) Object.assign(sDraft, { slug: null, title: "", summary: "", body: "", error: null, note: null });
    return sDraftView();
  },
};

// ---- 呦呦漫游 · Now、关于我、职业页、资源库、站点 (site/now.rs, about.rs, career.rs, registry.rs, terms.rs)
const mClone = <T,>(x: T): T => structuredClone(x);
const mTouch = (path: string, label: string, action = "modify") => {
  if (!site.files.some((f) => f.path === path)) site.files.push({ path, from: null, action, kind: "content", label, size: 1024, blocked: null });
};
/** As site/mod.rs target_of + images.rs add: into the library, registered with where it was added. */
const mAdd = (target: string, file: string) => {
  const usage = ({ now: "Now", about: "关于我", career: "职业页", portraits: "关于我 · 肖像", artworks: "关于我 · 画作 / 摄影", "cv:zh": "职业页 · 中文简历", "cv:en": "职业页 · 英文简历", "asset:image": "", "asset:document": "" } as Record<string, string>)[target] ?? (target.startsWith("wander:") ? `作品《${siteWorks.find((w) => w.slug === target.slice(7))?.zh?.title ?? target.slice(7)}》` : null);
  if (usage === null) throw "放到哪里不对";
  const kind = target.startsWith("cv:") || target === "asset:document" ? "document" : "image";
  const name = file.toLowerCase().replace(/[^a-z0-9.]+/g, "-");
  const path = `public/assets/${kind === "image" ? "images" : "documents"}/${name}`;
  if (!regs.some((r) => r.file === path)) {
    const slug = name.replace(/\.[^.]+$/, "");
    regs.push({ kind, slug, title: slug, file: path, note: "", usage, print: `r${Date.now()}`, size: 240_000 });
    mTouch(path, `${kind === "image" ? "图片" : "文档"} ${name}`, "add");
  }
  return path.slice("public".length);
};
/** Something on the (mock) site refers to the file. */
const mUsed = (file: string) => JSON.stringify([siteWorks, aboutDoc, careerDoc, nowMonths]).includes(file.slice("public".length));
let mLoose: { image: string[]; document: string[] } = { image: ["public/assets/images/scan-1.jpg"], document: [] };
const nowMonths: Record<string, { zh: string | null; en: string | null }> = {
  "2026-07": { zh: "从毕业典礼回来以后，一直在忙项目和考试。\n\n今天刚考完，想写点什么。\n", en: "Back from graduation, busy with projects and exams.\n" },
  "2026-09": { zh: "九月开始实习。\n", en: null },
};
let nowStatus = { zh: "研究生在读", en: "Open to Work", print: "s1" };
const nowView = (m: string) => {
  const x = nowMonths[m];
  if (!x) throw "找不到这个月的记录，可能已经删掉了";
  return { month: m, zh: x.zh, en: x.en, prints: { zh: x.zh === null ? null : `n${m}zh`, en: x.en === null ? null : `n${m}en` } };
};
let aboutDoc = {
  zh: { contextIntro: "大学期间涉猎过好几个方向，现在专注写代码。\n\n喜欢阅读、画画和到处走走。", timeline: [{ role: "研究生", org: "某某大学", period: "2025.07 – 至今", description: "计算机方向。" }, { role: "本科", org: "某某大学", period: "2022 – 2026", description: "" }], story: "我在长江边的小镇长大。\n" },
  en: { contextIntro: "I tried a few fields before settling on code.", timeline: [{ role: "Graduate student", org: "Some University", period: "2025.07 – now", description: "" }], story: "I grew up in a small town by the river.\n" },
  images: { portraits: ["public/assets/images/me-1.png", "public/assets/images/me-2.jpg"], artworks: ["public/assets/images/art-1.jpg"], print: "ai1" },
  prints: { zh: "a1", en: "a2" },
};
let careerDoc = {
  zh: {
    email: "me@example.com",
    summary: "全栈开发、机器学习、Agent。",
    resumes: [{ label: "下载中文简历", file: "public/assets/documents/cv-zh.pdf" }],
    sections: [
      { title: "技能", mode: "simple", simple: [{ heading: "编程", items: "Rust、TypeScript、Python" }], detailed: [] },
      { title: "项目", mode: "detailed", simple: [], detailed: [{ period: "2026", role: "作者", org: "Pomelo", bullets: ["一个人用的 macOS 应用"] }] },
    ],
    extra: "",
  },
  en: { email: "me@example.com", summary: "Full-stack, ML and agents.", resumes: [{ label: "Download CV", file: "public/assets/documents/cv-en.pdf" }], sections: [{ title: "Skills", mode: "simple", simple: [{ heading: "Code", items: "Rust, TypeScript" }], detailed: [] }], extra: "" },
  prints: { zh: "c1", en: "c2" },
};
let regs = [
  { kind: "image", slug: "spring-walk-cover", title: "spring-walk-cover", file: "public/assets/images/spring-walk-cover.webp", note: "河边的樱花", usage: "作品《春天的散步》", print: "r1", size: 96_000 },
  { kind: "image", slug: "spring-walk-river", title: "spring-walk-river", file: "public/assets/images/spring-walk-river.jpg", note: "", usage: "作品《春天的散步》", print: "r2", size: 610_000 },
  { kind: "image", slug: "ielts-1", title: "ielts-1", file: "public/assets/images/ielts-1.jpeg", note: "复习表格", usage: "作品《雅思》", print: "r3", size: 232_000 },
  { kind: "image", slug: "photo-set-1-1", title: "photo-set-1-1", file: "public/assets/images/photo-set-1-1.jpg", note: "", usage: "作品《摄影集：其一》", print: "r4", size: 540_000 },
  { kind: "image", slug: "photo-set-1-2", title: "photo-set-1-2", file: "public/assets/images/photo-set-1-2.jpg", note: "", usage: "作品《摄影集：其一》", print: "r5", size: 344_000 },
  { kind: "image", slug: "photo-set-1-3", title: "photo-set-1-3", file: "public/assets/images/photo-set-1-3.jpg", note: "", usage: "作品《摄影集：其一》", print: "r6", size: 1_052_000 },
  { kind: "image", slug: "me-1", title: "me-1", file: "public/assets/images/me-1.png", note: "", usage: "关于我 · 肖像", print: "r7", size: 968_000 },
  { kind: "image", slug: "me-2", title: "me-2", file: "public/assets/images/me-2.jpg", note: "", usage: "关于我 · 肖像", print: "r8", size: 392_000 },
  { kind: "image", slug: "art-1", title: "art-1", file: "public/assets/images/art-1.jpg", note: "", usage: "关于我 · 画作 / 摄影", print: "r9", size: 576_000 },
  { kind: "image", slug: "old-sketch", title: "old-sketch", file: "public/assets/images/old-sketch.jpg", note: "", usage: "", print: "r10", size: 180_000 },
  { kind: "document", slug: "cv-zh", title: "cv-zh", file: "public/assets/documents/cv-zh.pdf", note: "中文简历", usage: "职业页 · 中文简历", print: "r11", size: 4_000 },
  { kind: "document", slug: "cv-en", title: "cv-en", file: "public/assets/documents/cv-en.pdf", note: "英文简历", usage: "职业页 · 英文简历", print: "r12", size: 144_000 },
];
let termsDoc = {
  terms: {
    categories: [
      { slug: "notes", zh: "写作", en: "Notes", used: 4 },
      { slug: "project", zh: "项目", en: "Projects", used: 1 },
      { slug: "gallery", zh: "画廊", en: "Gallery", used: 1 },
      { slug: "literature", zh: "创作", en: "Literature", used: 0 },
    ],
    topics: [
      { slug: "travelogue", zh: "游记", en: "Travelogue", used: 1 },
      { slug: "essays", zh: "随笔", en: "Essays", used: 2 },
      { slug: "learning-methods", zh: "学习方法", en: "Learning Methods", used: 1 },
    ],
  },
  links: [
    { key: "github", label: "GitHub", href: "https://github.com/example" },
    { key: "linkedin", label: "LinkedIn", href: "https://www.linkedin.com/in/example" },
    { key: "email", label: "Email", href: "mailto:me@example.com" },
  ],
  termsPrint: "t1",
  linksPrint: "l1",
};
const pageHandlers: Record<string, (a: Args) => unknown> = {
  site_files_add: (a) => (a.paths as string[]).map((p) => mAdd(String(a.target), p.split("/").pop() ?? "file")),
  site_now_list: () => ({ months: Object.keys(nowMonths).sort().reverse().map((m) => ({ month: m, langs: (["zh", "en"] as const).filter((l) => nowMonths[m][l] !== null) })), status: { ...nowStatus } }),
  site_now: (a) => nowView(String(a.month)),
  site_now_save: (a) => {
    const n = a.month as { month: string; zh: string | null; en: string | null };
    const norm = (b: string | null) => (b === null ? null : b.trim() ? (b.endsWith("\n") ? b : b + "\n") : "");
    nowMonths[n.month] = { zh: norm(n.zh), en: norm(n.en) };
    mTouch(`src/content/now/${n.month}.zh.md`, `Now ${n.month} 中文`);
    return nowView(n.month);
  },
  site_now_create: (a) => {
    const m = String(a.month);
    if (!/^\d{4}-(0[1-9]|1[0-2])$/.test(m)) throw "年月要写成 2026-07 这样";
    const l = a.lang as "zh" | "en";
    const x = (nowMonths[m] ??= { zh: null, en: null });
    if (x[l] !== null) throw "这个月已经有这个语言的记录了";
    x[l] = "";
    mTouch(`src/content/now/${m}.${l}.md`, `Now ${m} ${l === "zh" ? "中文" : "English"}`, "add");
    return nowView(m);
  },
  site_now_delete: (a) => {
    delete nowMonths[String(a.month)];
    mTouch(`src/content/now/${a.month}.zh.md`, `Now ${a.month} 中文`, "delete");
    return null;
  },
  site_status_save: (a) => {
    const s = a.status as typeof nowStatus;
    nowStatus = { zh: s.zh.trim(), en: s.en.trim(), print: `s${Date.now()}` };
    mTouch("src/data/now-status.json", "当下状态");
    return { ...nowStatus };
  },
  site_about: () => mClone(aboutDoc),
  site_about_save: (a) => {
    const n = a.about as typeof aboutDoc;
    for (const v of [n.zh, n.en]) if (v?.timeline.some((e) => !e.role.trim() || !e.org.trim() || !e.period.trim())) throw "时间轴的每一行都要填职位 / 身份、公司 / 学校和时间段";
    aboutDoc = mClone(n);
    mTouch("src/content/about/zh.md", "关于我 中文");
    return mClone(aboutDoc);
  },
  site_career: () => mClone(careerDoc),
  site_career_save: (a) => {
    const n = a.career as typeof careerDoc;
    for (const [l, v] of [["zh", n.zh], ["en", n.en]] as const) {
      if (!v) continue;
      if (!v.email.trim()) throw `${l === "zh" ? "中文" : "英文"}职业页的联系邮箱不能空着`;
      if (v.resumes.some((r) => !r.label.trim() || !r.file)) throw `${l === "zh" ? "中文" : "英文"}职业页的每个简历都要有按钮文字和文件`;
      v.sections.forEach((s) => s.detailed.forEach((d) => (d.bullets = d.bullets.map((b) => b.trim()).filter(Boolean))));
    }
    careerDoc = mClone(n);
    mTouch("src/content/career/zh.md", "职业页 中文");
    return mClone(careerDoc);
  },
  site_registry: () => regs.map((r) => ({ ...r, used: mUsed(r.file) })),
  site_registry_save: (a) => {
    const n = a.entry as (typeof regs)[number];
    const i = regs.findIndex((r) => r.kind === n.kind && r.slug === n.slug);
    regs[i] = { ...n, print: `r${Date.now()}` };
    return regs[i];
  },
  site_registry_citations: (a) => (a.slug === "spring-walk-cover" ? [{ path: "src/content/wander/spring-walk.zh.md", role: "Cover" }, { path: "src/content/wander/spring-walk.en.md", role: "Cover" }] : []),
  site_registry_delete: (a) => {
    regs = regs.filter((r) => !(r.kind === a.kind && r.slug === a.slug));
    mTouch(`src/data/assets/${a.kind === "image" ? "images" : "documents"}/${a.slug}.json`, `资源库 ${a.slug}`, "delete");
    return null;
  },
  site_registry_unregistered: (a) => [...mLoose[a.kind as "image" | "document"]],
  site_registry_adopt: (a) => {
    const k = a.kind as "image" | "document";
    const n = mLoose[k].length;
    for (const file of mLoose[k]) {
      const slug = file.split("/").pop()!.replace(/\.[^.]+$/, "");
      regs.push({ kind: k, slug, title: slug, file, note: "", usage: "", print: `r${Date.now()}`, size: 300_000 });
    }
    mLoose = { ...mLoose, [k]: [] };
    return n;
  },
  site_terms: () => mClone(termsDoc),
  site_terms_save: (a) => {
    const t = a.terms as typeof termsDoc.terms;
    for (const l of [t.categories, t.topics]) {
      const seen = new Set<string>();
      for (const x of l) {
        if (!/^[a-z0-9]+(-[a-z0-9]+)*$/.test(x.slug)) throw `ID「${x.slug}」只能用小写英文字母、数字和短横线`;
        if (seen.has(x.slug)) throw `ID「${x.slug}」重复了`;
        seen.add(x.slug);
        if (!x.zh.trim() || !x.en.trim()) throw `「${x.slug}」要有中文名和英文名`;
      }
    }
    termsDoc = { ...termsDoc, terms: mClone(t), termsPrint: `t${Date.now()}` };
    mTouch("src/data/wander-taxonomy.json", "话题与类别");
    return mClone(termsDoc);
  },
  site_links_save: (a) => {
    const l = a.links as typeof termsDoc.links;
    if (l.some((x) => !x.key.trim() || !x.label.trim() || !x.href.trim())) throw "每个外部链接都要有图标、名称和链接";
    termsDoc = { ...termsDoc, links: mClone(l), linksPrint: `l${Date.now()}` };
    mTouch("src/data/social-links.json", "外部链接");
    return mClone(termsDoc);
  },
};

// ---- 速记小窗 (capture.rs): the draft in settings; saving goes through the notes / 一步一步 handlers ----
type CapDraft = { tab: string; note: string; todo: string; due: string | null; group: number | null; ask: string };
const capDraft = (): CapDraft => ({ tab: "", note: "", todo: "", due: null, group: null, ask: "", ...((settings.get("capture.draft") as Partial<CapDraft>) ?? {}) });
const capFiles = () => ((settings.get("capture.files") as number[]) ?? []).map((id) => aFiles.get(id)?.info).filter((x): x is AFile => !!x);
const capClear = (p: Partial<CapDraft>) => settings.set("capture.draft", { ...capDraft(), ...p });
const captureHandlers: Record<string, (a: Args) => unknown> = {
  capture_load: () => {
    const ov = handlers.notes_overview({}) as { tags: { tag: string }[] };
    return {
      draft: capDraft(),
      files: capFiles(),
      pinned: settings.get("capture.pin") === true,
      today: toYmd(new Date()),
      tags: ov.tags.map((x) => x.tag),
      groups: (handlers.todo_groups({}) as { id: number; name: string }[]).map((g) => ({ id: g.id, name: g.name })),
      hidden: (settings.get("ui.module_hidden") as string[]) ?? [],
    };
  },
  capture_draft: (a) => void settings.set("capture.draft", a.draft),
  capture_files: (a) => {
    const ids = [...new Set(a.ids as number[])];
    for (const id of ids) if (!aFiles.has(id)) throw "找不到这个附件";
    settings.set("capture.files", ids);
    return capFiles();
  },
  capture_pin: (a) => void settings.set("capture.pin", a.on),
  capture_note: (a) => {
    handlers.note_create({ patch: { content: a.content, attachments: settings.get("capture.files") ?? [] } });
    settings.set("capture.files", []);
    capClear({ note: "" });
    return null;
  },
  // capture.rs save_markdown: the file's name; nothing kept, the draft stays
  capture_save_markdown: (a) => {
    if (!String(a.markdown).trim()) throw "先写点什么";
    const name = String(a.path).split("/").pop()!;
    return name.toLowerCase().endsWith(".md") ? name : `${name}.md`;
  },
  capture_todo: (a) => {
    const due = (a.due as string | null) ?? toYmd(new Date());
    handlers.todo_task_create({ patch: { groupId: a.group, title: a.title, dueDate: due } });
    capClear({ todo: "", due: null, group: a.group as number });
    return null;
  },
  capture_undo: () => handlers.undo_last({}),
  capture_chat: () => ({ id: pTemp("capture") }),
  capture_chat_clear: () => youziHandlers.youzi_temp_clear({ slot: "capture" }),
  capture_chat_keep: () => void console.info("[mock] 存成子对话，在主窗口打开:", youziHandlers.youzi_temp_keep({ slot: "capture" })),
  capture_fit: (a) => void console.info("[mock] 速记小窗", a.chat ? "变高（对话）" : "回到原来的高度"),
  capture_open: (a) => void console.info("[mock] 在主窗口打开", a.path, JSON.stringify(a.hit)),
  capture_hide: (a) => void console.info("[mock] 速记小窗收起", a.refocus ? "（回到原来的 App）" : ""),
  app_menu_index: (a) => void console.info("[mock] 菜单 ⌘1–⌘9:", (a.names as string[]).join(" · ")),
};

// ---- 柚子链接 and 玩物有志 ----
let linkLayer: ReturnType<typeof linkHandlers> | null = null;
function links() {
  linkLayer ??= linkHandlers({
    notes: () => nt.notes,
    articles: () => ar.rows,
    works: (m) => (colls[m]?.rows() ?? []) as never,
    platform: (id) => kinds.find((k) => k.id === id)?.name ?? null,
  });
  return linkLayer;
}
const withRuns = (r: Row) => {
  const replays = (r.replays as unknown[]) ?? [];
  return { ...r, runs: (r.status === "done" || r.finishedYear || replays.length ? 1 : 0) + replays.length };
};
const withBack = (x: unknown) => (x && typeof x === "object" && "backlinks" in x && "id" in x ? { ...x, backlinks: links().backlinks("articles", (x as { id: number }).id) } : x);
const GAME_FIELD: Record<string, string> = { 类型: "类型", 平台: "平台", 国家: "国家", 状态: "状态", 完成: "完成时间", 完成年份: "完成时间", 备注: "备注" };
const gameTarget = (f: CField) => (f.type === "rating" ? "尝尝咸淡" : (GAME_FIELD[f.name] ?? "备注"));

const handlers: Record<string, (a: Args) => unknown> = {
  ...captureHandlers,
  ...youziHandlers,
  ...siteHandlers,
  ...canvasHandlers,
  ...atlasHandlers,
  ...workHandlers,
  ...siteAssistHandlers,
  ...pageHandlers,
  home_overview: (a) => homeMock((a.hidden as string[]) ?? []),
  calendar_span: (a) => calendarMock(String(a.from), String(a.to), (a.hidden as string[]) ?? []),
  // 体检 (health.rs): samples on records that exist; `&health=clean` finds nothing
  health_check: () => {
    const clean = new URLSearchParams(location.search).get("health") === "clean";
    const hit = (module: string, kind: string, id: number, title: string, detail: string | null, parent: number | null = null, day: string | null = null) => ({ module, kind, id, title, detail, parent, day, amount: null, currency: null, flow: null });
    const books = (handlers.books_list({}) as Row[]).slice(0, 2).map((b) => hit("books", "book", b.id as number, b.title as string, (b.author as string | null) ?? null));
    const jobs = (handlers.jobs_list({}) as { id: number; company: string; position: string | null }[]).slice(0, 1).map((j) => hit("jobs", "job", j.id, j.position ? `${j.company} · ${j.position}` : j.company, "等了 73 天"));
    const tasks = tTasks.filter((t) => !t.done).slice(0, 3).map((t) => hit("todo", "task", t.id, t.title, "过期 42 天", t.goalId ? -t.goalId : t.groupId));
    const group = (key: string, title: string, items: ReturnType<typeof hit>[]) => (clean ? { key, title, total: 0, items: [] } : { key, title, total: items.length, items });
    return [group("uncategorized", "没分类的收支", []), group("attachments", "找不到的附件", []), group("duplicates", "可能重复的书影和清单条目", books), group("overdue", "过期 30 天以上的待办", tasks), group("documents", "过期的证件", []), group("jobs", "等回音 60 天以上的投递", jobs), group("accounts", "90 天没记余额的账户", [])];
  },
  dock_live: () => dockLiveMock(),
  search_index_status: () => ({ records: 412, done: 412, rebuilding: false, filling: false, model: "Qwen3-Embedding-0.6B", bytes: 2_621_440, error: null }),
  search_similar: async (a) => {
    await new Promise((r) => setTimeout(r, 500));
    return similarMock(String(a.q)).map(({ snippet: _s, score: _sc, ...h }) => h);
  },
  search_notes_similar: async (a) => {
    await new Promise((r) => setTimeout(r, 500));
    const f = a.filter as { q?: string; tag?: string; day?: string };
    const ids = similarMock(f.q ?? "", ["notes"], 20).map((h) => h.id);
    const all = noteHandlers.notes_list({ filter: { ...f, q: undefined } }) as { id: number }[];
    return ids.map((id) => all.find((n) => n.id === id)).filter(Boolean);
  },
  search_all: (a) => [
    ...(searchAllMock(String(a.q)) as unknown[]),
    ...(articleHandlers.articles_list({ filter: { view: "any", q: a.q } }) as { id: number; title: string; trashed: boolean; locked: boolean; archived: boolean; updatedAt: string }[])
      .filter((x) => !x.trashed && !x.locked)
      .slice(0, 6)
      .map((x) => ({ module: "articles", kind: "article", id: x.id, title: x.title || "无标题", detail: x.archived ? "归档" : null, parent: null, day: x.updatedAt.slice(0, 10), amount: null, currency: null, flow: null })),
    ...pChatSearch(String(a.q))
      .slice(0, 6)
      .map((h) => ({ module: "youzi", kind: "chat", id: h.sessionId, title: h.title, detail: h.snippet, parent: h.messageId, day: h.at.slice(0, 10), amount: null, currency: null, flow: null })),
  ],
  app_autostart: () => ({ on: settings.get("app.autostart") !== false, registers: false }),
  app_autostart_set: (a) => (settings.set("app.autostart", !!a.on), { on: !!a.on, registers: false }),
  notify_settings: () => ({ kinds: { todo: true, jobs: true, days: true, schedule: true, ...((settings.get("notify.kinds") as object | undefined) ?? {}) }, times: notifyTimes(), posts: false, allowed: null }),
  notify_set: (a) => {
    if (a.kinds) settings.set("notify.kinds", a.kinds);
    if (a.kind !== undefined) {
      if (!["todo", "jobs", "days"].includes(String(a.kind))) throw `没有「${a.kind}」这种每天的通知`;
      if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(String(a.at ?? "").trim())) throw "时间写成 09:00 这样";
      settings.set("notify.times", { ...notifyTimes(), [String(a.kind)]: String(a.at).trim() });
    }
    return null;
  },
  notify_open_system: () => null,
  app_info: () => ({
    appVersion: "0.8.0-mock",
    isDev: true,
    dataDir: "/mock/Pomelo OS Dev",
    dbPath: "/mock/Pomelo OS Dev/pomelo.db",
    schemaVersion: 21,
    startupError: null,
  }),
  reveal_data_dir: () => null,
  todo_tasks_from_note: undoable("加上待办", (a) =>
    (a.tasks as Args[]).map((patch) => (todoHandlers.todo_task_create as (x: Args) => unknown)({ patch: { ...patch, fromNote: a.noteId } })),
  ),
  todo_subtasks_create: undoable("加上子任务", (a) =>
    (a.titles as string[]).map((title) => (todoHandlers.todo_task_create as (x: Args) => unknown)({ patch: { parentId: a.parentId, title } })),
  ),
  packing_trip_items_create: undoable("加上物品", (a) =>
    (a.items as { name: string; kindId: number | null }[]).map((patch) => (pItemHandlers("trip").packing_trip_item_create as (x: Args) => unknown)({ tripId: a.tripId, patch })),
  ),
  ...todoHandlers,
  ...finHandlers,
  ...jobHandlers,
  ...noteHandlers,
  articles_list: articleHandlers.articles_list,
  articles_overview: articleHandlers.articles_overview,
  articles_titles: articleHandlers.articles_titles,
  article_get: (a) => withBack(articleHandlers.article_get(a)),
  search_articles_similar: articleHandlers.search_articles_similar,
  article_create: undoable("新建笔记", (a) => withBack(articleHandlers.article_create(a))),
  article_update: undoable("修改笔记", (a) => withBack(articleHandlers.article_update(a))),
  article_trash: undoable("删除笔记", articleHandlers.article_trash),
  article_restore: undoable("捡回笔记", articleHandlers.article_restore),
  article_delete: undoable("彻底删除笔记", articleHandlers.article_delete),
  articles_empty_trash: undoable("清空废纸篓", articleHandlers.articles_empty_trash),
  article_lock: undoable("加密笔记", articleHandlers.article_lock),
  articles_tag_set: undoable("标签", articleHandlers.articles_tag_set),
  articles_tag_rename: undoable("标签改名", articleHandlers.articles_tag_rename),
  articles_tag_place: undoable("移动标签", articleHandlers.articles_tag_place),
  articles_tag_pins: undoable("置顶标签排序", articleHandlers.articles_tag_pins),
  articles_tag_delete: undoable("删除标签", articleHandlers.articles_tag_delete),
  // 搬家、导入、导出 (articles/import.rs, export.rs): made-up reports; 搬家 and 导入 add a few articles
  articles_export_dir: () => "/Users/me/Downloads/见字如面",
  articles_export_reveal: () => null,
  articles_export: async (a) => {
    await new Promise((r) => setTimeout(r, 700));
    const t = a.target as { ids?: number[]; tag?: string; all?: boolean };
    const o = a.options as { format: string; dest: string };
    const rows = (articleHandlers.articles_list({ filter: { view: "any" } }) as { id: number; title: string; trashed: boolean; locked: boolean; tags: string[] }[]).filter((r) => !r.trashed);
    const picked = t.ids ? rows.filter((r) => t.ids!.includes(r.id)) : t.tag ? rows.filter((r) => r.tags.some((x) => x === t.tag || x.startsWith(`${t.tag}/`))) : rows;
    const left = vt.open ? [] : picked.filter((r) => r.locked).map((r) => ({ title: r.title, what: "加密的：芝麻开门锁着，没导出" }));
    const written = picked.length - left.length;
    return { written, folder: o.dest, file: picked.length === 1 && written ? `${o.dest}/${picked[0].title}.${o.format}` : null, left };
  },
  articles_bear_preview: async () => {
    await new Promise((r) => setTimeout(r, 500));
    return { notes: 143, archived: 0, trashed: 1, locked: 0, tags: 29, files: 37, here: bearMoved ? 144 : 0 };
  },
  articles_bear_import: undoable("从 Bear 搬家", (a) => {
    if (bearMoved) throw "Bear 的 144 篇已经在见字如面里了：从 Bear 搬家只做一次";
    bearMoved = true;
    for (const c of ["# Draft\n#folder\n**Wise**", "# 侍奉真理使你走投无路 | 窄门\n#创作/随笔\n见 [[与美 \\| 窄门]]", "## Android Activity\n#NUS-ISS/msd/android\n## 生命周期 <!-- {\"fold\":true} -->\n- onCreate\n- onStart"]) articleHandlers.article_create({ ...a, patch: { content: c } });
    return { imported: 144, files: 37, tags: 29, left: [{ title: "侍奉真理使你走投无路 | 窄门", what: "互链 [[与美 | 窄门]] 找不到同名的一篇" }], fixes: ["标签 #nus-iss/msd/android 写成了 #NUS-ISS/msd/android（14 处：Bear 里它们是同一个标签）"] };
  }),
  articles_import_files: undoable("导入笔记", (a) => {
    const paths = a.paths as string[];
    for (const p of paths) articleHandlers.article_create({ patch: { content: `# ${p.split("/").pop()!.replace(/\.[^.]+$/, "")}\n#导入\n从文件导入的一篇。` } });
    return { imported: paths.length, files: 1, tags: 1, left: paths.length > 1 ? [{ title: "3 个别的文件", what: "不是 Markdown、也没有哪篇用到，没导入：图.jpg、清单.pdf、.DS_Store" }] : [], fixes: [] };
  }),
  ...youziArticlesHandlers,
  ...dayHandlers,
  bookmarks_list: bookmarkHandlers.bookmarks_list,
  bookmarks_create: undoable("添加网址", bookmarkHandlers.bookmarks_create),
  bookmarks_update: undoable("修改网址", bookmarkHandlers.bookmarks_update),
  bookmarks_place: undoable("移动网址", bookmarkHandlers.bookmarks_place),
  bookmarks_delete: undoable("删除网址", bookmarkHandlers.bookmarks_delete),
  bookmarks_icons: bookmarkHandlers.bookmarks_icons,
  ...customHandlers,
  ...vaultHandlers,
  ...attachmentHandlers,
  settings_get: (a) => settings.get(a.key as string) ?? null,
  settings_set: (a) => void settings.set(a.key as string, a.value),

  kinds_list: (a) =>
    kinds
      .filter((k) => k.module === a.module)
      .sort((x, y) => x.sortOrder - y.sortOrder)
      .map((k) => ({ ...k, count: (itemsUsing[k.module] ?? (() => cm.lessons))().filter((it) => it.kindId === k.id).length })),
  kinds_create: (a) => {
    const name = String(a.name).trim();
    if (!name) throw "类型名称不能为空";
    if (kinds.some((k) => k.module === a.module && k.name === name)) throw `「${name}」已经有了，换个名字吧`;
    return addKind(a.module as string, name);
  },
  kinds_rename: (a) => {
    const k = kinds.find((x) => x.id === a.id)!;
    const name = String(a.name).trim();
    if (kinds.some((x) => x.module === k.module && x.name === name && x.id !== k.id)) throw `「${name}」已经有了，换个名字吧`;
    k.name = name;
    return k;
  },
  kinds_delete: (a) => {
    kinds = kinds.filter((k) => k.id !== a.id);
    [...Object.values(itemsUsing), () => cm.lessons].forEach((f) => f().forEach((it) => it.kindId === a.id && (it.kindId = null)));
    return null;
  },
  kinds_reorder: (a) => {
    (a.ids as number[]).forEach((id, i) => (kinds.find((k) => k.id === id)!.sortOrder = i + 1));
    return null;
  },

  ...collection("books", { author: null, kindId: kindId("books", "虚构") }, [
    { title: "示例书 A", author: "作者甲", country: "中国", status: "done", rating: 5, finishedYear: "2025" },
    { title: "示例书 B", author: "作者乙", country: "日本", status: "doing", rating: 3, kindId: kindId("books", "非虚构") },
    { title: "示例书 C", author: "作者甲", country: "中国", status: "todo", kindId: kindId("books", "漫画") },
    { title: "示例书 D", author: "作者丙 / 作者丁", country: "法国", note: "一条备注", kindId: null },
  ]),
  ...collection("films", { director: null, kindId: kindId("films", "电影") }, [
    { title: "示例电影", director: "导演甲", country: "美国", status: "done", rating: 5, finishedYear: "2026" },
    { title: "示例剧集", director: "导演乙", country: "韩国", status: "doing", kindId: kindId("films", "剧集") },
    { title: "示例动漫", director: "导演丙", country: "日本", kindId: kindId("films", "动漫") },
  ]),
  ...(() => {
    const g = collection("games", { platformId: null, replays: [], status: "todo", kindId: kindId("games", "动作") }, [
      { title: "示例游戏 A", platformId: kindId("game_platform", "Switch"), country: "日本", status: "done", rating: 5, finishedYear: "2023", replays: [{ year: "2026", rating: 5 }], note: "二周目在找收集品" },
      { title: "示例游戏 B", platformId: kindId("game_platform", "PC"), country: "美国", status: "doing", rating: 5, kindId: kindId("games", "模拟经营") },
      { title: "示例游戏 C", platformId: kindId("game_platform", "PS5"), country: "美国", status: "done", rating: 4, finishedYear: "2025", kindId: kindId("games", "解谜") },
      { title: "示例游戏 D", platformId: kindId("game_platform", "手机"), country: "英国", status: "todo", kindId: kindId("games", "解谜") },
    ]);
    itemsUsing.game_platform = () => (colls.games.rows() as Row[]).map((r) => ({ kindId: r.platformId }));
    return {
      ...g,
      games_list: () => (g.games_list({}) as Row[]).map(withRuns),
      games_create: (a: Args) => withRuns(g.games_create({ patch: { status: "todo", ...(a.patch as Args) } }) as Row),
      games_update: (a: Args) => withRuns(g.games_update(a) as Row),
      games_move_preview: (a: Args) => {
        const m = cm.mods.find((x) => x.id === a.listId && x.template === "list");
        if (!m) throw "找不到这个模块，可能已经被删除了";
        return { listId: m.id, name: m.name, items: cm.items.filter((i) => i.moduleId === m.id).length, fields: cm.fields.filter((x) => x.moduleId === m.id).sort((x, y) => x.sortOrder - y.sortOrder).map((x) => [x.name, gameTarget(x)]) };
      },
      games_from_list: undoable("搬到玩物有志", (a: Args) => {
        const fields = cm.fields.filter((x) => x.moduleId === a.listId);
        const items = cm.items.filter((i) => i.moduleId === a.listId).sort((x, y) => x.sortOrder - y.sortOrder);
        for (const it of items) {
          const p: Args = { title: it.name, status: "todo" };
          const extra: string[] = [];
          for (const fd of fields) {
            const v = it.values[String(fd.id)];
            if (v === undefined || v === null || v === "") continue;
            const t = Array.isArray(v) ? v.join("、") : String(v);
            const to = gameTarget(fd);
            if (to === "类型") p.kindId = (kinds.find((k) => k.module === "games" && k.name === t) ?? addKind("games", t)).id;
            else if (to === "平台") p.platformId = (kinds.find((k) => k.module === "game_platform" && k.name === t) ?? addKind("game_platform", t)).id;
            else if (to === "国家") p.country = t;
            else if (to === "状态") {
              p.status = ({ 想玩: "todo", 在玩: "doing", 通关: "done", 常青: "doing" } as Record<string, string>)[t] ?? "todo";
              if (!["想玩", "在玩", "通关"].includes(t)) extra.push(`${fd.name}：${t}`);
            } else if (to === "尝尝咸淡") p.rating = Number(v);
            else if (to === "完成时间") p.finishedYear = t.slice(0, 4);
            else if (fd.name === "备注" && !p.note) p.note = t;
            else extra.push(`${fd.name}：${t}`);
          }
          if (extra.length) p.note = [p.note, ...extra].filter(Boolean).join("\n");
          g.games_create({ patch: p });
        }
        customHandlers.custom_delete({ id: a.listId });
        return items.length;
      }),
    };
  })(),
  ...links().handlers,

  drawing_courses: () => [...courses].sort((a, b) => a.sortOrder - b.sortOrder).map(withCounts),
  drawing_courses_reorder: (a) => reorderPart(courses, a.ids as number[]),
  drawing_lessons_reorder: (a) => reorderPart(lessons.filter((l) => l.courseId === a.courseId) as unknown as { id: number; sortOrder: number }[], a.ids as number[]),
  packing_templates_reorder: (a) => reorderPart(tpls, a.ids as number[]),
  packing_items_reorder: (a) => reorderPart((a.list === "template" ? tplItems : tripItems).filter((t) => t.parentId === a.parentId), a.ids as number[]),
  drawing_course_create: (a) => {
    const p = a.patch as { name?: string; note?: string | null };
    if (!p.name?.trim()) throw "课程名不能为空";
    if (courses.some((c) => c.name === p.name!.trim())) throw `已经有叫「${p.name}」的课程了`;
    return withCounts(addCourse(p.name.trim(), p.note ?? null));
  },
  drawing_course_update: (a) => {
    const c = courses.find((x) => x.id === a.id)!;
    Object.assign(c, a.patch, { updatedAt: now() });
    return withCounts(c);
  },
  drawing_course_delete: (a) => {
    courses = courses.filter((c) => c.id !== a.id);
    lessons = lessons.filter((l) => l.courseId !== a.id);
    return null;
  },
  drawing_lessons: (a) => lessons.filter((l) => l.courseId === a.courseId).sort((x, y) => (x.sortOrder as number) - (y.sortOrder as number)),
  drawing_lesson_create: (a) => {
    const l = applyPatch(addLesson(a.courseId as number, { title: "x", status: "todo" }), a.patch as Args, "课名");
    lessons[lessons.length - 1] = l;
    return l;
  },
  drawing_lesson_update: (a) => {
    const i = lessons.findIndex((l) => l.id === a.id);
    lessons[i] = applyPatch(lessons[i], a.patch as Args, "课名");
    if (lessons[i].status === "unmarked") lessons[i].status = "todo";
    return lessons[i];
  },
  drawing_lesson_delete: (a) => {
    lessons = lessons.filter((l) => l.id !== a.id);
    return null;
  },

  packing_templates: () => [...tpls].sort((a, b) => a.sortOrder - b.sortOrder).map(tplOut),
  packing_template_create: (a) => {
    const p = a.patch as { name?: string; note?: string | null };
    if (!p.name?.trim()) throw "模板名不能为空";
    if (tpls.some((t) => t.name === p.name!.trim())) throw `已经有叫「${p.name}」的模板了`;
    return tplOut(addTpl(p.name.trim(), p.note ?? null));
  },
  packing_template_update: (a) => {
    const t = tpls.find((x) => x.id === a.id)!;
    Object.assign(t, a.patch, { updatedAt: now() });
    return tplOut(t);
  },
  packing_template_delete: (a) => {
    tpls = tpls.filter((t) => t.id !== a.id);
    tplItems = tplItems.filter((i) => i.parentId !== a.id);
    tripRows.forEach((t) => t.templateId === a.id && (t.templateId = null));
    return null;
  },
  packing_trips: () => [...tripRows].sort((x, y) => y.id - x.id).map(tripOut),
  packing_trip_create: (a) => {
    const from = (a.fromTripId as number | null) ?? null;
    const t = createTripRow(a.patch as Args, from === null ? ((a.templateId as number | null) ?? null) : null);
    if (from !== null) tripItems.filter((i) => i.parentId === from).forEach((i) => addPItem(tripItems, t.id, { kindId: i.kindId, name: i.name, note: i.note, packed: false }));
    return tripOut(t);
  },
  packing_trip_update: (a) => {
    const t = tripRows.find((x) => x.id === a.id)!;
    Object.assign(t, a.patch, { updatedAt: now() });
    return tripOut(t);
  },
  packing_trip_delete: (a) => {
    tripRows = tripRows.filter((t) => t.id !== a.id);
    tripItems = tripItems.filter((i) => i.parentId !== a.id);
    return null;
  },
  ...pItemHandlers("template"),
  ...pItemHandlers("trip"),

  "plugin:dialog|open": (a) => {
    const o = (a.options ?? {}) as { multiple?: boolean; title?: string; directory?: boolean; filters?: { extensions: string[] }[] };
    if (o.directory && o.title === "存到") return "/Users/me/Documents/论文";
    if (o.title === "导出到") return "/Users/me/Documents/导出";
    if (o.title === "导入文件夹") return "/Users/me/Documents/Bear 导出";
    if (o.title === "导入 Markdown") return ["/mock/读书笔记.md", "/mock/一封信.textbundle"];
    if (o.title === "导入账单") return new URLSearchParams(location.search).get("finance") === "images" ? ["/mock/screenshot-1.png", "/mock/screenshot-2.png"] : [`/mock/支付宝示例账单${finPicks++ ? `-${finPicks}` : ""}.xlsx`];
    if (o.title === "选原图") return "/mock/screenshot-2.png";
    if (o.title === "选择 Seeker 文件夹") return "/mock/Seeker";
    if (o.title === "选择中文简历模板") return "/mock/Seeker/cv/cn/简历模板.docx";
    if (o.title === "选择英文简历模板") return "/mock/Seeker/cv/en/resume-template.docx";
    if (o.directory) return o.title === "保存到" ? "/Users/me/Documents/报告" : `/Users/me/Documents/读书笔记${(pPickCount += 1) > 1 ? pPickCount : ""}`;
    // Pub2MD: a paper, then one that fails at its third chunk, then two photos (one document)
    if (o.title === "选择文件") return [["/mock/Attention Is All You Need.pdf"], ["/mock/失败测试.pdf"], ["/mock/IMG_0001.HEIC", "/mock/IMG_0002.jpg"], ["/mock/读书笔记.md"], ["/mock/厚书.pdf"]][(p2Picks += 1) - 1 - 5 * Math.floor((p2Picks - 1) / 5)];
    if (o.title === "改文件") return "/Users/me/Documents/求职/简历.docx";
    if (o.title === "添加附件") return [`/mock/截图 ${(pPickCount += 1)}.png`, "/mock/发票.pdf"];
    if (!o.filters?.some((f) => f.extensions.includes("pdf"))) return "/mock/pomelo-import.json";
    pPickCount += 1;
    // the second pick brings the newer kinds (a big table, a deck, a screenshot)
    if (o.multiple && pPickCount === 2) return ["/mock/销售大表格.xlsx", "/mock/周报.pptx", "/mock/截图.png"];
    return o.multiple ? [`/mock/论文初稿${pPickCount > 1 ? pPickCount : ""}.pdf`, `/mock/读书笔记${pPickCount > 1 ? pPickCount : ""}.md`] : `/mock/提纲-第${pPickCount}版.md`;
  },
  "plugin:dialog|save": (a) => {
    const name = ((a.options as { defaultPath?: string } | undefined)?.defaultPath ?? "").split("/").pop();
    return name?.endsWith(".md") ? `/mock/${name}` : "/mock/pomelo-export.json";
  },
  export_to: (a) => ({
    path: a.path,
    modules: [
      { key: "books", label: "摸鱼读读", incoming: handlers["books__count"]({}) },
      { key: "films", label: "好奇看看", incoming: handlers["films__count"]({}) },
      { key: "drawing", label: "随意画画", incoming: courses.length },
      { key: "packing", label: "出门走走", incoming: tpls.length + tripRows.length },
      { key: "youzi", label: "柚子", incoming: pky.templates.length + pMemo.memos.length },
    ],
  }),
  backups_list: () => [...backups].sort((x, y) => y.createdAt.localeCompare(x.createdAt)),
  backup_now: () => addBackup("manual"),
  backup_daily: () => (backups.some((b) => b.label === "daily" && b.fileName.includes(stamp(new Date()).slice(0, 8))) ? null : addBackup("daily")),
  backup_restore: (a) => {
    if (!backups.some((b) => b.fileName === a.fileName)) throw "找不到这份备份，可能已经被删除了";
    return { safety: addBackup("before-restore") };
  },
  reveal_backups_dir: () => null,
  import_preview: () => ({
    modules: [
      { key: "books", label: "摸鱼读读", incoming: 2, existing: handlers["books__count"]({}) },
      { key: "films", label: "好奇看看", incoming: 1, existing: handlers["films__count"]({}) },
      { key: "drawing", label: "随意画画", incoming: 1, existing: courses.length },
    ],
    skipped: [],
    backup: null,
  }),
  import_apply: () => {
    const existing = { books: handlers["books__count"]({}) as number, films: handlers["films__count"]({}) as number, drawing: courses.length };
    handlers["books__replace"]({ rows: [{ title: "导入书 1", status: "done", rating: 4 }, { title: "导入书 2" }] });
    handlers["films__replace"]({ rows: [{ title: "导入电影 1" }] });
    courses = [];
    lessons = [];
    addLesson(addCourse("导入课程").id, { title: "导入课节", status: "todo" });
    return {
      modules: [
        { key: "books", label: "摸鱼读读", incoming: 2, existing: existing.books },
        { key: "films", label: "好奇看看", incoming: 1, existing: existing.films },
        { key: "drawing", label: "随意画画", incoming: 1, existing: existing.drawing },
      ],
      skipped: [],
      backup: "/mock/backup.db",
    };
  },
};
// ⌘Z for these too (Rust records every edit)
for (const k of Object.keys(handlers)) {
  const m = k.match(/^(?:books|films)_(create|update|delete)$|^drawing_(?:course|lesson)_(create|update|delete)$|^packing_(?:template|trip)(?:_item)?_(create|update|delete)$/);
  if (m) handlers[k] = undoable({ create: "添加", update: "修改", delete: "删除" }[(m[1] ?? m[2] ?? m[3]) as "create"], handlers[k]);
}

/** `label`: the window this page is (the 速记小窗 is "capture"). */
export async function installMockIpc(label = "main") {
  if (new URLSearchParams(location.search).get("youzi") === "ready") pSeed();
  mockWindows(label);
  mockIPC((cmd, payload) => {
    const h = handlers[cmd];
    if (!h) {
      if (cmd.startsWith("plugin:window|") || cmd.startsWith("plugin:event|")) return null;
      throw `mock: unknown command ${cmd}`;
    }
    return h((payload ?? {}) as Args);
  }, { shouldMockEvents: true });
  console.info("[mock] in-memory IPC installed");
}
