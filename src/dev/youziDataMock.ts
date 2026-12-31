// 柚子 reading Pomelo's data and proposing writes in the browser mock (Rust youzi/data.rs, youzi/act/).
// ---- lookups (youzi/data.rs, its mock_calls / mock_answer): a few views for real, the rest generic ----
import { pky, ipc, pOnCloud, type Args, youziHandlers, type PArtifact } from "./youziMock";
import type { Cur, FEntry } from "./financeMock";
import { addDays, toYmd } from "@/shared/dates";
import { pkb } from "./youziKbMock";
import type { PItem } from "./packingMock";
import type { TTask } from "./todoMock";
import type { Row } from "./mockCore";
import { bm } from "./bookmarksMock";
import { dy } from "./daysMock";
import { type PSetup, pTickName, pWork } from "./youziBookMock";
export type PQuery = { module: string | null; label: string; state: string; result: string; records: { module: string; kind: string; id: number; title: string; day?: string }[] };
export const P_MODULES: [string, string, boolean][] = [
  ["todo", "一步一步", true], ["books", "摸鱼读读", true], ["films", "好奇看看", true], ["games", "玩物有志", true], ["drawing", "随意画画", true],
  ["packing", "出门走走", true], ["finance", "钱来钱往", false], ["jobs", "投石问路", true], ["notes", "念念不忘", true], ["articles", "见字如面", true],
  ["days", "来日方长", true], ["bookmarks", "一网打尽", true], ["site", "呦呦漫游", true], ["janitor", "DevJanitor", true],
];
/** data.rs `cloud_settings`: 钱来钱往 in two parts (资产 keeps the old switch). */
export const pDataCloud = () => pRules(pky.dataCloud, true);
/** data.rs `rules`: 「发给云端」 (with the help-only modules) or 「发给 MCP」 (without), same defaults. */
export const pRules = (saved: Map<string, boolean>, help: boolean) => [
  ...P_MODULES.filter(([module]) => help || (module !== "site" && module !== "janitor")).flatMap(([module, label, def]) =>
    module === "finance"
      ? [
          { module: "finance/flow", label: "钱来钱往 · 收支", allowed: saved.get("finance/flow") ?? true },
          { module: "finance/assets", label: "钱来钱往 · 资产", allowed: saved.get("finance/assets") ?? saved.get("finance") ?? false },
        ]
      : [{ module, label, allowed: saved.get(module) ?? def }],
  ),
  ...ipc.cm.mods.map((m) => ({ module: ipc.cKey(m), label: m.name, allowed: saved.get(ipc.cKey(m)) ?? true })),
];
/** data.rs `cloud_key`: 钱来钱往 by part (account / assets → 资产). */
/** 柚子 → 手册 → 服务, its MCP part (mcp.rs): the switch, 「发给 MCP」 (its own, youzi 55 copied 发给云端 into it), a few past reads. */
export const pMcp = {
  enabled: false,
  allowed: new Map<string, boolean>(),
  // Muse (mcp/remote.rs): the first time on lists the modules to confirm; 连接 opens 2 minutes, a sign-in comes 3 s later
  remote: { on: false, host: "mcp.example.com", confirmed: null as string[] | null, pairUntil: 0, asks: [] as { id: string; name: string; host: string; pair: string }[], grants: [{ id: "g1", name: "Muse", at: 1796700000, used: 1796780000 }] },
};
export const pMcpInfo = () => {
  const d = ipc.mockToday();
  return {
    enabled: pMcp.enabled,
    command: "/Applications/Pomelo OS.app/Contents/MacOS/pomelo-mcp",
    lines: [
      { agent: "Claude Code", line: `claude mcp add pomelo -- "/Applications/Pomelo OS.app/Contents/MacOS/pomelo-mcp"` },
      { agent: "Muse Code", line: `muse mcp add pomelo -- "/Applications/Pomelo OS.app/Contents/MacOS/pomelo-mcp"` },
    ],
    rules: pRules(pMcp.allowed, false),
    log: [
      { at: `${d} 15:06:30`, tool: "pomelo_delete", label: "摸鱼读读 · 删除书《长夜》", state: "deleted", via: "muse" },
      { at: `${d} 15:05:12`, tool: "pomelo_delete", label: "摸鱼读读 · 删除书《长夜》", state: "asked", via: "muse" },
      { at: `${d} 15:03:20`, tool: "pomelo_write_task", label: "一步一步 · 新任务「交房租」", state: "wrote", via: "muse" },
      { at: `${d} 15:02:48`, tool: "pomelo_todo", label: "一步一步 · 今天（1 件要做，过期 0 件）", state: "ok", via: "muse" },
      { at: `${d} 14:46:12`, tool: "pomelo_media", label: "玩物有志 · 统计（3 个）", state: "ok" },
      { at: `${d} 14:40:11`, tool: "pomelo_books", label: "摸鱼读读 · 全部（3 本）", state: "ok" },
      { at: `${d} 14:32:08`, tool: "pomelo_read", label: "一步一步 · 今天", state: "ok" },
      { at: `${d} 14:31:55`, tool: "pomelo_read", label: "钱来钱往 · 资产", state: "blocked" },
      { at: `${d} 11:04:17`, tool: "pomelo_search", label: "搜索 · 年终总结", state: "failed" },
      { at: `${d} 09:12:40`, tool: "pomelo_read", label: "来日方长 · 本月", state: "off" },
    ],
    remote: { on: pMcp.remote.on, host: pMcp.remote.host, tunnel: true, url: pMcp.remote.on ? `https://${pMcp.remote.host}/mcp` : "", state: pMcp.remote.on ? "on" : "off", error: null, grants: pMcp.remote.grants, asks: pMcp.remote.asks, pair: Math.max(0, Math.ceil((pMcp.remote.pairUntil - Date.now()) / 1000)) },
  };
};
const pPart = (module: string, kind = "") => (module !== "finance" ? module : ["account", "assets"].includes(kind) ? "finance/assets" : "finance/flow");
/** May go to the selected model. */
export const pSends = (module: string, kind = "") => !pOnCloud() || pDataCloud().find((x) => x.module === pPart(module, kind))?.allowed !== false;
export const pPartLabel = (module: string, kind = "") => pDataCloud().find((x) => x.module === pPart(module, kind))?.label ?? P_MODULES.find((m) => m[0] === module)?.[1] ?? module;
const pMoney = (cents: number, cur: Cur = "CNY") => {
  const sym = { CNY: "¥", SGD: "S$", HKD: "HK$", USD: "US$", JPY: "JP¥" }[cur];
  const a = Math.abs(cents);
  const units = Math.floor(a / 100).toLocaleString("en-US");
  return `${cents < 0 ? "-" : ""}${sym}${units}${a % 100 ? "." + String(a % 100).padStart(2, "0") : ""}`;
};
const pMd = (d: string) => `${Number(d.slice(5, 7))} 月 ${Number(d.slice(8))} 日`;
const pSpan = (from: string, to: string) => (from.slice(0, 4) === to.slice(0, 4) ? `${from.slice(0, 4)} 年 ${pMd(from)} – ${pMd(to)}` : `${from.slice(0, 4)} 年 ${pMd(from)} – ${to.slice(0, 4)} 年 ${pMd(to)}`);
export const pMockCalls = (q: string): [string, Record<string, string>][] => {
  const has = (...w: string[]) => w.some((x) => q.includes(x));
  const out: [string, Record<string, string>][] = [];
  if (has("跟进")) out.push(["jobs", { view: "follow_up" }]);
  else if (has("进展")) out.push(["jobs", { view: "moves" }]);
  else if (has("漏斗", "投递")) out.push(["jobs", { view: "stats" }]);
  if (has("资产")) out.push(["finance", { view: "assets" }]);
  else if (has("花", "支出", "钱")) out.push(["finance", { view: "entries" }]);
  if (has("拖", "没动")) out.push(["todo", { view: "stuck" }]);
  else if (has("待办", "做完", "任务")) out.push(["todo", { view: q.includes("今天") ? "today" : "done" }]);
  if (has("书")) out.push(["pomelo_media", { kind: "books", view: has("推荐") ? "taste" : "list" }]);
  if (has("电影", "剧", "片")) out.push(["pomelo_media", { kind: "films", view: has("推荐") ? "taste" : "list" }]);
  if (has("游戏")) out.push(["pomelo_media", { kind: "games", view: has("推荐") ? "taste" : "list" }]);
  if (has("画")) out.push(["drawing", { view: "courses" }]);
  if (has("生日", "礼物")) out.push(["days", { view: "list", kind: "birthday" }]);
  else if (has("纪念日", "证件", "到期", "日子")) out.push(["days", { view: "soon" }]);
  if (has("出门", "行李", "漏带")) out.push(["packing", { view: "trip" }]);
  if (has("清单")) out.push(["lists", { view: "lists" }]);
  if (has("进度")) out.push(["progress", { view: "overview" }]);
  if (has("记过", "关于", "提到过")) out.push(["search", { query: q.split("关于")[1]?.split(/[记的？?]/)[0]?.trim() || q.trim() }]);
  else if (has("笔记")) out.push(["notes", { view: "recent" }]);
  const hidden = (ipc.settings.get("ui.module_hidden") as string[] | undefined) ?? [];
  return out.filter(([m, args]) => m === "search" || !hidden.includes(m === "pomelo_media" ? args.kind : m));
};
/** pomelo_lists / pomelo_progress (data.rs made_run), roughly: every made module of the template, none hidden. */
const pMadeLookup = (template: "list" | "progress"): PQuery => {
  const hidden = (ipc.settings.get("ui.module_hidden") as string[] | undefined) ?? [];
  const mods = ipc.cm.mods.filter((m) => m.template === template && !hidden.includes(ipc.cKey(m)));
  const label = template === "list" ? "五花八门" : "循序渐进";
  const lines =
    template === "list"
      ? mods.map((m) => `- ${m.name}（${ipc.cm.items.filter((i) => i.moduleId === m.id).length} 条）：字段 名称、${ipc.cm.fields.filter((f) => f.moduleId === m.id).map((f) => f.name).join("、")}`)
      : mods.flatMap((m) => [`${m.name}（${m.courseWord} → ${m.lessonWord}）：`, ...ipc.cm.courses.filter((c) => c.moduleId === m.id).map((c) => { const o = ipc.cCourseOut(c); return `- ${c.name}：完成 ${o.done} / ${o.total} ${m.lessonWord}`; })]);
  return { module: template, label: `${label} · ${template === "list" ? "清单" : "进度"}（${mods.length} 个）`, state: "ok", result: lines.join("\n"), records: [] };
};
export const pLookup = (module: string, args: Record<string, string>): PQuery => {
  if (module === "pomelo_media") {
    if (!["books", "films", "games"].includes(args.kind)) return { module: null, label: "没有这个查询", state: "failed", result: "没有查：kind 只能是 books / films / games。", records: [] };
    module = args.kind;
  }
  if (module === "lists" || module === "progress") return pMadeLookup(module === "lists" ? "list" : "progress");
  const label = P_MODULES.find((m) => m[0] === module)![1];
  const today = ipc.mockToday();
  if (!pSends(module, args.view)) {
    const part = pPartLabel(module, args.view);
    return { module: pPart(module, args.view), label: `${part} · 不发给云端，没看`, state: "blocked", result: `没有查：${part}的数据不发给云端模型。请在回答开头写明「${part}不发给云端，这部分没看」。`, records: [] };
  }
  const q = (l: string, lines: string[], records: PQuery["records"] = []): PQuery => ({ module, label: `${label} · ${l}`, state: "ok", result: lines.join("\n"), records });
  if (module === "jobs" && args.view === "follow_up") {
    const js = (ipc.jobHandlers.jobs_list({}) as ReturnType<typeof ipc.jobOut>[]).filter((j) => j.stage === "applied" && j.waitingDays !== null);
    const sunday = addDays(addDays(today, 1 - ipc.isoWeekday(today)), 6);
    const now = js.filter((j) => j.followUp).sort((a, b) => b.waitingDays! - a.waitingDays!);
    const soon = js.filter((j) => !j.followUp && addDays(today, 14 - j.waitingDays!) <= sunday);
    const line = (j: ReturnType<typeof ipc.jobOut>) => `- ${j.position ? `${j.company} · ${j.position}` : j.company}${j.location ? ` · ${j.location}` : ""}：等了 ${j.waitingDays} 天`;
    const rec = (j: ReturnType<typeof ipc.jobOut>) => ({ module: "jobs", kind: "job", id: j.id, title: j.position ? `${j.company} · ${j.position}` : j.company });
    return q(
      `该跟进的投递（${now.length} 份${soon.length ? `，本周还有 ${soon.length} 份` : ""}）`,
      [`今天 ${today}。在等回音的投递，离那一步（或上次跟进）满 14 天就该跟进。现在该跟进 ${now.length} 份；本周内（到 ${sunday}）还会到期 ${soon.length} 份。`, now.length ? "现在该跟进：" : "现在该跟进：没有", ...now.map(line), soon.length ? "本周内会到期：" : "本周内会到期：没有", ...soon.map((j) => `${line(j)}，${addDays(today, 14 - j.waitingDays!)} 到期`)],
      [...now, ...soon].map(rec),
    );
  }
  if (module === "jobs") {
    const st = ipc.jobHandlers.job_stats({}) as { applied: number; thisWeek: number; ongoing: number; got: number; funnel: { name: string; have: number; done: number }[] };
    return q("统计", [`今天 ${today}。投出 ${st.applied} 份（有投递日期的），本周投了 ${st.thisWeek} 份，进行中 ${st.ongoing} 份，拿到 ${st.got} 份。`, "漏斗（只看至少勾了一步的投递）：", ...st.funnel.map((x) => `- ${x.name}：${x.done} / ${x.have} 份（勾上的 / 时间线上有这一步的）`)]);
  }
  if (module === "finance" && args.view === "assets") {
    const from = addDays(today, -182);
    const ts = ipc.assetsOut().totals.filter((t) => t.day >= from && t.day <= today);
    const full = ts.filter((t) => t.totalCny !== null);
    const head = [`总资产 = 每次更新余额那天各账户最近的余额按汇率折成人民币。${pSpan(from, today)}（${from} 至 ${today}）更新过 ${ts.length} 次。`];
    if (full.length) {
      const [a, b] = [full[0], full[full.length - 1]];
      head.push(`最早 ${a.day} ${pMoney(a.totalCny!)}，最近 ${b.day} ${pMoney(b.totalCny!)}，变化 ${b.totalCny! >= a.totalCny! ? "+" : ""}${pMoney(b.totalCny! - a.totalCny!)}。`);
    }
    return q(`总资产 ${pSpan(from, today)}（${ts.length} 次更新）`, [...head, "每次更新的总资产：", ...ts.map((t) => (t.totalCny === null ? `- ${t.day} 缺汇率，没算总数` : `- ${t.day} ${pMoney(t.totalCny)}`))]);
  }
  if (module === "finance") {
    const from = `${today.slice(0, 7)}-01`;
    const es = ipc.fin.entries.filter((e) => e.flow === "out" && e.day <= today && (e.endDay ?? e.day) >= from);
    const name = (e: FEntry) => ipc.kinds.find((k) => k.id === e.kindId)?.name ?? "未分类";
    return q(`${pSpan(from, today)}支出（${es.length} 笔）`, [`${pSpan(from, today)}（${from} 至 ${today}）支出 ${es.length} 笔。`, ...es.map((e) => `- ${e.day} 支出 ${name(e)} ${pMoney(e.amount, e.currency)}${e.note ? ` · ${e.note}` : ""}`)], es.map((e) => ({ module: "finance", kind: "entry", id: e.id, title: e.note ?? name(e), day: e.day })));
  }
  if (module === "days") {
    const all = ipc.daysList();
    const list = args.view === "list" ? all.filter((d) => !args.kind || d.kind === args.kind) : all.filter((d) => d.soon || (d.days >= 0 && d.days <= 60));
    const when = (d: ReturnType<typeof ipc.dayOut>) => (d.days === 0 ? "就是今天" : d.days > 0 ? `还有 ${d.days} 天` : d.kind === "document" ? `已过期 ${-d.days} 天` : `已经 ${-d.days} 天`);
    return q(args.view === "list" ? `日子（${list.length} 个）` : `快到的日子（${list.filter((d) => d.soon).length} 个）`, [`今天 ${today}。`, ...list.map((d) => `- ${d.name}：${d.next} · ${when(d)}`)], list.map((d) => ({ module: "days", kind: "day", id: d.id, title: d.name })));
  }
  return q("模拟查询", [`（浏览器模拟没有实现${label}的这个查询：${JSON.stringify(args)}）`]);
};
/** data.rs page_query, roughly: 投递 in full, other records by id, the rest where only. */
export type PPage = { module: string; page: string | null; filter: string | null; record: { kind: string; id: number } | null; selected: { kind: string; id: number }[] };
export const pPage = (c: PPage | null | undefined): PQuery | null => {
  if (!c || c.module === "vault" || c.module === "youzi") return null;
  const label = c.module === "home" ? "首页" : c.module === "settings" ? "设置" : (P_MODULES.find((m) => m[0] === c.module)?.[1] ?? null);
  if (!label) return null;
  const place = c.page ? `${label} · ${c.page}` : label;
  const part = c.page === "资产" || (c.page === "报表" && c.filter?.startsWith("资产")) ? "assets" : "entries";
  const blocked = P_MODULES.some((m) => m[0] === c.module) && !pSends(c.module, part);
  if (blocked) return { module: c.module, label: `${place}（不发给云端，只带了在哪一页）`, state: "blocked", result: `页面：${place}`, records: [] };
  const lines = [`页面：${place}`, ...(c.filter ? [`筛选：${c.filter}`] : [])];
  let title: string | null = null;
  const records: PQuery["records"] = [];
  if (c.record?.kind === "job") {
    const j = (ipc.jobHandlers.jobs_list({}) as ReturnType<typeof ipc.jobOut>[]).find((x) => x.id === c.record!.id);
    if (j) {
      const t = j.position ? `${j.company} · ${j.position}` : j.company;
      title = `投递：${t}`;
      const tl = j.steps.map((x) => `${ipc.jStatus(x.statusId).name} ${x.done ? (x.doneOn ?? "✓") : "—"}`).join(" → ");
      lines.push(`打开的投递：\n投递：${t}\n现在：${j.statusId !== null ? ipc.jStatus(j.statusId).name : "想投"}\n时间线：${tl}${j.waitingDays !== null ? `\n跟进：等了 ${j.waitingDays} 天${j.followUp ? "，该跟进了（满 14 天）" : ""}` : ""}`);
      records.push({ module: "jobs", kind: "job", id: j.id, title: t });
    }
  } else if (c.record) {
    title = `${c.record.kind} #${c.record.id}`;
    lines.push(`打开的记录：（浏览器模拟只写编号）${c.record.kind} #${c.record.id}`);
  }
  if (c.selected.length) {
    title ??= `${label} · 选中的 ${c.selected.length} 条`;
    lines.push(`选中的 ${c.selected.length} 条：${c.selected.map((x) => `#${x.id}`).join("、")}`);
  }
  return { module: c.module, label: title ?? [place, c.filter].filter(Boolean).join(" · "), state: "ok", result: lines.join("\n"), records };
};
// ---- 柚子 proposes writes into a card (youzi/act: mod.rs mock_calls, make.rs, ops.rs, card.rs) ----
export type PWritten = { module: string; kind: string; id: number; parent: number | null; day: string | null; gone: boolean; before?: string | null };
export type PField = { label: string; before?: string; after: string; long?: boolean };
type POp = { op: string } & Record<string, unknown>;
export type PChoice = { title: string; fields: PField[]; op: POp };
export type PSideItem = { name: string; prompt: string; icon: string | null; setup: PSetup };
type PCardItem = { position: number; tool: string; module: string; label: string; title: string; fields: PField[]; options: PChoice[] | null; chosen: number | null; checked: boolean; written: PWritten | null; op: POp; side?: PSideItem };
/** act/delete.rs `One`; a delete's op holds them with judged and notes. */
type PDoom = { kind: string; id: number; title: string; why?: string; along?: string };
/** act/side.rs `fields` */
export const pSideFields = (x: PSideItem): PField[] => {
  const on = [x.setup.persona && "柚子的人格", x.setup.memoRead && "读记忆", x.setup.memoWrite && "写记忆"].filter(Boolean).join("、");
  const libs = x.setup.libraries.map((l) => pkb.libraries.find((y) => y.id === l)?.name).filter(Boolean).join("、");
  return [
    ...(x.prompt ? [{ label: "提示词", after: x.prompt, long: true }] : []),
    ...(on ? [{ label: "开着", after: on }] : []),
    ...(x.setup.tools.length ? [{ label: "技能", after: x.setup.tools.map(pTickName).join("、") }] : []),
    ...(libs ? [{ label: "知识库", after: libs }] : []),
    ...(x.setup.profile ? [{ label: "预设", after: x.setup.profile }] : []),
  ];
};
export type PCard = { runId: number; state: "pending" | "confirmed" | "cancelled"; items: PCardItem[] };
type PPlan = { ops: [POp, PField[]][]; more: number; note: string | null };
const ACTS: Record<string, [string, string]> = {
  pomelo_add_entry: ["finance", "记一笔收支"], pomelo_edit_entry: ["finance", "改一笔收支"], pomelo_set_balance: ["finance", "更新余额"],
  pomelo_add_task: ["todo", "新任务"], pomelo_edit_task: ["todo", "改任务"], pomelo_add_job: ["jobs", "新投递"], pomelo_edit_job: ["jobs", "改投递"],
  pomelo_add_work: ["books", "新书影"], pomelo_edit_work: ["books", "改书影"], pomelo_finish_lesson: ["drawing", "画完一节"],
  pomelo_add_trip: ["packing", "新出行"], pomelo_edit_trip: ["packing", "改出行清单"], pomelo_add_note: ["notes", "记一条笔记"], pomelo_edit_note: ["notes", "改笔记"], pomelo_kb_add: ["kb", "加进知识库"], pomelo_side_open: ["side", "开子对话"], talk_side_open: ["side", "开子对话"],
  pomelo_write_bookmark: ["bookmarks", "收网址"], pomelo_write_day: ["days", "记日子"], pomelo_write_item: ["", "记条目"], pomelo_delete: ["", "删除"],
};
// The mock's model uses write_*; the card and operation use their stored names.
export const pWriteOperation = (tool: string, args: Record<string, unknown>) =>
  tool.startsWith("pomelo_write_") && !ACTS[tool] ? tool.replace("pomelo_write_", `pomelo_${args.action}_`) : tool;
const P_MAX = 5;
const isWork = (tool: string) => tool === "pomelo_add_work" || tool === "pomelo_edit_work";
const P_WORK: Record<string, [string, string, string]> = { book: ["books", "书", "摸鱼读读"], film: ["films", "影视", "好奇看看"], game: ["games", "游戏", "玩物有志"] };
const pWorkOf = (module: string) => Object.values(P_WORK).find(([m]) => m === module)!;
const pWorkKind = (module: unknown) => Object.keys(P_WORK).find((k) => P_WORK[k][0] === module)!;
const pMade = (name: unknown) => ipc.cm.mods.find((m) => m.name === name);
export const pActModule = (tool: string, a: Record<string, unknown>) => {
  if (isWork(tool)) return (P_WORK[String(a.kind)] ?? P_WORK.book)[0];
  if (tool === "pomelo_delete") return pModuleOf[String(a.kind)] ?? "";
  const made = tool === "pomelo_write_item" ? pMade(a.module) : undefined;
  return made ? ipc.cKey(made) : ACTS[tool][0];
};
export const pActLabel = (tool: string, module: string, op?: POp) =>
  tool === "pomelo_add_task" && (op?.patch as Args | undefined)?.parentId
    ? "加子任务"
    : tool === "pomelo_add_work"
      ? `新${pWorkOf(module)[1]}`
      : tool === "pomelo_edit_work"
        ? `改${pWorkOf(module)[1]}`
        : ACTS[tool][1];
/** act/read.rs date_in: one date word (more than one: none). */
const pDateIn = (s: string, today: string): string | null => {
  const found: string[] = [];
  let rest = s;
  for (const [w, n] of [["大后天", 3], ["后天", 2], ["明天", 1], ["今天", 0], ["昨天", -1], ["前天", -2]] as const)
    while (rest.includes(w)) {
      found.push(addDays(today, n));
      rest = rest.replace(w, "");
    }
  for (const m of rest.matchAll(/(下下|这|本|下|上)?个?(?:周|星期|礼拜)([一二三四五六日天])/g)) {
    const shift = ({ 下下: 14, 下: 7, 上: -7 } as Record<string, number>)[m[1] ?? ""] ?? 0;
    found.push(addDays(addDays(today, 1 - ipc.isoWeekday(today)), shift + Math.min("一二三四五六日天".indexOf(m[2]), 6)));
  }
  return found.length === 1 ? found[0] : null;
};
const pNoDates = (s: string) =>
  s
    .replace(/^[：:，,\s]+/, "")
    .replace(/^(大后天|后天|明天|今天|昨天|前天)/, "")
    .replace(/^(下下周|下周|这周|本周|周|星期)[一二三四五六日天]/, "")
    .replace(/^[前之的：:\s]+/, "")
    .trim();
const pItemsIn = (s: string) => s.split(/[、，,和]/).map((x) => x.trim().replace(/[。了]+$/, "")).filter(Boolean);
/** The mock model's write calls (mod.rs mock_calls). */
export const pActCalls = (q0: string): [string, Record<string, unknown>][] => {
  const today = ipc.mockToday();
  const hidden = (ipc.settings.get("ui.module_hidden") as string[] | undefined) ?? [];
  const q = q0.trim().replace(/[。！!]+$/, "");
  const date = pDateIn(q, today);
  const withDay = (v: Record<string, unknown>, k: string) => (date ? { ...v, [k]: date } : v);
  const after = (w: string) => {
    const i = q.indexOf(w);
    return i >= 0 ? q.slice(i + w.length).trim() || null : null;
  };
  const keep = (calls: [string, Record<string, unknown>][]) => calls.filter(([t, a]) => !hidden.includes(pActModule(pWriteOperation(t, a), a)));
  const edit = q.match(/^把?(.+?)的([^的]+)改成(.*)$/);
  if (edit) {
    const [, name, field, to] = edit;
    for (const [prefix, tool, target, fields] of [
      ["任务", "pomelo_write_task", "task", { 标题: "title", 说明: "note" }],
      ["投递", "pomelo_write_job", "job", { 公司: "company", 岗位: "position", 城市: "location", 渠道: "channel", 备注: "new_note" }],
      ["出行", "pomelo_write_trip", "trip", { 名称: "name", 出发日期: "depart_on" }],
      ["书《", "pomelo_write_work", "title", { 名称: "new_title", 作者: "creator", 国家: "country", 类型: "type" }],
      ["影视《", "pomelo_write_work", "title", { 名称: "new_title", 导演: "creator", 国家: "country", 类型: "type" }],
    ] as const) {
      const key = (fields as Record<string, string>)[field];
      if (!name.startsWith(prefix) || !key) continue;
      const v = { action: "edit", [target]: name.slice(prefix.length).replace(/》$/, "").trim(), [key]: to.trim(), ...(tool === "pomelo_write_work" ? { kind: prefix === "书《" ? "book" : "film" } : {}) };
      return keep([[tool, key === "depart_on" ? withDay(v, key) : v]]);
    }

  }
  // deletes: by a condition (Rust looks them up), or 「重复的」: named one by one, each with a why
  let m = q.match(/^(?:删掉|删除|删了)(.+)$/) ?? q.match(/^把(.+)(?:删掉|删除|删了)$/);
  if (m) {
    const said = m[1].trim();
    if (/重复/.test(said)) return keep([["pomelo_delete", { kind: "entry", items: pTwins() }]]);
    const kind = P_DOOM_WORDS.find(([re]) => re.test(said))?.[1] ?? "entry";
    // 「上周做完的任务」: by the day each was done
    const did = kind === "task" ? said.match(/^(上周|这周|本周)?.*?(?<!没有?)(?:做完|完成)了?的/) : null;
    if (did) {
      const monday = addDays(today, 1 - ipc.isoWeekday(today) - (did[1] === "上周" ? 7 : 0));
      const days = did[1] ? { done_from: monday, done_to: addDays(monday, 6) } : date ? { done_from: date, done_to: date } : { status: "done" };
      return keep([["pomelo_delete", { kind, where: days }]]);
    }
    const text = pNoDates(said.replace(/[《》]/g, "")).replace(/^(所有|全部)的?/, "").replace(/^(任务|投递|笔记|日子|网址|文件夹|出行|书|影视|游戏|条目)[：:]?/, "").replace(/的?(那笔|那条|那个|这笔|这条|收支|支出|收入|记录|任务|投递|笔记|网址|文件夹|日子|条目)$/, "").trim();
    return keep([["pomelo_delete", { kind, where: { ...(text ? { text } : /所有|全部/.test(said) ? { all: true } : {}), ...(date ? { from: date, to: date } : {}), ...(kind === "entry" && /支出|收入/.test(said) ? { flow: said.includes("支出") ? "out" : "in" } : {}) } }]]);
  }
  m = q.match(/^(?:收个?网址|收藏)[：:]?\s*(?:(.*?)\s+)?(\S+\.\S+?)(?:\s*(?:放|存)?[到进](.+))?$/);
  if (m) return keep([["pomelo_write_bookmark", { action: "add", url: m[2], ...(m[1] ? { title: m[1] } : {}), ...(m[3] ? { folder: m[3].trim() } : {}) }]]);
  m = q.match(/^记个(日子|生日|证件)[：:]?\s*(.+?)\s*(\d{4}-\d{2}-\d{2})?$/);
  if (m) return keep([["pomelo_write_day", { action: "add", kind: { 日子: "day", 生日: "birthday", 证件: "document" }[m[1]], name: pNoDates(m[2]), date: m[3] ?? date ?? today }]]);
  m = q.match(/^(.+?)里?加一?[条节][：:]?\s*(.+)$/);
  if (m && pMade(m[1])) return keep([["pomelo_write_item", { action: "add", module: m[1], name: m[2].trim() }]]);
  m = q.match(/^给(.+?)加个子任务[：:]?(.+)$/);
  if (m) return keep([["pomelo_write_task", { action: "add", parent: m[1].trim(), title: m[2].trim() }]]);
  const trigger = ["提醒我", "新任务", "加个任务", "加一个任务", "添加任务", "加个待办", "记个待办"].find((w) => q.includes(w));
  if (trigger) {
    const title = pNoDates(after(trigger) ?? "");
    return title ? keep([["pomelo_write_task", withDay({ action: "add", title }, "due_date")]]) : [];
  }
  m = q.match(/^完成了(.+)$/) ?? q.match(/^(.+?)(?:做完了|打卡了|打卡)$/);
  if (m) return keep([["pomelo_write_task", withDay({ action: "edit", task: pNoDates(m[1]), done: true }, "day")]]);
  m = q.match(/^把?(.+?)推到/);
  if (m) return keep([["pomelo_write_task", withDay({ action: "edit", task: m[1].trim() }, "due_date")]]);
  const applied = after("投了");
  if (applied) {
    const [company, position = ""] = applied.split("的");
    return keep([["pomelo_write_job", { action: "add", company, position, status: "已投递" }]]);
  }
  m = q.match(/^给(.+?)加个备注[：:]?(.+)$/);
  if (m) return keep([["pomelo_write_job", { action: "edit", job: m[1].replace(/的投递$/, "").trim(), note: m[2].trim() }]]);
  m = q.match(/^(.*)进([^进]+)了$/);
  if (m && m[1] && !/[把给]/.test(m[1])) return keep([["pomelo_write_job", { action: "edit", job: m[1].replace(/^这个/, ""), status: m[2] }]]);
  // 改卡片: 「《X》是Y写的」 — the pending item of that book again (`replace` found by the run), with that author
  m = q.match(/《(.+?)》是(.+)写的$/);
  if (m) return keep([["pomelo_write_work", { action: "add", kind: "book", title: m[1], creator: m[2].trim(), replaceTitle: m[1] }]]);
  const title = /想读|想看|想玩|在读|在看|在玩|完了|通关|星/.test(q) ? q.match(/《(.+?)》/)?.[1] : undefined;
  if (title) {
    const v: Record<string, unknown> = { kind: /玩|通关/.test(q) ? "game" : q.includes("看") ? "film" : "book", title };
    const star = q.match(/([1-5一二三四五两])星/)?.[1];
    if (star) v.rating = { 一: 1, 两: 2, 二: 2, 三: 3, 四: 4, 五: 5 }[star as "一"] ?? Number(star);
    if (/想读|想看|想玩/.test(q)) return keep([["pomelo_write_work", { action: "add", ...v, status: "todo" }]]);
    if (/完了|通关/.test(q)) v.status = "done";
    else if (/在读|在看|在玩/.test(q)) v.status = "doing";
    return keep([["pomelo_write_work", { ...v, action: "edit" }]]);
  }
  const drawn = after("画完了");
  if (drawn) {
    const [course, lesson] = drawn.split("的");
    return keep([["pomelo_finish_lesson", lesson ? { course, lesson } : { course }]]);
  }
  const trip = after("新出行");
  if (trip) return keep([["pomelo_write_trip", withDay({ action: "add", name: pNoDates(trip) }, "depart_on")]]);
  const packed = after("装好了");
  if (packed) return keep([["pomelo_write_trip", { action: "edit", pack: pItemsIn(packed) }]]);
  const adding = after("加上") ?? after("带上");
  if (adding) return keep([["pomelo_write_trip", { action: "edit", add: pItemsIn(adding) }]]);
  const noteWord = ["记一下", "记个笔记", "记笔记"].find((w) => q.includes(w));
  if (noteWord) return keep([["pomelo_write_note", { action: "add", content: (after(noteWord) ?? "").replace(/^[：:]/, "") }]]);
  m = q.match(/笔记里的(.+?)改成(.+)$/);
  if (m) return keep([["pomelo_write_note", { action: "edit", find: m[1], old: m[1], new: m[2] }]]);
  m = q.match(/^(.+?)余额[是：:\s]*([\d.]+)[元块]?$/);
  if (m) return keep([["pomelo_set_balance", { account: m[1].trim(), amount: Number(m[2]) }]]);
  if (edit) {
    const [, name, field, to] = edit;
    if (field === "备注") return keep(pItemsIn(name).map((find) => ["pomelo_write_entry", withDay({ action: "edit", find: pNoDates(find), note: to.trim() }, "on")]));
    if (field === "币种" || field === "方向") return keep([["pomelo_write_entry", withDay({ action: "edit", find: pNoDates(name), [field === "币种" ? "currency" : "flow"]: to.trim() }, "on")]]);
  }
  m = q.match(/^把?(.+?)改成\s*([\d.]+)[元块]?$/);
  if (m) return keep([["pomelo_write_entry", withDay({ action: "edit", find: pNoDates(m[1]), amount: Number(m[2]) }, "on")]]);
  const out: [string, Record<string, unknown>][] = [];
  for (const part of q.split(/[，,；;、\n]/)) {
    const e = part.trim().match(/^(.*?)(\d+(?:\.\d+)?)\s*(日元|日币|円|JPY|yen|新币|港币|美元|人民币|块钱|块|元)?$/);
    const note = e && pNoDates(e[1]);
    if (!e || !note || /[？?]$/.test(note)) continue;
    const income = /工资|收入|报销|退款|红包|奖学金/.test(note);
    const kind = income ? null : /饭|餐|咖啡|奶茶|菜|水果/.test(note) ? "餐饮" : /车|地铁|公交|机票/.test(note) ? "交通" : null;
    const currency = ({ 日元: "JPY", 日币: "JPY", 円: "JPY", JPY: "JPY", yen: "JPY", 新币: "SGD", 港币: "HKD", 美元: "USD", 人民币: "CNY" } as Record<string, string>)[e[3] ?? ""];
    const day = pDateIn(part, today);
    out.push(["pomelo_write_entry", { action: "add", flow: income ? "in" : "out", amount: Number(e[2]), note, ...(kind ? { kind } : {}), ...(currency ? { currency } : {}), ...(day ? { day } : {}) }]);
  }
  return keep(out);
};

// ---- make.rs: arguments → candidates ----
const pNorm = (s: string) => [...s.toLowerCase()].filter((c) => /[\p{L}\p{N}]/u.test(c)).join("");
const pFit = <T,>(items: T[], name: (t: T) => string, q: string): T[] => {
  const nq = pNorm(q);
  if (!nq) return [];
  const named = items.map((t) => [t, pNorm(name(t))] as const);
  const exact = named.filter(([, n]) => n === nq);
  if (exact.length) return exact.map(([t]) => t);
  const words = q.split(/[\s，,、;；]+/).map(pNorm).filter(Boolean);
  const all = named.filter(([, n]) => words.every((w) => n.includes(w)));
  if (all.length) return all.map(([t]) => t);
  const cs = [...nq];
  const pairs = cs.slice(1).map((c, i) => cs[i] + c);
  if (!pairs.length) return [];
  return named
    .map(([t, n], i) => ({ t, i, s: pairs.filter((p) => n.includes(p)).length / pairs.length }))
    .filter((x) => x.s >= 0.6)
    .sort((a, b) => b.s - a.s || a.i - b.i)
    .map((x) => x.t);
};
/** act/read.rs pick: the exact name, else the one name that contains it (or it contains). */
const pPick = (name: unknown, list: { id: number; name: string }[]): number | null => {
  const n = String(name ?? "").trim().toLowerCase();
  if (!n) return null;
  const exact = list.find((x) => x.name.toLowerCase() === n);
  if (exact) return exact.id;
  const near = list.filter((x) => x.name.toLowerCase().includes(n) || n.includes(x.name.toLowerCase()));
  return near.length === 1 ? near[0].id : null;
};
const pStr = (a: Record<string, unknown>, k: string) => (typeof a[k] === "string" && (a[k] as string).trim() ? (a[k] as string).trim() : null);
const pCents = (a: Record<string, unknown>, k: string) => {
  const v = typeof a[k] === "number" ? (a[k] as number) : typeof a[k] === "string" ? Number(String(a[k]).replace(/[¥$,]/g, "")) : NaN;
  return Number.isFinite(v) ? Math.round(v * 100) : null;
};
const pDates = (a: Record<string, unknown>, keys: string[], q: string) => {
  const v = keys.map((k) => (typeof a[k] === "string" && /^\d{4}-\d{2}-\d{2}$/.test(a[k] as string) ? (a[k] as string) : null));
  const given = keys.map((k, i) => (typeof a[k] === "string" && (a[k] as string).trim() ? i : -1)).filter((i) => i >= 0);
  const d = pDateIn(q, ipc.mockToday());
  if (d && given.length === 1) v[given[0]] = d;
  return v;
};
const actSpan = ([s, d]: (string | null)[]): [string | null, string | null] => (s && !d ? [null, s] : [s && d && s < d ? s : null, d]);
const pNames = (v: string[]) => (v.length ? v.join("、") : "（没有）");
const pSome = (ops: POp[]): PPlan => ({ ops: ops.slice(0, P_MAX).map((o) => [o, []]), more: Math.max(0, ops.length - P_MAX), note: null });
const pOne = (op: POp): PPlan => ({ ops: [[op, []]], more: 0, note: null });
const pOpenTasks = () => ipc.tTasks.filter((t) => !t.done).sort((a, b) => b.updatedAt.localeCompare(a.updatedAt) || b.id - a.id);
const pKindName = (id: number | null) => ipc.kinds.find((k) => k.id === id)?.name ?? null;
const pFinKinds = (flow: string) => ipc.kinds.filter((k) => k.module === (flow === "in" ? "fin_in" : "fin_out"));
const pWorks = (module: string) => ipc.colls[module].rows() as unknown as { id: number; title: string }[];
const actPlan = (tool: string, a: Record<string, unknown>, q: string): PPlan => {
  const today = ipc.mockToday();
  switch (tool) {
    case "pomelo_add_entry": {
      const kindIn = pPick(a.kind, pFinKinds("in"));
      const kindOut = pPick(a.kind, pFinKinds("out"));
      const flow = a.flow === "in" || a.flow === "out" ? (a.flow as string) : kindIn && !kindOut ? "in" : "out";
      const amount = pCents(a, "amount");
      if (!amount || amount <= 0) throw "没说金额";
      const recent = ipc.fin.entries.filter((e) => e.day >= addDays(today, -60));
      const usual = [...new Set(recent.map((e) => e.currency))].sort((x, y) => recent.filter((e) => e.currency === y).length - recent.filter((e) => e.currency === x).length)[0];
      const currency = ({ CNY: 1, SGD: 1, HKD: 1, USD: 1, JPY: 1 } as Record<string, number>)[String(a.currency)] ? a.currency : (usual ?? [...ipc.fin.accounts].sort((x, y) => x.sortOrder - y.sortOrder).find((x) => !x.closed)?.currency ?? "CNY");
      const day = pDates(a, ["day"], q)[0] ?? today;
      return pOne({ op: "add_entry", patch: { flow, amount, currency, day, kindId: flow === "in" ? kindIn : kindOut, note: pStr(a, "note") } });
    }
    case "pomelo_edit_entry": {
      const [on, day] = pDates(a, ["on", "day"], q);
      if (pStr(a, "on") && !on) throw "原日期 on 不正确，请用 YYYY-MM-DD";
      const [find, was, amount, kind] = [pStr(a, "find"), pCents(a, "was"), pCents(a, "amount"), pStr(a, "kind")];
      const note = typeof a.note === "string" ? a.note.trim() : undefined;
      const rawFlow = pStr(a, "flow");
      const flow = rawFlow === "收入" ? "in" : rawFlow === "支出" ? "out" : rawFlow;
      if (flow && flow !== "in" && flow !== "out") throw "收支方向 flow 要用 in 或 out";
      const rawCurrency = pStr(a, "currency");
      const currency = rawCurrency && (({ 人民币: "CNY", RMB: "CNY", 新币: "SGD", 新加坡元: "SGD", 港币: "HKD", 港元: "HKD", 美元: "USD", 美金: "USD", 日元: "JPY", 日币: "JPY", 円: "JPY", YEN: "JPY" } as Record<string, string>)[rawCurrency.toUpperCase()] ?? rawCurrency.toUpperCase());
      if (currency && !["CNY", "SGD", "HKD", "USD", "JPY"].includes(currency)) throw "币种 currency 不正确，请选 CNY/SGD/HKD/USD/JPY";
      if (!amount && !kind && !day && note === undefined && !flow && !currency) throw "没说要改成什么（金额、分类、日期、备注、方向或币种）";
      if (!find && was === null && !on) throw "没说是哪一笔：请问 Elen（哪天的、备注是什么、多少钱）";
      const search = (from: string, to: string) => {
        let found = ipc.fin.entries.filter((e) => e.day >= from && e.day <= to && (was === null || e.amount === was));
        if (find) found = pFit(found, (e) => `${e.note ?? ""} ${pKindName(e.kindId) ?? ""}`, find);
        return found.sort((x, y) => y.day.localeCompare(x.day) || y.id - x.id);
      };
      let found = on ? search(on, on) : search(addDays(today, -30), today);
      if (!found.length && !on) found = search("0001-01-01", addDays(today, -31));
      if (!found.length) throw `没找到「${[on, find].filter(Boolean).join("、")}」这笔收支：请问 Elen 是哪一笔`;
      return pSome(found.map((e) => {
        const next = flow ?? e.flow;
        const kindId = kind ? pPick(kind, pFinKinds(next)) : e.kindId;
        if (kind && !kindId) throw `没有适用于该收支方向的「${kind}」分类，请指定正确的分类 kind`;
        if (!kind && next !== e.flow && e.kindId !== null) throw "原分类不适用于新的收支方向，请同时指定新分类 kind";
        return { op: "edit_entry", id: e.id, patch: { ...(amount ? { amount } : {}), ...(kind ? { kindId } : {}), ...(day ? { day } : {}), ...(flow ? { flow } : {}), ...(currency ? { currency } : {}), ...(note !== undefined ? { note: note || null } : {}) } };
      }));
    }
    case "pomelo_set_balance": {
      const name = pStr(a, "account");
      const amount = pCents(a, "amount");
      if (!name) throw "没说是哪个账户";
      if (amount === null) throw "没说余额是多少";
      const day = pDates(a, ["day"], q)[0] ?? today;
      const open = ipc.fin.accounts.filter((x) => !x.closed);
      const found = pFit(open, (x) => x.name, name);
      if (!found.length) throw `没有叫「${name}」的账户（只找未关闭的，有：${pNames(open.map((x) => x.name))}）：请问 Elen 是哪个`;
      return pSome(found.map((x) => ({ op: "set_balance", account: x.id, day, amount })));
    }
    case "pomelo_add_task": {
      const title = pStr(a, "title");
      if (!title) throw "没说任务是什么";
      const [start, due] = actSpan(pDates(a, ["start_date", "due_date"], q));
      const base = { title, ...(start ? { startDate: start } : {}), ...(due ? { dueDate: due } : {}), ...(pStr(a, "note") ? { note: pStr(a, "note") } : {}) };
      const parent = pStr(a, "parent");
      if (parent) {
        const ps = pFit(pOpenTasks(), (t) => t.title, parent);
        if (!ps.length) throw `没找到叫「${parent}」的任务（只找没完成的）：请问 Elen 要加在哪个任务下面`;
        return pSome(ps.map((p) => ({ op: "add_task", patch: { ...base, parentId: p.id } })));
      }
      const goals = ipc.tGoals.filter((g) => g.status === "active");
      const goal = pPick(a.goal, goals);
      const group = goal ? goals.find((g) => g.id === goal)!.groupId : (pPick(a.group, ipc.tGroups) ?? [...ipc.tGroups].sort((x, y) => x.sortOrder - y.sortOrder)[0]?.id);
      if (!group) throw "还没有分组，先在一步一步里建一个";
      return pOne({ op: "add_task", patch: { ...base, groupId: group, ...(goal ? { goalId: goal } : {}) } });
    }
    case "pomelo_edit_task": {
      const name = pStr(a, "task");
      if (!name) throw "没说是哪个任务";
      const done = a.done === true;
      const amount = typeof a.amount === "number" && a.amount >= 1 ? Math.round(a.amount) : null;
      const [start, due] = actSpan(pDates(a, ["start_date", "due_date"], q));
      const title = pStr(a, "title");
      const note = pStr(a, "note");
      const patch: Record<string, unknown> = { ...(start ? { startDate: start } : {}), ...(due ? { dueDate: due } : {}), ...(title ? { title } : {}), ...(note ? { note } : {}) };
      if (pStr(a, "goal")) {
        const goal = pPick(a.goal, ipc.tGoals.filter((g) => g.status === "active"));
        if (!goal) throw `没有叫「${a.goal}」的进行中的目标`;
        Object.assign(patch, { groupId: ipc.tGoals.find((g) => g.id === goal)!.groupId, goalId: goal });
      } else if (pStr(a, "group")) {
        const group = pPick(a.group, ipc.tGroups);
        if (!group) throw `没有叫「${a.group}」的分组（有：${pNames(ipc.tGroups.map((g) => g.name))}）`;
        Object.assign(patch, { groupId: group, goalId: null });
      }
      const edits = Object.keys(patch).length > 0;
      if (!done && !amount && !edits) throw "没说要做什么（完成、打卡、记进度、改标题、说明、日期或分组）";
      let found = pFit(pOpenTasks(), (t) => t.title, name);
      if (!found.length && !done && !amount) found = pFit(ipc.tTasks.filter((t) => t.done).sort((a, b) => b.updatedAt.localeCompare(a.updatedAt) || b.id - a.id), (t) => t.title, name);
      if (!found.length) throw `没找到叫「${name}」的任务：请问 Elen 是哪一个`;
      const day = done || amount ? (pDates(a, ["day"], q)[0] ?? null) : null;
      return pSome(found.map((t) => ({ op: "edit_task", id: t.id, patch: edits ? patch : null, done: done && !amount, log: amount, day })));
    }
    case "pomelo_add_job": {
      const statuses = ipc.jSorted().filter((s) => s.stage !== "wish");
      let status = pPick(a.status, statuses);
      const said = pStr(a, "status") ?? (/投了|投递了|已投|刚投/.test(q) ? "投了" : null);
      if (!status && said) {
        status = said.includes("投") ? (statuses.find((s) => s.stage === "applied")?.id ?? null) : null;
        if (!status) throw `没有「${said}」这个状态（有：${pNames(statuses.map((s) => s.name))}）`;
      }
      const patch: Record<string, unknown> = { company: pStr(a, "company") ?? "", position: pStr(a, "position"), location: pStr(a, "location"), kindId: pPick(a.channel, ipc.kinds.filter((k) => k.module === "job_channel")), note: pStr(a, "note") };
      if (status) {
        const day = pDates(a, ["day"], q)[0] ?? today;
        const steps = ipc.jDefaultSteps();
        const s = steps.find((x) => x.statusId === status);
        if (s) Object.assign(s, { done: true, doneOn: day });
        else steps.push({ statusId: status, done: true, doneOn: day });
        patch.steps = steps;
      }
      return pOne({ op: "add_job", patch });
    }
    case "pomelo_edit_job": {
      const name = pStr(a, "job");
      if (!name) throw "没说是哪个投递";
      const [status, note] = [pStr(a, "status"), pStr(a, "note")];
      const newNote = typeof a.new_note === "string" ? a.new_note.trim() : undefined;
      if (note && newNote !== undefined) throw "note 是追加备注，new_note 是替换备注，请只传一个";
      const base: Record<string, unknown> = {};
      for (const k of ["company", "position", "location"]) {
        const v = pStr(a, k);
        if (v) base[k] = v;
      }
      const channel = pStr(a, "channel");
      if (channel) {
        const id = pPick(channel, ipc.kinds.filter((k) => k.module === "job_channel"));
        if (!id) throw `没有叫「${channel}」的渠道`;
        base.kindId = id;
      }
      if (newNote !== undefined) base.note = newNote || null;
      if (!status && pStr(a, "day")) throw "改状态日期时请同时指定状态 status";
      if (!status && !note && !Object.keys(base).length) throw "没说要改什么（公司、岗位、城市、渠道、状态或备注）";
      const sts = ipc.jSorted().filter((s) => s.stage !== "wish");
      const step = status ? pPick(status, sts) : null;
      if (status && !step) throw `没有「${status}」这个状态（有：${pNames(sts.map((s) => s.name))}）`;
      const day = pDates(a, ["day"], q)[0] ?? today;
      const found = pFit(ipc.jb.jobs, (j) => `${j.company} ${j.position ?? ""}`, name);
      if (!found.length) throw `没找到「${name}」的投递：请问 Elen 是哪一个`;
      return pSome(
        found.map((j) => {
          const patch: Record<string, unknown> = { ...base };
          if (step) {
            const steps = j.steps.map((s) => ({ ...s }));
            const s = steps.find((x) => x.statusId === step);
            if (s) Object.assign(s, { done: true, doneOn: day });
            else steps.push({ statusId: step, done: true, doneOn: day });
            patch.steps = steps;
          }
          if (note) patch.note = j.note?.trim() ? `${j.note.trim()}\n${note}` : note;
          return { op: "edit_job", id: j.id, patch };
        }),
      );
    }
    case "pomelo_add_work": {
      const module = pActModule(tool, a);
      const title = pStr(a, "title")?.replace(/[《》]/g, "");
      if (!title) throw "没说名称";
      if (pWorks(module).some((w) => pNorm(w.title) === pNorm(title))) throw `「${title}」已经在${pWorkOf(module)[2]}里了：要改状态、星级就用 pomelo_write_work（action=edit）`;
      const status = ({ todo: "todo", doing: "doing", done: "done" } as Record<string, string>)[String(a.status)];
      const year = /^\d{4}$/.test(String(a.year ?? "")) ? a.year : null;
      const w = pWork(module, title); // 书单 / 影单检索 wins over the model's guesses
      const patch = { title, ...(module === "games" ? {} : { [module === "books" ? "author" : "director"]: w?.creator ?? pStr(a, "creator") }), country: w?.country ?? pStr(a, "country"), kindId: pPick(w?.kind ?? a.type, ipc.kinds.filter((k) => k.module === module)), ...(status ? { status } : {}), ...(typeof a.rating === "number" ? { rating: a.rating } : {}), ...(year ? { finishedYear: year } : {}) };
      return pOne({ op: "add_work", module, patch });
    }
    case "pomelo_edit_work": {
      const module = pActModule(tool, a);
      const title = pStr(a, "title")?.replace(/[《》]/g, "");
      if (!title) throw "没说是哪一本 / 哪一部";
      const status = ({ todo: "todo", doing: "doing", done: "done" } as Record<string, string>)[String(a.status)];
      const newTitle = pStr(a, "new_title")?.replace(/[《》]/g, "");
      const creator = pStr(a, "creator");
      const country = pStr(a, "country");
      const type = pStr(a, "type");
      const kindId = pPick(type, ipc.kinds.filter((k) => k.module === module));
      if (type && !kindId) throw `没有叫「${type}」的类型`;
      const patch = { ...(newTitle ? { title: newTitle } : {}), ...(creator && module !== "games" ? { [module === "books" ? "author" : "director"]: creator } : {}), ...(country ? { country } : {}), ...(kindId ? { kindId } : {}), ...(status ? { status } : {}), ...(typeof a.rating === "number" && a.rating >= 1 && a.rating <= 5 ? { rating: a.rating } : {}), ...(/^\d{4}$/.test(String(a.year ?? "")) ? { finishedYear: a.year } : {}) };
      if (!Object.keys(patch).length) throw "没说要改什么（名称、作者或导演、国家、类型、状态、星级、年份）";
      const found = pFit(pWorks(module), (w) => w.title, title);
      if (!found.length) throw `${pWorkOf(module)[2]}里没有「${title}」：要新加就用 pomelo_write_work（action=add），不确定就问 Elen`;
      return pSome(found.map((w) => ({ op: "edit_work", module, id: w.id, patch })));
    }
    case "pomelo_finish_lesson": {
      const [course, lesson] = [pStr(a, "course"), pStr(a, "lesson")];
      if (!course && !lesson) throw "没说是哪门课、哪一节";
      const cs = course ? pFit(ipc.courses, (c) => c.name, course) : ipc.courses;
      if (!cs.length) throw `没有叫「${course}」的课程（有：${pNames(ipc.courses.map((c) => c.name))}）`;
      const ops: POp[] = [];
      for (const c of cs) {
        const open = ipc.lessons.filter((l) => l.courseId === c.id && l.status !== "done").sort((x, y) => (x.sortOrder as number) - (y.sortOrder as number));
        let picked = open.slice(0, 1);
        if (lesson) {
          const num = pNorm(lesson).replace(/^第/, "").replace(/[课节]$/, "");
          const byCode = open.filter((l) => l.code != null && pNorm(String(l.code)) === num);
          picked = byCode.length ? byCode : pFit(open, (l) => `${l.code ?? ""} ${l.title}`, lesson);
        }
        ops.push(...picked.map((l) => ({ op: "edit_lesson", id: l.id, patch: { status: "done" } })));
      }
      if (!ops.length) throw `只找未完成课节，没找到「${[course, lesson].filter(Boolean).join(" ")}」：请问 Elen 是哪一节`;
      return pSome(ops);
    }
    case "pomelo_add_trip": {
      const name = pStr(a, "name");
      if (!name) throw "没说出行的名称";
      const day = pDates(a, ["depart_on"], q)[0];
      return pOne({ op: "add_trip", patch: { name, ...(day ? { departOn: day } : {}) }, template: pPick(a.template, ipc.tpls) });
    }
    case "pomelo_edit_trip": {
      const list = (k: string) => (Array.isArray(a[k]) ? (a[k] as unknown[]).map(String) : typeof a[k] === "string" ? pItemsIn(a[k] as string) : []).map((x) => x.trim()).filter(Boolean);
      const [add, pack] = [list("add"), list("pack")];
      const newName = pStr(a, "name");
      const departOn = pDates(a, ["depart_on"], q)[0];
      const patch = { ...(newName ? { name: newName } : {}), ...(departOn ? { departOn } : {}) };
      const edits = Object.keys(patch).length > 0;
      if (!add.length && !pack.length && !edits) throw "没说要改名称、出发日期或加上、装好哪些东西";
      const trips = [...ipc.tripRows].sort((x, y) => y.id - x.id);
      const name = pStr(a, "trip");
      const ahead = trips.filter((t) => !t.departOn || t.departOn >= today);
      const found = name ? pFit(trips, (t) => t.name, name) : ahead.length ? ahead : trips.slice(0, 1);
      if (!found.length) throw "没找到这次出行：请问 Elen 是哪一次";
      const plan: PPlan = { ops: [], more: 0, note: null };
      const missing: string[] = [];
      for (const t of found) {
        const items = ipc.tripItems.filter((i) => i.parentId === t.id);
        const fresh = add.filter((n, i) => !items.some((x) => pNorm(x.name) === pNorm(n)) && add.findIndex((y) => pNorm(y) === pNorm(n)) === i);
        const packed: PItem[] = [];
        for (const n of pack) {
          const hit = pFit(items.filter((i) => !i.packed && !packed.includes(i)), (i) => i.name, n)[0];
          if (hit) packed.push(hit);
          else if (!missing.includes(n)) missing.push(n);
        }
        if (!fresh.length && !packed.length && !edits) continue;
        const extra: PField[] = [...(fresh.length ? [{ label: "加上", after: fresh.join("、") }] : []), ...(packed.length ? [{ label: "装好", after: packed.map((p) => p.name).join("、") }] : [])];
        plan.ops.push([{ op: "edit_trip", id: t.id, ...(edits ? { patch } : {}), add: fresh, pack: packed.map((p) => p.id) }, extra]);
      }
      if (missing.length) plan.note = `清单里没找到（或已经装好了）：${missing.join("、")}`;
      if (!plan.ops.length) throw plan.note ?? "要加的都已经在清单里了";
      plan.more = Math.max(0, plan.ops.length - P_MAX);
      plan.ops = plan.ops.slice(0, P_MAX);
      return plan;
    }
    case "pomelo_write_bookmark": {
      const url = pStr(a, "url");
      if (!url) throw "没说网址";
      const folders = bm.rows.filter((b) => b.kind === "folder");
      const said = pStr(a, "folder");
      const parentId = said ? pPick(said, folders.map((f) => ({ id: f.id, name: f.title }))) : (folders.find((f) => f.parentId == null)?.id ?? null);
      if (!parentId) throw `没有叫「${said}」的文件夹（有：${pNames(folders.map((f) => f.title))}）`;
      return pOne({ op: "add_bookmark", input: { parentId, kind: "link", title: pStr(a, "title") ?? "", url } });
    }
    case "pomelo_write_day": {
      const name = pStr(a, "name");
      if (!name) throw "没说是什么日子";
      return pOne({ op: "add_day", patch: { kind: a.kind, name, date: a.date } });
    }
    case "pomelo_write_item": {
      const made = pMade(a.module);
      if (!made) throw `没有叫「${String(a.module)}」的模块（有：${pNames(ipc.cm.mods.map((x) => x.name))}）`;
      if (made.template === "list") return pOne({ op: "add_item", module: ipc.cKey(made), patch: { name: a.name } });
      const course = ipc.cm.courses.find((c) => c.moduleId === made.id);
      if (!course) throw "还没有课程";
      return pOne({ op: "add_item", module: ipc.cKey(made), course: course.id, patch: { title: a.name } });
    }
    case "pomelo_delete":
      return pDoomPlan(a);
    case "pomelo_add_note": {
      const content = pStr(a, "content");
      if (!content) throw "没说笔记写什么";
      return pOne({ op: "add_note", patch: { content } });
    }
    default: {
      const find = pStr(a, "find");
      if (!find) throw "没说是哪条笔记";
      const content = pStr(a, "content");
      const old = typeof a.old === "string" && a.old ? a.old : !content && typeof a.new === "string" ? find : null;
      const next = typeof a.new === "string" ? a.new : "";
      if (!content && !old) throw "没说要改成什么（改好后的全文 content，或者 old 换成 new）";
      const newest = [...ipc.nt.notes].sort((x, y) => y.createdAt.localeCompare(x.createdAt));
      let found = newest.filter((n) => find.split(/\s+/).every((w) => n.content.toLowerCase().includes(w.toLowerCase())));
      if (!found.length) found = pFit(newest, (n) => n.content, find);
      if (old) found = found.filter((n) => n.content.includes(old));
      const ops = found.flatMap((n) => {
        const text = content ?? n.content.replace(old!, next);
        return text !== n.content ? [{ op: "edit_note", id: n.id, patch: { content: text } }] : [];
      });
      if (!ops.length) throw `没找到要改的笔记（含「${find}」${old ? `、写着「${old}」` : ""}）：请问 Elen 是哪一条`;
      return pSome(ops);
    }
  }
};

// ---- ops.rs: apply, fingerprints, how a record reads ----
const H = (k: string, a: Args) => ipc.handlers[k](a);
export const actTarget = (o: POp): [string, number] | null =>
  ({ edit_entry: "entry", set_balance: "account", edit_task: "task", edit_job: "job", edit_lesson: "lesson", edit_trip: "trip", edit_note: "note" } as Record<string, string>)[o.op]
    ? [({ edit_entry: "entry", set_balance: "account", edit_task: "task", edit_job: "job", edit_lesson: "lesson", edit_trip: "trip", edit_note: "note" } as Record<string, string>)[o.op], (o.op === "set_balance" ? o.account : o.id) as number]
    : o.op === "edit_work"
      ? [pWorkKind(o.module), o.id as number]
      : null;
const pModuleOf: Record<string, string> = { entry: "finance", account: "finance", task: "todo", job: "jobs", book: "books", film: "films", game: "games", lesson: "drawing", trip: "packing", note: "notes", bookmark: "bookmarks", day: "days" };
const pRec = (kind: string, id: number, parent: number | null = null, day: string | null = null): PWritten => ({ module: pModuleOf[kind], kind, id, parent, day, gone: false });
const pTaskRec = (t: TTask) => pRec("task", t.id, t.goalId ? -t.goalId : t.groupId, t.dueDate);
export const pApply = (o: POp): PWritten => {
  const today = ipc.mockToday();
  switch (o.op) {
    case "add_bookmark":
      return pRec("bookmark", (H("bookmarks_create", { input: o.input }) as { id: number }).id);
    case "add_day":
      return pRec("day", (H("day_create", { patch: o.patch }) as { id: number }).id);
    case "add_item": {
      const list = !o.course;
      const { id } = H(list ? "list_item_create" : "progress_lesson_create", { moduleId: Number(String(o.module).split("/")[1]), courseId: o.course, patch: o.patch }) as { id: number };
      return { ...pRec(list ? "list_item" : "progress_lesson", id, (o.course as number | undefined) ?? null), module: String(o.module) };
    }
    case "delete": {
      const gone = o.items as PDoom[];
      gone.forEach((x) => P_DOOM[x.kind].drop(x.id));
      return { module: pDoomModule(gone[0]), kind: "deleted", id: gone[0].id, parent: null, day: null, gone: false };
    }
    case "add_entry":
    case "edit_entry": {
      const e = H(o.op === "add_entry" ? "fin_entry_create" : "fin_entry_update", { id: o.id, patch: o.patch }) as FEntry;
      return pRec("entry", e.id, null, e.day);
    }
    case "set_balance":
      H("fin_balances_save", { day: o.day, balances: [{ accountId: o.account, amount: o.amount }], rates: [] });
      return pRec("account", o.account as number, null, o.day as string);
    case "add_task":
      return pTaskRec(H("todo_task_create", { patch: o.patch }) as TTask);
    case "edit_task": {
      const id = o.id as number;
      if (o.patch) H("todo_task_update", { id, patch: o.patch });
      if (o.done) H("todo_task_set_done", { id, done: true, day: o.day ?? null });
      if (o.log) H("todo_log", { taskId: id, day: o.day ?? today, amount: o.log });
      return pTaskRec(ipc.tTasks.find((t) => t.id === id)!);
    }
    case "add_job":
      return pRec("job", (H("job_create", { patch: o.patch }) as { id: number }).id);
    case "edit_job":
      return pRec("job", (H("job_update", { id: o.id, patch: o.patch }) as { id: number }).id);
    case "add_work":
      return pRec(pWorkKind(o.module), (H(`${o.module}_create`, { patch: o.patch }) as { id: number }).id);
    case "edit_work":
      H(`${o.module}_update`, { id: o.id, patch: o.patch });
      return pRec(pWorkKind(o.module), o.id as number);
    case "edit_lesson": {
      const l = H("drawing_lesson_update", { id: o.id, patch: o.patch }) as Row;
      return pRec("lesson", l.id, l.courseId as number);
    }
    case "add_trip":
      return pRec("trip", (H("packing_trip_create", { patch: o.patch, templateId: o.template ?? null, fromTripId: null }) as { id: number }).id);
    case "edit_trip":
      if (o.patch) H("packing_trip_update", { id: o.id, patch: o.patch });
      for (const name of o.add as string[]) H("packing_trip_item_create", { tripId: o.id, patch: { name } });
      for (const id of o.pack as number[]) H("packing_trip_item_update", { id, patch: { packed: true } });
      return pRec("trip", o.id as number);
    case "add_note":
      return pRec("note", (H("note_create", { patch: o.patch }) as { id: number }).id);
    case "side_open": {
      const x = o.side as PSideItem;
      const id = youziHandlers.youzi_side_create({ name: x.name, prompt: x.prompt, icon: x.icon, setup: x.setup }) as number;
      return { module: "side", kind: "side", id, parent: null, day: null, gone: false };
    }
    case "kb_add": {
      // act/kb.rs apply: a web page is saved now (its text was read when proposed)
      let artifactId = 0;
      if (o.url) {
        const art: PArtifact = { id: ipc.id(), name: String(o.title), format: "网页", pageCount: null, byteCount: 1200, deleted: false, path: String(o.url), segments: ["# 示例网页\n\n这是开发版的模拟网页正文，没有联网。"], url: String(o.url) };
        pky.artifacts.push(art);
        artifactId = art.id;
      }
      const id = (o.url ? youziHandlers.youzi_kb_web_add({ libraryId: o.library, artifactId }) : youziHandlers.youzi_kb_folder_add({ libraryId: o.library, path: o.folder })) as number;
      return { module: "kb", kind: "kb", id, parent: null, day: null, gone: false };
    }
    default:
      return pRec("note", (H("note_update", { id: o.id, patch: o.patch }) as { id: number }).id);
  }
};
export const pPrint = (kind: string, id: number): string | null => {
  const find = <T extends { id: number }>(rows: T[]) => rows.find((r) => r.id === id);
  const parts: Record<string, () => unknown[] | null> = {
    entry: () => [find(ipc.fin.entries)],
    account: () => [find(ipc.fin.accounts) && id, ipc.fin.balances.filter((b) => b.accountId === id)],
    task: () => [find(ipc.tTasks), ipc.tLogs.filter((l) => l.taskId === id)],
    job: () => [find(ipc.jb.jobs)],
    book: () => [find(ipc.colls.books.rows())],
    film: () => [find(ipc.colls.films.rows())],
    game: () => [find(ipc.colls.games.rows())],
    bookmark: () => [find(bm.rows)],
    day: () => [find(dy)],
    list_item: () => [find(ipc.cm.items)],
    progress_lesson: () => [find(ipc.cm.lessons)],
    lesson: () => [find(ipc.lessons)],
    trip: () => [find(ipc.tripRows), ipc.tripItems.filter((i) => i.parentId === id)],
    note: () => [find(ipc.nt.notes)],
    kb: () => [pkb.sources.find((x) => x.id === id)],
    side: () => [pky.sessions.find((x) => x.id === id && x.kind === "side")?.id],
  };
  const p = parts[kind]?.();
  return p && p[0] ? JSON.stringify(p) : null;
};
type PLine = { label: string; value: string | null; long?: boolean };
const pSlash = (d: string) => d.replace(/-/g, "/");
const pStatusLabel = (module: string, s: string) => {
  const verb = module === "books" ? "读" : module === "films" ? "看" : "画";
  return ({ todo: `想${verb}`, doing: `在${verb}`, done: `${verb}完了` } as Record<string, string>)[s] ?? null;
};
const actShow = (w: PWritten, fresh: boolean): PLine[] => {
  const today = ipc.mockToday();
  switch (w.kind) {
    case "entry": {
      const e = ipc.fin.entries.find((x) => x.id === w.id)!;
      return [
        { label: "收支", value: e.flow === "in" ? "收入" : "支出" },
        { label: "金额", value: pMoney(e.amount, e.currency) },
        { label: "日期", value: e.endDay ? `${pSlash(e.day)} 至 ${pSlash(e.endDay)}` : pSlash(e.day) },
        { label: "分类", value: pKindName(e.kindId) ?? "未分类" },
        { label: "备注", value: e.note },
      ];
    }
    case "account": {
      const acc = ipc.fin.accounts.find((x) => x.id === w.id)!;
      const day = w.day ?? today;
      const last = ipc.fin.balances.filter((b) => b.accountId === w.id && b.day <= day).sort((x, y) => y.day.localeCompare(x.day))[0];
      const bal = last ? (last.day === day ? pMoney(last.amount, acc.currency) : `${pMoney(last.amount, acc.currency)}（${pSlash(last.day)}）`) : null;
      return [{ label: "账户", value: acc.name }, { label: "日期", value: pSlash(day) }, { label: "余额", value: bal }];
    }
    case "task": {
      const t = ipc.tTaskOut(ipc.tTasks.find((x) => x.id === w.id)!);
      const place = [ipc.tGroups.find((g) => g.id === t.groupId)?.name, ipc.tGoals.find((g) => g.id === t.goalId)?.name, ipc.tTasks.find((x) => x.id === t.parentId)?.title].filter(Boolean).join(" / ");
      const when = t.taskType === "repeat" && t.dueDate ? `下一次 ${pSlash(t.dueDate)}` : t.startDate && t.dueDate ? `${pSlash(t.startDate)} 至 ${pSlash(t.dueDate)}` : t.startDate ? `${pSlash(t.startDate)} 起` : t.dueDate ? `截止 ${pSlash(t.dueDate)}` : null;
      const state = t.done ? `已完成${t.doneAt ? `（${pSlash(toYmd(new Date(t.doneAt)))}）` : ""}` : t.taskType === "normal" ? "没完成" : t.taskType === "repeat" ? `做了 ${t.count} 次` : t.taskType === "checkin" ? `打卡 ${t.count} 天${t.loggedToday ? "，今天打过了" : ""}` : `${t.count}${t.target ? ` / ${t.target}` : ""}${t.unit ?? ""}`;
      return [{ label: "任务", value: t.title }, { label: "在", value: place }, { label: "时间", value: when }, { label: "内容", value: t.note, long: true }, ...(fresh ? [] : [{ label: "状态", value: state }])];
    }
    case "job": {
      const j = ipc.jobOut(ipc.jb.jobs.find((x) => x.id === w.id)!);
      const st = j.statusId != null ? ipc.jStatus(j.statusId) : null;
      const day = j.steps.find((s) => s.statusId === j.statusId && s.done)?.doneOn;
      return [
        { label: "公司", value: j.company },
        { label: "岗位", value: j.position },
        { label: "地点", value: j.location },
        { label: "渠道", value: pKindName(j.kindId) },
        { label: "进度", value: st ? [st.name, day && pSlash(day)].filter(Boolean).join(" · ") : null },
        { label: "备注", value: j.note, long: true },
      ];
    }
    case "bookmark": {
      const b = bm.rows.find((x) => x.id === w.id)!;
      return [{ label: "名称", value: b.title }, { label: "网址", value: b.url }, { label: "文件夹", value: bm.rows.find((x) => x.id === b.parentId)?.title ?? null }];
    }
    case "day": {
      const d = dy.find((x) => x.id === w.id)!;
      return [{ label: "名称", value: d.name }, { label: "日期", value: pSlash(d.date) }, { label: "备注", value: d.note, long: true }];
    }
    case "list_item": {
      const i = ipc.cm.items.find((x) => x.id === w.id)!;
      return [{ label: "名称", value: i.name }, ...ipc.cm.fields.filter((f) => f.moduleId === i.moduleId && i.values[f.id] != null).map((f) => ({ label: f.name, value: String(i.values[f.id]) }))];
    }
    case "progress_lesson": {
      const l = ipc.cm.lessons.find((x) => x.id === w.id)!;
      return [{ label: "课程", value: ipc.cm.courses.find((c) => c.id === l.courseId)?.name ?? null }, { label: "名称", value: l.title }];
    }
    case "game": {
      const r = ipc.colls.games.rows().find((x) => x.id === w.id)!;
      return [
        { label: "名称", value: r.title },
        { label: "类型", value: pKindName((r.kindId as number | null) ?? null) },
        { label: "状态", value: ({ todo: "想玩", doing: "在玩", done: "玩完了" } as Record<string, string>)[String(r.status)] ?? null },
        { label: "星级", value: r.rating ? `${r.rating} 星` : null },
        { label: "玩完", value: r.finishedYear ? `${r.finishedYear} 年` : null },
      ];
    }
    case "book":
    case "film": {
      const module = w.kind === "book" ? "books" : "films";
      const r = ipc.colls[module].rows().find((x) => x.id === w.id)!;
      return [
        { label: "名称", value: r.title },
        { label: w.kind === "book" ? "作者" : "导演", value: (r[w.kind === "book" ? "author" : "director"] as string | null) ?? null },
        { label: "国家", value: (r.country as string | null) ?? null },
        { label: "类型", value: pKindName((r.kindId as number | null) ?? null) },
        { label: "状态", value: pStatusLabel(module, String(r.status)) },
        { label: "星级", value: r.rating ? `${r.rating} 星` : null },
        { label: w.kind === "book" ? "读完" : "看完", value: r.finishedYear ? `${r.finishedYear} 年` : null },
      ];
    }
    case "lesson": {
      const l = ipc.lessons.find((x) => x.id === w.id)!;
      return [
        { label: "课程", value: ipc.courses.find((c) => c.id === l.courseId)?.name ?? null },
        { label: "课节", value: [l.code, l.title].filter((x) => x != null && x !== "").join(" ") },
        { label: "状态", value: pStatusLabel("drawing", String(l.status)) },
        { label: "画完", value: l.finishedMonth ? pSlash(String(l.finishedMonth)) : null },
      ];
    }
    case "trip": {
      const t = ipc.tripOut(ipc.tripRows.find((x) => x.id === w.id)!);
      return [{ label: "出行", value: t.name }, { label: "出发", value: t.departOn && pSlash(t.departOn) }, { label: "模板", value: t.templateName }, { label: "物品", value: `共 ${t.total} 件 · 装好 ${t.packed} 件` }];
    }
    default:
      return [{ label: "内容", value: ipc.nt.notes.find((x) => x.id === w.id)!.content, long: true }];
  }
};
const P_IDENTITY: Record<string, string[]> = { entry: ["日期", "备注", "金额"], account: ["账户"], task: ["任务"], job: ["公司", "岗位"], book: ["名称"], film: ["名称"], game: ["名称"], lesson: ["课程", "课节"], trip: ["出行"] };
const pVal = (lines: PLine[], l: string) => lines.find((x) => x.label === l)?.value ?? null;
const pNameOf = (kind: string, lines: PLine[]) => {
  const v = (l: string) => pVal(lines, l);
  switch (kind) {
    case "entry":
      return [v("日期")?.slice(5), v("备注") ?? v("分类"), v("金额")].filter(Boolean).join(" ");
    case "account":
      return v("账户") ?? "";
    case "task":
      return v("任务") ?? "";
    case "job":
      return [v("公司"), v("岗位")].filter(Boolean).join(" · ");
    case "lesson":
      return [v("课程"), v("课节")].filter(Boolean).join(" · ");
    case "trip":
      return v("出行") ?? "";
    case "note": {
      const t = (v("内容") ?? "").split(/\s+/).join(" ");
      return t.length > 30 ? `${t.slice(0, 30)}…` : t;
    }
    default:
      return kind === "book" ? `《${v("名称")}》` : (v("名称") ?? "");
  }
};
const pFieldsOf = (kind: string, before: PLine[] | null, after: PLine[]): PField[] =>
  !before
    ? after.filter((l) => l.value != null && l.value !== "").map((l) => ({ label: l.label, after: l.value!, ...(l.long ? { long: true } : {}) }))
    : after.flatMap((l) => {
        const b = pVal(before, l.label);
        const a = l.value;
        if ((b ?? null) !== (a ?? null)) return [{ label: l.label, before: b ?? "（空）", after: a ?? "（空）", ...(l.long ? { long: true } : {}) }];
        return a != null && P_IDENTITY[kind]?.includes(l.label) ? [{ label: l.label, after: a }] : [];
      });
const pChanges = (fields: PField[]) => fields.filter((f) => f.before != null).map((f) => (f.long ? `${f.label}改了` : `${f.label} ${f.before} → ${f.after}`)).join("；");
/** mod.rs trial: one candidate through the handlers, then everything put back. */
const pTry = (op: POp, extra: PField[]): PChoice & { module: string } => {
  const target = actTarget(op);
  const bw = target && (target[0] === "account" ? { ...pRec("account", target[1]), day: op.day as string } : pRec(target[0], target[1]));
  const before = bw ? actShow(bw, false) : null;
  const [w, after] = ipc.pTrial(() => {
    const w = pApply(op);
    return [w, actShow(w, !target)] as const;
  });
  const fields = pFieldsOf(w.kind, before, after);
  let title = pNameOf(w.kind, after);
  if (before) {
    const what = [pChanges(fields), extra.map((f) => `${f.label} ${f.after}`).join("；")].filter(Boolean).join("；");
    if (!what) throw `「${pNameOf(w.kind, before)}」已经是这样了，不用改`;
    title = `${pNameOf(w.kind, before)}：${what}`;
  }
  return { title, fields: [...fields, ...extra], op, module: w.module };
};
// ---- act/delete.rs: what a condition finds, what goes along ----
const pEntryName = (e: FEntry) => [pSlash(e.day).slice(5), e.note ?? pKindName(e.kindId), pMoney(e.amount, e.currency)].filter(Boolean).join(" ");
const pInFolder = (id: number): number => bm.rows.filter((b) => b.parentId === id).reduce((n, b) => n + 1 + pInFolder(b.id), 0);
const pSubtasks = (id: number): number => ipc.tTasks.filter((t) => t.parentId === id).reduce((n, t) => n + 1 + pSubtasks(t.id), 0);
type PDoomRow = { id: number; title: string; text?: string; day?: string | null; flow?: string; /** a task's: the day it was done, "" = done, no day known; null = not done */ did?: string | null };
/** Per kind: the unit, its rows, how one is deleted, what goes along. */
const P_DOOM: Record<string, { unit: string; rows: () => PDoomRow[]; drop: (id: number) => void; along?: (id: number) => string | null }> = {
  entry: { unit: "笔收支", rows: () => [...ipc.fin.entries].sort((x, y) => y.day.localeCompare(x.day) || y.id - x.id).map((e) => ({ id: e.id, title: pEntryName(e), text: `${e.note ?? ""} ${pKindName(e.kindId) ?? ""}`, day: e.day, flow: e.flow })), drop: (id) => {
    H("fin_entry_delete", { id });
    ipc.fin.entries.forEach((e) => e.refundOf === id && (e.refundOf = null)); // ON DELETE SET NULL
  } },
  task: { unit: "个任务", rows: () => ipc.tTasks.map((t) => ({ id: t.id, title: t.title, day: t.dueDate, did: t.done ? (t.doneAt ? toYmd(new Date(t.doneAt)) : "") : null })), drop: (id) => void H("todo_task_delete", { id }), along: (id) => (pSubtasks(id) ? `连 ${pSubtasks(id)} 个子任务` : null) },
  job: { unit: "条投递", rows: () => ipc.jb.jobs.map((j) => ({ id: j.id, title: [j.company, j.position].filter(Boolean).join(" · ") })), drop: (id) => void H("job_delete", { id }) },
  book: { unit: "本书", rows: () => pWorks("books").map((w) => ({ id: w.id, title: `《${w.title}》` })), drop: (id) => void H("books_delete", { id }) },
  film: { unit: "部影视", rows: () => pWorks("films").map((w) => ({ id: w.id, title: `《${w.title}》` })), drop: (id) => void H("films_delete", { id }) },
  game: { unit: "个游戏", rows: () => pWorks("games").map((w) => ({ id: w.id, title: `《${w.title}》` })), drop: (id) => void H("games_delete", { id }) },
  note: { unit: "条笔记", rows: () => ipc.nt.notes.map((n) => ({ id: n.id, title: n.content.split(/\s+/).join(" ").slice(0, 30), text: n.content })), drop: (id) => void H("note_delete", { id }) },
  day: { unit: "个日子", rows: () => dy.map((d) => ({ id: d.id, title: d.name })), drop: (id) => void H("day_delete", { id }) },
  trip: { unit: "次出行", rows: () => ipc.tripRows.map((t) => ({ id: t.id, title: t.name, day: t.departOn })), drop: (id) => void H("packing_trip_delete", { id }), along: (id) => `连 ${ipc.tripItems.filter((i) => i.parentId === id).length} 件物品` },
  bookmark: { unit: "条网址", rows: () => bm.rows.map((b) => ({ id: b.id, title: b.title, text: `${b.title} ${b.url}` })), drop: (id) => void H("bookmarks_delete", { ids: [id] }), along: (id) => (pInFolder(id) ? `连里面 ${pInFolder(id)} 条` : null) },
  list_item: { unit: "个条目", rows: () => ipc.cm.items.map((i) => ({ id: i.id, title: i.name })), drop: (id) => void H("list_item_delete", { id }) },
};
const P_DOOM_WORDS: [RegExp, string][] = [[/任务|待办/, "task"], [/投递/, "job"], [/笔记/, "note"], [/日子|生日|证件/, "day"], [/出行/, "trip"], [/网址|文件夹/, "bookmark"], [/条目/, "list_item"], [/游戏/, "game"], [/影视|电影|剧/, "film"], [/书|《/, "book"]];
const pDoomModule = (x: PDoom) => (x.kind === "list_item" ? `list/${ipc.cm.items.find((i) => i.id === x.id)?.moduleId}` : pModuleOf[x.kind]);
/** 「重复的」: the same note and amount again; none in the sample: the two newest. */
const pTwins = (): { id: number; why: string }[] => {
  const all = [...ipc.fin.entries].sort((x, y) => x.day.localeCompare(y.day) || x.id - y.id);
  const twins = all.flatMap((e, i) => {
    const first = all.slice(0, i).find((x) => x.note && x.note === e.note && x.amount === e.amount && x.currency === e.currency);
    return first ? [{ id: e.id, why: `和 ${pSlash(first.day).slice(5)} 那笔一样` }] : [];
  });
  return twins.length ? twins.slice(0, 5) : all.slice(-2).map((e) => ({ id: e.id, why: "像是记了两次" }));
};
function pDoomPlan(a: Record<string, unknown>): PPlan {
  const kind = String(a.kind);
  const k = P_DOOM[kind];
  if (!k) throw `不认识的种类 ${kind}`;
  const rows = k.rows();
  const named = a.items as { id: number; why: string }[] | undefined;
  const where = (a.where ?? {}) as { text?: string; from?: string; to?: string; done_from?: string; done_to?: string; status?: string; flow?: string; all?: boolean };
  let found: PDoomRow[];
  if (named) found = named.flatMap((n) => rows.filter((r) => r.id === n.id));
  else {
    if (!where.text && !where.from && !where.done_from && !where.done_to && !where.status && !where.flow && !where.all) throw "没说删哪些";
    found = rows.filter((r) => (!where.from || (r.day != null && r.day >= where.from && r.day <= (where.to ?? where.from))));
    if (where.done_from || where.done_to) found = found.filter((r) => r.did && r.did >= (where.done_from ?? "") && r.did <= (where.done_to ?? "9999"));
    if (where.status && kind === "task") found = found.filter((r) => (r.did != null) === (where.status === "done"));
    if (where.flow) found = found.filter((r) => r.flow === where.flow);
    if (where.text) {
      const t = pNorm(where.text);
      found = found.filter((r) => pNorm(r.text ?? r.title).includes(t));
    }
  }
  if (!found.length) throw `没找到${where.text ? `「${where.text}」` : "要删的"}`;
  if (found.length > 200) throw `有 ${found.length} 条，一次最多 200 条`;
  const items = found.map((r): PDoom => {
    const along = k.along?.(r.id);
    const why = named?.find((n) => n.id === r.id)?.why;
    return { kind, id: r.id, title: r.title, ...(why ? { why } : {}), ...(along ? { along } : {}) };
  });
  return pOne({ op: "delete", items, judged: !!named, notes: pDoomNotes(items) });
}
export const pDoomNotes = (items: PDoom[]): string[] => {
  const ids = new Set(items.filter((x) => x.kind === "entry").map((x) => x.id));
  const refunds = ipc.fin.entries.filter((e) => e.refundOf != null && ids.has(e.refundOf) && !ids.has(e.id)).length;
  return refunds ? [`${refunds} 笔退款会留下，不再关联原来那笔`] : [];
};
type PProposal = { tool: string; module: string; label: string; choices: PChoice[]; more: number; note: string | null };
export const pPropose = (tool: string, args: Record<string, unknown>, question: string): PProposal | string => {
  let plan: PPlan;
  try {
    plan = actPlan(tool, args, question);
  } catch (e) {
    return String(e);
  }
  const doom = plan.ops[0]?.[0];
  if (doom?.op === "delete") {
    const items = doom.items as PDoom[];
    const title = items.length > 1 ? `${items.length} ${P_DOOM[items[0].kind].unit}` : items[0].title;
    return { tool, module: pDoomModule(items[0]), label: pActLabel(tool, ""), choices: [{ title, fields: [], op: doom }], more: 0, note: null };
  }
  const choices: PChoice[] = [];
  let module: string | null = null;
  let firstErr: string | null = null;
  for (const [op, extra] of plan.ops) {
    try {
      const c = pTry(op, extra);
      module ??= c.module;
      choices.push({ title: c.title, fields: c.fields, op: c.op });
    } catch (e) {
      firstErr ??= String(e);
    }
  }
  if (!module) return firstErr ?? "没有可以提议的";
  return { tool, module, label: pActLabel(tool, module, choices[0]?.op), choices, more: plan.more, note: plan.note };
};
/** What the page gets: no ops; gone = not there, or (an edit) back to how it was. */
export const pCardOut = (c: PCard | undefined) =>
  c && {
    runId: c.runId,
    state: c.state,
    items: c.items.map(({ op, options, written, ...i }) => {
      if (op.op === "delete") {
        const items = op.items as PDoom[];
        // back again = taken back
        return { ...i, title: items.length > 1 ? i.title.replace(/^\d+/, String(items.length)) : items[0].title, options: null, doomed: { judged: !!op.judged, notes: op.notes as string[], items }, written: written && { ...written, gone: items.some((x) => pPrint(x.kind, x.id)) } };
      }
      const now = written && pPrint(written.kind, written.id);
      return {
        ...i,
        options: options && options.map((o) => ({ title: o.title, fields: o.fields })),
        written: written && { module: written.module, kind: written.kind, id: written.id, parent: written.parent, day: written.day, gone: !now || (written.before != null && now === written.before) },
      };
    }),
  };
