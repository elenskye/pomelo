// 柚子手册 (Rust handbook.rs, tools/, prompts.rs), 技能 (skills/), 隐私 (which modules may go to cloud models) and MCP.
import { invoke } from "@tauri-apps/api/core";
import { useQuery } from "@tanstack/react-query";

/** 柚子 → 手册 → 隐私: which modules may go to cloud models. */
export type CloudData = { module: string; label: string; allowed: boolean };
/** 柚子 → 手册 → 服务, its MCP part: the read-only pomelo-mcp (switch, the lines to register it with each Agent, 「发给 MCP」 per module, recent reads newest first). */
export type McpRead = { at: string; tool: string; label: string; state: "ok" | "blocked" | "failed" | "off"; via?: "muse" };
/** Muse over HTTP (Rust mcp/remote.rs): a sign-in waiting for 允许, a client signed in (unix seconds). */
export type McpAsk = { id: string; name: string; host: string; pair: string };
export type McpGrant = { id: string; name: string; at: number; used: number };
/** tunnel: this build runs the named tunnel (the real app; else local only). url: the address to give Muse. */
export type McpRemote = { on: boolean; host: string; tunnel: boolean; url: string; state: "off" | "starting" | "on" | "failed"; error: string | null; grants: McpGrant[]; asks: McpAsk[]; pair: number };
export type McpInfo = { enabled: boolean; command: string; lines: { agent: string; line: string }[]; rules: CloudData[]; log: McpRead[]; remote: McpRemote };
/** 柚子手册 (read only; Rust youzi/tools/ and prompts.rs): every tool, prompt and 子代理 as the program has them. */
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
  /** The skills (their names, 「 · 」 between) it comes with. */
  skill: string | null;
  description: string;
  params: HandbookParam[];
  /** 自己做 / 提议: what it needs from me (name "a|b": either; `when`: only for these actions, "a|b"); a call missing a required one is told to ask (缺：…). */
  fields: HandbookField[];
  /** 常驻 / 预带 / 按需 in conversations; null for assistant-only tools. */
  loading: "常驻" | "预带" | "按需" | null;
};
type HandbookField = { name: string; label: string; required: boolean; ask?: string; when?: string };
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

export const handbookApi = {
  handbook: () => invoke<Handbook>("youzi_handbook"),
  // ---- 技能 (手册 → 技能; skills/) ----
  skills: () => invoke<Skill[]>("youzi_skills"),
  skillSet: (key: string, enabled: boolean) => invoke<Skill[]>("youzi_skill_set", { key, enabled }),
  /** One of my skills (id null: new): its SKILL.md (its name from the front matter) and the tools it ticks; one ⌘Z step. The key. */
  mySkillSave: (id: number | null, skill: string, tools: string[]) => invoke<string>("youzi_my_skill_save", { id, skill, tools }),
  mySkillDelete: (id: number) => invoke<void>("youzi_my_skill_delete", { id }),
  skillKeySave: (account: string, key: string) => invoke<Skill[]>("youzi_skill_key_save", { account, key }),
  skillKeyRemove: (account: string) => invoke<Skill[]>("youzi_skill_key_remove", { account }),
  skillContactSet: (contact: string) => invoke<Skill[]>("youzi_skill_contact_set", { contact }),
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
};

/** A skill (手册 → 技能) (rules in Rust skills/). */
export type SkillKey = { account: string; label: string; required: boolean; saved: boolean };
/** One node of a skill's flow (Rust skills/mod.rs `Flow`): a step; a check with its branch (`join`: the step it goes on at, "" = it ends there; `no`: the label of the way on down); a loop back to `back`. */
export type SkillFlowNode = { kind: "step"; text: string } | { kind: "check"; ask: string; yes: string; side: string[]; join: string; no: string } | { kind: "again"; text: string; back: string };
/** One 技能 (Rust skills/library.rs): what 柚子 uses when a question needs it, one switch each. Its tools are the 手册's with `group` = its name. */
export type Skill = {
  /** As a 子对话 ticks it (records…), or `my:<id>` for one of mine. */
  key: string;
  name: string;
  /** 插件 (the engine's, outside services, mine), else 内置. */
  plugin: boolean;
  /** A 子对话 can tick it. */
  side: boolean;
  enabled: boolean;
  ready: boolean;
  /** Its SKILL.mds (the 手册 prompt `skill.<key>`) and their flows. */
  parts: { key: string; name: string; flow: SkillFlowNode[] }[];
  keys: SkillKey[];
  /** 书影检索: sends `contact` to Wikidata / Open Library. */
  usesContact: boolean;
  contact: string | null;
  /** The engine is missing, too old or stuck, in a few words. */
  problem: string | null;
  /** Mine: its id, SKILL.md and the tools it ticks (names). */
  mine: { id: number; skill: string; tools: string[] } | null;
};
export const SKILLS_KEY = ["youzi", "skills"];
export const useSkills = () => useQuery({ queryKey: SKILLS_KEY, queryFn: handbookApi.skills });
/** 柚子手册's lists (tools, prompts, 子代理…; Rust handbook.rs). */
export const useHandbook = () => useQuery({ queryKey: HANDBOOK_KEY, queryFn: handbookApi.handbook, refetchOnMount: "always" });
