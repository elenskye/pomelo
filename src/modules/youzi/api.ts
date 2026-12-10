// 柚子 (Youzi): typed wrappers for src-tauri/src/youzi. Rules (model control, selection, keys) live in Rust.
import { Channel, invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { JanitorCard } from "./assistants/janitorApi";

type Mode = "real" | "mock";
type Readiness = "idle" | "loading" | "ready";
export type Dot = "off" | "loading" | "ready" | "error";
/** 设置 → API (Rust cloud.rs `Service`; `google` is Gemini). */
export type Service = "anthropic" | "openAI" | "google" | "meta" | "aliyun" | "deepSeek";

type LocalModel = { key: string; name: string; title: string; note: string | null; quant: string; alias: string; context: number; thinking: boolean; listed: boolean };

export type IssueAction =
  | { kind: "retryStart"; key: string }
  | { kind: "retryStop" }
  | { kind: "refresh" }
  | { kind: "openServerLog" }
  | { kind: "openCatalog" }
  | { kind: "openServiceLog"; service: ServiceKind };

export type Issue = { kind: "operation" | "statusCheck" | "catalog" | ServiceKind; title: string; message: string; details: string | null; actions: IssueAction[] };

/** The embedding (8081) and rerank (8082) services beside the chat model. */
export type ServiceKind = "embedding" | "rerank";
type ServiceModel = { key: string; name: string; title: string; note: string | null; quant: string; context: number };
export type ServiceStatus = {
  state: "stopped" | "starting" | "running";
  working: boolean;
  text: string;
  issue: Issue | null;
  /** The chosen model (else the manifest's first of this kind); null when it lists none. */
  model: ServiceModel | null;
  /** The manifest's models of this kind. */
  models: ServiceModel[];
  /** Started by Pomelo: stopped after 30 idle minutes and when Pomelo quits. */
  ours: boolean;
};

/** What a model can do about thinking: 不能思考 / 能开关 / 只能思考. */
export type Think = "never" | "switch" | "always";
/** Per million tokens, in the service's currency (DeepSeek, Aliyun: CNY; `YUAN`). */
type Price = { input: number; output: number; cacheRead: number };
export type CloudModel = { id: string; name: string; apiModel: string; service: Service; contextWindow: number; maxOutputTokens: number; thinking: Think; efforts: string[]; defaultEffort?: string | null; price: Price | null };
/** 预设 (Rust profiles.rs): `model` cloud:<id> | local:<key>; null limits: the model's. */
export type Profile = { id: string; name: string; model: string; thinking: boolean; effort: string | null; maxInput: number | null; maxOutput: number | null; note: string };
/** This month's bill as the top bar knows it (Rust bill.rs `Gauge`). */
type BillGauge = { month: string; usd: number; limit: number | null; level: "ok" | "near" | "over" };
export type BillLine = { name: string; service: string; usd: number; yuan: number | null; calls: number; prompt: number; completion: number; cached: number; unpriced: number };
export type Bill = { month: string; usd: number; limit: number | null; fx: number; level: BillGauge["level"]; calls: number; models: BillLine[]; profiles: BillLine[]; days: [string, number][]; months: [string, number][] };
export type Helpers = { write: string | null; fill: string | null };

export type YouziStatus = {
  mode: Mode;
  /** youzi.db could not be opened. */
  error: string | null;
  local: {
    models: LocalModel[];
    catalogError: string | null;
    active: LocalModel | null;
    readiness: Readiness;
    served: string | null;
    working: boolean;
    issue: Issue | null;
    presentation: { dot: Dot; title: string; menuTitle: string; detail: string };
  };
  embedding: ServiceStatus;
  rerank: ServiceStatus;
  /** 柚子现在选的: "profile:<id>" ("" when there are none). */
  selection: string;
  cloud: CloudModel[];
  profiles: Profile[];
  bill: BillGauge;
  keys: { service: Service; name: string; saved: boolean }[];
  /** Anything being written. */
  generating: boolean;
  /** What is being written, one per conversation. */
  active: ActiveRun[];
  /** Messages joined to the main conversation (定时任务) not looked at yet (the dot on 柚子 in the sticker book). */
  unseen: number;
};

/** A reply or summary being written: model "local:<key>" | "cloud:<id>"; queued = waiting for the local model. */
export type ActiveRun = { run: number; session: number; kind: "reply"; model: string; reading: ReadingProgress | null; queued: boolean; asking?: boolean };
/** ASK (Rust youzi/ask.rs): a reply's questions to me, as a card. */
type AskQuestion = { question: string; kind: "single" | "multi" | "judge" | "fill"; options: string[] };
export type AskAnswer = { picked: string[]; other: string };
export type Ask = { id: number; runId: number; questions: AskQuestion[]; answers: AskAnswer[] | null; state: "waiting" | "answered" | "cancelled" };

type YouziInfo = { mode: Mode; dbPath: string; filesDir: string; schemaVersion: number | null; error: string | null };

/** 2.0 P6: what a 子对话 (or its template) is set up with (Rust library.rs `Setup`): the three switches, the tool groups
 * ticked (`SIDE_GROUPS` keys), the 知识库 chosen (the Inbox is searched anyway), its 预设 (null = 柚子现在选的). */
export type SideSetup = { persona: boolean; memoRead: boolean; memoWrite: boolean; tools: string[]; libraries: number[]; profile: string | null };
export const NO_SETUP: SideSetup = { persona: false, memoRead: false, memoWrite: false, tools: [], libraries: [], profile: null };
/** The tool groups a 子对话 can tick (Rust tools/mod.rs `SIDE_GROUPS`). */
export const SIDE_GROUPS: readonly { key: string; label: string }[] = [
  { key: "data", label: "查数据" },
  { key: "write", label: "记和改" },
  { key: "search", label: "搜索和回想" },
  { key: "web", label: "联网" },
  { key: "files", label: "文件和工具箱" },
  { key: "schedule", label: "定时任务" },
  { key: "open", label: "打开页面" },
  { key: "ask", label: "问我" },
];
/** 2.0 P3: a 子对话 (Rust library.rs): its own prompt and setup; `used`: talked in; `unseen`: what a 定时任务 wrote, not seen yet. */
export type SideRow = { id: number; title: string; icon: string | null; prompt: string; private: boolean; updatedAt: string; used: boolean; setup: SideSetup; unseen: number };
/** What a new 子对话 can start from (手册 → 子对话模板). */
export type SideTemplate = { id: number; name: string; prompt: string; icon: string | null; setup: SideSetup };
type SideTemplateInput = { name: string; prompt: string; icon: string | null; setup: SideSetup };
/** 开子对话 on a card (Rust act/side.rs): what confirming makes. */
export type SideItem = { name: string; prompt: string; icon: string | null; setup: SideSetup };
/** The main conversation (Rust talk.rs): its id, unseen joined messages, the last reply's mood (a face) and when. */
export type MainInfo = { id: number; unseen: number; mood: [string, string] | null };
/** Lines sent while a reply was being written, answered together after it. */
export type Queued = { id: number; content: string; files: FileInfo[]; createdAt: string };
/** 柚子's persona (手册 → 人格): `changed` from `default`; `floor`: 底线, read only. */
export type Persona = { text: string; default: string; changed: boolean; floor: string[] };

/** A piece of the main conversation a reply recalled: its day (YYYY-MM-DD), its segment's topic and the message. */
export type Recalled = { segmentId: number | null; messageId: number | null; day: string; topic: string; text: string };

/** 手册 → 看全文: what the next message of the main conversation or a 子对话 sends, block by block (tidy.rs `whole`); a
 * 子代理's: each of its prompts as sent (`prompt`, with its name). */
export type WholeBlock = { key: "system" | "earlier" | "raw" | "recalled" | "prompt"; label: string | null; tokens: number; count: number; text: string };
export type Whole = { blocks: WholeBlock[]; dropped: number; rawDay: string | null };

/** 委派 (delegate.rs): a task a 子代理 does in the background. */
export type Delegation = {
  id: number;
  agent: "translate" | "pub2md" | "janitor" | "worker";
  name: string;
  task: string;
  text: string;
  files: string[];
  target: string | null;
  state: "queued" | "running" | "done" | "stopped" | "failed";
  progress: string;
  output: string;
  error: string | null;
  folder: string | null;
  /** Pub2MD stopped before its upload: 「上传」 goes on. */
  confirm: boolean;
  sessionId: number | null;
  janitor: JanitorCard[];
  createdAt: string;
  endedAt: string | null;
};
type DelegationProcess = { delegation: Delegation; log: string[]; messages: ChatMessage[] };

export type ChatMessage = {
  id: number;
  role: "user" | "assistant";
  content: string;
  reasoning: string;
  reasoningMs: number | null;
  state: "complete" | "streaming" | "cancelled" | "failed" | "interrupted";
  createdAt: string;
  model: string | null;
  error: string | null;
  /** 1-based position among the message's versions, and how many there are. */
  versionIndex: number;
  versionCount: number;
  /** Questions: attachments, then project files. */
  files: FileInfo[];
  /** Replies: notes from reading material in segments. */
  notes: Note[];
  /** 年度总结: Atlas's scenes (folded under the letter). */
  atlas?: Note | null;
  /** Replies: the memories their run was given. */
  memories: UsedMemory[];
  /** Replies: what their run looked up in Pomelo. */
  queries: Query[];
  /** Replies: what their run was given, numbered for its [n] citations (youzi/cite.rs). */
  sources: Source[];
  /** Replies: the card of what 柚子 proposed to write (youzi/act.rs). */
  card?: Card | null;
  /** Questions asked in the 小窗: the page they went with. */
  page: Query | null;
  /** Questions: the skills they asked for (「/书单检索」, 联网), as names. */
  skills?: string[];
  /** Older questions: the file they picked to change (改文件 before the 工具箱). */
  editFile?: EditTarget | null;
  /** Replies: the changes they proposed to it (work.rs). */
  edit?: FileEdit | null;
  /** Replies: what they asked me. */
  asks?: Ask[];
  /** Replies in DevJanitor's conversation: its cards (janitor/agent.rs). */
  janitor?: JanitorCard[];
  /** Replies: what they delegated (their 委派卡, delegate.rs). */
  delegations?: Delegation[];
  /** Joined from elsewhere (「定时 · 名称」; a question: 「委派 · 名字」, a conclusion back), and not looked at yet. */
  tag?: string | null;
  unseen?: boolean;
  /** A main-conversation reply's mood (a face), taken off its text. */
  mood?: string | null;
  /** Main-conversation replies: what their question recalled from long ago (recall.rs), and why nothing was when the
   *  services were down. */
  recalls?: Recalled[];
  recallNote?: string | null;
  /** Page only: a reply reading material right now. */
  reading?: ReadingProgress | null;
  /** Being written, waiting for the local model. */
  queued?: boolean;
};

/** A record in a lookup's result (opened like a 全局搜索 hit). */
export type QueryRecord = { module: string; kind: string; id: number; title: string; parent?: number | null; day?: string | null };
/** One lookup in Pomelo (youzi/data.rs): the 「查了」 line and what the model got. */
export type Query = { module: string | null; label: string; state: "ok" | "blocked" | "failed" | "unsupported" | "done"; result: string; records: QueryRecord[] };
/** A numbered source of a reply: a record (opens like a 全局搜索 hit), a project file or 知识库 passage (shows its text) or a web page. */
export type Source = {
  n: number;
  kind: "record" | "passage" | "web";
  module: string | null;
  recordKind: string | null;
  id: number | null;
  parent: number | null;
  day: string | null;
  artifactId: number | null;
  segment: number | null;
  title: string;
  detail: string | null;
  content: string;
  /** A web page (kind web: 联网搜索, 书单 / 影单检索), opened in the browser. */
  url?: string | null;
  /** A 知识库 passage: its source and file (relative to the folder; "" for a web page). */
  kbSource?: number | null;
  kbPath?: string | null;
  /** A PDF page (柚子's pdf_* tools): the physical page, the label printed on it, pdf_find's boxes ([x, y, w, h] in PDF points). */
  pdfPage?: number | null;
  pdfLabel?: string | null;
  pdfRects?: [number, number, number, number][] | null;
};
/** 柚子's proposals to write (youzi/act.rs): one tick each; confirming writes the ticked ones in one ⌘Z step. */
export type CardField = { label: string; before?: string | null; after: string; long?: boolean };
/** A written record (opened like a 全局搜索 hit); gone = taken back (⌘Z) or deleted. */
type CardWritten = { module: string; kind: string; id: number; parent: number | null; day: string | null; gone: boolean };
/** Several records fit an edit: pick one (after confirming: `chosen`, its title and fields on the item). */
type CardOption = { title: string; fields: CardField[] };
type CardItem = { position: number; tool: string; module: string; label: string; title: string; fields: CardField[]; options: CardOption[] | null; chosen: number | null; checked: boolean; written: CardWritten | null; side?: SideItem };
type CardPick = { position: number; option: number | null };
export type Card = { runId: number; state: "pending" | "confirmed" | "cancelled"; items: CardItem[] };
/** What a page tells the 小窗 (ids only; Rust fetches the content under its rules). */
export type PageContextPayload = { module: string; page: string | null; filter: string | null; record: { kind: string; id: number } | null; selected: { kind: string; id: number }[] };
/** 柚子 → 手册 → 隐私: which modules may go to cloud models. */
export type CloudData = { module: string; label: string; allowed: boolean };
/** 柚子 → 手册 → MCP: the read-only pomelo-mcp (switch, the lines to register it with each Agent, 「发给 MCP」 per module, recent reads newest first). */
export type McpRead = { at: string; tool: string; label: string; state: "ok" | "blocked" | "failed" | "off"; via?: "muse" };
/** Muse over HTTP (2.1 P5, Rust mcp/remote.rs): a sign-in waiting for 允许, a client signed in (unix seconds). */
export type McpAsk = { id: string; name: string; host: string; pair: string };
export type McpGrant = { id: string; name: string; at: number; used: number };
/** tunnel: this build runs the named tunnel (the real app; else local only). url: the address to give Muse. */
export type McpRemote = { on: boolean; host: string; tunnel: boolean; url: string; state: "off" | "starting" | "on" | "failed"; error: string | null; grants: McpGrant[]; asks: McpAsk[]; pair: number };
export type McpInfo = { enabled: boolean; command: string; lines: { agent: string; line: string }[]; rules: CloudData[]; log: McpRead[]; remote: McpRemote };
type FileFormat = "PDF" | "Markdown" | "文本" | "Word" | "PowerPoint" | "Excel" | "CSV" | "图片" | "网页";
/** pageCount: PDF pages / PowerPoint slides; rowCount: a table's rows; url: a saved web page's address. */
export type FileInfo = { id: number; name: string; format: FileFormat; pageCount: number | null; byteCount: number; deleted: boolean; rowCount: number | null; url: string | null };
export type Note = { label: string; content: string };
export type ReadingProgress = { current: number; total: number; label: string };
export type UsedMemory = { memoryId: number | null; content: string; notedOn: string };
/** 记忆本 (2.0 P5, Rust memory.rs): groups are mine; a memo is one thing, pinned (常驻) or archive (档案). */
export type MemoGroup = { id: number; name: string; position: number };
export type MemoLayer = "pinned" | "archive";
export type Memo = { id: number; groupId: number; group: string; content: string; layer: MemoLayer; createdAt: string; updatedAt: string; lastUsed: string | null };
export type MemoHistory = { id: number; memoId: number; action: "add" | "edit" | "merge" | "archive" | "pin" | "group" | "delete"; before: string | null; after: string | null; by: "youzi" | "me" | "tidy"; messageId: number | null; tidyId: number | null; createdAt: string };
type MemoBook = { groups: MemoGroup[]; memos: Memo[]; pinnedMax: number; tidyAsked: boolean };
export const MEMO_MAX = 80;
/** `kb`: from a 知识库 (its source, file and library). */
export type Passage = { artifactId: number; segmentOrdinal: number; label: string; content: string; kb?: { source: number; path: string; library: string } | null };
/** `knowledge`: the conversation's 知识库 when its switch is on — files ready / still to update, sources not sent to a cloud model. */
type RetrievalPlan = { knowledge: KbPlan | null };
export type KbPlan = { libraries: string[]; ready: number; pending: number; skipped: string[] };
/** A new conversation's 知识库 switch and libraries (saved with its first question). */
export type KbDraft = { on: boolean; libraries: number[] };
type KbFailed = { path: string; error: string };
/** 改文件 (work.rs): the file a question asked to change, and the reply's proposed changes to it. */
export type EditTarget = { path: string; name: string };
/** An engine card's item (drafts.rs, `step` set): `op` + `index` the unit ticked together (its `follow` items go with it; `unit` instead when entries share an item); `locked` can't be unticked. Older cards: no `step`. */
export type EditItem = { position: number; paragraph: number; label?: string | null; before: string; after: string; checked: boolean; step?: number; op?: string; index?: number; follow?: boolean; unit?: string; kind?: string; sheet?: string; at?: string; status?: "ok" | "warning"; notes?: string[]; locked?: boolean; preview?: string; note?: string };
/** excel / new-excel / word / new-word: the engine's steps (items with `step`; a new sheet's first rows or a new document's Markdown in `preview`; Word's `note` says what else changed); path = a new file's folder (then the file). Older ones (no `step`): new-word's Markdown in items[0].after, excel's label says where. */
/** `direct` (2.1.0 P6): 柚子 writes it at the reply's end (no ticks); `held`: why it waits for a click instead (open · protected · dev · big); `undoable`: 撤销 shows (written, a copy kept, within 30 days). */
export type FileEdit = { runId: number; path: string; name: string; kind: "markdown" | "text" | "word" | "excel" | "new-word" | "new-excel"; total: number; state: "pending" | "written" | "cancelled" | "undone"; error: string | null; items: EditItem[]; direct: boolean; held: string | null; undoable: boolean };
/** 翻译 (assistants/translate.rs): its settings (`model` a 预设, null = 柚子现在选的; `keywords`: group → choice). */
export type TranslateSettings = { source: string; target: string; model: string | null; prompt: string; keywords: Record<string, string> };
export type Pub2mdPart = "front" | "abstract" | "body" | "conclusion" | "acknowledgments" | "references" | "appendix";
export type Pub2mdFormat = "docx" | "pdf" | "latex" | "html";
/** A document picked but not sent yet (images together are one). */
export type Pub2mdStaged = { name: string; files: string[] };
export type Pub2mdSettings = {
  steps: "extract" | "clean" | "translate";
  md: boolean;
  englishOnly: boolean;
  /** 预设 (profile:<id>); null = 柚子现在选的. */
  worker: string | null;
  supervisor: string | null;
  /** A cloud profile asked when a content check turns a request down; "" = 不用. */
  backup: string;
  parallel: number;
  folder: string | null;
  /** 英文 → 简体中文 / 简体 → 繁体 / 繁体 → 简体 */
  lang: "enZh" | "zhHant" | "hantZh";
  style: string;
  /** 领域: several for an interdisciplinary text; none = 通用. */
  domains: string[];
  prompt: string;
  /** 联网查术语; null = the Supervisor's service decides (`webDefault`). */
  web: boolean | null;
  refine: boolean;
  /** Parts not translated (front: only the title is). */
  skip: Pub2mdPart[];
  /** 另存为 (Mathpix converts at the end). */
  formats: Pub2mdFormat[];
  /** 使用说明 under the page (Markdown); null = the page's own (Pub2md.tsx ABOUT). */
  about?: string | null;
};
export type Pub2mdRecent = { name: string; folder: string; at: string; state: "running" | "done" | "stopped" | "failed" | "confirm"; message: string | null; outputs: string[] };
type Pub2mdProgress = { name: string; folder: string; step: string; chunks: number; done: number; workerRequests: number; supervisorRequests: number; elapsed: number; models: string | null };
export type Pub2mdView = {
  settings: Pub2mdSettings;
  recent: Pub2mdRecent[];
  queue: string[];
  current: Pub2mdProgress | null;
  mathpix: boolean;
  mock: boolean;
  folder: string;
  /** The folder picked isn't there: `folder` is 下载 meanwhile. */
  folderMissing: boolean;
  styles: [string, string][];
  domains: [string, string][];
  webDefault: boolean;
  tavily: boolean;
};
type TranslateGroup = { key: string; name: string; choices: { key: string; label: string; says: string }[] };
/** The last time (input, output, how it ended) and, while it runs, its status. */
export type TranslateView = {
  settings: TranslateSettings;
  input: string;
  output: string;
  error: string | null;
  note: string | null;
  modelName: string | null;
  running: boolean;
  status: string | null;
  lists: { languages: { code: string; name: string }[]; groups: TranslateGroup[] };
};
/** A folder or saved web page of a library, and how its index stands. */
export type KbSource = {
  id: number;
  libraryId: number;
  /** file: a stored copy in the Inbox. */
  kind: "folder" | "web" | "file";
  name: string;
  path: string | null;
  url: string | null;
  artifactId: number | null;
  deleted: boolean;
  cloud: boolean;
  files: number;
  images: number;
  /** PDFs without text of their own yet (scans): by name only, like images, until recognized. */
  scans: number;
  /** Files queued for 本机识别; the one being recognized now (`page` of `total` done), Vision loading, 停下. */
  waiting: number;
  recognizing: { path: string; page: number; total: number } | null;
  preparing: boolean;
  paused: boolean;
  ready: number;
  pending: number;
  failed: KbFailed[];
  building: boolean;
  missing: boolean;
  truncated: boolean;
};
export type KbLibrary = { id: number; name: string; inbox: boolean; sources: KbSource[] };
type KbOverview = { libraries: KbLibrary[]; error: string | null };

export type StreamEvent =
  | { kind: "reasoning"; text: string }
  | { kind: "content"; text: string }
  | { kind: "reading"; current: number; total: number; label: string }
  | { kind: "note"; label: string; content: string }
  | ({ kind: "query" } & Query)
  | { kind: "sources"; list: Source[] }
  | { kind: "card"; card: Card }
  /** An earlier reply's pending card after the model changed one of its items (`replace`). */
  | { kind: "earlierCard"; card: Card }
  | { kind: "edit"; edit: FileEdit }
  | { kind: "ask"; ask: Ask }
  /** DevJanitor: the reply's cards so far, after each proposal. */
  | { kind: "janitor"; cards: JanitorCard[] }
  /** 委派: the reply's 委派卡 so far. */
  | { kind: "delegations"; list: Delegation[] }
  | { kind: "queued"; on: boolean }
  /** The main conversation: what the question recalled from long ago, or why nothing was. */
  | { kind: "recalled"; list: Recalled[]; note: string | null; memories: UsedMemory[] }
  | { kind: "done"; state: string; error: string | null; reasoningMs: number | null };

/** What a question brings besides its text. */
type Extras = { attachments: number[]; passages: Passage[] };

export type Sent = { sessionId: number; runId: number; userMessageId: number; messageId: number };

export type Template = { id: number; title: string; category: string; body: string; pinned: boolean; lastUsedAt: string | null };
type TemplateInput = { title: string; category: string; body: string };
export type StoredFile = FileInfo & { bytes: number; messages: number; knowledge: number };
type StorageUsage = { dbBytes: number; filesBytes: number; files: StoredFile[]; strays: { name: string; bytes: number }[]; emptySessions: number };

export const SERVICE_NAMES: Record<Service, string> = { anthropic: "Anthropic", openAI: "OpenAI", google: "Gemini", meta: "Meta", aliyun: "Aliyun", deepSeek: "DeepSeek" };
/** Priced in CNY (the China sites). */
export const YUAN: Service[] = ["aliyun", "deepSeek"];

/** 柚子手册 (2.0 P1, read only; Rust youzi/tools/ and prompts.rs): every tool, prompt and 子代理 as the program has them. */
type HandbookParam = { name: string; type: string; required: boolean; description: string };
export type ToolEffect = "read" | "own" | "propose" | "direct";
export type HandbookTool = {
  name: string;
  label: string;
  /** Its group's name, one of `Handbook.groups` (in their order). */
  group: string;
  effect: ToolEffect;
  /** What it costs (a key, a spending rule); null = free. */
  cost: string | null;
  /** The switch it goes by (a module's 发给云端 / hidden); null = none. */
  gate: string | null;
  /** Who may get it: 对话, 定时任务, 复盘记录, DevJanitor… */
  who: string[];
  /** The skill (its name) it comes with. */
  skill: string | null;
  description: string;
  params: HandbookParam[];
  /** 自己做 / 提议: what it needs from me (name "a|b": either); a call missing a required one is told to ask (缺：…). */
  fields: HandbookField[];
};
type HandbookField = { name: string; label: string; required: boolean; ask?: string };
export type HandbookPrompt = {
  key: string;
  name: string;
  owner: string;
  /** The whole text as sent (with my parts). */
  text: string;
  editable: boolean;
  slots: string[];
  /** Editable: the part now (mine or the built-in), the built-in part, whether it's mine. */
  part: string | null;
  default: string | null;
  changed: boolean;
  /** Mine, and the built-in part changed since: the built-in text I had changed (compare with `default`). */
  base: string | null;
};
export type HandbookAgent = {
  /** A module id (translate…) or helper-write / helper-fill. */
  id: string;
  name: string;
  /** Where each 预设 is used; profile: its name, code: as stored (profile:<id>); null = 柚子现在选的. */
  profiles: { label: string; profile: string | null; code: string | null }[];
  prompts: string[];
  tools: string[];
  /** What its code does, drawn like a skill's flow. */
  flow: SkillFlowNode[];
};
type Handbook = { groups: string[]; owners: string[]; tools: HandbookTool[]; prompts: HandbookPrompt[]; agents: HandbookAgent[] };
export const HANDBOOK_KEY = ["youzi", "handbook"];

export const youziApi = {
  info: () => invoke<YouziInfo>("youzi_info"),
  handbook: () => invoke<Handbook>("youzi_handbook"),
  status: () => invoke<YouziStatus>("youzi_status"),
  /** "local:<key>" (starts / switches if needed) or "cloud:<id>". */
  select: (choice: string) => invoke<void>("youzi_select", { choice }),
  stopModel: () => invoke<void>("youzi_model_stop"),
  service: (service: ServiceKind, action: "start" | "stop") => invoke<void>("youzi_service", { service, action }),
  serviceModel: (service: ServiceKind, key: string) => invoke<void>("youzi_service_model", { service, key }),
  issueAction: (action: IssueAction) => invoke<void>("youzi_issue_action", { action }),
  issueDismiss: (kind: Issue["kind"]) => invoke<void>("youzi_issue_dismiss", { kind }),
  cloudModelSave: (model: CloudModel) => invoke<CloudModel>("youzi_cloud_model_save", { model }),
  cloudModelDelete: (id: string) => invoke<void>("youzi_cloud_model_delete", { id }),
  /** The whole list in its new order (the model menu follows it). */
  cloudModelsReorder: (ids: string[]) => invoke<void>("youzi_cloud_models_reorder", { ids }),
  profileSave: (profile: Profile) => invoke<Profile>("youzi_profile_save", { profile }),
  profileDelete: (id: string) => invoke<void>("youzi_profile_delete", { id }),
  profilesReorder: (ids: string[]) => invoke<void>("youzi_profiles_reorder", { ids }),
  bill: (month?: string | null) => invoke<Bill>("youzi_bill", { month: month ?? null }),
  billSet: (limit: number | null, fx: number) => invoke<Bill>("youzi_bill_set", { limit, fx }),
  keySave: (service: Service, key: string) => invoke<void>("youzi_cloud_key_save", { service, key }),
  keyRemove: (service: Service) => invoke<void>("youzi_cloud_key_remove", { service }),
  // ---- v0.4 phase 6: 技能 (手册 → 技能; skills/) ----
  skills: () => invoke<Skill[]>("youzi_skills"),
  skillSet: (key: string, enabled: boolean | null, auto: boolean | null) => invoke<Skill[]>("youzi_skill_set", { key, enabled, auto }),
  /** One of my skills (id null: new): its SKILL.md (its name from the front matter) and the tools it ticks; one ⌘Z step. The key. */
  mySkillSave: (id: number | null, skill: string, tools: string[]) => invoke<string>("youzi_my_skill_save", { id, skill, tools }),
  mySkillDelete: (id: number) => invoke<void>("youzi_my_skill_delete", { id }),
  skillKeySave: (account: string, key: string) => invoke<Skill[]>("youzi_skill_key_save", { account, key }),
  skillKeyRemove: (account: string) => invoke<Skill[]>("youzi_skill_key_remove", { account }),
  skillContactSet: (contact: string) => invoke<Skill[]>("youzi_skill_contact_set", { contact }),
  messages: (sessionId: number) => invoke<ChatMessage[]>("youzi_messages", { sessionId }),
  /** Returns at once; the reply arrives on `onEvent` (deltas, then one `done`). `page`: the page it is asked on (the 小窗);
   *  `skills`: what the question asks for (「/书单检索」, 联网; keys). */
  send: (sessionId: number, text: string, extras: Extras, page: PageContextPayload | null, skills: string[], onEvent: (e: StreamEvent) => void) =>
    invoke<Sent>("youzi_send", { sessionId, text, ...extras, page, skills, onEvent: channel(onEvent) }),
  // ---- 2.0 P3: the main conversation, the queue, 子对话, temp sessions, the persona ----
  main: () => invoke<MainInfo>("youzi_main"),
  /** A page of messages ending before `before` (null: the end). */
  page: (sessionId: number, before: number | null) => invoke<{ messages: ChatMessage[]; more: boolean }>("youzi_page", { sessionId, before }),
  mainSeen: () => invoke<void>("youzi_main_seen"),
  /** The main conversation's days with messages in a month (YYYY-MM), and the first message of a day (or after it). */
  mainDays: (month: string) => invoke<string[]>("youzi_main_days", { month }),
  mainDay: (day: string) => invoke<number | null>("youzi_main_day", { day }),
  /** Page find: its messages with every word, oldest first. */
  mainFind: (q: string) => invoke<number[]>("youzi_main_find", { q }),
  /** target: "main", "side:<id>" or "agent:<id>" (a 子代理 of the 手册). */
  whole: (target: string) => invoke<Whole>("youzi_whole", { target }),
  /** The 整理 preset (a profile code). */
  tidyProfile: () => invoke<string>("youzi_tidy_profile"),
  tidyProfileSet: (model: string) => invoke<string>("youzi_tidy_profile_set", { model }),
  /** Worker's preset (null: 柚子现在选的). */
  workerProfile: (model: string | null) => invoke<void>("youzi_worker_profile", { model }),
  queue: (sessionId: number) => invoke<Queued[]>("youzi_queue", { sessionId }),
  queueAdd: (sessionId: number, text: string, attachments: number[]) => invoke<number>("youzi_queue_add", { sessionId, text, attachments }),
  unqueue: (id: number) => invoke<void>("youzi_unqueue", { id }),
  /** Sends what is queued as one question (null: nothing queued, or already sent). */
  sendQueued: (sessionId: number, onEvent: (e: StreamEvent) => void) => invoke<Sent | null>("youzi_send_queued", { sessionId, onEvent: channel(onEvent) }),
  /** 插话: the reply being written stops (kept, marked) and the queue with this line goes at once. */
  /** 第一次见面: the main conversation (and the 记忆本) is empty — 柚子 speaks first (null: there is something). */
  greet: (onEvent: (e: StreamEvent) => void) => invoke<Sent | null>("youzi_greet", { onEvent: channel(onEvent) }),
  interrupt: (sessionId: number, text: string, attachments: number[], onEvent: (e: StreamEvent) => void) => invoke<Sent | null>("youzi_interrupt", { sessionId, text, attachments, onEvent: channel(onEvent) }),
  /** The temp session of the 小窗 ("side") or the 速记小窗 ("capture"); made when missing. */
  temp: (slot: "side" | "capture") => invoke<number>("youzi_temp", { slot }),
  tempClear: (slot: "side" | "capture") => invoke<void>("youzi_temp_clear", { slot }),
  /** 存成子对话: returns the 子对话's id. */
  tempKeep: (slot: "side" | "capture") => invoke<number>("youzi_temp_keep", { slot }),
  sides: () => invoke<SideRow[]>("youzi_sides"),
  sideTemplates: () => invoke<SideTemplate[]>("youzi_side_templates"),
  sideCreate: (name: string, prompt: string, icon: string | null, setup: SideSetup | null = null) => invoke<number>("youzi_side_create", { name, prompt, icon, setup }),
  sideSetup: (id: number, setup: SideSetup) => invoke<void>("youzi_side_setup", { id, setup }),
  /** The header's preset menu in a 子对话: its own (null = 柚子现在选的). */
  sideProfile: (id: number, profile: string | null) => invoke<void>("youzi_side_profile", { id, profile }),
  sideSeen: (id: number) => invoke<void>("youzi_side_seen", { id }),
  delegation: (id: number) => invoke<Delegation>("youzi_delegation", { id }),
  delegationProcess: (id: number) => invoke<DelegationProcess>("youzi_delegation_process", { id }),
  delegationStop: (id: number) => invoke<void>("youzi_delegation_stop", { id }),
  delegationUpload: (id: number) => invoke<void>("youzi_delegation_upload", { id }),
  sideTemplateSave: (id: number | null, template: SideTemplateInput) => invoke<number>("youzi_side_template_save", { id, template }),
  sideTemplateDelete: (id: number) => invoke<void>("youzi_side_template_delete", { id }),
  sideTemplatesReorder: (ids: number[]) => invoke<void>("youzi_side_templates_reorder", { ids }),
  sideRename: (id: number, name: string) => invoke<void>("youzi_side_rename", { id, name }),
  sidePrompt: (id: number, prompt: string) => invoke<void>("youzi_side_prompt", { id, prompt }),
  sideIcon: (id: number, icon: string | null) => invoke<void>("youzi_side_icon", { id, icon }),
  sidePrivate: (id: number, priv: boolean) => invoke<void>("youzi_side_private", { id, private: priv }),
  sideReorder: (ids: number[]) => invoke<void>("youzi_side_reorder", { ids }),
  sideDelete: (id: number) => invoke<void>("youzi_side_delete", { id }),
  persona: () => invoke<Persona>("youzi_persona"),
  /** null = back to the default. */
  personaSave: (text: string | null) => invoke<void>("youzi_persona_save", { text }),
  /** My part of a prompt (null: 恢复默认 / 换成新的); one ⌘Z step. */
  promptSave: (key: string, text: string | null) => invoke<void>("youzi_prompt_save", { key, text }),
  /** 保留我的: the upgraded built-in's dot goes. */
  promptKeep: (key: string) => invoke<void>("youzi_prompt_keep", { key }),
  /** A new version of a question (edited) and its reply (its files come along). */
  edit: (messageId: number, text: string, passages: Passage[], onEvent: (e: StreamEvent) => void) =>
    invoke<Sent>("youzi_edit", { messageId, text, passages, onEvent: channel(onEvent) }),
  /** A new version of a reply (regenerate / retry). */
  regenerate: (messageId: number, passages: Passage[], onEvent: (e: StreamEvent) => void) =>
    invoke<Sent>("youzi_regenerate", { messageId, passages, onEvent: channel(onEvent) }),
  /** delta -1 / +1; returns the shown version. */
  switchVersion: (messageId: number, delta: -1 | 1) => invoke<number>("youzi_switch_version", { messageId, delta }),
  uiGet: <T>(key: string) => invoke<T | null>("youzi_ui_get", { key }),
  uiSet: (key: string, value: unknown) => invoke<void>("youzi_ui_set", { key, value }),
  copy: (text: string) => invoke<void>("copy_text", { text }),
  schedules: () => invoke<Schedule[]>("youzi_schedules"),
  /** id null = a new one; returns its id. */
  scheduleSave: (id: number | null, input: ScheduleInput) => invoke<number>("youzi_schedule_save", { id, input }),
  scheduleEnable: (id: number, enabled: boolean) => invoke<void>("youzi_schedule_enable", { id, enabled }),
  scheduleDelete: (id: number) => invoke<void>("youzi_schedule_delete", { id }),
  /** 立即运行: starts in the background; the conversation appears under 定时. */
  scheduleRun: (id: number) => invoke<void>("youzi_schedule_run", { id }),
  brief: () => invoke<Brief>("youzi_brief"),
  /** force false: only when there's none today (首页 on showing); true: 重写 / 重试. Returns at once. */
  briefWrite: (force: boolean) => invoke<Brief>("youzi_brief_write", { force }),
  briefSet: (enabled: boolean, model: string | null) => invoke<Brief>("youzi_brief_set", { enabled, model }),
  assistModels: () => invoke<Helpers>("youzi_assist_models"),
  assistModelSet: (helper: keyof Helpers, model: string | null) => invoke<Helpers>("youzi_assist_model_set", { helper, model }),
  confirmCard: (runId: number, picks: CardPick[]) => invoke<Card>("youzi_card_confirm", { runId, picks }),
  cancelCard: (runId: number) => invoke<Card>("youzi_card_cancel", { runId }),
  /** 开子对话: the item changed before confirming. */
  cardSideEdit: (runId: number, position: number, item: SideItem) => invoke<Card>("youzi_card_side_edit", { runId, position, item }),
  exportMarkdown: (id: number, path: string) => invoke<void>("youzi_export_markdown", { id, path }),
  exportPackage: (id: number, path: string) => invoke<string>("youzi_export_package", { id, path }),
  stop: (runId: number) => invoke<void>("youzi_stop", { runId }),
  templates: () => invoke<Template[]>("youzi_templates"),
  /** id null = new; returns its id. */
  templateSave: (id: number | null, template: TemplateInput) => invoke<number>("youzi_template_save", { id, template }),
  templatePin: (id: number, pinned: boolean) => invoke<void>("youzi_template_pin", { id, pinned }),
  templateDelete: (id: number) => invoke<void>("youzi_template_delete", { id }),
  templateUsed: (id: number) => invoke<void>("youzi_template_used", { id }),
  /** Stores a copy of a chosen / dropped file. */
  importFile: (path: string) => invoke<FileInfo>("youzi_import_file", { path }),
  /** A pasted image (⌘V). */
  importImage: (name: string, bytes: number[]) => invoke<FileInfo>("youzi_import_image", { name, bytes }),
  /** A web page by address: its article's text is saved. */
  importWeb: (url: string) => invoke<FileInfo>("youzi_import_web", { url }),
  openFile: (id: number) => invoke<void>("youzi_open_file", { id }),
  storage: () => invoke<StorageUsage>("youzi_storage"),
  storageDeleteFile: (id: number) => invoke<void>("youzi_storage_delete_file", { id }),
  storageDeleteStray: (name: string) => invoke<void>("youzi_storage_delete_stray", { name }),
  storageCleanEmpty: () => invoke<number>("youzi_storage_clean_empty"),
  /** What a question in a conversation would search (its 知识库). */
  retrievalPlan: (sessionId: number | null, knowledge: KbDraft | null) => invoke<RetrievalPlan>("youzi_retrieval_plan", { sessionId, knowledge }),
  /** Passages for a question from the 知识库; an error means 8081 couldn't be used. */
  retrieve: (sessionId: number | null, question: string, knowledge: KbDraft | null) => invoke<Passage[]>("youzi_retrieve", { sessionId, question, knowledge }),
  // ---- v0.4.5 阶段 9: Work in conversations (work.rs) ----
  fileEditConfirm: (runId: number, positions: number[]) => invoke<FileEdit>("youzi_file_edit_confirm", { runId, positions }),
  fileEditCancel: (runId: number) => invoke<FileEdit>("youzi_file_edit_cancel", { runId }),
  /** Saves a new Word document a reply proposed (never over an existing file). */
  fileCreateConfirm: (runId: number, positions?: number[]) => invoke<FileEdit>("youzi_file_create_confirm", { runId, positions: positions ?? null }),
  /** 撤销 a written card; `changed`: the file changed since (nothing done unless `force`). */
  fileUndo: (runId: number, force: boolean) => invoke<{ edit: FileEdit; changed: boolean }>("youzi_file_undo", { runId, force }),
  wordDefaults: (messageId: number) => invoke<{ folder: string; name: string }>("youzi_word_defaults", { messageId }),
  /** The path written (never over an existing file). */
  saveWord: (messageId: number, folder: string, name: string) => invoke<string>("youzi_save_word", { messageId, folder, name }),
  // ---- v0.4.5 阶段 8: 助手 · 翻译 (assistants/translate.rs) ----
  translate: () => invoke<TranslateView>("youzi_translate"),
  translateSettings: (settings: TranslateSettings) => invoke<TranslateView>("youzi_translate_settings", { settings }),
  translateInput: (input: string) => invoke<void>("youzi_translate_input", { input }),
  translatePreview: (settings: TranslateSettings) => invoke<string>("youzi_translate_preview", { settings }),
  /** Returns at once; poll `translate` while it runs. */
  translateRun: (input: string, settings: TranslateSettings) => invoke<TranslateView>("youzi_translate_run", { input, settings }),
  translateStop: () => invoke<TranslateView>("youzi_translate_stop"),
  // ---- v0.6: 助手 · Pub2MD (assistants/pub2md/) ----
  pub2md: () => invoke<Pub2mdView>("youzi_pub2md"),
  pub2mdSettings: (settings: Pub2mdSettings) => invoke<Pub2mdView>("youzi_pub2md_settings", { settings }),
  /** Picked or dropped files as the documents they will be; nothing starts. */
  pub2mdGroup: (paths: string[]) => invoke<Pub2mdStaged[]>("youzi_pub2md_group", { paths }),
  /** 发送 (images together are one document); returns at once, poll `pub2md`. */
  pub2mdAdd: (paths: string[]) => invoke<Pub2mdView>("youzi_pub2md_add", { paths }),
  pub2mdResume: (folder: string, upload?: boolean) => invoke<Pub2mdView>("youzi_pub2md_resume", { folder, upload: upload ?? null }),
  pub2mdUnqueue: (index: number) => invoke<Pub2mdView>("youzi_pub2md_unqueue", { index }),
  pub2mdStop: () => invoke<Pub2mdView>("youzi_pub2md_stop"),
  /** A document's folder, or one of its files. */
  /** A stopped or failed document out of the list, its folder to the Trash. */
  pub2mdDelete: (folder: string) => invoke<Pub2mdView>("youzi_pub2md_delete", { folder }),
  pub2mdOpen: (folder: string, file?: string) => invoke<void>("youzi_pub2md_open", { folder, file: file ?? null }),
  pub2mdKeysSave: (id: string, key: string) => invoke<Pub2mdView>("youzi_pub2md_keys_save", { id, key }),
  pub2mdKeysRemove: () => invoke<Pub2mdView>("youzi_pub2md_keys_remove"),
  /** An .mmd / .md output with its images inlined, for the preview. */
  pub2mdPreview: (folder: string, file: string) => invoke<string>("youzi_pub2md_preview", { folder, file }),
  /** What the two models are told with these settings: [who · what, the rules]. */
  pub2mdPrompts: (settings: Pub2mdSettings) => invoke<[string, string][]>("youzi_pub2md_prompts", { settings }),
  // ---- v0.4.5 阶段 7: 知识库 (knowledge.rs) ----
  kbOverview: () => invoke<KbOverview>("youzi_kb_overview"),
  kbLibraryCreate: (name: string) => invoke<number>("youzi_kb_library_create", { name }),
  kbLibraryRename: (id: number, name: string) => invoke<void>("youzi_kb_library_rename", { id, name }),
  kbLibraryDelete: (id: number) => invoke<void>("youzi_kb_library_delete", { id }),
  kbLibrariesReorder: (ids: number[]) => invoke<void>("youzi_kb_libraries_reorder", { ids }),
  kbFolderAdd: (libraryId: number, path: string) => invoke<number>("youzi_kb_folder_add", { libraryId, path }),
  /** After importWeb saved the page. */
  kbWebAdd: (libraryId: number, artifactId: number) => invoke<number>("youzi_kb_web_add", { libraryId, artifactId }),
  /** An attachment (stored copy) into the Inbox. */
  kbFileAdd: (artifactId: number) => invoke<number>("youzi_kb_file_add", { artifactId }),
  /** A copy in the Inbox: its own name ("" = its file's). */
  kbSourceRename: (id: number, name: string) => invoke<void>("youzi_kb_source_rename", { id, name }),
  kbSourceRemove: (id: number) => invoke<void>("youzi_kb_source_remove", { id }),
  kbSourceCloud: (id: number, on: boolean) => invoke<void>("youzi_kb_source_cloud", { id, on }),
  kbSourceRebuild: (id: number) => invoke<void>("youzi_kb_source_rebuild", { id }),
  kbScansPause: (id: number) => invoke<void>("youzi_kb_scans_pause", { id }),
  kbScansResume: (id: number) => invoke<void>("youzi_kb_scans_resume", { id }),
  kbScan: () => invoke<void>("youzi_kb_scan"),
  /** A folder's file (path "" = the folder), or a web page in the browser. */
  kbOpen: (sourceId: number, path: string) => invoke<void>("youzi_kb_open", { sourceId, path }),
  /** A cited PDF page drawn, its boxes as fractions of the image (left, top, width, height). */
  pdfPage: (s: { artifactId: number | null; kbSource?: number | null; kbPath?: string | null; pdfPage: number; pdfRects?: [number, number, number, number][] | null }) =>
    invoke<{ image: string; boxes: [number, number, number, number][]; label: string | null }>("youzi_pdf_page", { artifactId: s.artifactId, kbSource: s.kbSource ?? null, kbPath: s.kbPath ?? null, page: s.pdfPage, rects: s.pdfRects ?? null }),
  conversationKb: (sessionId: number) => invoke<{ on: boolean; libraries: number[] }>("youzi_conversation_kb", { sessionId }),
  conversationKnowledge: (sessionId: number, on: boolean) => invoke<void>("youzi_conversation_knowledge", { sessionId, on }),
  /** [] = follow the project (or all); choosing also turns the switch on. */
  conversationLibraries: (sessionId: number, libraryIds: number[]) => invoke<void>("youzi_conversation_libraries", { sessionId, libraryIds }),
  dataCloud: () => invoke<CloudData[]>("youzi_data_cloud"),
  dataCloudSet: (module: string, allowed: boolean) => invoke<void>("youzi_data_cloud_set", { module, allowed }),
  mcp: () => invoke<McpInfo>("youzi_mcp"),
  mcpSet: (on: boolean) => invoke<void>("youzi_mcp_set", { on }),
  mcpRuleSet: (module: string, allowed: boolean) => invoke<void>("youzi_mcp_rule_set", { module, allowed }),
  /** Turning on the first time (or giving more than then): the modules to confirm, nothing started; `confirmed` starts it. */
  mcpRemoteSet: (on: boolean, confirmed?: boolean) => invoke<CloudData[] | null>("youzi_mcp_remote_set", { on, confirmed: confirmed ?? null }),
  /** 连接: the window for one sign-in, its seconds. */
  mcpPair: () => invoke<number>("youzi_mcp_pair"),
  mcpRemoteHost: (host: string) => invoke<string>("youzi_mcp_remote_host", { host }),
  mcpAsks: () => invoke<McpAsk[]>("youzi_mcp_asks"),
  mcpAnswer: (id: string, allow: boolean) => invoke<void>("youzi_mcp_answer", { id, allow }),
  mcpRevoke: (id: string) => invoke<void>("youzi_mcp_revoke", { id }),
  memoBook: () => invoke<MemoBook>("youzi_memo_book"),
  /** id null: a new pinned memo in the group; returns its id. */
  memoSave: (id: number | null, groupId: number, content: string) => invoke<number>("youzi_memo_save", { id, groupId, content }),
  memoLayer: (id: number, layer: MemoLayer) => invoke<void>("youzi_memo_layer", { id, layer }),
  memoDelete: (id: number) => invoke<void>("youzi_memo_delete", { id }),
  /** Newest first. */
  memoHistory: (id: number) => invoke<MemoHistory[]>("youzi_memo_history", { id }),
  memoGroupAdd: (name: string) => invoke<number>("youzi_memo_group_add", { name }),
  memoGroupRename: (id: number, name: string) => invoke<void>("youzi_memo_group_rename", { id, name }),
  memoGroupDelete: (id: number) => invoke<void>("youzi_memo_group_delete", { id }),
  memoGroupOrder: (ids: number[]) => invoke<void>("youzi_memo_group_order", { ids }),
  /** 整理 now, in the background (a line in the main conversation when done). */
  memoTidy: () => invoke<void>("youzi_memo_tidy"),
  memoExport: (path: string) => invoke<void>("youzi_memo_export", { path }),
  /** `followUp`: the reply it belonged to ended (the app quit): send this as a new message. */
  askAnswer: (askId: number, answers: AskAnswer[]) => invoke<{ followUp: string | null }>("youzi_ask_answer", { askId, answers }),
};

function channel<E>(onEvent: (e: E) => void) {
  const ch = new Channel<E>();
  ch.onmessage = onEvent;
  return ch;
}

export const STATUS_KEY = ["youzi", "status"];

/** Model status, polled (faster while something is changing). Rust also keeps the menu bar current. */
export function useYouziStatus() {
  return useQuery({
    queryKey: STATUS_KEY,
    queryFn: youziApi.status,
    // the window may be hidden (Pomelo stays in the menu bar); the call only reads memory
    refetchIntervalInBackground: true,
    refetchInterval: (q) => {
      const s = q.state.data;
      const busy = !!s && (s.local.working || s.local.readiness === "loading" || [s.embedding, s.rerank].some((x) => x.working || x.state === "starting"));
      return busy ? 700 : s?.generating ? 1000 : 2500;
    },
  });
}

export function useRefreshStatus() {
  const qc = useQueryClient();
  return () => qc.invalidateQueries({ queryKey: STATUS_KEY });
}

/** The profile a choice names (profile:<id>; none, another code or a deleted one: 柚子现在选的), as Rust's `Youzi::profile`. */
function profileOf(s: YouziStatus | undefined, code: string | null | undefined): Profile | undefined {
  if (!s) return undefined;
  const own = code?.startsWith("profile:") ? s.profiles.find((p) => `profile:${p.id}` === code) : undefined;
  return own ?? s.profiles.find((p) => `profile:${p.id}` === s.selection) ?? s.profiles[0];
}

export const BILL_KEY = ["youzi", "bill"];
/** The monthly bill (`month` "YYYY-MM"; null: this one). Fetched on every open and now and then: calls add to it. */
export function useBill(month: string | null = null) {
  return useQuery({ queryKey: [...BILL_KEY, month], queryFn: () => youziApi.bill(month), staleTime: 0, refetchInterval: month ? false : 60_000 });
}
/** "$3.21" ($<0.01 for less than a cent). */
export const usd = (v: number) => "$" + (v < 0.01 && v > 0 ? "<0.01" : v.toFixed(2));

/** 柚子现在选的 is a local profile / a cloud one. */
export const onLocal = (s: YouziStatus | undefined) => !!profileOf(s, s?.selection)?.model.startsWith("local:");
export const onCloud = (s: YouziStatus | undefined) => !!profileOf(s, s?.selection)?.model.startsWith("cloud:");

/** A profile's cloud model (none: a local one). */
export const cloudOf = (s: YouziStatus | undefined, p: Profile | undefined) => (p?.model.startsWith("cloud:") ? s?.cloud.find((m) => `cloud:${m.id}` === p.model) : undefined);

/** What the model button says for 柚子现在选的: a cloud profile's name, or the local model's state. */
export function selectedLabel(s: YouziStatus): { title: string; dot: Dot | "cloud"; missingKey: boolean } {
  const p = profileOf(s, s.selection);
  const cloud = cloudOf(s, p);
  if (p && cloud) return { title: p.name, dot: "cloud", missingKey: !s.keys.find((k) => k.service === cloud.service)?.saved };
  if (p) return { title: p.name, dot: s.local.presentation.dot, missingKey: false };
  return { title: "还没有预设", dot: "off", missingKey: false };
}

/** 柚子's own UI state (youzi.db `ui.*`), like useSetting. */
export function useYouziUi<T>(key: string, fallback: T, valid: (v: unknown) => v is T) {
  const [value, setValue] = useState<T>(fallback);
  useEffect(() => {
    let live = true;
    youziApi
      .uiGet<unknown>(key)
      .then((v) => live && valid(v) && setValue(v))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  const set = (v: T) => {
    setValue(v);
    youziApi.uiSet(key, v).catch(() => {});
  };
  return [value, set] as const;
}

/** 定时任务 (rules in Rust schedule.rs). every: day | week | month; day: 周几 1–7 / 几号 1–31; at: "HH:MM";
 * model: a 预设 (profile:<id>) | null (= 柚子现在选的). next: "YYYY-MM-DD HH:MM" (null when off). */
type ScheduleRule = { every: "day" | "week" | "month" | "year"; day: number | null; month?: number | null; at: string };
/** target: the 子对话 its result goes into (null = the main conversation). */
export type ScheduleInput = ScheduleRule & { name: string; prompt: string; model: string | null; keepChat: boolean; target: number | null };
/** `flow`: a workflow (年度总结), drawn instead of its prompt. `keepChat`: 年度总结 keeps its conversation under 定时 (Rust schedule.rs `drop_chat`). */
export type Schedule = ScheduleInput & { targetName: string | null; id: number; enabled: boolean; builtin: string | null; flow: SkillFlowNode[] | null; next: string | null; lastSession: number | null; lastAt: string | null; running: boolean };
export const SCHEDULES_KEY = ["youzi", "schedules"];
export const useSchedules = () => useQuery({ queryKey: SCHEDULES_KEY, queryFn: youziApi.schedules, refetchInterval: (q) => (q.state.data?.some((s) => s.running) ? 1500 : 30_000) });

const WEEKDAY_NAMES = ["一", "二", "三", "四", "五", "六", "日"];
/** 「每周一 09:00」 */
export function ruleText(r: ScheduleRule): string {
  if (r.every === "week") return `每周${WEEKDAY_NAMES[(r.day ?? 1) - 1]} ${r.at}`;
  if (r.every === "month") return `每月 ${r.day ?? 1} 号 ${r.at}`;
  if (r.every === "year") return `每年 ${r.month ?? 1} 月 ${r.day ?? 1} 日 ${r.at}`;
  return `每天 ${r.at}`;
}

/** 今日简报 (rules in Rust brief.rs). state: none | writing | done | failed; content stays while rewriting / after a failure. */
export type Brief = {
  enabled: boolean;
  /** A 预设 (profile:<id>); null = 柚子现在选的. */
  model: string | null;
  /** The prompt in use; `custom`: rewritten (else the built-in one). */
  prompt: string;
  custom: boolean;
  day: string;
  content: string;
  state: "none" | "writing" | "done" | "failed";
  error: string | null;
  modelName: string | null;
  leftOut: string[];
  phase: "starting" | "writing" | null;
  /** calm | busy | good | worry | plain: the pomelo's face for an hour after `moodAt` (the brief done, UTC). */
  mood: string | null;
  moodAt: string | null;
};
export const BRIEF_KEY = ["youzi", "brief"];
export const useBrief = (enabled = true) =>
  useQuery({ queryKey: BRIEF_KEY, queryFn: youziApi.brief, enabled, refetchInterval: (q) => (q.state.data?.state === "writing" ? 1500 : false) });

/** 2.0 P3: the main conversation's id, unseen joined messages and the last mood. */
export const MAIN_KEY = ["youzi", "main"];
export const useMain = () => useQuery({ queryKey: MAIN_KEY, queryFn: youziApi.main });
export const SIDES_KEY = ["youzi", "sides"];
export const useSides = () => useQuery({ queryKey: SIDES_KEY, queryFn: youziApi.sides });
export const SIDE_TEMPLATES_KEY = ["youzi", "side-templates"];
export const useSideTemplates = () => useQuery({ queryKey: SIDE_TEMPLATES_KEY, queryFn: youziApi.sideTemplates });
export const queueKey = (sessionId: number | null) => ["youzi", "queue", sessionId];
export const PERSONA_KEY = ["youzi", "persona"];

/** A skill (手册 → 技能) (rules in Rust skills/). */
export type SkillKey = { account: string; label: string; required: boolean; saved: boolean };
/** `contact`: what 书单 / 影单检索 send to Wikidata / Open Library (one setting for both). */
/** One node of a skill's flow (Rust skills/mod.rs `Flow`): a step; a check with its branch (`join`: the step it goes on at, "" = it ends there; `no`: the label of the way on down); a loop back to `back`. */
export type SkillFlowNode = { kind: "step"; text: string } | { kind: "check"; ask: string; yes: string; side: string[]; join: string; no: string } | { kind: "again"; text: string; back: string };
/** A skill (手册 → 技能): `flow` drawn as a chart, `features` what it can do (Rust skills/mod.rs). `problem`: PDF 工具箱 has nothing to read with (`engine` missing, too old, stuck), in a few words. */
export type Skill = {
  /** A built-in's key (books…), or `my:<id>` for one of mine (2.0 P8). */
  key: string;
  name: string;
  command: string;
  flow: SkillFlowNode[];
  features: string[];
  enabled: boolean;
  auto: boolean;
  ready: boolean;
  keys: SkillKey[];
  usesContact: boolean;
  contact: string | null;
  problem: string | null;
  /** Mine: its id, SKILL.md and the tools it ticks (names); a built-in's SKILL.md is the 手册 prompt `skill.<key>`. */
  mine: { id: number; skill: string; tools: string[] } | null;
};
export const SKILLS_KEY = ["youzi", "skills"];
export const useSkills = () => useQuery({ queryKey: SKILLS_KEY, queryFn: youziApi.skills });
/** 柚子手册's lists (tools, prompts, 子代理…; Rust handbook.rs). */
export const useHandbook = () => useQuery({ queryKey: HANDBOOK_KEY, queryFn: youziApi.handbook });
/** The skill the 联网 button asks for. */
export const WEB_SKILL = "web";

export const TEMPLATES_KEY = ["youzi", "templates"];
export const useTemplates = () => useQuery({ queryKey: TEMPLATES_KEY, queryFn: youziApi.templates });
export function byteText(n: number) {
  if (n < 1000) return `${n} B`;
  if (n < 1000000) return `${Math.ceil(n / 1000)} KB`;
  return `${(n / 1000000).toFixed(1)} MB`;
}
/** 1048576 → 1M, 524288 → 512K, 128000 → 128K. */
export function tokens(n: number): string {
  if (n % 1_048_576 === 0) return `${n / 1_048_576}M`;
  if (n >= 1_000_000) return `${+(n / 1_000_000).toFixed(2)}M`;
  if (n % 1024 === 0 && n % 1000 !== 0) return `${n / 1024}K`;
  if (n % 1000 === 0) return `${n / 1000}K`;
  return n.toLocaleString("zh-CN");
}
/** "12 页" / "35 KB" / "文件已删除". */
export const fileDetail = (f: FileInfo) =>
  f.deleted
    ? "文件已删除"
    : f.url
      ? (f.url.split("://")[1] ?? f.url).split("/")[0].replace(/^www\./, "")
      : f.rowCount != null
        ? `${f.rowCount} 行`
        : f.pageCount != null
          ? `${f.pageCount} 页`
          : byteText(f.byteCount);
export const FILE_EXTENSIONS = ["txt", "text", "md", "markdown", "pdf", "docx", "doc", "pptx", "xlsx", "xlsm", "xls", "ods", "csv", "png", "jpg", "jpeg", "gif", "webp", "heic", "heif"];
export const MEMO_KEY = ["youzi", "memo"];
export const useMemoBook = () => useQuery({ queryKey: MEMO_KEY, queryFn: youziApi.memoBook });
