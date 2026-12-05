// 手册 → 提示词模板 (2.0 P6, what was 管理's last column): templates the input's 模板 button fills in. Edits save when a
// field loses focus (or on switching / closing); every save is one undoable step in Rust.
import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Plus } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { Button, Field, IconButton, Picked, Switch, TextInput } from "@/shared/ui";
import { TEMPLATES_KEY, youziApi, useTemplates, type Template } from "../api";
import { templateGroups } from "../slots";
import { MdField } from "@/shared/editor/MdField";

export function PromptTemplatesChapter() {
  const [confirm, confirmDialog] = useConfirm();
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div className="flex min-h-0 flex-1 rounded-card border bg-card">
        <Templates confirm={confirm} />
      </div>
      {confirmDialog}
    </div>
  );
}

type Confirm = ReturnType<typeof useConfirm>[0];

function Templates(props: { confirm: Confirm }) {
  const qc = useQueryClient();
  const toast = useToast();
  const list = useTemplates().data ?? [];
  const [selected, setSelected] = useState<number | null>(null);
  const current = list.find((t) => t.id === selected) ?? (selected == null ? list[0] : undefined);
  const refresh = () => Promise.all([qc.invalidateQueries({ queryKey: TEMPLATES_KEY })]);
  const fail = (e: unknown) => toast(errorText(e), "error");

  const create = async () => {
    try {
      const id = await youziApi.templateSave(null, { title: "新模板", category: current?.category ?? "", body: "" });
      await refresh();
      setSelected(id);
    } catch (e) {
      fail(e);
    }
  };
  const remove = async (t: Template) => {
    if (!(await props.confirm({ title: `删除模板「${t.title}」？`, confirmLabel: "删除", danger: true }))) return;
    try {
      await youziApi.templateDelete(t.id);
      setSelected(null);
      await refresh();
    } catch (e) {
      fail(e);
    }
  };

  return (
    <>
      <nav aria-label="提示词模板" className="side-list flex w-56 shrink-0 flex-col p-3">
        <div className="flex justify-end pb-1">
          <IconButton label="新增" onClick={() => void create()}>
            <Plus size={14} />
          </IconButton>
        </div>
        <div className="-m-1 min-h-0 flex-1 overflow-y-auto p-1">
          {templateGroups(list).map((g) => (
            <div key={g.title} className="mb-2 space-y-0.5">
              <p className="px-3 pt-1 pb-0.5 text-xs text-muted-foreground">{g.title}</p>
              {g.items.map((t, i) => {
                const on = current?.id === t.id;
                return (
                  <button
                    key={t.id}
                    type="button"
                    aria-current={on}
                    onClick={() => setSelected(t.id)}
                    className={`side-row w-full px-3 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring ${on ? "on" : ""}`}
                  >
                    {on && <Picked seed={1480 + (i % 9)} />}
                    <span className="min-w-0 flex-1 truncate">{t.title}</span>
                  </button>
                );
              })}
            </div>
          ))}
        </div>
      </nav>
      <div className="min-w-0 flex-1">{current && <TemplateEditor key={current.id} template={current} categories={[...new Set(list.map((t) => t.category).filter(Boolean))].sort()} onDelete={() => void remove(current)} />}</div>
    </>
  );
}

function TemplateEditor(props: { template: Template; categories: string[]; onDelete: () => void }) {
  const qc = useQueryClient();
  const toast = useToast();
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
    } catch (e) {
      toast(errorText(e), "error");
    }
    void qc.invalidateQueries({ queryKey: TEMPLATES_KEY });
  };
  // switching templates or closing saves what was typed
  useEffect(() => () => void flush(), []); // eslint-disable-line react-hooks/exhaustive-deps

  const pin = (pinned: boolean) =>
    void youziApi.templatePin(t.id, pinned).then(
      () => qc.invalidateQueries({ queryKey: TEMPLATES_KEY }),
      (e) => toast(errorText(e), "error"),
    );

  return (
    <div className="flex h-full flex-col gap-3 p-5">
      <Field label="名称">
        <TextInput aria-label="名称" value={title} maxLength={60} onChange={(e) => setTitle(e.target.value)} onBlur={() => void flush()} />
      </Field>
      <div className="flex items-end gap-3">
        <Field label="分类">
          <div className="flex items-center gap-1">
            <TextInput aria-label="分类" className="w-40" value={category} maxLength={20} onChange={(e) => setCategory(e.target.value)} onBlur={() => void flush()} />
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
                renderTrigger={() => <span>选择</span>}
                triggerClassName="shrink-0 rounded-control px-2 py-1.5 text-sm whitespace-nowrap text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
              />
            )}
          </div>
        </Field>
        <div className="flex-1" />
        <div className="flex items-center gap-2 pb-2 text-sm">
          置顶 <Switch label="置顶" checked={t.pinned} onChange={pin} />
        </div>
      </div>
      {/* the Field fills the room left, its text scrolling inside */}
      <div className="flex min-h-0 flex-1 flex-col [&>div]:min-h-0 [&>div]:flex-1">
        <Field label="内容">
          <MdField label="内容" value={body} onChange={setBody} onBlur={() => void flush()} className="min-h-0 flex-1" />
        </Field>
      </div>
      <div className="flex">
        <Button variant="ghost-danger" onClick={props.onDelete}>
          删除
        </Button>
      </div>
    </div>
  );
}
