// 手册: one prompt (Rust prompts.rs). Locked ones show their text as Markdown. Mine to change: the part in an MdField
// (saves when it loses focus or the dialog closes, one ⌘Z step; 恢复默认 back to the built-in one; slots it must keep as
// chips), the whole text as sent behind the eye. A built-in part that changed since I changed mine: a dot, the built-in old →
// new as a line diff, 换成新的 (mine goes) or 保留我的 (the dot goes). PromptDialog: a row's dialog (提示词, 子代理);
// PromptBody: the same in place (how to use a 技能).
import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Eye, Lock, Pencil, RotateCcw } from "@/shared/icons";
import { MdField } from "@/shared/editor/MdField";
import { errorText, useToast } from "@/shared/feedback";
import { Tip } from "@/shared/handParts";
import { Button, IconButton } from "@/shared/ui";
import { HANDBOOK_KEY, PERSONA_KEY, youziApi, type HandbookPrompt } from "../api";
import { MarkdownView } from "../MarkdownView";
import { ViewDialog } from "./Columns";

const promptChip = (text: string) => (
  <span key={text} className="pm-chip pm-cat-yuzu whitespace-nowrap">
    {text}
  </span>
);

/** The text as sent, drawn as Markdown; `boxed`: in place, a box that scrolls on its own. */
function FullText(props: { text: string; boxed?: boolean }) {
  return <MarkdownView source={props.text} className={`selectable rounded-control bg-muted/50 px-3 py-2 ${props.boxed ? "max-h-[60vh] overflow-y-auto" : ""}`} />;
}

/** The marks beside a prompt's name: upgraded (a dot), mine (a pen), locked (a lock). */
export function PromptMarks(props: { prompt: HandbookPrompt }) {
  const p = props.prompt;
  if (!p.editable)
    return (
      <span className="pm-tip-host inline-flex shrink-0 text-muted-foreground" aria-label="只读">
        <Lock size={13} />
        <Tip>只读</Tip>
      </span>
    );
  return (
    <>
      {p.base != null && <UpgradeDot />}
      {p.changed && (
        <span className="pm-tip-host inline-flex shrink-0 text-muted-foreground" aria-label="改过">
          <Pencil size={13} />
          <Tip>改过</Tip>
        </span>
      )}
    </>
  );
}

export function UpgradeDot() {
  return (
    <span className="pm-tip-host inline-flex shrink-0" aria-label="内置的更新了">
      <span className="size-2 rounded-full bg-primary" />
      <Tip>内置的更新了</Tip>
    </span>
  );
}

/** In place: locked ones' text, mine in the editor. */
export function PromptBody(props: { prompt: HandbookPrompt }) {
  const p = props.prompt;
  if (!p.editable || p.part == null) return <Locked prompt={p} boxed />;
  return <InlineEditor prompt={p} />;
}

/** A prompt's dialog; mine saves what is left unsaved when it closes. */
export function PromptDialog(props: { prompt: HandbookPrompt; onClose: () => void }) {
  const p = props.prompt;
  if (!p.editable || p.part == null)
    return (
      <ViewDialog title={p.name} onClose={props.onClose}>
        <Locked prompt={p} />
      </ViewDialog>
    );
  return <EditDialog prompt={p} onClose={props.onClose} />;
}

function Locked(props: { prompt: HandbookPrompt; boxed?: boolean }) {
  const p = props.prompt;
  return (
    <div className="space-y-2">
      {p.slots.length > 0 && <div className="flex flex-wrap gap-1.5">{p.slots.map(promptChip)}</div>}
      <FullText text={p.text} boxed={props.boxed} />
    </div>
  );
}

function InlineEditor(props: { prompt: HandbookPrompt }) {
  const draft = usePromptDraft(props.prompt);
  return <PromptEditor prompt={props.prompt} draft={draft} rows={16} boxed />;
}

function EditDialog(props: { prompt: HandbookPrompt; onClose: () => void }) {
  const draft = usePromptDraft(props.prompt);
  return (
    <ViewDialog title={props.prompt.name} onClose={() => (draft.flush(), props.onClose())}>
      <PromptEditor prompt={props.prompt} draft={draft} rows={20} />
    </ViewDialog>
  );
}

type Draft = ReturnType<typeof usePromptDraft>;

/** The part being edited: `flush` saves it if it changed (on blur, on closing the dialog, on going away), once. */
function usePromptDraft(p: HandbookPrompt) {
  const qc = useQueryClient();
  const toast = useToast();
  const [text, setText] = useState<string | null>(null);
  const shownText = useRef<string | null>(null);
  const put = (v: string | null) => {
    shownText.current = v;
    setText(v);
  };
  const pending = useRef<string | null>(null);
  // a save, ⌘Z or 恢复默认 elsewhere: the field follows (not over text typed since)
  useEffect(() => {
    if (pending.current != null) return;
    put(null);
  }, [p.part]); // eslint-disable-line react-hooks/exhaustive-deps
  const done = () => Promise.all([qc.invalidateQueries({ queryKey: HANDBOOK_KEY }), qc.invalidateQueries({ queryKey: PERSONA_KEY })]);
  /** False when it failed: the typed text stays in the field. The field is cleared only if it still shows what went out. */
  const run = async (f: () => Promise<void>, sent: string | null) => {
    try {
      await f();
      await done();
    } catch (e) {
      toast(errorText(e), "error");
      return false;
    }
    if (shownText.current === sent) put(null);
    return true;
  };
  const save = async (value: string | null) => {
    pending.current = null;
    const ok = await run(() => youziApi.promptSave(p.key, value), value ?? shownText.current);
    if (!ok && value != null && pending.current == null) pending.current = value; // the next flush tries again
  };
  const flush = () => {
    const v = pending.current;
    pending.current = null;
    if (v == null || v === p.part) return put(null);
    void save(v);
  };
  // the field going away while focused fires no blur
  const last = useRef(flush);
  last.current = flush;
  useEffect(() => () => last.current(), []);
  return {
    shown: text ?? p.part ?? "",
    dirty: text != null,
    change: (v: string) => {
      pending.current = v;
      put(v);
    },
    flush,
    save,
    keep: () => void run(() => youziApi.promptKeep(p.key), shownText.current),
  };
}

function PromptEditor(props: { prompt: HandbookPrompt; draft: Draft; rows: number; boxed?: boolean }) {
  const p = props.prompt;
  const d = props.draft;
  const [whole, setWhole] = useState(false);
  return (
    <div className="space-y-2">
      {p.base != null && p.default != null && <Upgrade base={p.base} next={p.default} onTake={() => void d.save(null)} onKeep={d.keep} />}
      <MdField label={p.name} rows={Math.min(props.rows, Math.max(5, d.shown.split("\n").length + 1))} value={d.shown} onChange={d.change} onBlur={d.flush} />
      <div className="flex flex-wrap items-center gap-1.5">
        {p.slots.map(promptChip)}
        <span className="flex-1" />
        <IconButton label="发出去的全文" on={whole} onClick={() => setWhole((w) => !w)}>
          <Eye size={14} />
        </IconButton>
        <Button variant="ghost" disabled={!p.changed && !d.dirty} onClick={() => void d.save(null)}>
          <RotateCcw size={14} /> 恢复默认
        </Button>
      </div>
      {whole && <FullText text={p.text} boxed={props.boxed} />}
    </div>
  );
}

/** The built-in part, old → new, line by line; take the new one or keep mine. */
function Upgrade(props: { base: string; next: string; onTake: () => void; onKeep: () => void }) {
  const rows = diffLines(props.base, props.next);
  return (
    <div className="space-y-2 rounded-control border border-dashed px-3 py-2">
      <div className="flex items-center gap-2">
        <UpgradeDot />
        <span className="flex-1 text-xs text-muted-foreground">内置的</span>
        <Button variant="ghost" onClick={props.onKeep}>
          保留我的
        </Button>
        <Button variant="primary" onClick={props.onTake}>
          换成新的
        </Button>
      </div>
      <div className="selectable max-h-72 overflow-y-auto font-mono text-xs leading-relaxed">
        {rows.map((r, i) => (
          <div key={i} className={`whitespace-pre-wrap px-1.5 ${r.kind === "add" ? "rounded-[3px] bg-accent text-accent-foreground" : r.kind === "del" ? "text-muted-foreground line-through decoration-destructive/60" : "text-muted-foreground"}`}>
            <span aria-hidden className="mr-1.5 inline-block w-2 select-none">
              {r.kind === "add" ? "+" : r.kind === "del" ? "−" : ""}
            </span>
            {r.text || " "}
          </div>
        ))}
      </div>
    </div>
  );
}

type DiffRow = { kind: "same" | "add" | "del"; text: string };

/** Lines of `a` → `b` (LCS); unchanged runs longer than 4 lines fold to their ends. */
function diffLines(a: string, b: string): DiffRow[] {
  const x = a.split("\n");
  const y = b.split("\n");
  const n = x.length;
  const m = y.length;
  const lcs = Array.from({ length: n + 1 }, () => new Array<number>(m + 1).fill(0));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) lcs[i][j] = x[i] === y[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
  const rows: DiffRow[] = [];
  let i = 0;
  let j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && x[i] === y[j]) {
      rows.push({ kind: "same", text: x[i] });
      i++;
      j++;
    } else if (j < m && (i === n || lcs[i][j + 1] >= lcs[i + 1][j])) rows.push({ kind: "add", text: y[j++] });
    else rows.push({ kind: "del", text: x[i++] });
  }
  // fold long unchanged runs: keep two lines on each side of a change
  const out: DiffRow[] = [];
  let k = 0;
  while (k < rows.length) {
    if (rows[k].kind !== "same") {
      out.push(rows[k++]);
      continue;
    }
    let e = k;
    while (e < rows.length && rows[e].kind === "same") e++;
    const run = rows.slice(k, e);
    const head = k === 0 ? 0 : 2;
    const tail = e === rows.length ? 0 : 2;
    if (run.length > head + tail + 1) out.push(...run.slice(0, head), { kind: "same", text: "⋯" }, ...run.slice(run.length - tail));
    else out.push(...run);
    k = e;
  }
  return out;
}
