// 附件 (attachments) in the browser mock: copies kept in memory; images get a drawn preview (or the pasted bytes as a blob URL).
import { newId, type Args } from "./mockCore";
export type AFile = { id: number; name: string; kind: "image" | "file"; bytes: number; missing: boolean };
export const aFiles = new Map<number, { info: AFile; src: string }>();
/** "note:12" → file ids, in order (part of the undo snapshot, like the records). */
export let aLinks: Record<string, number[]> = {};
const IMAGE_EXT = /\.(png|jpe?g|gif|webp|heic|heif|tiff?|bmp|avif)$/i;
const aPreview = (name: string, hue: number) =>
  "data:image/svg+xml;utf8," +
  encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" width="480" height="320"><rect width="480" height="320" fill="hsl(${hue} 45% 82%)"/><circle cx="380" cy="80" r="40" fill="hsl(${hue} 50% 92%)"/><path d="M0 320 L150 170 L260 260 L340 200 L480 320 Z" fill="hsl(${hue} 35% 62%)"/><text x="24" y="44" font-size="22" font-family="sans-serif" fill="hsl(${hue} 30% 30%)">${name.replace(/[<&]/g, "")}</text></svg>`,
  );
export const aAdd = (name: string, bytes: number, src?: string): AFile => {
  const kind = IMAGE_EXT.test(name) ? "image" : "file";
  const info: AFile = { id: newId(), name, kind, bytes, missing: false };
  aFiles.set(info.id, { info, src: src ?? (kind === "image" ? aPreview(name, (info.id * 47) % 360) : "") });
  return info;
};
export const aOf = (owner: string, id: number) => (aLinks[`${owner}:${id}`] ?? []).map((f) => aFiles.get(f)?.info).filter((x): x is AFile => !!x);
export const aSet = (owner: string, id: number, ids: number[] | undefined) => {
  if (ids === undefined) return;
  for (const f of ids) if (!aFiles.has(f)) throw "找不到这个附件";
  if (ids.length) aLinks[`${owner}:${id}`] = [...new Set(ids)];
  else delete aLinks[`${owner}:${id}`];
};
(window as unknown as { __pomeloFileSrc: (id: number) => string }).__pomeloFileSrc = (id) => aFiles.get(id)?.src ?? "";
const aUsed = () => new Set(Object.values(aLinks).flat());
export const attachmentHandlers: Record<string, (a: Args) => unknown> = {
  attachments_add_paths: (a) => (a.paths as string[]).map((p) => aAdd(p.split("/").pop() || "附件", 120_000 + p.length * 1000)),
  attachments_add_bytes: (a) => {
    const bytes = a as unknown as Uint8Array;
    const head = Array.from(bytes.slice(0, 4));
    const png = head[0] === 0x89 && head[1] === 0x50;
    const jpg = head[0] === 0xff && head[1] === 0xd8;
    const gif = head[0] === 0x47 && head[1] === 0x49;
    const name = png ? "粘贴的图片.png" : jpg ? "粘贴的图片.jpg" : gif ? "粘贴的图片.gif" : "附件";
    return aAdd(name, bytes.length, png || jpg || gif ? URL.createObjectURL(new Blob([new Uint8Array(bytes)])) : "");
  },
  attachments_of: (a) => aOf(String(a.owner), Number(a.record)),
  attachment_open: () => null,
  attachments_usage: () => {
    const used = aUsed();
    const all = [...aFiles.values()].map((x) => x.info).filter((x) => !x.missing);
    const unused = all.filter((x) => !used.has(x.id));
    return { files: all.length, bytes: all.reduce((n, x) => n + x.bytes, 0), unused: unused.length, unusedBytes: unused.reduce((n, x) => n + x.bytes, 0), dir: "/mock/Pomelo OS Dev/attachments" };
  },
  attachments_clean: () => {
    const used = aUsed();
    // to the Trash: the row stays as a file not on this Mac (attachments.rs)
    const gone = [...aFiles.values()].filter((x) => !x.info.missing && !used.has(x.info.id));
    gone.forEach((x) => ((x.info.missing = true), (x.info.bytes = 0)));
    return gone.length;
  },
};

/** mockIpc.ts: undo snapshots put this back. */
export function setALinks(s: typeof aLinks) {
  aLinks = s;
}
