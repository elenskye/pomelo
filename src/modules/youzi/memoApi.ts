// 柚子's 记忆本 (Rust memory.rs).
import { invoke } from "@tauri-apps/api/core";
import { useQuery } from "@tanstack/react-query";

/** 记忆本 (Rust memory.rs): groups are mine; a memo is one thing, pinned (常驻) or archive (档案). */
export type MemoGroup = { id: number; name: string; position: number };
export type MemoLayer = "pinned" | "archive";
export type Memo = { id: number; groupId: number; group: string; content: string; layer: MemoLayer; createdAt: string; updatedAt: string; lastUsed: string | null };
export type MemoHistory = { id: number; memoId: number; action: "add" | "edit" | "merge" | "archive" | "pin" | "group" | "delete"; before: string | null; after: string | null; by: "youzi" | "me" | "tidy"; messageId: number | null; tidyId: number | null; createdAt: string };
type MemoBook = { groups: MemoGroup[]; memos: Memo[]; pinnedMax: number; tidyAsked: boolean };
export const MEMO_MAX = 80;

export const memoApi = {
  memoBook: () => invoke<MemoBook>("youzi_memo_book"),
  /** id null: a new pinned memo in the group; returns its id. */
  memoSave: (id: number | null, groupId: number, content: string) => invoke<number>("youzi_memo_save", { id, groupId, content }),
  memoLayer: (id: number, layer: MemoLayer) => invoke<void>("youzi_memo_layer", { id, layer }),
  memoDelete: (id: number) => invoke<void>("youzi_memo_delete", { id }),
  /** Newest first. */
  memoHistory: (id: number) => invoke<MemoHistory[]>("youzi_memo_history", { id }),
  memoGroupAdd: (name: string) => invoke<number>("youzi_memo_group_add", { name }),
  memoGroupRename: (id: number, name: string) => invoke<void>("youzi_memo_group_rename", { id, name }),
  memoGroupDelete: (id: number) => invoke<void>("youzi_memo_group_delete", { id }),
  memoGroupOrder: (ids: number[]) => invoke<void>("youzi_memo_group_order", { ids }),
  /** 整理 now, in the background (a line in the main conversation when done). */
  memoTidy: () => invoke<void>("youzi_memo_tidy"),
  memoExport: (path: string) => invoke<void>("youzi_memo_export", { path }),
};

export const MEMO_KEY = ["youzi", "memo"];
export const useMemoBook = () => useQuery({ queryKey: MEMO_KEY, queryFn: memoApi.memoBook, refetchOnMount: "always" });
