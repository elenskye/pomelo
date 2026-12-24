// 知识库 (rules in Rust knowledge.rs): the manager (柚子's 知识库 subpage: libraries on the left — new, rename, delete, drag to reorder — and the chosen one's folders and saved
// web pages on the right, with how their index stands and 「发给云端」), the composer's 知识库 button (kept per
// conversation like 思考; its menu picks the libraries: the conversation's own, else all). Every conversation exists
// before its first question (no drafts, no projects); its switch and libraries are read from Rust. The Inbox, first
// and fixed (no rename, delete or drag): what was attached, plus files and pages added here; a copy there can be renamed or
// taken out (the attachment stays in its conversation).
import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Archive, Check, ChevronDown, ChevronRight, Cloud, Ellipsis, FileText, Folder, Globe, LibraryBig, Plus } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { useFit, type Anchor } from "@/shared/fit";
import { tilde } from "@/shared/open";
import { Tip } from "@/shared/handParts";
import { InlineName } from "@/shared/InlineName";
import { useSortable } from "@/shared/sortable";
import { EmptyState, IconButton, PageHeader, Picked, RefreshButton, Switch } from "@/shared/ui";
import { youziApi, type KbLibrary, type KbSource } from "./api";
import { toolClass } from "./Composer";
import { WebDialog, useImport } from "./Files";

const KB_KEY = ["youzi", "kb"];

/** Libraries with their sources (polled while the manager is open: builds move on in the background). */
function useKnowledgeBase(poll = false) {
  return useQuery({ queryKey: KB_KEY, queryFn: youziApi.kbOverview, refetchOnMount: "always", refetchInterval: poll ? 1500 : false });
}

const convKey = (id: number | null) => ["youzi", "kb-conversation", id];

/** The 知识库 switch and libraries of conversation `current` (Rust reads them when a question goes). */
export function useKnowledge(current: number | null) {
  const qc = useQueryClient();
  const toast = useToast();
  const row = useQuery({ queryKey: convKey(current), queryFn: () => youziApi.conversationKb(current!), enabled: current != null }).data;
  const on = !!row?.on;
  const own = row?.libraries ?? [];
  const done = (p: Promise<unknown>) =>
    void p.then(
      () => qc.invalidateQueries({ queryKey: convKey(current) }),
      (e) => toast(errorText(e), "error"),
    );
  const toggle = () => current != null && done(youziApi.conversationKnowledge(current, !on));
  /** [] = all; choosing turns the switch on. */
  const choose = (ids: number[]) => current != null && done(youziApi.conversationLibraries(current, ids));
  return { on, own, toggle, choose };
}

/** The composer's 知识库 button (pressed: this conversation searches) and its menu of libraries. */
export function KnowledgeButton(props: { kb: ReturnType<typeof useKnowledge>; onManage: () => void }) {
  const { kb } = props;
  const libraries = useKnowledgeBase().data?.libraries ?? [];
  const anchor = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState<Anchor | null>(null);
  const toggleMenu = () => {
    const r = anchor.current?.getBoundingClientRect();
    setAt(at || !r ? null : { left: r.left, top: r.top, bottom: r.bottom });
  };
  const none = libraries.length === 0;
  const following = kb.own.filter((id) => libraries.some((l) => l.id === id)).length === 0;
  const pick = (id: number) => {
    const next = following ? [id] : kb.own.includes(id) ? kb.own.filter((x) => x !== id) : [...kb.own, id];
    kb.choose(next);
  };
  const pressed = kb.on && !none;
  const row = "flex w-full items-center gap-2 rounded-control px-2 py-1.5 text-left text-sm outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring";
  const check = (on: boolean) => <Check size={14} className={`shrink-0 text-primary ${on ? "" : "invisible"}`} />;
  return (
    <>
      <div ref={anchor} className="flex shrink-0 items-center">
        <button type="button" aria-pressed={pressed} onClick={() => (none ? toggleMenu() : kb.toggle())} className={`${toolClass} rounded-r-none pr-1 ${pressed ? "bg-accent text-accent-foreground" : ""}`}>
          <LibraryBig size={14} /> 知识库
        </button>
        <button
          type="button"
          aria-label="选择知识库"
          aria-expanded={!!at}
          onClick={toggleMenu}
          className={`${toolClass} rounded-l-none px-1 ${pressed ? "bg-accent text-accent-foreground" : ""} ${at ? "bg-muted text-foreground" : ""}`}
        >
          <ChevronDown size={12} />
        </button>
      </div>
      {at && (
        <KbMenu at={at} onClose={() => setAt(null)}>
          {none ? (
            <p className="px-2 py-1.5 text-sm text-muted-foreground">还没有知识库</p>
          ) : (
            <div className="-m-1 min-h-0 overflow-y-auto p-1">
              <button type="button" role="menuitemradio" aria-checked={following} onClick={() => kb.choose([])} className={row}>
                {check(following)} <span className="min-w-0 flex-1 truncate">全部</span>
              </button>
              {libraries.map((l) => (
                <button key={l.id} type="button" role="menuitemcheckbox" aria-checked={!following && kb.own.includes(l.id)} onClick={() => pick(l.id)} className={row}>
                  {check(!following && kb.own.includes(l.id))} <span className="min-w-0 flex-1 truncate">{l.name}</span>
                </button>
              ))}
            </div>
          )}
          <div className="mx-1 my-1 shrink-0 border-t" />
          <button
            type="button"
            className={`${row} shrink-0`}
            onClick={() => {
              setAt(null);
              props.onManage();
            }}
          >
            <span className="w-3.5" /> 知识库
          </button>
        </KbMenu>
      )}
    </>
  );
}

/** The 知识库 menu: a floating card by its button (fit.ts keeps it in the window); a press outside or Esc closes it. */
function KbMenu(props: { at: Anchor; onClose: () => void; children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const place = useFit(box, props.at);
  const close = useRef(props.onClose);
  close.current = props.onClose;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      close.current();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
  return createPortal(
    <>
      <div className="fixed inset-0 z-[69]" onMouseDown={props.onClose} aria-hidden />
      <div ref={box} role="dialog" aria-label="知识库" className="pm-float w-64 animate-pop-in text-foreground" style={{ ...place, padding: "8px" }} data-hand="card" data-seed={1612} data-amp="0.8">
        {props.children}
      </div>
    </>,
    document.body,
  );
}

// ---------- the manager ----------

/** 知识库 (柚子's subpage): the libraries on the left, the chosen one's folders and web pages on the right. */
export function KnowledgePage() {
  const qc = useQueryClient();
  const toast = useToast();
  const data = useKnowledgeBase(true).data;
  const libraries = data?.libraries ?? [];
  const [chosen, setChosen] = useState<number | null>(null);
  /** 新增: the name is typed in place at the top of the column. */
  const [adding, setAdding] = useState(false);
  useEffect(() => void youziApi.kbScan().catch(() => {}), []);
  const shown = libraries.find((l) => l.id === chosen) ?? libraries[0];
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: KB_KEY });
    void qc.invalidateQueries({ queryKey: ["youzi", "kb-conversation"] });
    void qc.invalidateQueries({ queryKey: ["youzi", "seeker", "knowledge"] });
  };
  const fail = (e: unknown) => toast(errorText(e), "error");
  const sort = useSortable((ids) => void youziApi.kbLibrariesReorder(ids).then(refresh, fail));
  const create = (name: string) =>
    void youziApi.kbLibraryCreate(name).then((id) => {
      setChosen(id);
      refresh();
    }, fail);
  const rowClass = (on: boolean) => `side-row w-full gap-2 px-3 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring ${on ? "on" : ""}`;
  const building = (l: KbLibrary) => l.sources.some((s) => s.building) && <span className="size-1.5 shrink-0 animate-pulse rounded-full bg-primary" aria-label="正在建立索引" />;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader
        title="知识库"
        right={
          <RefreshButton
            label="重新读文件夹"
            onRefresh={async () => {
              await youziApi.kbScan();
              await qc.invalidateQueries({ queryKey: KB_KEY });
            }}
          />
        }
      />
      <div className="flex min-h-0 flex-1 px-8 pb-8">
        <div className="flex min-h-0 flex-1 rounded-card border bg-card">
          <nav aria-label="库" className="side-list flex w-56 shrink-0 flex-col p-3">
            <div className="flex justify-end pb-1">
              <IconButton label="新增" onClick={() => setAdding(true)}>
                <Plus size={14} />
              </IconButton>
            </div>
            {adding && (
              <div className="px-1 pb-1">
                <InlineName
                  initial=""
                  label="名称"
                  max={30}
                  onDone={(name) => {
                    setAdding(false);
                    if (name) create(name);
                  }}
                />
              </div>
            )}
            <div className="-m-1 min-h-0 flex-1 space-y-0.5 overflow-y-auto p-1">
              {libraries
                .filter((l) => l.inbox)
                .map((l) => (
                  <button key={l.id} type="button" onClick={() => setChosen(l.id)} aria-current={l.id === shown?.id} className={rowClass(l.id === shown?.id)}>
                    {l.id === shown?.id && <Picked seed={1480} />}
                    <Archive size={14} className="shrink-0 text-muted-foreground" />
                    <span className="min-w-0 flex-1 truncate">{l.name}</span>
                    {building(l)}
                  </button>
                ))}
              <div ref={sort.listRef} className="space-y-0.5">
                {libraries
                  .filter((l) => !l.inbox)
                  .map((l, i) => (
                    <div key={l.id} {...sort.item(l.id)}>
                      <button type="button" {...sort.handle(l.id)} onClick={() => setChosen(l.id)} aria-current={l.id === shown?.id} className={rowClass(l.id === shown?.id)}>
                        {l.id === shown?.id && <Picked seed={1481 + i} />}
                        <span className="min-w-0 flex-1 truncate">{l.name}</span>
                        {building(l)}
                      </button>
                    </div>
                  ))}
              </div>
            </div>
          </nav>
          <div className="flex min-w-0 flex-1 flex-col overflow-y-auto px-6 py-5">
            {data?.error && <p className="mb-3 rounded-control bg-destructive/10 px-3 py-2 text-sm text-destructive">索引失败：{data.error}</p>}
            {shown ? <LibraryPane library={shown} onChanged={refresh} /> : data && <EmptyState title="还没有知识库" />}
          </div>
        </div>
      </div>
    </div>
  );
}

function LibraryPane(props: { library: KbLibrary; onChanged: () => void }) {
  const l = props.library;
  const toast = useToast();
  /** 改名就在标题那里改（站主 11-15）。 */
  const [renaming, setRenaming] = useState(false);
  const [confirm, confirmDialog] = useConfirm();
  const [web, setWeb] = useState(false);
  const { choose } = useImport();
  const act = (p: Promise<unknown>) => void p.then(props.onChanged, (e) => toast(errorText(e), "error"));
  const addFiles = async () => {
    for (const f of await choose(true)) act(youziApi.kbFileAdd(f.id));
  };
  const addFolder = async () => {
    const picked = await openDialog({ directory: true, multiple: false, title: "添加文件夹" });
    if (typeof picked === "string") act(youziApi.kbFolderAdd(l.id, picked));
  };
  const removeLibrary = async () => {
    if (await confirm({ title: `删除知识库「${l.name}」？`, confirmLabel: "删除", danger: true })) act(youziApi.kbLibraryDelete(l.id));
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div className="flex items-center gap-2">
        {renaming ? (
          <div className="min-w-0 flex-1">
            <InlineName
              initial={l.name}
              label={`「${l.name}」改名`}
              max={30}
              onDone={(name) => {
                setRenaming(false);
                if (name !== null) act(youziApi.kbLibraryRename(l.id, name));
              }}
            />
          </div>
        ) : (
          <p className="min-w-0 flex-1 truncate text-base font-bold">{l.name}</p>
        )}
        <Dropdown<string | null>
          plain
          ariaLabel="添加"
          value={null}
          align="end"
          options={[l.inbox ? { value: "file", label: "文件…" } : { value: "folder", label: "文件夹…" }, { value: "web", label: "网页…" }]}
          onChange={(v) => (v === "folder" ? void addFolder() : v === "file" ? void addFiles() : v === "web" ? setWeb(true) : null)}
          renderTrigger={() => (
            <span className="flex items-center gap-1">
              <Plus size={14} /> 添加
            </span>
          )}
        />
        {!l.inbox && (
          <Dropdown<string | null>
            plain
            ariaLabel={`知识库操作：${l.name}`}
            value={null}
            align="end"
            options={[{ value: "rename", label: "改名" }]}
            actions={[{ label: <span className="text-destructive">删除库…</span>, onSelect: () => void removeLibrary() }]}
            onChange={(v) => v === "rename" && setRenaming(true)}
            renderTrigger={() => <Ellipsis size={14} />}
            triggerClassName="rounded-control p-1.5 text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          />
        )}
      </div>
      {!l.sources.length && !l.inbox && <EmptyState title="还没有文件夹或网页" />}
      <div className="flex flex-col">
        {l.sources.map((s) => (
          <SourceRow key={s.id} source={s} act={act} confirm={confirm} />
        ))}
      </div>
      {web && (
        <WebDialog
          onAdded={(f) => act(l.inbox ? youziApi.kbFileAdd(f.id) : youziApi.kbWebAdd(l.id, f.id))}
          onClose={() => setWeb(false)}
        />
      )}
      {confirmDialog}
    </div>
  );
}

/** How a source's index stands, in a few words. */
function status(s: KbSource): { text: string; bad?: boolean } {
  if (s.missing) return { text: s.kind === "web" ? "网页副本已删除" : s.kind === "file" ? "文件副本已删除" : "找不到文件夹", bad: true };
  // a copy in the Inbox is one file
  if (s.kind === "file" && !s.failed.length) {
    if (s.paused && s.waiting) return { text: "已暂停" };
    if (s.recognizing && s.recognizing.total > 1 && !s.preparing) return { text: `索引中 第 ${s.recognizing.page}/${s.recognizing.total} 页` };
    if (s.building || s.waiting || s.recognizing) return { text: "索引中" };
    return { text: s.blank ? "没有字" : s.pending ? "未索引" : "已索引" };
  }
  if (s.building) return { text: s.files ? `索引中 ${Math.min(s.ready + s.failed.length, s.files)}/${s.files}` : "索引中" };
  if (s.kind === "folder" && s.files === 0 && s.images === 0 && !s.scans) return { text: "没有能读的文件" };
  const parts = [s.kind === "folder" ? `${s.files} 个文件` : s.pending ? "未索引" : "已索引"];
  if (s.images > 0) parts.push(`${s.images} 张图片`);
  if (s.scans > 0) parts.push(`${s.scans} 个扫描件`);
  if (s.recognizing) parts.push(s.preparing ? "准备识别" : `识别中 第 ${s.recognizing.page}/${s.recognizing.total} 页`);
  const queued = s.waiting - (s.recognizing ? 1 : 0);
  if (queued > 0) parts.push(s.paused ? `${queued} 份已暂停` : s.recognizing ? `还有 ${queued} 份` : `${queued} 份待识别`);
  if (s.kind === "folder" && s.pending > 0) parts.push(`${s.pending} 个待更新`);
  if (s.truncated) parts.push("只读了前 2000 个");
  return { text: parts.join(" · ") };
}

function SourceRow(props: { source: KbSource; act: (p: Promise<unknown>) => void; confirm: ReturnType<typeof useConfirm>[0] }) {
  const s = props.source;
  const toast = useToast();
  const [showFailed, setShowFailed] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const st = status(s);
  const Icon = s.kind === "web" ? Globe : s.kind === "file" ? FileText : Folder;
  const open = (path: string) => void youziApi.kbOpen(s.id, path).catch((e) => toast(errorText(e), "error"));
  const remove = async () => {
    if (await props.confirm({ title: `从知识库移除「${s.name}」？`, confirmLabel: "移除", danger: true })) props.act(youziApi.kbSourceRemove(s.id));
  };
  return (
    <div className="border-b py-2.5 last:border-b-0">
      <div className="flex items-center gap-3">
        <Icon size={16} className="shrink-0 text-muted-foreground" />
        <div className="min-w-0 flex-1">
          {renaming ? (
            <InlineName
              initial={s.name}
              label="名字"
              max={80}
              onDone={(name) => {
                setRenaming(false);
                if (name !== null) props.act(youziApi.kbSourceRename(s.id, name));
              }}
            />
          ) : (
            <button type="button" onClick={() => open("")} className="block max-w-full truncate text-left text-sm hover:underline">
              {s.name}
            </button>
          )}
          <p className="truncate text-xs text-muted-foreground">{s.kind === "folder" ? tilde(s.path ?? "") : (s.url ?? "")}</p>
          <p className={`text-xs ${st.bad ? "text-destructive" : "text-muted-foreground"}`}>
            {st.text}
            {(s.recognizing || s.waiting > 0) && (
              <button type="button" onClick={() => props.act(s.paused ? youziApi.kbScansResume(s.id) : youziApi.kbScansPause(s.id))} className="ml-1 hover:text-foreground hover:underline">
                · {s.paused ? "接着识别" : "停下"}
              </button>
            )}
            {s.failed.length > 0 && (
              <button type="button" aria-expanded={showFailed} onClick={() => setShowFailed(!showFailed)} className="ml-1 inline-flex items-center gap-0.5 text-destructive hover:underline">
                · {s.failed.length} 个读不了 <ChevronRight size={11} className={`transition-transform duration-150 ${showFailed ? "rotate-90" : ""}`} />
              </button>
            )}
          </p>
        </div>
        <label className="pm-tip-host flex shrink-0 items-center gap-1.5 text-muted-foreground">
          <Cloud size={14} />
          <Switch label={`${s.name} 发给云端`} checked={s.cloud} onChange={(v) => props.act(youziApi.kbSourceCloud(s.id, v))} />
          <Tip>发给云端</Tip>
        </label>
        <Dropdown<string | null>
          plain
          ariaLabel={`操作：${s.name}`}
          value={null}
          align="end"
          options={[
            { value: "open", label: s.kind === "web" ? "打开网页" : s.kind === "file" ? "打开" : "在访达中打开" },
            ...(s.kind === "folder" ? [] : [{ value: "rename", label: "改名" }]),
            { value: "rebuild", label: "重建索引" },
          ]}
          actions={[{ label: <span className="text-destructive">移除…</span>, onSelect: () => void remove() }]}
          onChange={(v) => (v === "open" ? open("") : v === "rename" ? setRenaming(true) : v === "rebuild" ? props.act(youziApi.kbSourceRebuild(s.id)) : null)}
          renderTrigger={() => <Ellipsis size={14} />}
          triggerClassName="rounded-control p-1.5 text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
        />
      </div>
      {showFailed && (
        <ul className="mt-1.5 ml-7 space-y-0.5 text-xs">
          {s.failed.map((f) => (
            <li key={f.path} className="flex gap-2">
              <button type="button" onClick={() => open(f.path)} className="min-w-0 shrink truncate text-left hover:underline">
                {f.path}
              </button>
              <span className="shrink-0 text-muted-foreground">{f.error}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** The citation's 「打开文件」 for a 知识库 passage. */
export function openKnowledge(sourceId: number, path: string, toast: ReturnType<typeof useToast>) {
  void youziApi.kbOpen(sourceId, path).catch((e) => toast(errorText(e), "error"));
}

