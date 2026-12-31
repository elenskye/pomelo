// Typed wrappers for Rust note_* commands (src-tauri/src/modules/notes.rs) + React Query hooks.
// Tags are parsed from the text by Rust (the renderer mirrors the rule in ./NoteBody.tsx).
import { invoke } from "@tauri-apps/api/core";
import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { FileInfo } from "@/shared/attachments/api";
import { errorText, useToast } from "@/shared/feedback";
import { LINKS_KEY, picksDone, picksIn, picksOf, type Backlink } from "@/shared/links/links";

export type Brief = { id: number; createdAt: string; excerpt: string };
export type Note = {
  id: number;
  content: string;
  pinned: boolean;
  createdAt: string;
  updatedAt: string;
  tags: string[];
  refs: Brief[];
  backrefs: Brief[];
  /** 柚子链接: articles and notes linking here (or setting it in), notes quoting it; newest first (links.rs). */
  linked: Backlink[];
  attachments: FileInfo[];
  /** Tasks made from it (转成待办), oldest first. */
  tasks: NoteTask[];
};
export type NoteTask = { id: number; title: string; done: boolean; groupId: number; goalId: number | null };
export type NoteFilter = { tag?: string; day?: string; q?: string; id?: number };
type NotePatch = { content?: string; pinned?: boolean; refs?: number[]; attachments?: number[] };
/** icon: emoji shown instead of 「#」; order: place among its siblings once dragged (null: after those, by pinyin). */
export type TagCount = { tag: string; count: number; icon: string | null; order: number | null };
/** pinned: tags in use that are pinned, in pin order. */
type Overview = { total: number; days: { day: string; count: number }[]; tags: TagCount[]; pinned: string[] };

/** A text saved with what its links were picked for (links.ts `picked`). */
async function withPicks<T>(from: number | null, patch: NotePatch, save: (patch: NotePatch & { picked?: ReturnType<typeof picksIn> }) => Promise<T>): Promise<T> {
  if (patch.content === undefined) return save(patch);
  const picked = picksIn(from, patch.content), all = picksOf(from);
  const out = await save(picked.length ? { ...patch, picked } : patch);
  picksDone(from, all);
  return out;
}

const api = {
  list: (filter: NoteFilter) => invoke<Note[]>("notes_list", { filter }),
  /** 意思相近 for the search box (search/query.rs): by meaning, within the other filters. */
  similar: (filter: NoteFilter) => invoke<Note[]>("search_notes_similar", { filter }),
  overview: () => invoke<Overview>("notes_overview"),
  create: (patch: NotePatch) => withPicks(null, patch, (patch) => invoke<Note>("note_create", { patch })),
  update: (v: { id: number; patch: NotePatch }) => withPicks(v.id, v.patch, (patch) => invoke<Note>("note_update", { id: v.id, patch })),
  remove: (id: number) => invoke<void>("note_delete", { id }),
  renameTag: (v: { from: string; to: string }) => invoke<number>("notes_tag_rename", v),
  setTag: (v: { tag: string; patch: { pinned?: boolean; icon?: string | null } }) => invoke<void>("notes_tag_set", v),
  /** Under `parent` (null = first level; a new parent rewrites the notes), then `order` = its children's order. */
  placeTag: (v: { tag: string; parent: string | null; order: string[] }) => invoke<number>("notes_tag_place", v),
  orderPins: (v: { order: string[] }) => invoke<void>("notes_tag_pins", v),
  /** → [notes changed or deleted, notes that were only the tag (left as they were)]. */
  deleteTag: (v: { tag: string; notes: boolean }) => invoke<[number, number]>("notes_tag_delete", v),
};

export const NOTES_KEY = ["notes"];
export const useNotes = (filter: NoteFilter) =>
  useQuery({ queryKey: [...NOTES_KEY, "list", filter], queryFn: () => api.list(filter), placeholderData: keepPreviousData });
/** 意思相近 below the word results (only while searching). */
export const useSimilarNotes = (filter: NoteFilter, enabled: boolean) =>
  useQuery({ queryKey: [...NOTES_KEY, "similar", filter], queryFn: () => api.similar(filter), enabled, retry: false, staleTime: 30_000 });
export const useOverview = () => useQuery({ queryKey: [...NOTES_KEY, "overview"], queryFn: api.overview });

export function useNoteMutations() {
  const qc = useQueryClient();
  const toast = useToast();
  const onSuccess = () => {
    void qc.invalidateQueries({ queryKey: NOTES_KEY });
    void qc.invalidateQueries({ queryKey: LINKS_KEY });
  };
  const onError = (e: unknown) => toast(errorText(e), "error");
  return {
    create: useMutation({ mutationFn: api.create, onSuccess }),
    // the edited card closes its editor once the list has the saved text (a re-edit right after never starts from the old one)
    update: useMutation({ mutationFn: api.update, onSuccess: () => (onSuccess(), qc.invalidateQueries({ queryKey: [...NOTES_KEY, "list"] })) }),
    remove: useMutation({ mutationFn: api.remove, onSuccess, onError }),
    renameTag: useMutation({ mutationFn: api.renameTag, onSuccess }),
    setTag: useMutation({ mutationFn: api.setTag, onSuccess, onError }),
    placeTag: useMutation({ mutationFn: api.placeTag, onSuccess, onError }),
    orderPins: useMutation({ mutationFn: api.orderPins, onSuccess, onError }),
    deleteTag: useMutation({ mutationFn: api.deleteTag, onSuccess }),
  };
}
