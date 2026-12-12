// 柚子's 定时任务 and 今日简报 in the browser mock (Rust youzi/schedule.rs, brief.rs).
// ---- 定时任务 (youzi/schedule.rs): rules, due + catch-up (checked every 5 s here), read-only runs ----
import { toYmd, pad, parseYmd, addDays } from "@/shared/dates";
import { ipc, type Args, pky, type PRunState, pProfileOf, pCloudOf, P_NO_PROFILE } from "./youziMock";
import { pModelNow, pBusyIn, pJoin, pNewSession, pAdd, pShow, pRun, pThinks, pSnippet, pProfileCheck } from "./youziTalkMock";
import { pDataCloud } from "./youziDataMock";
import { type PSession, type PNode, pStream } from "./youziBookMock";
type PRule = { every: "day" | "week" | "month" | "year"; day: number | null; month?: number | null; at: string };
type PSchedule = PRule & { id: number; name: string; prompt: string; model: string | null; keepChat?: boolean; target?: number | null; enabled: boolean; builtin: string | null; sortOrder: number; since: string; lastSlot: string | null };
const pLocalNow = () => {
  const d = new Date();
  return `${toYmd(d)} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
};
const pRunsOn = (r: PRule, date: string) => {
  const d = parseYmd(date);
  if (r.every === "day") return true;
  if (r.every === "week") return ((d.getDay() + 6) % 7) + 1 === (r.day ?? 1);
  const last = new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate();
  return (r.every !== "year" || d.getMonth() + 1 === (r.month ?? 1)) && d.getDate() === Math.min(r.day ?? 1, last);
};
const pSlots = (r: PRule, now: string, dir: -1 | 1) => {
  for (let i = 0; i <= 400; i++) {
    const day = addDays(now.slice(0, 10), dir * i);
    const slot = `${day} ${r.at}`;
    if (pRunsOn(r, day) && (dir < 0 ? slot <= now : slot > now)) return slot;
  }
  return `${addDays(now.slice(0, 10), dir * 401)} ${r.at}`;
};
export const pSchedules: PSchedule[] = [];
/** The built-in ones (made in `initYouzi`, as they take ids). */
export const pBuiltinSchedules = (): PSchedule[] => [
  { id: ipc.id(), name: "每周回顾", prompt: "回顾我上周（周一到周日）：做完了哪些事、还拖着没做完的、花了多少钱（主要花在哪）、找工作的投递有什么进展。分几块写，简洁；最后给这周一两条建议。", every: "week", day: 1, at: "09:00", model: null, enabled: true, builtin: "weekly", sortOrder: 0, since: pLocalNow(), lastSlot: null },
  { id: ipc.id(), name: "每月回顾", prompt: "回顾我上个月：收支和总资产的变化、读完看完的书和影视、画了多少。分几块写，简洁；和再上一个月比一比。", every: "month", day: 1, at: "09:00", model: null, enabled: true, builtin: "monthly", sortOrder: 1, since: pLocalNow(), lastSlot: null },
  { id: ipc.id(), name: "年度总结", prompt: "写我这一年的年度总结：一封写给我的信，陪我回看这一年。", every: "year", month: 12, day: 31, at: "21:00", model: "profile:sonnet-write", enabled: true, builtin: "yearly", sortOrder: 2, since: pLocalNow(), lastSlot: null },
];
// 年度总结's flow (yearly.rs `FLOW`; `cargo test skill_flows_json -- --ignored --nocapture`), drawn instead of its prompt
export const pYearlyFlow = [{"kind":"step","text":"到点或立即运行（1 月写刚过完的那一年）"},{"kind":"check","ask":"用的是云端模型？","yes":"是","side":["不许发云端的模块不读，开头说一句"],"join":"读每月的记录和对话、全年的数字和去年的信（芝麻开门不读）","no":"否"},{"kind":"step","text":"读每月的记录和对话、全年的数字和去年的信（芝麻开门不读）"},{"kind":"check","ask":"整年放得下模型的上下文？","yes":"是","side":["一次读完"],"join":"写成一封给你的信","no":"否"},{"kind":"step","text":"下一个有记录的月份"},{"kind":"check","ask":"和上次读时一样？","yes":"是","side":["用上次存的要点"],"join":"下一个有记录的月份","no":"否"},{"kind":"check","ask":"这个月太长？","yes":"是","side":["分几段读，每段先记要点"],"join":"写这个月的要点，存下来","no":"否"},{"kind":"step","text":"写这个月的要点，存下来"},{"kind":"again","text":"还有月份没读（云端 4 个一起）","back":"下一个有记录的月份"},{"kind":"check","ask":"要点加起来放不下？","yes":"是","side":["先不带去年的信；还放不下就停下"],"join":"写成一封给你的信","no":"否"},{"kind":"step","text":"写成一封给你的信"},{"kind":"step","text":"再给 Atlas 写各幕、挑引用（没成不影响信）"},{"kind":"check","ask":"「留对话」开着？","yes":"否","side":["删掉这次的对话（没写成的留着）"],"join":"主对话说一句；在 Atlas 里看小报和整封信","no":"是"},{"kind":"step","text":"主对话说一句；在 Atlas 里看小报和整封信"}];
let pScheduleRunning: number | null = null;
const pScheduleCheck = (a: Args): PRule & { name: string; prompt: string; model: string | null; keepChat: boolean; target: number | null } => {
  const name = String(a.name ?? "").trim();
  const prompt = String(a.prompt ?? "").trim();
  if (!name) throw "名称不能为空";
  if ([...name].length > 30) throw "名称太长了（最多 30 个字）";
  if (!prompt) throw "提示词不能为空";
  const every = a.every as PRule["every"];
  const day = (a.day as number | null) ?? null;
  if (every === "week" && !(day != null && day >= 1 && day <= 7)) throw "请选星期几";
  if ((every === "month" || every === "year") && !(day != null && day >= 1 && day <= 31)) throw "请选几号";
  const month = (a.month as number | null) ?? null;
  if (every === "year" && !(month != null && month >= 1 && month <= 12)) throw "请选几月";
  if (!["day", "week", "month", "year"].includes(every)) throw "请选什么时候运行";
  const m = /^(\d{1,2}):(\d{1,2})$/.exec(String(a.at ?? "").trim());
  if (!m || +m[1] > 23 || +m[2] > 59) throw "时间要写成 09:00 这样";
  const target = (a.target as number | null | undefined) ?? null;
  if (target != null && !pky.sessions.some((x) => x.id === target && x.kind === "side")) throw "只能写进一个子对话";
  return { name, prompt, every, day: every === "day" ? null : day, month: every === "year" ? month : null, at: `${pad(+m[1])}:${pad(+m[2])}`, model: (a.model as string | null)?.trim() || null, keepChat: a.keepChat === true, target };
};
const pScheduleOut = (s: PSchedule) => {
  const last = [...pky.sessions].filter((x) => x.scheduleId === s.id).sort((a, b) => b.id - a.id)[0];
  const into = pky.sessions.find((x) => x.id === s.target && x.kind === "side");
  return { id: s.id, name: s.name, prompt: s.prompt, every: s.every, day: s.day, month: s.month ?? null, at: s.at, model: s.model, keepChat: !!s.keepChat, target: into?.id ?? null, targetName: into?.title ?? null, enabled: s.enabled, builtin: s.builtin, flow: s.builtin === "yearly" ? pYearlyFlow : null, next: s.enabled ? pSlots(s, pLocalNow(), 1) : null, lastSession: last?.id ?? null, lastAt: last?.createdAt ?? null, running: pScheduleRunning === s.id };
};
/** A run: the model (started if needed), then a read-only reply in a new conversation under 定时. */
/** 年度总结 (yearly.rs): reading the year month by month (notes folded under the reply), then the year. */
/** 年度总结 (yearly.rs): a mock letter (headings, numbers, quotes) as the real one is laid out. */
const pLetter = (year: number, how: string) =>
  `**这一年的关键词**：搬家 · 慢慢读 · 重新画画 · 找方向

这是开发版的**模拟年度总结**（${how}）。这一年你过得不算轻松，但一直在往前走：春天搬了家，夏天把搁了很久的速写课捡了回来，秋天开始认真想下一份工作。

## 这一年的数字

- 笔记 312 条，共 45,213 字，有 186 天写了笔记
- 读完 12 本书，看完 20 部电影和剧
- 画完 18 节课，出行 3 次
- 和柚子聊了 85 次

## 读书观影

你读完了《三体》，给了 5 星；比去年多读了 4 本。

## 你写下的话

> 慢慢来，比较快。（3 月 12 日）
> 今天终于把第一章画完了。（7 月 2 日）

## 这一年之最

- 写笔记最多的月份：5 月（48 条）
- 打卡坚持最久的：背单词，打卡 120 天

## 写给明年

${year + 1} 年，想先把哪件事做完？`;
/** 年度总结 (yearly.rs): `whole` reads the year at once, else month by month first (notes folded under the reply). */
const pYearly = (s: PSession, msg: PNode, year: number, whole: boolean) => {
  const runId = ipc.id();
  const today = pLocalNow();
  const last = String(year) === today.slice(0, 4) ? Number(today.slice(5, 7)) : 12;
  const notes: { label: string; content: string }[] = [];
  pky.notes.set(msg.id, notes);
  const done = (state: string, error: string | null) => {
    const r = pky.runs.get(runId);
    if (!r) return;
    clearTimeout(r.timer);
    msg.state = state === "completed" ? "complete" : state;
    msg.error = error;
    if (state === "completed") {
      pky.atlas.set(msg.id, {
        label: "Atlas · 5 幕",
        content: [
          "**序章**　（模拟）这一年像一张慢慢亮起来的星图。",
          "**留下的日子**　（模拟）你把很多小事都记了下来。\n> 每天花五分钟回看今天记下的东西，比记更多东西有用。（2026 年 9 月 23 日）",
          "**几个具体时刻**　（模拟）有几天值得记住。\n> 东京（2026 年 11 月 8 日）",
          "**钱**　（模拟）花在吃和住上的最多。",
          "**终章**　（模拟）下面是给你的信。",
        ].join("\n\n"),
      });
    }
    pky.runs.delete(runId);
  };
  const run: PRunState = { id: runId, session: s.id, kind: "reply", model: pModelNow(), msg, timer: 0, done };
  pky.runs.set(runId, run);
  let m = whole ? last : 0;
  const step = () => {
    if (!pky.runs.has(runId)) return;
    if (m >= last) {
      run.reading = null;
      return void (run.timer = pStream(msg, true, "", () => {}, done, pLetter(year, whole ? "一次读完了全年的记录" : `读了 ${notes.length} 个月的要点`)));
    }
    m++;
    run.reading = { current: m, total: last, label: `正在读 ${m} 月` };
    if (m % 3 !== 2) notes.push({ label: `${m} 月`, content: `模拟要点：${year} 年 ${m} 月记了几条笔记，画完了一节课。原话「今天终于画完了」（${m} 月 2 日）。` });
    run.timer = window.setTimeout(step, 350);
  };
  run.timer = window.setTimeout(step, 300);
};
const pScheduleRun = (s: PSchedule, slot?: string) => {
  pScheduleRunning = s.id;
  // schedule.rs `route`: its profile (none or a deleted one: 柚子现在选的)
  const prof = pProfileOf(s.model);
  const cloud = pCloudOf(prof);
  let mine: number | null = null;
  let reply: PNode | null = null;
  const finish = () => {
    if (pBusyIn(mine)) return void setTimeout(finish, 500);
    if (reply) pJoin(`定时 · ${s.name}`, reply.state === "failed" ? `这次没写成：${reply.error ?? ""}` : s.builtin === "yearly" && reply.state === "complete" ? `${new Date().getFullYear()} 年的年度总结写好了，在 Atlas 里。` : reply.content.trim() ? reply.content : "这次停下了，什么都没写。", s.target ?? null);
    // schedule.rs drop_chat: 年度总结 without 留对话 drops its conversation once the letter is written (a failed one stays)
    if (s.builtin === "yearly" && !s.keepChat && reply?.state === "complete") pky.sessions = pky.sessions.filter((x) => x.id !== mine);
    pScheduleRunning = null;
  };
  const go = () => {
    const d = new Date();
    const sess = pNewSession(`${s.name} · ${d.getMonth() + 1}/${d.getDate()}`, "work");
    Object.assign(sess, { titleSource: "user", scheduled: true, scheduleId: s.id });
    pky.sessions.push(sess);
    mine = sess.id;
    const user = pAdd(sess, "user", s.prompt, null, null);
    const msg = pAdd(sess, "assistant", "", user.id, prof?.name ?? null);
    reply = msg;
    pShow(sess, msg);
    if (!cloud) (msg.state = "failed"), (msg.error = prof ? "这个预设用的模型已经被删除了，请在「柚子 → 手册 → 预设」里改一下。" : P_NO_PROFILE);
    else if (s.builtin === "yearly") pYearly(sess, msg, Number((slot ?? pLocalNow()).slice(0, 4)) - ((slot ?? pLocalNow()).slice(5, 7) === "01" ? 1 : 0), !!cloud);
    else pRun(sess, user, msg, pThinks(cloud.thinking, !!prof?.thinking), s.prompt, { onEvent: { onmessage: () => {} }, readOnly: true, model: `cloud:${cloud.id}`, profileName: prof?.name });
    finish();
  };
  go();
};
// assist.rs QuickFill with nothing filled
export const pQuickEmpty = { flow: null, amount: null, currency: null, day: null, kindId: null, note: null, refund: null, title: null, startDate: null, dueDate: null, groupId: null, goalId: null, taskType: null as string | null, rule: null as string | null, repeatTotal: null, target: null, unit: null, link: null as string | null, company: null, position: null, location: null, statusId: null, creator: null, country: null, status: null as string | null, rating: null as number | null, finishedYear: null, name: null, departOn: null as string | null, templateId: null, clear: [] as string[] };
// 今日简报 (brief.rs)
type PBriefDay = { content: string; state: "writing" | "done" | "failed"; error: string | null; modelName: string | null; leftOut: string[]; doneAt?: string };
// brief.rs `DEFAULT_PROMPT`
export const pBriefDefault = `你是柚子，用户自己的生活记录 App「柚儿园」里的助手，在帮用户写今天的简报。
- 根据读到的数据写 3～6 句话，可以分两三小段；称呼用户「你」；不要标题、不要开场白和客套话。
- 只写这几件事：今天要做的、快到期的和过期的待办（看【一步一步】）；快到的日子，还有几天或者就是今天（看【来日方长】）；该跟进的投递、正在笔试面试的（看【投石问路】）；最近两周的笔记里常在想什么，一两句，像朋友一样提一下（看【念念不忘】）；最近在写的文章，提一句写到哪了或者在想什么（看【见字如面】）。
- 笔记都带着日期，写的是记下那天的想法和心情，不代表今天。几天前的笔记里有低落、烦心的情绪，之后好几天没再记，不要当成用户现在还不开心；可以轻轻问一句最近心境有没有变化。
- 没读到的就一个字都不要提（比如没读到笔记，就不要说笔记）。
- 提到具体的事照抄它的名称；不要编，也不要建议用户去记录什么。
- 最后单独一行写今天的心情，只能是这五个之一：心情：轻松 / 心情：很忙 / 心情：有好消息 / 心情：有烦心事 / 心情：一般（看今天的事多不多、有没有好消息或烦心的事；烦心事只看今天和最近一两天的；没什么特别的就写「一般」）。`;
export const pBrief = { enabled: new URLSearchParams(location.search).get("brief") !== "off", model: null as string | null, assist: { write: "profile:sonnet-write" as string | null, fill: null as string | null }, prompt: null as string | null, writing: false, phase: null as null | "writing", days: new Map<string, PBriefDay>() };
const pBriefOut = () => {
  const day = toYmd(new Date());
  const r = pBrief.days.get(day);
  return { enabled: pBrief.enabled, model: pBrief.model, prompt: pBrief.prompt ?? pBriefDefault, custom: pBrief.prompt != null, day, content: r?.content ?? "", state: r?.state ?? "none", error: r?.error ?? null, modelName: r?.modelName ?? null, leftOut: r?.leftOut ?? [], phase: r?.state === "writing" ? pBrief.phase : null, mood: r?.content ? (new URLSearchParams(location.search).get("mood") ?? "busy") : null, moodAt: r?.state === "done" ? (r.doneAt ?? null) : null };
};
window.setInterval(() => {
  if (pScheduleRunning != null) return;
  const now = pLocalNow();
  const due = [...pSchedules].sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id).find((s) => {
    const start = [pSlots(s, s.since, -1), s.lastSlot ?? ""].sort().pop()!;
    return s.enabled && pSlots(s, now, -1) > start;
  });
  if (!due) return;
  due.lastSlot = pSlots(due, now, -1);
  pScheduleRun(due, due.lastSlot);
}, 5000);

/** The conversations' part of the global search (search_all): each with its newest matching message. */
export const pChatSearch = (q: string) => {
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const has = (t: string) => words.every((w) => t.toLowerCase().includes(w));
  const out: { sessionId: number; title: string; messageId: number | null; snippet: string | null; at: string }[] = [];
  for (const s of [...pky.sessions].sort((x, y) => y.updatedAt.localeCompare(x.updatedAt))) {
    const m = s.nodes.filter((n) => n.state !== "streaming" && has(n.content)).sort((x, y) => y.createdAt.localeCompare(x.createdAt))[0];
    if (!m && !has(s.title)) continue;
    out.push({ sessionId: s.id, title: s.title, messageId: m?.id ?? null, snippet: m ? pSnippet(m.content, words[0]) : null, at: m?.createdAt ?? s.updatedAt });
  }
  return out;
};

export const scheduleHandlers: Record<string, (a: Args) => unknown> = {
  youzi_schedules: () => [...pSchedules].sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id).map(pScheduleOut),
  youzi_schedule_save: (a) => {
    const input = pScheduleCheck(a.input as Args);
    pProfileCheck(input.model);
    const old = pSchedules.find((s) => s.id === a.id);
    if (a.id != null && !old) throw "这个定时任务已经被删除了";
    if (old) {
      const changed = old.every !== input.every || old.day !== input.day || (old.month ?? null) !== input.month || old.at !== input.at;
      Object.assign(old, input, changed ? { since: pLocalNow() } : {});
      return old.id;
    }
    const id = ipc.id();
    pSchedules.push({ ...input, id, enabled: true, builtin: null, sortOrder: Math.max(-1, ...pSchedules.map((s) => s.sortOrder)) + 1, since: pLocalNow(), lastSlot: null });
    return id;
  },
  youzi_schedule_enable: (a) => {
    const s = pSchedules.find((x) => x.id === a.id);
    if (!s) throw "这个定时任务已经被删除了";
    if (a.enabled && !s.enabled) s.since = pLocalNow();
    s.enabled = !!a.enabled;
    return null;
  },
  youzi_schedule_delete: (a) => {
    if (pScheduleRunning === a.id) throw "这个定时任务正在运行，等它写完再删除。";
    const i = pSchedules.findIndex((x) => x.id === a.id);
    if (i < 0) throw "这个定时任务已经被删除了";
    pSchedules.splice(i, 1);
    pky.sessions.forEach((x) => x.scheduleId === a.id && (x.scheduleId = null));
    return null;
  },
  youzi_schedule_run: (a) => {
    const s = pSchedules.find((x) => x.id === a.id);
    if (!s) throw "这个定时任务已经被删除了";
    if (pScheduleRunning != null) throw "有一个定时任务正在运行，等它写完再试。";
    pScheduleRun(s);
    return null;
  },
  youzi_brief: () => pBriefOut(),
  youzi_brief_write: (a) => {
    if (a.force && !pBrief.enabled) throw "今日简报关着（柚子 → 定时）。";
    const today = toYmd(new Date());
    const row = pBrief.days.get(today);
    if (!pBrief.enabled || pBrief.writing || (!a.force && row && !(row.state === "failed" && row.error === "上次没写完。"))) return pBriefOut();
    pBrief.writing = true;
    const prof = pProfileOf(pBrief.model);
    pBrief.phase = "writing";
    pBrief.days.set(today, { content: row?.content ?? "", state: "writing", error: null, modelName: null, leftOut: [] });
    setTimeout(() => {
      const leftOut = pDataCloud().filter((m) => ["todo", "days", "jobs", "notes", "articles"].includes(m.module) && !m.allowed).map((m) => m.label);
      const fail = new URLSearchParams(location.search).get("brief") === "fail";
      pBrief.days.set(today, fail
        ? { content: row?.content ?? "", state: "failed", error: "模拟：模型没能写完。", modelName: null, leftOut: [] }
        : { content: "这是开发版的**模拟简报**：今天要做的有几件，过期的先看一眼。\n\n有一份投递等了两周，可以跟进了；最近的笔记里常提到读书和换城市，那篇写换城市的文章也改了好几回。", state: "done", error: null, modelName: prof?.name ?? null, leftOut, doneAt: new Date().toISOString() });
      pBrief.writing = false;
      pBrief.phase = null;
    }, 1500);
    return pBriefOut();
  },
  youzi_brief_set: (a) => {
    const model = (a.model as string | null)?.trim() || null;
    pProfileCheck(model);
    pBrief.enabled = !!a.enabled;
    pBrief.model = model;
    return pBriefOut();
  },
};
