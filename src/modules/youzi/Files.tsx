// Attachments on the page: chips in the input, cards on questions, the attachment library. Rules live in Rust
// (files.rs); copies are opened in their default app. (2.0 P3: projects and their files are gone.)
import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Plus, X } from "@/shared/icons";
import { errorText, useToast } from "@/shared/feedback";
import { Modal } from "@/shared/Modal";
import { Button, IconButton, TextInput } from "@/shared/ui";
import { showDialog } from "@/shared/dialog";
import {
  FILE_EXTENSIONS,
  LIBRARY_FILES_KEY,
  fileDetail,
  youziApi,
  type FileInfo,
  type MessageFile,
} from "./api";

const BADGE: Record<FileInfo["format"], string> = { PDF: "PDF", Markdown: "MD", 文本: "TXT", Word: "DOC", PowerPoint: "PPT", Excel: "XLS", CSV: "CSV", 图片: "图", 网页: "网" };

/** PDF / MD / TXT / DOC / PPT / XLS / CSV / 图 / 网 */
export function FileBadge(props: { format: FileInfo["format"] }) {
  const t = BADGE[props.format] ?? "TXT";
  return (
    <span aria-hidden className={`inline-flex h-5 w-8 shrink-0 items-center justify-center rounded text-[10px] font-bold ${t === "PDF" ? "bg-primary/15 text-primary" : "bg-muted text-muted-foreground"}`}>
      {t}
    </span>
  );
}

/** A file in the input (an attachment of the draft, or a project file chosen for it). */
/** `note`: said after it (an image the local model can't see). */
export function FileChip(props: { file: FileInfo; project?: boolean; note?: string | null; onOpen: () => void; onRemove: () => void }) {
  return (
    <span className={`inline-flex max-w-80 items-center gap-1.5 rounded-control py-1 pr-1 pl-1.5 text-xs ${props.project ? "bg-primary/10" : "bg-muted"}`}>
      <button type="button" onClick={props.onOpen} className="flex min-w-0 items-center gap-1.5 outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <FileBadge format={props.file.format} />
        <span className="truncate">{props.file.name}</span>
        <span className="shrink-0 text-muted-foreground">{props.note ?? fileDetail(props.file)}</span>
      </button>
      <button type="button" aria-label={`移除 ${props.file.name}`} onClick={props.onRemove} className="rounded p-0.5 text-muted-foreground hover:bg-background/60 hover:text-foreground">
        <X size={12} />
      </button>
    </span>
  );
}

/** Cards above a question: what it was sent with. */
export function MessageFiles(props: { files: MessageFile[]; onOpen: (id: number) => void }) {
  if (!props.files.length) return null;
  return (
    <div data-find-skip className="mb-1.5 flex max-w-[85%] flex-wrap justify-end gap-1.5">
      {props.files.map((f, i) => (
        <button
          key={`${f.id}-${i}`}
          type="button"
          disabled={f.deleted}
          onClick={() => props.onOpen(f.id)}
          className="flex max-w-72 items-center gap-2 rounded-card border bg-card px-2.5 py-1.5 text-left outline-none hover:bg-muted/60 focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60"
        >
          <FileBadge format={f.format} />
          <span className="flex min-w-0 flex-col">
            <span className="truncate text-sm">{f.name}</span>
            <span className="truncate text-xs text-muted-foreground">{[f.label, fileDetail(f)].filter(Boolean).join(" · ")}</span>
          </span>
        </button>
      ))}
    </div>
  );
}

/** Pick files (txt / md / pdf) and store a copy of each; errors are shown one by one. */
export function useImport() {
  const toast = useToast();
  const qc = useQueryClient();
  const importPaths = async (paths: string[]) => {
    const out: FileInfo[] = [];
    for (const p of paths) {
      try {
        out.push(await youziApi.importFile(p));
      } catch (e) {
        toast(`没能添加「${p.split("/").pop()}」：${errorText(e)}`, "error");
      }
    }
    void qc.invalidateQueries({ queryKey: LIBRARY_FILES_KEY });
    return out;
  };
  const choose = async (multiple: boolean) => {
    const picked = await openDialog({ multiple, directory: false, filters: [{ name: "文本、PDF、Word、PowerPoint、表格、图片", extensions: FILE_EXTENSIONS }] });
    const paths = picked == null ? [] : Array.isArray(picked) ? picked : [picked];
    return paths.length ? importPaths(paths) : [];
  };
  /** ⌘V: pasted images (other pasted files are left to the text box). */
  const importPasted = async (files: File[]) => {
    const out: FileInfo[] = [];
    for (const f of files) {
      try {
        const ext = f.type.split("/")[1]?.replace("jpeg", "jpg") ?? "png";
        out.push(await youziApi.importImage(f.name && f.name !== "image.png" ? f.name : `粘贴的图片.${ext}`, [...new Uint8Array(await f.arrayBuffer())]));
      } catch (e) {
        toast(`没能添加图片：${errorText(e)}`, "error");
      }
    }
    void qc.invalidateQueries({ queryKey: LIBRARY_FILES_KEY });
    return out;
  };
  return { choose, importPaths, importPasted };
}

/** 添加网页: an address; the page's article is saved and comes back as a file. */
export function WebDialog(props: { onAdded: (f: FileInfo) => void; onClose: () => void }) {
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const qc = useQueryClient();
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setBusy(true);
    try {
      const f = await youziApi.importWeb(url);
      void qc.invalidateQueries({ queryKey: LIBRARY_FILES_KEY });
      props.onAdded(f);
      props.onClose();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Modal title="添加网页" onClose={props.onClose} onSubmit={submit} error={error} submitLabel={busy ? "正在读取…" : "添加"}>
      <TextInput autoFocus aria-label="网址" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://" disabled={busy} />
    </Modal>
  );
}

export function openFile(id: number, toast: ReturnType<typeof useToast>) {
  void youziApi.openFile(id).catch((e) => toast(errorText(e), "error"));
}

/** A modal panel with a title row and a close button (not a form). */
export function Panel(props: { title: ReactNode; right?: ReactNode; onClose: () => void; children: ReactNode; width?: string }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    showDialog(ref.current);
  }, []);
  return (
    <dialog
      ref={ref}
      onCancel={(e) => {
        e.preventDefault();
        props.onClose();
      }}
      className={`m-auto flex max-h-[78vh] ${props.width ?? "w-[620px]"} max-w-[92vw] flex-col rounded-card border bg-popover p-0 text-foreground shadow-xl backdrop:bg-black/30`}
    >
      <div className="flex items-center gap-3 border-b px-5 py-3">
        <p className="min-w-0 truncate text-base font-bold">{props.title}</p>
        <div className="flex-1" />
        {props.right}
        <IconButton label="关闭" onClick={props.onClose}>
          <X size={16} />
        </IconButton>
      </div>
      {props.children}
    </dialog>
  );
}

/** 附件库: stored copies (newest first); `pick` adds one (to the draft, or to a project). */
export function AttachmentLibrary(props: { pickLabel: string; disabled?: (f: FileInfo) => boolean; onPick: (f: FileInfo) => void; onClose: () => void }) {
  const toast = useToast();
  const { choose } = useImport();
  const list = useQuery({ queryKey: LIBRARY_FILES_KEY, queryFn: youziApi.attachmentLibrary }).data ?? [];
  return (
    <Panel
      title="附件库"
      onClose={props.onClose}
      right={
        <Button onClick={() => void choose(true).then((fs) => fs.forEach(props.onPick))}>
          <Plus size={14} /> 添加文件…
        </Button>
      }
    >
      <div className="-m-1 min-h-40 overflow-y-auto p-1">
        <div className="px-3 py-2">
          {!list.length && <p className="px-2 py-6 text-center text-sm text-muted-foreground">暂无附件</p>}
          {list.map((f) => (
            <div key={f.id} className="flex items-center gap-3 rounded-control px-2 py-2 hover:bg-muted/50">
              <FileBadge format={f.format} />
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm">{f.name}</p>
                <p className="text-xs text-muted-foreground">{fileDetail(f)}</p>
              </div>
              <Button className="py-1" onClick={() => openFile(f.id, toast)}>
                打开
              </Button>
              <Button className="py-1" disabled={props.disabled?.(f)} onClick={() => props.onPick(f)}>
                {props.pickLabel}
              </Button>
            </div>
          ))}
        </div>
      </div>
    </Panel>
  );
}

