// 定时 (柚子's subpage, 2.0 P1; rules in Rust schedule.rs): the list on the left (今日简报 first, then the tasks:
// name, when, off / running), the chosen one on the right: 名称, 什么时候, 模型 (a 模型预设, which says how it thinks), 写到 (2.0 P6:
// the main conversation or one 子对话, each run going on there; not 年度总结, which writes into Atlas), 提示词 (a
// workflow — 年度总结 — draws its flow instead, as the 手册's 技能 does), saved with 保存 (one undoable step); 打开 switch, 立即运行, 删除,
// and 下次 / 上次 (opens the conversation it wrote last). 今日简报 (brief.rs) has 打开, 模型, its 提示词 (保存 / 恢复默认; a
// setting, not undoable), 重写今天的.
import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Plus } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { formatDay, pad, toYmd, weekday } from "@/shared/dates";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { Button, PageHeader, Segmented, Switch, TextInput } from "@/shared/ui";
import { BRIEF_KEY, MAIN_KEY, SCHEDULES_KEY, youziApi, ruleText, useBrief, useSchedules, useSides, type Schedule, type ScheduleInput } from "./api";
import { ProfilePicker } from "./ModelMenu";
import { FlowChart } from "./Plugins";
import { MdField } from "@/shared/editor/MdField";
import { useYouziNav } from "./handbook/nav";
import { useOpenRequest } from "@/shared/open";

type Confirm = ReturnType<typeof useConfirm>[0];

const BLANK: ScheduleInput = { name: "", prompt: "", every: "day", day: null, month: null, at: "09:00", model: null, keepChat: false, target: null };
const DAYS = (day: number | null) => [...Array.from({ length: 28 }, (_, i) => ({ value: i + 1, label: `${i + 1} 号` })), ...(day && day > 28 && day < 31 ? [{ value: day, label: `${day} 号` }] : []), { value: 31, label: "最后一天" }];

const WEEKDAYS = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

/** "2026-10-19 09:00" → 「10 月 19 日 周一 09:00」 */
function slotText(slot: string): string {
  const [d, t] = slot.split(" ");
  return `${formatDay(d)} ${weekday(d)} ${t}`;
}

/** A stored UTC time → local 「10 月 12 日 09:00」 */
function localText(iso: string): string {
  const d = new Date(iso);
  return `${formatDay(toYmd(d))} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** 定时 (柚子's subpage): 今日简报 and the tasks on the left, the chosen one on the right. */
export function SchedulesPage() {
  const [confirm, confirmDialog] = useConfirm();
  const go = useYouziNav();
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader title="定时" />
      <div className="flex min-h-0 flex-1 px-8 pb-8">
        <div className="flex min-h-0 flex-1 rounded-card border bg-card">
          <SchedulesTab confirm={confirm} onOpenSession={go.session} />
        </div>
      </div>
      {confirmDialog}
    </div>
  );
}

function SchedulesTab(props: { confirm: Confirm; onOpenSession: (id: number) => void }) {
  const list = useSchedules().data ?? [];
  const brief = useBrief().data;
  const [selected, setSelected] = useState<number | "new" | "brief">("brief");
  // the 「做了」 line under a reply (own.rs): the 定时任务 it made or changed
  useOpenRequest((h) => setSelected(h.id));
  const current = typeof selected === "number" ? list.find((s) => s.id === selected) : undefined;
  return (
    <>
      <div className="flex w-56 shrink-0 flex-col border-r">
        <div className="min-h-0 flex-1 overflow-y-auto px-3 py-3">
          <button
            type="button"
            onClick={() => setSelected("brief")}
            className={`block w-full rounded-control px-2 py-1.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring ${selected === "brief" ? "bg-accent" : "hover:bg-muted/70"}`}
          >
            <span className={`block truncate text-sm ${brief?.enabled === false ? "text-muted-foreground" : ""}`}>今日简报</span>
            <span className="block truncate text-xs text-muted-foreground">{brief?.enabled === false ? "已关闭" : "每天"}</span>
          </button>
          {list.map((s) => (
            <button
              key={s.id}
              type="button"
              onClick={() => setSelected(s.id)}
              className={`block w-full rounded-control px-2 py-1.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring ${current?.id === s.id ? "bg-accent" : "hover:bg-muted/70"}`}
            >
              <span className={`block truncate text-sm ${s.enabled ? "" : "text-muted-foreground"}`}>{s.name}</span>
              <span className="block truncate text-xs text-muted-foreground">{s.running ? "正在运行…" : s.enabled ? ruleText(s) : "已关闭"}</span>
            </button>
          ))}
        </div>
        <div className="border-t p-2">
          <button type="button" onClick={() => setSelected("new")} className="flex items-center gap-1.5 rounded-control px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground">
            <Plus size={14} /> 新建任务
          </button>
        </div>
      </div>
      <div className="min-w-0 flex-1">
        {selected === "brief" ? (
          <BriefEditor />
        ) : selected === "new" ? (
          <ScheduleEditor key="new" schedule={null} confirm={props.confirm} onSaved={(id) => setSelected(id ?? "brief")} onOpenSession={props.onOpenSession} />
        ) : (
          current && <ScheduleEditor key={current.id} schedule={current} confirm={props.confirm} onSaved={(id) => setSelected(id ?? "brief")} onOpenSession={props.onOpenSession} />
        )}
      </div>
    </>
  );
}

function BriefEditor() {
  const qc = useQueryClient();
  const toast = useToast();
  const b = useBrief().data;
  const [draft, setDraft] = useState<string | null>(null);
  if (!b) return null;
  const text = draft ?? b.prompt;
  const dirty = draft != null && draft !== b.prompt;
  const put = (enabled: boolean, model: string | null) =>
    void youziApi.briefSet(enabled, model).then(
      (v) => qc.setQueryData(BRIEF_KEY, v),
      (e) => toast(errorText(e), "error"),
    );
  /** null = back to the built-in prompt. */
  const savePrompt = (prompt: string | null) =>
    void youziApi.briefPrompt(prompt).then(
      (v) => (qc.setQueryData(BRIEF_KEY, v), setDraft(null)),
      (e) => toast(errorText(e), "error"),
    );
  const rewrite = () =>
    void youziApi.briefWrite(true).then(
      (v) => (qc.setQueryData(BRIEF_KEY, v), toast("开始重写了")),
      (e) => toast(errorText(e), "error"),
    );
  return (
    <div className="flex h-full flex-col gap-4 p-5">
      <div className="flex items-end gap-3">
        <div className="flex min-w-0 flex-1 flex-col gap-1.5">
          <span className="text-xs text-muted-foreground">名称</span>
          <p className="py-1.5 text-sm">今日简报</p>
        </div>
        <div className="flex items-center gap-2 pb-2 text-sm">
          打开 <Switch label="打开" checked={b.enabled} onChange={(on) => put(on, b.model)} />
        </div>
      </div>
      <div className="flex flex-col gap-1.5">
        <span className="text-xs text-muted-foreground">什么时候</span>
        <p className="text-sm">每天首次打开首页时</p>
      </div>
      <div className="flex flex-col gap-1.5">
        <span className="text-xs text-muted-foreground">模型</span>
        <div className="flex items-center gap-4">
          <ProfilePicker label="模型" follow="柚子现在选的" value={b.model} onChange={(m) => put(b.enabled, m)} />
        </div>
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-1.5">
        <span className="text-xs text-muted-foreground">提示词</span>
        <MdField label="提示词" value={text} onChange={setDraft} className="min-h-0 flex-1 font-reading" />
      </div>
      <div className="flex items-center gap-2">
        <Button onClick={rewrite} disabled={!b.enabled || b.state === "writing" || dirty}>
          重写今天的
        </Button>
        <div className="flex-1" />
        {b.custom && !dirty && <Button onClick={() => savePrompt(null)}>恢复默认</Button>}
        {dirty && <Button onClick={() => setDraft(null)}>还原</Button>}
        <Button variant="primary" disabled={!dirty || !text.trim()} onClick={() => savePrompt(text)}>
          保存
        </Button>
      </div>
    </div>
  );
}

function ScheduleEditor(props: { schedule: Schedule | null; confirm: Confirm; onSaved: (id: number | null) => void; onOpenSession: (id: number) => void }) {
  const qc = useQueryClient();
  const toast = useToast();
  const s = props.schedule;
  const initial: ScheduleInput = s ? { name: s.name, prompt: s.prompt, every: s.every, day: s.day, month: s.month ?? null, at: s.at, model: s.model, keepChat: s.keepChat, target: s.target } : BLANK;
  const sides = useSides().data ?? [];
  const [form, setForm] = useState<ScheduleInput>(initial);
  const set = (p: Partial<ScheduleInput>) => setForm((f) => ({ ...f, ...p }));
  const dirty = JSON.stringify(form) !== JSON.stringify(initial);
  const refresh = () => qc.invalidateQueries({ queryKey: SCHEDULES_KEY });
  const fail = (e: unknown) => toast(errorText(e), "error");

  const save = async () => {
    try {
      const id = await youziApi.scheduleSave(s?.id ?? null, form);
      await refresh();
      props.onSaved(id);
    } catch (e) {
      fail(e);
    }
  };
  const remove = async () => {
    if (!s) return;
    if (!(await props.confirm({ title: `删除定时任务「${s.name}」？`, confirmLabel: "删除", danger: true }))) return;
    try {
      await youziApi.scheduleDelete(s.id);
      props.onSaved(null);
      await refresh();
    } catch (e) {
      fail(e);
    }
  };
  const run = async () => {
    if (!s) return;
    try {
      await youziApi.scheduleRun(s.id);
      toast("开始运行了");
      await refresh();
      void qc.invalidateQueries({ queryKey: MAIN_KEY });
    } catch (e) {
      fail(e);
    }
  };
  const enable = (on: boolean) =>
    void youziApi.scheduleEnable(s!.id, on).then(refresh, fail);

  return (
    <div className="flex h-full flex-col gap-4 p-5">
      {/* a flow taller than the room scrolls with the fields, as in the 手册's 技能 */}
      <div className="-m-1 flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-1">
        <div className="flex items-end gap-3">
          <div className="flex min-w-0 flex-1 flex-col gap-1.5">
            <span className="text-xs text-muted-foreground">名称</span>
            <TextInput aria-label="名称" value={form.name} maxLength={30} onChange={(e) => set({ name: e.target.value })} />
          </div>
          {s && (
            <div className="flex items-center gap-2 pb-2 text-sm">
              打开 <Switch label="打开" checked={s.enabled} onChange={enable} />
            </div>
          )}
        </div>
        <div className="flex flex-col gap-1.5">
          <span className="text-xs text-muted-foreground">什么时候</span>
          <div className="flex flex-wrap items-center gap-2">
            <Segmented<ScheduleInput["every"]>
              value={form.every}
              onChange={(every) =>
                set({
                  every,
                  day: every === "day" ? null : every === form.every ? form.day : 1,
                  month: every === "year" ? (form.month ?? 1) : null,
                })
              }
              options={[
                { value: "day", label: "每天" },
                { value: "week", label: "每周" },
                { value: "month", label: "每月" },
                { value: "year", label: "每年" },
              ]}
            />
            {form.every === "week" && <Dropdown<number> ariaLabel="星期几" value={form.day ?? 1} options={WEEKDAYS.map((w, i) => ({ value: i + 1, label: w }))} onChange={(day) => set({ day })} />}
            {form.every === "year" && (
              <Dropdown<number> ariaLabel="几月" value={form.month ?? 1} menuMaxHeight={280} options={Array.from({ length: 12 }, (_, i) => ({ value: i + 1, label: `${i + 1} 月` }))} onChange={(month) => set({ month })} />
            )}
            {(form.every === "month" || form.every === "year") && (
              <Dropdown<number> ariaLabel="几号" value={form.day ?? 1} menuMaxHeight={280} options={DAYS(form.day)} onChange={(day) => set({ day })} />
            )}
            <TextInput aria-label="几点" value={form.at} maxLength={5} inputMode="numeric" onChange={(e) => set({ at: e.target.value })} className="max-w-20 text-center tabular-nums" />
          </div>
        </div>
        <div className="flex flex-col gap-1.5">
          <span className="text-xs text-muted-foreground">模型</span>
          <div className="flex items-center gap-4">
            <ProfilePicker label="模型" follow="柚子现在选的" value={form.model} onChange={(model) => set({ model })} />
          </div>
        </div>
        {s?.builtin !== "yearly" && (
          <div className="flex flex-col gap-1.5">
            <span className="text-xs text-muted-foreground">写到</span>
            <div className="flex items-center gap-4">
              <Dropdown<number>
                ariaLabel="写到"
                value={form.target ?? 0}
                menuMaxHeight={280}
                options={[{ value: 0, label: "主对话" }, ...sides.map((x) => ({ value: x.id, label: x.title }))]}
                onChange={(t) => set({ target: t || null })}
              />
            </div>
          </div>
        )}
        {/* 年度总结 writes into Atlas: its conversation under 定时 stays only when asked (saved with the rest) */}
        {s?.builtin === "yearly" && (
          <div className="flex items-center gap-2 text-sm">
            留对话 <Switch label="留对话" checked={form.keepChat} onChange={(keepChat) => set({ keepChat })} />
          </div>
        )}
        {s?.flow ? (
          <div className="flex flex-col gap-1.5">
            <span className="text-xs text-muted-foreground">流程</span>
            <FlowChart flow={s.flow} />
          </div>
        ) : (
          <div className="flex min-h-40 flex-1 flex-col gap-1.5">
            <span className="text-xs text-muted-foreground">提示词</span>
            <MdField label="提示词" value={form.prompt} onChange={(prompt) => set({ prompt })} className="min-h-0 flex-1 font-reading" />
          </div>
        )}
      </div>
      {s && (
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
          {s.running ? <span>正在运行…</span> : s.next && <span>下次 {slotText(s.next)}</span>}
          {s.lastSession != null && s.lastAt && (
            <button type="button" onClick={() => props.onOpenSession(s.lastSession!)} className="rounded-control underline-offset-2 outline-none hover:text-foreground hover:underline focus-visible:ring-2 focus-visible:ring-ring">
              上次 {localText(s.lastAt)}
            </button>
          )}
        </div>
      )}
      <div className="flex items-center gap-2">
        {s && (
          <>
            <Button variant="ghost" className="text-destructive" onClick={() => void remove()}>
              删除…
            </Button>
            <Button onClick={() => void run()} disabled={s.running || dirty}>
              立即运行
            </Button>
          </>
        )}
        <div className="flex-1" />
        {s && dirty && <Button onClick={() => setForm(initial)}>还原</Button>}
        <Button variant="primary" disabled={!dirty || !form.name.trim() || !form.prompt.trim()} onClick={() => void save()}>
          保存
        </Button>
      </div>
    </div>
  );
}
