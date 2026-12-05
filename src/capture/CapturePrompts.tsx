// 速记小窗 · 提示词 (2.0 P8): 柚子's 提示词模板 (the same list as 手册 → 提示词模板 and the input's「/」) to paste into
// other AI apps. A click copies the body (the window stays; 已复制 in the footer) and counts as a use (the「/」menu's order).
// The pen opens it here: name, category, pin, body (saved when a field loses focus or on going back, one ⌘Z step each);
// 新建 makes one and opens it. The main window is told after each change; the list is read again whenever the window shows.
import { useEffect, useMemo, useRef, useState, type ReactNode, type Ref } from "react";
import { emitTo, listen } from "@tauri-apps/api/event";
import { useQueryClient } from "@tanstack/react-query";
import { ChevronLeft, Copy, Pin, Plus, Search, SquarePen, Trash2 } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { MdField } from "@/shared/editor/MdField";
import { errorText, useConfirm } from "@/shared/feedback";
import { Tip } from "@/shared/handParts";
import { Button, IconButton, TextInput } from "@/shared/ui";
import { TEMPLATES_KEY, useTemplates, youziApi, type Template } from "@/modules/youzi/api";
import { templateGroups } from "@/modules/youzi/slots";
import { captureApi } from "./api";

const tell = () => void emitTo("main", "capture-saved").catch(() => {});

export default function CapturePrompts(props: { inputRef: Ref<HTMLInputElement>; say: (text: string, error?: boolean) => void; status: ReactNode }) {
  const qc = useQueryClient();
  const list = useTemplates();
  const [open, setOpen] = useState<number | null>(null);
  /** The one 新建 just made: its name is selected to type over. */
  const [fresh, setFresh] = useState<number | null>(null);
  const [find, setFind] = useState("");
  const [confirm, confirmDialog] = useConfirm();
  const refresh = () => qc.invalidateQueries({ queryKey: TEMPLATES_KEY });
  const fail = (e: unknown) => props.say(errorText(e), true);

  useEffect(() => void captureApi.fit(true).catch(() => {}), []);
  useEffect(() => () => void captureApi.fit(false).catch(() => {}), []);
  useEffect(() => {
    const off = listen("capture-shown", () => void refresh());
    return () => void off.then((f) => f());
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const all = list.data ?? [];
  const current = all.find((t) => t.id === open);
  const shown = useMemo(() => {
    const q = find.trim().toLowerCase();
    return q ? all.filter((t) => `${t.title}\n${t.category}\n${t.body}`.toLowerCase().includes(q)) : all;
  }, [all, find]);

  const copy = async (t: Template, body = t.body) => {
    try {
      await youziApi.copy(body);
      props.say("已复制");
      await youziApi.templateUsed(t.id);
    } catch (e) {
      fail(e);
    }
  };
  const create = async () => {
    try {
      const id = await youziApi.templateSave(null, { title: "新模板", category: current?.category ?? "", body: "" });
      await refresh();
      tell();
      setFresh(id);
      setOpen(id);
    } catch (e) {
      fail(e);
    }
  };
  const remove = async (t: Template) => {
    if (!(await confirm({ title: `删除「${t.title}」？`, confirmLabel: "删除", danger: true }))) return;
    try {
      await youziApi.templateDelete(t.id);
      setOpen(null);
      await refresh();
      tell();
    } catch (e) {
      fail(e);
    }
  };

  return (
    <>
      {current ? (
        <Editor key={current.id} template={current} fresh={fresh === current.id} categories={[...new Set(all.map((t) => t.category).filter(Boolean))].sort()} onBack={() => setOpen(null)} onCopy={(body) => void copy(current, body)} onDelete={() => void remove(current)} onSaved={() => (void refresh(), tell())} onError={fail} />
      ) : !all.length ? (
        <div className="flex-1" />
      ) : (
        <div className="flex min-h-0 flex-1 flex-col gap-2">
          <div className="pm-field pm-compact flex items-center gap-1.5" data-hand="field" data-seed="1418">
            <Search size={14} className="shrink-0 text-muted-foreground" />
            <input ref={props.inputRef} value={find} onChange={(e) => setFind(e.target.value)} aria-label="找" spellCheck={false} autoComplete="off" autoFocus className="min-w-0 flex-1 bg-transparent outline-none" />
          </div>
          <div data-hand="field" data-r="12" data-seed="1302" className="flex min-h-0 flex-1 flex-col">
            <div className="-m-1 min-h-0 flex-1 overflow-y-auto p-1">
              <div className="px-1.5 py-1.5">
                {templateGroups(shown).map((g) => (
                  <div key={g.title} className="mb-1.5">
                    <p className="px-2 pt-1 pb-0.5 text-xs text-muted-foreground">{g.title}</p>
                    {g.items.map((t) => (
                      <Row key={`${g.title}:${t.id}`} template={t} onCopy={() => void copy(t)} onEdit={() => setOpen(t.id)} />
                    ))}
                  </div>
                ))}
              </div>
            </div>
          </div>
        </div>
      )}
      <footer className="flex shrink-0 items-center gap-2">
        {props.status}
        <span className="flex-1" />
        {!current && (
          <Button onClick={() => void create()}>
            <Plus size={14} /> 新建
          </Button>
        )}
      </footer>
      {confirmDialog}
    </>
  );
}

function Row(props: { template: Template; onCopy: () => void; onEdit: () => void }) {
  const t = props.template;
  const first = t.body.split("\n").find((l) => l.trim()) ?? "";
  return (
    <div className="group/cp relative flex items-center rounded-control hover:bg-muted/70">
      <button type="button" onClick={props.onCopy} className="flex min-w-0 flex-1 items-baseline gap-2 rounded-control px-2 py-1.5 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring">
        <span className="shrink-0">{t.title}</span>
        <span className="min-w-0 flex-1 truncate text-xs text-muted-foreground">{first}</span>
      </button>
      <span className="pm-tip-host mr-1 hidden shrink-0 text-muted-foreground group-hover/cp:inline-flex" aria-hidden>
        <Copy size={13} />
        <Tip>复制</Tip>
      </span>
      <IconButton label={`改「${t.title}」`} tip="改" onClick={props.onEdit}>
        <SquarePen size={14} />
      </IconButton>
    </div>
  );
}

function Editor(props: { template: Template; fresh: boolean; categories: string[]; onBack: () => void; onCopy: (body: string) => void; onDelete: () => void; onSaved: () => void; onError: (e: unknown) => void }) {
  const t = props.template;
  const [title, setTitle] = useState(t.title);
  const [category, setCategory] = useState(t.category);
  const [body, setBody] = useState(t.body);
  const latest = useRef({ title, category, body });
  latest.current = { title, category, body };
  const saved = useRef({ title: t.title, category: t.category, body: t.body });

  const flush = async () => {
    const v = latest.current;
    const s = saved.current;
    if (v.title === s.title && v.category === s.category && v.body === s.body) return;
    saved.current = { ...v };
    try {
      await youziApi.templateSave(t.id, v);
      props.onSaved();
    } catch (e) {
      props.onError(e);
    }
  };
  // going back or the window closing saves what was typed
  useEffect(() => () => void flush(), []); // eslint-disable-line react-hooks/exhaustive-deps
  const pin = () =>
    void youziApi.templatePin(t.id, !t.pinned).then(
      () => props.onSaved(),
      (e) => props.onError(e),
    );

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2">
      <div className="flex items-center gap-1">
        <IconButton label="返回" onClick={props.onBack}>
          <ChevronLeft size={16} />
        </IconButton>
        <TextInput aria-label="名称" value={title} maxLength={60} onChange={(e) => setTitle(e.target.value)} onBlur={() => void flush()} autoFocus={props.fresh} onFocus={(e) => props.fresh && e.currentTarget.select()} className="min-w-0 flex-1" />
        <IconButton label="置顶" on={t.pinned} onClick={pin}>
          <Pin size={14} className={t.pinned ? "fill-current" : ""} />
        </IconButton>
        <IconButton label={`删除「${t.title}」`} tip="删除" danger onClick={props.onDelete}>
          <Trash2 size={14} />
        </IconButton>
      </div>
      <div className="flex items-center gap-1">
        <TextInput aria-label="分类" value={category} maxLength={20} onChange={(e) => setCategory(e.target.value)} onBlur={() => void flush()} className="w-40" />
        {props.categories.length > 0 && (
          <Dropdown<string | null>
            plain
            ariaLabel="选择分类"
            value={null}
            options={props.categories.map((c) => ({ value: c, label: c }))}
            onChange={(c) => {
              if (c == null) return;
              setCategory(c);
              latest.current = { ...latest.current, category: c };
              void flush();
            }}
            renderTrigger={() => <span>分类</span>}
            triggerClassName="shrink-0 rounded-control px-2 py-1.5 text-sm whitespace-nowrap text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
            menuMaxHeight={200}
          />
        )}
      </div>
      <MdField label="内容" value={body} onChange={setBody} onBlur={() => void flush()} className="min-h-0 flex-1 font-reading" />
      <div className="flex justify-end">
        <Button
          variant="primary"
          onClick={() => {
            void flush();
            props.onCopy(body);
          }}
          disabled={!body.trim()}
        >
          <Copy size={14} /> 复制
        </Button>
      </div>
    </div>
  );
}
