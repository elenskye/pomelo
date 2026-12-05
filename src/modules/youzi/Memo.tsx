// 记忆本 in a conversation (2.0 P5; the rules are Rust's, memory.rs; the 手册's chapter is handbook/Memo.tsx): the box a
// 「记下了」 line under a reply opens (edit / delete that memo); the archive memos a reply was given. Every change is one
// undoable step in Rust.
import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useQueryClient } from "@tanstack/react-query";
import { Archive, ChevronRight, Trash2 } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { useFit, type Anchor } from "@/shared/fit";
import { Oops } from "@/shared/Oops";
import { Button, IconButton, TextInput } from "@/shared/ui";
import { MEMO_KEY, MEMO_MAX, youziApi, useMemoBook, type UsedMemory } from "./api";

const count = (t: string) => [...t.trim()].length;
export const day = (t: string) => t.slice(0, 10);

export function useMemoActions() {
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
