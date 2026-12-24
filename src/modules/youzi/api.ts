// 柚子 (Youzi): typed wrappers for src-tauri/src/youzi. Rules (model control, selection, keys) live in Rust.
import { Channel, invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { JanitorCard } from "./assistants/janitorApi";
import { knowledgeApi } from "./knowledgeApi";
import { scheduleApi } from "./scheduleApi";
import { translateApi } from "./assistants/translateApi";
import { pub2mdApi } from "./assistants/pub2mdApi";
import { memoApi } from "./memoApi";
import { handbookApi } from "./handbookApi";
export * from "./knowledgeApi";
export * from "./scheduleApi";
export * from "./assistants/translateApi";
export * from "./assistants/pub2mdApi";
export * from "./memoApi";
export * from "./handbookApi";

type Mode = "real" | "mock";
export type Dot = "off" | "loading" | "ready" | "error";
/** 设置 → API (Rust cloud.rs `Service`; `google` is Gemini). */
export type Service = "anthropic" | "openAI" | "google" | "meta" | "aliyun" | "deepSeek";

export type IssueAction = { kind: "openCatalog" } | { kind: "openServiceLog"; service: ServiceKind };

export type Issue = { kind: "catalog" | ServiceKind; title: string; message: string; details: string | null; actions: IssueAction[] };

/** The embedding (8081) and rerank (8082) services (~/Documents/Studio/LLM, llmctl.sh). */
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
  /** Started by Pomelo: stopped when Pomelo quits. */
  ours: boolean;
};

/** What a model can do about thinking: 不能思考 / 能开关 / 只能思考. */
export type Think = "never" | "switch" | "always";
/** Per million tokens, in the service's currency (DeepSeek, Aliyun: CNY; `YUAN`). */
type Price = { input: number; output: number; cacheRead: number };
export type CloudModel = { id: string; name: string; apiModel: string; service: Service; contextWindow: number; maxOutputTokens: number; thinking: Think; efforts: string[]; defaultEffort?: string | null; price: Price | null };
/** 预设 (Rust profiles.rs): `model` cloud:<id>; null limits: the model's. */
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
  /** The manifest can't be read or doesn't validate. */
  catalogIssue: Issue | null;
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

/** A reply or summary being written: model "cloud:<id>" (old runs may say "local:<key>"); queued = waiting to retry a busy cloud service. */
export type ActiveRun = { run: number; session: number; model: string; reading: ReadingProgress | null; queued: boolean; asking?: boolean };
/** ASK (Rust youzi/ask.rs): a reply's questions to me, as a card. */
type AskQuestion = { question: string; kind: "single" | "multi" | "judge" | "fill"; options: string[] };
export type AskAnswer = { picked: string[]; other: string };
export type Ask = { id: number; runId: number; questions: AskQuestion[]; answers: AskAnswer[] | null; state: "waiting" | "answered" | "cancelled" };

type YouziInfo = { mode: Mode; dbPath: string; filesDir: string; schemaVersion: number | null; error: string | null };

/** What a 子对话 (or its template) is set up with (Rust library.rs `Setup`): the three switches, the tool groups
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
/** A 子对话 (Rust library.rs): its own prompt and setup; `used`: talked in; `unseen`: what a 定时任务 wrote, not seen yet. */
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
  /** Being written, waiting to retry a busy cloud service. */
  queued?: boolean;
};

/** A record in a lookup's result (opened like a 全局搜索 hit). */
export type QueryRecord = { module: string; kind: string; id: number; title: string; parent?: number | null; day?: string | null };
/** One lookup in Pomelo (youzi/data.rs): the 「查了」 line and what the model got. */
export type Query = { module: string | null; label: string; state: "ok" | "blocked" | "failed" | "unsupported" | "done" | "loaded"; result: string; records: QueryRecord[] };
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
type FileFormat = "PDF" | "Markdown" | "文本" | "Word" | "PowerPoint" | "Excel" | "CSV" | "图片" | "录音" | "视频" | "网页";
/** pageCount: PDF pages / PowerPoint slides; rowCount: a table's rows; url: a saved web page's address. */
export type FileInfo = { id: number; name: string; format: FileFormat; pageCount: number | null; byteCount: number; deleted: boolean; rowCount: number | null; url: string | null };
export type Note = { label: string; content: string };
export type ReadingProgress = { current: number; total: number; label: string };
export type UsedMemory = { memoryId: number | null; content: string; notedOn: string };
/** `kb`: from a 知识库 (its source, file and library). */
export type Passage = { artifactId: number; segmentOrdinal: number; label: string; content: string; kb?: { source: number; path: string; library: string } | null };
/** `knowledge`: the conversation's 知识库 when its switch is on — files ready / still to update, sources not sent to a cloud model. */
type RetrievalPlan = { knowledge: KbPlan | null };
export type KbPlan = { libraries: string[]; ready: number; pending: number; skipped: string[] };
/** A new conversation's 知识库 switch and libraries (saved with its first question). */
export type KbDraft = { on: boolean; libraries: number[] };
/** 改文件 (work.rs): the file a question asked to change, and the reply's proposed changes to it. */
export type EditTarget = { path: string; name: string };
/** An engine card's item (drafts.rs, `step` set): `op` + `index` the unit ticked together (its `follow` items go with it; `unit` instead when entries share an item); `locked` can't be unticked. Older cards: no `step`. */
export type EditItem = { position: number; paragraph: number; label?: string | null; before: string; after: string; checked: boolean; step?: number; op?: string; index?: number; follow?: boolean; unit?: string; kind?: string; sheet?: string; at?: string; status?: "ok" | "warning"; notes?: string[]; locked?: boolean; preview?: string; note?: string };
/** excel / new-excel / word / new-word: the engine's steps (items with `step`; a new sheet's first rows or a new document's Markdown in `preview`; Word's `note` says what else changed); path = a new file's folder (then the file). Older ones (no `step`): new-word's Markdown in items[0].after, excel's label says where. */
/** `direct`: 柚子 writes it at the reply's end (no ticks); `held`: why it waits for a click instead (open · protected · dev · big); `undoable`: 撤销 shows (written, a copy kept, within 30 days). */
export type FileEdit = { runId: number; path: string; name: string; kind: "markdown" | "text" | "word" | "excel" | "pdf" | "new-word" | "new-excel" | "new-pdf" | "new-image" | "new-audio"; total: number; state: "pending" | "written" | "cancelled" | "undone"; error: string | null; items: EditItem[]; direct: boolean; held: string | null; undoable: boolean };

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
type StorageUsage = { dbBytes: number; filesBytes: number; undoBytes: number; files: StoredFile[]; strays: { name: string; bytes: number }[]; emptySessions: number };

export const SERVICE_NAMES: Record<Service, string> = { anthropic: "Anthropic", openAI: "OpenAI", google: "Gemini", meta: "Meta", aliyun: "Aliyun", deepSeek: "DeepSeek" };
/** Priced in CNY (the China sites). */
export const YUAN: Service[] = ["aliyun", "deepSeek"];

export const youziApi = {
  info: () => invoke<YouziInfo>("youzi_info"),
  status: () => invoke<YouziStatus>("youzi_status"),
  /** "profile:<id>". */
  select: (choice: string) => invoke<void>("youzi_select", { choice }),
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
  ...handbookApi,
  messages: (sessionId: number) => invoke<ChatMessage[]>("youzi_messages", { sessionId }),
  /** Returns at once; the reply arrives on `onEvent` (deltas, then one `done`). `page`: the page it is asked on (the 小窗);
   *  `skills`: what the question asks for (「/书单检索」, 联网; keys). */
  send: (sessionId: number, text: string, extras: Extras, page: PageContextPayload | null, skills: string[], onEvent: (e: StreamEvent) => void) =>
    invoke<Sent>("youzi_send", { sessionId, text, ...extras, page, skills, onEvent: channel(onEvent) }),
  // ---- The main conversation, the queue, 子对话, temp sessions, the persona ----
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
  ...scheduleApi,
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
  // ---- Work in conversations (work.rs) ----
  fileEditConfirm: (runId: number, positions: number[]) => invoke<FileEdit>("youzi_file_edit_confirm", { runId, positions }),
  fileEditCancel: (runId: number) => invoke<FileEdit>("youzi_file_edit_cancel", { runId }),
  /** Saves a new Word document a reply proposed (never over an existing file). */
  fileCreateConfirm: (runId: number, positions?: number[]) => invoke<FileEdit>("youzi_file_create_confirm", { runId, positions: positions ?? null }),
  /** 撤销 a written card; `changed`: the file changed since (nothing done unless `force`). */
  fileUndo: (runId: number, force: boolean) => invoke<{ edit: FileEdit; changed: boolean }>("youzi_file_undo", { runId, force }),
  wordDefaults: (messageId: number) => invoke<{ folder: string; name: string }>("youzi_word_defaults", { messageId }),
  /** The path written (never over an existing file). */
  saveWord: (messageId: number, folder: string, name: string) => invoke<string>("youzi_save_word", { messageId, folder, name }),
  ...translateApi,
  ...pub2mdApi,
  ...knowledgeApi,
  ...memoApi,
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
      const busy = !!s && [s.embedding, s.rerank].some((x) => x.working || x.state === "starting");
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

/** A profile's cloud model (none: deleted). */
export const cloudOf = (s: YouziStatus | undefined, p: Profile | undefined) => (p?.model.startsWith("cloud:") ? s?.cloud.find((m) => `cloud:${m.id}` === p.model) : undefined);

/** What the model button says for 柚子现在选的: the profile's name (an off dot when its model is gone). */
export function selectedLabel(s: YouziStatus): { title: string; dot: Dot | "cloud"; missingKey: boolean } {
  const p = profileOf(s, s.selection);
  const cloud = cloudOf(s, p);
  if (p && cloud) return { title: p.name, dot: "cloud", missingKey: !s.keys.find((k) => k.service === cloud.service)?.saved };
  if (p) return { title: p.name, dot: "off", missingKey: false };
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

/** The main conversation's id, unseen joined messages and the last mood. */
export const MAIN_KEY = ["youzi", "main"];
export const useMain = () => useQuery({ queryKey: MAIN_KEY, queryFn: youziApi.main });
export const SIDES_KEY = ["youzi", "sides"];
export const useSides = () => useQuery({ queryKey: SIDES_KEY, queryFn: youziApi.sides, refetchOnMount: "always" });
export const SIDE_TEMPLATES_KEY = ["youzi", "side-templates"];
export const useSideTemplates = () => useQuery({ queryKey: SIDE_TEMPLATES_KEY, queryFn: youziApi.sideTemplates });
export const queueKey = (sessionId: number | null) => ["youzi", "queue", sessionId];
export const PERSONA_KEY = ["youzi", "persona"];

export const TEMPLATES_KEY = ["youzi", "templates"];
export const useTemplates = () => useQuery({ queryKey: TEMPLATES_KEY, queryFn: youziApi.templates, refetchOnMount: "always" });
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
export const FILE_EXTENSIONS = ["txt", "text", "md", "markdown", "pdf", "docx", "doc", "pptx", "xlsx", "xlsm", "xls", "ods", "csv", "png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "avif", "tif", "tiff", "bmp", "svg", "srt", "vtt", "m4a", "m4b", "mp3", "wav", "aac", "aif", "aiff", "aifc", "caf", "flac", "amr", "mp4", "m4v", "mov"];
