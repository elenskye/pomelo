// 柚子 → 子对话 (2.0 P3, docs/requirements.md「柚子（AI）」): conversations of their own beside the main one, each with its own
// prompt and (2.0 P6) what it is set up with — nothing unless ticked (rules in Rust talk.rs, library.rs). The list (drag to
// reorder, newest first; a dot: a 定时任务 wrote there), 新建 (blank or from a 模板), and one open: its name renamed in place,
// 配置 (SideSetup.tsx, 私密, delete), its own 预设 in the header, versions.
import { useEffect, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { useQueryClient } from "@tanstack/react-query";
import { ChevronLeft, GripVertical, Lock, Plus, SlidersHorizontal, Trash2 } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { StoredIcon } from "@/shared/iconLibrary";
import { InlineName } from "@/shared/InlineName";
import { useOpenRequest } from "@/shared/open";
import { usePageKeys } from "@/shared/panel";
import { useSortable } from "@/shared/sortable";
import { stampDay } from "@/shared/dates";
import { Button, IconButton, PageHeader, Switch } from "@/shared/ui";
import { usePageContext } from "@/app/pageContext";
import { SIDES_KEY, youziApi, useSides, useSideTemplates, useYouziStatus, type SideRow } from "./api";
import { ChatView } from "./ChatView";
import { useConversation } from "./conversation";
import { SideModelMenu } from "./ModelMenu";
import { SideSetupForm, type SideDraft } from "./SideSetup";
import type { TranscriptHandle } from "./Transcript";
import { messagesKey } from "./useChat";

export function SidesPage() {
  const location = useLocation();
  const navigate = useNavigate();
  const asked = (location.state as { open?: { kind?: string; id?: number; parent?: number | null } } | null)?.open;
  const [openId, setOpenId] = useState<number | null>(asked?.kind === "side" ? (asked.id ?? null) : null);
  const [reveal, setReveal] = useState<{ id: number; query: string; key: number } | null>(asked?.kind === "side" && asked.parent != null ? { id: asked.parent, query: "", key: Date.now() } : null);
  useEffect(() => {
    if (asked) void navigate(location.pathname, { replace: true, state: null });
  }, [asked]); // eslint-disable-line react-hooks/exhaustive-deps
  useOpenRequest((h) => {
    setOpenId(h.id);
    setReveal(h.parent != null ? { id: h.parent, query: "", key: Date.now() } : null);
  });
  const sides = useSides().data;
  // a 定时任务 that writes into a 子对话 added to the unseen count: its dot shows
  const qc = useQueryClient();
  const unseen = useYouziStatus().data?.unseen;
  useEffect(() => void qc.invalidateQueries({ queryKey: SIDES_KEY }), [unseen]); // eslint-disable-line react-hooks/exhaustive-deps
  const open = sides?.find((s) => s.id === openId) ?? null;
  usePageContext({ module: "youzi", page: "子对话", record: open ? { kind: "session", id: open.id, label: open.title } : null });
  if (openId != null && sides && !open) setOpenId(null);
  return open ? <SideOpen key={open.id} side={open} reveal={reveal} onBack={() => setOpenId(null)} /> : <SideList sides={sides ?? []} onOpen={(id) => setOpenId(id)} />;
}

function SideList(props: { sides: SideRow[]; onOpen: (id: number) => void }) {
  const qc = useQueryClient();
  const toast = useToast();
  const templates = useSideTemplates().data ?? [];
  const list = props.sides;
  const sort = useSortable((order) =>
    void youziApi.sideReorder(order.map((i) => list[i].id)).then(
      () => qc.invalidateQueries({ queryKey: SIDES_KEY }),
      (e) => toast(errorText(e), "error"),
    ),
  );
  const create = (tpl: number | null) => {
    const t = templates.find((x) => x.id === tpl);
    youziApi.sideCreate(t?.name ?? "新的子对话", t?.prompt ?? "", t?.icon ?? null, t?.setup ?? null).then(
      (id) => qc.invalidateQueries({ queryKey: SIDES_KEY }).then(() => props.onOpen(id)),
      (e) => toast(errorText(e), "error"),
    );
  };
  usePageKeys({ onNew: () => create(null) });
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader
        title="子对话"
        right={
          <Dropdown<number | null>
            plain
            ariaLabel="新建子对话"
            value={null}
            align="end"
            options={[{ value: -1, label: "空白" }, ...templates.map((t) => ({ value: t.id as number | null, label: t.name }))]}
            onChange={(v) => create(v === -1 ? null : v)}
            renderTrigger={() => (
              <span className="flex items-center gap-1">
                <Plus size={14} /> 新建
              </span>
            )}
          />
        }
      />
      <div className="-m-1 min-h-0 flex-1 overflow-y-auto p-1">
        <div ref={sort.listRef} className="yz-sides mx-auto flex max-w-2xl flex-col gap-2.5 px-8 pb-8">
          {list.map((s, i) => (
            <div key={s.id} {...sort.item(i)}>
              <button type="button" {...sort.handle(i)} onClick={() => props.onOpen(s.id)} className="group flex h-14 w-full items-center gap-3 rounded-card border bg-card pr-4 pl-2 text-left">
                <GripVertical size={14} className="shrink-0 text-muted-foreground opacity-0 group-hover:opacity-100" />
                <StoredIcon icon={s.icon} size={20} fallback={<span className="yz-side-dot" />} />
                <span className="min-w-0 flex-1 truncate">{s.title}</span>
                {s.private && <Lock size={13} className="shrink-0 text-muted-foreground" />}
                {s.unseen > 0 && <span aria-label="有新的" className="size-2 shrink-0 rounded-full bg-primary" />}
                <span className="shrink-0 text-xs text-muted-foreground">{stampDay(s.updatedAt)}</span>
              </button>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

function SideOpen(props: { side: SideRow; reveal: { id: number; query: string; key: number } | null; onBack: () => void }) {
  const s = props.side;
  const qc = useQueryClient();
  const toast = useToast();
  const [confirm, confirmDialog] = useConfirm();
  const transcript = useRef<TranscriptHandle>(null);
  const c = useConversation({ sessionId: s.id, kind: "side", onStart: () => transcript.current?.toBottom() });
  const [renaming, setRenaming] = useState(false);
  const [config, setConfig] = useState(false);
  const refresh = () => qc.invalidateQueries({ queryKey: SIDES_KEY });
  const fail = (e: unknown) => toast(errorText(e), "error");
  // what a 定时任务 wrote here shows, and counts as seen once it is open
  useEffect(() => {
    if (s.unseen > 0) void Promise.all([qc.invalidateQueries({ queryKey: messagesKey(s.id) }), youziApi.sideSeen(s.id).then(refresh)]);
  }, [s.id, s.unseen]); // eslint-disable-line react-hooks/exhaustive-deps
  usePageKeys({
    onFind: () => transcript.current?.openFind(),
    onEscape: () => {
      if (transcript.current?.closeFind()) return;
      if (config) setConfig(false);
    },
  });
  const remove = async () => {
    if (!(await confirm({ title: `删除「${s.title}」？`, confirmLabel: "删除", danger: true }))) return;
    youziApi.sideDelete(s.id).then(() => {
      props.onBack();
      void refresh();
    }, fail);
  };
  return (
    <div className="relative flex h-full min-h-0 flex-col overflow-hidden">
      <header data-tauri-drag-region className="yz-top">
        <div className="flex min-w-0 items-center gap-2">
          <IconButton label="子对话" tip="返回" onClick={props.onBack}>
            <ChevronLeft size={16} />
          </IconButton>
          {s.icon && <StoredIcon icon={s.icon} size={18} />}
          {renaming ? (
            <InlineName
              initial={s.title}
              label="名字"
              onDone={(name) => {
                setRenaming(false);
                if (name) youziApi.sideRename(s.id, name).then(refresh, fail);
              }}
            />
          ) : (
            <h1 className="min-w-0 cursor-text truncate" onDoubleClick={() => setRenaming(true)}>
              {s.title}
            </h1>
          )}
          {s.private && (
            <span className="flex text-muted-foreground">
              <Lock size={13} />
            </span>
          )}
        </div>
        <div className="flex shrink-0 items-center justify-end gap-2 text-sm">
          <IconButton label={`配置「${s.title}」`} tip="配置" onClick={() => setConfig((x) => !x)}>
              <SlidersHorizontal size={16} />
            </IconButton>
          {c.status && !c.status.error && <SideModelMenu status={c.status} profile={s.setup.profile} onChange={(p) => youziApi.sideProfile(s.id, p).then(refresh, fail)} />}
        </div>
      </header>
      {config && <SideConfig side={s} onDelete={() => void remove()} />}
      <div className="flex min-h-0 flex-1 flex-col pb-5">
        <ChatView c={c} kind="side" transcript={transcript} reveal={props.reveal} />
      </div>
      {confirmDialog}
    </div>
  );
}

/** 配置: saved as it changes (typing: when the field is left). */
function SideConfig(props: { side: SideRow; onDelete: () => void }) {
  const s = props.side;
  const qc = useQueryClient();
  const toast = useToast();
  const [draft, setDraft] = useState<SideDraft>({ name: s.title, prompt: s.prompt, icon: s.icon, setup: s.setup });
  const refresh = () => qc.invalidateQueries({ queryKey: SIDES_KEY });
  const fail = (e: unknown) => toast(errorText(e), "error");
  const change = (d: SideDraft) => {
    if (d.icon !== draft.icon) youziApi.sideIcon(s.id, d.icon).then(refresh, fail);
    if (JSON.stringify(d.setup) !== JSON.stringify(draft.setup)) youziApi.sideSetup(s.id, d.setup).then(refresh, fail);
    setDraft(d);
  };
  const blur = () => {
    if (draft.name.trim() && draft.name.trim() !== s.title) youziApi.sideRename(s.id, draft.name).then(refresh, fail);
    if (draft.prompt !== s.prompt) youziApi.sidePrompt(s.id, draft.prompt).then(refresh, fail);
  };
  // the header's preset menu changes it too
  useEffect(() => setDraft((d) => ({ ...d, setup: { ...d.setup, profile: s.setup.profile } })), [s.setup.profile]);
  return (
    <div className="yz-side-config rounded-card border bg-card">
      <div className="-m-1 flex min-h-0 flex-col gap-2.5 overflow-y-auto p-1">
        <SideSetupForm
          value={draft}
          onChange={change}
          onBlur={blur}
          extra={
            <div className="flex items-center gap-3 text-sm">
              <Switch label="私密" checked={s.private} onChange={(v) => youziApi.sidePrivate(s.id, v).then(refresh, fail)} />
              <span>私密</span>
              <span className="flex-1" />
              <Button variant="ghost" className="text-destructive" onClick={props.onDelete}>
                <Trash2 size={14} /> 删除
              </Button>
            </div>
          }
        />
      </div>
    </div>
  );
}
