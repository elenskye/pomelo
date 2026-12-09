// Ways into 柚子's pages from elsewhere (2.0 P1): its 手册 at a chapter, and a conversation on the
// 柚子 page (2.0 P3: the main one, or a 子对话 there, which moves on to 子对话). Both go by the location's state, like a 全局搜索 hit (shared/open.ts): the page picks it up and clears it.
// Also the one list of the 助手 that have their own 手册 (2.1.0 P3, `OWN_BOOKS`).
import { useTabs } from "@/app/tabs";

export type Chapter = "tools" | "skills" | "prompts" | "persona" | "memo" | "sides" | "templates" | "agents" | "whole" | "presets" | "places" | "services" | "privacy" | "mcp" | "data";

/** `icon`: the library key it starts with (shared/iconLibrary.tsx); the 手册 can change its icon, name and place (HandbookPage.tsx). */
export const CHAPTERS: readonly { value: Chapter; label: string; icon: string }[] = [
  { value: "tools", label: "工具", icon: "hammer" },
  { value: "skills", label: "技能", icon: "wand-sparkles" },
  { value: "prompts", label: "提示词", icon: "scroll-text" },
  { value: "persona", label: "人格", icon: "smile" },
  { value: "memo", label: "记忆本", icon: "notebook" },
  { value: "sides", label: "子对话模板", icon: "message-square" },
  { value: "templates", label: "提示词模板", icon: "file-text" },
  { value: "agents", label: "子代理", icon: "bot" },
  { value: "whole", label: "看全文", icon: "eye" },
  { value: "presets", label: "预设", icon: "sliders-horizontal" },
  { value: "places", label: "每处的预设", icon: "pin" },
  { value: "services", label: "本机服务", icon: "hard-drive" },
  { value: "privacy", label: "隐私", icon: "lock" },
  { value: "mcp", label: "MCP", icon: "puzzle" },
  { value: "data", label: "数据", icon: "database" },
];

export const isChapter = (v: unknown): v is Chapter => CHAPTERS.some((c) => c.value === v);

/** The 助手 whose 预设, 提示词, 工具 and flow are in their own page's 手册 (2.1.0 P3, AssistantBook.tsx), not in 柚子's:
 *  the 子代理 id (handbook.rs; their prompt keys start with `<id>.`), the prompt owner (prompts.rs `OWNERS`), the page,
 *  and the tool scene only they get (tools/mod.rs `Scene::label`; a tool only these get leaves 柚子's 工具). */
export const OWN_BOOKS = [
  { id: "translate", owner: "Translator", path: "/translate/handbook", scene: null },
  { id: "pub2md", owner: "Pub2MD", path: "/pub2md/settings", scene: "Pub2MD" },
  { id: "seeker", owner: "Seeker", path: "/seeker/settings", scene: null },
  { id: "rater", owner: "Rater", path: "/rater/settings", scene: "复盘记录" },
  { id: "janitor", owner: "DevJanitor", path: "/janitor/settings", scene: "DevJanitor" },
  { id: "atlas", owner: "Atlas", path: "/atlas/handbook", scene: null },
] as const;
export type BookId = (typeof OWN_BOOKS)[number]["id"];

const OWN_IDS: readonly string[] = OWN_BOOKS.map((b) => b.id);
const OWN_OWNERS: readonly string[] = OWN_BOOKS.map((b) => b.owner);
const OWN_SCENES: readonly string[] = OWN_BOOKS.flatMap((b) => (b.scene ? [b.scene] : []));
/** Still in 柚子's 手册: a 子代理 (by id), a prompt owner, a tool (by who gets it: someone besides these 助手). */
export const inYouziBook = {
  agent: (id: string) => !OWN_IDS.includes(id),
  owner: (owner: string) => !OWN_OWNERS.includes(owner),
  tool: (who: readonly string[]) => !who.length || who.some((w) => !OWN_SCENES.includes(w)),
};

/** The state that opens an assistant's 手册 with a prompt's dialog open (AssistantBook.tsx). */
export const bookState = (prompt: string) => ({ bookPrompt: prompt });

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
    /** A prompt's dialog: in 柚子's 手册 → 提示词 (今日简报's), or in the 手册 of the 助手 it belongs to. */
    prompt: (key: string) => {
      const own = OWN_BOOKS.find((b) => key.startsWith(`${b.id}.`));
      tabs.open(own ? own.path : "/youzi/handbook", own ? bookState(key) : handbookState("prompts", key));
    },
    kb: () => tabs.open("/youzi/kb"),
    session: (id: number) => tabs.open("/youzi/chat", sessionState(id)),
    side: (id: number) => tabs.open("/youzi/sides", sideState(id)),
    message: (id: number) => tabs.open("/youzi/chat", messageState(id)),
  };
}
