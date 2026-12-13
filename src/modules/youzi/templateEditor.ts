// 提示词模板's editing, one for its two editors (手册 → 提示词模板, the 速记小窗's 提示词): the draft (name, category, body;
// saved when a field is left, a category picked, or on switching / closing: shared/autosave.ts), 置顶, 新增, 删除. Every
// save is one undoable step in Rust. `changed`: after each change (the list read again; the 小窗 tells the main window).
import { useAutosave } from "@/shared/autosave";
import { youziApi, type Template } from "./api";

type On = { changed: () => unknown; error: (e: unknown) => void };

export function useTemplateEditor(t: Template, on: On) {
  const { value, setValue, flush } = useAutosave({ title: t.title, category: t.category, body: t.body }, async (v) => {
    try {
      await youziApi.templateSave(t.id, v);
    } catch (e) {
      on.error(e);
      throw e; // not saved: the next flush tries again
    }
    on.changed();
  });
  return {
    ...value,
    setTitle: (title: string) => setValue({ ...value, title }),
    setCategory: (category: string) => setValue({ ...value, category }),
    setBody: (body: string) => setValue({ ...value, body }),
    /** A category picked from the list: saved at once. */
    pickCategory: (category: string) => {
      setValue({ ...value, category });
      void flush({ ...value, category });
    },
    flush: () => void flush(),
    pin: (pinned: boolean) =>
      void youziApi.templatePin(t.id, pinned).then(
        () => on.changed(),
        (e) => on.error(e),
      ),
  };
}

/** 新增 (in the category of the one open) and 删除 (`gone`: before the list is read again, so the editor isn't left on it). */
export function useTemplateActions(on: { changed: () => Promise<unknown> | unknown; error: (e: unknown) => void }) {
  const create = async (category: string): Promise<number | null> => {
    try {
      const id = await youziApi.templateSave(null, { title: "新模板", category, body: "" });
      await on.changed();
      return id;
    } catch (e) {
      on.error(e);
      return null;
    }
  };
  const remove = async (id: number, gone: () => void) => {
    try {
      await youziApi.templateDelete(id);
      gone();
      await on.changed();
    } catch (e) {
      on.error(e);
    }
  };
  return { create, remove };
}
