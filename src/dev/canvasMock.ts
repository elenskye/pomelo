// 有板有眼 (canvas.rs): a pretend bench; the frame points at 127.0.0.1:4321, where a real `dw serve` shows if one runs
import type { Args } from "./mockCore";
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
export const canvasHandlers: Record<string, (a: Args) => unknown> = {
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

