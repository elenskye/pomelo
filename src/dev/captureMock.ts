// 速记小窗 (capture.rs): the draft in settings; saving goes through the notes / 一步一步 handlers
import { settings, type Args } from "./mockCore";
import { handlers } from "./mockIpc";
import { toYmd } from "@/shared/dates";
import { youziHandlers } from "./youziMock";
import { aFiles, type AFile } from "./attachmentsMock";
import { pTemp } from "./youziTalkMock";
type CapDraft = { tab: string; note: string; todo: string; due: string | null; group: number | null; ask: string };
const capDraft = (): CapDraft => ({ tab: "", note: "", todo: "", due: null, group: null, ask: "", ...((settings.get("capture.draft") as Partial<CapDraft>) ?? {}) });
const capFiles = () => ((settings.get("capture.files") as number[]) ?? []).map((id) => aFiles.get(id)?.info).filter((x): x is AFile => !!x);
const capClear = (p: Partial<CapDraft>) => settings.set("capture.draft", { ...capDraft(), ...p });
export const captureHandlers: Record<string, (a: Args) => unknown> = {
  capture_load: () => {
    const ov = handlers.notes_overview({}) as { tags: { tag: string }[] };
    return {
      draft: capDraft(),
      files: capFiles(),
      pinned: settings.get("capture.pin") === true,
      today: toYmd(new Date()),
      tags: ov.tags.map((x) => x.tag),
      groups: (handlers.todo_groups({}) as { id: number; name: string }[]).map((g) => ({ id: g.id, name: g.name })),
      hidden: (settings.get("ui.module_hidden") as string[]) ?? [],
    };
  },
  capture_draft: (a) => void settings.set("capture.draft", a.draft),
  capture_files: (a) => {
    const ids = [...new Set(a.ids as number[])];
    for (const id of ids) if (!aFiles.has(id)) throw "找不到这个附件";
    settings.set("capture.files", ids);
    return capFiles();
  },
  capture_pin: (a) => void settings.set("capture.pin", a.on),
  capture_note: (a) => {
    handlers.note_create({ patch: { content: a.content, picked: a.picked, attachments: settings.get("capture.files") ?? [] } });
    settings.set("capture.files", []);
    capClear({ note: "" });
    return null;
  },
  // capture.rs save_markdown: the file's name; nothing kept, the draft stays
  capture_save_markdown: (a) => {
    if (!String(a.markdown).trim()) throw "先写点什么";
    const name = String(a.path).split("/").pop()!;
    return name.toLowerCase().endsWith(".md") ? name : `${name}.md`;
  },
  capture_todo: (a) => {
    const due = (a.due as string | null) ?? toYmd(new Date());
    handlers.todo_task_create({ patch: { groupId: a.group, title: a.title, dueDate: due } });
    capClear({ todo: "", due: null, group: a.group as number });
    return null;
  },
  capture_undo: () => handlers.undo_last({}),
  capture_chat: () => ({ id: pTemp("capture") }),
  capture_chat_clear: () => youziHandlers.youzi_temp_clear({ slot: "capture" }),
  capture_chat_keep: () => void console.info("[mock] 存成子对话，在主窗口打开:", youziHandlers.youzi_temp_keep({ slot: "capture" })),
  capture_fit: (a) => void console.info("[mock] 速记小窗", a.chat ? "变高（对话）" : "回到原来的高度"),
  capture_open: (a) => void console.info("[mock] 在主窗口打开", a.path, JSON.stringify(a.hit)),
  capture_hide: (a) => void console.info("[mock] 速记小窗收起", a.refocus ? "（回到原来的 App）" : ""),
  app_menu_index: (a) => void console.info("[mock] 菜单 ⌘1–⌘9:", (a.names as string[]).join(" · ")),
};
