// Work in conversations (rules in Rust work.rs; the plugin library's 文本工具箱 proposes): the reply's card — each changed
// paragraph as a diff with its tick, 写入文件 writes the ticked ones into the file (refused when it changed meanwhile).
// Excel 工具箱's and Word 工具箱's (the engine's excel_* / word_*, drafts.rs: items with `step`) — EngineCard: step by
// step, one tick per `op` + `index` with its follow items under it, `locked` ones stay ticked; a new workbook / document
// (name, folder) saves its ticked ones. Excel and Word cards from before 2.1.0 (no steps) still show, marked 旧. An older question shows the file it picked (EditFileTag). 保存为 Word — any finished reply
// into a .docx (the cited sources at the end) in a folder chosen here (remembered), then 打开 / 在访达中显示.
import { useEffect, useState, type FormEvent } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FilePen, FilePlus2, TriangleAlert } from "@/shared/icons";
import { errorText, useToast } from "@/shared/feedback";
import { Modal } from "@/shared/Modal";
import { Button, Field, TextInput } from "@/shared/ui";
import { MarkdownView } from "./MarkdownView";
import { DiffView } from "./Assist";
import { folderOf, openPath } from "@/shared/open";
import { youziApi, type EditItem, type EditTarget, type FileEdit } from "./api";

const home = (p: string) => p.replace(/^\/Users\/[^/]+/, "~");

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

/** A new file's name (without the extension) and folder, as the card's 保存 bar edits them. */
function useNewFile(edit: FileEdit) {
  const [name, setName] = useState(edit.name.replace(/\.(docx|xlsx)$/, ""));
  const [folder, setFolder] = useState(edit.path);
  return { name, setName, folder, setFolder };
}

/** Under a reply: a new document or workbook from before 2.1.0 (no engine steps) — its name and text, 旧. */
function NewWordCard(props: { edit: FileEdit; streaming: boolean; onChanged: () => void; old?: boolean }) {
  const { edit } = props;
  const file = useNewFile(edit);
  const excel = edit.kind === "new-excel";
  const content = edit.items[0]?.after ?? "";
  return (
    <div data-find-skip className="mt-2 max-w-2xl rounded-card border bg-card text-sm">
      <p className="flex items-center gap-1.5 border-b px-3 py-2 text-xs text-muted-foreground">
        <FilePlus2 size={12} /> 新建 {excel ? "Excel" : "Word"}「{edit.state === "pending" ? `${file.name}.${excel ? "xlsx" : "docx"}` : edit.name}」
      </p>
      <div className="-m-1 max-h-60 overflow-y-auto p-1">
        <div className="px-3 py-2">
          <MarkdownView source={content} />
        </div>
      </div>
      <SaveBar {...props} file={file} />
    </div>
  );
}

/** A new file's bottom bar: name, folder, 保存 (`positions`: an engine card's ticked items; none ticked — 保存 off). */
function SaveBar(props: { edit: FileEdit; streaming: boolean; onChanged: () => void; file: ReturnType<typeof useNewFile>; positions?: number[]; old?: boolean }) {
  const { edit, file } = props;
  const { name, folder } = file;
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const pending = edit.state === "pending";
  const pick = async () => {
    const p = await openDialog({ directory: true, multiple: false, title: "保存到", defaultPath: folder || undefined });
    if (typeof p === "string") file.setFolder(p);
  };
  const decide = async (save: boolean) => {
    setBusy(true);
    try {
      await (save ? youziApi.fileCreateConfirm(edit.runId, folder, name, props.positions) : youziApi.fileEditCancel(edit.runId));
      props.onChanged();
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="flex flex-wrap items-center justify-end gap-2 border-t px-3 py-2">
      {props.old && pending ? (
        <span className="text-xs text-muted-foreground">旧</span>
      ) : pending ? (
        <>
          <TextInput aria-label="文件名" value={name} maxLength={80} onChange={(e) => file.setName(e.target.value)} className="w-48 py-1" />
          <p className="min-w-0 flex-1 truncate text-xs text-muted-foreground" title={folder}>
            {home(folder)}
          </p>
          <Button className="py-1" disabled={busy} onClick={() => void pick()}>
            选择…
          </Button>
          <Button disabled={busy || props.streaming} onClick={() => void decide(false)}>
            取消
          </Button>
          <Button variant="primary" disabled={busy || props.streaming || !name.trim() || props.positions?.length === 0} onClick={() => void decide(true)}>
            保存
          </Button>
        </>
      ) : edit.state === "written" ? (
        <>
          <span className="selectable min-w-0 flex-1 truncate text-xs text-muted-foreground" title={edit.path}>
            已保存：{home(edit.path)}
          </span>
          <Button className="py-1" onClick={() => openPath(edit.path, toast)}>
            打开
          </Button>
          <Button className="py-1" onClick={() => openPath(folderOf(edit.path), toast)}>
            在访达中显示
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
  const file = useNewFile(edit);
  const [off, setOff] = useState<Set<string>>(() => new Set());
  const [busy, setBusy] = useState(false);
  const pending = edit.state === "pending";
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
    <div data-find-skip className="mt-2 max-w-2xl rounded-card border bg-card text-sm">
      <p className="flex items-center gap-1.5 border-b px-3 py-2 text-xs text-muted-foreground">
        {isNew ? (
          <>
            <FilePlus2 size={12} /> 新建 {excel ? "Excel" : "Word"}「{pending ? `${file.name}.${excel ? "xlsx" : "docx"}` : edit.name}」
          </>
        ) : (
          <>
            改「{edit.name}」· {units.length} 处
          </>
        )}
      </p>
      <div className="-m-1 max-h-96 overflow-y-auto p-1">
        <ol className="divide-y">
          {steps.map((s) => (
            <li key={s.step}>
              {steps.length > 1 && <span className="mx-3 mt-2 flex size-4 items-center justify-center rounded-full bg-muted text-[10px] text-muted-foreground tabular-nums">{s.step}</span>}
              <ul className="divide-y divide-dashed">
                {s.units.map((u) => (
                  <li key={u.key} className={`flex items-start gap-2 px-3 py-2 ${!pending && !on(u) ? "text-muted-foreground" : ""}`}>
                    <input
                      type="checkbox"
                      checked={on(u)}
                      disabled={!pending || busy || u.locked}
                      onChange={() => flip(u.key)}
                      aria-label={(u.own[0] ?? u.follow[0])?.label ?? edit.name}
                      className="mt-1 size-3.5 shrink-0 accent-[var(--primary)]"
                    />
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
        <SaveBar {...props} file={file} positions={positions} />
      ) : (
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
          ) : edit.state === "written" ? (
            <>
              <span className="text-xs text-muted-foreground">已写入</span>
              <Button className="py-1" onClick={() => openPath(edit.path, toast)}>
                打开文件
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
    <div data-find-skip className="mt-2 max-w-2xl rounded-card border bg-card text-sm">
      <p className="border-b px-3 py-2 text-xs text-muted-foreground">
        改「{edit.name}」· {edit.items.length} {edit.kind === "excel" ? "处" : "段"}
      </p>
      <ul className="divide-y">
        {edit.items.map((it) => (
          <li key={it.position} className={`flex items-start gap-2 px-3 py-2 ${!pending && !it.checked ? "text-muted-foreground" : ""}`}>
            <input
              type="checkbox"
              checked={pending ? !off.has(it.position) : it.checked}
              disabled={!pending || busy || props.old}
              onChange={() => setOff((s) => (s.has(it.position) ? new Set([...s].filter((x) => x !== it.position)) : new Set(s).add(it.position)))}
              aria-label={it.label ?? `第 ${it.paragraph} 段`}
              className="mt-1 size-3.5 shrink-0 accent-[var(--primary)]"
            />
            <div className="min-w-0 flex-1">
              <p className="mb-1 text-xs text-muted-foreground">{it.label ?? `第 ${it.paragraph} 段`}</p>
              {it.after ? <DiffView from={it.before} to={it.after} /> : <p className="rounded-control bg-background px-2.5 py-2 leading-relaxed text-muted-foreground line-through">{it.before}</p>}
            </div>
          </li>
        ))}
      </ul>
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
        ) : edit.state === "written" ? (
          <>
            <span className="text-xs text-muted-foreground">已写入</span>
            <Button className="py-1" onClick={() => openPath(edit.path, toast)}>
              打开文件
            </Button>
          </>
        ) : (
          <span className="text-xs text-muted-foreground">已取消</span>
        )}
      </div>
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
