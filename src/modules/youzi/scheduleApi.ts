// 柚子's 定时任务 and 今日简报 (rules in Rust schedule.rs, brief.rs).
import { invoke } from "@tauri-apps/api/core";
import { useQuery } from "@tanstack/react-query";
import type { SkillFlowNode } from "./handbookApi";

export const scheduleApi = {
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
};

/** 定时任务 (rules in Rust schedule.rs). every: day | week | month; day: 周几 1–7 / 几号 1–31; at: "HH:MM";
 * model: a 预设 (profile:<id>) | null (= 柚子现在选的). next: "YYYY-MM-DD HH:MM" (null when off). */
type ScheduleRule = { every: "day" | "week" | "month" | "year"; day: number | null; month?: number | null; at: string };
/** target: the 子对话 its result goes into (null = the main conversation). */
export type ScheduleInput = ScheduleRule & { name: string; prompt: string; model: string | null; keepChat: boolean; target: number | null };
/** `flow`: a workflow (年度总结), drawn instead of its prompt. `keepChat`: 年度总结 keeps its conversation under 定时 (Rust schedule.rs `drop_chat`). */
export type Schedule = ScheduleInput & { targetName: string | null; id: number; enabled: boolean; builtin: string | null; flow: SkillFlowNode[] | null; next: string | null; lastSession: number | null; lastAt: string | null; running: boolean };
export const SCHEDULES_KEY = ["youzi", "schedules"];
export const useSchedules = () => useQuery({ queryKey: SCHEDULES_KEY, queryFn: scheduleApi.schedules, refetchInterval: (q) => (q.state.data?.some((s) => s.running) ? 1500 : 30_000) });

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
  phase: "writing" | null;
  /** calm | busy | good | worry | plain: the pomelo's face for an hour after `moodAt` (the brief done, UTC). */
  mood: string | null;
  moodAt: string | null;
};
export const BRIEF_KEY = ["youzi", "brief"];
export const useBrief = (enabled = true) =>
  useQuery({ queryKey: BRIEF_KEY, queryFn: scheduleApi.brief, enabled, refetchOnMount: "always", refetchInterval: (q) => (q.state.data?.state === "writing" ? 1500 : false) });
