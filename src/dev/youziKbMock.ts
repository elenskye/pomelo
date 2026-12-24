// 柚子's 知识库 in the browser mock (Rust knowledge.rs).
// ---- 知识库 (knowledge.rs): libraries of folders (made-up files) and saved pages; a build takes ~2.5 s ----
import { pky, pArt, ipc, pOnCloud, type Args } from "./youziMock";
/** `words`: an image's, until 本机识别 has read them into `text` ("" = none). */
type PKbDoc = { path: string; text: string; error?: string; image?: boolean; words?: string };
type PKbSource = { id: number; libraryId: number; kind: "folder" | "web" | "file"; name?: string | null; path: string | null; artifactId: number | null; cloud: boolean; docs: PKbDoc[]; buildUntil: number | null; ocr?: { from: number; stoppedAt: number | null } };
/** 本机识别 (scans.rs): after a build the scans and images wait for Vision (1.5 s), then 12 pages at 1.5 s; 停下 freezes it. */
const P_OCR = { prepare: 1500, page: 1500, pages: 12 };
const pKbOcr = (src: PKbSource) => {
  const scans = src.docs.filter((d) => d.error === P_SCANNED);
  const images = src.docs.filter((d) => d.words !== undefined);
  if (!pKbBuilt(src) || !(scans.length + images.length)) return null;
  src.ocr ??= { from: Math.max(src.buildUntil!, Date.now()), stoppedAt: null };
  const t = (src.ocr.stoppedAt ?? Date.now()) - src.ocr.from;
  const page = Math.max(0, Math.floor((t - P_OCR.prepare) / P_OCR.page));
  if (page >= P_OCR.pages) {
    for (const d of images) Object.assign(d, { text: d.words, words: undefined });
    for (const d of scans) Object.assign(d, { error: undefined, text: "（本机识别）超市收据：牛奶 12.5 元，面包 8 元，合计 20.5 元。" });
    return null;
  }
  return { path: [...scans, ...images][0].path, page, total: P_OCR.pages, preparing: t < P_OCR.prepare, paused: src.ocr.stoppedAt != null, waiting: scans.length + images.length };
};
const P_SCANNED = "PDF 没有可提取的文字，可能是扫描版；请先转换成带文字的 PDF";
export const P_KB_FILES: PKbDoc[] = [
  { path: "租房/看房记录.md", text: "看了三套房：采光最好的是朝南那套，押一付三，月租 4500，通勤 35 分钟。" },
  { path: "租房/合同要点.docx", text: "合同要写清押金怎么退、维修谁负责、提前退租的违约金。" },
  { path: "周报/2026-10 第二周.md", text: "这周把知识库的方案定了：库分文件夹和网页，只重算变了的文件。" },
  { path: "读书/百年孤独.pdf", text: "马孔多的故事，布恩迪亚家族七代人。" },
  { path: "扫描件.pdf", text: "", error: P_SCANNED },
  { path: "坏掉的.docx", text: "", error: "文件读不了：不是有效的 Word 文件" },
  { path: "会议/租房分工.srt", text: "先说分工：小柚去看房，周五前把合同发出来。" },
  { path: "照片/白板.png", text: "", image: true, words: "下周三件事：看房、签合同、搬家。" },
  { path: "照片/收据.tiff", text: "", image: true, words: "收据：押金 4500 元。" },
  { path: "照片/公园.avif", text: "", image: true, words: "" },
  { path: "图/搬家流程.svg", text: "打包 → 约车 → 交钥匙", image: true },
];
export const pkb = {
  /** The Inbox (knowledge.rs) is always there, always first */
  libraries: [{ id: 9900, name: "Inbox", sortOrder: -1, inbox: true }] as { id: number; name: string; sortOrder: number; inbox?: boolean }[],
  sources: [] as PKbSource[],
  own: new Map<string, number[]>(),
};
export const pKbOwn = (id: number) => (pkb.own.get(`s${id}`) ?? []).filter((l) => pkb.libraries.some((x) => x.id === l));
export const pKbLibs = () => [...pkb.libraries].sort((a, b) => Number(!!b.inbox) - Number(!!a.inbox) || a.sortOrder - b.sortOrder || a.id - b.id);
const pKbInbox = () => pkb.libraries.find((l) => l.inbox)!;
export const pKbName = (src: PKbSource) => (src.kind === "folder" ? (src.path ?? "").split("/").pop()! : src.name || (pky.artifacts.find((a) => a.id === src.artifactId)?.name ?? "网页"));
/** knowledge.rs `add_file`: a copy of an attachment into the Inbox (a page stays a page). */
const pKbFileAdd = (artifactId: number, quiet: boolean) => {
  const inbox = pKbInbox().id;
  const dup = pkb.sources.find((x) => x.libraryId === inbox && x.artifactId === artifactId);
  if (dup) {
    if (quiet) return dup.id;
    throw "Inbox 里已经有它了";
  }
  const art = pArt(artifactId);
  const src: PKbSource = { id: ipc.id(), libraryId: inbox, kind: art.url ? "web" : "file", path: null, artifactId: art.id, cloud: true, docs: [art.format === "图片" ? { path: "", text: "", image: true, words: art.name.includes("空白") ? "" : `${art.name}：押金 4500 元。` } : { path: "", text: art.segments.join("\n\n") }], buildUntil: null };
  pKbBuild(src);
  pkb.sources.push(src);
  return src.id;
};
/** knowledge.rs `inbox_attach`: what was sent in the main conversation, a 临时 one or a 子对话 not 私密. */
export const pKbAttach = (sessionId: number, artifacts: number[]) => {
  const s = pky.sessions.find((x) => x.id === sessionId);
  if (!s || !(s.kind === "main" || s.kind === "temp" || (s.kind === "side" && !s.private))) return;
  for (const a of artifacts) if (pky.artifacts.some((x) => x.id === a && !x.deleted)) pKbFileAdd(a, true);
};
export const pKbBuilt = (src: PKbSource) => src.buildUntil != null && Date.now() >= src.buildUntil;
export const pKbView = (src: PKbSource) => {
  const ocr = pKbOcr(src);
  const art = pky.artifacts.find((a) => a.id === src.artifactId);
  const ok = src.docs.filter((d) => !d.error && !d.image);
  const building = src.buildUntil != null && Date.now() < src.buildUntil;
  const done = building ? Math.floor((ok.length * (2500 - (src.buildUntil! - Date.now()))) / 2500) : pKbBuilt(src) ? ok.length : 0;
  return {
    id: src.id, libraryId: src.libraryId, kind: src.kind, name: pKbName(src), path: src.path, url: art?.url ?? null, artifactId: src.artifactId, deleted: !!art?.deleted, cloud: src.cloud,
    files: src.docs.filter((d) => !d.image && !(pKbBuilt(src) && d.error === P_SCANNED)).length, images: src.docs.filter((d) => d.image).length, scans: pKbBuilt(src) ? src.docs.filter((d) => d.error === P_SCANNED).length : 0, blank: src.docs.filter((d) => d.image && !d.text && d.words === undefined).length, ready: done, pending: building || pKbBuilt(src) ? 0 : ok.length, failed: pKbBuilt(src) ? src.docs.filter((d) => d.error && d.error !== P_SCANNED).map((d) => ({ path: d.path, error: d.error! })) : [],
    building, missing: !!art?.deleted, truncated: false,
    waiting: ocr?.waiting ?? 0, recognizing: ocr && !ocr.paused ? { path: ocr.path, page: ocr.page, total: ocr.total } : null, preparing: !!ocr?.preparing && !ocr.paused, paused: !!ocr?.paused,
  };
};
const pKbBuild = (src: PKbSource) => (src.buildUntil = Date.now() + 2500);
/** What a question searches (knowledge.rs scope): own > all; a cloud model skips what isn't allowed. */
export const pKbScope = (sessionId: number | null, draft: { on: boolean; libraries: number[] } | null) => {
  const sess = sessionId != null ? pky.sessions.find((x) => x.id === sessionId) : null;
  const on = sess ? !!sess.knowledge : !!draft?.on;
  if (!on) return null;
  let ids = sess ? pKbOwn(sess.id) : (draft?.libraries ?? []).filter((l) => pkb.libraries.some((x) => x.id === l));
  // A conversation always has the Inbox too; a 子对话 nothing it didn't choose besides
  if (sess && ["main", "temp", "side"].includes(sess.kind) && ids.length) ids = [...ids, pKbInbox().id];
  const libs = pKbLibs().filter((l) => !ids.length || ids.includes(l.id));
  if (!libs.length) return null;
  const cloud = pOnCloud();
  const all = pkb.sources.filter((x) => libs.some((l) => l.id === x.libraryId));
  return { libraries: libs.map((l) => l.name), sources: all.filter((x) => !cloud || x.cloud), skipped: all.filter((x) => cloud && !x.cloud).map(pKbName), names: new Map(libs.map((l) => [l.id, l.name])) };
};

export const kbHandlers: Record<string, (a: Args) => unknown> = {
  youzi_kb_overview: () => ({ libraries: pKbLibs().map((l) => ({ id: l.id, name: l.name, inbox: !!l.inbox, sources: pkb.sources.filter((x) => x.libraryId === l.id).map(pKbView) })), error: null }),
  youzi_kb_library_create: (a) => {
    const name = String(a.name).trim();
    if (!name) throw "请填写库的名称";
    if (pkb.libraries.some((l) => l.name === name)) throw `已经有叫「${name}」的库了`;
    const id = ipc.id();
    pkb.libraries.push({ id, name: name.slice(0, 30), sortOrder: Math.max(-1, ...pkb.libraries.map((l) => l.sortOrder)) + 1 });
    return id;
  },
  youzi_kb_library_rename: (a) => {
    const name = String(a.name).trim();
    if (!name) throw "请填写库的名称";
    if (pkb.libraries.some((l) => l.name === name && l.id !== a.id)) throw `已经有叫「${name}」的库了`;
    const l = pkb.libraries.find((x) => x.id === a.id)!;
    if (l.inbox) throw "Inbox 不能改名";
    l.name = name.slice(0, 30);
    return null;
  },
  youzi_kb_library_delete: (a) => {
    if (pkb.libraries.find((x) => x.id === a.id)?.inbox) throw "Inbox 不能删";
    pkb.libraries = pkb.libraries.filter((l) => l.id !== a.id);
    pkb.sources = pkb.sources.filter((x) => x.libraryId !== a.id);
    return null;
  },
  youzi_kb_libraries_reorder: (a) => ((a.ids as number[]).filter((id) => !pkb.libraries.find((l) => l.id === id)?.inbox).forEach((id, i) => (pkb.libraries.find((l) => l.id === id)!.sortOrder = i)), null),
  youzi_kb_file_add: (a) => pKbFileAdd(a.artifactId as number, false),
  youzi_kb_source_rename: (a) => {
    const src = pkb.sources.find((x) => x.id === a.id);
    if (!src) throw "这个文件夹或网页已经不在知识库里了";
    if (src.kind === "folder") throw "文件夹不能改名";
    const n = String(a.name).split(/\s+/).filter(Boolean).join(" ");
    if ([...n].length > 80) throw "名字最多 80 个字";
    src.name = n || null;
    return null;
  },
  youzi_kb_folder_add: (a) => {
    if (pkb.libraries.find((l) => l.id === a.libraryId)?.inbox) throw "Inbox 里只放文件和网页";
    const path = String(a.path);
    for (const x of pkb.sources.filter((y) => y.libraryId === a.libraryId && y.path)) {
      if (x.path === path) throw "这个库里已经有这个文件夹了";
      if (path.startsWith(`${x.path}/`) || x.path!.startsWith(`${path}/`)) throw `和库里的「${pKbName(x)}」重叠了：一个在另一个里面`;
    }
    const src: PKbSource = { id: ipc.id(), libraryId: a.libraryId as number, kind: "folder", path, artifactId: null, cloud: true, docs: P_KB_FILES, buildUntil: null };
    pKbBuild(src);
    pkb.sources.push(src);
    return src.id;
  },
  youzi_kb_web_add: (a) => {
    if (pkb.sources.some((x) => x.libraryId === a.libraryId && x.artifactId === a.artifactId)) throw "这个库里已经有这个网页了";
    const art = pArt(a.artifactId as number);
    const src: PKbSource = { id: ipc.id(), libraryId: a.libraryId as number, kind: "web", path: null, artifactId: art.id, cloud: true, docs: [{ path: "", text: art.segments[0] }], buildUntil: null };
    pKbBuild(src);
    pkb.sources.push(src);
    return src.id;
  },
  youzi_kb_source_remove: (a) => ((pkb.sources = pkb.sources.filter((x) => x.id !== a.id)), null),
  youzi_kb_source_cloud: (a) => ((pkb.sources.find((x) => x.id === a.id)!.cloud = !!a.on), null),
  youzi_kb_source_rebuild: (a) => (pKbBuild(pkb.sources.find((x) => x.id === a.id)!), null),
  youzi_kb_scans_pause: (a) => {
    const src = pkb.sources.find((x) => x.id === a.id);
    if (src?.ocr && src.ocr.stoppedAt == null) src.ocr.stoppedAt = Date.now();
    return null;
  },
  youzi_kb_scans_resume: (a) => {
    const src = pkb.sources.find((x) => x.id === a.id);
    if (src?.ocr?.stoppedAt != null) Object.assign(src.ocr, { from: src.ocr.from + Date.now() - src.ocr.stoppedAt, stoppedAt: null });
    return null;
  },
  youzi_kb_scan: () => null,
  youzi_kb_open: () => null,
};
