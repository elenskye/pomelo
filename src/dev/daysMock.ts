// 来日方长 (days): mirrors days.rs loosely (next occurrence, 还有 / 已经, 周年 / 岁, soon, order, one pinned)
import { mockToday, newId, now, type Args, undoable } from "./mockCore";
import { addDays, parseYmd } from "@/shared/dates";
type DKind = "day" | "birthday" | "document";
type DGift = { year: string; gift: string };
type DRow = { id: number; kind: DKind; name: string; date: string; repeat: string; remind: number[]; pinned: boolean; note: string | null; ideas: string | null; gifts: DGift[]; createdAt: string; updatedAt: string };
export let dy: DRow[] = [];
export const dOn = (y: number, m: number, d: number) => `${y}-${String(m).padStart(2, "0")}-${String(Math.min(d, new Date(y, m, 0).getDate())).padStart(2, "0")}`;
export function dayOut(r: DRow) {
  const today = mockToday();
  const [m, d] = [Number(r.date.slice(-5, -3)), Number(r.date.slice(-2))];
  const y0 = r.date.startsWith("--") ? null : Number(r.date.slice(0, 4));
  const ty = Number(today.slice(0, 4));
  const yearly = () => (dOn(ty, m, d) >= today ? dOn(ty, m, d) : dOn(ty + 1, m, d));
  let [next, nth] = [r.date, null as number | null];
  if (r.kind === "birthday") {
    next = yearly();
    nth = y0 !== null && Number(next.slice(0, 4)) >= y0 ? Number(next.slice(0, 4)) - y0 : null;
  } else if (r.kind === "day" && r.date < today) {
    if (r.repeat === "year") [next, nth] = [yearly(), Number(yearly().slice(0, 4)) - y0!];
    else if (r.repeat === "week") next = addDays(today, (parseYmd(r.date).getDay() - parseYmd(today).getDay() + 7) % 7);
    else if (r.repeat === "month")
      for (let k = 0; ; k++) {
        const first = new Date(ty, Number(today.slice(5, 7)) - 1 + k, 1);
        const c = dOn(first.getFullYear(), first.getMonth() + 1, d);
        if (c >= today) {
          next = c;
          break;
        }
      }
  }
  const days = Math.round((parseYmd(next).getTime() - parseYmd(today).getTime()) / 86400000);
  const lead = r.remind[0];
  return { ...r, next, days, nth, soon: (r.kind === "document" && days < 0) || (lead !== undefined && days >= 0 && days <= lead), today: r.remind.length > 0 && days >= 0 && (days === 0 || r.remind.includes(days)) };
}
const dRank = (x: ReturnType<typeof dayOut>) => (x.kind === "document" && x.days < 0 ? [0, x.days] : x.days >= 0 ? [1, x.days] : [2, -x.days]);
export const daysList = () => dy.map(dayOut).sort((a, b) => dRank(a)[0] - dRank(b)[0] || dRank(a)[1] - dRank(b)[1] || a.id - b.id);
/** The row with `p` applied and checked (throws before anything changes). */
function dChecked(r: DRow, p: Partial<DRow>): DRow {
  const x = { ...r, ...p, remind: [...new Set(p.remind ?? r.remind)].sort((a, b) => b - a) };
  x.name = (x.name ?? "").trim();
  if (!x.name) throw "名称不能为空";
  if (!/^(\d{4}|-)-?\d{2}-\d{2}$/.test(x.date ?? "")) throw "日期格式不对";
  if (x.date.startsWith("--") && x.kind !== "birthday") throw "只有生日可以不记年份";
  if (x.remind.length > 5) throw "提醒最多设 5 个";
  if (x.kind === "birthday") x.repeat = "year";
  if (x.kind === "document") x.repeat = "none";
  if (x.kind !== "birthday") [x.ideas, x.gifts] = [null, []];
  if (x.gifts.some((g) => !g.gift.trim())) throw "送了什么不能为空";
  x.gifts = [...x.gifts].sort((a, b) => b.year.localeCompare(a.year));
  return x;
}
const dPin = (id: number) => dy.forEach((x) => x.id !== id && (x.pinned = false));
const addDay = (p: Partial<DRow>) => {
  const r = dChecked({ id: newId(), kind: "day", name: "", date: "", repeat: "none", remind: [], pinned: false, note: null, ideas: null, gifts: [], createdAt: now(), updatedAt: now() }, p);
  if (r.pinned) dPin(r.id);
  dy.push(r);
  return r;
};
{
  const t = mockToday();
  const md = (n: number) => addDays(t, n).slice(5);
  addDay({ kind: "day", name: "在一起", date: `2019-${md(50)}`, repeat: "year", remind: [7], pinned: true });
  addDay({ kind: "birthday", name: "妈妈", date: `1965-${md(5)}`, remind: [7], ideas: "她说过想要一条羊绒围巾", gifts: [{ year: "2025", gift: "保温杯" }, { year: "2024", gift: "按摩仪" }] });
  addDay({ kind: "birthday", name: "小柚", date: `--${md(90)}`, remind: [7], ideas: "拼图" });
  addDay({ kind: "document", name: "护照", date: addDays(t, 40), remind: [60, 30] });
  addDay({ kind: "document", name: "驾照", date: addDays(t, -3), remind: [30] });
  addDay({ kind: "day", name: "雅思考试", date: addDays(t, 20), remind: [7, 1] });
  addDay({ kind: "day", name: "搬到新家", date: addDays(t, -120) });
  addDay({ kind: "day", name: "交房租", date: addDays(t, -40), repeat: "month", remind: [3] });
}
export const dayHandlers: Record<string, (a: Args) => unknown> = {
  days_list: () => daysList(),
  day_create: undoable("添加日子", (a) => dayOut(addDay(a.patch as Partial<DRow>))),
  day_update: undoable("修改日子", (a) => {
    const i = dy.findIndex((x) => x.id === a.id);
    if (i < 0) throw "找不到这个日子，可能已经被删除了";
    const p = a.patch as Partial<DRow>;
    dy[i] = { ...dChecked(dy[i], p), updatedAt: now() };
    if (p.pinned) dPin(dy[i].id);
    return dayOut(dy[i]);
  }),
  day_delete: undoable("删除日子", (a) => {
    dy = dy.filter((x) => x.id !== a.id);
    return null;
  }),
};

/** mockIpc.ts: undo snapshots put this back. */
export function setDays(s: DRow[]) {
  dy = s;
}
