// The browser mock's shared parts (`?mock`, mockIpc.ts installs it): ids, settings, kinds, the books / films / games
// collections, dates, reordering and the undo stack (snapshots come from mockIpc.ts `initUndo`).
import { toYmd, addDays, parseYmd } from "@/shared/dates";

export type Args = Record<string, unknown>;
export type Row = Record<string, unknown> & { id: number; title: string; status: string };

export const now = () => new Date().toISOString();
export const month = () => now().slice(0, 7);
export const settings = new Map<string, unknown>();
/** notify.rs `times`: each daily kind's own, else the old shared notify.at, else 09:00. */
export const notifyTimes = () => {
  const own = (settings.get("notify.times") as Record<string, string> | undefined) ?? {};
  const base = (settings.get("notify.at") as string | undefined) ?? "09:00";
  return Object.fromEntries(["days", "jobs", "todo"].map((k) => [k, own[k] ?? base]));
};
let nextId = 1;
export const newId = () => nextId++;

// ---- kinds ----
type Kind = { id: number; module: string; name: string; sortOrder: number };
export let kinds: Kind[] = [];
export const setKinds = (k: Kind[]) => (kinds = k);
export const addKind = (module: string, name: string) => {
  const k = { id: nextId++, module, name, sortOrder: kinds.filter((x) => x.module === module).length + 1 };
  kinds.push(k);
  return k;
};
(
  [
    ["books", ["虚构", "非虚构", "漫画", "其他"]],
    ["films", ["电影", "剧集", "动漫"]],
    ["games", ["动作", "冒险", "角色扮演", "解谜", "剧情", "模拟经营", "休闲"]],
    ["game_platform", ["Switch", "PS5", "PC", "手机"]],
    ["drawing", ["正课", "DLC 跟画", "LIVE 辅导"]],
    ["packing", ["重要物品", "随身", "护理", "兴趣"]],
  ] as const
).forEach(([m, names]) => names.forEach((n) => addKind(m, n)));
export const kindId = (module: string, name: string) => kinds.find((k) => k.module === module && k.name === name)!.id;
export const itemsUsing: Record<string, () => { kindId: unknown }[]> = {};

/** 完成时间: finishedMonth (随意画画) or finishedYear (书 / 影), auto-filled on → done unless given. */
export function applyPatch<T extends Row>(old: T, patch: Args, titleLabel = "名称", finished: "finishedMonth" | "finishedYear" = "finishedMonth"): T {
  const r = { ...old, ...patch, updatedAt: now() } as T;
  if (!r.title?.trim()) throw `${titleLabel}不能为空`;
  r.title = r.title.trim();
  if (r.status === "done" && old.status !== "done" && !r[finished] && !(finished in patch))
    (r as Row)[finished] = finished === "finishedYear" ? month().slice(0, 4) : month();
  return r;
}

/** books / films rows by prefix (for undo snapshots). */
export const colls: Record<string, { rows: () => Row[]; set: (r: Row[]) => void }> = {};

/** In-memory `<prefix>_list/_create/_update/_delete` with the Rust patch semantics (incl. auto month). */
export function collection(prefix: string, defaults: Record<string, unknown>, seed: Record<string, unknown>[]) {
  const make = (p: Record<string, unknown>): Row =>
    ({ id: nextId++, title: "", status: "unmarked", rating: null, finishedYear: null, note: null, rereads: [], country: null, kindId: null, ...defaults, createdAt: now(), updatedAt: now(), ...p }) as Row;
  let rows = seed.map(make);
  itemsUsing[prefix] = () => rows as never;
  colls[prefix] = { rows: () => rows, set: (r) => (rows = r) };
  return {
    [`${prefix}_list`]: () => [...rows].sort((a, b) => a.id - b.id),
    [`${prefix}_create`]: (a: Args) => {
      const r = applyPatch({ ...make({}), status: "unmarked" }, a.patch as Args, "名称", "finishedYear");
      rows.push(r);
      return r;
    },
    [`${prefix}_update`]: (a: Args) => {
      const i = rows.findIndex((r) => r.id === a.id);
      if (i < 0) throw "找不到这条记录，可能已经被删除了";
      rows[i] = applyPatch(rows[i], a.patch as Args, "名称", "finishedYear");
      return rows[i];
    },
    [`${prefix}_delete`]: (a: Args) => {
      rows = rows.filter((r) => r.id !== a.id);
      return null;
    },
    [`${prefix}__count`]: () => rows.length,
    [`${prefix}__replace`]: (a: Args) => {
      rows = (a.rows as Record<string, unknown>[]).map(make);
      return rows.length;
    },
  };
}

export const ymd = toYmd;
export const mockToday = () => ymd(new Date());
export const dayOffset = (n: number) => addDays(mockToday(), n);
export const isoWeekday = (d: string) => ((parseYmd(d).getDay() + 6) % 7) + 1;
/** Mirrors common::reorder: `ids` (part of one list) swap among the slots they hold; others stay put. */
export const reorderPart = <T extends { id: number; sortOrder: number }>(scope: T[], ids: number[]) => {
  const order = [...scope].sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
  if (new Set(ids).size !== ids.length || !ids.every((id) => order.some((r) => r.id === id))) throw "列表已经变了，请刷新后再拖";
  const queue = [...ids];
  const next = order.map((r) => (ids.includes(r.id) ? queue.shift()! : r.id));
  next.forEach((id, i) => (order.find((r) => r.id === id)!.sortOrder = i + 1));
};

// Undo / redo mock: whole-state snapshots of the module tables around each edit (a step inside
// another one — 柚子's card — folds into it).
type Snap = { label: string; before: string; after: string };
let undoStack: Snap[] = [];
let redoStack: Snap[] = [];
let undoDepth = 0;
let snapState: () => string;
let loadState: (s: string) => void;
/** mockIpc.ts: the whole state as a string, and putting one back. */
export function initUndo(snap: () => string, load: (s: string) => void) {
  snapState = snap;
  loadState = load;
}
export const undoable = (label: string, f: (a: Args) => unknown) => (a: Args) => {
  const before = snapState();
  undoDepth++;
  let out: unknown;
  try {
    out = f(a);
  } finally {
    undoDepth--;
  }
  const after = snapState();
  if (undoDepth === 0 && after !== before) {
    undoStack.push({ label, before, after });
    redoStack = [];
  }
  return out;
};
/** Runs `f` and puts everything back (柚子's trial writes). */
export const pTrial = <T,>(f: () => T): T => {
  const s = snapState();
  const [u, r] = [undoStack, redoStack];
  [undoStack, redoStack] = [[...u], [...r]];
  try {
    return f();
  } finally {
    loadState(s);
    [undoStack, redoStack] = [u, r];
  }
};
export const undoHandlers: Record<string, (a: Args) => unknown> = {
  undo_last: () => {
    const s = undoStack.pop();
    if (!s) return { label: null };
    loadState(s.before);
    redoStack.push(s);
    return { label: s.label };
  },
  redo_last: () => {
    const s = redoStack.pop();
    if (!s) return { label: null };
    loadState(s.after);
    undoStack.push(s);
    return { label: s.label };
  },
};
