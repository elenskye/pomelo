// 管理 (手册's 管理 chapter since 2.0 P1): 模板 · 记忆 (Memory.tsx). Template edits save when a field loses focus (or on
// switching / closing). Every save is one undoable step in Rust. 2.0 P3: 用途预设 became 子对话 templates, 全局指令
// the end of the persona (手册 → 人格).
import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Plus } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { Button, Segmented, Switch, TextInput } from "@/shared/ui";
import { TEMPLATES_KEY, youziApi, useTemplates, type Template } from "./api";
import { MemoriesTab } from "./Memory";
import { templateGroups } from "./slots";
import { MdField } from "@/shared/editor/MdField";
import { useYouziNav } from "./handbook/nav";

export type ManageTab = "templates" | "memories";

/** 手册 → 管理 (the old 管理 dialog, as it was until P5 / P6 take its columns): 模板 · 记忆. */
export function ManageChapter(props: { tab: ManageTab; onTab: (t: ManageTab) => void }) {
  const [confirm, confirmDialog] = useConfirm();
  const go = useYouziNav();
  const tab = props.tab === "memories" ? "memories" : "templates";
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div className="shrink-0">
        <Segmented<ManageTab>
          value={tab}
          onChange={props.onTab}
          options={[
            { value: "templates", label: "模板" },
            { value: "memories", label: "记忆" },
          ]}
        />
      </div>
      <div className="flex min-h-0 flex-1 rounded-card border bg-card">
        {tab === "templates" && <Templates confirm={confirm} />}
        {tab === "memories" && <MemoriesTab projects={[]} sessionIds={[]} confirm={confirm} onOpenSession={go.session} />}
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
      <div className="flex w-56 shrink-0 flex-col border-r">
        <div className="min-h-0 flex-1 overflow-y-auto px-3 py-3">
          {templateGroups(list).map((g) => (
            <div key={g.title} className="mb-2">
              <p className="px-2 pt-1 pb-0.5 text-xs text-muted-foreground">{g.title}</p>
              {g.items.map((t) => (
                <button
                  key={t.id}
                  type="button"
                  onClick={() => setSelected(t.id)}
                  className={`block w-full truncate rounded-control px-2 py-1.5 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring ${current?.id === t.id ? "bg-accent" : "hover:bg-muted/70"}`}
                >
                  {t.title}
                </button>
              ))}
            </div>
          ))}
        </div>
        <div className="border-t p-2">
          <button type="button" onClick={() => void create()} className="flex items-center gap-1.5 rounded-control px-2 py-1.5 text-sm text-muted-foreground hover:bg-muted hover:text-foreground">
            <Plus size={14} /> 新建模板
          </button>
        </div>
      </div>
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
      <div className="flex flex-col gap-1.5">
        <span className="text-xs text-muted-foreground">名称</span>
        <TextInput aria-label="名称" value={title} maxLength={60} onChange={(e) => setTitle(e.target.value)} onBlur={() => void flush()} />
      </div>
      <div className="flex items-end gap-3">
        <div className="flex flex-col gap-1.5">
          <span className="text-xs text-muted-foreground">分类</span>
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
        </div>
        <div className="flex-1" />
        <div className="flex items-center gap-2 pb-2 text-sm">
          置顶 <Switch label="置顶" checked={t.pinned} onChange={pin} />
        </div>
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-1.5">
        <span className="text-xs text-muted-foreground">内容</span>
        <MdField label="内容" value={body} onChange={setBody} onBlur={() => void flush()} className="min-h-0 flex-1 font-reading" />
      </div>
      <div className="flex justify-end">
        <Button variant="ghost" className="text-destructive" onClick={props.onDelete}>
          删除…
        </Button>
      </div>
    </div>
  );
}
