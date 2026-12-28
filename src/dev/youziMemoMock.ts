// 柚子's 记忆本 in the browser mock (Rust memory.rs).
import { ipc, type Args } from "./youziMock";
import { pMain, pPath, pAdd, pTalk, pShow } from "./youziTalkMock";
/** `?mock&youzi=first`: the main conversation and the 记忆本 start empty (第一次见面). */
export const P_FIRST = new URLSearchParams(location.search).get("youzi") === "first";
/** memory.rs GREETING (the greeting's request, not saved as a question). */
export const P_GREETING = "（这是你和 Elen 第一次见面，主对话还是空的，你先开口\n- 照你的人格打个招呼\n- 自然地问两三件事：怎么称呼、最近在忙什么、希望你怎么说话\n- 简短，像聊天，不写成问卷，也不调用工具）";
/** memory.rs HELLO: the same with memos in the 记忆本. */
export const P_HELLO = "（主对话刚清空，Elen 打开了它，你先开口\n- 你们早就认识，记忆本里有 Elen 的事，不再问怎么称呼、在忙什么\n- 照你的人格，像老朋友那样打个招呼，一两句话\n- 可以顺口接一件记得的事，不知道现在怎样了就问一句，不当成已经知道\n- 不把记得的事一条条列出来，也不调用工具）";
export const pIsGreeting = (prompt: string) => prompt === P_GREETING || prompt === P_HELLO;
export type PMemo = { id: number; groupId: number; content: string; layer: "pinned" | "archive"; createdAt: string; updatedAt: string; lastUsed: string | null };
type PMemoHist = { id: number; memoId: number; action: string; before: string | null; after: string | null; by: "youzi" | "me" | "tidy"; messageId: number | null; tidyId: number | null; createdAt: string };
const P_MEMO_MAX = 80;
const P_RELATIVE = ["今天", "明天", "昨天", "最近", "下周", "上周", "这周", "本周", "下个月", "上个月", "这个月", "明年", "去年", "今年", "刚才", "刚刚"];
export const pMemo = {
  groups: ["关于我", "正在进行", "偏好和口味", "相处方式", "人和关系", "定下的事"].map((name, i) => ({ id: 9001 + i, name, position: i + 1 })),
  memos: [] as PMemo[],
  history: [] as PMemoHist[],
  tidyAsked: false,
  next: 9100,
};
export const pMemoGroup = (id: number) => pMemo.groups.find((g) => g.id === id) ?? (() => { throw "这个组已经不在了"; })();
export const pMemoGet = (id: number) => pMemo.memos.find((m) => m.id === id) ?? (() => { throw `没有编号 ${id} 的记忆`; })();
const pMemoNorm = (t: string) => t.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
/** memory.rs `check`: 1–80, never a secret, 柚子's without relative time, not the same text as another. */
const pMemoCheck = (text: string, strict: boolean, but: number[] = []) => {
  const t = text.trim();
  if (!t) throw "记忆不能是空的。";
  if ([...t].length > P_MEMO_MAX) throw `太长了（${[...t].length} 字）：一条只说一件事，${P_MEMO_MAX} 字以内。`;
  if (/\d[\d -]{14,}/.test(t) || (/(密码|验证码|口令|身份证|卡号)/.test(t) && /[A-Za-z0-9]{4,}/.test(t))) throw "像是密码、证件号、卡号或验证码：这些永远不记。";
  const w = strict ? P_RELATIVE.find((x) => t.includes(x)) : undefined;
  if (w) throw `写了「${w}」：换成具体的日期，记忆不写会过时的说法。`;
  const same = pMemo.memos.find((m) => !but.includes(m.id) && pMemoNorm(m.content) === pMemoNorm(t));
  if (same) throw `和编号 ${same.id} 那条一样：「${same.content}」。`;
  return t;
};
export const pMemoLog = (memoId: number, action: string, before: string | null, after: string | null, by: PMemoHist["by"], messageId: number | null = null) =>
  pMemo.history.push({ id: pMemo.next++, memoId, action, before, after, by, messageId, tidyId: null, createdAt: ipc.now() });
export const pMemoAdd = (groupId: number, text: string, by: PMemoHist["by"], messageId: number | null = null, layer: PMemo["layer"] = "pinned") => {
  pMemoGroup(groupId);
  const content = pMemoCheck(text, by !== "me");
  const m: PMemo = { id: pMemo.next++, groupId, content, layer, createdAt: ipc.now(), updatedAt: ipc.now(), lastUsed: null };
  pMemo.memos.push(m);
  pMemoLog(m.id, "add", null, content, by, messageId);
  return m;
};
const pMemoOut = (m: PMemo) => ({ ...m, group: pMemoGroup(m.groupId).name });
const pMemoList = () => pMemo.groups.flatMap((g) => pMemo.memos.filter((m) => m.groupId === g.id).sort((a, b) => Number(a.layer === "archive") - Number(b.layer === "archive") || a.id - b.id)).map(pMemoOut);
/** The archive memos a sentence brings back (memory.rs `find_archive`, mocked: two characters in a row in common). */
export const pMemoFind = (prompt: string) => {
  const pairs = [...prompt].slice(0, -1).map((c, i) => c + [...prompt][i + 1]).filter((x) => !/[\s，。？！、]/.test(x));
  return pMemo.memos.filter((m) => m.layer === "archive" && pairs.some((p) => m.content.includes(p))).slice(0, 6).map((m) => ({ memoryId: m.id, content: m.content, notedOn: m.updatedAt.slice(0, 10) }));
};
/** 整理 (memory.rs `mock_tidy`): the first two pinned memos of a group merged; a line in the main conversation. */
export const pMemoTidy = () => {
  const changes: string[] = [];
  for (const g of pMemo.groups) {
    const two = pMemo.memos.filter((m) => m.groupId === g.id && m.layer === "pinned").slice(0, 2);
    if (two.length < 2) continue;
    const content = `${two[0].content}；${two[1].content}`.slice(0, P_MEMO_MAX);
    pMemoLog(two[0].id, "merge", two.map((m) => `「${m.content}」`).join(" + "), content, "tidy");
    pMemoLog(two[1].id, "merge", two[1].content, `并进编号 ${two[0].id}：${content}`, "tidy");
    Object.assign(two[0], { content, updatedAt: ipc.now() });
    pMemo.memos = pMemo.memos.filter((m) => m.id !== two[1].id);
    changes.push(`合并成：${content}`);
    break;
  }
  pMemo.tidyAsked = false;
  const main = pMain();
  const leaf = pPath(main).at(-1) ?? null;
  const line = pAdd(main, "assistant", changes.length ? `整理了一遍记忆本，改了 ${changes.length} 处：\n\n${changes.map((c) => `- ${c}`).join("\n")}` : "整理了一遍记忆本，没有要改的。", leaf?.id ?? null, null);
  line.state = "complete";
  pTalk.tags.set(line.id, "记忆本 · 整理");
  pTalk.unseen.add(line.id);
  pShow(main, line);
};
/** 柚子's memory tools in the main conversation (memory.rs `mock_calls`): 「记住…」 / 「叫我…」, 「忘掉…」, 「整理一下记忆」. */
export const pMemoCall = (prompt: string): { tool: "add"; group: string; content: string } | { tool: "delete"; id: number } | { tool: "tidy" } | null => {
  const q = prompt.trim();
  if (q.includes("整理一下记忆")) return { tool: "tidy" };
  if (q.startsWith("忘掉")) {
    const what = q.slice(2).replace(/[。！!]+$/, "").trim();
    const m = what && pMemo.memos.find((x) => x.content.includes(what));
    return m ? { tool: "delete", id: m.id } : null;
  }
  const rest = q.startsWith("记住") ? q.slice(2) : q.startsWith("叫我") ? q : null;
  if (rest == null) return null;
  const content = rest.replace(/^[\s：:]+/, "").replace(/[。！!]+$/, "").trim();
  if (!content) return null;
  return { tool: "add", group: content.startsWith("叫我") ? "关于我" : /喜欢|不吃|爱吃/.test(content) ? "偏好和口味" : "关于我", content };
};

export const memoHandlers: Record<string, (a: Args) => unknown> = {
  youzi_memo_book: () => ({ groups: pMemo.groups.map((g) => ({ ...g })), memos: pMemoList(), pinnedMax: 80, tidyAsked: pMemo.tidyAsked }),
  youzi_memo_save: (a) => {
    const content = String(a.content);
    if (a.id == null) return pMemoAdd(a.groupId as number, content, "me").id;
    const m = pMemoGet(a.id as number);
    const t = pMemoCheck(content, false, [m.id]);
    if (t !== m.content) {
      pMemoLog(m.id, "edit", m.content, t, "me");
      Object.assign(m, { content: t, updatedAt: ipc.now() });
    }
    if (a.groupId !== m.groupId) {
      const before = pMemoGroup(m.groupId).name;
      m.groupId = pMemoGroup(a.groupId as number).id;
      pMemoLog(m.id, "group", before, pMemoGroup(m.groupId).name, "me");
    }
    return m.id;
  },
  youzi_memo_layer: (a) => {
    const m = pMemoGet(a.id as number);
    if (m.layer !== a.layer) {
      m.layer = a.layer as PMemo["layer"];
      pMemoLog(m.id, m.layer === "archive" ? "archive" : "pin", null, m.content, "me");
    }
    return null;
  },
  youzi_memo_delete: (a) => {
    const m = pMemoGet(a.id as number);
    pMemo.memos = pMemo.memos.filter((x) => x.id !== m.id);
    pMemoLog(m.id, "delete", m.content, null, "me");
    return null;
  },
  youzi_memo_history: (a) => pMemo.history.filter((h) => h.memoId === a.id).reverse(),
  youzi_memo_group_add: (a) => {
    const name = String(a.name).trim();
    if (!name || [...name].length > 12) throw "组名要 1 至 12 个字。";
    if (pMemo.groups.some((g) => g.name === name)) throw `已经有「${name}」这个组了`;
    const g = { id: pMemo.next++, name, position: pMemo.groups.length + 1 };
    pMemo.groups.push(g);
    return g.id;
  },
  youzi_memo_group_rename: (a) => {
    const name = String(a.name).trim();
    if (!name || [...name].length > 12) throw "组名要 1 至 12 个字。";
    if (pMemo.groups.some((g) => g.name === name && g.id !== a.id)) throw `已经有「${name}」这个组了`;
    pMemoGroup(a.id as number).name = name;
    return null;
  },
  youzi_memo_group_delete: (a) => {
    if (pMemo.memos.some((m) => m.groupId === a.id)) throw "组里还有记忆";
    if (pMemo.groups.length <= 1) throw "至少留一个组";
    pMemo.groups = pMemo.groups.filter((g) => g.id !== a.id);
    return null;
  },
  youzi_memo_group_order: (a) => {
    const ids = a.ids as number[];
    pMemo.groups.sort((x, y) => ids.indexOf(x.id) - ids.indexOf(y.id));
    pMemo.groups.forEach((g, i) => (g.position = i + 1));
    return null;
  },
  youzi_memo_tidy: () => {
    pMemo.tidyAsked = true;
    window.setTimeout(pMemoTidy, 1500);
    return null;
  },
  youzi_memo_export: () => null,
};
