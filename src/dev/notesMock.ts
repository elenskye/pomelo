// 念念不忘 (notes): mirrors notes.rs loosely (inline tags incl. sub-tags, refs both ways, rename)
import { newId, type Args, dayOffset, undoable, now, colls, kinds } from "./mockCore";
import { tagSpans } from "@/shared/editor/lite";
import { excerpt } from "@/modules/notes/NoteBody";
import { tTasks } from "./todoMock";
import { parseYmd, toYmd } from "@/shared/dates";
import { aOf, aSet, aAdd, aLinks } from "./attachmentsMock";
import { linkHandlers } from "./linksMock";
import { ar } from "./articlesMock";
export type NRow = { id: number; content: string; pinned: boolean; refs: number[]; createdAt: string; updatedAt: string };
type NMeta = { pin: number | null; icon: string | null; order: number | null };
export let nt = { notes: [] as NRow[], meta: new Map<string, NMeta>() };
const nTags = (c: string) => [...new Set(c.split("\n").flatMap((l) => tagSpans(l).map((t) => t.value)))];
const nUnder = (t: string, root: string) => t === root || t.startsWith(`${root}/`);
const nBrief = (n: NRow) => ({ id: n.id, createdAt: n.createdAt, excerpt: excerpt(n.content) });
const nOut = (n: NRow) => ({
  ...n,
  attachments: aOf("note", n.id),
  tags: nTags(n.content),
  refs: n.refs.map((r) => nt.notes.find((x) => x.id === r)).filter((x): x is NRow => !!x).map(nBrief),
  backrefs: nt.notes.filter((x) => x.refs.includes(n.id)).sort((a, b) => a.createdAt.localeCompare(b.createdAt)).map(nBrief),
  linked: links().backlinks("notes", n.id),
  tasks: tTasks.filter((t) => t.fromNote === n.id).sort((a, b) => a.id - b.id).map((t) => ({ id: t.id, title: t.title, done: t.done, groupId: t.groupId, goalId: t.goalId })),
});
const nClean = (c: unknown) => {
  const v = String(c ?? "").replace(/\r\n?/g, "\n").trim();
  if (!v) throw "笔记不能是空的";
  return v;
};
{
  const at = (daysAgo: number, hm: string) => {
    const d = parseYmd(dayOffset(-daysAgo));
    const [h, m] = hm.split(":").map(Number);
    d.setHours(h, m, Math.floor(Math.random() * 60));
    return d.toISOString();
  };
  const add = (daysAgo: number, hm: string, content: string, extra: Partial<NRow> = {}) => {
    const n: NRow = { id: newId(), content, pinned: false, refs: [], createdAt: at(daysAgo, hm), updatedAt: at(daysAgo, hm), ...extra };
    nt.notes.push(n);
    return n;
  };
  const a = add(80, "21:10", "#读书/摘抄 \n「真正的发现之旅不在于寻找新风景，而在于拥有新眼光。」\n——普鲁斯特");
  add(64, "09:30", "#工作/会议 周会\n- 下周一交 **需求文档**\n  - 先给组长看一眼\n- 整理 ==上线清单==\n1. 测试\n2. 发布");
  const c = add(41, "23:02", "#想法 每天花五分钟回看今天记下的东西，比记更多东西有用。");
  add(30, "19:40", "#生活 周末去看了两套租房的公寓，中介说押一付三，月租 4500，离地铁十分钟。");
  add(40, "08:15", "#想法 关于 C++ 和 Rust 的一点 ++随想++：工具只是工具。", { refs: [c.id] });
  add(33, "12:40", "#读书/书单 想读：《置身事内》《枪炮、病菌与钢铁》 https://book.douban.com/");
  add(20, "19:05", "#生活/新加坡 周末去植物园，雨后很凉快。");
  add(12, "22:30", "#读书/摘抄 \n" + Array.from({ length: 14 }, (_, i) => `第 ${i + 1} 段：很长的摘抄，用来看折叠效果。这一段写得长一点，让卡片超过折叠的高度。`).join("\n"), { refs: [a.id] });
  add(3, "10:00", "#想法 #工作 把「念念不忘」当收件箱：想到就记，周末再整理。", { pinned: true });
  const park = add(21, "11:20", "#生活/新加坡 植物园拍的几张，雨后的颜色特别好。");
  aSet("note", park.id, [aAdd("植物园-1.jpg", 2_400_000).id, aAdd("植物园-2.jpg", 1_900_000).id, aAdd("路线图.pdf", 380_000).id]);
  add(1, "16:20", "随手记一句，没有标签。");
  // 那年今日: last year's and the year before's today
  const yearsAgo = (n: number, hm: string) => {
    const d = parseYmd(dayOffset(0));
    d.setFullYear(d.getFullYear() - n);
    const [h, m] = hm.split(":").map(Number);
    d.setHours(h, m, 0);
    return d.toISOString();
  };
  for (const [n, hm, content] of [[1, "19:20", "#生活 第一次自己做了红烧肉，比想象中简单。"], [1, "22:40", "#想法 慢一点也没关系，记下来就好。"], [2, "21:10", "#读书/摘抄 读完了《置身事内》第一章。"]] as const) {
    nt.notes.push({ id: newId(), content, pinned: false, refs: [], createdAt: yearsAgo(n, hm), updatedAt: yearsAgo(n, hm) });
  }
  add(0, "09:05", "#生活 今天早点睡。");
}
export const noteHandlers: Record<string, (a: Args) => unknown> = {
  notes_list: (a) => {
    const f = (a.filter ?? {}) as { tag?: string; day?: string; q?: string; id?: number };
    const words = (f.q ?? "").toLowerCase().split(/\s+/).filter(Boolean);
    const filtered = f.tag || f.day || words.length || f.id != null;
    return nt.notes
      .filter((n) => f.id == null || n.id === f.id)
      .filter((n) => !f.tag || nTags(n.content).some((t) => nUnder(t, f.tag!.replace(/^#/, ""))))
      .filter((n) => !f.day || toYmd(new Date(n.createdAt)) === f.day)
      .filter((n) => words.every((w) => n.content.toLowerCase().includes(w)))
      .sort((x, y) => (filtered ? 0 : Number(y.pinned) - Number(x.pinned)) || y.createdAt.localeCompare(x.createdAt))
      .map(nOut);
  },
  notes_overview: () => {
    const days = new Map<string, number>();
    const under = new Map<string, Set<number>>();
    for (const n of nt.notes) {
      const d = toYmd(new Date(n.createdAt));
      days.set(d, (days.get(d) ?? 0) + 1);
      for (const t of nTags(n.content)) {
        const segs = t.split("/");
        segs.forEach((_, i) => {
          const p = segs.slice(0, i + 1).join("/");
          under.set(p, (under.get(p) ?? new Set()).add(n.id));
        });
      }
    }
    return {
      total: nt.notes.length,
      days: [...days].sort().map(([day, count]) => ({ day, count })),
      tags: [...under].sort().map(([tag, ids]) => ({ tag, count: ids.size, icon: nt.meta.get(tag)?.icon ?? null, order: nt.meta.get(tag)?.order ?? null })),
      pinned: [...nt.meta].filter(([t, m]) => m.pin !== null && !t.includes("/") && under.has(t)).sort((a, b) => a[1].pin! - b[1].pin!).map(([t]) => t),
    };
  },
  notes_tag_set: undoable("标签设置", (a) => {
    const tag = String(a.tag).replace(/^#/, "");
    if (!nt.notes.some((n) => nTags(n.content).some((t) => nUnder(t, tag)))) throw `没有笔记用到「#${tag}」`;
    const p = a.patch as { pinned?: boolean; icon?: string | null };
    if (p.pinned === true && tag.includes("/")) throw "只能置顶第一级标签";
    const m = { ...(nt.meta.get(tag) ?? { pin: null, icon: null, order: null }) };
    if (p.pinned === true && m.pin === null) m.pin = Math.max(0, ...[...nt.meta.values()].map((x) => x.pin ?? 0)) + 1;
    if (p.pinned === false) m.pin = null;
    if ("icon" in p) m.icon = p.icon?.trim() || null;
    nMetaPut(tag, m);
    return null;
  }),
  note_create: undoable("添加笔记", (a) => {
    const p = a.patch as { content?: string; pinned?: boolean; refs?: number[]; attachments?: number[] };
    const n: NRow = { id: newId(), content: nClean(p.content), pinned: !!p.pinned, refs: [...new Set(p.refs ?? [])], createdAt: now(), updatedAt: now() };
    nt.notes.push(n);
    aSet("note", n.id, p.attachments);
    links().pick(n.id, (a.patch as Args).picked as never);
    return nOut(n);
  }),
  note_update: undoable("修改笔记", (a) => {
    const n = nt.notes.find((x) => x.id === a.id);
    if (!n) throw "找不到这条笔记，可能已经被删除了";
    const p = a.patch as { content?: string; pinned?: boolean; refs?: number[]; attachments?: number[] };
    if (p.content !== undefined) Object.assign(n, { content: nClean(p.content), updatedAt: now() });
    links().pick(n.id, (a.patch as Args).picked as never);
    aSet("note", n.id, p.attachments);
    if (p.refs) {
      if (p.refs.includes(n.id)) throw "笔记不能引用它自己";
      n.refs = [...new Set(p.refs)];
    }
    if (p.pinned !== undefined) n.pinned = p.pinned;
    return nOut(n);
  }),
  note_delete: undoable("删除笔记", (a) => {
    nt.notes = nt.notes.filter((x) => x.id !== a.id);
    for (const n of nt.notes) n.refs = n.refs.filter((r) => r !== a.id);
    delete aLinks[`note:${a.id}`];
    for (const t of tTasks) if (t.fromNote === a.id) t.fromNote = null;
    return null;
  }),
  notes_tag_rename: undoable("标签改名", (a) => nRename(String(a.from), String(a.to))),
  notes_tag_place: undoable("移动标签", (a) => {
    const tag = String(a.tag).replace(/^#/, "");
    const parent = a.parent ? String(a.parent).replace(/^#/, "") : null;
    if (parent && nUnder(parent, tag)) throw "不能移到它自己下面";
    const to = (parent ? `${parent}/` : "") + tag.split("/").pop();
    const moved = to === tag ? 0 : nRename(tag, to);
    let place = 0;
    for (const t of new Set((a.order as string[]).map((x) => x.replace(/^#/, "")))) {
      if ((t.includes("/") ? t.slice(0, t.lastIndexOf("/")) : null) !== parent) throw `「#${t}」不在同一层`;
      nMetaPut(t, { ...(nt.meta.get(t) ?? { pin: null, icon: null, order: null }), order: ++place });
    }
    return moved;
  }),
  notes_tag_pins: undoable("置顶标签排序", (a) => {
    (a.order as string[]).forEach((t, i) => {
      const m = nt.meta.get(t);
      if (m) m.pin = i + 1;
    });
    return null;
  }),
  notes_tag_delete: undoable("删除标签", (a) => {
    const tag = String(a.tag).replace(/^#/, "");
    const hit = nt.notes.filter((n) => nTags(n.content).some((t) => nUnder(t, tag)));
    if (!hit.length) throw `没有笔记用到「#${tag}」`;
    let kept = 0;
    if (a.notes) {
      const gone = new Set(hit.map((n) => n.id));
      nt.notes = nt.notes.filter((n) => !gone.has(n.id));
      for (const n of nt.notes) n.refs = n.refs.filter((r) => !gone.has(r));
    } else {
      for (const n of hit) {
        const next = n.content
          .split("\n")
          .flatMap((l) => {
            const spans = tagSpans(l).filter((t) => nUnder(t.value, tag));
            if (!spans.length) return [l];
            let out = "";
            let last = 0;
            for (const t of spans) {
              let end = t.end;
              while (l[end] && !/\s/.test(l[end])) end++;
              let start = t.start;
              if (/\s/.test(l[end] ?? "")) end++;
              else if (start > last && /\s/.test(l[start - 1])) start--;
              out += l.slice(last, start);
              last = end;
            }
            out = (out + l.slice(last)).trimEnd();
            return /^\s*(?:[-*]|\d+[.)])?\s*$/.test(out) ? [] : [out];
          })
          .join("\n")
          .trim();
        if (next) Object.assign(n, { content: next, updatedAt: now() });
        else kept++;
      }
    }
    const used = new Set(nt.notes.flatMap((n) => nTags(n.content).flatMap((t) => t.split("/").map((_, i, a) => a.slice(0, i + 1).join("/")))));
    for (const t of [...nt.meta.keys()]) if (nUnder(t, tag) && !used.has(t)) nt.meta.delete(t);
    return [hit.length - kept, kept];
  }),
};

function nMetaPut(tag: string, m: NMeta) {
  if (m.pin === null && m.icon === null && m.order === null) nt.meta.delete(tag);
  else nt.meta.set(tag, m);
}

function nRename(fromRaw: string, toRaw: string): number {
    const from = fromRaw.replace(/^#/, "");
    const to = toRaw.trim().replace(/^#/, "").replace(/\/+$/, "");
    if (!to) throw "标签不能为空";
    if (/[\s#]/.test(to)) throw "标签里不能有空格或 #";
    if (to === from) return 0;
    if (nUnder(to, from)) throw "不能改成它自己下面的标签";
    let k = 0;
    for (const n of nt.notes) {
      if (!nTags(n.content).some((t) => nUnder(t, from))) continue;
      n.content = n.content
        .split("\n")
        .map((l) => {
          let out = "";
          let last = 0;
          for (const t of tagSpans(l)) {
            if (!nUnder(t.value, from)) continue;
            out += l.slice(last, t.start + 1) + to + t.value.slice(from.length);
            last = t.end;
          }
          return out + l.slice(last);
        })
        .join("\n");
      k++;
    }
    if (!k) throw `没有笔记用到「#${from}」`;
    const parentOf = (t: string) => (t.includes("/") ? t.slice(0, t.lastIndexOf("/")) : null);
    for (const [t, m] of [...nt.meta]) {
      if (!nUnder(t, from)) continue;
      nt.meta.delete(t);
      const target = to + t.slice(from.length);
      const old = nt.meta.get(target);
      const order = old?.order ?? (t === from && parentOf(from) !== parentOf(to) ? null : m.order);
      nMetaPut(target, { pin: target.includes("/") ? null : (old?.pin ?? m.pin), icon: old?.icon ?? m.icon, order });
    }
    return k;
}

/** mockIpc.ts: undo snapshots put this back. */
export function setNotes(s: typeof nt) {
  nt = s;
}

// 柚子链接 over the mock's notes, articles and 书影游 (linksMock.ts)
let linkLayer: ReturnType<typeof linkHandlers> | null = null;
export function links() {
  linkLayer ??= linkHandlers({
    notes: () => nt.notes,
    articles: () => ar.rows,
    works: (m) => (colls[m]?.rows() ?? []) as never,
    platform: (id) => kinds.find((k) => k.id === id)?.name ?? null,
  });
  return linkLayer;
}
