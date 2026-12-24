// 柚子's 知识库 (Rust knowledge.rs): libraries, their sources and how their index stands; a cited PDF page; a conversation's 知识库.
import { invoke } from "@tauri-apps/api/core";

type KbFailed = { path: string; error: string };
/** A folder or saved web page of a library, and how its index stands. */
export type KbSource = {
  id: number;
  libraryId: number;
  /** file: a stored copy in the Inbox. */
  kind: "folder" | "web" | "file";
  name: string;
  path: string | null;
  url: string | null;
  artifactId: number | null;
  deleted: boolean;
  cloud: boolean;
  files: number;
  images: number;
  /** PDFs without text of their own yet (scans): by name only until recognized. */
  scans: number;
  /** Of both, those no words were found in. */
  blank: number;
  /** Files queued for 本机识别; the one being recognized now (`page` of `total` done), Vision loading, 停下. */
  waiting: number;
  recognizing: { path: string; page: number; total: number } | null;
  preparing: boolean;
  paused: boolean;
  ready: number;
  pending: number;
  failed: KbFailed[];
  building: boolean;
  missing: boolean;
  truncated: boolean;
};
export type KbLibrary = { id: number; name: string; inbox: boolean; sources: KbSource[] };
type KbOverview = { libraries: KbLibrary[]; error: string | null };

export const knowledgeApi = {
  // ---- 知识库 (knowledge.rs) ----
  kbOverview: () => invoke<KbOverview>("youzi_kb_overview"),
  kbLibraryCreate: (name: string) => invoke<number>("youzi_kb_library_create", { name }),
  kbLibraryRename: (id: number, name: string) => invoke<void>("youzi_kb_library_rename", { id, name }),
  kbLibraryDelete: (id: number) => invoke<void>("youzi_kb_library_delete", { id }),
  kbLibrariesReorder: (ids: number[]) => invoke<void>("youzi_kb_libraries_reorder", { ids }),
  kbFolderAdd: (libraryId: number, path: string) => invoke<number>("youzi_kb_folder_add", { libraryId, path }),
  /** After importWeb saved the page. */
  kbWebAdd: (libraryId: number, artifactId: number) => invoke<number>("youzi_kb_web_add", { libraryId, artifactId }),
  /** An attachment (stored copy) into the Inbox. */
  kbFileAdd: (artifactId: number) => invoke<number>("youzi_kb_file_add", { artifactId }),
  /** A copy in the Inbox: its own name ("" = its file's). */
  kbSourceRename: (id: number, name: string) => invoke<void>("youzi_kb_source_rename", { id, name }),
  kbSourceRemove: (id: number) => invoke<void>("youzi_kb_source_remove", { id }),
  kbSourceCloud: (id: number, on: boolean) => invoke<void>("youzi_kb_source_cloud", { id, on }),
  kbSourceRebuild: (id: number) => invoke<void>("youzi_kb_source_rebuild", { id }),
  kbScansPause: (id: number) => invoke<void>("youzi_kb_scans_pause", { id }),
  kbScansResume: (id: number) => invoke<void>("youzi_kb_scans_resume", { id }),
  kbScan: () => invoke<void>("youzi_kb_scan"),
  /** A folder's file (path "" = the folder), or a web page in the browser. */
  kbOpen: (sourceId: number, path: string) => invoke<void>("youzi_kb_open", { sourceId, path }),
  /** A cited PDF page drawn, its boxes as fractions of the image (left, top, width, height). */
  pdfPage: (s: { artifactId: number | null; kbSource?: number | null; kbPath?: string | null; pdfPage: number; pdfRects?: [number, number, number, number][] | null }) =>
    invoke<{ image: string; boxes: [number, number, number, number][]; label: string | null }>("youzi_pdf_page", { artifactId: s.artifactId, kbSource: s.kbSource ?? null, kbPath: s.kbPath ?? null, page: s.pdfPage, rects: s.pdfRects ?? null }),
  conversationKb: (sessionId: number) => invoke<{ on: boolean; libraries: number[] }>("youzi_conversation_kb", { sessionId }),
  conversationKnowledge: (sessionId: number, on: boolean) => invoke<void>("youzi_conversation_knowledge", { sessionId, on }),
  /** [] = follow the project (or all); choosing also turns the switch on. */
  conversationLibraries: (sessionId: number, libraryIds: number[]) => invoke<void>("youzi_conversation_libraries", { sessionId, libraryIds }),
};
