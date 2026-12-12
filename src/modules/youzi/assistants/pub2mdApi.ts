// Pub2MD (Rust youzi/assistants/pub2md/).
import { invoke } from "@tauri-apps/api/core";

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

export const pub2mdApi = {
  // ---- 助手 · Pub2MD (assistants/pub2md/) ----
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
};
