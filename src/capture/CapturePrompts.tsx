// 速记小窗 · 提示词 (2.0 P8): 柚子's 提示词模板 (the same list as 手册 → 提示词模板 and the input's「/」) to paste into
// other AI apps. A click copies the body (the window stays; 已复制 in the footer) and counts as a use (the「/」menu's order).
// The pen opens it here: name, category, pin, body (saved when a field loses focus or on going back, one ⌘Z step each);
// 新增 (the + by the search box) makes one and opens it. The main window is told after each change; the list is read again whenever the window shows.
import { useEffect, useMemo, useState, type ReactNode, type Ref } from "react";
import { emitTo, listen } from "@tauri-apps/api/event";
import { useQueryClient } from "@tanstack/react-query";
import { ChevronLeft, Copy, Pin, Plus, SquarePen, Trash2 } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { MdField } from "@/shared/editor/MdField";
import { errorText, useConfirm } from "@/shared/feedback";
import { Tip } from "@/shared/handParts";
import { Button, IconButton, SearchInput, TextInput } from "@/shared/ui";
import { TEMPLATES_KEY, useTemplates, youziApi, type Template } from "@/modules/youzi/api";
import { templateGroups } from "@/modules/youzi/slots";
import { useTemplateActions, useTemplateEditor } from "@/modules/youzi/templateEditor";
import { captureApi } from "./api";

const tell = () => void emitTo("main", "capture-saved").catch(() => {});

export default function CapturePrompts(props: { inputRef: Ref<HTMLInputElement>; say: (text: string, error?: boolean) => void; status: ReactNode }) {
  const qc = useQueryClient();
  const list = useTemplates();
  const [open, setOpen] = useState<number | null>(null);
  /** The one 新增 just made: its name is selected to type over. */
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
  const actions = useTemplateActions({ changed: () => refresh().then(tell), error: fail });
  const create = async () => {
    const id = await actions.create(current?.category ?? "");
    if (id == null) return;
    setFresh(id);
    setOpen(id);
  };
  const remove = async (t: Template) => {
    if (!(await confirm({ title: `删除「${t.title}」？`, confirmLabel: "删除", danger: true }))) return;
    await actions.remove(t.id, () => setOpen(null));
  };

  return (
    <>
      {current ? (
        <Editor key={current.id} template={current} fresh={fresh === current.id} categories={[...new Set(all.map((t) => t.category).filter(Boolean))].sort()} onBack={() => setOpen(null)} onCopy={(body) => void copy(current, body)} onDelete={() => void remove(current)} onSaved={() => (void refresh(), tell())} onError={fail} />
      ) : (
        <div className="flex min-h-0 flex-1 flex-col gap-2">
          <div className="flex items-center gap-1">
            <SearchInput ref={props.inputRef} value={find} onChange={(e) => setFind(e.target.value)} aria-label="找" autoFocus className="min-w-0 flex-1" />
            <IconButton label="新增" onClick={() => void create()}>
              <Plus size={14} />
            </IconButton>
          </div>
          {all.length > 0 && (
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
          )}
        </div>
      )}
      <footer className="flex shrink-0 items-center gap-2">
        {props.status}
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
  // going back or the window closing saves what was typed
  const e = useTemplateEditor(t, { changed: props.onSaved, error: props.onError });

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2">
      <div className="flex items-center gap-1">
        <IconButton label="返回" onClick={props.onBack}>
          <ChevronLeft size={16} />
        </IconButton>
        <TextInput aria-label="名称" value={e.title} maxLength={60} onChange={(x) => e.setTitle(x.target.value)} onBlur={e.flush} autoFocus={props.fresh} onFocus={(x) => props.fresh && x.currentTarget.select()} className="min-w-0 flex-1" />
        <IconButton label="置顶" on={t.pinned} onClick={() => e.pin(!t.pinned)}>
          <Pin size={14} className={t.pinned ? "fill-current" : ""} />
        </IconButton>
        <IconButton label={`删除「${t.title}」`} tip="删除" danger onClick={props.onDelete}>
          <Trash2 size={14} />
        </IconButton>
      </div>
      <div className="flex items-center gap-1">
        <TextInput aria-label="分类" value={e.category} maxLength={20} onChange={(x) => e.setCategory(x.target.value)} onBlur={e.flush} className="w-40" />
        {props.categories.length > 0 && (
          <Dropdown<string | null>
            plain
            ariaLabel="选择分类"
            value={null}
            options={props.categories.map((c) => ({ value: c, label: c }))}
            onChange={(c) => c != null && e.pickCategory(c)}
            renderTrigger={() => <span>分类</span>}
            triggerClassName="shrink-0 rounded-control px-2 py-1.5 text-sm whitespace-nowrap text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
            menuMaxHeight={200}
          />
        )}
      </div>
      <MdField label="内容" value={e.body} onChange={e.setBody} onBlur={e.flush} className="min-h-0 flex-1" />
      <div className="flex justify-end">
        <Button
          variant="primary"
          onClick={() => {
            e.flush();
            props.onCopy(e.body);
          }}
          disabled={!e.body.trim()}
        >
          <Copy size={14} /> 复制
        </Button>
      </div>
    </div>
  );
}
