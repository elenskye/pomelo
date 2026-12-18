// 手册 → 记忆本 (the rules are Rust's, memory.rs): both layers by group (write, edit in place, move between groups
// and layers, delete; each memo's history in a dialog, with a jump to the sentence that changed it), the groups (add, rename, drag to
// order, delete an empty one), 整理 and 导出 Markdown. Every change is one undoable step in Rust.
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useQueryClient } from "@tanstack/react-query";
import { save } from "@tauri-apps/plugin-dialog";
import { Archive, ArchiveRestore, CornerDownRight, FileDown, FolderPlus, History, Plus, Sparkles, Trash2 } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { useConfirm, useToast } from "@/shared/feedback";
import { InlineName } from "@/shared/InlineName";
import { DragHandle, useSortable } from "@/shared/sortable";
import { IconButton, Segmented } from "@/shared/ui";
import { MEMO_KEY, MEMO_MAX, youziApi, useMemoBook, type Memo, type MemoGroup, type MemoHistory, type MemoLayer } from "../api";
import { day, useMemoActions } from "../Memo";
import { ViewDialog } from "./Columns";
import { useYouziNav } from "./nav";

export function MemoChapter() {
  const book = useMemoBook().data;
  const { act } = useMemoActions();
  const toast = useToast();
  const qc = useQueryClient();
  useEffect(() => {
    const off = listen<string | null>("youzi-memo", (e) => {
      void qc.invalidateQueries({ queryKey: MEMO_KEY });
      if (e.payload) toast(`记忆本整理失败：${e.payload}`, "error");
    });
    return () => void off.then((f) => f());
  }, [qc, toast]);
  const [confirm, confirmDialog] = useConfirm();
  const [layer, setLayer] = useState<MemoLayer>("pinned");
  const [newGroup, setNewGroup] = useState(false);
  const sort = useSortable((ids) => void act(youziApi.memoGroupOrder(ids)));
  if (!book) return null;
  const pinned = book.memos.filter((m) => m.layer === "pinned").length;
  const exportBook = async () => {
    const path = await save({ defaultPath: "柚子的记忆本.md", filters: [{ name: "Markdown", extensions: ["md"] }] });
    if (path && (await act(youziApi.memoExport(path)))) toast("导出了");
  };
  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center gap-2 pr-2">
        <Segmented<MemoLayer>
          ariaLabel="哪一层"
          value={layer}
          onChange={setLayer}
          options={[
            { value: "pinned", label: <span className={pinned > book.pinnedMax ? "text-destructive" : ""}>常驻 {pinned}/{book.pinnedMax}</span> },
            { value: "archive", label: `档案 ${book.memos.length - pinned}` },
          ]}
        />
        <span className="flex-1" />
        <IconButton label="整理" on={book.tidyAsked} disabled={book.tidyAsked || !pinned} onClick={() => void act(youziApi.memoTidy())}>
          <Sparkles size={15} />
        </IconButton>
        <IconButton label="新组" onClick={() => setNewGroup(true)}>
          <FolderPlus size={15} />
        </IconButton>
        <IconButton label="导出" disabled={!book.memos.length} onClick={() => void exportBook()}>
          <FileDown size={15} />
        </IconButton>
      </div>
      {newGroup && (
        <div className="max-w-60">
          <InlineName initial="" label="组名" max={12} onDone={(n) => (setNewGroup(false), n && void act(youziApi.memoGroupAdd(n)))} />
        </div>
      )}
      <div ref={sort.listRef} className="flex flex-col gap-3">
        {book.groups.map((g) => (
          <GroupCard
            key={g.id}
            group={g}
            memos={book.memos.filter((m) => m.groupId === g.id)}
            layer={layer}
            groups={book.groups}
            handle={sort.handle(g.id)}
            item={sort.item(g.id)}
            confirm={confirm}
          />
        ))}
      </div>
      {confirmDialog}
    </div>
  );
}

type Confirm = ReturnType<typeof useConfirm>[0];

function GroupCard(props: {
  group: MemoGroup;
  memos: Memo[];
  layer: MemoLayer;
  groups: MemoGroup[];
  handle: ReturnType<ReturnType<typeof useSortable>["handle"]>;
  item: ReturnType<ReturnType<typeof useSortable>["item"]>;
  confirm: Confirm;
}) {
  const { act } = useMemoActions();
  const { group: g } = props;
  const [renaming, setRenaming] = useState(false);
  const [adding, setAdding] = useState(false);
  const shown = props.memos.filter((m) => m.layer === props.layer);
  return (
    <section {...props.item} className="group rounded-card border bg-card px-4 py-3">
      <header className="flex items-center gap-2">
        <DragHandle {...props.handle} />
        {renaming ? (
          <div className="max-w-60 flex-1">
            <InlineName initial={g.name} label="组名" max={12} onDone={(n) => (setRenaming(false), n && void act(youziApi.memoGroupRename(g.id, n)))} />
          </div>
        ) : (
          <button type="button" onClick={() => setRenaming(true)} className="rounded-control text-sm font-bold outline-none focus-visible:ring-2 focus-visible:ring-ring">
            {g.name}
          </button>
        )}
        <span className="text-xs text-muted-foreground">{shown.length || ""}</span>
        <span className="flex-1" />
        {!props.memos.length && props.groups.length > 1 && (
          <span className="opacity-0 transition-opacity group-hover:opacity-100">
            <IconButton label={`删除「${g.name}」`} tip="删除" danger onClick={() => void props.confirm({ title: `删除「${g.name}」？`, confirmLabel: "删除", danger: true }).then((ok) => ok && act(youziApi.memoGroupDelete(g.id)))}>
              <Trash2 size={15} />
            </IconButton>
          </span>
        )}
        {props.layer === "pinned" && (
          <IconButton label={`在「${g.name}」记一条`} tip="记一条" onClick={() => setAdding(true)}>
            <Plus size={15} />
          </IconButton>
        )}
      </header>
      {(adding || shown.length > 0) && (
        <ul className="mt-2 flex flex-col">
          {adding && (
            <li className="py-1">
              <InlineName initial="" label="新的一条" max={MEMO_MAX} onDone={(t) => (setAdding(false), t && void act(youziApi.memoSave(null, g.id, t)))} />
            </li>
          )}
          {shown.map((m) => (
            <MemoRow key={m.id} memo={m} groups={props.groups} confirm={props.confirm} />
          ))}
        </ul>
      )}
    </section>
  );
}

function MemoRow(props: { memo: Memo; groups: MemoGroup[]; confirm: Confirm }) {
  const { act } = useMemoActions();
  const m = props.memo;
  const [editing, setEditing] = useState(false);
  const [open, setOpen] = useState(false);
  const archived = m.layer === "archive";
  return (
    <li className="group/memo border-b border-dashed py-1 last:border-b-0">
      <div className="flex items-center gap-2">
        {editing ? (
          <div className="flex-1">
            <InlineName initial={m.content} label="改这一条" max={MEMO_MAX} onDone={(t) => (setEditing(false), t && void act(youziApi.memoSave(m.id, m.groupId, t)))} />
          </div>
        ) : (
          <button type="button" onClick={() => setEditing(true)} className="min-w-0 flex-1 rounded-control text-left text-[14px] outline-none focus-visible:ring-2 focus-visible:ring-ring">
            {m.content}
          </button>
        )}
        <div className="flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity group-hover/memo:opacity-100 focus-within:opacity-100">
          <Dropdown<number>
            ariaLabel="换组"
            value={m.groupId}
            options={props.groups.map((g) => ({ value: g.id, label: g.name }))}
            onChange={(g) => void act(youziApi.memoSave(m.id, g, m.content))}
          />
          <IconButton label={archived ? "挪回常驻" : "挪到档案"} onClick={() => void act(youziApi.memoLayer(m.id, archived ? "pinned" : "archive"))}>
            {archived ? <ArchiveRestore size={15} /> : <Archive size={15} />}
          </IconButton>
          <IconButton label="历史" onClick={() => setOpen(true)}>
            <History size={15} />
          </IconButton>
          <IconButton label={`删除「${m.content}」`} tip="删除" danger onClick={() => void props.confirm({ title: "删除这一条？", message: m.content, confirmLabel: "删除", danger: true }).then((ok) => ok && act(youziApi.memoDelete(m.id)))}>
            <Trash2 size={15} />
          </IconButton>
        </div>
      </div>
      {open && (
        <ViewDialog narrow title="历史" onClose={() => setOpen(false)}>
          <MemoHistoryList id={m.id} onGo={() => setOpen(false)} />
        </ViewDialog>
      )}
    </li>
  );
}

const WHO: Record<MemoHistory["by"], string> = { youzi: "柚子", me: "我", tidy: "整理" };
const DID: Record<MemoHistory["action"], string> = { add: "记", edit: "改", merge: "合并", archive: "挪到档案", pin: "挪回常驻", group: "换组", delete: "删" };

/** A memo's changes, newest first; one 柚子 made in a reply jumps to that reply (`onGo` first: the dialog closes). */
function MemoHistoryList(props: { id: number; onGo: () => void }) {
  const [list, setList] = useState<MemoHistory[] | null>(null);
  const go = useYouziNav();
  useEffect(() => void youziApi.memoHistory(props.id).then(setList, () => setList([])), [props.id]);
  if (!list) return null;
  return (
    <ol className="flex flex-col gap-1 border-l-2 pl-3 text-sm text-muted-foreground">
      {list.map((h) => (
        <li key={h.id} className="flex items-baseline gap-1.5">
          <span className="shrink-0 tabular-nums">{day(h.createdAt)}</span>
          <span className="shrink-0">
            {WHO[h.by]} · {DID[h.action]}
          </span>
          <span className="min-w-0 text-foreground">
            {h.before && h.after && h.action !== "archive" && h.action !== "pin" ? (
              <>
                <s className="text-muted-foreground">{h.before}</s> → {h.after}
              </>
            ) : (
              (h.after ?? h.before)
            )}
          </span>
          {h.messageId != null && (
            <IconButton label="跳到那句话" tip="跳过去" onClick={() => (props.onGo(), go.message(h.messageId!))}>
              <CornerDownRight size={13} />
            </IconButton>
          )}
        </li>
      ))}
    </ol>
  );
}
