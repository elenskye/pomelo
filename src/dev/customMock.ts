// 五花八门 / 循序渐进 (custom.rs, lists.rs, progress.rs): made modules "list/<id>" / "progress/<id>"
import { now, newId, month, addKind, type Args, undoable, kinds, setKinds } from "./mockCore";
type CMod = { id: number; template: "list" | "progress"; name: string; icon: string; courseWord: string; lessonWord: string; createdAt: string; updatedAt: string };
export type CField = { id: number; moduleId: number; name: string; type: string; options: string[]; shown: boolean; sortOrder: number };
type CItem = { id: number; moduleId: number; name: string; values: Record<string, unknown>; sortOrder: number; createdAt: string; updatedAt: string };
type CCourse = { id: number; moduleId: number; name: string; note: string | null; sortOrder: number; createdAt: string; updatedAt: string };
type CLesson = { id: number; courseId: number; code: string | null; kindId: number | null; title: string; status: string; finishedMonth: string | null; note: string | null; sortOrder: number; createdAt: string; updatedAt: string };
export let cm = { mods: [] as CMod[], fields: [] as CField[], items: [] as CItem[], courses: [] as CCourse[], lessons: [] as CLesson[], seq: 0 };
const C_TAKEN = ["首页", "设置", "一步一步", "摸鱼读读", "好奇看看", "随意画画", "出门走走", "钱来钱往", "投石问路", "念念不忘", "来日方长", "芝麻开门", "柚子", "五花八门", "循序渐进"];
export const cKey = (m: CMod) => `${m.template}/${m.id}`;
const cModOut = (m: CMod) => ({ ...m, key: cKey(m), count: m.template === "list" ? cm.items.filter((i) => i.moduleId === m.id).length : cm.courses.filter((c) => c.moduleId === m.id).length });
export const cCourseOut = (c: CCourse) => {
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
  const f: CField = { id: newId(), moduleId, name, type: p.type, options: (p.options ?? []).map((o) => o.name.trim()).filter(Boolean), shown: p.shown ?? true, sortOrder: cNext(cm.fields.filter((x) => x.moduleId === moduleId)) };
  cm.fields.push(f);
  return f;
};
const cAddItem = (moduleId: number, name: string, values: Record<string, unknown> = {}) => {
  if (!name?.trim()) throw "名称不能为空";
  const it: CItem = { id: newId(), moduleId, name: name.trim(), values: cMerge(moduleId, {}, values), sortOrder: cNext(cm.items.filter((x) => x.moduleId === moduleId)), createdAt: now(), updatedAt: now() };
  cm.items.push(it);
  return it;
};
const cAddCourse = (moduleId: number, name: string, note: string | null = null) => {
  const m = cm.mods.find((x) => x.id === moduleId)!;
  if (!name?.trim()) throw `${m.courseWord}名不能为空`;
  if (cm.courses.some((c) => c.moduleId === moduleId && c.name === name.trim())) throw `已经有叫「${name.trim()}」的${m.courseWord}了`;
  const c: CCourse = { id: newId(), moduleId, name: name.trim(), note, sortOrder: cNext(cm.courses.filter((x) => x.moduleId === moduleId)), createdAt: now(), updatedAt: now() };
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
  const l: CLesson = { id: newId(), courseId, code: null, kindId: null, title: "", status: "todo", finishedMonth: null, note: null, sortOrder: cNext(cm.lessons.filter((x) => x.courseId === courseId)), createdAt: now(), updatedAt: now() };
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
export const customHandlers: Record<string, (a: Args) => unknown> = {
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
    setKinds(kinds.filter((k) => k.module !== `progress/${a.id}`));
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

/** mockIpc.ts: undo snapshots put this back. */
export function setCustom(s: typeof cm) {
  cm = s;
}
