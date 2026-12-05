// The mock model's 自己做 / 往知识库加 calls (youzi/own.rs `mock_calls`, act/kb.rs `mock_call`), ported for ?mock.

export type OwnCall =
  | { tool: "schedule"; name: string; every: "day" | "week" | "month"; day: number | null; at: string | null; prompt: string }
  | { tool: "open"; page: string; month?: string; find?: string }
  | { tool: "kb"; folder?: string; url?: string; library?: string }
  | { tool: "side"; name: string };

/** own.rs `PAGES` (copied: modules.ts has more pages than open_page knows). */
export const OPEN_PAGES: [string, string][] = [
  ["home", "首页"], ["calendar", "日历"], ["todo", "一步一步"], ["books", "摸鱼读读"], ["films", "好奇看看"], ["games", "玩物有志"], ["drawing", "随意画画"], ["packing", "出门走走"],
  ["finance", "钱来钱往"], ["finance/entries", "钱来钱往 · 收支"], ["finance/assets", "钱来钱往 · 资产"], ["finance/reports", "钱来钱往 · 报表"], ["finance/import", "钱来钱往 · 导入账单"],
  ["jobs", "投石问路"], ["jobs/table", "投石问路 · 投递"], ["jobs/stats", "投石问路 · 统计"], ["notes", "念念不忘"], ["articles", "见字如面"], ["days", "来日方长"], ["site", "呦呦漫游"],
  ["site/publish", "呦呦漫游 · 发布"], ["site/works", "呦呦漫游 · 作品"], ["canvas", "有板有眼"], ["bookmarks", "一网打尽"], ["youzi", "柚子"], ["youzi/sides", "柚子 · 子对话"], ["youzi/schedules", "柚子 · 定时"],
  ["youzi/kb", "柚子 · 知识库"], ["youzi/handbook", "柚子 · 手册"], ["translate", "Translator"], ["pub2md", "Pub2MD"], ["seeker", "Seeker"], ["rater", "Rater"], ["janitor", "DevJanitor"],
  ["janitor/backup", "DevJanitor · 备份"], ["atlas", "Atlas"], ["settings", "设置"],
];

const WEEK = "一二三四五六日";
export const ruleText = (every: string, day: number | null, at: string) => (every === "week" ? `每周${WEEK[(day ?? 1) - 1]} ${at}` : every === "month" ? `每月 ${day} 号 ${at}` : `每天 ${at}`);

/** 「晚上八点」「早上 7 点半」「20:15」. */
export const mockTime = (q: string): string | null => {
  const c = /(\d{1,2})[:：](\d{1,2})/.exec(q);
  if (c) return `${c[1].padStart(2, "0")}:${c[2].padStart(2, "0")}`;
  const i = q.indexOf("点");
  if (i < 0) return null;
  const before = q.slice(0, i).trimEnd();
  const num = /[\d零一二两三四五六七八九十]+$/.exec(before)?.[0] ?? "";
  let h = /^\d+$/.test(num) ? +num : NaN;
  if (Number.isNaN(h)) {
    const v = [...num].map((ch) => (ch === "十" ? 10 : ch === "两" ? 2 : "零一二三四五六七八九".indexOf(ch)));
    h = v.length === 1 ? v[0] : v.length === 2 ? (v[0] === 10 ? 10 + v[1] : v[0] * 10) : v.length === 3 ? v[0] * 10 + v[2] : NaN;
  }
  if (Number.isNaN(h) || h < 0) return null;
  if (["下午", "晚上", "傍晚", "夜里"].some((w) => before.includes(w)) && h < 12) h += 12;
  return `${String(h).padStart(2, "0")}:${q.slice(i + 1).startsWith("半") ? "30" : "00"}`;
};

export const mockSchedule = (q: string): Extract<OwnCall, { tool: "schedule" }> | null => {
  const at = q.includes("提醒我") ? q.indexOf("提醒我") : q.indexOf("定时");
  if (at < 0) return null;
  const head = q.slice(0, at);
  const what = q.slice(at + (q.includes("提醒我") ? 3 : 2)).trim().replace(/[。！!]+$/, "");
  let every: "day" | "week" | "month";
  let day: number | null = null;
  if (head.includes("每天")) every = "day";
  else if (/每(周|星期)/.test(head)) {
    const c = head.split(/每周|每星期/)[1]?.[0] ?? "";
    const n = "一二三四五六日天".indexOf(c);
    if (n < 0) return null;
    every = "week";
    day = Math.min(n + 1, 7);
  } else if (/每月\d+/.test(head)) {
    every = "month";
    day = +/每月(\d+)/.exec(head)![1];
  } else return null;
  return { tool: "schedule", name: [...what].slice(0, 12).join(""), every, day, at: mockTime(q), prompt: `提醒我${what}` };
};

/** What the mock model does on its own for what was said (null: nothing). */
export const ownCall = (q: string, year: string): OwnCall | null => {
  const s = mockSchedule(q);
  if (s) return s;
  const t = q.trim();
  const kb = /^把(.+?)加进(.*)知识库(.*)$/.exec(t);
  if (kb) {
    const what = kb[1].trim().replace(/^「|」$/g, "");
    const library = /^的?「?([^」库]+)/.exec(kb[3].trim())?.[1]?.trim();
    return { tool: "kb", ...(what.startsWith("http") ? { url: what } : { folder: what }), ...(library ? { library } : {}) };
  }
  // 开子对话 (act/side.rs `mock_call`): 「开个雅思口语考官」
  const side = /^(?:帮我)?开(?:一)?个(.+)$/.exec(t.replace(/[。！!吧]+$/, ""))?.[1].trim().replace(/^叫/, "").replace(/子对话$/, "").replace(/的$/, "").replace(/^「|」$/g, "").trim();
  if (side && [...side].length <= 20) return { tool: "side", name: side };
  const rest = /^(打开|带我去)(.*)$/.exec(t)?.[2].trim().replace(/[。！!]+$/, "");
  if (rest == null) return null;
  if (/的(账|收支)$/.test(rest)) {
    const m = rest.replace(/\D/g, "");
    if (m) return { tool: "open", page: "finance", month: `${year}-${m.padStart(2, "0")}` };
  }
  const book = /《(.+?)》/.exec(rest);
  if (book) return { tool: "open", page: "books", find: book[1] };
  const p = OPEN_PAGES.find(([, n]) => rest === n || n.endsWith(` · ${rest}`));
  return p ? { tool: "open", page: p[0] } : null;
};
