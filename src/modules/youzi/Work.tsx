// Work in conversations (rules in Rust work.rs, fileundo.rs): the reply's card. A `direct` one 柚子 writes at
// the reply's end: no ticks, the changes read-only, then 已写入 + 撤销 + open / reveal (DoneBar; 撤销 asks 「改过 · 照样撤销」
// when the file changed since; 已撤销 greys it). A `held` one (open in Word / Excel, protected…: a marker in its header)
// is the card as before — each changed paragraph as a diff with its tick, 写入文件 writes the ticked ones (refused when
// it changed meanwhile, or is still open). Excel 工具箱's and Word 工具箱's (the engine's excel_* / word_*, drafts.rs:
// items with `step`) — EngineCard: step by step, one tick per `op` + `index` with its follow items under it, `locked`
// ones stay ticked; a new workbook / document goes onto the Desktop or the folder allowed (no name, no picker). Excel and
// Word cards from before 2.1.0 (no steps) still show, marked 旧; cards from before 2.1.0 P6 have no 撤销. An older
// question shows the file it picked (EditFileTag). 保存为 Word — any finished reply into a .docx (the cited sources at
// the end) in a folder chosen here (remembered), then 打开 / 在访达中显示.
import { useEffect, useRef, useState, type FormEvent } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { ExternalLink, FilePen, FilePlus2, FolderOpen, Lock, RotateCcw, TriangleAlert } from "@/shared/icons";
import { errorText, useToast } from "@/shared/feedback";
import { Tip } from "@/shared/handParts";
import { Modal } from "@/shared/Modal";
import { Button, Field, IconButton, TextInput } from "@/shared/ui";
import { MarkdownView } from "./MarkdownView";
import { DiffView } from "./Assist";
import { folderOf, openPath, tilde } from "@/shared/open";
import { youziApi, type EditItem, type EditTarget, type FileEdit } from "./api";

/** Above a question: the file it asked to change. */
export function EditFileTag(props: { target: EditTarget }) {
  const toast = useToast();
  return (
    <button
      type="button"
      data-find-skip
      onClick={() => openPath(props.target.path, toast)}
      className="mb-1.5 flex max-w-[85%] items-center gap-1.5 rounded-control bg-primary/10 px-2 py-1 text-xs outline-none hover:bg-primary/15 focus-visible:ring-2 focus-visible:ring-ring"
    >
      <FilePen size={12} className="shrink-0" />
      <span className="text-muted-foreground">改</span>
      <span className="truncate">{props.target.name}</span>
    </button>
  );
}

const HELD: Record<string, string> = { open: "开着", protected: "受保护", dev: "开发版", big: "太大" };

/** A held card's header marker: why it waits for a click. */
function Held(props: { edit: FileEdit }) {
  const why = props.edit.state === "pending" && props.edit.held ? (HELD[props.edit.held] ?? props.edit.held) : null;
  if (!why) return null;
  return (
    <span className="pm-tip-host ml-auto inline-flex shrink-0 items-center text-destructive" aria-label={why}>
      <Lock size={12} />
      <Tip>{why}</Tip>
    </span>
  );
}

/** A card's look: 已撤销 greys it. */
const cardClass = (edit: FileEdit) => `mt-2 max-w-2xl rounded-card border bg-card text-sm ${edit.state === "undone" ? "opacity-60" : ""}`;

/** A written (or undone) card's bottom bar: 已写入 / 已保存, 撤销 (「改过 · 照样撤销」 when the file changed since), open, reveal. */
function DoneBar(props: { edit: FileEdit; streaming: boolean; onChanged: () => void; saved?: boolean }) {
  const { edit } = props;
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const [changed, setChanged] = useState(false);
  // 撤销 sits where 写入文件 was, 「改过 · 照样撤销」 where 撤销 was: a double click's second half must not land on it
  const shown = useRef(performance.now());
  useEffect(() => {
    shown.current = performance.now();
  }, [changed]);
  const undo = async (force: boolean) => {
    if (performance.now() - shown.current < 600) return;
    setBusy(true);
    try {
      const r = await youziApi.fileUndo(edit.runId, force);
      if (r.changed) setChanged(true);
      else props.onChanged();
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      setBusy(false);
    }
  };
  if (edit.state === "undone") return <p className="border-t px-3 py-2 text-right text-xs text-muted-foreground">已撤销</p>;
  return (
    <div className="flex items-center justify-end gap-1 border-t px-3 py-1.5">
      <span className="selectable mr-auto min-w-0 truncate text-xs text-muted-foreground" title={edit.path}>
        {props.saved ? tilde(edit.path) : "已写入"}
      </span>
      <IconButton label={`打开 ${edit.name}`} tip="打开" onClick={() => openPath(edit.path, toast)}>
        <ExternalLink size={14} />
      </IconButton>
      <IconButton label="在访达中显示" onClick={() => openPath(folderOf(edit.path), toast)}>
        <FolderOpen size={14} />
      </IconButton>
      {edit.undoable &&
        (changed ? (
          <Button className="py-1 text-destructive" disabled={busy || props.streaming} onClick={() => void undo(true)}>
            改过 · 照样撤销
          </Button>
        ) : (
          <Button className="py-1" disabled={busy || props.streaming} onClick={() => void undo(false)}>
            <RotateCcw size={13} /> 撤销
          </Button>
        ))}
    </div>
  );
}

/** Under a reply: a new document or workbook from before 2.1.0 (no engine steps) — its name and text, 旧. */
function NewWordCard(props: { edit: FileEdit; streaming: boolean; onChanged: () => void; old?: boolean }) {
  const { edit } = props;
  const excel = edit.kind === "new-excel";
  const content = edit.items[0]?.after ?? "";
  return (
    <div data-find-skip className={cardClass(edit)}>
      <p className="flex items-center gap-1.5 border-b px-3 py-2 text-xs text-muted-foreground">
        <FilePlus2 size={12} /> 新建 {excel ? "Excel" : "Word"}「{edit.name}」
      </p>
      <div className="-m-1 max-h-60 overflow-y-auto p-1">
        <div className="px-3 py-2">
          <MarkdownView source={content} />
        </div>
      </div>
      <SaveBar {...props} />
    </div>
  );
}

/** A new file's bottom bar: 柚子 saves it at the reply's end (`direct`); one left waiting (it couldn't): 保存 onto the Desktop or its folder (`positions`: an engine card's ticked items; none ticked — 保存 off). */
function SaveBar(props: { edit: FileEdit; streaming: boolean; onChanged: () => void; positions?: number[]; old?: boolean }) {
  const { edit } = props;
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const pending = edit.state === "pending";
  const decide = async (save: boolean) => {
    setBusy(true);
    try {
      await (save ? youziApi.fileCreateConfirm(edit.runId, props.positions) : youziApi.fileEditCancel(edit.runId));
      props.onChanged();
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      setBusy(false);
    }
  };
  if (edit.state === "written" || edit.state === "undone") return <DoneBar {...props} saved />;
  if (pending && edit.direct) return null;
  return (
    <div className="flex flex-wrap items-center justify-end gap-2 border-t px-3 py-2">
      {props.old && pending ? (
        <span className="text-xs text-muted-foreground">旧</span>
      ) : pending ? (
        <>
          <p className="min-w-0 flex-1 truncate text-xs text-muted-foreground" title={edit.path}>
            {tilde(edit.path)}
          </p>
          <Button disabled={busy || props.streaming} onClick={() => void decide(false)}>
            取消
          </Button>
          <Button variant="primary" disabled={busy || props.streaming || props.positions?.length === 0} onClick={() => void decide(true)}>
            保存
          </Button>
        </>
      ) : (
        <span className="text-xs text-muted-foreground">已取消</span>
      )}
    </div>
  );
}

/** Under a reply: the changes it proposes to a file (or a new Word document). */
export function EditCard(props: { edit: FileEdit; streaming: boolean; onChanged: () => void }) {
  if (props.edit.items.some((i) => i.step != null)) return <EngineCard {...props} />;
  // an Excel or Word card from before 2.1.0 (no engine steps): it can't be written any more, so no button that only refuses
  const old = props.edit.kind === "excel" || props.edit.kind === "new-excel" || props.edit.kind === "word" || props.edit.kind === "new-word";
  if (props.edit.kind === "new-word" || props.edit.kind === "new-excel") return <NewWordCard {...props} old={old} />;
  return <ChangesCard {...props} old={old} />;
}

/** An engine card's tick: a step's `op` + `index` (its own items, then the ones that follow it), or the `unit` drafts.rs gives entries that share an item; an item without `op` stands alone. */
type Unit = { key: string; own: EditItem[]; follow: EditItem[]; locked: boolean };
function unitsOf(items: EditItem[]): { step: number; units: Unit[] }[] {
  const steps: { step: number; units: Unit[] }[] = [];
  for (const it of items) {
    const step = it.step ?? 0;
    let s = steps.find((x) => x.step === step);
    if (!s) steps.push((s = { step, units: [] }));
    const key = it.op ? `${step}|${it.unit ?? `${it.op}|${it.index ?? 0}`}` : `#${it.position}`;
    let u = s.units.find((x) => x.key === key);
    if (!u) s.units.push((u = { key, own: [], follow: [], locked: false }));
    (it.follow ? u.follow : u.own).push(it);
    u.locked ||= !!it.locked || !it.op;
  }
  return steps.sort((a, b) => a.step - b.step);
}

/** Under a reply: the engine's changes (drafts.rs), step by step; each unit one tick, the last step's alone can be unticked. A new workbook: 保存 instead of 写入文件. */
function EngineCard(props: { edit: FileEdit; streaming: boolean; onChanged: () => void }) {
  const { edit } = props;
  const toast = useToast();
  const isNew = edit.kind === "new-excel" || edit.kind === "new-word";
  const excel = edit.kind === "new-excel";
  const [off, setOff] = useState<Set<string>>(() => new Set());
  const [busy, setBusy] = useState(false);
  const pending = edit.state === "pending";
  // 柚子 writes it itself: no ticks
  const ticks = !edit.direct;
  const steps = unitsOf(edit.items);
  const units = steps.flatMap((s) => s.units);
  const on = (u: Unit) => (pending ? u.locked || !off.has(u.key) : (u.own.length ? u.own : u.follow).some((i) => i.checked));
  const positions = units.filter((u) => u.locked || !off.has(u.key)).flatMap((u) => [...u.own, ...u.follow].map((i) => i.position));
  const decide = async (write: boolean) => {
    setBusy(true);
    try {
      await (write ? youziApi.fileEditConfirm(edit.runId, positions) : youziApi.fileEditCancel(edit.runId));
      props.onChanged();
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      setBusy(false);
    }
  };
  const flip = (k: string) => setOff((s) => (s.has(k) ? new Set([...s].filter((x) => x !== k)) : new Set(s).add(k)));
  return (
    <div data-find-skip className={cardClass(edit)}>
      <p className="flex items-center gap-1.5 border-b px-3 py-2 text-xs text-muted-foreground">
        {isNew ? (
          <>
            <FilePlus2 size={12} /> 新建 {excel ? "Excel" : "Word"}「{edit.name}」
          </>
        ) : (
          <>
            改「{edit.name}」· {units.length} 处
          </>
        )}
        <Held edit={edit} />
      </p>
      <div className="-m-1 max-h-96 overflow-y-auto p-1">
        <ol className="divide-y">
          {steps.map((s) => (
            <li key={s.step}>
              {steps.length > 1 && <span className="mx-3 mt-2 flex size-4 items-center justify-center rounded-full bg-muted text-[10px] text-muted-foreground tabular-nums">{s.step}</span>}
              <ul className="divide-y divide-dashed">
                {s.units.map((u) => (
                  <li key={u.key} className={`flex items-start gap-2 px-3 py-2 ${!pending && !on(u) ? "text-muted-foreground" : ""}`}>
                    {ticks && (
                      <input
                        type="checkbox"
                        checked={on(u)}
                        disabled={!pending || busy || u.locked}
                        onChange={() => flip(u.key)}
                        aria-label={(u.own[0] ?? u.follow[0])?.label ?? edit.name}
                        className="mt-1 size-3.5 shrink-0 accent-[var(--primary)]"
                      />
                    )}
                    <div className="min-w-0 flex-1 space-y-1.5">
                      {(u.own.length ? u.own : u.follow).map((it) => <EngineItem key={it.position} item={it} />)}
                      {u.own.length > 0 && u.follow.length > 0 && (
                        <div className="space-y-1.5 border-l-2 pl-2.5 text-xs text-muted-foreground">
                          {u.follow.map((it) => <EngineItem key={it.position} item={it} />)}
                        </div>
                      )}
                    </div>
                  </li>
                ))}
              </ul>
            </li>
          ))}
        </ol>
      </div>
      {pending && edit.error && <p className="selectable border-t px-3 py-2 text-xs text-destructive">{edit.error}</p>}
      {isNew ? (
        <SaveBar {...props} positions={positions} />
      ) : edit.state === "written" || edit.state === "undone" ? (
        <DoneBar {...props} />
      ) : pending && edit.direct ? null : (
        <div className="flex items-center justify-end gap-2 border-t px-3 py-2">
          {pending ? (
            <>
              <Button disabled={busy || props.streaming} onClick={() => void decide(false)}>
                取消
              </Button>
              <Button variant="primary" disabled={busy || props.streaming || !positions.length} onClick={() => void decide(true)}>
                写入文件
              </Button>
            </>
          ) : (
            <span className="text-xs text-muted-foreground">已取消</span>
          )}
        </div>
      )}
    </div>
  );
}

/** One change as the engine said it: its line (before → after under it only when the line doesn't already say both), a new sheet's first rows or a new document's Markdown, its warning, Word's note. */
function EngineItem(props: { item: EditItem }) {
  const it = props.item;
  const line = it.label || [it.sheet && `「${it.sheet}」`, it.at].filter(Boolean).join(" ") || it.op || "";
  const said = (v: string) => !v || line.includes(v);
  const warn = it.status === "warning" || !!it.notes?.length;
  return (
    <div className="min-w-0">
      <p className="selectable break-words">{line}</p>
      {!(said(it.before) && said(it.after)) && (it.after ? <DiffView from={it.before} to={it.after} /> : <p className="rounded-control bg-background px-2.5 py-2 leading-relaxed text-muted-foreground line-through">{it.before}</p>)}
      {it.preview && <MarkdownView source={it.preview} />}
      {it.note && <p className="selectable mt-1 text-xs text-muted-foreground">{it.note}</p>}
      {warn && (
        <p className="mt-1 flex items-start gap-1 text-xs text-muted-foreground">
          <TriangleAlert size={12} className="mt-0.5 shrink-0 text-destructive" />
          {it.notes?.length ? <span className="selectable min-w-0">{it.notes.join("；")}</span> : null}
        </p>
      )}
    </div>
  );
}

function ChangesCard(props: { edit: FileEdit; streaming: boolean; onChanged: () => void; old?: boolean }) {
  const { edit } = props;
  const toast = useToast();
  const [off, setOff] = useState<Set<number>>(() => new Set());
  const [busy, setBusy] = useState(false);
  const pending = edit.state === "pending";
  const ticked = edit.items.filter((i) => !off.has(i.position));
  const decide = async (write: boolean) => {
    setBusy(true);
    try {
      await (write ? youziApi.fileEditConfirm(edit.runId, ticked.map((i) => i.position)) : youziApi.fileEditCancel(edit.runId));
      props.onChanged();
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      setBusy(false);
    }
  };
  if (!edit.items.length) return null;
  return (
    <div data-find-skip className={cardClass(edit)}>
      <p className="flex items-center gap-1.5 border-b px-3 py-2 text-xs text-muted-foreground">
        改「{edit.name}」· {edit.items.length} {edit.kind === "excel" ? "处" : "段"}
        <Held edit={edit} />
      </p>
      <ul className="divide-y">
        {edit.items.map((it) => (
          <li key={it.position} className={`flex items-start gap-2 px-3 py-2 ${!pending && !it.checked ? "text-muted-foreground" : ""}`}>
            {!edit.direct && (
              <input
                type="checkbox"
                checked={pending ? !off.has(it.position) : it.checked}
                disabled={!pending || busy || props.old}
                onChange={() => setOff((s) => (s.has(it.position) ? new Set([...s].filter((x) => x !== it.position)) : new Set(s).add(it.position)))}
                aria-label={it.label ?? `第 ${it.paragraph} 段`}
                className="mt-1 size-3.5 shrink-0 accent-[var(--primary)]"
              />
            )}
            <div className="min-w-0 flex-1">
              <p className="mb-1 text-xs text-muted-foreground">{it.label ?? `第 ${it.paragraph} 段`}</p>
              {it.after ? <DiffView from={it.before} to={it.after} /> : <p className="rounded-control bg-background px-2.5 py-2 leading-relaxed text-muted-foreground line-through">{it.before}</p>}
            </div>
          </li>
        ))}
      </ul>
      {pending && edit.error && <p className="selectable border-t px-3 py-2 text-xs text-destructive">{edit.error}</p>}
      {edit.state === "written" || edit.state === "undone" ? (
        <DoneBar {...props} />
      ) : pending && edit.direct ? null : (
        <div className="flex items-center justify-end gap-2 border-t px-3 py-2">
          {props.old && pending ? (
            <span className="text-xs text-muted-foreground">旧</span>
          ) : pending ? (
            <>
              <Button disabled={busy || props.streaming} onClick={() => void decide(false)}>
                取消
              </Button>
              <Button variant="primary" disabled={busy || props.streaming || !ticked.length} onClick={() => void decide(true)}>
                写入文件
              </Button>
            </>
          ) : (
            <span className="text-xs text-muted-foreground">已取消</span>
          )}
        </div>
      )}
    </div>
  );
}

/** 保存为 Word: the name and folder (remembered), then where it went. */
export function WordDialog(props: { messageId: number; onClose: () => void }) {
  const toast = useToast();
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  const [saved, setSaved] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    youziApi.wordDefaults(props.messageId).then(
      (d) => {
        setName(d.name);
        setFolder(d.folder);
      },
      (e) => setError(errorText(e)),
    );
  }, [props.messageId]);
  const pick = async () => {
    const p = await openDialog({ directory: true, multiple: false, title: "保存到", defaultPath: folder || undefined });
    if (typeof p === "string") setFolder(p);
  };
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (saved) return props.onClose();
    setError(null);
    try {
      setSaved(await youziApi.saveWord(props.messageId, folder, name));
    } catch (err) {
      setError(errorText(err));
    }
  };
  return (
    <Modal title="保存为 Word" onClose={props.onClose} onSubmit={submit} error={error} submitLabel={saved ? "完成" : "保存"} wide>
      {saved ? (
        <div className="space-y-3 text-sm">
          <p className="selectable break-all">{saved}</p>
          <div className="flex gap-2">
            <Button onClick={() => openPath(saved, toast)}>打开</Button>
            <Button onClick={() => openPath(folderOf(saved), toast)}>在访达中显示</Button>
          </div>
        </div>
      ) : (
        <>
          <Field label="文件名">
            <TextInput autoFocus aria-label="文件名" value={name} maxLength={80} onChange={(e) => setName(e.target.value)} />
          </Field>
          <Field label="保存到">
            <div className="flex items-center gap-2">
              <p className="selectable min-w-0 flex-1 truncate text-sm" title={folder}>
                {folder.replace(/^\/Users\/[^/]+/, "~")}
              </p>
              <Button onClick={() => void pick()}>选择…</Button>
            </div>
          </Field>
        </>
      )}
    </Modal>
  );
}
