// Ways into 柚子's pages from elsewhere (2.0 P1): its 手册 at a chapter, and a conversation on the
// 柚子 page (2.0 P3: the main one, or a 子对话 there, which moves on to 子对话). Both go by the location's state, like a 全局搜索 hit (shared/open.ts): the page picks it up and clears it.
import { useTabs } from "@/app/tabs";

export type Chapter = "tools" | "skills" | "prompts" | "persona" | "memo" | "sides" | "templates" | "agents" | "whole" | "presets" | "places" | "services" | "privacy" | "mcp" | "data";

export const CHAPTERS: readonly { value: Chapter; label: string }[] = [
  { value: "tools", label: "工具" },
  { value: "skills", label: "技能" },
  { value: "prompts", label: "提示词" },
  { value: "persona", label: "人格" },
  { value: "memo", label: "记忆本" },
  { value: "sides", label: "子对话模板" },
  { value: "templates", label: "提示词模板" },
  { value: "agents", label: "子代理" },
  { value: "whole", label: "看全文" },
  { value: "presets", label: "预设" },
  { value: "places", label: "每处的预设" },
  { value: "services", label: "本机服务" },
  { value: "privacy", label: "隐私" },
  { value: "mcp", label: "MCP" },
  { value: "data", label: "数据" },
];

export const isChapter = (v: unknown): v is Chapter => CHAPTERS.some((c) => c.value === v);

/** `prompt`: a prompt's key to open and scroll to (提示词). */
export type HandbookRequest = { chapter: Chapter; prompt?: string };

/** The state that opens the 手册 at `chapter` (and a prompt there). */
export const handbookState = (chapter: Chapter, prompt?: string) => ({ handbook: { chapter, prompt } satisfies HandbookRequest });

/** The state that opens something on the 柚子 page (YouziPage's useOpenRequest, like a 全局搜索 hit). */
const openState = (kind: "session" | "main" | "side", id: number, parent: number | null = null) => ({ open: { module: "youzi", kind, id, title: "", detail: null, parent, day: null, amount: null, currency: null, flow: null } });

/** A conversation on the 柚子 page. */
const sessionState = (id: number) => openState("session", id);

/** The main conversation at a message. */
const messageState = (id: number) => openState("main", id);

/** A 子对话 on 子对话 (`/youzi/sides`), scrolled to message `at` if given. */
export const sideState = (id: number, at: number | null = null) => openState("side", id, at);

/** Go to 柚子's pages: the 手册 at a chapter, 知识库, a conversation, a 子对话, or a message of the main one. */
export function useYouziNav() {
  const tabs = useTabs();
  return {
    handbook: (chapter: Chapter) => tabs.open("/youzi/handbook", handbookState(chapter)),
    /** 手册 → 提示词 with this prompt open (a page's own prompt: 今日简报, DevJanitor's SKILL). */
    prompt: (key: string) => tabs.open("/youzi/handbook", handbookState("prompts", key)),
    kb: () => tabs.open("/youzi/kb"),
    session: (id: number) => tabs.open("/youzi/chat", sessionState(id)),
    side: (id: number) => tabs.open("/youzi/sides", sideState(id)),
    message: (id: number) => tabs.open("/youzi/chat", messageState(id)),
  };
}
