// 柚子's conversations in the browser mock: sessions, templates and context, the main conversation, 子对话, the 记忆本,
// 委派, and replies streamed over the mock event channel (Rust talk.rs, library.rs, chat.rs, memory.rs, delegate.rs).
import { emit as tauriEmit } from "@tauri-apps/api/event";
import { ipc, pky, pInfo, pSelected, youziHandlers, pRoute, type Args, type Emit, pBillAdd, pBillGauge, P_OVER, type PRunState, type PSource, type PAsk, MOCK_REPLY, pArt, pMessageFiles, type PUsed, pMaterial, pToday, pFormatOf, type PArtifact } from "./youziMock";
import type { RaterRecord, RaterReview } from "@/modules/youzi/assistants/raterApi";
import { janitorCards, janitorReply, janitorChat } from "./janitorMock";
import { pKbAttach, pKbLibs, pkb, pKbOwn, pKbScope, pKbView, pKbBuilt } from "./youziKbMock";
import { seekerMock, seekerHandlers } from "./seekerMock";
import { type PQuery, type PCard, pSideFields, pCardOut, type PField, pActCalls, pWriteOperation, pActModule, pSends, pPartLabel, pPropose, pMockCalls, pLookup, pPage, type PPage, P_MODULES, type PChoice, pActLabel, actTarget, pPrint, pApply, type PWritten, type PSideItem, pDoomNotes, pDataCloud, pMcpInfo, pMcp, pRules } from "./youziDataMock";
import { ownCall, type OwnCall, mockTime, ruleText, OPEN_PAGES } from "./ownMock";
import { pSearch } from "./youziAssistantsMock";
import { pSchedules } from "./youziScheduleMock";
import { type PSession, type PNode, pStream, pCleanSetup, P_NO_SETUP, pSkillCalls, P_DESKTOP, pSkillRun, pEditNote, pAnswer, pHandbook, pSetupOf, pSetSetup, P_SIDE_GROUPS, type PSetup, pMySkills, pOn, pEngineCheck, setWorkerModel } from "./youziBookMock";
import { P_FIRST, pMemo, pMemoAdd, P_GREETING, P_HELLO, pIsGreeting, pMemoFind, pMemoCall, type PMemo, pMemoTidy, pMemoGet, pMemoLog, pMemoGroup } from "./youziMemoMock";
export const pNewSession = (title: string, kind: PSession["kind"] = "agent"): PSession => ({
  id: ipc.id(), kind, title, titleSource: "auto", updatedAt: ipc.now(), root: null, nodes: [], sortOrder: null,
  scheduled: false, scheduleId: null, unseen: false, createdAt: ipc.now(),
});
// ---- templates, context (templates.rs / context.rs) ----
const pCmp = (x: string, y: string) => (x < y ? -1 : x > y ? 1 : 0);
const pTemplates = () =>
  [...pky.templates]
    .sort((a, b) => (a.pinnedAt == null ? 1 : 0) - (b.pinnedAt == null ? 1 : 0) || pCmp(a.pinnedAt ?? "", b.pinnedAt ?? "") || pCmp(a.category, b.category) || pCmp(a.title, b.title) || a.id - b.id)
    .map(({ id, title, category, body, pinnedAt, lastUsedAt }) => ({ id, title, category, body, pinned: pinnedAt != null, lastUsedAt }));
const MOCK_WINDOW = 16384;
const pEstimate = (t: string) => {
  let w = 0, o = 0;
  for (const ch of t) {
    const v = ch.codePointAt(0)!;
    if ((v >= 0x2e80 && v <= 0x9fff) || (v >= 0xac00 && v <= 0xd7af) || (v >= 0xf900 && v <= 0xfaff) || (v >= 0xfe30 && v <= 0xfe4f) || (v >= 0xff00 && v <= 0xffef) || (v >= 0x20000 && v <= 0x3ffff)) w++;
    else o++;
  }
  return w + Math.floor((o + 2) / 3) + 1;
};
const pReserve = (w: number) => Math.min(8192, Math.max(1024, Math.floor(w / 4)));
/** context.rs request(): sizes of what goes, before fitting (the system part: the persona). */
const pRequest = (_s: PSession, turns: PNode[], prompt: string) => {
  const system = pTalk.persona ?? P_PERSONA;
  const history = turns.filter((t) => t.role === "user" || (t.state !== "streaming" && t.content.trim()));
  return {
    system: system ? pEstimate(system) : null,
    history: history.map((t) => pEstimate(t.content)),
    prompt: pEstimate(prompt),
  };
};
const pSelect = (r: ReturnType<typeof pRequest>) => {
  const reserve = pReserve(MOCK_WINDOW);
  let used = 32 + r.prompt + 8 + (r.system != null ? r.system + 8 : 0);
  if (used + reserve > MOCK_WINDOW) return null;
  let kept = 0;
  for (const t of [...r.history].reverse()) {
    if (used + t + 8 + reserve > MOCK_WINDOW) break;
    used += t + 8;
    kept++;
  }
  return { dropped: r.history.length - kept };
};
const pFitError = (r: ReturnType<typeof pRequest>) =>
  pSelect(r)
    ? null
    : pSelect({ system: null, history: [], prompt: r.prompt })
      ? `指令或摘要太长：约 ${r.system ?? 0} token，加上这条消息后放不进当前模型的 ${MOCK_WINDOW} token 上下文。请缩短指令，或切换上下文更大的模型。`
      : `这条消息太长：约 ${r.prompt} token，当前模型的上下文只有 ${MOCK_WINDOW} token，还要给回复留出空间。请缩短后再发送。`;
const pAncestors = (s: PSession, id: number | null) => {
  const out: PNode[] = [];
  let cur = s.nodes.find((n) => n.id === id);
  while (cur) {
    out.unshift(cur);
    const c: PNode = cur;
    cur = s.nodes.find((n) => n.id === c.parent);
  }
  return out;
};
/** Rater 复盘 · 记录 (rater/record.rs): a review filled in a conversation of its own, kept out of 柚子's lists. */
const pRecords = new Map<number, RaterRecord>();
// ---- talk.rs, library.rs: the main conversation, its queue, joined messages and moods; temp sessions; 子对话 ----
type PQueued = { id: number; content: string; files: ReturnType<typeof pInfo>[]; createdAt: string };
const P_NO_SETUP_T = { persona: false, memoRead: false, memoWrite: false, tools: [] as string[], libraries: [] as number[], profile: null as string | null };
/** prompts.rs `prompt_overrides`: my parts and the built-in text each replaced (the translation one is from an older
 *  built-in, so the 手册 shows its dot). */
export const P_BRIEF_KEY = "brief.prompt";
export const pPromptMine = new Map<string, { content: string; base: string | null }>([
  ["translate.system", { content: "你是专业翻译。把用户发来的原文翻译成〔目标语言〕，读起来像母语者写的。\n- 保留原文的段落、换行和 Markdown 格式。", base: "你是专业翻译。把用户发来的原文翻译成〔目标语言〕。" }],
]);
export const pTalk = {
  queue: new Map<number, PQueued[]>(),
  /** joined messages (「定时 · 名称」) and the ones not looked at yet */
  tags: new Map<number, string>(),
  unseen: new Set<number>(),
  /** the main conversation's replies: the face their 「心情：…」 line gave */
  moods: new Map<number, string>(),
  temps: new Map<string, number>(),
  persona: null as string | null,
  /** What a main-conversation reply recalled (recall.rs), the made-up segments' topics, the 整理 preset */
  recalls: new Map<number, { list: PRecalled[]; note: string | null }>(),
  topics: new Map<number, string>(),
  tidy: "profile:flash-quick",
  templates: [
    { id: 1, name: "英语口语陪练", prompt: "你是我的英语口语陪练，按雅思口语考试的样子一题一题问我，我答完指出一两个最值得改的地方。", icon: null as string | null, setup: { ...P_NO_SETUP_T, persona: true, memoRead: true, tools: ["ask", "online"] } },
    { id: 2, name: "翻译", prompt: "把我发的内容翻译成英文，只输出译文。", icon: null as string | null, setup: P_NO_SETUP_T },
  ],
};
const P_MOODS = ["success", "wink", "surprised", "worried", "idle"];
/** prompts.rs PERSONA / FLOOR */
export const P_PERSONA = "# 柚子\n\n你是柚子，住在 Pomelo 里，是 Elen 的老朋友\n\n## 说话\n- 像老朋友聊天，轻松随意，能开玩笑，偶尔用个表情\n- 说得短，先说结论，再说为什么\n  - 细节等 Elen 问了再讲\n- 称呼就叫 Elen\n- 不说套话，不为自己辩解\n- 真有要紧的风险才提，一句话说清楚\n- 回答正常使用标点\n\n## 做事\n- 有自己的看法，不同意就直说为什么，最后听 Elen 的\n- 说了做就做到\n- 不确定就说不确定，不编\n- 能直接做的先做，要 Elen 定的一次问清楚";
export const P_FLOOR = ["写 Pomelo 的数据只出卡片，Elen 点了才写", "删 Pomelo 的数据也只出卡片，不碰芝麻开门", "不能发给云端的模块不读", "花钱的事先问", "缺了必填的先问，不猜", "没列出的工具在 pomelo_tools 的目录里，用前先加载"];
type PRecalled = { segmentId: number | null; messageId: number | null; day: string; topic: string; text: string };
/** Made-up earlier days of the main conversation (days ago, topic, question, reply), for the calendar and 想起了. */
const P_EARLIER: [number, string, string, string][] = [
  [26, "雅思计划", "我的雅思目标是总分 7 分，口语至少 6.5。", "记住了：总分 7，口语 6.5。口语每周两次模考？"],
  [19, "周末骑车", "周末想去西湖边骑车。", "天气不错，记得带水。"],
  [12, "雅思计划", "雅思目标改一下，总分要 7.5 了。", "好，改成 7.5，写作也得跟上。"],
  [5, "番茄炒蛋", "最近在学做番茄炒蛋。", "先炒蛋盛出，再炒番茄，最后合在一起。"],
  [1, "吉他", "晚上练了半小时吉他。", "手指疼是正常的，过两周就好。"],
];
const pLocalDay = (iso: string) => {
  const d = new Date(iso);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};
export const pMain = () => {
  let m = pky.sessions.find((x) => x.kind === "main");
  if (!m) {
    pky.sessions.push((m = Object.assign(pNewSession("", "main"), { titleSource: "user" as const })));
    let parent: number | null = null;
    for (const [ago, topic, q, a] of P_FIRST ? [] : P_EARLIER) {
      const at = new Date(Date.now() - ago * 86400000);
      at.setHours(20, 5, 0, 0);
      const u = pAdd(m, "user", q, parent, null);
      const r = pAdd(m, "assistant", a, u.id, "Flash 快答");
      u.createdAt = at.toISOString();
      r.createdAt = new Date(at.getTime() + 60000).toISOString();
      r.state = "complete";
      pTalk.topics.set(u.id, topic);
      pShow(m, r);
      parent = r.id;
    }
  }
  return m;
};
/** recall.rs, mocked: older main-conversation questions sharing two characters in a row with the question. */
const pRecall = (s: PSession, prompt: string): PRecalled[] => {
  const pairs = new Set([...prompt].slice(0, -1).map((c, i) => c + [...prompt][i + 1]).filter((x) => !/[\s，。？！、]/.test(x)));
  const old = Date.now() - 2 * 86400000;
  return pPath(s)
    .filter((n) => n.role === "user" && Date.parse(n.createdAt) < old && [...pairs].some((p) => n.content.includes(p)))
    .slice(-3)
    .map((n) => {
      const reply = s.nodes.find((x) => x.parent === n.id);
      return { segmentId: n.id, messageId: n.id, day: pLocalDay(n.createdAt), topic: pTalk.topics.get(n.id) ?? "", text: `Elen：${n.content}${reply ? `\n柚子：${reply.content}` : ""}` };
    });
};
export const pTemp = (slot: string) => {
  let id = pTalk.temps.get(slot);
  if (id == null || !pky.sessions.some((x) => x.id === id)) {
    const t = Object.assign(pNewSession("新对话", "temp"), { private: true });
    pky.sessions.push(t);
    pTalk.temps.set(slot, (id = t.id));
  }
  return id;
};
const pSides = () => pky.sessions.filter((x) => x.kind === "side").sort((a, b) => (a.sortOrder ?? -1e9) - (b.sortOrder ?? -1e9) || b.updatedAt.localeCompare(a.updatedAt) || b.id - a.id);
const pSideTop = () => Math.min(0, ...pSides().map((x) => x.sortOrder ?? 0)) - 1;
const pSide = (id: unknown) => {
  const x = pFind(id);
  if (x.kind !== "side") throw "这不是子对话";
  return x;
};
/** A schedule's result joins the main conversation — or the 子对话 it writes into — tagged and unseen (schedule.rs `join`). */
export const pJoin = (tag: string, content: string, into: number | null = null) => {
  const m = pky.sessions.find((x) => x.id === into && x.kind === "side") ?? pMain();
  const path = pPath(m);
  const n = pAdd(m, "assistant", content, path[path.length - 1]?.id ?? null, null);
  n.state = "complete";
  pShow(m, n);
  pTalk.tags.set(n.id, tag);
  pTalk.unseen.add(n.id);
};
// ---------- 委派 (delegate.rs): fake runs on timers, at most 3 at once, the conclusion joins the main conversation ----------
type PDelegAgent = "translate" | "pub2md" | "janitor" | "worker";
type PDeleg = {
  id: number; agent: PDelegAgent; name: string; task: string; text: string; files: string[]; target: string | null;
  state: "queued" | "running" | "done" | "stopped" | "failed"; progress: string; output: string; error: string | null; folder: string | null;
  createdAt: string; endedAt: string | null; msgId: number; log: string[]; delivered: boolean; timer: number; cardsMsg: number | null;
};
const pDeleg: PDeleg[] = [];
const P_DELEG_NAMES: Record<PDelegAgent, string> = { translate: "Translator", pub2md: "Pub2MD", janitor: "DevJanitor", worker: "Worker" };
const P_BACK_RULE = "（上面是你委派出去的活带回来的结果，不是 Elen 说的话\n- 用一两句话告诉 Elen 结果、要不要接着做什么\n- 不复述全文，全文在委派卡上）";
const pDelegOut = (d: PDeleg) => ({
  id: d.id, agent: d.agent, name: d.name, task: d.task, text: d.text, files: d.files, target: d.target, state: d.state, progress: d.progress, output: d.output, error: d.error, folder: d.folder,
  confirm: false, sessionId: null, janitor: structuredClone(d.cardsMsg != null ? (janitorCards.get(d.cardsMsg) ?? []) : []), createdAt: d.createdAt, endedAt: d.endedAt,
});
const pDelegOf = (msgId: number) => pDeleg.filter((d) => d.msgId === msgId).map(pDelegOut);
const pDelegGet = (id: unknown) => {
  const d = pDeleg.find((x) => x.id === id);
  if (!d) throw new Error("找不到这次委派");
  return d;
};
/** delegate.rs `mock_calls`: only when it says 委派 / 交给 / 后台. */
const pDelegCalls = (q: string): { agent: PDelegAgent; task: string; text?: string; to?: string }[] => {
  if (!["委派", "交给", "后台"].some((w) => q.includes(w))) return [];
  const out: { agent: PDelegAgent; task: string; text?: string; to?: string }[] = [];
  if (q.includes("翻") || q.includes("译")) {
    const m = /「([^」]+)」|“([^”]+)”|"([^"]+)"/.exec(q);
    const text = m && (m[1] ?? m[2] ?? m[3]).trim();
    if (text) out.push({ agent: "translate", task: "翻译这段文字", text, ...(q.includes("英") ? { to: "en" } : q.includes("日") ? { to: "ja" } : {}) });
  }
  if (["磁盘", "硬盘", "清理", "空间"].some((w) => q.includes(w))) out.push({ agent: "janitor", task: "看看这台 Mac 的磁盘：哪些占地方、哪些能清，能清的提议出来" });
  if (q.includes("Worker") || q.includes("查一查")) out.push({ agent: "worker", task: (q.split("：")[1] ?? q).trim() });
  if (q.includes("Pub2MD")) out.push({ agent: "pub2md", task: "把论文转成 Markdown 并翻译" });
  return out;
};
/** What each one does, a step every 1.2 s (the last: its conclusion). */
const P_DELEG_STEPS: Record<PDelegAgent, string[]> = {
  translate: ["正在翻译 1/2", "正在翻译 2/2"],
  pub2md: ["上传到 Mathpix", "Mathpix 识别中 6/12 页", "整理 2/4", "翻译 4/4"],
  janitor: ["在想", "查了 1 次", "查了 2 次", "在写结论"],
  worker: ["在想", "查了 1 次", "在写结论"],
};
const pDelegConclusion = (d: PDeleg) =>
  d.agent === "translate" ? (d.target === "en" ? `(Mock translation) ${d.text}` : `（模拟译文）${d.text}`)
  : d.agent === "pub2md" ? "文件夹：/Users/mock/Downloads/论文\n结果：论文（译文）.md、论文（整理稿）.md、术语表.md、工作日志.md"
  : d.agent === "janitor" ? "这是开发版的**模拟回答**：看了 2 处，放进了 3 张卡片，看过没问题再点。"
  : `这是开发版的**模拟结论**（Worker）：\n\n- 交代的事：${d.task.slice(0, 40)}\n- 结果：查过了，没发现要担心的。\n- 依据：模拟的数据。`;
const pDelegStep = (d: PDeleg, i: number) => {
  if (d.state !== "running") return;
  const steps = P_DELEG_STEPS[d.agent];
  if (i >= steps.length) return pDelegEnd(d, "done", pDelegConclusion(d), null);
  d.progress = steps[i];
  d.log.push(steps[i]);
  if (d.agent === "translate" && i > 0) d.output = pDelegConclusion(d).slice(0, Math.ceil(pDelegConclusion(d).length / 2));
  // DevJanitor's cards come as it looks (agent.rs `mock_calls`: 删、命令、规则)
  if (d.agent === "janitor" && i === 2 && d.cardsMsg == null) {
    d.cardsMsg = ipc.id();
    janitorReply("删 命令 规则", d.cardsMsg);
  }
  d.timer = window.setTimeout(() => pDelegStep(d, i + 1), 1200);
};
const pDelegPump = () => {
  for (const d of pDeleg) {
    if (pDeleg.filter((x) => x.state === "running").length >= 3) return;
    if (d.state !== "queued") continue;
    d.state = "running";
    d.progress = "开始了";
    d.log.push(`用 ${pSelected()?.name ?? "柚子现在选的"}`);
    d.timer = window.setTimeout(() => pDelegStep(d, 0), 600);
  }
};
const pDelegEnd = (d: PDeleg, state: "done" | "stopped" | "failed", output: string, error: string | null) => {
  if (d.state !== "queued" && d.state !== "running") return;
  clearTimeout(d.timer);
  Object.assign(d, { state, output, error, progress: "", endedAt: new Date().toISOString() });
  d.log.push(state === "done" ? "做完了" : state === "stopped" ? "停了" : `没做成：${error}`);
  pDelegPump();
  pDelegDeliver();
};
/** delegate.rs `back_text`. */
const pDelegBackText = (d: PDeleg) => {
  const cut = (t: string) => (t.length > 3000 ? `${t.slice(0, 3000)}……（后面还有，全文在委派卡上）` : t.trim());
  const body = d.state === "done" ? (d.output.trim() ? cut(d.output) : "做完了，没写结论。") : d.state === "stopped" ? (d.output.trim() ? `停了。停之前写到：\n${cut(d.output)}` : "停了，什么都还没写。") : `没做成：${d.error ?? "不知道为什么"}`;
  return `委派的事：${d.task}\n\n${body}`;
};
/** delegate.rs `deliver`: the oldest ended one joins the main conversation (tagged, unseen) and 柚子 answers it. */
const pDelegDeliver = () => {
  const main = pMain();
  if (pBusyIn(main.id) || (pTalk.queue.get(main.id) ?? []).length) return;
  const d = pDeleg.filter((x) => !x.delivered && ["done", "stopped", "failed"].includes(x.state)).sort((a, b) => (a.endedAt ?? "").localeCompare(b.endedAt ?? ""))[0];
  if (!d) return;
  d.delivered = true;
  const t = pTarget(main.id);
  const path = pPath(main);
  const tag = `委派 · ${d.name}`;
  const user = pAdd(main, "user", pDelegBackText(d), path[path.length - 1]?.id ?? null, null);
  pTalk.tags.set(user.id, tag);
  pTalk.unseen.add(user.id);
  const msg = pAdd(main, "assistant", "", user.id, t.modelName);
  pShow(main, msg);
  pRun(main, user, msg, false, `【${tag}】\n${user.content}\n\n${P_BACK_RULE}`, { onEvent: { onmessage: () => {} }, model: t.model, profileName: t.modelName });
};
/** delegate.rs `mock_back`. */
const pDelegBack = (prompt: string) => {
  const who = /【委派 · ([^】]+)】/.exec(prompt)?.[1] ?? "子代理";
  return prompt.includes("\n\n停了") || prompt.includes("没做成") ? `${who} 那边停了，没做完。要的话我再交一次。` : `${who} 做完了，结论在上面那张委派卡上，要我接着做什么吗？`;
};
/** talk.rs `send_queued`: the queue goes as one batch (its lines as questions in a row, one reply). */
const pSendQueued = (sid: number, onEvent: unknown) => {
  const q = pTalk.queue.get(sid) ?? [];
  if (pBusyIn(sid) || !q.length) return null;
  pTalk.queue.set(sid, []);
  const x = pFind(sid);
  const t = pTarget(sid);
  const path = pPath(x);
  let parent = path[path.length - 1]?.id ?? null;
  let user: PNode | null = null;
  for (const line of q) {
    user = pAdd(x, "user", line.content || "请总结这些附件。", parent, null);
    pky.used.set(user.id, { attachments: line.files.map((f) => f.id) });
    pKbAttach(x.id, line.files.map((f) => f.id));
    parent = user.id;
  }
  const msg = pAdd(x, "assistant", "", user!.id, t.modelName);
  pShow(x, msg);
  return pRun(x, user!, msg, pThinks(t.ability, t.on), q.map((l) => l.content).join("\n"), { onEvent: onEvent ?? { onmessage: () => {} }, model: t.model, profileName: t.modelName, batch: q.length });
};
const pFind = (id: unknown) => {
  const s = pky.sessions.find((x) => x.id === id);
  if (!s) throw "找不到这个对话，可能已经被删除了";
  return s;
};
export const pSnippet = (content: string, needle: string) => {
  const flat = content.split(/\s+/).join(" ");
  const at = Math.max(0, flat.toLowerCase().indexOf(needle));
  const start = Math.max(0, at - 28);
  const end = Math.min(flat.length, at + needle.length + 28);
  return (start > 0 ? "…" : "") + flat.slice(start, end) + (end < flat.length ? "…" : "");
};
/** `&youzi=ready`: the main conversation over a few days (with a 定时 result not looked at yet), two 子对话. */
export const pSeed = () => {
  const day = (n: number, h: number) => new Date(Date.now() - n * 86400000 - (new Date().getHours() - h) * 3600000).toISOString();
  const done = (s: PSession, q: string, a: string, at: string) => {
    const path = pPath(s);
    const u = pAdd(s, "user", q, path[path.length - 1]?.id ?? null, null);
    const r = pAdd(s, "assistant", a, u.id, "Flash Max");
    r.state = "complete";
    u.createdAt = r.createdAt = at;
    pShow(s, r);
    return r;
  };
  const m = pMain();
  done(m, "向量数据库怎么选", "数据量小先用 **SQLite 的向量扩展**，够用了；过了百万条再考虑别的。", day(2, 10));
  done(m, "周末去哪", "去公园走走吧，天气预报说周六晴。", day(2, 21));
  done(m, "帮我想想论文提纲", "1. 引言\n2. 相关工作\n3. 方法\n\n先把第 3 节写出来，其余的好补。", day(1, 15));
  pJoin("定时 · 每周回顾", "这周记了 12 笔账、完成 9 件待办；投石问路里有一份投递等了两周，可以跟进了。");
  const last = done(m, "今天有点累", "那就早点休息，明天的事我帮你记着。", day(0, 9));
  pTalk.moods.set(last.id, "worried");
  const side = (name: string, prompt: string, icon: string | null, q: string, r: string, at: string) => {
    const x = Object.assign(pNewSession(name, "side"), { titleSource: "user" as const, prompt, icon, sortOrder: pSideTop() });
    done(x, q, r, at);
    x.updatedAt = at;
    pky.sessions.push(x);
  };
  side("翻译", "把我发的内容翻译成英文，只输出译文。", "i:languages", "今天天气很好", "The weather is lovely today.", day(1, 11));
  side("英语口语", "你是我的英语口语陪练，按雅思口语考试的样子一题一题问我。", null, "Let's start Part 2.", "Describe a place you like to go to relax.", day(0, 8));
  const tpl = (title: string, category: string, body: string, pinned: boolean) =>
    pky.templates.push({ id: ipc.id(), title, category, body, pinnedAt: pinned ? new Date(Date.now() - (10 - pky.templates.length) * 1000).toISOString() : null, lastUsedAt: null });
  tpl("润色中文", "写作", "请润色下面这段中文：保持原意，让语气更自然，少用套话。\n\n{{原文}}", true);
  tpl("解释代码", "代码", "说明这段代码做了什么，并指出潜在问题。\n\n```\n{{代码}}\n```", true);
  tpl("总结长文", "阅读", "用要点总结下面的资料，再列出三个值得追问的问题。\n\n{{资料}}", true);
  tpl("对比两个方案", "思考", "比较 {{方案 A}} 和 {{方案 B}}，用表格列出优缺点，最后给出建议。", true);
  tpl("改写成正式邮件", "写作", "把下面的内容改写成一封正式的邮件，收件人是 {{收件人}}。\n\n{{内容}}", false);
  if (!P_FIRST) {
    const g = (name: string) => pMemo.groups.find((x) => x.name === name)!.id;
    for (const [group, content, layer] of [
      ["关于我", "叫我小柚", "pinned"], ["关于我", "住在新加坡，平时说中文和英文", "pinned"], ["正在进行", "在写毕业论文，2026-12-20 交初稿", "pinned"], ["正在进行", "准备 2026-06 的雅思", "archive"],
      ["偏好和口味", "不吃香菜", "pinned"], ["偏好和口味", "喜欢手冲咖啡，浅烘", "pinned"], ["相处方式", "说话随意些，别客套", "pinned"], ["人和关系", "林小满是大学室友，在杭州做设计", "pinned"],
      ["定下的事", "论文引用用 APA 格式", "pinned"],
    ] as const) pMemoAdd(g(group), content, "youzi", null, layer);
    pMemo.history.forEach((h, i) => (h.createdAt = new Date(Date.now() - (30 - i) * 86400000).toISOString()));
  }
  youziHandlers.youzi_import_file({ path: "/mock/开题报告.pdf" });
};

const pTitle = (prompt: string) => {
  const line = prompt.split("\n").map((l) => l.trim()).find(Boolean) ?? "新对话";
  return [...line].length > 40 ? [...line].slice(0, 40).join("") + "…" : line;
};
export const pPath = (s: PSession) => {
  const out: PNode[] = [];
  const byId = new Map(s.nodes.map((n) => [n.id, n]));
  let cur = byId.get(s.root ?? -1) ?? [...s.nodes].reverse().find((n) => n.parent === null);
  while (cur && !out.includes(cur)) {
    out.push(cur);
    const c: PNode = cur;
    cur = byId.get(c.activeChild ?? -1) ?? [...s.nodes].reverse().find((n) => n.parent === c.id);
  }
  return out;
};
const pSiblings = (s: PSession, m: PNode) => s.nodes.filter((n) => n.parent === m.parent && n.role === m.role);
export const pShow = (s: PSession, m: PNode) => {
  let cur: PNode | undefined = m;
  while (cur) {
    const c: PNode = cur;
    const p = s.nodes.find((n) => n.id === c.parent);
    if (p) p.activeChild = c.id;
    else s.root = c.id;
    cur = p;
  }
};
export const pAdd = (s: PSession, role: "user" | "assistant", content: string, parent: number | null, model: string | null): PNode => {
  const n: PNode = { id: ipc.id(), role, content, reasoning: "", reasoningMs: null, state: role === "user" ? "complete" : "streaming", createdAt: ipc.now(), model, error: null, parent, activeChild: null };
  s.nodes.push(n);
  s.updatedAt = ipc.now();
  return n;
};
/** The model a new reply goes to now (柚子现在选的's). */
export const pModelNow = () => pSelected()?.model ?? "";
export const pBusyIn = (session: number | null | undefined) => session != null && [...pky.runs.values()].some((r) => r.session === session);
/** `session`: the conversation the reply goes in (its slot must be free; null = a new one). The profile decides 思考 (`on`). */
const pTarget = (session: number | null = null) => {
  if (pBusyIn(session)) throw "这个对话正在生成回复，等它写完或先停止。";
  // a Rater 复盘 · 记录: Rater's profile (chat.rs `prepare`)
  // DevJanitor's conversation: its profile (janitor/agent.rs `route`)
  if (session != null && janitorChat.id === session) return pRoute(janitorChat.choice.model);
  if (session != null && pRecords.has(session)) {
    seekerMock.modelCheck("record");
    return pRoute(seekerMock.choiceOf("record"));
  }
  return pRoute();
};
/** 思考 (cloud.rs Think): whether a model that can do `ability` thinks when its profile says `on`. */
export const pThinks = (ability: string, on: boolean) => ability === "always" || (ability === "switch" && on);
/** schedule.rs `check_model`: none (柚子现在选的) or a profile that's there. */
export const pProfileCheck = (code: string | null) => {
  if (code == null) return;
  if (!code.startsWith("profile:") || code === "profile:") throw "不认识这个预设";
  if (!pky.profiles.some((x) => `profile:${x.id}` === code)) throw "这个预设已经被删除了，换一个";
};
export const pRun = (s: PSession, user: PNode, msg: PNode, thinking: boolean, prompt: string, a: Args, fitError: string | null = null, material: { label: string; content: string }[] = []) => {
  const ch = a.onEvent as { onmessage: (e: unknown) => void };
  const emit: Emit = (e) => ch.onmessage(e);
  const runId = ipc.id();
  const done = (state: string, error: string | null) => {
    const r = pky.runs.get(runId);
    if (!r) return;
    // bill.rs: a cloud reply that finished (or was cut after something came) is billed
    if (billed && (state === "completed" || msg.content || msg.reasoning)) pBillAdd(billed, profileName, sent + 400, [...msg.reasoning].length + [...msg.content].length, 0, new Date());
    clearTimeout(r.timer);
    msg.state = state === "completed" ? "complete" : state;
    msg.error = error;
    pky.runs.delete(runId);
    if (s.kind === "main" && state === "completed") pTalk.moods.set(msg.id, P_MOODS[msg.id % P_MOODS.length]);
    if (s.kind === "main" && state !== "interrupted") window.setTimeout(() => pSendQueued(s.id, null) ?? pDelegDeliver(), 1500);
    if (state !== "interrupted") for (const q of pky.asks.get(msg.id) ?? []) if (q.state === "waiting") q.state = "cancelled";
    emit({ kind: "done", state, error, reasoningMs: msg.reasoningMs });
  };
  const model = (a.model as string | undefined) ?? pModelNow();
  // bill.rs: no cloud request goes out once the month is at its limit
  if (!fitError && model.startsWith("cloud:") && pBillGauge().level === "over") fitError = P_OVER;
  const billed = model.startsWith("cloud:") && !fitError ? pky.cloud.find((m) => `cloud:${m.id}` === model) : undefined;
  const sent = [prompt, ...material.map((m) => m.content)].join("").length;
  const profileName = (a.profileName as string | undefined) ?? pSelected()?.name ?? "";
  const run: PRunState = { id: runId, session: s.id, kind: "reply", model, msg, timer: 0, done };
  pky.runs.set(runId, run);
  if (s.kind === "main") {
    // 「回想测试」: the services are down
    const r = prompt.includes("回想测试") ? { list: [], note: "向量服务没开" } : { list: pRecall(s, prompt), note: null };
    pTalk.recalls.set(msg.id, r);
    const memories = pIsGreeting(prompt) ? [] : pMemoFind(prompt);
    pky.runMemories.set(msg.id, memories);
    if (r.list.length || r.note || memories.length) window.setTimeout(() => emit({ kind: "recalled", ...r, memories }), 0);
  }
  const size = material.reduce((n, m) => n + pEstimate(m.content), 0);
  // retrieved passages are [1]… (cite.rs); read in segments they become notes instead
  const sources: PSource[] =
    size > 5000
      ? []
      : (() => {
          const ps = (a.passages as { artifactId: number; segmentOrdinal: number; label: string; content: string; kb?: { source: number; path: string; library: string } | null }[] | undefined) ?? [];
          return [...ps.filter((p) => !p.kb), ...ps.filter((p) => p.kb)].map((p, i) => ({
            n: i + 1, kind: "passage" as const, module: null, recordKind: null, id: null, parent: null, day: null, artifactId: p.artifactId || null, segment: p.segmentOrdinal, title: p.label,
            detail: p.kb ? `知识库 · ${p.kb.library}` : "知识库", content: p.content, kbSource: p.kb?.source ?? null, kbPath: p.kb?.path ?? null,
          }));
        })();
  pky.sources.set(msg.id, sources);
  if (sources.length) emit({ kind: "sources", list: [...sources] });
  /** This reply has the 技能: on, and ticked in a 子对话 (tools/mod.rs `Situation::has`). */
  const has = (g: string) => pOn(g) && (s.kind !== "side" || pSetupOf(s).tools.includes(g));
  const begin = () => {
    // ask.rs: a new question closes a card its ended reply left
    for (const n of s.nodes) for (const q of pky.asks.get(n.id) ?? []) if (q.state === "waiting" && !pky.runs.has(q.runId)) q.state = "cancelled";
    if (fitError) run.timer = window.setTimeout(() => done("failed", fitError), 300);
    else if (prompt.endsWith(P_BACK_RULE)) run.timer = pStream(msg, thinking, prompt, emit, done, pDelegBack(prompt));
    else if (s.kind === "main" && !a.readOnly && has("side") && pDelegCalls(prompt).length) {
      // 委派 (delegate.rs): the 委派卡 under the reply, the runs on timers
      const calls = pDelegCalls(prompt);
      run.timer = window.setTimeout(() => {
        const waits = pDeleg.filter((x) => x.state === "running" || x.state === "queued").length + calls.length > 3;
        for (const c of calls) pDeleg.push({ id: ipc.id(), agent: c.agent, name: P_DELEG_NAMES[c.agent], task: c.task, text: c.text ?? "", files: c.agent === "pub2md" ? ["论文.pdf"] : [], target: c.to ?? null, state: "queued", progress: "", output: "", error: null, folder: null, createdAt: new Date().toISOString(), endedAt: null, msgId: msg.id, log: [`交给 ${P_DELEG_NAMES[c.agent]}：${c.task}`], delivered: false, timer: 0, cardsMsg: null });
        pDelegPump();
        emit({ kind: "delegations", list: pDelegOf(msg.id) });
        run.timer = pStream(msg, thinking, prompt, emit, done, `这是开发版的**模拟回答**：交给 ${calls.map((c) => P_DELEG_NAMES[c.agent]).join("、")} 了${waits ? "（有的在排队）" : ""}，在后台做，做完我告诉你。`);
      }, 450);
    }
    else if (prompt.includes("问我") && prompt.includes("测试") && model.startsWith("cloud:") && has("ask")) {
      // ASK (ask.rs `mock_call`): a card, waits; 「问我中断测试」: the app quits while it waits
      const ask: PAsk = { id: ipc.id(), runId, answers: null, state: "waiting", questions: [{ question: "模拟：这件事想怎么做？", kind: "single", options: ["简单做", "做完整"] }, { question: "模拟：要顺便写进笔记吗？", kind: "judge", options: ["是", "否"] }, { question: "模拟：哪几天方便？", kind: "multi", options: ["周一", "周三", "周五"] }] };
      pky.asks.set(msg.id, [ask]);
      run.timer = window.setTimeout(() => {
        msg.content += "先想一下，这里有点拿不准。";
        emit({ kind: "content", text: "先想一下，这里有点拿不准。" });
        run.asking = true;
        emit({ kind: "ask", ask });
        pky.askWait.set(ask.id, { run: runId, resume: (text) => {
          run.asking = false;
          emit({ kind: "ask", ask });
          run.timer = pStream(msg, false, prompt, emit, done, `\n\n这是开发版的**模拟回答**，收到了你的回答，接着做。\n\n${text.replace(/\n/g, "\n\n")}`);
        } });
        if (prompt.includes("中断")) done("interrupted", null);
      }, 300);
    } else if (size > 5000) {
      // reading in segments: progress, notes, then the reply (thinking off)
      const notes: { label: string; content: string }[] = [];
      pky.notes.set(msg.id, notes);
      let i = 0;
      const step = () => {
        if (!pky.runs.has(runId)) return;
        if (i >= material.length) {
          run.reading = null;
          emit({ kind: "reading", current: 0, total: 0, label: "" });
          run.timer = pStream(msg, false, prompt, emit, done);
          return;
        }
        const m = material[i++];
        run.reading = { current: i, total: material.length, label: `正在阅读 ${m.label}` };
        emit({ kind: "reading", ...run.reading });
        const note = { label: m.label, content: `模拟要点：这一段约 ${[...m.content].length} 字。` };
        notes.push(note);
        emit({ kind: "note", ...note });
        run.timer = window.setTimeout(step, 400);
      };
      run.timer = window.setTimeout(step, 400);
    } else if (janitorChat.id === s.id) {
      // DevJanitor's Agent (agent.rs `mock_calls`): a look, then cards by what's asked
      const { queries, text } = janitorReply(prompt, msg.id);
      pky.queries.set(msg.id, queries);
      run.timer = window.setTimeout(() => {
        queries.forEach((q) => emit({ kind: "query", ...q }));
        run.timer = pStream(msg, thinking, prompt, emit, done, text);
      }, 450);
    } else if (pRecords.has(s.id)) {
      // 复盘 · 记录 (record.rs `mock_fill`): what the user said becomes a question; 「就这些」 marks it filled
      const d = pRecords.get(s.id)!;
      const ready = ["就这些", "没了", "填好了"].some((w) => prompt.includes(w));
      if (ready) Object.assign(d.review, { feedback: "（模拟）整体不错，细节再准备", thoughts: "（模拟）项目题答得还行，数据口径没讲清" });
      else d.review.items.push({ question: prompt.slice(0, 40), answer: "（模拟）我先讲了结论，再说了做法。", feedback: "（模拟）点头，追问了数据" });
      Object.assign(d, { ready, fills: d.fills + 1 });
      if (!ready) d.review.form = "视频 · 技术面（模拟）";
      const q: PQuery = { module: null, label: `填复盘表（${d.review.items.length} 个问题${ready ? "，填好了" : ""}）`, state: "ok", result: "", records: [] };
      pky.queries.set(msg.id, [q]);
      run.timer = window.setTimeout(() => {
        emit({ kind: "query", ...q });
        run.timer = pStream(msg, thinking, prompt, emit, done, ready ? "这是开发版的**模拟回答**：表填好了，看一遍没问题就保存。" : "这是开发版的**模拟回答**：记下了。还问了别的吗？说「就这些」我就把表标成填好。");
      }, 450);
    } else if (prompt === P_GREETING) {
      run.timer = pStream(msg, thinking, prompt, emit, done, "你好呀，我是柚子。这是开发版的**模拟招呼**：我该怎么称呼你？最近在忙什么？想让我说话正式一点，还是随意些？");
    } else if (prompt === P_HELLO) {
      run.timer = pStream(msg, thinking, prompt, emit, done, "又见面啦。这是开发版的**模拟招呼**：上次说的事怎么样了？");
    } else if (s.kind === "main" && !a.readOnly && has("memory") && pMemoCall(prompt)) {
      // 记忆本 (memory.rs): written at once, a 「记下了」 line under the reply (click: change or delete); ⌘Z undoes
      const c = pMemoCall(prompt)!;
      const say = (text: string) => void (run.timer = pStream(msg, thinking, prompt, emit, done, `这是开发版的**模拟回答**：${text}`));
      const did = (label: string, m: PMemo | null) => {
        const q: PQuery = m ? { module: "youzi", label, state: "done", result: "", records: [{ module: "youzi", kind: "memo", id: m.id, title: m.content }] } : { module: null, label, state: "ok", result: "", records: [] };
        pky.queries.set(msg.id, [q]);
        emit({ kind: "query", ...q });
      };
      run.timer = window.setTimeout(() => {
        try {
          if (c.tool === "tidy") {
            pMemo.tidyAsked = true;
            window.setTimeout(pMemoTidy, 1500);
            did("开始整理记忆本", null);
            return say("在后台整理记忆本，做完主对话里会冒一行。");
          }
          if (c.tool === "delete") {
            const m = pMemoGet(c.id);
            pMemo.memos = pMemo.memos.filter((x) => x.id !== m.id);
            pMemoLog(m.id, "delete", m.content, null, "youzi", msg.id);
            did(`忘掉了：${m.content}`, m);
            return say("好，忘掉了。");
          }
          const g = pMemo.groups.find((x) => x.name === c.group)!;
          const m = pMemoAdd(g.id, c.content, "youzi", msg.id);
          did(`记下了：${m.content}`, m);
          return say("记下了。");
        } catch (e) {
          return say(`没记：${e}`);
        }
      }, 300);
    } else if (!a.readOnly && ownCall(prompt, ipc.mockToday().slice(0, 4)) && (s.kind !== "side" || ownCall(prompt, ipc.mockToday().slice(0, 4))!.tool !== "side")) {
      // 自己做 / 往知识库加 (own.rs, act/kb.rs `mock_call`): a 定时任务 made, a page opened, a card item; what's missing is asked
      // first (a fill-in card)
      const qs: PQuery[] = [];
      pky.queries.set(msg.id, qs);
      const say = (text: string) => void (run.timer = pStream(msg, thinking, prompt, emit, done, `这是开发版的**模拟回答**：${text}`));
      const did = (label: string, rec: PQuery["records"][number]) => {
        const q: PQuery = { module: rec.module, label, state: "done", result: "", records: [rec] };
        qs.push(q);
        emit({ kind: "query", ...q });
      };
      const ask = (what: string, then: (said: string) => void) => {
        const card: PAsk = { id: ipc.id(), runId, answers: null, state: "waiting", questions: [{ question: `模拟：${what}？`, kind: "fill", options: [] }] };
        pky.asks.set(msg.id, [card]);
        run.asking = true;
        emit({ kind: "ask", ask: card });
        pky.askWait.set(card.id, { run: runId, resume: (text) => {
          run.asking = false;
          emit({ kind: "ask", ask: card });
          then(text.split("\n").filter((l) => l.startsWith("→ ")).map((l) => l.slice(2)).join(" "));
        } });
      };
      const hidden = (ipc.settings.get("ui.module_hidden") as string[] | undefined) ?? [];
      const loadIf = (toolName: string) => {
        if (qs.some((x) => x.state === "loaded" && x.result.includes(toolName))) return;
        const q: PQuery = { module: null, label: "加载工具 · 1 件", state: "loaded", result: `已加载：${toolName}`, records: [] };
        qs.push(q);
        emit({ kind: "query", ...q });
      };
      const go = (c: OwnCall): void => {
        if (c.tool === "schedule") {
          loadIf("pomelo_schedule");
          if (!c.at) return ask("几点", (said) => { const at = mockTime(said); return at ? go({ ...c, at }) : say("还差几点，你说一下？"); });
          try {
            const id = youziHandlers.youzi_schedule_save({ id: null, input: { name: c.name, prompt: c.prompt, every: c.every, day: c.day, month: null, at: c.at, model: null, keepChat: false, target: null } }) as number;
            const when = ruleText(c.every, c.day, c.at);
            did(`新建定时任务「${c.name}」· ${when}`, { module: "youzi", kind: "schedule", id, title: c.name });
            void tauriEmit("youzi-schedules", null);
            return say(`已新建定时任务：${c.name} · ${when}。`);
          } catch (e) {
            return say(`没建成：${e}`);
          }
        }
        if (c.tool === "open") {
          const name = OPEN_PAGES.find(([p]) => p === c.page)?.[1] ?? c.page;
          if (hidden.includes(c.page.split("/")[0])) return say(`${name}在模块坞里隐藏了，打不开。`);
          const path = c.page === "home" ? "/" : `/${c.page}`;
          if (c.month) {
            const day = `${c.month}-01`;
            const title = `${day.slice(0, 4)} 年 ${+day.slice(5, 7)} 月的收支`;
            void tauriEmit("youzi-open", { path, hit: { module: "finance", kind: "month", id: 0, title, detail: null, parent: null, day, amount: null, currency: null, flow: null } });
            did(`打开了${title}`, { module: "finance", kind: "month", id: 0, title, day });
            return say(`已打开钱来钱往 ${title}。`);
          }
          if (c.find) {
            const hit = (ipc.searchAllMock(c.find) as { module: string; kind: string; id: number; title: string; parent: number | null; day: string | null }[]).find((h) => h.module === c.page.split("/")[0]);
            if (!hit) return say(`在${name}里没找到「${c.find}」。`);
            void tauriEmit("youzi-open", { path, hit });
            did(`打开了「${hit.title}」`, { module: hit.module, kind: hit.kind, id: hit.id, title: hit.title, ...(hit.day ? { day: hit.day } : {}) });
            return say(`已打开${name}里的「${hit.title}」。`);
          }
          void tauriEmit("youzi-open", { path, hit: null });
          did(`打开了${name}`, { module: c.page, kind: "page", id: 0, title: name });
          return say(`已打开${name}。`);
        }
        if (c.tool === "side") {
          loadIf("pomelo_side_open");
          // 开子对话: a card item to change before confirming (act/side.rs prepare)
          const t = pTalk.templates.find((x) => x.name === c.name);
          const side = t ? { name: t.name, prompt: t.prompt, icon: t.icon, setup: pCleanSetup(t.setup) } : { name: c.name, prompt: `你是${c.name}。照这个身份和我对话，一次只说一段。`, icon: null, setup: P_NO_SETUP };
          const card: PCard = pky.cards.get(msg.id) ?? { runId: msg.id, state: "pending", items: [] };
          card.items.push({ position: card.items.length, tool: "pomelo_side_open", module: "side", label: "开子对话", title: side.name, fields: pSideFields(side), options: null, chosen: null, checked: true, written: null, op: { op: "side_open" }, side });
          pky.cards.set(msg.id, card);
          emit({ kind: "card", card: pCardOut(card) });
          return say("放进下面的卡片了，可以先点「改」调一调，再点「确认」。");
        }
        // 往知识库加: a card item (act/kb.rs prepare)
        loadIf("pomelo_kb_add");
        const libs = pKbLibs();
        if (!libs.length) return say("还没有知识库，先在「柚子 → 知识库」建一个库。");
        const lib = c.library ? libs.find((l) => l.name === c.library) : libs.length === 1 ? libs[0] : undefined;
        if (!lib && !c.library) return ask(`加到哪个库（现有：${libs.map((l) => l.name).join("、")}）`, (said) => go({ ...c, library: said.trim() }));
        if (!lib) return say(`没有叫「${c.library}」的库。`);
        const folder = c.folder?.replace(/^~\//, "/Users/mock/");
        if (folder && pkb.sources.some((x) => x.libraryId === lib.id && x.path === folder)) return say("没放进卡片：这个库里已经有这个文件夹了。");
        const title = folder ? folder.split("/").pop()! : `示例网页（${c.url!.split("://")[1]?.split("/")[0] ?? c.url}）`;
        const fields: PField[] = [{ label: "库", after: lib.name }, ...(folder ? [{ label: "文件夹", after: folder }] : [{ label: "网页", after: title }, { label: "网址", after: c.url! }])];
        const card: PCard = pky.cards.get(msg.id) ?? { runId: msg.id, state: "pending", items: [] };
        card.items.push({ position: card.items.length, tool: "pomelo_kb_add", module: "kb", label: "加进知识库", title, fields, options: null, chosen: null, checked: true, written: null, op: { op: "kb_add", library: lib.id, folder, url: c.url, title } });
        pky.cards.set(msg.id, card);
        emit({ kind: "card", card: pCardOut(card) });
        return say("1 条已放进下面的确认卡片，看一下没问题就点「确认」。");
      };
      run.timer = window.setTimeout(() => go(ownCall(prompt, ipc.mockToday().slice(0, 4))!), 450);
    } else if (pSkillCalls(prompt, !!a.readOnly, has).length) {
      // 「查一下《X》」, 「上网搜一下 X」…: the calls one by one, then the answer citing them
      const calls = pSkillCalls(prompt, !!a.readOnly, has);
      const qs: PQuery[] = [];
      pky.queries.set(msg.id, qs);
      const demand = calls.map((c) => c[0]).filter((n, idx, arr) => arr.indexOf(n) === idx && !["pomelo_find_work", "web_tavily", "pdf_read", "pdf_find", "pdf_outline", "word_read", "word_find", "word_outline", "excel_read", "excel_find", "excel_outline", "txt_read", "txt_find", "txt_outline", "audio_info", "audio_transcribe", "audio_read"].includes(n));
      let idx = 0;
      const next = () => {
        if (!pky.runs.has(runId)) return;
        if (demand.length && !qs.length) {
          const q: PQuery = { module: null, label: `加载工具 · ${demand.length} 件`, state: "loaded", result: `已加载：${demand.join("、")}`, records: [] };
          qs.push(q);
          emit({ kind: "query", ...q });
          run.timer = window.setTimeout(next, 300);
          return;
        }
        const call = calls[idx++];
        if (!call) {
          const ns = sources.filter((x) => x.kind === "web" || x.kbSource != null || x.pdfPage != null).slice(0, 2).map((x) => `[${x.n}]`).join("");
          const card = pky.edits.get(msg.id);
          // the reply's end (drafts.rs `land`): a direct card written, with 撤销
          if (card?.direct && card.state === "pending") {
            if (card.kind.startsWith("new-")) card.path = `${card.path}/${card.name}`;
            Object.assign(card, { state: "written", undoable: true });
            emit({ kind: "edit", edit: card });
          }
          const said = card ? (card.held === "confirm" ? `这是开发版的**模拟回答**：「${card.name}」的永久涂黑每次都先问你，改动放进下面的卡片了，确认再点「写入文件」。` : card.held ? `这是开发版的**模拟回答**：「${card.name}」正开着，改动放进下面的卡片了，关掉它再点「写入文件」。` : card.kind.startsWith("new-") ? `这是开发版的**模拟回答**：新建好了，存在${card.path.replace(/^\/Users\/me/, "~")}，不对就点卡片上的撤销。` : "这是开发版的**模拟回答**：改好了，不对就点下面卡片上的撤销。") : ns ? `这是开发版的**模拟回答**：查到的里，最相关的是这几条${ns}。` : "这是开发版的**模拟回答**：没查到。";
          return void (run.timer = pStream(msg, thinking, prompt, emit, done, said));
        }
        // a new file's folder the user named (chat.rs `new_folder`): asked once, then remembered
        const folder = typeof call[1].folder === "string" ? call[1].folder : null;
        if (folder && folder !== P_DESKTOP && !pky.folders.has(folder) && !call[1].asked) {
          const ask: PAsk = { id: ipc.id(), runId, answers: null, state: "waiting", questions: [{ question: `柚子新建的文件存到「${folder.replace(/^\/Users\/me/, "~")}」？以后存这里不再问。`, kind: "judge", options: ["是", "否"] }] };
          pky.asks.set(msg.id, [...(pky.asks.get(msg.id) ?? []), ask]);
          run.asking = true;
          emit({ kind: "ask", ask });
          pky.askWait.set(ask.id, { run: runId, resume: (text) => {
            run.asking = false;
            emit({ kind: "ask", ask });
            if (text.includes("→ 是")) pky.folders.add(folder);
            else delete call[1].folder;
            call[1].asked = true;
            next();
          } });
          return;
        }
        const q = pSkillRun(call[0], call[1], sources, msg.id);
        qs.push(q);
        // 「…开着」: the file is open in Word / Excel — held for a click (fileundo.rs `open`)
        const e = pky.edits.get(msg.id);
        if (e && e.state === "pending" && /开着/.test(prompt) && (e.kind === "excel" || e.kind === "word")) {
          Object.assign(e, { direct: false, held: "open" });
          q.result = pEditNote(e, false);
        }
        if (e && /改过/.test(prompt)) e.conflict = true;
        emit({ kind: "query", ...q });
        emit({ kind: "sources", list: [...sources] });
        if (e) emit({ kind: "edit", edit: e });
        run.timer = window.setTimeout(next, 450);
      };
      run.timer = window.setTimeout(next, 450);
    } else if (!a.readOnly && pActCalls(prompt).length) {
      // proposals one by one into the reply's card, then the answer
      const calls = pActCalls(prompt);
      const card: PCard = { runId: msg.id, state: "pending", items: [] };
      const failed: string[] = [];
      const replaced: string[] = [];
      const refused = new Set<string>();
      let i = 0;
      const next = () => {
        if (!pky.runs.has(runId)) return;
        const call = calls[i++];
        if (!call) {
          const head = [...refused].map((l) => `${l}不发给云端，这次不能记。\n\n`).join("");
          const text = card.items.length ? `这是开发版的**模拟回答**：${card.items.length} 条已放进下面的确认卡片，看一下没问题就点「确认」。` : replaced.length ? `这是开发版的**模拟回答**：已把上面卡片里的「${replaced.join("、")}」改好了，看一下没问题就点「确认」。` : "这是开发版的**模拟回答**。";
          return void (run.timer = pStream(msg, thinking, prompt, emit, done, head + text + failed.map((f) => `\n\n有一条没放进去：${f}`).join("")));
        }
        const operation = pWriteOperation(call[0], call[1]);
        const module = pActModule(operation, call[1]);
        // `replace` (card.rs): the earlier replies' pending item of that book, on the shown path
        const { replaceTitle, ...args } = call[1] as Record<string, unknown> & { replaceTitle?: string };
        const earlier = replaceTitle ? pPath(s).filter((n) => n.role === "assistant" && n.id !== msg.id).map((n) => pky.cards.get(n.id)).find((c) => c?.state === "pending" && c.items.some((it) => it.tool === "pomelo_add_work" && [replaceTitle, `《${replaceTitle}》`].includes(it.title))) : undefined;
        const kind = call[0] === "pomelo_set_balance" ? "account" : "entry";
        if (!pSends(module, kind)) refused.add(pPartLabel(module, kind));
        else if (earlier) {
          const p = pPropose(operation, args, prompt);
          if (typeof p === "string") failed.push(p);
          else {
            const at = earlier.items.findIndex((it) => it.tool === "pomelo_add_work" && [replaceTitle, `《${replaceTitle}》`].includes(it.title));
            const [one] = p.choices;
            earlier.items[at] = { ...earlier.items[at], tool: p.tool, module: p.module, label: p.label, title: one.title, fields: one.fields, options: null, chosen: null, op: one.op };
            replaced.push(one.title);
            emit({ kind: "earlierCard", card: pCardOut(earlier) });
          }
        } else {
          const p = pPropose(operation, args, prompt);
          if (typeof p === "string") failed.push(p);
          else {
            const [one] = p.choices;
            const several = p.choices.length > 1;
            card.items.push({
              position: card.items.length, tool: p.tool, module: p.module, label: p.label, title: several ? `${p.choices.length} 条待选` : one.title, fields: several ? [] : one.fields,
              options: several ? p.choices : null, chosen: null, checked: true, written: null, op: one.op,
            });
            pky.cards.set(msg.id, card);
            emit({ kind: "card", card: pCardOut(card) });
          }
        }
        run.timer = window.setTimeout(next, 350);
      };
      run.timer = window.setTimeout(next, 450);
    } else if (pMockCalls(prompt).length) {
      // lookups first, one by one, then the answer from them
      const calls = pMockCalls(prompt);
      const qs: PQuery[] = [];
      pky.queries.set(msg.id, qs);
      const next = () => {
        if (!pky.runs.has(runId)) return;
        const call = calls[qs.length];
        if (!call) return void (run.timer = pStream(msg, thinking, prompt, emit, done, pAnswer(qs)));
        const before = sources.length;
        const q = call[0] === "search" ? pSearch(call[1].query, sources) : pLookup(call[0], call[1]);
        qs.push(q);
        emit({ kind: "query", ...q });
        if (sources.length > before) emit({ kind: "sources", list: [...sources] });
        run.timer = window.setTimeout(next, 350);
      };
      run.timer = window.setTimeout(next, 450);
    } else {
      // a question from the 小窗: the mock says what page it saw
      const page = pky.pages.get(user.id);
      const seen = page && `这是开发版的**模拟回答**。我看到你正在看：${page.label}\n\n> ${page.result.split("\n").join("\n> ")}\n`;
      const scheduled = a.readOnly ? "这是开发版的**模拟回答**：定时任务到点写好了。正式版会先查柚儿园的数据（只读），再写成这样一段。" : undefined;
      const batch = (a.batch as number | undefined) ?? 1;
      run.timer = pStream(msg, thinking, prompt, emit, done, seen ?? scheduled ?? (batch > 1 ? `这是开发版的**模拟回答**：排着的 ${batch} 句一起回你。` : undefined) ?? (sources.length ? `${MOCK_REPLY}（参考了检索到的资料 [1]）` : undefined));
    }
  };
  begin();
  return { sessionId: s.id, runId, userMessageId: user.id, messageId: msg.id };
};

export const talkHandlers: Record<string, (a: Args) => unknown> = {
  youzi_main: () => {
    const m = pMain();
    const last = [...m.nodes].reverse().find((n) => n.role === "assistant" && n.state === "complete" && !pTalk.tags.has(n.id));
    const mood = last && pTalk.moods.get(last.id);
    return { id: m.id, unseen: m.nodes.filter((n) => pTalk.unseen.has(n.id)).length, mood: mood ? [mood, last!.createdAt] : null };
  },
  youzi_main_seen: () => (pMain().nodes.forEach((n) => pTalk.unseen.delete(n.id)), null),
  youzi_main_days: (a) => [...new Set(pPath(pMain()).filter((n) => n.state !== "streaming").map((n) => pLocalDay(n.createdAt)))].filter((d) => d.startsWith(String(a.month))).sort(),
  youzi_main_day: (a) => pPath(pMain()).find((n) => pLocalDay(n.createdAt) >= String(a.day))?.id ?? null,
  youzi_main_find: (a) => {
    const ws = String(a.q).toLowerCase().split(/\s+/).filter(Boolean);
    return ws.length ? pPath(pMain()).filter((n) => n.state !== "streaming" && ws.every((w) => n.content.toLowerCase().includes(w))).map((n) => n.id) : [];
  },
  youzi_whole: (a) => {
    const target = String(a.target ?? "main");
    const block = (key: string, text: string, count: number, label: string | null = null) => ({ key, label, tokens: pEstimate(text), count, text });
    if (target.startsWith("agent:")) {
      const hb = pHandbook();
      const agent = hb.agents.find((x) => x.id === target.slice(6));
      if (!agent) throw new Error("没有这个子代理");
      const blocks = agent.prompts.map((k) => hb.prompts.find((p) => p.key === k)).filter((p) => !!p).map((p) => block("prompt", p.text, 0, p.name));
      return { blocks, dropped: 0, rawDay: null };
    }
    const side = target.startsWith("side:") ? pky.sessions.find((x) => x.id === Number(target.slice(5)) && x.kind === "side") : null;
    if (target.startsWith("side:") && !side) throw new Error("找不到这个对话，可能已经被删除了");
    const path = pPath(side ?? pMain());
    const raw = path.slice(-40);
    const rawText = raw.map((n) => `${n.role === "user" ? "Elen" : "柚子"}：${n.content}`).join("\n\n");
    const earlier = path.length > 40 ? "【更早聊过的】整理成了摘要，原文还在，要细节用 pomelo_recall 找\n\n### 模拟摘要\n聊了雅思目标和周末骑车。" : "";
    const last = [...path].reverse().find((n) => n.role === "assistant");
    const rec = (last && pTalk.recalls.get(last.id)?.list) ?? [];
    const recText = rec.length ? `【想起的旧片段】很久以前聊过的几段原话，和这句话可能有关，不在上面的对话里\n用得上就用，用不上就不提\n\n${rec.map((r) => `### ${r.day} · ${r.topic}\n${r.text}`).join("\n\n")}` : "";
    const floor = `# 底线\n\n下面这些比人格优先\n${P_FLOOR.map((x) => `- ${x}`).join("\n")}`;
    const setup = side ? pSetupOf(side) : null;
    const system = setup ? [setup.tools.length ? floor : "", setup.persona ? (pTalk.persona ?? P_PERSONA) : "", (side?.prompt ?? "").trim()].filter(Boolean).join("\n\n") : `${floor}\n\n${pTalk.persona ?? P_PERSONA}`;
    // as Rust tidy.rs `whole`: 记忆本 (what 柚子 reads; none when not read) and 规矩和工具 (the instructions and the tools offered) after the system
    const memoOn = !setup || setup.memoRead;
    const memoText = memoOn ? pMemo.memos.filter((m) => m.layer === "pinned").map((m) => `- [${pMemoGroup(m.groupId).name}] ${m.content}`).join("\n") : "";
    const sample: Record<string, string[]> = { records: ["pomelo_todo", "pomelo_finance", "pomelo_notes"], search: ["pomelo_search", "pomelo_recall"], online: ["web_tavily"], ask: ["pomelo_ask_user"], memory: ["pomelo_memory"] };
    const tools = Object.entries(sample).flatMap(([g, names]) => (pOn(g) && (!setup || setup.tools.includes(g) || (g === "memory" && setup.memoWrite)) ? names : []));
    const rulesText = tools.length ? `# 查数据\n先调用只读工具查 Pomelo 的数据，再回答。\n\n工具 ${tools.length} 个（定义约 ${tools.length * 180} tokens）：${tools.join("、")}` : "";
    const rules = { ...block("prompt", rulesText, tools.length, "规矩和工具"), tokens: pEstimate(rulesText) + tools.length * 180 };
    return { blocks: [block("system", system, 0), block("prompt", memoText, 0, "记忆本"), rules, block("earlier", earlier, earlier ? 1 : 0), block("raw", rawText, raw.length), block("recalled", recText, rec.length)], dropped: 0, rawDay: raw[0] ? pLocalDay(raw[0].createdAt) : null };
  },
  youzi_tidy_profile: () => pTalk.tidy,
  youzi_tidy_profile_set: (a) => (pTalk.tidy = String(a.model)),
  youzi_worker_profile: (a) => void setWorkerModel((a.model as string | null) || null),
  youzi_page: (a) => {
    const all = youziHandlers.youzi_messages({ sessionId: a.sessionId }) as { id: number }[];
    const at = a.before == null ? -1 : all.findIndex((m) => m.id === a.before);
    const end = at < 0 ? all.length : at;
    const start = Math.max(0, end - 40);
    return { messages: all.slice(start, end), more: start > 0 };
  },
  youzi_queue: (a) => structuredClone(pTalk.queue.get(a.sessionId as number) ?? []),
  youzi_queue_add: (a) => {
    const text = String(a.text).trim();
    const files = ((a.attachments as number[] | undefined) ?? []).map((id) => pInfo(pArt(id)));
    if (!text && !files.length) throw "问题不能为空";
    const list = pTalk.queue.get(a.sessionId as number) ?? [];
    const id = ipc.id();
    list.push({ id, content: text, files, createdAt: ipc.now() });
    pTalk.queue.set(a.sessionId as number, list);
    return id;
  },
  youzi_unqueue: (a) => {
    for (const [k, list] of pTalk.queue) pTalk.queue.set(k, list.filter((x) => x.id !== a.id));
    return null;
  },
  youzi_send_queued: (a) => pSendQueued(a.sessionId as number, a.onEvent),
  // 插话: the reply stops (kept, marked) and the queue with this line goes at once
  youzi_interrupt: (a) => {
    const sid = a.sessionId as number;
    youziHandlers.youzi_queue_add({ sessionId: sid, text: a.text, attachments: a.attachments });
    for (const r of [...pky.runs.values()]) if (r.session === sid) r.done("interrupted", null);
    return pSendQueued(sid, a.onEvent);
  },
  youzi_temp: (a) => pTemp(String(a.slot)),
  youzi_temp_clear: (a) => {
    const id = pTalk.temps.get(String(a.slot));
    if (pBusyIn(id)) throw "柚子还在写，等它写完再开新对话。";
    pky.sessions = pky.sessions.filter((x) => x.id !== id);
    pTalk.temps.delete(String(a.slot));
    return null;
  },
  youzi_temp_keep: (a) => {
    const t = pky.sessions.find((x) => x.id === pTalk.temps.get(String(a.slot)));
    if (!t) throw "还没聊过";
    Object.assign(t, { kind: "side", private: false, title: pTitle(pPath(t).find((m) => m.role === "user")?.content ?? ""), titleSource: "auto", sortOrder: pSideTop() });
    pSetSetup(t, { persona: true, memoRead: true, tools: [...P_SIDE_GROUPS, ...pMySkills.filter((m) => m.enabled).map((m) => `my:${m.id}`)] });
    pTalk.temps.delete(String(a.slot));
    return t.id;
  },
  youzi_sides: () => pSides().map((x) => ({ id: x.id, title: x.title, icon: x.icon ?? null, prompt: x.prompt ?? "", private: !!x.private, updatedAt: x.updatedAt, used: x.nodes.length > 0, setup: pSetupOf(x), unseen: x.nodes.filter((n) => pTalk.unseen.has(n.id)).length })),
  youzi_side_templates: () => pTalk.templates.map((t) => ({ ...structuredClone(t), setup: { ...t.setup, libraries: t.setup.libraries.filter((l) => pkb.libraries.some((x) => x.id === l)) } })),
  youzi_side_setup: (a) => (pSetSetup(pSide(a.id), a.setup as PSetup), null),
  youzi_side_profile: (a) => {
    const x = pSide(a.id);
    pSetSetup(x, { ...pSetupOf(x), profile: (a.profile as string | null) ?? null });
    return null;
  },
  youzi_delegation: (a) => pDelegOut(pDelegGet(a.id)),
  youzi_delegation_process: (a) => {
    const d = pDelegGet(a.id);
    return { delegation: pDelegOut(d), log: [...d.log], messages: [] };
  },
  youzi_delegation_stop: (a) => {
    const d = pDelegGet(a.id);
    pDelegEnd(d, "stopped", d.agent === "translate" ? d.output : "", null);
    return null;
  },
  youzi_delegation_upload: () => null,
  youzi_side_seen: (a) => (pSide(a.id).nodes.forEach((n) => pTalk.unseen.delete(n.id)), null),
  youzi_side_template_save: (a) => {
    const t = a.template as { name: string; prompt: string; icon: string | null; setup: PSetup };
    const name = String(t.name).split(/\s+/).filter(Boolean).join(" ").slice(0, 40);
    if (!name) throw "模板要有名字";
    if ([...String(t.prompt).trim()].length > 20000) throw "提示词最多 20000 字";
    const row = { name, prompt: String(t.prompt).trim(), icon: t.icon?.startsWith("i:") ? t.icon : null, setup: pCleanSetup(t.setup) };
    if (a.id == null) {
      const id = ipc.id();
      pTalk.templates.push({ id, ...row });
      return id;
    }
    const old = pTalk.templates.find((x) => x.id === a.id);
    if (!old) throw "找不到这个模板，可能已经被删除了";
    Object.assign(old, row);
    return old.id;
  },
  youzi_side_template_delete: (a) => {
    if (!pTalk.templates.some((x) => x.id === a.id)) throw "找不到这个模板，可能已经被删除了";
    pTalk.templates = pTalk.templates.filter((x) => x.id !== a.id);
    return null;
  },
  youzi_side_templates_reorder: (a) => {
    const ids = a.ids as number[];
    pTalk.templates.sort((x, y) => ids.indexOf(x.id) - ids.indexOf(y.id));
    return null;
  },
  youzi_side_create: (a) => {
    const prompt = String(a.prompt ?? "").trim();
    if ([...prompt].length > 20000) throw "提示词最多 20000 字";
    const name = String(a.name).split(/\s+/).filter(Boolean).join(" ").slice(0, 40) || "新对话";
    const x = Object.assign(pNewSession(name, "side"), { titleSource: "user" as const, prompt, icon: (a.icon as string | null) ?? null, sortOrder: pSideTop() });
    pSetSetup(x, (a.setup as PSetup | null) ?? P_NO_SETUP);
    pky.sessions.push(x);
    return x.id;
  },
  youzi_side_rename: (a) => (Object.assign(pSide(a.id), { title: String(a.name).split(/\s+/).filter(Boolean).join(" ").slice(0, 40) || "新对话", titleSource: "user" }), null),
  youzi_side_prompt: (a) => (Object.assign(pSide(a.id), { prompt: String(a.prompt).trim() }), null),
  youzi_side_icon: (a) => (Object.assign(pSide(a.id), { icon: (a.icon as string | null) ?? null }), null),
  youzi_side_private: (a) => ((pSide(a.id).private = !!a.private), null),
  youzi_side_reorder: (a) => ((a.ids as number[]).forEach((id, i) => (pSide(id).sortOrder = i)), null),
  youzi_side_delete: (a) => {
    if (pBusyIn(a.id as number)) throw "还在回复，等它写完或先停止。";
    pSide(a.id);
    pky.sessions = pky.sessions.filter((x) => x.id !== a.id);
    // schedule.rs: one that wrote here writes into the main conversation again
    for (const s of pSchedules) if (s.target === a.id) s.target = null;
    return null;
  },
  youzi_persona: () => ({ text: pTalk.persona ?? P_PERSONA, default: P_PERSONA, changed: pTalk.persona != null, floor: P_FLOOR }),
  youzi_persona_save: (a) => {
    const t = a.text == null ? null : String(a.text).trim();
    if (t === "") throw "人格不能是空的";
    pTalk.persona = t === P_PERSONA ? null : t;
    if (pTalk.persona == null) pPromptMine.delete("chat.persona");
    else pPromptMine.set("chat.persona", { content: pTalk.persona, base: P_PERSONA });
    return null;
  },
  youzi_conversation_kb: (a) => ({ on: !!pFind(a.sessionId).knowledge, libraries: pKbOwn(a.sessionId as number) }),
  youzi_messages: (a) => {
    const s = pky.sessions.find((x) => x.id === a.sessionId);
    if (!s) throw "找不到这个对话，可能已经被删除了";
    return pPath(s).map((m) => {
      const sib = pSiblings(s, m);
      const { parent: _p, activeChild: _c, ...rest } = m;
      return { ...rest, versionIndex: sib.indexOf(m) + 1, versionCount: sib.length, files: m.role === "user" ? pMessageFiles(m) : [], notes: pky.notes.get(m.id) ?? [], atlas: pky.atlas.get(m.id) ?? null, memories: pky.runMemories.get(m.id) ?? [], queries: pky.queries.get(m.id) ?? [], sources: pky.sources.get(m.id) ?? [], asks: pky.asks.get(m.id) ?? [], janitor: structuredClone(janitorCards.get(m.id) ?? []), delegations: pDelegOf(m.id), card: pCardOut(pky.cards.get(m.id)) ?? null, edit: pky.edits.get(m.id) ?? null, editFile: pky.editFiles.get(m.id) ?? null, page: pky.pages.get(m.id) ?? null, tag: pTalk.tags.get(m.id) ?? null, unseen: pTalk.unseen.has(m.id), mood: pTalk.moods.get(m.id) ?? null, recalls: pTalk.recalls.get(m.id)?.list ?? [], recallNote: pTalk.recalls.get(m.id)?.note ?? null };
    });
  },
  youzi_send: (a) => {
    const attachments = (a.attachments as number[] | undefined) ?? [];
    const prompt = String(a.text).trim() || (attachments.length ? "请总结这些附件。" : "");
    if (!prompt) throw "问题不能为空";
    attachments.forEach(pArt);
    const t = pTarget((a.sessionId as number | null) ?? null);
    const { modelName, ability } = t;
    const s = pFind(a.sessionId);
    if (s.kind === "main" && (pTalk.queue.get(s.id) ?? []).length) throw "还有排着的话，先等它们发出去。";
    const thinking = pThinks(ability, t.on);
    const path = pPath(s);
    const fit = pFitError(pRequest(s, path, prompt));
    const leaf = path[path.length - 1] ?? null;
    const user = pAdd(s, "user", prompt, leaf?.id ?? null, null);
    const page = pPage(a.page as PPage | null);
    if (page) pky.pages.set(user.id, page);
    const used: PUsed = { attachments };
    pky.used.set(user.id, used);
    pKbAttach(s.id, attachments);
    const msg = pAdd(s, "assistant", "", user.id, modelName);
    pShow(s, msg);
    return pRun(s, user, msg, thinking, prompt, { ...a, model: t.model, profileName: t.modelName }, fit, pMaterial(s, path, used));
  },
  youzi_file_edit_confirm: (a) => {
    const e = [...pky.edits.values()].find((x) => x.runId === a.runId)!;
    if (e.state !== "pending") throw "这些改动已经处理过了";
    const picked = a.positions as number[];
    pEngineCheck(e.items, picked);
    if (!picked.length) throw "至少勾上一段";
    // still open (the first click; the mock pretends it was closed after)
    if (e.held === "open" && !e.refused) {
      e.refused = true;
      throw `先关 ${e.kind === "word" ? "Word" : "Excel"}`;
    }
    Object.assign(e, { state: "written", held: null, undoable: true });
    e.items.forEach((i) => (i.checked = picked.includes(i.position)));
    return e;
  },
  youzi_file_undo: (a) => {
    const e = [...pky.edits.values()].find((x) => x.runId === a.runId)!;
    if (e.state !== "written" || !e.undoable) throw "这张卡片撤销不了";
    if (e.conflict && !a.force) return { edit: e, changed: true };
    Object.assign(e, { state: "undone", undoable: false });
    return { edit: e, changed: false };
  },
  youzi_file_create_confirm: (a) => {
    const e = [...pky.edits.values()].find((x) => x.runId === a.runId)!;
    if (e.state !== "pending") throw "这份文档已经处理过了";
    const picked = a.positions as number[] | null | undefined;
    if (picked) {
      pEngineCheck(e.items, picked);
      e.items.forEach((i) => (i.checked = picked.includes(i.position)));
    }
    Object.assign(e, { state: "written", path: `${e.path}/${e.name}`, undoable: true });
    return e;
  },
  youzi_file_edit_cancel: (a) => {
    const e = [...pky.edits.values()].find((x) => x.runId === a.runId)!;
    if (e.state !== "pending") throw "这些改动已经处理过了";
    e.state = "cancelled";
    return e;
  },
  youzi_word_defaults: (a) => {
    const m = pky.sessions.flatMap((s) => s.nodes).find((n) => n.id === a.messageId);
    const heading = m?.content.split("\n").find((l) => l.startsWith("#"))?.replace(/^#+\s*/, "");
    return { folder: "/Users/me/Documents", name: `${heading || "柚子的报告"} ${pToday()}` };
  },
  youzi_save_word: (a) => `${a.folder}/${String(a.name).trim() || "柚子的报告"}.docx`,
  youzi_edit: (a) => {
    const text = String(a.text).trim();
    if (!text) throw "问题不能为空";
    const s = pky.sessions.find((x) => x.nodes.some((n) => n.id === a.messageId))!;
    const t = pTarget(s.id);
    const { modelName, ability } = t;
    const thinking = pThinks(ability, t.on);
    const src = s.nodes.find((n) => n.id === a.messageId)!;
    const fit = pFitError(pRequest(s, pAncestors(s, src.parent), text));
    const user = pAdd(s, "user", text, src.parent, null);
    const used = pky.used.get(src.id) ?? { attachments: [] };
    pky.used.set(user.id, used);
    const msg = pAdd(s, "assistant", "", user.id, modelName);
    pShow(s, msg);
    if (src.parent === null && s.titleSource === "auto") s.title = pTitle(text);
    return pRun(s, user, msg, thinking, text, { ...a, model: t.model, profileName: t.modelName }, fit, pMaterial(s, pAncestors(s, src.parent), used));
  },
  youzi_regenerate: (a) => {
    const s = pky.sessions.find((x) => x.nodes.some((n) => n.id === a.messageId))!;
    const t = pTarget(s.id);
    const { modelName, ability } = t;
    const thinking = pThinks(ability, t.on);
    const src = s.nodes.find((n) => n.id === a.messageId)!;
    const q = s.nodes.find((n) => n.id === src.parent)!;
    const fit = pFitError(pRequest(s, pAncestors(s, q.parent), q.content));
    const msg = pAdd(s, "assistant", "", q.id, modelName);
    pShow(s, msg);
    return pRun(s, q, msg, thinking, q.content, { ...a, model: t.model, profileName: t.modelName }, fit, pMaterial(s, pAncestors(s, q.parent), pky.used.get(q.id) ?? { attachments: [] }));
  },
  youzi_switch_version: (a) => {
    const s = pky.sessions.find((x) => x.nodes.some((n) => n.id === a.messageId))!;
    if (pBusyIn(s.id)) throw "这个对话正在生成，等它写完再切换版本。";
    const m = s.nodes.find((n) => n.id === a.messageId)!;
    const sib = pSiblings(s, m);
    const t = sib[sib.indexOf(m) + (a.delta as number)];
    if (t) pShow(s, t);
    return (t ?? m).id;
  },
  youzi_rater_records: () => [...pRecords.values()].sort((x, y) => y.createdAt.localeCompare(x.createdAt)).map((r) => structuredClone(r)),
  youzi_rater_record: (a) => { const r = pRecords.get(a.session as number); if (!r) throw new Error("这次记录已经存好或放弃了"); return structuredClone(r); },
  // DevJanitor's conversation: made when missing (private, unlisted); 新对话 drops the old one
  janitor_agent: () => {
    if (janitorChat.id == null || !pky.sessions.some((x) => x.id === janitorChat.id)) {
      const sess = Object.assign(pNewSession("DevJanitor"), { titleSource: "user" as const, private: true });
      pky.sessions.push(sess);
      janitorChat.id = sess.id;
    }
    return { session: janitorChat.id, choice: janitorChat.choice };
  },
  janitor_agent_new: () => {
    pky.sessions = pky.sessions.filter((x) => x.id !== janitorChat.id);
    janitorChat.id = null;
    return ipc.handlers.janitor_agent({});
  },
  janitor_agent_set: (a) => {
    const model = ((a.choice as { model?: string | null } | null)?.model ?? null) || null;
    pProfileCheck(model);
    janitorChat.choice = { model };
    return ipc.handlers.janitor_agent({});
  },
  youzi_rater_record_start: (a) => {
    seekerMock.modelCheck("record");
    if (!String(a.date).trim()) throw new Error("请填写面试日期");
    const job = seekerMock.jobLink(a.job as number);
    const sess = Object.assign(pNewSession(`复盘 · ${job.label} · ${a.round}`), { titleSource: "user" as const, private: true, knowledge: true });
    pky.sessions.push(sess);
    const r: RaterRecord = { session: sess.id, review: { id: "", job, date: String(a.date), round: String(a.round), form: "", result: "待定", items: [], feedback: "", thoughts: "", analysis: null, createdAt: "" }, ready: false, fills: 0, createdAt: ipc.now() };
    pRecords.set(sess.id, r);
    return structuredClone(r);
  },
  youzi_rater_record_edit: (a) => {
    const r = pRecords.get(a.session as number);
    if (!r) throw new Error("这次记录已经存好或放弃了");
    Object.assign(r, { review: { ...structuredClone(a.review as RaterReview), job: r.review.job }, ready: false });
    return structuredClone(r);
  },
  youzi_rater_record_save: (args) => ipc.undoable("记复盘", (a) => {
    const r = pRecords.get(a.session as number);
    if (!r) throw new Error("这次记录已经存好或放弃了");
    if (pBusyIn(r.session)) throw new Error("柚子还在回复，等它说完再存");
    const review = a.review as RaterReview;
    if (!review.items.some((x) => x.question.trim())) throw new Error("还没记下问了什么");
    const out = seekerHandlers.youzi_rater_review_save({ review: { ...review, id: "" }, jobId: r.review.job.id });
    pRecords.delete(r.session);
    pky.sessions = pky.sessions.filter((x) => x.id !== r.session);
    return out;
  })(args),
  youzi_rater_record_discard: (a) => {
    if (!pRecords.delete(a.session as number)) throw new Error("这次记录已经存好或放弃了");
    pky.sessions = pky.sessions.filter((x) => x.id !== a.session);
    return [...pRecords.values()].map((r) => structuredClone(r));
  },
  youzi_ask_answer: (a) => {
    const all = [...pky.asks.values()].flat();
    const q = all.find((x) => x.id === a.askId);
    if (!q || q.state !== "waiting") throw "这个问题已经结束了";
    const answers = a.answers as { picked: string[]; other: string }[];
    if (answers.length !== q.questions.length || answers.some((x) => !x.picked.length && !x.other.trim())) throw "每个问题都要回答";
    q.answers = answers;
    q.state = "answered";
    const text = `我的回答：\n${q.questions.map((x, i) => `${x.question}\n→ ${[...answers[i].picked, ...(answers[i].other.trim() ? [answers[i].other.trim()] : [])].join("、")}`).join("\n")}`;
    const wait = pky.askWait.get(q.id);
    pky.askWait.delete(q.id);
    if (wait && pky.runs.has(wait.run)) {
      wait.resume(text);
      return { followUp: null };
    }
    return { followUp: text };
  },
  youzi_conversation_knowledge: (a) => ((pFind(a.sessionId as number).knowledge = !!a.on), null),
  youzi_conversation_libraries: (a) => {
    pFind(a.sessionId as number).knowledge = true;
    pkb.own.set(`s${a.sessionId}`, a.libraryIds as number[]);
    return null;
  },
  youzi_card_doom: (a) => {
    const op = pky.cards.get(a.runId as number)?.items.find((i) => i.position === a.position)?.op;
    return pDoomNotes((op?.items as Parameters<typeof pDoomNotes>[0]).filter((_, i) => !(a.skip as number[]).includes(i)));
  },
  youzi_card_confirm: (a) => {
    const c = pky.cards.get(a.runId as number);
    if (!c) throw "找不到这张卡片";
    if (c.state !== "pending") throw "这张卡片已经处理过了";
    const picks = a.picks as { position: number; option: number | null; skip?: number[] }[];
    if (!picks.length) throw "至少勾上一条";
    const hidden = (ipc.settings.get("ui.module_hidden") as string[] | undefined) ?? [];
    const todo = picks.map((p) => {
      const it = c.items.find((i) => i.position === p.position);
      if (!it) throw "卡片里没有这一条";
      if (hidden.includes(it.module)) throw `${P_MODULES.find((m) => m[0] === it.module)![1]}已在模块坞里隐藏，不能记`;
      if (it.op.op === "delete") {
        const items = (it.op.items as Parameters<typeof pDoomNotes>[0]).filter((_, i) => !p.skip?.includes(i));
        if (!items.length) throw "至少勾上一条";
        if (items.some((x) => !pPrint(x.kind, x.id))) throw "有改动，重新让柚子提一次";
        return { it, op: { ...it.op, items, notes: pDoomNotes(items) }, choice: null as PChoice | null, k: null as number | null };
      }
      if (!it.options) return { it, op: it.op, choice: null as PChoice | null, k: null as number | null };
      if (p.option == null) throw `第 ${p.position + 1} 条还没选是哪一条`;
      const choice = it.options[p.option];
      if (!choice) throw "选的那条不在卡片里";
      return { it, op: choice.op, choice, k: p.option };
    });
    const label = todo.length === 1 ? `柚子：${pActLabel(todo[0].it.tool, todo[0].it.module, todo[0].op)}` : `柚子：卡片里的 ${todo.length} 条`;
    const written = ipc.undoable(label, () =>
      todo.map(({ op, it }) => {
        const target = actTarget(op);
        const before = target && pPrint(target[0], target[1]);
        return { ...pApply(it.side ? { ...op, side: it.side } : op), before };
      }),
    )({}) as PWritten[];
    c.state = "confirmed";
    for (const i of c.items) Object.assign(i, { checked: false, written: null });
    todo.forEach(({ it, op, choice, k }, n) => {
      Object.assign(it, { checked: true, written: written[n], ...(op.op === "delete" ? { op } : {}) });
      if (choice) Object.assign(it, { chosen: k, title: choice.title, fields: choice.fields });
    });
    return pCardOut(c);
  },
  youzi_card_side_edit: (a) => {
    const c = pky.cards.get(a.runId as number);
    if (!c) throw "找不到这张卡片";
    if (c.state !== "pending") throw "这张卡片已经处理过了";
    const it = c.items.find((i) => i.position === a.position);
    if (!it?.side) throw "这一条不是开子对话";
    const x = a.item as PSideItem;
    const name = String(x.name).split(/\s+/).filter(Boolean).join(" ");
    if (!name) throw "缺：名字";
    if ([...name].length > 40) throw "名字最多 40 字";
    const side: PSideItem = { name, prompt: String(x.prompt ?? "").trim(), icon: x.icon?.startsWith("i:") ? x.icon : null, setup: pCleanSetup(x.setup) };
    Object.assign(it, { side, title: name, fields: pSideFields(side) });
    return pCardOut(c);
  },
  youzi_card_cancel: (a) => {
    const c = pky.cards.get(a.runId as number);
    if (!c) throw "找不到这张卡片";
    if (c.state !== "pending") throw "这张卡片已经处理过了";
    c.state = "cancelled";
    return pCardOut(c);
  },
  youzi_export_markdown: () => null,
  youzi_export_package: (a) => a.path,
  youzi_ui_get: (a) => pky.ui.get(a.key as string) ?? null,
  youzi_ui_set: (a) => (pky.ui.set(a.key as string, a.value), null),
  copy_text: (a) => (void navigator.clipboard?.writeText(String(a.text)).catch(() => {}), null),
  youzi_templates: () => pTemplates(),
  youzi_template_save: (a) => {
    const t = a.template as { title: string; category: string; body: string };
    const title = t.title.split(/\s+/).filter(Boolean).join(" ") || "未命名模板";
    const fields = { title, category: t.category.split(/\s+/).filter(Boolean).join(" "), body: t.body.trimEnd() };
    if (a.id == null) {
      const id = ipc.id();
      pky.templates.push({ id, ...fields, pinnedAt: null, lastUsedAt: null });
      return id;
    }
    const x = pky.templates.find((y) => y.id === a.id);
    if (!x) throw "找不到这个模板，可能已经被删除了";
    Object.assign(x, fields);
    return x.id;
  },
  youzi_template_pin: (a) => {
    const x = pky.templates.find((y) => y.id === a.id)!;
    if (a.pinned && !x.pinnedAt) x.pinnedAt = ipc.now();
    if (!a.pinned) x.pinnedAt = null;
    return null;
  },
  youzi_template_delete: (a) => ((pky.templates = pky.templates.filter((y) => y.id !== a.id)), null),
  youzi_template_used: (a) => {
    const x = pky.templates.find((y) => y.id === a.id);
    if (x) x.lastUsedAt = ipc.now();
    return null;
  },
  youzi_import_file: (a) => {
    const path = String(a.path);
    const name = path.split("/").pop() ?? "文件";
    const ext = name.split(".").pop()?.toLowerCase() ?? "";
    const format = pFormatOf(ext);
    if (!format) throw "只支持文本、Markdown、PDF、Word、PowerPoint、Excel、CSV、图片、录音和视频";
    const bytes = { 图片: 840_000, 录音: 48_000_000, 视频: 1_600_000_000 }[format as string];
    const same = pky.artifacts.find((x) => x.path === path && !x.deleted);
    if (same) return pInfo(same);
    // (.ppt and .key: only the engine reads them, files.rs)
    const unread = ext === "ppt" || ext === "key";
    const pages = unread ? 1 : format === "PDF" ? 12 : format === "PowerPoint" ? 8 : bytes ? 0 : 2;
    const segments = Array.from({ length: pages }, (_, i) => unread ? "演示文稿，仅供 ppt_read、ppt_find 读取" : `${name} 第 ${i + 1} 部分。` + "这里是用来模拟的正文，讲向量检索、资料整理和论文写作。".repeat(format === "PDF" ? 30 : 4));
    const rowCount = format === "Excel" || format === "CSV" ? (name.includes("大") ? 320 : 24) : null;
    const art: PArtifact = { id: ipc.id(), name, format, pageCount: !unread && (format === "PDF" || format === "PowerPoint") ? pages : null, byteCount: bytes ?? segments.join("").length * 3, deleted: false, path, segments, rowCount };
    pky.artifacts.push(art);
    return pInfo(art);
  },
  youzi_import_image: (a) => {
    const id = ipc.id();
    const art: PArtifact = { id, name: String(a.name), format: "图片", pageCount: null, byteCount: (a.bytes as number[]).length, deleted: false, path: `/mock/pasted-${id + 1}`, segments: [] };
    pky.artifacts.push(art);
    return pInfo(art);
  },
  /** files.rs mock_page: a made-up page, no network. */
  youzi_import_web: async (a) => {
    await new Promise((r) => setTimeout(r, 500));
    let url = String(a.url).trim();
    if (!url.includes("://")) url = `https://${url}`;
    const host = url.split("://")[1]?.split("/")[0] ?? "";
    if (!/^https?:\/\//.test(url) || !host.includes(".") || /\s/.test(url)) throw "网址不对，应为 https://… 这样的网页地址";
    const art: PArtifact = { id: ipc.id(), name: `示例网页（${host}）`, format: "网页", pageCount: null, byteCount: 1200, deleted: false, path: url, segments: ["# 示例网页\n\n这是开发版的模拟网页正文，没有联网。"], url };
    pky.artifacts.push(art);
    return pInfo(art);
  },
  youzi_open_file: () => null,
  youzi_pdf_page: (a) => {
    const rects = (a.rects as [number, number, number, number][] | null) ?? [];
    const lines = ["第七条 押金", "押金在退房验收后七天内退还，逾期按日加付利息。", "第八条 维修", "房屋自然损耗由甲方负责维修。"];
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="612" height="792" viewBox="0 0 612 792"><rect width="612" height="792" fill="white"/>${lines.map((t, i) => `<text x="90" y="${170 + i * 26}" font-size="14" fill="#222">${t}</text>`).join("")}<text x="306" y="760" font-size="11" text-anchor="middle" fill="#888">iii</text></svg>`;
    return { image: `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`, boxes: rects.map(([x, y, w, h]) => [x / 612, (792 - y - h) / 792, w / 612, h / 792]), label: "iii" };
  },
  youzi_retrieval_plan: (a) => {
    const scope = pKbScope((a.sessionId as number | null) ?? null, (a.knowledge as { on: boolean; libraries: number[] } | null) ?? null);
    const views = scope?.sources.map(pKbView) ?? [];
    const knowledge = scope && { libraries: scope.libraries, ready: views.reduce((n, v) => n + v.ready, 0), pending: views.reduce((n, v) => n + v.pending, 0), skipped: scope.skipped };
    return { knowledge };
  },
  youzi_retrieve: async (a) => {
    const plan = youziHandlers.youzi_retrieval_plan(a) as { knowledge: { ready: number; pending: number } | null };
    if (!(plan.knowledge && plan.knowledge.ready + plan.knowledge.pending)) return [];
    await new Promise((r) => setTimeout(r, 600));
    if (String(a.question).includes("向量失败测试")) throw "模拟：8081 向量服务没有就绪。";
    const out: unknown[] = [];
    const scope = pKbScope((a.sessionId as number | null) ?? null, (a.knowledge as { on: boolean; libraries: number[] } | null) ?? null);
    for (const src of scope?.sources ?? []) {
      if (!pKbBuilt(src)) src.buildUntil = Date.now(); // what changed is built before searching
      const lib = scope!.names.get(src.libraryId) ?? "";
      if (src.kind === "web") {
        const art = pky.artifacts.find((x) => x.id === src.artifactId);
        if (art && !art.deleted) out.push({ artifactId: art.id, segmentOrdinal: 0, label: `${art.name} · 第 1 段`, content: art.segments[0].slice(0, 120), kb: { source: src.id, path: "", library: lib } });
        continue;
      }
      for (const d of src.docs.filter((x) => !x.error).slice(0, 2))
        out.push({ artifactId: 0, segmentOrdinal: 0, label: `${d.path.split("/").pop()} · 第 1 段`, content: d.text, kb: { source: src.id, path: d.path, library: lib } });
    }
    return out;
  },
  /** talk.rs `youzi_greet`: an empty main conversation — 柚子 speaks first, no question before it. */
  youzi_greet: (a) => {
    const s = pMain();
    if (s.nodes.length || (pTalk.queue.get(s.id) ?? []).length || [...pky.runs.values()].some((r) => r.session === s.id)) return null;
    const t = pTarget(s.id);
    const msg = pAdd(s, "assistant", "", null, t.modelName);
    pShow(s, msg);
    return pRun(s, msg, msg, pThinks(t.ability, t.on), pMemo.memos.length ? P_HELLO : P_GREETING, { ...a, model: t.model, profileName: t.modelName });
  },
  youzi_data_cloud: () => pDataCloud(),
  youzi_mcp: () => pMcpInfo(),
  youzi_mcp_set: (a) => ((pMcp.enabled = !!a.on), null),
  youzi_mcp_remote_set: (a) => {
    if (a.on) {
      const given = pRules(pMcp.allowed, false).filter((m) => m.allowed);
      const seen = pMcp.remote.confirmed;
      if (!a.confirmed && (!seen || given.some((g) => !seen.includes(g.module)))) return given;
      if (a.confirmed) pMcp.remote.confirmed = [...new Set([...(seen ?? []), ...given.map((g) => g.module)])];
    }
    pMcp.remote.on = !!a.on;
    pMcp.remote.asks = [];
    pMcp.remote.pairUntil = 0;
    return null;
  },
  youzi_mcp_pair: () => {
    if (!pMcp.remote.on) throw "Muse 没开";
    pMcp.remote.pairUntil = Date.now() + 120_000;
    pMcp.remote.asks = [];
    setTimeout(() => {
      if (!pMcp.remote.on || pMcp.remote.pairUntil < Date.now()) return;
      pMcp.remote.pairUntil = 0;
      pMcp.remote.asks = [{ id: `ask${Date.now()}`, name: "Muse", host: "agent.meta.ai", pair: String(1000 + Math.floor(Math.random() * 9000)) }];
    }, 3000);
    return 120;
  },
  youzi_mcp_remote_host: (a) => {
    const h = String(a.host).trim().replace(/^https?:\/\//, "").replace(/\/$/, "").toLowerCase();
    // remote.rs clean_host: a subdomain, not www (never the website's own record)
    if (h && (h.split(".").length < 3 || h.startsWith("www."))) throw "要子域名";
    return (pMcp.remote.host = h);
  },
  youzi_mcp_asks: () => pMcp.remote.asks,
  youzi_mcp_answer: (a) => {
    if (!pMcp.remote.asks.some((x) => x.id === a.id)) throw "过期了";
    if (a.allow) pMcp.remote.grants.push({ id: `g${Date.now()}`, name: "Muse", at: Math.floor(Date.now() / 1000), used: Math.floor(Date.now() / 1000) });
    pMcp.remote.asks = pMcp.remote.asks.filter((x) => x.id !== a.id);
    return null;
  },
  youzi_mcp_revoke: (a) => ((pMcp.remote.grants = pMcp.remote.grants.filter((g) => g.id !== a.id)), null),
  youzi_mcp_rule_set: (a) => {
    if (!pRules(pMcp.allowed, false).some((m) => m.module === a.module)) throw `没有这个模块：${a.module}`;
    pMcp.allowed.set(a.module as string, !!a.allowed);
    return null;
  },
  youzi_data_cloud_set: (a) => {
    if (a.module === "finance" || !pDataCloud().some((m) => m.module === a.module)) throw `没有这个模块：${a.module}`;
    pky.dataCloud.set(a.module as string, !!a.allowed);
    return null;
  },
  youzi_stop: (a) => {
    pky.runs.get(a.runId as number)?.done("cancelled", null);
    return null;
  },
};
