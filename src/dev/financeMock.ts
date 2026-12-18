// 钱来钱往 (finance): mirrors finance.rs loosely (dated snapshots, periods, posting 固定支出, totals)
import type { ImportBatch, ImportDraft, ImportRow } from "@/modules/finance/importApi";
import { addKind, itemsUsing, kinds, newId, mockToday, now, kindId, type Args, undoable, reorderPart } from "./mockCore";
import { nextOnOrAfter } from "@/modules/finance/money";
import { addDays, parseYmd, toYmd } from "@/shared/dates";
import { pProfileOf, P_NO_PROFILE, pRoute } from "./youziMock";
import { tTasks, allChecked, markDone } from "./todoMock";
import { pDataCloud } from "./youziDataMock";
export type Cur = "CNY" | "SGD" | "HKD" | "USD" | "JPY";
type FAccount = { id: number; name: string; kind: string; currency: Cur; closed: boolean; note: string | null; sortOrder: number; createdAt: string; updatedAt: string };
export type FEntry = { isRefund: boolean; refundOf: number | null; id: number; flow: "out" | "in"; amount: number; currency: Cur; day: string; endDay: string | null; kindId: number | null; fixedId: number | null; note: string | null; createdAt: string; updatedAt: string };
type FFixed = { id: number; name: string; flow: "out" | "in"; amount: number; currency: Cur; kindId: number | null; rule: string; nextDay: string; stopped: boolean; note: string | null; sortOrder: number; createdAt: string; updatedAt: string };
type FHolding = { id: number; accountId: number; day: string; name: string; quantity: number; price: number };
export let fin = {
  imports: [] as ImportBatch[],
  accounts: [] as FAccount[],
  balances: [] as { accountId: number; day: string; amount: number }[],
  rates: [] as { day: string; currency: Cur; rate: number }[],
  holdings: [] as FHolding[],
  fixed: [] as FFixed[],
  entries: [] as FEntry[],
  budgets: [] as { kindId: number; currency: Cur; amount: number }[],
};
(
  [
    ["fin_out", ["餐饮", "交通", "购物", "住房", "通讯", "订阅", "学习", "娱乐", "医疗", "旅行", "其他"]],
    ["fin_in", ["工资", "津贴", "奖学金", "家里", "投资收益", "其他"]],
  ] as const
).forEach(([m, names]) => names.forEach((n) => addKind(m, n)));
itemsUsing.fin_out = () => [...fin.entries, ...fin.fixed] as never;
itemsUsing.fin_in = () => [...fin.entries, ...fin.fixed] as never;
const finAccount = (id: number) => {
  const a = fin.accounts.find((x) => x.id === id);
  if (!a) throw "找不到这个账户，可能已经被删除了";
  return a;
};
const byDay = <T extends { day: string }>(rows: T[]) => [...rows].sort((a, b) => a.day.localeCompare(b.day));
const accountOut = (a: FAccount) => {
  const last = byDay(fin.balances.filter((b) => b.accountId === a.id)).pop();
  return { ...a, lastDay: last?.day ?? null, lastAmount: last?.amount ?? null };
};
const checkKind = (flow: string, kindId: number | null) => {
  if (kindId !== null && kinds.find((k) => k.id === kindId)?.module !== (flow === "in" ? "fin_in" : "fin_out")) throw "选择的分类不存在，或者不是这一类（支出 / 收入）的";
};
const checkEntry = (e: FEntry) => {
  if (!(e.amount > 0)) throw "金额要大于 0";
  if (!/^\d{4}-\d{2}-\d{2}$/.test(e.day)) throw "日期不对";
  if (e.endDay === e.day) e.endDay = null;
  if (e.endDay !== null && e.endDay < e.day) throw "结束日期不能早于开始日期";
  checkKind(e.flow, e.kindId);
};
const newEntry = (p: Partial<FEntry>): FEntry => ({
  isRefund: false, refundOf: null, id: newId(), flow: "out", amount: 0, currency: "CNY", day: mockToday(), endDay: null, kindId: null, fixedId: null, note: null, createdAt: now(), updatedAt: now(), ...p,
});
const postDue = (today: string) => {
  let n = 0;
  for (const f of fin.fixed.filter((x) => !x.stopped && x.nextDay <= today)) {
    for (let k = 0; k < 240 && f.nextDay <= today; k++) {
      fin.entries.push(newEntry({ flow: f.flow, amount: f.amount, currency: f.currency, day: f.nextDay, kindId: f.kindId, fixedId: f.id, note: f.name }));
      f.nextDay = nextOnOrAfter(f.rule, addDays(f.nextDay, 1));
      n++;
    }
  }
  return n;
};
/** Total on each day with a balance: latest balance per account × latest rate, up to that day. */
export const assetsOut = () => {
  const balances = byDay(fin.balances).sort((a, b) => a.day.localeCompare(b.day) || a.accountId - b.accountId);
  const rates = byDay(fin.rates);
  const days = [...new Set(balances.map((b) => b.day))];
  const accounts = [...fin.accounts].sort((a, b) => a.sortOrder - b.sortOrder);
  const totals = days.map((day) => {
    let sum = 0;
    const missing: Cur[] = [];
    for (const a of accounts) {
      const mine = balances.filter((b) => b.accountId === a.id);
      const upto = mine.filter((b) => b.day <= day).pop();
      if (!upto || (a.closed && mine[mine.length - 1].day < day)) continue;
      const r = a.currency === "CNY" ? 1 : rates.filter((x) => x.currency === a.currency && x.day <= day).pop()?.rate;
      if (r === undefined) {
        if (!missing.includes(a.currency)) missing.push(a.currency);
      } else sum += Math.round(upto.amount * r);
    }
    return { day, totalCny: missing.length ? null : sum, missing };
  });
  return { balances, rates, totals };
};
const holdingOut = (h: FHolding) => ({ ...h, value: Math.round(h.quantity * h.price * 100) });
const dayNo = (d: string) => Date.UTC(Number(d.slice(0, 4)), Number(d.slice(5, 7)) - 1, Number(d.slice(8, 10))) / 864e5;
/** finance.rs spread: a period's amount by month, in proportion to its days there. */
const spread = (amount: number, day: string, end: string) => {
  const days = dayNo(end) - dayNo(day) + 1;
  const out: [string, number][] = [];
  let [cur, covered, given] = [day, 0, 0];
  while (cur <= end) {
    const monthEnd = `${cur.slice(0, 7)}-${String(new Date(Number(cur.slice(0, 4)), Number(cur.slice(5, 7)), 0).getDate()).padStart(2, "0")}`;
    const to = monthEnd < end ? monthEnd : end;
    covered += dayNo(to) - dayNo(cur) + 1;
    const upto = Math.floor((2 * amount * covered + days) / (2 * days));
    out.push([cur.slice(0, 7), upto - given]);
    given = upto;
    cur = addDays(to, 1);
  }
  return out;
};
{
  const fk = (n: string) => kindId("fin_out", n);
  const ik = (n: string) => kindId("fin_in", n);
  const mk = (name: string, kind: string, currency: Cur) => {
    const a: FAccount = { id: newId(), name, kind, currency, closed: false, note: null, sortOrder: fin.accounts.length + 1, createdAt: now(), updatedAt: now() };
    fin.accounts.push(a);
    return a;
  };
  const cmb = mk("招行", "bank", "CNY");
  const dbs = mk("DBS", "bank", "SGD");
  const ali = mk("支付宝", "wallet", "CNY");
  const ib = mk("嘉信", "broker", "USD");
  const jpy = mk("日本账户", "bank", "JPY");
  const today = mockToday();
  // irregular update days: a week apart, a few days in a row, a couple of months apart
  [-170, -120, -113, -70, -69, -68, -40, -12, -5].forEach((back, i) => {
    const day = addDays(today, back);
    fin.balances.push(
      { accountId: cmb.id, day, amount: 2_850_000 + i * 120_000 },
      { accountId: dbs.id, day, amount: 1_240_000 - i * 45_000 + (i % 2) * 90_000 },
      { accountId: ali.id, day, amount: 180_000 + i * 15_000 },
      { accountId: ib.id, day, amount: 420_000 + i * 18_000 },
      { accountId: jpy.id, day, amount: 1_200_000 },
    );
    fin.rates.push({ day, currency: "SGD", rate: 5.31 + i * 0.02 }, { day, currency: "USD", rate: 7.18 - i * 0.01 }, { day, currency: "JPY", rate: 0.047 });
  });
  fin.balances.push({ accountId: dbs.id, day: addDays(today, -90), amount: 1_100_000 }); // only DBS that day
  [-170, -113, -68, -40, -5].forEach((back, i) => {
    const day = addDays(today, back);
    const h = (name: string, quantity: number, price: number) => fin.holdings.push({ id: newId(), accountId: ib.id, day, name, quantity, price });
    h("VOO", i < 3 ? 4 : 5, 480 + i * 12.5);
    h("AAPL", 6, 210 + (i % 2 ? -8 : 6) + i * 3);
    if (i >= 2) h("QQQ", 2, 440 + i * 9);
    h("现金", 1, 1000 - i * 120);
  });
  const fx = (name: string, amount: number, currency: Cur, kind: number, rule: string) =>
    fin.fixed.push({ id: newId(), name, flow: "out", amount, currency, kindId: kind, rule, nextDay: nextOnOrAfter(rule, addDays(today, -95)), stopped: false, note: null, sortOrder: fin.fixed.length + 1, createdAt: now(), updatedAt: now() });
  fx("房租", 150_000, "SGD", fk("住房"), "monthly:1");
  fx("话费", 3_000, "CNY", fk("通讯"), "monthly:20");
  fx("iCloud", 299, "USD", fk("订阅"), "monthly:5");
  postDue(today);
  fin.entries.push(newEntry({ day: today, amount: 120_000, currency: "JPY", kindId: fk("餐饮") }));
  // 小额 as weekly periods (Monday … Sunday) for the last ~3 months
  const mon = addDays(today, -((parseYmd(today).getDay() + 6) % 7) - 91);
  for (let w = 0; w < 13; w++) {
    const day = addDays(mon, w * 7);
    const endDay = addDays(day, 6);
    if (endDay > today) break;
    fin.entries.push(
      newEntry({ day, endDay, amount: 9_000 + (w % 4) * 2_300, currency: "SGD", kindId: fk("餐饮") }),
      newEntry({ day, endDay, amount: 3_200 + (w % 3) * 700, currency: "SGD", kindId: fk("交通") }),
    );
  }
  const thisM = today.slice(0, 7);
  const ym = (k: number) => toYmd(new Date(Number(thisM.slice(0, 4)), Number(thisM.slice(5)) - 1 + k, 1)).slice(0, 7);
  for (let k = -3; k <= 0; k++) {
    const day = (d: number) => `${ym(k)}-${String(d).padStart(2, "0")}`;
    const add = (d: number, p: Partial<FEntry>) => day(d) <= today && fin.entries.push(newEntry({ day: day(d), ...p }));
    add(1, { flow: "in", amount: 200_000, currency: "SGD", kindId: ik("津贴"), note: "实习津贴" });
    add(12, { amount: 38_900 - (k + 3) * 5_000, currency: "SGD", kindId: fk("购物"), note: "显示器支架" });
    add(16, { amount: 45_000, currency: "CNY", kindId: fk("餐饮"), note: "请客" });
    if (k === -2) add(3, { flow: "in", amount: 300_000, currency: "CNY", kindId: ik("家里") });
    if (k === -1) add(9, { amount: 128_000, currency: "SGD", kindId: fk("旅行"), note: "机票" });
  }
  fin.budgets.push({ kindId: fk("餐饮"), currency: "SGD", amount: 60_000 }, { kindId: fk("交通"), currency: "SGD", amount: 15_000 }, { kindId: fk("购物"), currency: "SGD", amount: 30_000 });
}
const finEntry = (id: unknown) => {
  const e = fin.entries.find((x) => x.id === id);
  if (!e) throw "找不到这个记录，可能已经被删除了";
  return e;
};
const finScreenshotPreview = "data:image/svg+xml;charset=utf-8," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="600" height="700"><rect width="600" height="700" fill="#f5f2eb"/><g font-family="sans-serif" font-size="24" fill="#242424"><text x="30" y="60">Screenshot preview (test)</text><text x="30" y="180">Cafe</text><text x="410" y="180">-12.50</text><text x="30" y="400">Shop</text><text x="410" y="400">-8.00</text></g></svg>');
/** importer.rs `route`: a 预设 (another code: 柚子现在选的), while 钱来钱往 · 收支 may go to the cloud; its name. */
const finModel = (model: unknown) => {
  const prof = pProfileOf(typeof model === "string" ? model : null);
  if (!prof) throw P_NO_PROFILE;
  if (!pDataCloud().find((x) => x.module === "finance/flow")?.allowed) throw "钱来钱往 · 收支设成了不发给云端（柚子 → 手册 → 隐私），用不了 Importer";
  return pRoute(`profile:${prof.id}`).modelName;
};
/** A new 账单 goes on top of the list. */
const finTop = () => Math.min(1, ...fin.imports.map((b) => b.summary.sortOrder)) - 1;
/** The model takes a moment. */
const finLater = <T,>(v: T) => new Promise<T>((r) => setTimeout(() => r(v), 400));
let finImporter: { model: string | null; points: { text: string; on: boolean }[] } = { model: null, points: [] };
const finImportErrors = new URLSearchParams(location.search).get("finance") === "import-errors";
function finMatch(ids: number[], model: string, only: number[] | null, fail = false) {
  let review = 0, failed = 0;
  const errors: string[] = [];
  for (const b of fin.imports.filter((b) => ids.includes(b.summary.id))) {
    finHandlers.fin_import_batch({ id: b.summary.id });
    for (const r of b.rows.filter((r) => ["pending", "ready"].includes(r.state) && r.draft.treatment !== "neutral" && r.draft.amount && r.draft.day && (!only || only.includes(r.id)) && (r.resolution !== "new" || r.ai?.duplicate === "distinct"))) {
      const same = r.candidates.length > 0;
      const duplicate = fail ? "error" : same ? "review" : "distinct";
      const reason = fail ? "模型漏了这一笔" : same ? "同额日期接近，请核对商户" : "";
      r.ai = { ...r.ai, model, duplicate, reason, target: null };
      r.resolution = duplicate === "distinct" ? "new" : null;
      if (duplicate !== "distinct") review++;
      if (fail) { failed++; errors.push(`查重 · ${b.summary.name} · ${r.source.sheet} 第 ${r.source.rowNumber} 行：${reason}`); }
    }
  }
  return { tidied: 0, linked: 0, review, failed, errors };
}
export const finHandlers: Record<string, (a: Args) => unknown> = {
  fin_range: (a) => {
    const from = String(a.from), to = String(a.to);
    if (!from || !to || from > to) throw "请检查开始和结束日期";
    const words = String(a.q ?? "").toLowerCase().split(/\s+/).filter(Boolean);
    const entries = fin.entries.filter((e) => words.every((w) => (e.note ?? "").toLowerCase().includes(w)) && e.day <= to && (e.endDay ?? e.day) >= from && (!a.flow || e.flow === a.flow) && (!a.currency || e.currency === a.currency) && (!a.kind || a.kind === "all" || (a.kind === "none" ? e.kindId === null : e.kindId === Number(a.kind)))).sort((x, y) => y.day.localeCompare(x.day) || y.id - x.id);
    const totals = entries.map((e) => {
      const day = (d: string) => Date.parse(d + "T00:00:00Z") / 86400000;
      const first = day(e.day), last = day(e.endDay ?? e.day), days = last - first + 1;
      const before = Math.max(first, day(from)) - first, through = Math.min(last, day(to)) - first + 1;
      const amount = (Math.round(e.amount * through / days) - Math.round(e.amount * before / days)) * (e.isRefund ? -1 : 1);
      return { month: from.slice(0, 7), currency: e.currency, flow: e.flow, kindId: e.kindId, amount, count: 1 };
    });
    return { entries, totals };
  },
  youzi_importer: () => finImporter,
  youzi_importer_save: (a) => {
    const v = a.settings as typeof finImporter;
    const next = { model: v.model, points: v.points.map((p) => ({ ...p, text: p.text.trim().replace(/\s+/g, " ") })).filter((p) => p.text) };
    if (next.points.length > 200) throw "提示词清单最多 200 条";
    if (next.points.some((p) => [...p.text].length > 500)) throw "每条要点不超过 500 字";
    finImporter = next;
    return finImporter;
  },
  // importer.rs: a file → a batch, read by the model. A screenshot has a preview; &finance=dbs is a PDF with a same-amount entry.
  youzi_importer_extract: undoable("导入账单", (a) => {
    const model = finModel(a.model);
    const dbs = new URLSearchParams(location.search).get("finance") === "dbs";
    const name = dbs ? "DBS 示例账单.pdf" : String(a.path).split("/").pop()!;
    const shot = /\.(png|jpe?g)$/i.test(name);
    if (dbs) fin.entries.push(newEntry({ flow: "out", amount: 2500, currency: "SGD", day: mockToday(), note: "已手动记录的消费" }));
    const data: [string, number, ImportDraft["treatment"], string | null, string[]][] = shot ? [["Cafe", 1250, "out", "餐饮", []], ["Shop", 800, "out", null, ["看不清月份，请核对"]]] : [["午饭", 2500, "out", "餐饮", []], ["充值", 10000, "neutral", null, []], ["退款", 500, "refund", "餐饮", ["退款：请核对原支出"]], ["金额看不清", 0, "out", null, ["没有金额，请补上"]]];
    const rows: ImportRow[] = data.map(([note, amount, treatment, category, issues], i) => {
      const draft: ImportDraft = { day: i === 1 && shot ? "" : mockToday(), amount: amount || null, currency: dbs || shot ? "SGD" : "CNY", treatment, category, note, refundOf: null };
      return { id: newId(), draft, ai: { model, duplicate: "", reason: "" }, source: { sheet: shot ? "截图" : dbs ? "PDF" : "账单", rowNumber: i + 1, tradeId: shot ? "" : "demo-" + i, time: draft.day, status: "", draft: { ...draft }, issues, raw: shot ? [["原文", note]] : [["交易类型", note], ["金额", amount ? String(amount / 100) : "待核对"]] }, state: "pending", entryId: null, resolution: null, candidates: [] };
    });
    const b: ImportBatch = { summary: { id: newId(), name, title: null, sortOrder: finTop(), source: dbs ? "dbs" : shot ? "wise" : "alipay", createdAt: now(), count: rows.length, pending: rows.length }, rows };
    fin.imports.push(b);
    return finLater({ batch: b, preview: shot ? finScreenshotPreview : null, errors: finImportErrors ? ["账单 第 1～2 行：漏读 1 行", "账单 第 3～4 行：漏读 1 行"] : [] });
  }),
  // candidates → 要你看; the rest 不是重复
  youzi_importer_match: undoable("Importer 查重", (a) => {
    const model = finModel(a.model);
    return finLater(finMatch(a.ids as number[], model, null, finImportErrors));
  }),
  // 再整理 under the 清单: the points in force go into the 备注, so it shows
  youzi_importer_tidy: undoable("Importer 再整理", (a) => {
    const model = finModel(a.model);
    const only = a.rows as number[] | null;
    const said = finImporter.points.filter((p) => p.on).map((p) => p.text)[0];
    let tidied = 0, review = 0;
    for (const b of fin.imports.filter((b) => (a.ids as number[]).includes(b.summary.id))) {
      for (const r of b.rows.filter((r) => r.state === "pending" && (!only || only.includes(r.id)))) {
        const doubt = r.source.issues.length > 0;
        if (said) r.draft.note = said;
        r.ai = { ...r.ai, model, duplicate: r.draft.treatment === "neutral" ? "" : r.ai?.duplicate ?? "", reason: r.draft.treatment === "neutral" ? "" : r.ai?.reason ?? "", noteError: null, settled: !doubt, why: doubt ? "模拟整理：要你看一下" : null };
        if (r.draft.treatment === "neutral") { r.resolution = null; r.ai.target = null; }
        tidied++;
        if (doubt) review++;
      }
    }
    const matched = finMatch(a.ids as number[], model, only);
    return finLater({ ...matched, tidied, review: review + matched.review });
  }),
  fin_import_set_category: undoable("批量改分类", (a) => {
    let n = 0;
    for (const r of fin.imports.flatMap((b) => b.rows).filter((r) => (a.ids as number[]).includes(r.id) && ["pending", "ready"].includes(r.state) && r.draft.treatment !== "neutral" && !r.draft.refundOf)) {
      r.draft.category = (a.category as string | null) ?? null;
      r.ai = { model: r.ai?.model ?? "", duplicate: r.ai?.duplicate ?? "", reason: r.ai?.reason ?? "", ...r.ai, myCategory: true };
      n++;
    }
    return n;
  }),
  fin_import_link_pending: undoable("关联待入账来源", (a) => {
    const rows = fin.imports.flatMap((b) => b.rows); const row = rows.find((r) => r.id === a.id), target = rows.find((r) => r.id === a.target);
    if (!row || !target) throw "候选已不存在";
    row.state = "duplicate"; row.entryId = target.entryId; row.resolution = "linked"; row.ai = { model: "", duplicate: "duplicate", reason: "人工关联", duplicateRow: target.id };
  }),
  fin_imports: () => [...fin.imports].sort((x, y) => x.summary.sortOrder - y.summary.sortOrder || y.summary.id - x.summary.id).map((b) => ({ ...b.summary, count: b.rows.length, pending: b.rows.filter((r) => ["pending", "ready"].includes(r.state)).length })),
  fin_import_rename: undoable("账单改名", (a) => {
    const b = fin.imports.find((b) => b.summary.id === a.id);
    if (!b) throw "这份账单已经删了";
    const t = String(a.title).trim();
    b.summary.title = t && t !== b.summary.name ? t : null;
  }),
  fin_import_delete: undoable("删除账单", (a) => {
    if (!fin.imports.some((b) => b.summary.id === a.id)) throw "这份账单已经删了";
    fin.imports = fin.imports.filter((b) => b.summary.id !== a.id);
  }),
  fin_imports_reorder: undoable("账单排序", (a) => {
    (a.ids as number[]).forEach((id, i) => { const b = fin.imports.find((b) => b.summary.id === id); if (b) b.summary.sortOrder = i + 1; });
  }),
  fin_import_batch: (a) => {
    const b = fin.imports.find((b) => b.summary.id === a.id);
    if (!b) return null;
    for (const r of b.rows) r.candidates = ["pending", "ready"].includes(r.state) && r.draft.treatment !== "neutral" ? fin.entries.filter((e) => e.amount === r.draft.amount && e.currency === r.draft.currency && e.flow === (r.draft.treatment === "in" ? "in" : "out") && !!e.isRefund === (r.draft.treatment === "refund") && !e.endDay && Math.abs(Date.parse(e.day) - Date.parse(r.draft.day)) <= 7 * 86400000).map((entry) => ({ entry, sources: [] })) : [];
    return b;
  },
  fin_import_preview: () => finScreenshotPreview,
  fin_import_add: undoable("补录账单明细", (a) => {
    const b = fin.imports.find((b) => b.summary.id === a.id);
    if (!b) throw "导入记录不存在";
    const draft: ImportDraft = { day: "", amount: null, currency: b.rows[0]?.draft.currency ?? "CNY", treatment: "out", category: null, note: "", refundOf: null };
    const id = newId();
    b.rows.push({ id, source: { sheet: "手动补录", rowNumber: b.rows.length+1, raw: [], tradeId: "", time: "", status: "待核对", draft: { ...draft }, issues: ["对照原件补录，请填写日期与金额"] }, draft, state: "pending", entryId: null, resolution: null, candidates: [] }); return id;
  }),
  fin_import_ignore: undoable("忽略／恢复账单明细", (a) => {
    const r = fin.imports.flatMap((b) => b.rows).find((r) => r.id === a.id);
    if (!r) throw "明细不存在";
    r.state = a.ignored ? "ignored" : "pending"; r.resolution = null; return null;
  }),
  fin_import_save: undoable("核对账单明细", (a) => {
    const r = fin.imports.flatMap((b) => b.rows).find((r) => r.id === a.id);
    if (!r || !["pending", "ready"].includes(r.state)) throw "该明细已处理";
    const draft = a.draft as ImportDraft;
    if (!draft.amount || draft.amount <= 0) throw "请核对金额";
    if (!/^\d{4}-\d{2}-\d{2}$/.test(draft.day)) throw "请核对日期";
    r.draft = { ...draft }; r.state = "ready"; r.resolution = null; r.ai = null; return null;
  }),
  fin_import_resolve: undoable("核对重复交易", (a) => {
    const r = fin.imports.flatMap((b) => b.rows).find((r) => r.id === a.id);
    if (!r || !["pending", "ready"].includes(r.state)) throw "该明细已处理";
    if (a.target != null) {
      if (!r.candidates.some((c) => c.entry.id === a.target)) throw "候选记录已变化";
      r.state = "duplicate"; r.entryId = Number(a.target); r.resolution = "linked";
    } else {
      r.resolution = "new";
      if (r.ai) r.ai = { ...r.ai, duplicate: "", reason: "", target: null, duplicateRow: null };
    }
    return null;
  }),
  fin_import_unlink: undoable("解除账单关联", (a) => {
    const r = fin.imports.flatMap((b) => b.rows).find((r) => r.id === a.id);
    if (!r || r.resolution !== "linked") throw "这笔来源没有人工关联";
    r.state = "pending"; r.entryId = null; r.resolution = "new"; return null;
  }),
  fin_import_commit: undoable("确认账单", (a) => {
    const b = fin.imports.find((b) => b.summary.id === a.id);
    if (!b) throw "导入记录不存在";
    const rows = b.rows.filter((r) => (a.ids as number[]).includes(r.id) && ["pending", "ready"].includes(r.state));
    if (rows.some((r) => !r.draft.amount || r.draft.amount <= 0)) throw "请核对金额";
    if (rows.some((r) => r.draft.treatment !== "neutral" && (r.candidates.length || ["review", "error"].includes(r.ai?.duplicate ?? "")) && r.resolution !== "new")) throw "可能已记过，请先核对";
    let posted = 0, neutral = 0;
    for (const r of rows) {
      if (r.draft.treatment === "neutral") { r.state = "neutral"; neutral++; continue; }
      const d = r.draft;
      const e = newEntry({ flow: d.treatment === "in" ? "in" : "out", isRefund: d.treatment === "refund", refundOf: d.refundOf, amount: d.amount!, currency: d.currency, day: d.day, kindId: kinds.find((k) => k.name === d.category && k.module === (d.treatment === "in" ? "fin_in" : "fin_out"))?.id ?? null, note: d.note });
      checkEntry(e); fin.entries.push(e); r.state = "posted"; r.entryId = e.id; posted++;
    }
    return { posted, neutral };
  }),
  fin_entry_sources: (a) => fin.imports.flatMap((b) => b.rows.filter((r) => r.entryId === a.id).map((r) => ({ ...r, fileName: b.summary.name }))),
  fin_refund_candidates: (a) => fin.entries.filter((e) => !e.isRefund && e.flow === "out" && !e.endDay && e.currency === a.currency && e.day <= String(a.day)),
  fin_accounts: () => [...fin.accounts].sort((a, b) => a.sortOrder - b.sortOrder).map(accountOut),
  fin_account_create: undoable("添加账户", (a) => {
    const p = a.patch as Partial<FAccount>;
    const name = (p.name ?? "").trim();
    if (!name) throw "账户名不能为空";
    if (fin.accounts.some((x) => x.name === name)) throw `已经有叫「${name}」的账户了`;
    if (!p.currency) throw "请选择币种";
    const acc: FAccount = { id: newId(), name, kind: p.kind ?? "bank", currency: p.currency, closed: p.closed ?? false, note: p.note ?? null, sortOrder: fin.accounts.length + 1, createdAt: now(), updatedAt: now() };
    fin.accounts.push(acc);
    return accountOut(acc);
  }),
  fin_account_update: undoable("修改账户", (a) => {
    const acc = finAccount(a.id as number);
    const p = a.patch as Partial<FAccount>;
    const used = fin.balances.some((b) => b.accountId === acc.id) || fin.holdings.some((h) => h.accountId === acc.id);
    if (p.currency && p.currency !== acc.currency && used) throw "这个账户已经有记录了，不能改币种；可以新建一个账户";
    Object.assign(acc, p, { name: (p.name ?? acc.name).trim(), updatedAt: now() });
    return accountOut(acc);
  }),
  fin_account_delete: undoable("删除账户", (a) => {
    fin.accounts = fin.accounts.filter((x) => x.id !== a.id);
    fin.balances = fin.balances.filter((b) => b.accountId !== a.id);
    fin.holdings = fin.holdings.filter((h) => h.accountId !== a.id);
    return null;
  }),
  fin_accounts_reorder: undoable("调整顺序", (a) => reorderPart(fin.accounts, a.ids as number[])),
  fin_assets: () => assetsOut(),
  fin_balances_save: undoable("更新余额", (a) => {
    const day = String(a.day);
    if (!/^\d{4}-\d{2}-\d{2}$/.test(day)) throw "日期不对";
    for (const b of a.balances as { accountId: number; amount: number | null }[]) {
      fin.balances = fin.balances.filter((x) => !(x.accountId === b.accountId && x.day === day));
      if (b.amount !== null) fin.balances.push({ accountId: b.accountId, day, amount: b.amount });
    }
    for (const r of a.rates as { currency: Cur; rate: number | null }[]) {
      if (r.rate !== null && !(r.rate > 0)) throw "汇率要大于 0";
      fin.rates = fin.rates.filter((x) => !(x.day === day && x.currency === r.currency));
      if (r.rate !== null) fin.rates.push({ day, currency: r.currency, rate: r.rate });
    }
    return null;
  }),
  fin_holdings: () => byDay(fin.holdings).sort((a, b) => a.accountId - b.accountId || a.day.localeCompare(b.day)).map(holdingOut),
  fin_holdings_save: undoable("更新持仓", (a) => {
    if (finAccount(a.accountId as number).kind !== "broker") throw "只有券商账户能记持仓";
    const rows = a.rows as { name: string; quantity: number; price: number }[];
    for (const r of rows) {
      if (!(r.quantity > 0)) throw `「${r.name}」的数量要大于 0`;
      if (!(r.price >= 0)) throw `「${r.name}」的单价不对`;
    }
    fin.holdings = fin.holdings.filter((h) => !(h.accountId === a.accountId && h.day === a.day));
    for (const r of rows) fin.holdings.push({ id: newId(), accountId: a.accountId as number, day: String(a.day), name: r.name.trim(), quantity: r.quantity, price: r.price });
    return null;
  }),
  fin_entry_create: undoable("记一笔", (a) => {
    const e = newEntry(a.patch as Partial<FEntry>);
    checkEntry(e);
    fin.entries.push(e);
    return e;
  }),
  fin_entry_update: undoable("修改记录", (a) => {
    const e = finEntry(a.id);
    const next = { ...e, ...(a.patch as Partial<FEntry>), updatedAt: now() };
    checkEntry(next);
    Object.assign(e, next);
    return e;
  }),
  fin_entry_delete: undoable("删除记录", (a) => void (fin.entries = fin.entries.filter((e) => e.id !== a.id))),
  fin_entries_update: undoable("修改几笔记录", (a) => {
    const ids = a.ids as number[];
    if (ids.length === 0) throw "没有选中的记录";
    const next = ids.map((id) => ({ ...finEntry(id), ...(a.patch as Partial<FEntry>), updatedAt: now() }));
    next.forEach(checkEntry); // all or nothing
    next.forEach((n) => Object.assign(finEntry(n.id), n));
    return ids.length;
  }),
  fin_entries_delete: undoable("删除几笔记录", (a) => {
    const ids = a.ids as number[];
    ids.forEach(finEntry);
    fin.entries = fin.entries.filter((e) => !ids.includes(e.id));
    return ids.length;
  }),
  fin_fixed: () => [...fin.fixed].sort((a, b) => a.sortOrder - b.sortOrder),
  fin_fixed_create: undoable("添加固定支出", (a) => {
    const p = a.patch as Partial<FFixed>;
    const name = (p.name ?? "").trim();
    if (!name) throw "名称不能为空";
    if (fin.fixed.some((f) => f.name === name)) throw `已经有叫「${name}」的固定支出了`;
    const f: FFixed = { id: newId(), flow: "out", amount: 0, currency: "CNY", kindId: null, rule: "monthly:1", stopped: false, note: null, sortOrder: fin.fixed.length + 1, createdAt: now(), updatedAt: now(), ...p, name, nextDay: p.nextDay ?? nextOnOrAfter(p.rule ?? "monthly:1", mockToday()) } as FFixed;
    if (!(f.amount > 0)) throw "金额要大于 0";
    checkKind(f.flow, f.kindId);
    fin.fixed.push(f);
    postDue(mockToday());
    return f;
  }),
  fin_fixed_update: undoable("修改固定支出", (a) => {
    const f = fin.fixed.find((x) => x.id === a.id)!;
    const next = { ...f, ...(a.patch as Partial<FFixed>), updatedAt: now() };
    if (!(next.amount > 0)) throw "金额要大于 0";
    checkKind(next.flow, next.kindId);
    Object.assign(f, next);
    postDue(mockToday());
    return f;
  }),
  fin_fixed_delete: undoable("删除固定支出", (a) => {
    fin.fixed = fin.fixed.filter((f) => f.id !== a.id);
    for (const e of fin.entries) if (e.fixedId === a.id) e.fixedId = null;
    return null;
  }),
  fin_fixed_reorder: undoable("调整顺序", (a) => reorderPart(fin.fixed, a.ids as number[])),
  fin_budgets: () => [...fin.budgets],
  fin_budgets_save: undoable("设预算", (a) => {
    for (const r of a.rows as { kindId: number; amount: number | null }[]) {
      fin.budgets = fin.budgets.filter((b) => !(b.kindId === r.kindId && b.currency === a.currency));
      if (r.amount !== null) fin.budgets.push({ kindId: r.kindId, currency: a.currency as Cur, amount: r.amount });
    }
    return null;
  }),
  fin_totals: () => {
    const m = new Map<string, { month: string; currency: Cur; flow: string; kindId: number | null; amount: number; count: number }>();
    for (const e of fin.entries) {
      for (const [month, part] of e.endDay ? spread(e.amount, e.day, e.endDay) : [[e.day.slice(0, 7), e.amount] as [string, number]]) {
        const k = `${month}|${e.currency}|${e.flow}|${e.kindId}`;
        const t = m.get(k) ?? { month, currency: e.currency, flow: e.flow, kindId: e.kindId, amount: 0, count: 0 };
        t.amount += part * (e.isRefund ? -1 : 1);
        t.count += 1;
        m.set(k, t);
      }
    }
    return [...m.values()].sort((a, b) => a.month.localeCompare(b.month));
  },
  daily_sweep: () => {
    const today = mockToday();
    let closed = 0;
    for (const t of tTasks) if (t.taskType === "checkin" && !t.done && t.dueDate && (t.dueDate < today || allChecked(t))) (markDone(t), closed++);
    return { closed, posted: postDue(today) };
  },
};

/** mockIpc.ts: undo snapshots put this back. */
export function setFin(s: typeof fin) {
  fin = s;
}
