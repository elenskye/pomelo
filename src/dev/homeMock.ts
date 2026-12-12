// 全局搜索, the sticker book's live lines, 首页 and 月历 in the browser mock, reading the other modules' data.
// 全局搜索: mirrors search.rs loosely (all words in the text, ≤ 6 per kind, 芝麻开门 never)
import { tGroups, tGoals, tTasks, tLogs } from "./todoMock";
import { itemsUsing, type Row, kinds, settings, mockToday, isoWeekday } from "./mockCore";
import { handlers } from "./mockIpc";
import { tripRows, tpls, tripItems, tplItems } from "./packingMock";
import { fin } from "./financeMock";
import { excerpt } from "@/modules/notes/NoteBody";
import { toYmd, addDays, parseYmd } from "@/shared/dates";
import { cm, cKey } from "./customMock";
import { dy, dOn, daysList } from "./daysMock";
import { bm, bookmarksHome } from "./bookmarksMock";
import { seekerMock } from "./seekerMock";
import { janitorLive } from "./janitorMock";
import { jb, jobOut, jStatus } from "./jobsMock";
import { nt, type NRow } from "./notesMock";
import { vStatus } from "./vaultMock";
import { courses, lessons, withCounts } from "./drawingMock";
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

export function searchAllMock(q: string) {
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
export function similarMock(q: string, modules: string[] = [], limit = 8) {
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
export function dockLiveMock() {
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
export function calendarMock(from: string, to: string, hidden: string[]) {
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

export function homeMock(hidden: string[]) {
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
