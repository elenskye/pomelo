// Right-side editor shell + page-level selection/keyboard helpers shared by module pages.
import { useEffect, useLayoutEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Trash2 } from "@/shared/icons";
import { HandIcon } from "./handParts";
import { useLeaveGuard } from "@/app/leave";
import { DISCARD, useConfirm } from "./feedback";
import { Button } from "./ui";

/** Overlay editor on the right edge of the page (page root must be `relative`). */
export function SidePanel(props: {
  title: string;
  onClose: () => void;
  onSubmit: (e: FormEvent) => void;
  onDelete?: () => void;
  error?: string | null;
  meta?: ReactNode; // small print under the fields (e.g. 添加于 …)
  children: ReactNode;
  extra?: ReactNode; // rendered outside the form (datalists, dialogs)
  cancelLabel?: string;
  footerStart?: ReactNode; // after 删除 (e.g. 归档)
}) {
  // a field focused while the panel slides in scrolls a long panel down a little: start at the top
  const body = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (body.current) body.current.scrollTop = 0;
  }, []);
  return (
    // the detail page's panel (visual-atelier canvases/pomelo-pages Detail): a hand-drawn card standing off the right edge
    <aside className="pm-panel absolute inset-y-1 right-[calc(var(--chat-float,0px)+4px)] z-10 flex w-[400px] animate-slide-in flex-col" data-hand="card" data-seed={1500} data-amp="0.8">
      <form onSubmit={props.onSubmit} className="flex min-h-0 flex-1 flex-col">
        <header data-tauri-drag-region className="flex h-16 shrink-0 items-end justify-between px-6 pb-3">
          <h2 className="pointer-events-none text-xl font-bold">{props.title}</h2>
          <button type="button" aria-label="关闭" onClick={props.onClose} className="pm-press grid size-8 place-items-center rounded-control text-[var(--color-pen)]">
            <HandIcon name="x" size={18} />
          </button>
        </header>
        <div ref={body} className="flex-1 space-y-4 overflow-x-hidden overflow-y-auto px-6 py-2">
          {props.children}
          {props.error && <p className="text-sm text-destructive">{props.error}</p>}
          {props.meta && <p className="pt-2 text-xs text-muted-foreground">{props.meta}</p>}
        </div>
        <footer className="flex shrink-0 items-center gap-2 border-t border-dashed px-6 py-3">
          {props.onDelete && (
            <Button variant="ghost-danger" onClick={props.onDelete}>
              <Trash2 size={14} /> 删除
            </Button>
          )}
          {props.footerStart}
          <div className="flex-1" />
          <Button onClick={props.onClose}>{props.cancelLabel ?? "取消"}</Button>
          <Button type="submit" variant="primary">
            保存
          </Button>
        </footer>
      </form>
      {props.extra}
    </aside>
  );
}

/** Which item the side panel shows ("new" = create), guarding unsaved edits. */
export function usePanelSelection<S extends string | number>() {
  const [selection, setSelection] = useState<S | null>(null);
  const dirty = useRef(false);
  const [confirm, confirmDialog] = useConfirm();
  // leaving the page asks too (app/leave.tsx)
  useLeaveGuard(() => selection !== null && dirty.current);
  /** Resolves false if the user chose to keep their unsaved edits. */
  const request = async (next: S | null): Promise<boolean> => {
    if (next === selection) return true;
    if (dirty.current) {
      const ok = await confirm(DISCARD);
      if (!ok) return false;
    }
    dirty.current = false;
    setSelection(next);
    return true;
  };
  const done = () => {
    dirty.current = false;
    setSelection(null);
  };
  const setDirty = (d: boolean) => {
    dirty.current = d;
  };
  return { selection, request, done, setDirty, isDirty: () => selection !== null && dirty.current, confirmDialog };
}

/** ⌘N / ⌘F / Esc for a page. Ignored while a modal dialog is open (it handles its own keys). */
export function usePageKeys(keys: { onNew?: () => void; onFind?: () => void; onEscape?: () => void }) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (document.querySelector("dialog[open]")) return;
      if (e.metaKey && e.key === "n" && keys.onNew) {
        e.preventDefault();
        keys.onNew();
      } else if (e.metaKey && e.key === "f" && keys.onFind) {
        e.preventDefault();
        keys.onFind();
      } else if (e.key === "Escape" && keys.onEscape) {
        keys.onEscape();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });
}
