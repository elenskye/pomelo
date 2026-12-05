// 手册 → 子对话模板 (2.0 P6, Rust library.rs): what a new 子对话 can start from — its name, icon, prompt and setup
// (SideSetup.tsx); the ones P3 made from 用途预设 are here too. The list (drag to reorder) and the chosen one; edits save as
// they change (typing: when the field is left, or on switching / closing), each one undoable step in Rust.
import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { GripVertical, Plus } from "@/shared/icons";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { StoredIcon } from "@/shared/iconLibrary";
import { useSortable } from "@/shared/sortable";
import { Button, IconButton, Picked } from "@/shared/ui";
import { NO_SETUP, SIDE_TEMPLATES_KEY, youziApi, useSideTemplates, type SideTemplate } from "../api";
import { SideSetupForm, type SideDraft } from "../SideSetup";

export function SideTemplatesChapter() {
  const qc = useQueryClient();
  const toast = useToast();
  const [confirm, confirmDialog] = useConfirm();
  const list = useSideTemplates().data ?? [];
  const [selected, setSelected] = useState<number | null>(null);
  const current = list.find((t) => t.id === selected) ?? (selected == null ? list[0] : undefined);
  const refresh = () => qc.invalidateQueries({ queryKey: SIDE_TEMPLATES_KEY });
  const fail = (e: unknown) => toast(errorText(e), "error");
  const sort = useSortable((order) => void youziApi.sideTemplatesReorder(order.map((i) => list[i].id)).then(refresh, fail));
  const create = async () => {
    try {
      const id = await youziApi.sideTemplateSave(null, { name: "新模板", prompt: "", icon: null, setup: NO_SETUP });
      await refresh();
      setSelected(id);
    } catch (e) {
      fail(e);
    }
  };
  const remove = async (t: SideTemplate) => {
    if (!(await confirm({ title: `删除模板「${t.name}」？`, confirmLabel: "删除", danger: true }))) return;
    try {
      await youziApi.sideTemplateDelete(t.id);
      setSelected(null);
      await refresh();
    } catch (e) {
      fail(e);
    }
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div className="flex min-h-0 flex-1 rounded-card border bg-card">
        <nav aria-label="子对话模板" className="side-list flex w-56 shrink-0 flex-col p-3">
          <div className="flex justify-end pb-1">
            <IconButton label="新增" onClick={() => void create()}>
              <Plus size={14} />
            </IconButton>
          </div>
          <div className="-m-1 min-h-0 flex-1 overflow-y-auto p-1">
            <div ref={sort.listRef} className="space-y-0.5">
              {list.map((t, i) => {
                const on = current?.id === t.id;
                return (
                  <div key={t.id} {...sort.item(i)}>
                    <button
                      type="button"
                      {...sort.handle(i)}
                      aria-current={on}
                      onClick={() => setSelected(t.id)}
                      className={`group side-row w-full gap-2 pr-3 pl-1 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring ${on ? "on" : ""}`}
                    >
                      {on && <Picked seed={1490 + (i % 9)} />}
                      <GripVertical size={12} className="shrink-0 text-muted-foreground opacity-0 group-hover:opacity-100" />
                      {t.icon && <StoredIcon icon={t.icon} size={15} />}
                      <span className="min-w-0 flex-1 truncate">{t.name}</span>
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
        </nav>
        <div className="flex min-w-0 flex-1 flex-col">{current && <TemplateEditor key={current.id} template={current} onDelete={() => void remove(current)} />}</div>
      </div>
      {confirmDialog}
    </div>
  );
}

function TemplateEditor(props: { template: SideTemplate; onDelete: () => void }) {
  const qc = useQueryClient();
  const toast = useToast();
  const t = props.template;
  const [draft, setDraft] = useState<SideDraft>({ name: t.name, prompt: t.prompt, icon: t.icon, setup: t.setup });
  const latest = useRef(draft);
  latest.current = draft;
  const saved = useRef(JSON.stringify(draft));
  const flush = async (d: SideDraft = latest.current) => {
    if (JSON.stringify(d) === saved.current || !d.name.trim()) return;
    saved.current = JSON.stringify(d);
    try {
      await youziApi.sideTemplateSave(t.id, d);
    } catch (e) {
      toast(errorText(e), "error");
    }
    void qc.invalidateQueries({ queryKey: SIDE_TEMPLATES_KEY });
  };
  // switching templates or closing saves what was typed
  useEffect(() => () => void flush(), []); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div className="flex min-h-0 flex-1 flex-col p-5">
      <div className="-m-1 flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-1">
        <SideSetupForm
          value={draft}
          promptRows={10}
          onChange={(d) => {
            const typed = d.name !== draft.name || d.prompt !== draft.prompt;
            setDraft(d);
            if (!typed) void flush(d);
          }}
          onBlur={() => void flush()}
        />
        <div className="flex">
          <Button variant="ghost-danger" onClick={props.onDelete}>
            删除
          </Button>
        </div>
      </div>
    </div>
  );
}
