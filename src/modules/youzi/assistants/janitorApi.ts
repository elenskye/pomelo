// DevJanitor (Rust youzi/assistants/janitor/): the scan's result, the ring chart, cleaning, settings.
import { invoke } from "@tauri-apps/api/core";
import { toYmd } from "@/shared/dates";

type JanitorScan = { running: boolean; phase: string; files: number; bytes: number; startedAt: number; error: string | null };

export type JanitorItem = {
  id: number;
  title: string;
  paths: string[];
  size: number;
  /** Newest file inside (unix seconds; 0 = none). */
  newest: number;
  project: string | null;
  checked: boolean;
  inUse: string | null;
  protected: string | null;
  note: string | null;
  tag: string | null;
  /** Duplicates: which group. */
  dup: number | null;
};

/** `class`: the 清理 page's class (Rust rules.rs; an Agent rule's: agent). */
export type JanitorGroup = { id: string; name: string; class: string; rebuild: string | null; takes: string | null; network: boolean | null; size: number; items: JanitorItem[] };

type JanitorSummary = {
  scannedAt: number;
  took: number;
  disk: { total: number; free: number; scanned: number; system: number } | null;
  trash: { size: number; count: number };
  docker: { size: number; parts: { name: string; size: number; reclaimable: number }[] | null } | null;
  denied: number;
  fullDiskAccess: boolean;
  files: number;
};

export type JanitorOverview = {
  mode: "real" | "sandbox";
  home: string;
  scan: JanitorScan;
  summary: JanitorSummary | null;
  categories: JanitorGroup[];
  groups: JanitorGroup[];
  cleanable: number;
};

export type JanitorRing = { path: string; name: string; kind: "disk" | "dir" | "file" | "system"; size: number; files: number; denied: number; newest: number; rest: number; children: JanitorRing[] };
type JanitorRingView = { node: JanitorRing; crumbs: [string, string][] };

/** One row of a 开发环境 (Rust janitor/env.rs). `part`: inside another row, not added to the size. */
export type JanitorEnvItem = { title: string; version: string | null; path: string | null; size: number; by: string | null; default: boolean; packages: number | null; top: [string, number][]; tag: string | null; part: boolean; protected: string | null; admin: boolean; newest: number; unit: string | null };
/** `class`: the 环境 page's section (Rust env.rs). */
export type JanitorEnv = { id: string; name: string; class: string; size: number; note: string | null; items: JanitorEnvItem[] };

export type JanitorOutcome = { freed: number; done: number; failed: [string, string][] };
type JanitorMemory = { total: number; used: number; pressure: "normal" | "warn" | "critical"; top: { name: string; bytes: number }[] };
type JanitorCategory = { id: string; name: string; rebuild: string; takes: string; network: boolean; download: boolean; class: string };
/** `names`: my names for the built-in categories (id → name). */
export type JanitorSettings = { off: string[]; staleDays: number; agent?: JanitorChoice; names?: Record<string, string> };
/** What the Agent is told: the SKILL (mine to rewrite; `custom`: it's mine) and the rest, written each time. */
export type JanitorPrompt = { skill: string; custom: boolean; head: string; situation: string };
type JanitorSettingsView = { settings: JanitorSettings; categories: JanitorCategory[]; rules: JanitorRule[] };

/** The Agent's rules in 一键清理 (janitor/agent.rs `Rule`). */
export type JanitorRule = { id: number; name: string; pattern: string; recognize: string; rebuild: string; checked: boolean; createdAt: string };

/** `to`: a move on the drive (relative to its root); `note`: what else to know. */
type JanitorTrashItem = { path: string; to: string | null; why: string; size: number; protected: string | null; note: string | null; kind: string; done: boolean; error: string | null };
/** A task card's task (Rust backup/cards.rs `TaskPlan`): what its folders compare to when proposed (`same` null: the drive wasn't in). */
type JanitorTaskPlan = { id: number | null; source: string; target: string; why: string; same: number | null; new: number; changed: number; moved: number; archived: number; was: [string, string] | null };
/** One of the Agent's cards (janitor/agent.rs `Card`): trash | command | rule; 备份 (backup/cards.rs): move | drive_trash (until 1.1.2) | task (until 1.1.1). */
export type JanitorCard = {
  id: number;
  runId: number;
  kind: "trash" | "command" | "rule" | "move" | "drive_trash" | "task";
  state: "pending" | "running" | "done" | "failed" | "stopped" | "cancelled";
  title: string;
  items: JanitorTrashItem[];
  command: string;
  what: string;
  deletes: string;
  recoverable: string;
  frees: string;
  sudo: boolean;
  protected: string | null;
  rule: JanitorRule | null;
  matches: number;
  matchSize: number;
  output: string;
  code: number | null;
  error: string | null;
  /** A backup card: the drive's UUID. */
  drive: string | null;
  task: JanitorTaskPlan | null;
};
/** The Agent's 预设 (null: 柚子现在选的). */
export type JanitorChoice = { model: string | null };
type JanitorAgent = { session: number; choice: JanitorChoice };

export const JANITOR_KEY = ["janitor"] as const;
/** The Agent's conversation and 预设 (its tab, and its 手册's picker). */
export const AGENT_KEY = [...JANITOR_KEY, "agent"];

export const janitorApi = {
  overview: () => invoke<JanitorOverview>("janitor_overview"),
  scan: (force: boolean) => invoke<JanitorScan>("janitor_scan", { force }),
  stop: () => invoke<void>("janitor_stop"),
  ring: (path: string) => invoke<JanitorRingView | null>("janitor_ring", { path }),
  clean: (ids: number[]) => invoke<JanitorOutcome>("janitor_clean", { ids }),
  trash: (ids: number[], protectedOk: boolean) => invoke<JanitorOutcome>("janitor_trash", { ids, protectedOk }),
  emptyTrash: () => invoke<JanitorOutcome>("janitor_empty_trash"),
  memory: () => invoke<JanitorMemory>("janitor_memory"),
  envs: () => invoke<JanitorEnv[]>("janitor_envs"),
  reveal: (path: string) => invoke<void>("janitor_reveal", { path }),
  settings: () => invoke<JanitorSettingsView>("janitor_settings"),
  settingsSet: (settings: JanitorSettings) => invoke<JanitorSettingsView>("janitor_settings_set", { settings }),
  openPrivacy: () => invoke<void>("janitor_open_privacy"),
  ruleDelete: (id: number) => invoke<JanitorSettingsView>("janitor_rule_delete", { id }),
  ruleRename: (id: number, name: string) => invoke<JanitorSettingsView>("janitor_rule_rename", { id, name }),
  agent: () => invoke<JanitorAgent>("janitor_agent"),
  agentNew: () => invoke<JanitorAgent>("janitor_agent_new"),
  agentSet: (choice: JanitorChoice) => invoke<JanitorAgent>("janitor_agent_set", { choice }),
  agentPrompt: () => invoke<JanitorPrompt>("janitor_agent_prompt"),
  /** null: back to the built-in SKILL. */
  card: (id: number) => invoke<JanitorCard>("janitor_card", { id }),
  cardTrash: (id: number, picked: number[], protectedOk: boolean) => invoke<JanitorCard>("janitor_card_trash", { id, picked, protectedOk }),
  cardRun: (id: number, protectedOk: boolean) => invoke<JanitorCard>("janitor_card_run", { id, protectedOk }),
  cardStop: (id: number) => invoke<JanitorCard>("janitor_card_stop", { id }),
  cardRule: (id: number) => invoke<JanitorCard>("janitor_card_rule", { id }),
  cardCancel: (id: number) => invoke<JanitorCard>("janitor_card_cancel", { id }),
  /** A backup card: its picked items (a task card: all of it). */
  cardBackup: (id: number, picked: number[]) => invoke<JanitorCard>("janitor_card_backup", { id, picked }),
};

/** Decimal, as Finder counts: 12.3 GB, 420 MB. */
export function bytes(n: number): string {
  if (n >= 1e12) return `${(n / 1e12).toFixed(1)} TB`;
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 1e6) return `${n >= 1e8 ? Math.round(n / 1e6) : (n / 1e6).toFixed(1)} MB`;
  if (n >= 1e3) return `${Math.round(n / 1e3)} KB`;
  return `${n} B`;
}

/** 「今天」「3 天前」「2 个月前」「1 年前」 (unix seconds; 0 = nothing). */
export function ago(t: number): string {
  if (!t) return "—";
  const days = Math.floor((Date.now() / 1000 - t) / 86400);
  if (days < 1) return "今天";
  if (days < 31) return `${days} 天前`;
  if (days < 365) return `${Math.floor(days / 30)} 个月前`;
  return `${Math.floor(days / 365)} 年前`;
}

export const dayOf = (t: number) => toYmd(new Date(t * 1000));

// ---- 备份 (Rust janitor/backup/) ----

type BackupRow = { path: string; size: number; mtime: number };
type BackupMove = { from: string; to: string; size: number };
type BackupHeld = { path: string; size: number; why: string };
/** A group of a comparison: how many, how big, the first 300. */
type BackupGroup<T> = { count: number; bytes: number; rows: T[] };
export type BackupDiff = { new: BackupGroup<BackupRow>; changed: BackupGroup<BackupRow>; moved: BackupGroup<BackupMove>; held: BackupGroup<BackupHeld>; recent: BackupGroup<BackupRow>; archived: BackupGroup<BackupRow>; same: number; sameBytes: number; denied: string[] };
/** One folder backed up (the 清单 makes them): `source` in ~/Downloads (virtual in the sandbox), `target` the drive folder of its name. */
export type BackupTask = { id: number; source: string; target: string; last: string | null; diff: BackupDiff | null; problem: string | null };
type BackupDrive = { uuid: string; name: string; connected: boolean; fs: string | null; total: number; free: number; path: string | null };
/** A top folder in the 清单 (on the drive and/or in ~/Downloads); `files` / `bytes` once compared. */
export type BackupListRow = { name: string; onDrive: boolean; onMac: boolean; picked: boolean; files: number | null; bytes: number | null };
type BackupVolume = { name: string; uuid: string; fs: string; total: number; free: number };
/** A run; `ends` counts the runs ended this session (a new one: pop `ended`). */
type BackupRun = { running: boolean; filesTotal: number; filesDone: number; bytesTotal: number; bytesDone: number; task: string; current: string; ended: string | null; ends: number };
type BackupRunTask = { id: number; source: string; target: string; files: number; bytes: number; updated: number; done: boolean };
export type BackupRecord = { id: number; dest: "drive" | "pikpak"; drive: string; status: "running" | "done" | "stopped" | "failed"; tasks: BackupRunTask[]; files: number; bytes: number; errors: [string, string][]; note: string | null; startedAt: string; finishedAt: string | null };
/** 柚子's last look (Rust backup/look.rs): its reply and cards; `stale`: the clues changed since. */
export type BackupLook = { at: number; state: "running" | "done" | "failed"; text: string; error: string | null; cards: JanitorCard[]; stale: boolean };
type CloudItem = { path: string; size: number };
/** A picked drive folder against PikPak (by the names files get there: : ? * … as _): `new` / `changed` go up (PikPak's old copy into ARCHIVE), `moved` are moved up there (`from` relative to the folder, or `/<top>/…`), `extra` only PikPak has (into ARCHIVE), `clash` drive files that would share a name there (the folder doesn't sync until one is renamed). */
export type CloudDiff = { same: number; sameBytes: number; new: BackupGroup<CloudItem>; changed: BackupGroup<CloudItem>; moved: BackupGroup<BackupMove>; extra: BackupGroup<CloudItem>; clash: BackupGroup<CloudItem> };
export type CloudFolder = { name: string; last: string | null; diff: CloudDiff | null };
/** PikPak (Rust backup/pikpak.rs): the account, where the drive goes, the limit (MB/s, 0: none), how each picked folder compares, a sync's progress; `waiting`: why none can run; `ends`: syncs ended this session. */
export type PikPakView = { installed: boolean; account: string | null; folder: string; limit: number; running: boolean; syncing: string[]; checking: boolean; bytes: number; totalBytes: number; files: number; totalFiles: number; deletes: number; speed: number; eta: number; current: string[]; ended: string | null; ends: number; waiting: string | null; used: number | null; total: number | null; comparing: boolean; comparedAt: number | null; missing: boolean; error: string | null; folders: CloudFolder[] };
export type BackupOverview = { mode: "real" | "sandbox"; home: string; drive: BackupDrive | null; volumes: BackupVolume[]; tasks: BackupTask[]; comparing: boolean; comparedAt: number | null; run: BackupRun; runs: BackupRecord[]; look: BackupLook | null; pikpak: PikPakView; list: BackupListRow[] };

export const BACKUP_KEY = [...JANITOR_KEY, "backup"];

export const backupApi = {
  overview: () => invoke<BackupOverview>("janitor_backup_overview"),
  compare: () => invoke<BackupOverview>("janitor_backup_compare"),
  /** null: forget the drive. */
  drive: (uuid: string | null) => invoke<BackupOverview>("janitor_backup_drive", { uuid }),
  /** 清单: a top folder ticked (backed up) or not. */
  pick: (name: string, on: boolean) => invoke<BackupOverview>("janitor_backup_pick", { name, on }),
  start: (ids: number[]) => invoke<BackupOverview>("janitor_backup_start", { ids }),
  stop: () => invoke<void>("janitor_backup_stop"),
  /** Deletes a record (not one still running). */
  forget: (id: number) => invoke<BackupOverview>("janitor_backup_forget", { id }),
  /** Renames on the drive the moves picked (by their path on the Mac). */
  move: (id: number, paths: string[]) => invoke<{ done: number; failed: [string, string][]; overview: BackupOverview }>("janitor_backup_move", { id, paths }),
  /** 柚子看一眼: the Agent looks now. */
  look: () => invoke<BackupOverview>("janitor_backup_look"),
  pikpakLogin: (account: string, password: string, folder: string) => invoke<BackupOverview>("janitor_pikpak_login", { account, password, folder }),
  pikpakLogout: () => invoke<BackupOverview>("janitor_pikpak_logout"),
  pikpakSet: (folder: string, limit: number) => invoke<BackupOverview>("janitor_pikpak_set", { folder, limit }),
  pikpakStop: () => invoke<void>("janitor_pikpak_stop"),
  /** 开始同步: the picked drive folders ticked (by name). */
  pikpakStart: (tops: string[]) => invoke<BackupOverview>("janitor_pikpak_start", { tops }),
};
