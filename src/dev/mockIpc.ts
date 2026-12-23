// DEV-ONLY in-memory backend so the UI can be exercised in a plain browser: `pnpm dev` → http://localhost:1420/?mock
// Mirrors the Rust command surface loosely (not the source of truth — Rust rules/tests are).
// Keep in sync when adding commands. Never imported in production builds (guarded in main.tsx).
// Each module's mock is its own src/dev/<module>Mock.ts (shared parts: mockCore.ts); this file puts them into one command
// table, keeps the undo snapshots, backups, settings and the rest, and installs it.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { pad } from "@/shared/dates";
import type { SeekerWorkspace } from "@/modules/youzi/assistants/seekerApi";
import { atlasHandlers } from "./atlasMock";
import { bm, bookmarkHandlers } from "./bookmarksMock";
import { ar, articleHandlers } from "./articlesMock";
import { youziArticlesHandlers } from "./youziArticlesMock";
import { seekerMock } from "./seekerMock";
import { initYouzi, pky, youziHandlers } from "./youziMock";
import { pChatSearch } from "./youziScheduleMock";
import { pSeed } from "./youziTalkMock";
import { pMemo } from "./youziMemoMock";
// the modules below make their sample data as they load, in this order (it fixes the ids)
import { type Row, itemsUsing, newId, now, kindId, colls, kinds, type Args, settings, notifyTimes, undoable, addKind, collection, mockToday, isoWeekday, pTrial, initUndo, setKinds, undoHandlers } from "./mockCore";
import { courses, lessons, drawingHandlers, setDrawing, addLesson, addCourse } from "./drawingMock";
import { tpls, tripRows, tripItems, pItemHandlers, tplItems, tripOut, setPacking, packingHandlers } from "./packingMock";
import { tGroups, tGoals, tTasks, tLogs, todoHandlers, tTaskOut, setTodo } from "./todoMock";
import { fin, finHandlers, assetsOut, setFin } from "./financeMock";
import { jb, jobHandlers, jobOut, jStatus, jStatusNamed, jSorted, jDefaultSteps, setJobs } from "./jobsMock";
import { aLinks, attachmentHandlers, setALinks } from "./attachmentsMock";
import { nt, noteHandlers, setNotes, links } from "./notesMock";
import { vt, type VRow, type VCat, vaultHandlers } from "./vaultMock";
import { dayHandlers, dy, dayOut, daysList, setDays } from "./daysMock";
import { cm, type CField, customHandlers, cCourseOut, cKey, setCustom } from "./customMock";
import { homeMock, calendarMock, dockLiveMock, similarMock, searchAllMock } from "./homeMock";
import { siteHandlers, workHandlers, siteAssistHandlers, pageHandlers } from "./siteMock";
import { canvasHandlers } from "./canvasMock";
import { captureHandlers } from "./captureMock";
import { nativeHandlers } from "./nativeMock";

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

// Undo snapshots (mockCore.ts keeps the stack): the module tables as one string; Maps (念念不忘's tag pins and icons) survive the round trip
const keepMaps = (_: string, v: unknown) => (v instanceof Map ? { __map: [...v] } : v);
const readMaps = (_: string, v: unknown) => (v && typeof v === "object" && "__map" in v ? new Map((v as { __map: [unknown, unknown][] }).__map) : v);
const snapState = () =>
  JSON.stringify({ tGroups, tGoals, tTasks, tLogs, fin, jb, nt, dy, cm, aLinks, seeker: seekerMock.workspace, rater: seekerMock.rater, practice: seekerMock.practice, interviews: seekerMock.interviews, vItems: vt.items, vCats: vt.cats, courses, lessons, tpls, tripRows, tplItems, tripItems, books: colls.books?.rows(), films: colls.films?.rows(), games: colls.games?.rows(), bookmarks: bm.rows, articles: { rows: ar.rows, meta: ar.meta, next: ar.next } }, keepMaps);
const loadState = (s: string) => {
  const v = JSON.parse(s, readMaps);
  setTodo(v);
  setFin(v.fin);
  setJobs(v.jb);
  setNotes(v.nt);
  setALinks(v.aLinks);
  setDays(v.dy);
  setCustom(v.cm);
  setDrawing(v.courses, v.lessons);
  setPacking(v);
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
  ({ seeker, rater, practice, interviews, vItems, vCats, books, films, games, bookmarks, articles } = v);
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
initUndo(snapState, loadState);
let bearMoved = false;
/** Each 导入账单 pick in the mock is another file. */
let finPicks = 0;
// the other file pickers' turns (plugin:dialog|open)
let pPickCount = 0;
let p2Picks = 0;

// ---- 柚子 (youziMock.ts): what it reads and writes of the data above ----
const youziDeps = {
  id: newId,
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

// ---- 柚子链接 and 玩物有志 ----
const withRuns = (r: Row) => {
  const replays = (r.replays as unknown[]) ?? [];
  return { ...r, runs: (r.status === "done" || r.finishedYear || replays.length ? 1 : 0) + replays.length };
};
const withBack = (x: unknown) => (x && typeof x === "object" && "backlinks" in x && "id" in x ? { ...x, backlinks: links().backlinks("articles", (x as { id: number }).id) } : x);
const GAME_FIELD: Record<string, string> = { 类型: "类型", 平台: "平台", 国家: "国家", 状态: "状态", 完成: "完成时间", 完成年份: "完成时间", 备注: "备注" };
const gameTarget = (f: CField) => (f.type === "rating" ? "尝尝咸淡" : (GAME_FIELD[f.name] ?? "备注"));

export const handlers: Record<string, (a: Args) => unknown> = {
  ...captureHandlers,
  ...nativeHandlers(() => handlers),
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
    nativeEditor: new URLSearchParams(location.search).has("native"),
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
  ...undoHandlers,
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
    setKinds(kinds.filter((k) => k.id !== a.id));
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

  ...drawingHandlers,
  ...packingHandlers,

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
    setDrawing([], []);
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
