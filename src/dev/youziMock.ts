// 柚子 in the browser mock (`?mock`): simulated models, cloud keys and 预设, the bill, conversations (main, 子对话,
// 临时), lookups, cards, skills, 知识库, Translator, Pub2MD, 定时任务, 今日简报, 委派 and the 记忆本 (Rust youzi/).
// What it reads and writes of the other modules' mock data comes from mockIpc.ts through `initYouzi`. This file: the shared
// state (stored copies, models, keys, 预设, the bill) and the command table; the rest by domain in youziTalkMock (conversations),
// youziMemoMock, youziDataMock (lookups, cards, 面板帮手), youziBookMock (技能, 手册), youziKbMock, youziAssistantsMock
// (Translator, Pub2MD) and youziScheduleMock (定时任务, 今日简报).
import { pad, toYmd } from "@/shared/dates";
import type { EditItem } from "@/modules/youzi/api";
import { seekerMock } from "./seekerMock";
import type { YouziDeps } from "./mockIpc";
import { pSchedules, pBuiltinSchedules, scheduleHandlers, pBrief } from "./youziScheduleMock";
import { type PQuery, type PCard, dataHandlers } from "./youziDataMock";
import { pTalk, pProfileCheck, pPromptMine, P_BRIEF_KEY, talkHandlers } from "./youziTalkMock";
import { pkb, kbHandlers } from "./youziKbMock";
import { assistantHandlers } from "./youziAssistantsMock";
import { type PSession, type PNode, pHandbook, pSkillsOut, pMySkills, pSwitch, pParseSkill, P_SKILLS } from "./youziBookMock";
import { memoHandlers } from "./youziMemoMock";

export type Args = Record<string, unknown>;
export let ipc: YouziDeps;
/** Called once by mockIpc.ts, after the other modules' mock data is made. */
export function initYouzi(d: YouziDeps) {
  ipc = d;
  pSchedules.push(...pBuiltinSchedules());
}

// ---- 柚子 (youzi): simulated models, cloud list + keys, sessions with a linear path, replies streamed over the
// Channel; the embedding / rerank services start and stop (0.6 s). `&youzi=ready` starts with a main conversation.
type PIssue = { kind: string; title: string; message: string; details: string | null; actions: { kind: string; key?: string }[] };
export type PMsg = { id: number; role: "user" | "assistant"; content: string; reasoning: string; reasoningMs: number | null; state: string; createdAt: string; model: string | null; error: string | null };
// ---- stored copies (files.rs) ----
type PFormat = "PDF" | "Markdown" | "文本" | "Word" | "PowerPoint" | "Excel" | "CSV" | "图片" | "录音" | "视频" | "网页";
export type PArtifact = { id: number; name: string; format: PFormat; pageCount: number | null; byteCount: number; deleted: boolean; path: string; segments: string[]; rowCount?: number | null; url?: string | null };
export type PUsed = { attachments: number[] };
export const pToday = () => toYmd(new Date());
/** A reply being written; model "cloud:<id>"; queued = waiting to retry a busy cloud service. */
export type PAsk = { id: number; runId: number; questions: { question: string; kind: string; options: string[] }[]; answers: { picked: string[]; other: string }[] | null; state: string };
export type PRunState = { asking?: boolean; id: number; session: number; kind: "reply"; model: string; msg: PMsg | null; timer: number; done: (state: string, error: string | null) => void; reading?: { current: number; total: number; label: string } | null; queued?: boolean };
type PCloud = { id: string; name: string; apiModel: string; service: string; contextWindow: number; maxOutputTokens: number; thinking: string; efforts: string[]; defaultEffort: string | null; price: { input: number; output: number; cacheRead: number } | null };
type PProfile = { id: string; name: string; model: string; thinking: boolean; effort: string | null; maxInput: number | null; maxOutput: number | null; note: string };
/** API 接口 (cloud.rs `Service::ALL`): code, name. */
const P_SERVICES = [["anthropic", "Anthropic"], ["openAI", "OpenAI"], ["google", "Gemini"], ["meta", "Meta"], ["aliyun", "Aliyun"], ["deepSeek", "DeepSeek"]] as const;
const P_YUAN = ["aliyun", "deepSeek"];
export const pky = {
  /** The manifest can't be read (runtime.rs `Issue::catalog`); none in the mock. */
  catalogIssue: null as PIssue | null,
  svc: {
    embedding: { state: "stopped" as "stopped" | "starting" | "running", working: false, ours: false, model: "qwen3-embedding-0.6b" },
    rerank: { state: "stopped" as "stopped" | "starting" | "running", working: false, ours: false, model: "jina-reranker-v3.5" },
  },
  /** 柚子现在选的 (profiles.rs): "profile:<id>". */
  selection: "profile:flash-max",
  /** 手册 → 预设: the models: the recommended ones (cloud.rs `defaults`). */
  cloud: [
    { id: "deepseek-flash", name: "DeepSeek V4.1 Flash 1017", apiModel: "deepseek-flash", service: "deepSeek", contextWindow: 1048576, maxOutputTokens: 393216, thinking: "switch", efforts: ["low", "high", "max"], defaultEffort: null, price: { input: 1, output: 4, cacheRead: 0.02 } },
    { id: "gpt-6.1-terra", name: "GPT-6.1 Terra", apiModel: "gpt-6.1-terra", service: "openAI", contextWindow: 1050000, maxOutputTokens: 128000, thinking: "switch", efforts: ["low", "medium", "high", "xhigh", "max"], defaultEffort: null, price: { input: 1, output: 5, cacheRead: 0.05 } },
    { id: "muse-ember-1.0", name: "Muse Ember", apiModel: "muse-ember-1.0", service: "meta", contextWindow: 1048576, maxOutputTokens: 524288, thinking: "always", efforts: ["minimal", "low", "medium", "high", "xhigh", "max"], defaultEffort: null, price: { input: 0.1, output: 0.5, cacheRead: 0.004 } },
    { id: "claude-sonnet-5-5", name: "Claude Sonnet 5.5", apiModel: "claude-sonnet-5-5", service: "anthropic", contextWindow: 1000000, maxOutputTokens: 128000, thinking: "switch", efforts: ["low", "medium", "high", "xhigh", "max"], defaultEffort: null, price: { input: 2, output: 10, cacheRead: 0.1 } },
    { id: "claude-opus-5-5", name: "Claude Opus 5.5", apiModel: "claude-opus-5-5", service: "anthropic", contextWindow: 1000000, maxOutputTokens: 128000, thinking: "always", efforts: ["low", "medium", "high", "xhigh", "max"], defaultEffort: null, price: { input: 4, output: 20, cacheRead: 0.2 } },
  ] as PCloud[],
  /** The 预设 (profiles.rs `defaults`). */
  profiles: [
    { id: "flash-max", name: "Flash Max", model: "cloud:deepseek-flash", thinking: true, effort: "max", maxInput: null, maxOutput: null, note: "日常主力，便宜、能看图。大部分功能先用它，它写得够好就说明这个功能好用。" },
    { id: "sonnet-write", name: "Sonnet 写作", model: "cloud:claude-sonnet-5-5", thinking: true, effort: "high", maxInput: null, maxOutput: null, note: "写作要求高的地方：润色、续写、简历、年度总结。" },
    { id: "opus-write", name: "Opus 写作", model: "cloud:claude-opus-5-5", thinking: true, effort: "high", maxInput: null, maxOutput: null, note: "写作、排版设计、去 AI 味最好的，价格是 Sonnet 的两倍。" },
    { id: "terra", name: "Terra", model: "cloud:gpt-6.1-terra", thinking: true, effort: "medium", maxInput: 272000, maxOutput: null, note: "性价比高、很稳；272K 以内不涨价。" },
    { id: "ember", name: "Ember", model: "cloud:muse-ember-1.0", thinking: true, effort: null, maxInput: 180000, maxOutput: null, note: "便宜、快、能看图，适合文件分类、改名、看图归档；180K 就压缩（200K 以上涨价）。" },
    { id: "flash-quick", name: "Flash 快答", model: "cloud:deepseek-flash", thinking: false, effort: null, maxInput: null, maxOutput: null, note: "不思考，快：翻译、速记这类短活。" },
  ] as PProfile[],
  /** A dev build runs on the mock services: a pretend key for each interface (cloud.rs `KeyStore::pretend`). */
  keys: new Set<string>(["anthropic", "openAI", "google", "meta", "aliyun", "deepSeek"]),
  sessions: [] as PSession[],
  /** Replies: the 记忆本 memos their run was given (a main-conversation reply's recall; what the page sends with 发送 / 改 / 重写). */
  runMemories: new Map<number, { memoryId: number | null; content: string; notedOn: string }[]>(),
  manual: new Set<string>(),
  ui: new Map<string, unknown>(),
  /** Replies being written, one per conversation (chat.rs Runs). */
  runs: new Map<number, PRunState>(),
  asks: new Map<number, PAsk[]>(),
  askWait: new Map<number, { run: number; resume: (text: string) => void }>(),
  templates: [] as { id: number; title: string; category: string; body: string; pinnedAt: string | null; lastUsedAt: string | null }[],
  artifacts: [] as PArtifact[],
  used: new Map<number, PUsed>(),
  notes: new Map<number, { label: string; content: string }[]>(),
  /** 年度总结: Atlas's scenes folded under the letter (atlas.rs preview). */
  atlas: new Map<number, { label: string; content: string }>(),
  // ---- Lookups in Pomelo (data.rs) ----
  queries: new Map<number, PQuery[]>(),
  /** Replies: numbered sources (youzi/cite.rs). */
  sources: new Map<number, PSource[]>(),
  /** 技能: switches by skill; the skills each question asked for (by user message id). */
  skills: new Map<string, { enabled: boolean; auto: boolean }>(),
  contact: null as string | null,
  asked: new Map<number, string[]>(),
  /** Replies: proposal cards (youzi/act.rs), by message id (= the card's runId here). */
  cards: new Map<number, PCard>(),
  /** 改文件 (work.rs): a question's file, a reply's proposed changes (by message id). */
  editFiles: new Map<number, { path: string; name: string }>(),
  /** 改文件's cards (work.rs): `direct` written at the reply's end, `held` waits for a click; `conflict`: 撤销 finds the file changed since (a sample). */
  edits: new Map<number, { runId: number; path: string; name: string; kind: string; total: number; state: string; error: string | null; items: EditItem[]; direct: boolean; held: string | null; undoable: boolean; conflict?: boolean; refused?: boolean }>(),
  /** Folders a new file may go into without asking (fileundo.rs `work.folders`). */
  folders: new Set<string>(),
  dataCloud: new Map<string, boolean>(),
  /** question → the page it went with (the 小窗) */
  pages: new Map<number, PQuery>(),
  // ---- space (storage.rs) ----
  strays: [{ name: "a3f9c2-导入失败留下的.pdf", bytes: 245000 }],
};
const pOldEmpty = (s: PSession) => !s.nodes.length && Date.now() - Date.parse(s.updatedAt) > 30 * 86400000;
export const pInfo = (a: PArtifact) => ({ id: a.id, name: a.name, format: a.format, pageCount: a.pageCount, byteCount: a.byteCount, deleted: a.deleted, rowCount: a.rowCount ?? null, url: a.url ?? null });
/** files.rs format by extension (office.rs kinds). */
export const pFormatOf = (ext: string): PFormat | null =>
  ({ pdf: "PDF", md: "Markdown", markdown: "Markdown", txt: "文本", text: "文本", docx: "Word", doc: "Word", pptx: "PowerPoint", xlsx: "Excel", xlsm: "Excel", xls: "Excel", ods: "Excel", csv: "CSV", png: "图片", jpg: "图片", jpeg: "图片", gif: "图片", webp: "图片", heic: "图片", heif: "图片", avif: "图片", tif: "图片", tiff: "图片", bmp: "图片", svg: "图片", srt: "文本", vtt: "文本", m4a: "录音", m4b: "录音", amr: "录音", aifc: "录音", mp3: "录音", wav: "录音", aac: "录音", aif: "录音", aiff: "录音", caf: "录音", flac: "录音", mp4: "视频", mov: "视频", m4v: "视频" })[ext] as PFormat | undefined ?? null;
export const pArt = (id: number) => {
  const a = pky.artifacts.find((x) => x.id === id);
  if (!a || a.deleted) throw "附件不存在了，请重新选择";
  return a;
};
export const pMessageFiles = (m: PNode) => {
  const u = pky.used.get(m.id);
  if (!u) return [];
  return u.attachments.map((id) => pInfo(pky.artifacts.find((a) => a.id === id)!));
};
/** What a question sends: attachments of earlier questions and its own. */
export const pMaterial = (_s: PSession, chain: PNode[], used: PUsed) => {
  const ids: number[] = [];
  for (const m of chain) if (m.role === "user") for (const id of pky.used.get(m.id)?.attachments ?? []) if (!ids.includes(id)) ids.push(id);
  for (const id of used.attachments) if (!ids.includes(id)) ids.push(id);
  const arts = ids.map((id) => pky.artifacts.find((a) => a.id === id)!).filter((a) => a && !a.deleted);
  return arts.flatMap((a) => a.segments.map((seg, i) => ({ label: `${a.name} · ${a.format === "PDF" ? `第 ${i + 1} 页` : `第 ${i + 1} 段`}`, content: seg })));
};
/** catalog.rs `preview`: the manifest's services. */
const pSvcModels = {
  embedding: [
    { key: "qwen3-embedding-0.6b", id: "Qwen/Qwen3-Embedding-0.6B", name: "Qwen3-Embedding-0.6B", title: "Qwen3-Embedding-0.6B", note: "模拟清单", quant: "BF16", context: 8192, dimension: 1024 },
    { key: "harrier-oss-v1-0.6b", id: "microsoft/harrier-oss-v1-0.6b", name: "Harrier OSS v1 0.6B", title: "harrier-oss-v1-0.6b", note: "模拟清单", quant: "BF16", context: 8192, dimension: 1024 },
  ],
  rerank: [{ key: "jina-reranker-v3.5", id: "jinaai/jina-reranker-v3.5", name: "jina-reranker-v3.5", title: "jina-reranker-v3.5", note: "模拟清单", quant: "BF16", context: 12288, candidates: 50 }],
};
const pSvcStatus = (svc: "embedding" | "rerank") => {
  const { model, ...s } = pky.svc[svc];
  const models = pSvcModels[svc];
  return { ...s, text: s.working ? "正在处理…" : { stopped: "未运行", starting: "正在启动…", running: "已就绪" }[s.state], issue: null, model: models.find((m) => m.key === model) ?? models[0], models };
};
// ---- 预设 (profiles.rs) and the monthly bill (bill.rs) ----
/** 柚子现在选的 (a deleted one: the first). */
export const pSelected = (): PProfile | undefined => pky.profiles.find((x) => `profile:${x.id}` === pky.selection) ?? pky.profiles[0];
/** `Youzi::profile`: profile:<id>; none, another code or a deleted one → 柚子现在选的. */
export const pProfileOf = (code?: string | null): PProfile | undefined => (code?.startsWith("profile:") ? pky.profiles.find((x) => `profile:${x.id}` === code) : undefined) ?? pSelected();
export const pCloudOf = (x?: PProfile) => (x?.model.startsWith("cloud:") ? pky.cloud.find((m) => `cloud:${m.id}` === x.model) : undefined);
/** The profile a choice names is a cloud one (none: 柚子现在选的). */
export const pOnCloud = (code?: string | null) => !!pProfileOf(code)?.model.startsWith("cloud:");
export const P_NO_PROFILE = "还没有模型预设，请在「柚子 → 手册 → 预设」里建一个。";
seekerMock.profileIsCloud = (code) => pOnCloud(code);
/** `Youzi::route_of`: where work for a choice goes; the shown name is the profile's, 思考 is the profile's. */
export const pRoute = (code?: string | null) => {
  const prof = pProfileOf(code);
  if (!prof) throw P_NO_PROFILE;
  if (prof.model.startsWith("cloud:")) {
    const m = pCloudOf(prof);
    if (!m) throw "这个预设用的模型已经被删除了，请在「柚子 → 手册 → 预设」里改一下。";
    if (!pky.keys.has(m.service)) throw `还没有保存 ${P_SERVICES.find(([c]) => c === m.service)?.[1] ?? m.service} 的 API Key（设置 → API）。`;
    return { modelName: prof.name, ability: m.thinking, on: prof.thinking, model: `cloud:${m.id}`, profile: prof };
  }
  throw "这个预设用的模型已经被删除了，请在「柚子 → 手册 → 预设」里改一下。";
};
/** profiles.rs `fitted`: a profile fitted to its model, or what's wrong. */
const pFitProfile = (input: PProfile): PProfile => {
  const x = { ...input, name: String(input.name ?? "").trim(), note: String(input.note ?? "").trim() };
  if (!x.name || [...x.name].length > 40 || [...x.name].some((c) => c < " ")) throw "预设名要写，最多 40 个字。";
  if ([...x.note].length > 500) throw "预设说明最多 500 个字。";
  const cloud = x.model?.startsWith("cloud:") ? pky.cloud.find((m) => `cloud:${m.id}` === x.model) : undefined;
  const fits = cloud ? { think: cloud.thinking, efforts: cloud.efforts, window: cloud.contextWindow, maxOutput: cloud.maxOutputTokens } : null;
  if (!fits) throw "选一个模型。";
  x.thinking = fits.think === "never" ? false : fits.think === "always" ? true : !!x.thinking;
  const e = x.effort?.trim().toLowerCase() ?? null;
  x.effort = e && x.thinking && fits.efforts.includes(e) ? e : null;
  const k = (n: number) => (n % 1000 === 0 ? `${n / 1000}K` : String(n));
  if (x.maxInput != null && !(x.maxInput >= 4096 && x.maxInput <= fits.window)) throw `最大输入要在 4096 到这个模型的上限 ${k(fits.window)} 之间。`;
  const window = x.maxInput ?? fits.window;
  if (x.maxOutput != null && (!(x.maxOutput >= 256 && x.maxOutput <= fits.maxOutput) || x.maxOutput >= window)) throw `最大输出要在 256 到这个模型的上限 ${k(Math.min(fits.maxOutput, window - 1))} 之间，并且小于最大输入。`;
  return x;
};
type PBillEntry = { at: string; service: string; model: string; profile: string; prompt: number; completion: number; cached: number; currency: "USD" | "CNY"; cost: number | null; usd: number };
const pBill = { fx: 6.7, limit: null as number | null, entries: [] as PBillEntry[] };
export const P_OVER = "本月云端花费已经到了月度限额，这次没有发送。可以在「柚子 → 手册 → 预设」调高限额，或者等到下个月。";
/** Beijing's weekday 9–12 and 14–18 (DeepSeek's peak, bill.rs `peak`). */
const pPeak = (ms: number) => {
  const local = ms + 8 * 3600000;
  const weekday = (((Math.floor(local / 86400000) + 3) % 7) + 7) % 7;
  const hour = Math.floor((((local % 86400000) + 86400000) % 86400000) / 3600000);
  return weekday < 5 && ((hour >= 9 && hour < 12) || (hour >= 14 && hour < 18));
};
const pStamp = (d: Date) => `${toYmd(d)} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
/** bill.rs `record`: what a call cost, in its currency and in USD. */
export const pBillAdd = (m: PCloud, profile: string, prompt: number, completion: number, cached: number, at: Date) => {
  const p = m.price;
  const native = p ? (((Math.max(0, prompt - cached) * p.input + cached * p.cacheRead + completion * p.output) / 1e6) * (m.service === "deepSeek" && pPeak(at.getTime()) ? 2 : 1)) : null;
  const yuan = P_YUAN.includes(m.service);
  pBill.entries.push({ at: pStamp(at), service: m.service, model: m.name, profile, prompt, completion, cached, currency: yuan ? "CNY" : "USD", cost: native, usd: native == null ? 0 : yuan ? native / pBill.fx : native });
};
const pBillLevel = (usd: number, limit: number | null) => (limit != null && usd >= limit ? "over" : limit != null && usd >= limit * 0.8 ? "near" : "ok");
const pMonthNow = () => toYmd(new Date()).slice(0, 7);
const pBillUsd = (month: string) => pBill.entries.filter((e) => e.at.startsWith(month)).reduce((n, e) => n + e.usd, 0);
export const pBillGauge = () => {
  const month = pMonthNow();
  const usd = pBillUsd(month);
  return { month, usd, limit: pBill.limit, level: pBillLevel(usd, pBill.limit) };
};
/** bill.rs `summary`. */
const pBillSummary = (month: string) => {
  const rows = pBill.entries.filter((e) => e.at.startsWith(month));
  const lines = (by: (e: PBillEntry) => string) => {
    const groups = new Map<string, PBillEntry[]>();
    for (const e of rows) groups.set(`${by(e)}\u0000${e.service}`, [...(groups.get(`${by(e)}\u0000${e.service}`) ?? []), e]);
    return [...groups.entries()]
      .map(([k, es]) => ({ name: k.split("\u0000")[0], service: es[0].service, usd: es.reduce((n, e) => n + e.usd, 0), yuan: es.some((e) => e.currency === "CNY") ? es.filter((e) => e.currency === "CNY").reduce((n, e) => n + (e.cost ?? 0), 0) : null, calls: es.length, prompt: es.reduce((n, e) => n + e.prompt, 0), completion: es.reduce((n, e) => n + e.completion, 0), cached: es.reduce((n, e) => n + e.cached, 0), unpriced: es.filter((e) => e.cost == null).length }))
      .sort((a, b) => b.usd - a.usd || b.calls - a.calls);
  };
  const models = lines((e) => e.model);
  const sum = (es: PBillEntry[]) => es.reduce((n, e) => n + e.usd, 0);
  const days = [...new Set(rows.map((e) => e.at.slice(0, 10)))].sort().map((d) => [d, sum(rows.filter((e) => e.at.startsWith(d)))] as [string, number]);
  const months = [...new Set(pBill.entries.map((e) => e.at.slice(0, 7)))].filter((m) => m <= month).sort().reverse().slice(0, 12).map((m) => [m, pBillUsd(m)] as [string, number]);
  const usd = models.reduce((n, l) => n + l.usd, 0);
  return { month, usd, limit: pBill.limit, fx: pBill.fx, level: pBillLevel(usd, pBill.limit), calls: rows.length, models, profiles: lines((e) => e.profile || e.model), days, months };
};
// a believable history: this month and the two before (Flash Max mostly); `?bill=near` / `?bill=over` set a limit at ~85% / past it
(() => {
  const today = new Date();
  const seed: [number, number, number, string, number, number, number][] = [
    [0, 1, 9, "flash-max", 42000, 3800, 30000], [0, 1, 21, "flash-max", 18000, 2100, 12000], [0, 2, 10, "sonnet-write", 6200, 1400, 0], [0, 3, 15, "flash-max", 120000, 9600, 96000],
    [0, 4, 20, "ember", 160000, 2400, 120000], [0, 5, 11, "flash-max", 36000, 4100, 24000], [0, 6, 22, "opus-write", 9000, 2600, 4000], [0, 8, 9, "flash-quick", 3000, 900, 0],
    [-1, 3, 10, "flash-max", 80000, 6000, 60000], [-1, 9, 14, "sonnet-write", 12000, 3000, 6000], [-1, 18, 21, "flash-max", 64000, 5200, 40000], [-1, 27, 9, "flash-max", 30000, 2500, 20000],
    [-2, 5, 10, "flash-max", 52000, 4400, 30000], [-2, 16, 15, "sonnet-write", 8000, 1800, 0], [-2, 28, 20, "flash-max", 44000, 3600, 28000],
  ];
  for (const [mo, day, hour, id, prompt, completion, cached] of seed) {
    const last = new Date(today.getFullYear(), today.getMonth() + mo + 1, 0).getDate();
    const d = new Date(today.getFullYear(), today.getMonth() + mo, mo === 0 ? Math.min(day, today.getDate()) : Math.min(day, last), hour, 17, 5);
    const prof = pky.profiles.find((x) => x.id === id)!;
    pBillAdd(pCloudOf(prof)!, prof.name, prompt, completion, cached, d);
  }
  const want = new URLSearchParams(location.search).get("bill");
  const usd = pBillUsd(pMonthNow());
  if (want === "near") pBill.limit = Math.ceil((usd / 0.85) * 100) / 100;
  if (want === "over") pBill.limit = Math.floor(usd * 0.9 * 100) / 100;
})();
const pStatus = () => ({
  mode: "mock",
  error: null,
  catalogIssue: pky.catalogIssue,
  embedding: pSvcStatus("embedding"),
  rerank: pSvcStatus("rerank"),
  selection: pSelected() ? `profile:${pSelected()!.id}` : "",
  cloud: pky.cloud,
  profiles: pky.profiles,
  keys: P_SERVICES.map(([service, name]) => ({ service, name, saved: pky.keys.has(service) })),
  bill: pBillGauge(),
  generating: pky.runs.size > 0,
  active: [...pky.runs.values()].map((r) => ({ run: r.id, session: r.session, kind: r.kind, model: r.model, reading: r.reading ?? null, queued: !!r.queued, asking: !!r.asking })),
  unseen: pTalk.unseen.size,
});
export const MOCK_REASONING = "用户想检查排版。先列出要覆盖的格式：标题、列表、引用、表格、代码，\n再放几处不该生效的输入，比如原始 HTML。";
export const MOCK_REPLY = "## 排版自检\n\n这是开发版的**模拟回复**，用来检查消息的显示；正式版才会连接真正的模型。\n这一行紧跟在上一行后面。\n\n### 列表\n\n1. 第一项：包含 `行内代码`\n2. 第二项，下面还有子项：\n   - 子项 A\n   - 子项 B，带一个[链接](https://example.com)\n3. 第三项\n\n> 引用段落：阅读旧消息时，界面不会被拉到底部。\n\n| 预设 | 接口 | 上下文 | 适合的任务 | 备注 |\n| --- | --- | --- | --- | --- |\n| Flash Max | DeepSeek | 1M | 中文写作、日常问答 | 会先思考再回答 |\n| Sonnet 写作 | Anthropic | 1M | 代码解释与长资料阅读 | 写作要求高的地方 |\n\n```rust\nfn greet(name: &str) -> String {\n    format!(\"你好，{name}\") // 这一行故意写得很长，用来检查长代码能否横向滚动而不撑破窗口\n}\n```\n\n行内公式 $E = mc^2$，金额 $5 和 $10 不是公式。独立公式：\n\n$$\\int_0^1 x^2\\,dx = \\frac{1}{3}$$\n\n这些应该原样显示：<b>不是粗体</b>。\n\n最后一段。";
export type Emit = (e: Record<string, unknown>) => void;
// ---- citations (youzi/cite.rs): passages, then search results, numbered ----
export type PSource = { n: number; kind: "record" | "passage" | "web"; module: string | null; recordKind: string | null; id: number | null; parent: number | null; day: string | null; artifactId: number | null; segment: number | null; title: string; detail: string | null; content: string; url?: string; kbSource?: number | null; kbPath?: string | null; pdfPage?: number; pdfLabel?: string; pdfRects?: [number, number, number, number][] };
export const youziHandlers: Record<string, (a: Args) => unknown> = {
  ...scheduleHandlers,
  // 面板帮手 (assist.rs `Helper`): 写 (unset: Sonnet 写作) and 填 (unset: 柚子现在选的)
  youzi_assist_models: () => ({ ...pBrief.assist }),
  youzi_assist_model_set: (a) => {
    const model = (a.model as string | null) || null;
    pProfileCheck(model);
    if (a.helper !== "write" && a.helper !== "fill") throw "不认识这个帮手";
    pBrief.assist[a.helper] = model;
    return { ...pBrief.assist };
  },
  youzi_prompt_save: (a) => {
    const key = a.key as string;
    const p = (pHandbook().prompts as { key: string; name: string; editable: boolean; default: string | null; slots: string[] }[]).find((x) => x.key === key);
    if (!p?.editable || p.default == null) throw "这段提示词不能改";
    const t = a.text == null ? null : String(a.text).trim();
    if (t === "") throw `「${p.name}」不能是空的`;
    const lost = t == null ? [] : p.slots.filter((x) => !t.includes(x));
    if (lost.length) throw `要留着 ${lost.join("、")}`;
    if (t == null || t === p.default.trim()) pPromptMine.delete(key);
    else pPromptMine.set(key, { content: t, base: p.default });
    if (key === "chat.persona") pTalk.persona = pPromptMine.get(key)?.content ?? null;
    if (key === P_BRIEF_KEY) pBrief.prompt = pPromptMine.get(key)?.content ?? null;
    return null;
  },
  youzi_prompt_keep: (a) => {
    const mine = pPromptMine.get(a.key as string);
    const p = (pHandbook().prompts as { key: string; default: string | null }[]).find((x) => x.key === a.key);
    if (mine && p?.default != null) mine.base = p.default;
    return null;
  },
  youzi_handbook: () => pHandbook(),
  youzi_info: () => ({ mode: "mock", dbPath: "/mock/Pomelo OS Dev/youzi.db", filesDir: "/mock/Pomelo OS Dev/youzi-files", schemaVersion: 6, error: null }),
  youzi_storage: () => {
    const files = pky.artifacts
      .filter((x) => !x.deleted)
      .map((x) => ({
        ...pInfo(x),
        bytes: x.byteCount,
        messages: [...pky.used.values()].filter((u) => u.attachments.includes(x.id)).length,
        knowledge: pkb.sources.filter((k) => k.artifactId === x.id).length,
      }))
      .sort((p, q) => q.bytes - p.bytes || p.id - q.id);
    const filesBytes = pky.artifacts.filter((x) => !x.deleted).reduce((n, x) => n + x.byteCount, 0) + pky.strays.reduce((n, x) => n + x.bytes, 0);
    return { dbBytes: 1200000 + pky.sessions.length * 4000, filesBytes, undoBytes: 86000, files, strays: pky.strays, emptySessions: pky.sessions.filter(pOldEmpty).length };
  },
  youzi_storage_delete_file: (a) => {
    if (pky.runs.size) throw "正在生成回复，等它写完再删。";
    const x = pArt(a.id as number);
    x.deleted = true;
  },
  youzi_storage_delete_stray: (a) => {
    pky.strays = pky.strays.filter((x) => x.name !== a.name);
  },
  youzi_storage_clean_empty: () => {
    const n = pky.sessions.filter(pOldEmpty).length;
    pky.sessions = pky.sessions.filter((x) => !pOldEmpty(x));
    return n;
  },
  youzi_status: () => pStatus(),
  // mod.rs `select`: profile:<id> becomes 柚子现在选的
  youzi_select: (a) => {
    const c = String(a.choice);
    if (!c.startsWith("profile:")) throw `不认识的预设：${c}`;
    if (!pky.profiles.some((x) => `profile:${x.id}` === c)) throw "这个预设已经被删除了";
    pky.selection = c;
    return null;
  },
  youzi_service_model: (a) => {
    const svc = a.service as "embedding" | "rerank";
    if (!pSvcModels[svc].some((m) => m.key === a.key)) throw `模型清单里没有 ${a.key}`;
    pky.svc[svc].model = String(a.key);
    return null;
  },
  youzi_service: (a) => {
    const s = pky.svc[a.service as "embedding" | "rerank"];
    s.working = true;
    setTimeout(() => ((s.working = false), (s.state = a.action === "start" ? "running" : "stopped"), (s.ours = a.action === "start")), 600);
    return null;
  },
  youzi_issue_action: () => {
    throw "模拟模式下没有这个文件";
  },
  youzi_issue_dismiss: (a) => (a.kind === "catalog" && (pky.catalogIssue = null), null),
  youzi_cloud_model_save: (a) => {
    const m = { thinking: "switch", efforts: [], defaultEffort: null, price: null, ...(a.model as Record<string, unknown>) } as unknown as PCloud;
    m.name = m.name.trim();
    m.apiModel = m.apiModel.trim();
    if (m.thinking === "never") m.efforts = [];
    if (m.price && ![m.price.input, m.price.output, m.price.cacheRead].every((v) => Number.isFinite(v) && v >= 0 && v <= 10000)) throw "定价写每百万 token 的价格（0 到 10000）。";
    if (!m.name || !m.apiModel || /\s/.test(m.apiModel) || m.contextWindow < 2048 || m.contextWindow > 4194304 || m.maxOutputTokens < 16 || m.maxOutputTokens > 1048576 || m.maxOutputTokens >= m.contextWindow) throw "请检查模型名称、接口模型名和令牌上限。";
    if (!m.id) m.id = `m-${Math.random().toString(16).slice(2, 14)}`;
    const i = pky.cloud.findIndex((x) => x.id === m.id);
    if (i >= 0) pky.cloud[i] = m;
    else pky.cloud.push(m);
    return m;
  },
  youzi_cloud_models_reorder: (a) => {
    const ids = a.ids as string[];
    if (ids.length !== pky.cloud.length || !ids.every((id) => pky.cloud.some((m) => m.id === id))) throw "云端模型列表已经变了，请重新拖一次";
    pky.cloud = ids.map((id) => pky.cloud.find((m) => m.id === id)!);
    return null;
  },
  youzi_cloud_model_delete: (a) => {
    if ([...pky.runs.values()].some((r) => r.model === `cloud:${a.id}`)) throw "这个模型正在写回复，等它写完再删除。";
    const users = pky.profiles.filter((x) => x.model === `cloud:${a.id}`).map((x) => x.name);
    if (users.length) throw `先删掉或改掉用它的预设：${users.join("、")}。`;
    pky.cloud = pky.cloud.filter((x) => x.id !== a.id);
    return null;
  },
  // 预设 (profiles.rs)
  youzi_profile_save: (a) => {
    const input = a.profile as PProfile;
    const saved = pFitProfile({ ...input, id: input.id || `p-${Math.random().toString(16).slice(2, 14)}` });
    if (pky.profiles.some((x) => x.id !== saved.id && x.name === saved.name)) throw `已经有叫「${saved.name}」的预设了。`;
    const i = pky.profiles.findIndex((x) => x.id === saved.id);
    if (i >= 0) pky.profiles[i] = saved;
    else pky.profiles.push(saved);
    return saved;
  },
  youzi_profile_delete: (a) => {
    if (pky.profiles.length <= 1 && pky.profiles.some((x) => x.id === a.id)) throw "至少要留一个预设。";
    pky.profiles = pky.profiles.filter((x) => x.id !== a.id);
    return null;
  },
  youzi_profiles_reorder: (a) => {
    const ids = a.ids as string[];
    if (ids.length !== pky.profiles.length || new Set(ids).size !== ids.length || !ids.every((id) => pky.profiles.some((x) => x.id === id))) throw "预设列表已经变了，请重新拖一次";
    pky.profiles = ids.map((id) => pky.profiles.find((x) => x.id === id)!);
    return null;
  },
  // 月度账单 (bill.rs)
  youzi_bill: (a) => {
    const month = (a.month as string | null) ?? null;
    if (month != null && (month.length !== 7 || month[4] !== "-")) throw "月份要写成 2026-12 这样";
    return pBillSummary(month ?? pMonthNow());
  },
  youzi_bill_set: (a) => {
    const limit = (a.limit as number | null) ?? null;
    const fx = a.fx as number;
    if (limit != null && (!Number.isFinite(limit) || limit <= 0 || limit > 1000000)) throw "月度限额写大于 0 的美元数（不限就留空）。";
    if (!Number.isFinite(fx) || fx < 0.1 || fx >= 100) throw "汇率写 1 美元换多少人民币（如 6.7）。";
    pBill.limit = limit;
    pBill.fx = fx;
    return pBillSummary(pMonthNow());
  },
  youzi_skills: () => pSkillsOut(),
  youzi_skill_set: (a) => {
    const my = pMySkills.find((m) => `my:${m.id}` === a.key);
    if (my) {
      my.enabled = (a.enabled as boolean | null) ?? my.enabled;
      my.auto = (a.auto as boolean | null) ?? my.auto;
      return pSkillsOut();
    }
    const cur = pSwitch(String(a.key));
    pky.skills.set(String(a.key), { enabled: (a.enabled as boolean | null) ?? cur.enabled, auto: (a.auto as boolean | null) ?? cur.auto });
    return pSkillsOut();
  },
  youzi_my_skill_save: (a) => {
    const md = String(a.skill);
    const { name } = pParseSkill(md);
    const id = a.id as number | null;
    if (P_SKILLS.some((s) => s.name === name) || pMySkills.some((m) => m.name === name && m.id !== id)) throw `已经有叫「${name}」的技能了`;
    const tools = (a.tools as string[]) ?? [];
    const cur = pMySkills.find((m) => m.id === id);
    if (cur) Object.assign(cur, { name, skill: md.trim(), tools });
    else pMySkills.push({ id: ipc.id(), name, skill: md.trim(), tools, enabled: true, auto: false });
    return `my:${cur?.id ?? pMySkills[pMySkills.length - 1].id}`;
  },
  youzi_my_skill_delete: (a) => {
    const i = pMySkills.findIndex((m) => m.id === a.id);
    if (i >= 0) pMySkills.splice(i, 1);
    return null;
  },
  youzi_skill_key_save: (a) => {
    if (!String(a.key).trim()) throw "API Key 为空或格式无效。";
    pky.keys.add(String(a.account));
    return pSkillsOut();
  },
  youzi_skill_key_remove: (a) => (pky.keys.delete(String(a.account)), pSkillsOut()),
  youzi_skill_contact_set: (a) => {
    const v = String(a.contact).trim();
    if (v && !(v.includes("@") || /^https?:\/\//.test(v))) throw "填一个邮箱或网址";
    pky.contact = v || null;
    return pSkillsOut();
  },
  youzi_cloud_key_save: (a) => {
    const k = String(a.key).trim();
    if (!k || /[^\x21-\x7e]/.test(k)) throw "API Key 为空或格式无效。";
    pky.keys.add(a.service as string);
    return null;
  },
  youzi_cloud_key_remove: (a) => (pky.keys.delete(a.service as string), null),
  ...talkHandlers,
  ...memoHandlers,
  ...assistantHandlers,
  ...kbHandlers,
  ...dataHandlers,
};
