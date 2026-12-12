// 芝麻开门 (vault): no crypto here — a known test master password and plain rows. URL:
// `&vault=new|open` picks the start (default locked), `&touch=fail|none` how Touch ID behaves.
import { newId, now, type Args, undoable, reorderPart } from "./mockCore";
import { initArticles, ar } from "./articlesMock";
import { youziArticlesMock } from "./youziArticlesMock";
import { aAdd, aOf, aSet } from "./attachmentsMock";
export type VRow = { id: number; name: string; link: string | null; username: string | null; account: string | null; password: string | null; note: string | null; categoryId: number | null; archived: boolean; createdAt: string; updatedAt: string; sortOrder: number };
export type VCat = { id: number; name: string; sortOrder: number };
const vParams = new URLSearchParams(location.search);
export const vt = {
  master: vParams.get("vault") === "new" ? null : ("mock-master-1" as string | null),
  open: vParams.get("vault") === "open",
  failed: false,
  touch: vParams.get("touch") !== "none",
  items: [] as VRow[],
  cats: [] as VCat[],
};
{
  const cat = (name: string) => {
    vt.cats.push({ id: newId(), name, sortOrder: vt.cats.length + 1 });
    return vt.cats[vt.cats.length - 1].id;
  };
  const [work, life] = [cat("工作"), cat("生活")];
  const add = (p: Partial<VRow>) =>
    vt.items.push({ id: newId(), name: "", link: null, username: null, account: null, password: null, note: null, categoryId: null, archived: false, createdAt: now(), updatedAt: now(), sortOrder: 0, ...p });
  add({ name: "GitHub", link: "https://github.com/login", username: "pomelo-dev", account: "me@example.com", password: "kfwmqa-Pzhtdv-xr4ena", categoryId: work });
  add({ name: "网易云音乐", link: "music.163.com", account: "138 0000 0000", password: "示例密码 123", categoryId: life });
  add({ name: "学校 VPN", username: "e1234567", password: "abc", note: "每学期要改一次", categoryId: work, archived: true });
  add({ name: "Wi-Fi 家里", password: "home-wifi-2026" });
}
export const vStatus = () =>
  vt.master === null
    ? { state: "new", touch: false, reason: null }
    : vt.open
      ? { state: "open", touch: false, reason: null }
      : { state: "locked", touch: vt.touch && !vt.failed, reason: !vt.touch ? "none" : vt.failed ? "failed" : null };
const vOpen = () => {
  if (!vt.open) throw "芝麻开门已经锁上了";
};
// 见字如面 (articlesMock.ts): its files are the attachments here, its locked ones open with the vault
initArticles({ aAdd, aOf, aSet, vaultOpen: () => vt.open });
youziArticlesMock.article = (id) => {
  const r = ar.rows.find((x) => x.id === id);
  return r && { locked: r.locked, trashed: !!r.trashedAt };
};
const vFields = (f: Partial<VRow>) => {
  const t = (s: unknown) => (typeof s === "string" && s.trim() ? s.trim() : null);
  if (!String(f.name ?? "").trim()) throw "名称不能为空";
  return { name: String(f.name).trim(), link: t(f.link), username: t(f.username), account: t(f.account), password: f.password || null, note: t(f.note) };
};
const vCat = (id: unknown) => {
  if (id == null) return null;
  if (!vt.cats.some((c) => c.id === id)) throw "找不到这个分类，可能已经被删除了";
  return id as number;
};
const vCatName = (name: unknown, except: number | null) => {
  const n = String(name ?? "").trim();
  if (!n) throw "分类名称不能为空";
  if ([...n].length > 20) throw "分类名称太长了（最多 20 个字）";
  if (vt.cats.some((c) => c.name === n && c.id !== except)) throw `已经有「${n}」这个分类了`;
  return n;
};
export const vaultHandlers: Record<string, (a: Args) => unknown> = {
  vault_status: vStatus,
  vault_setup: (a) => {
    if (vt.master !== null) throw "已经设置过主密码了";
    if (String(a.password).length < 8) throw "主密码至少要 8 个字符";
    vt.master = String(a.password);
    vt.open = true;
    return vStatus();
  },
  vault_unlock: (a) => {
    if (a.password !== vt.master) throw "主密码不对";
    Object.assign(vt, { open: true, failed: false });
    return vStatus();
  },
  vault_unlock_touch: async () => {
    await new Promise((r) => setTimeout(r, 600)); // the system prompt
    if (vParams.get("touch") === "fail") {
      vt.failed = true;
      throw "Touch ID 没有通过，请输入主密码";
    }
    vt.open = true;
    return vStatus();
  },
  vault_lock: () => void (vt.open = false),
  vault_touch: () => vt.open,
  vault_change_password: (a) => {
    if (a.old !== vt.master) throw "原来的主密码不对";
    if (String(a.new).length < 8) throw "主密码至少要 8 个字符";
    if (a.old === a.new) throw "新主密码和原来的一样";
    Object.assign(vt, { master: String(a.new), open: true, failed: false });
    return vStatus();
  },
  vault_list: () => {
    vOpen();
    return [...vt.items].sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id).map(({ password, note, createdAt: _c, ...r }) => ({ ...r, hasPassword: !!password, hasNote: !!note }));
  },
  vault_get: (a) => {
    vOpen();
    const r = vt.items.find((x) => x.id === a.id);
    if (!r) throw "找不到这条密码，可能已经被删除了";
    return { ...r };
  },
  vault_create: undoable("添加密码", (a) => {
    vOpen();
    const top = Math.max(0, ...vt.items.map((x) => x.sortOrder));
    const r: VRow = { id: newId(), ...vFields(a.fields as Partial<VRow>), categoryId: vCat(a.category), archived: false, createdAt: now(), updatedAt: now(), sortOrder: top > 0 ? top + 1 : 0 };
    vt.items.push(r);
    return r;
  }),
  vault_update: undoable("修改密码", (a) => {
    vOpen();
    const r = vt.items.find((x) => x.id === a.id)!;
    Object.assign(r, vFields(a.fields as Partial<VRow>), { categoryId: vCat(a.category), updatedAt: now() });
    return r;
  }),
  vault_archive: (a) =>
    undoable(a.archived ? "归档密码" : "取消归档", () => {
      vOpen();
      const r = vt.items.find((x) => x.id === a.id);
      if (!r) throw "找不到这条密码，可能已经被删除了";
      r.archived = !!a.archived;
      return null;
    })(a),
  vault_categories: () => {
    vOpen();
    return [...vt.cats].sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
  },
  vault_category_create: undoable("新建分类", (a) => {
    vOpen();
    const c: VCat = { id: newId(), name: vCatName(a.name, null), sortOrder: Math.max(0, ...vt.cats.map((c) => c.sortOrder)) + 1 };
    vt.cats.push(c);
    return c;
  }),
  vault_category_rename: undoable("分类改名", (a) => {
    vOpen();
    const c = vt.cats.find((x) => x.id === a.id);
    if (!c) throw "找不到这个分类，可能已经被删除了";
    c.name = vCatName(a.name, c.id);
    return c;
  }),
  vault_category_delete: undoable("删除分类", (a) => {
    vOpen();
    vt.cats = vt.cats.filter((c) => c.id !== a.id);
    vt.items.forEach((r) => r.categoryId === a.id && (r.categoryId = null));
    return null;
  }),
  vault_category_reorder: undoable("分类排序", (a) => {
    vOpen();
    reorderPart(vt.cats, a.ids as number[]);
    return null;
  }),
  vault_reorder: undoable("排序", (a) => {
    vOpen();
    const ids = a.ids as number[];
    if (!vt.items.some((x) => x.sortOrder > 0) && ids.length !== vt.items.length) throw "列表已经变了，请刷新后再拖";
    reorderPart([...vt.items].sort((x, y) => x.sortOrder - y.sortOrder || x.id - y.id), ids);
    return null;
  }),
  vault_delete: undoable("删除密码", (a) => {
    vOpen();
    vt.items = vt.items.filter((x) => x.id !== a.id);
    return null;
  }),
  vault_copy: (a) => {
    vOpen();
    const r = vt.items.find((x) => x.id === a.id)!;
    (window as unknown as { __mockClipboard: unknown }).__mockClipboard = r[a.field as "password"];
    return null;
  },
  vault_generate: () => "kfwmqa-Pzhtdv-xr4ena",
};
