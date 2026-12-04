// Ways into 柚子's pages from elsewhere (2.0 P1): its 手册 at a chapter (and 管理's column), and a conversation on the
// 柚子 page (2.0 P3: the main one, or a 子对话 there, which moves on to 子对话). Both go by the location's state, like a 全局搜索 hit (shared/open.ts): the page picks it up and clears it.
import { useTabs } from "@/app/tabs";
import type { ManageTab } from "../Manage";

export type Chapter = "tools" | "skills" | "prompts" | "persona" | "memo" | "agents" | "whole" | "presets" | "services" | "privacy" | "data" | "manage";

export const CHAPTERS: readonly { value: Chapter; label: string }[] = [
  { value: "tools", label: "工具" },
  { value: "skills", label: "技能" },
  { value: "prompts", label: "提示词" },
  { value: "persona", label: "人格" },
  { value: "memo", label: "记忆本" },
  { value: "agents", label: "子代理" },
  { value: "whole", label: "看全文" },
  { value: "presets", label: "预设" },
  { value: "services", label: "本机服务" },
  { value: "privacy", label: "隐私" },
  { value: "data", label: "数据" },
  { value: "manage", label: "管理" },
];

export const isChapter = (v: unknown): v is Chapter => CHAPTERS.some((c) => c.value === v);

export type HandbookRequest = { chapter: Chapter; tab?: ManageTab };

/** The state that opens the 手册 at `chapter` (管理 at `tab`). */
export const handbookState = (chapter: Chapter, tab?: ManageTab) => ({ handbook: { chapter, tab } satisfies HandbookRequest });

/** The state that opens a conversation on the 柚子 page (YouziPage's useOpenRequest). */
export const sessionState = (id: number) => ({ open: { module: "youzi", kind: "session", id, title: "", detail: null, parent: null, day: null, amount: null, currency: null, flow: null } });

/** The state that opens the main conversation at a message (YouziPage's useOpenRequest, like a 全局搜索 hit). */
export const messageState = (id: number) => ({ open: { module: "youzi", kind: "main", id, title: "", detail: null, parent: null, day: null, amount: null, currency: null, flow: null } });

/** Go to 柚子's pages: the 手册 at a chapter, 定时, 知识库, a conversation, or a message of the main one. */
export function useYouziNav() {
  const tabs = useTabs();
  return {
    handbook: (chapter: Chapter, tab?: ManageTab) => tabs.open("/youzi/handbook", handbookState(chapter, tab)),
    schedules: () => tabs.open("/youzi/schedules"),
    kb: () => tabs.open("/youzi/kb"),
    session: (id: number) => tabs.open("/youzi/chat", sessionState(id)),
    message: (id: number) => tabs.open("/youzi/chat", messageState(id)),
  };
}
