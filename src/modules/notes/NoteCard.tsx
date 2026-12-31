// One note in the stream: time · pin · menu (编辑 / 引用 / 转成待办 / 置顶 / 删除), the text
// (long ones fold), its attachments, the tasks made from it, the notes it quotes and the notes quoting it.
// Double-click edits in place.
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { ChevronDown, Ellipsis, Footprints, Pencil, Pin, Quote, Trash2, X } from "@/shared/icons";
import type { FileInfo } from "@/shared/attachments/api";
import { stampTime } from "@/shared/dates";
import { AttachButton, AttachmentStrip, withFiles } from "@/shared/attachments/Attachments";
import { useAttachTarget } from "@/shared/attachments/target";
import { Dropdown } from "@/shared/Dropdown";
import { DISCARD, errorText, useConfirm, useToast } from "@/shared/feedback";
import { Button } from "@/shared/ui";
import { useNoteMutations, type Brief, type Note, type NoteTask } from "./api";
import { LiteEditor } from "@/shared/editor/LiteEditor";
import { NoteBody, placeIn } from "./NoteBody";
import { BacklinkFold } from "@/shared/links/LinkParts";
import { dropPicks, picksIn } from "@/shared/links/links";
import { Menu, type MenuAt, type MenuRow } from "@/app/Menu";
import { useLeaveGuard } from "@/app/leave";

const FOLD_PX = 320;

export function BriefRow(props: { brief: Brief; icon: ReactNode; onOpen: (id: number) => void; onRemove?: () => void }) {
  return (
    <div className="flex min-w-0 items-center gap-1.5 text-sm text-muted-foreground">
      <span className="shrink-0">{props.icon}</span>
      <button type="button" onClick={() => props.onOpen(props.brief.id)} className="min-w-0 truncate text-left hover:text-foreground">
        {props.brief.excerpt}
      </button>
      {props.onRemove && (
        <button type="button" aria-label="不再引用" onClick={props.onRemove} className="shrink-0 rounded p-0.5 hover:bg-muted hover:text-foreground">
          <X size={12} />
        </button>
      )}
    </div>
  );
}

/** Text that folds past FOLD_PX with a 展开 toggle. */
function Folding(props: { children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const [tall, setTall] = useState(false);
  const [open, setOpen] = useState(false);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setTall(el.scrollHeight > FOLD_PX + 40));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const folded = tall && !open;
  return (
    <div>
      <div ref={ref} className="relative overflow-clip" style={folded ? { maxHeight: FOLD_PX } : undefined}>
        {props.children}
        {folded && <div className="pointer-events-none absolute inset-x-0 bottom-0 h-12 bg-gradient-to-t from-card to-transparent" />}
      </div>
      {tall && (
        <button type="button" onClick={() => setOpen(!open)} className="mt-1 flex items-center gap-1 text-sm text-primary hover:underline">
          {open ? "收起" : "展开全文"}
          <ChevronDown size={13} className={open ? "rotate-180" : ""} />
        </button>
      )}
    </div>
  );
}

/** → 待办 rows: the tasks made from this note; a click opens one in 一步一步. */
function MadeTasks(props: { tasks: NoteTask[] }) {
  const navigate = useNavigate();
  const open = (t: NoteTask) =>
    void navigate("/todo", { state: { open: { module: "todo", kind: "task", id: t.id, title: t.title, detail: null, parent: t.goalId !== null ? -t.goalId : t.groupId, day: null, amount: null, currency: null, flow: null } } });
  return (
    <div className="mt-2 space-y-0.5">
      {props.tasks.map((t) => (
        <button key={t.id} type="button" onClick={() => open(t)} className="flex max-w-full min-w-0 items-center gap-1.5 text-left text-sm text-muted-foreground hover:text-foreground">
          <Footprints size={12} className="shrink-0" style={{ color: "var(--module-todo)" }} />
          <span className={`truncate ${t.done ? "line-through" : ""}`}>{t.title.replace(/\*\*/g, "")}</span>
        </button>
      ))}
    </div>
  );
}

export function NoteCard(props: {
  note: Note;
  tags: string[];
  onTag: (tag: string) => void;
  onOpen: (id: number) => void;
  onQuote: (n: Note) => void;
  /** 转成待办: the page opens a new-task panel from this note. */
  onToTodo?: (n: Note) => void;
  /** Its editor holds unsaved changes (or no longer): the page asks before a filter takes the card away. */
  onDirty?: (id: number, dirty: boolean) => void;
  focused?: boolean;
}) {
  const n = props.note;
  const m = useNoteMutations();
  const toast = useToast();
  const [confirm, confirmDialog] = useConfirm();
  const [draft, setDraft] = useState<{ content: string; refs: Brief[]; files: FileInfo[]; /** Where the caret starts. */ at?: number } | null>(null);
  const editing = draft !== null;
  const card = useRef<HTMLElement>(null);
  const dropping = useAttachTarget(card, (fs) => setDraft((d) => d && { ...d, files: withFiles(d.files, fs) }), (e) => toast(errorText(e), "error"), editing);

  const startEdit = (at?: number) => { dropPicks(n.id); setDraft({ content: n.content, refs: n.refs, files: n.attachments, at }); };
  const ids = (bs: { id: number }[]) => bs.map((b) => b.id).join();
  const dirty = draft !== null && (draft.content !== n.content || ids(draft.refs) !== ids(n.refs) || ids(draft.files) !== ids(n.attachments) || picksIn(n.id, draft.content).length > 0);
  // leaving the page asks (app/leave.tsx); a filter, a search or another note opened asks in the page
  useLeaveGuard(() => dirty);
  const report = useRef(props.onDirty);
  report.current = props.onDirty;
  useEffect(() => {
    report.current?.(n.id, dirty);
    return () => report.current?.(n.id, false);
  }, [n.id, dirty]);
  const cancel = async () => {
    if (dirty && !(await confirm(DISCARD))) return;
    dropPicks(n.id);
    setDraft(null);
  };
  const save = () => {
    if (!draft || m.update.isPending) return;
    if (!dirty) return setDraft(null);
    const sent = draft;
    m.update.mutate(
      { id: n.id, patch: { content: sent.content, refs: sent.refs.map((r) => r.id), attachments: sent.files.map((f) => f.id) } },
      // what was typed or attached while it was being saved stays in the editor
      { onSuccess: () => setDraft((d) => (d === sent ? null : d)), onError: (e) => toast(errorText(e), "error") },
    );
  };
  const remove = async () => {
    const links = n.backrefs.length;
    const ok = await confirm({
      title: "删除这条笔记？",
      message: links > 0 ? `有 ${links} 条笔记引用了它，引用会一起去掉。` : undefined,
      confirmLabel: "删除",
      danger: true,
    });
    if (ok) m.remove.mutate(n.id, { onSuccess: () => toast("已删除") });
  };
  const act = (a: string) => {
    if (a === "edit") startEdit();
    else if (a === "quote") props.onQuote(n);
    else if (a === "todo") props.onToTodo?.(n);
    else if (a === "pin") m.update.mutate({ id: n.id, patch: { pinned: !n.pinned } }, { onError: (e) => toast(errorText(e), "error") });
    else if (a === "delete") void remove();
  };
  // right-click on the card: what its 「⋯」 offers (picked words keep the system's menu: copy, look up)
  const [menu, setMenu] = useState<MenuAt | null>(null);
  const onMenu = (e: React.MouseEvent) => {
    const sel = window.getSelection();
    if (editing || (sel && !sel.isCollapsed && sel.toString().trim() && card.current?.contains(sel.anchorNode))) return;
    e.preventDefault();
    const rows: MenuRow[] = [
      { label: "编辑", icon: <Pencil size={14} />, onSelect: () => act("edit") },
      { label: "引用", icon: <Quote size={14} />, onSelect: () => act("quote") },
      ...(props.onToTodo ? [{ label: "转成待办", icon: <Footprints size={14} />, onSelect: () => act("todo") }] : []),
      { label: n.pinned ? "取消置顶" : "置顶", icon: <Pin size={14} />, onSelect: () => act("pin") },
      "-",
      { label: "删除", icon: <Trash2 size={14} />, onSelect: () => act("delete") },
    ];
    setMenu({ x: e.clientX, y: e.clientY, rows });
  };

  return (
    <article
      ref={card}
      onContextMenu={onMenu}
      onDoubleClick={(e) => {
        if (editing || (e.target as HTMLElement).closest("button")) return;
        // the caret where it was clicked; beside the words of the note (its time, its files), at their end
        const body = (e.target as HTMLElement).closest<HTMLElement>("[data-note-body]");
        startEdit((body && placeIn(body, n.content, e.clientX, e.clientY)) ?? undefined);
      }}
      className={`group rounded-card border bg-card px-4 py-3 ${props.focused || dropping ? "ring-2 ring-ring" : ""}`}
    >
      <header className="mb-1.5 flex h-6 items-center gap-1.5 text-xs text-muted-foreground">
        <time dateTime={n.createdAt} className="tabular-nums">
          {stampTime(n.createdAt)}
        </time>
        {n.pinned && <Pin size={12} className="text-primary" aria-label="已置顶" />}
        <div className="flex-1" />
        {!editing && (
          <Dropdown<string | null>
            plain
            ariaLabel="更多"
            value={null}
            onChange={(a) => a && act(a)}
            align="end"
            options={[
              { value: "edit", label: "编辑" },
              { value: "quote", label: "引用" },
              ...(props.onToTodo ? [{ value: "todo", label: "转成待办" }] : []),
              { value: "pin", label: n.pinned ? "取消置顶" : "置顶" },
              { value: "delete", label: <span className="text-destructive">删除</span> },
            ]}
            renderTrigger={() => <Ellipsis size={16} />}
            triggerClassName="rounded-control p-1 text-muted-foreground opacity-0 outline-none group-hover:opacity-100 hover:bg-muted hover:text-foreground focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring aria-expanded:opacity-100"
          />
        )}
      </header>

      {editing ? (
        <div className="space-y-2">
          <LiteEditor
            value={draft.content}
            onChange={(content) => setDraft({ ...draft, content })}
            onSubmit={save}
            onCancel={() => void cancel()}
            tags={props.tags}
            links={{ except: ["notes", n.id] }}
            autoFocus
            focusAt={draft.at}
            minRows={2}
          />
          <AttachmentStrip files={draft.files} onRemove={(id) => setDraft({ ...draft, files: draft.files.filter((f) => f.id !== id) })} />
          {draft.refs.length > 0 && (
            <div className="space-y-0.5">
              {draft.refs.map((r) => (
                <BriefRow
                  key={r.id}
                  brief={r}
                  icon={<Quote size={12} />}
                  onOpen={props.onOpen}
                  onRemove={() => setDraft({ ...draft, refs: draft.refs.filter((x) => x.id !== r.id) })}
                />
              ))}
            </div>
          )}
          <div className="flex items-center justify-end gap-2 pt-1">
            <AttachButton onFiles={(fs) => setDraft((d) => d && { ...d, files: withFiles(d.files, fs) })} />
            <div className="flex-1" />
            <Button onClick={() => void cancel()}>取消</Button>
            <Button variant="primary" disabled={!draft.content.trim() || m.update.isPending} onClick={save}>
              保存
            </Button>
          </div>
        </div>
      ) : (
        <Folding>
          <NoteBody id={n.id} content={n.content} onTag={props.onTag} />
        </Folding>
      )}

      {!editing && <AttachmentStrip files={n.attachments} className="mt-2" />}
      {!editing && n.tasks.length > 0 && <MadeTasks tasks={n.tasks} />}
      {!editing && n.refs.length > 0 && (
        <div className="mt-2 space-y-0.5 border-l-2 pl-2.5">
          {n.refs.map((r) => (
            <BriefRow key={r.id} brief={r} icon={<Quote size={12} />} onOpen={props.onOpen} />
          ))}
        </div>
      )}
      {!editing && <BacklinkFold items={n.linked} initiallyOpen={!!props.focused} />}
      {confirmDialog}
      {menu && <Menu {...menu} onClose={() => setMenu(null)} />}
    </article>
  );
}
