// 记忆本 on the page (2.0 P5; the rules are Rust's, memory.rs): the 手册's chapter — both layers by group (write, edit
// in place, move between groups and layers, delete; each memo's history with a jump to the sentence that changed it),
// the groups (add, rename, drag to order, delete an empty one), 整理 and 导出 Markdown; the box a 「记下了」 line under a
// reply opens (edit / delete that memo); the archive memos a reply was given. Every change is one undoable step in Rust.
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useQueryClient } from "@tanstack/react-query";
import { save } from "@tauri-apps/plugin-dialog";
import { Archive, ArchiveRestore, ChevronRight, CornerDownRight, FileDown, FolderPlus, History, Plus, Sparkles, Trash2 } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { useFit, type Anchor } from "@/shared/fit";
import { InlineName } from "@/shared/InlineName";
import { Oops } from "@/shared/Oops";
import { DragHandle, useSortable } from "@/shared/sortable";
import { Button, IconButton, Segmented, TextInput } from "@/shared/ui";
import { MEMO_KEY, MEMO_MAX, youziApi, useMemoBook, type Memo, type MemoGroup, type MemoHistory, type MemoLayer, type UsedMemory } from "./api";
import { useYouziNav } from "./handbook/nav";

const count = (t: string) => [...t.trim()].length;
const day = (t: string) => t.slice(0, 10);

function useMemoActions() {
  const qc = useQueryClient();
  const toast = useToast();
  const refresh = () => qc.invalidateQueries({ queryKey: MEMO_KEY });
  /** Runs a change; false when Rust turned it down (said in a toast). */
  const act = async (p: Promise<unknown>) => {
    try {
      await p;
      await refresh();
      return true;
    } catch (e) {
      toast(errorText(e), "error");
      return false;
    }
  };
  return { act, refresh };
}

// ---------- the 手册's chapter ----------

export function MemoChapter() {
  const book = useMemoBook().data;
  const { act } = useMemoActions();
  const toast = useToast();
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
          <IconButton label="历史" on={open} onClick={() => setOpen((o) => !o)}>
            <History size={15} />
          </IconButton>
          <IconButton label={`删除「${m.content}」`} tip="删除" danger onClick={() => void props.confirm({ title: "删除这一条？", message: m.content, confirmLabel: "删除", danger: true }).then((ok) => ok && act(youziApi.memoDelete(m.id)))}>
            <Trash2 size={15} />
          </IconButton>
        </div>
      </div>
      {open && <MemoHistoryList id={m.id} />}
    </li>
  );
}

const WHO: Record<MemoHistory["by"], string> = { youzi: "柚子", me: "我", tidy: "整理" };
const DID: Record<MemoHistory["action"], string> = { add: "记", edit: "改", merge: "合并", archive: "挪到档案", pin: "挪回常驻", group: "换组", delete: "删" };

/** A memo's changes, newest first; one 柚子 made in a reply jumps to that reply. */
function MemoHistoryList(props: { id: number }) {
  const [list, setList] = useState<MemoHistory[] | null>(null);
  const go = useYouziNav();
  useEffect(() => void youziApi.memoHistory(props.id).then(setList, () => setList([])), [props.id]);
  if (!list) return null;
  return (
    <ol className="mb-1 ml-1 mt-1 flex flex-col gap-0.5 border-l-2 pl-3 text-xs text-muted-foreground">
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
            <IconButton label="跳到那句话" tip="跳过去" onClick={() => go.message(h.messageId!)}>
              <CornerDownRight size={13} />
            </IconButton>
          )}
        </li>
      ))}
    </ol>
  );
}

// ---------- under a reply ----------

/** A 「记下了」 line's box: that memo, to change or delete where it stands. */
export function MemoBox(props: { id: number; at: Anchor; onClose: () => void }) {
  const book = useMemoBook().data;
  const m = book?.memos.find((x) => x.id === props.id);
  const { act } = useMemoActions();
  const [confirm, confirmDialog] = useConfirm();
  const [text, setText] = useState<string | null>(null);
  const [group, setGroup] = useState<number | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const place = useFit(box, props.at);
  const v = text ?? m?.content ?? "";
  const g = group ?? m?.groupId ?? 0;
  const changed = !!m && (v.trim() !== m.content || g !== m.groupId);
  const submit = async () => {
    if (!m || !changed || !count(v) || count(v) > MEMO_MAX) return;
    if (await act(youziApi.memoSave(m.id, g, v.trim()))) props.onClose();
  };
  return createPortal(
    <>
      <div className="fixed inset-0 z-[69]" onMouseDown={props.onClose} aria-hidden />
      <div
        ref={box}
        role="dialog"
        aria-label="记忆"
        className="pm-float w-80 animate-pop-in"
        style={place}
        data-hand="card"
        data-seed={1611}
        data-amp="0.8"
        onKeyDown={(e) => e.key === "Escape" && props.onClose()}
      >
        {!book ? null : !m ? (
          <p className="text-sm text-muted-foreground">已删除</p>
        ) : (
          <div className="flex flex-col gap-2">
            <TextInput autoFocus aria-label="记忆" value={v} maxLength={MEMO_MAX} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => e.key === "Enter" && !e.nativeEvent.isComposing && void submit()} />
            <div className="flex items-center gap-2">
              <Dropdown<number> ariaLabel="组" value={g} options={(book.groups ?? []).map((x) => ({ value: x.id, label: x.name }))} onChange={setGroup} />
              <span className={`text-xs ${count(v) > MEMO_MAX ? "text-destructive" : "text-muted-foreground"}`}>
                {count(v)}/{MEMO_MAX}
              </span>
              <span className="flex-1" />
              <IconButton label={`删除「${m.content}」`} tip="删除" danger onClick={() => void confirm({ title: "删除这一条？", message: m.content, confirmLabel: "删除", danger: true }).then((ok) => ok && act(youziApi.memoDelete(m.id))).then((ok) => ok && props.onClose())}>
                <Trash2 size={15} />
              </IconButton>
              <Button variant="primary" className="py-1" disabled={!changed || !count(v) || count(v) > MEMO_MAX} onClick={() => void submit()}>
                保存
              </Button>
            </div>
          </div>
        )}
      </div>
      {confirmDialog}
    </>,
    document.body,
  );
}

/** Opens a memo's box by the line that was clicked. */
export function useMemoBox() {
  const [at, setAt] = useState<{ id: number; anchor: Anchor } | null>(null);
  return {
    open: (id: number, el: Element) => {
      const r = el.getBoundingClientRect();
      setAt({ id, anchor: { left: r.left, top: r.top, bottom: r.bottom } });
    },
    box: at && (
      <Oops where="记忆" look="layer" onClose={() => setAt(null)}>
        <MemoBox id={at.id} at={at.anchor} onClose={() => setAt(null)} />
      </Oops>
    ),
  };
}

/** Under a reply: the archive memos its sentence brought back (folded). */
export function UsedMemories(props: { memories: UsedMemory[] }) {
  if (!props.memories.length) return null;
  return (
    <details className="youzi-think group/mem mt-1.5" data-find-skip>
      <summary className="inline-flex cursor-default list-none items-center gap-1 text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
        <ChevronRight size={12} className="transition-transform duration-150 group-open/mem:rotate-90" />
        <Archive size={12} /> {props.memories.length}
      </summary>
      <ul className="mt-1 space-y-1 border-l-2 pl-3 text-[13.5px] text-muted-foreground">
        {props.memories.map((m, i) => (
          <li key={i}>
            <span className="mr-1.5 text-xs">{day(m.notedOn)}</span>
            {m.content}
          </li>
        ))}
      </ul>
    </details>
  );
}
