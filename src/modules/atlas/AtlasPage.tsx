// Atlas: 柚子's 年度总结 as a 年度小报 (requirements「Atlas（年度总结）」; the designs come frozen from visual-atelier, designs.ts).
// Three views on one page (the header's 「全部年份」 goes back):
// - the years: one cover a year, in a row that scrolls sideways; a cover is its newest run and a click opens that one.
//   The design the run is drawn with draws the cover too (`design.cover`, Tabloid 1.0.2 on: the year, the design's name
//   and version, 「截至某日」); a design without one gets the plain printed card. Under it 时间穿梭 goes to the year's view;
// - a year: every run ever written for it (a year done again — 补做 — is one more run, older ones stay), newest first,
//   each a cover; a click opens it, × deletes it (Rust atlas_delete, undoable: no AI tool, no schedule can);
// - 样式: every design the app carries, newest first; a click draws the newest run drawn with it (or, with none, the
//   newest run there is) with that design, to look at it. A run is drawn with the newest release of the line it was made
//   for (designs.ts `resolve`: a patch replaces the earlier ones, so 1.0.0 and 1.0.1 runs show as 1.0.2).
// 立即运行 writes this year up to today; 补做 writes a past year. The 小报 opens over the desk (Journey.tsx).
// Its second page is its 手册: 年度总结's 预设, prompts and flow (handbook/AssistantBook.tsx).
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { moduleById } from "@/app/modules";
import { useSubNav, useSubPage } from "@/app/subpage";
import { usePageContext } from "@/app/pageContext";
import { useTabs } from "@/app/tabs";
import { AssistantBook } from "@/modules/youzi/handbook/AssistantBook";
import { errorText, useConfirm, useToast } from "@/shared/feedback";
import { reducedMotion } from "@/shared/hand";
import { ChevronLeft, ChevronRight, Play, Plus, TimeTravel, X } from "@/shared/icons";
import { api as ipc } from "@/shared/ipc";
import { useOpenRequest, type Hit } from "@/shared/open";
import { Button, EmptyState, IconButton, PageHeader } from "@/shared/ui";
import { ATLAS_KEY, atlasApi, OVERVIEW_KEY, useAtlasOverview, type Entry } from "./api";
import { designLabel, designList, loadDesign, resolve, type Design } from "./designs";
import { Journey } from "./Journey";
import "./atlas.css";

/** A record of the 小报 (`note:12`) → the module page that shows it and what it asks for. */
const RECORDS: Record<string, [module: string, kind: string]> = { note: ["notes", "note"], goal: ["todo", "goal"], trip: ["packing", "trip"], offer: ["jobs", "job"], day: ["days", "day"], book: ["books", "book"], film: ["films", "film"], course: ["drawing", "course"], talk: ["youzi", "session"], game: ["games", "game"], article: ["articles", "article"] };

const md = (d: string) => `${Number(d.slice(5, 7))} 月 ${Number(d.slice(8, 10))} 日`;
/** The local day a run was written. */
function wrote(e: Entry) {
  const t = new Date(e.createdAt);
  return `${t.getFullYear()} 年 ${t.getMonth() + 1} 月 ${t.getDate()} 日`;
}
const span = (e: Entry) => (e.until ? `截至 ${md(e.until)}` : "全年");
const told = (e: Entry) => (e.scenes ? `${e.scenes} 幕` : "各幕没写成");
const TILTS = [-2, 1.5, -1];

type View = { at: "years" } | { at: "year"; year: string } | { at: "designs" };

/** A design (designs.ts `resolve`), once loaded. */
function useDesign(key: string) {
  const [design, setDesign] = useState<Design | null>(null);
  useEffect(() => {
    let gone = false;
    void loadDesign(key)
      .then((d) => !gone && setDesign(d))
      .catch(() => {});
    return () => void (gone = true);
  }, [key]);
  return design;
}

/** A run's cover as its design draws it (`design` is the run's; the year, `until` for 「截至某日」); `stack` slips a
 *  sheet under it (the year has more runs). Until the design is loaded, or for one that draws no cover: a plain
 *  printed card with the year and the design's name. */
function Cover(props: { design: string; year: string; until: string | null; stack?: boolean; tilt: number }) {
  const design = useDesign(props.design);
  // made once per look: each call numbers its pictures' ids anew
  const html = useMemo(() => design?.cover?.({ year: props.year, until: props.until }) ?? null, [design, props.year, props.until]);
  return (
    <span className="atlas-cover" style={{ "--tilt": `${props.tilt}deg` } as React.CSSProperties}>
      {props.stack && <span className="atlas-cover-under" aria-hidden />}
      {html ? (
        <span className="atlas-cover-art" aria-hidden dangerouslySetInnerHTML={{ __html: html }} />
      ) : (
        <>
          <span className="atlas-cover-paper" aria-hidden />
          <span className="atlas-cover-name">柚子的年度小报</span>
          <span className="atlas-cover-year">{props.year}</span>
          <span className="atlas-cover-bar" aria-hidden />
          {props.until && <span className="atlas-cover-stamp">截至 {md(props.until)}</span>}
          <span className="atlas-cover-foot">{designLabel(props.design)}</span>
        </>
      )}
    </span>
  );
}

/** A row that scrolls sideways: two fingers, a mouse wheel (up / down moves it too), or the arrows at its ends. */
function Strip(props: { label: string; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const [more, setMore] = useState({ left: false, right: false });
  const measure = useCallback(() => {
    const el = ref.current;
    if (!el) return;
    const next = { left: el.scrollLeft > 4, right: el.scrollLeft + el.clientWidth < el.scrollWidth - 4 };
    setMore((old) => (old.left === next.left && old.right === next.right ? old : next));
  }, []);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (Math.abs(e.deltaY) <= Math.abs(e.deltaX) || el.scrollWidth <= el.clientWidth) return;
      e.preventDefault();
      el.scrollLeft += e.deltaY;
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    return () => {
      el.removeEventListener("wheel", onWheel);
      watch.disconnect();
    };
  }, [measure]);
  // what's in the row changed
  useEffect(measure);
  const go = (dir: number) => {
    const el = ref.current;
    el?.scrollBy({ left: dir * Math.max(200, el.clientWidth * 0.7), behavior: reducedMotion() ? "auto" : "smooth" });
  };
  return (
    <div className="atlas-strip-wrap">
      <div ref={ref} className="atlas-strip" role="list" aria-label={props.label} onScroll={measure}>
        {props.children}
      </div>
      {more.left && (
        <span className="atlas-strip-go is-left">
          <IconButton label="往左" onClick={() => go(-1)}>
            <ChevronLeft size={16} />
          </IconButton>
        </span>
      )}
      {more.right && (
        <span className="atlas-strip-go is-right">
          <IconButton label="往右" onClick={() => go(1)}>
            <ChevronRight size={16} />
          </IconButton>
        </span>
      )}
    </div>
  );
}

export default function AtlasPage() {
  const m = moduleById("atlas");
  const qc = useQueryClient();
  const toast = useToast();
  const tabs = useTabs();
  const [confirm, confirmDialog] = useConfirm();
  const { data: o } = useAtlasOverview();
  const [open, setOpen] = useState<{ id: number; desk: boolean; design?: string } | null>(null);
  const [view, setView] = useState<View>({ at: "years" });
  const [sub, setSub] = useSubPage<"years" | "handbook">("atlas");
  useSubNav("atlas", (p) => setSub(p as "years" | "handbook"));
  usePageContext({ module: "atlas", page: m.subs?.find((s) => s.value === sub)?.label ?? null });
  // 首页's envelope (kind "envelope": the envelope first) and anything else that names a run (from the 手册 too)
  useOpenRequest((h) => {
    setSub("years");
    setOpen({ id: h.id, desk: h.kind === "envelope" });
  });
  // testing in the real window without clicking (docs/testing.md「真实窗口」): the setting `dev.atlas` names a run to
  // open once, like `dev.open` names the page
  useEffect(() => {
    void ipc
      .settingsGet<unknown>("dev.atlas")
      .then((v) => {
        if (typeof v !== "number") return;
        void ipc.settingsSet("dev.atlas", null).catch(() => {});
        setOpen({ id: v, desk: false });
      })
      .catch(() => {});
    // `dev.atlasRun` (docs/testing.md「Atlas」真模型): `true` writes this year up to today, "2025" 补做 that year, once
    void ipc
      .settingsGet<unknown>("dev.atlasRun")
      .then((v) => {
        if (v !== true && typeof v !== "string") return;
        void ipc.settingsSet("dev.atlasRun", null).catch(() => {});
        void atlasApi.run(v === true ? null : v).catch(() => {});
      })
      .catch(() => {});
    // `dev.atlasView`: "designs" or a year, the view to start on
    void ipc
      .settingsGet<unknown>("dev.atlasView")
      .then((v) => {
        if (typeof v !== "string") return;
        void ipc.settingsSet("dev.atlasView", null).catch(() => {});
        setView(v === "designs" ? { at: "designs" } : { at: "year", year: v });
      })
      .catch(() => {});
  }, []);

  if (sub === "handbook")
    return (
      <div className="flex h-full min-h-0 flex-col">
        <PageHeader title={m.label} />
        <div className="flex min-h-0 flex-1 flex-col px-8">
          <div className="-mx-1 -mt-1 min-h-0 flex-1 overflow-y-auto p-1">
            <div className="mx-auto max-w-3xl py-5 text-sm">
              <AssistantBook id="atlas" presets />
            </div>
          </div>
        </div>
      </div>
    );
  if (!o) return <div className="flex h-full flex-col"><PageHeader title={m.label} /></div>;
  const thisYear = o.today.slice(0, 4);
  const newest = (a: Entry, b: Entry) => b.createdAt.localeCompare(a.createdAt) || b.id - a.id;
  const byYear = new Map<string, Entry[]>();
  for (const e of [...o.entries].sort(newest)) byYear.set(e.year, [...(byYear.get(e.year) ?? []), e]);
  // every year with a run or with records, newest first; this year always
  const years = [...new Set([thisYear, ...byYear.keys(), ...o.years.map((y) => y.year)])].filter((y) => y <= thisYear).sort((a, b) => b.localeCompare(a));
  const records = new Map(o.years.map((y) => [y.year, y.records]));
  // a year whose last run was deleted has no view of its own any more
  const at: View = view.at === "year" && !byYear.has(view.year) && o.writing !== view.year ? { at: "years" } : view;
  const runs = at.at === "year" ? (byYear.get(at.year) ?? []) : [];
  const refresh = () => void qc.invalidateQueries({ queryKey: ATLAS_KEY });

  const run = async (y: string) => {
    const now = y === thisYear;
    const again = byYear.has(y);
    const ok = await confirm({ title: now ? `写 ${y} 年到今天？` : again ? `再做一份 ${y} 年？` : `补做 ${y} 年？`, confirmLabel: "开始写" });
    if (!ok) return;
    try {
      await atlasApi.run(now ? null : y);
      toast("柚子开始写了");
      void qc.invalidateQueries({ queryKey: OVERVIEW_KEY });
    } catch (e) {
      toast(errorText(e), "error");
    }
  };
  const remove = async (e: Entry) => {
    const ok = await confirm({ title: `删除 ${wrote(e)} 写的这一份？`, message: `${e.year} 年 · ${span(e)} · ${told(e)}。`, confirmLabel: "删除", danger: true });
    if (!ok) return;
    try {
      await atlasApi.remove(e.id);
      refresh();
    } catch (err) {
      toast(errorText(err), "error");
    }
  };
  const openRecord = (key: string) => {
    const [kind, id] = key.split(":");
    // a month of the main conversation (`talk:m<its first message>`): 柚子 opens there
    if (kind === "talk" && id?.startsWith("m")) {
      const hit: Hit = { module: "youzi", kind: "main", id: Number(id.slice(1)), title: "", detail: null, parent: null, day: null, amount: null, currency: null, flow: null };
      return void tabs.open("/youzi", { open: hit });
    }
    // a made module's item (`list/3:41`) or course (`progress/2:21`), Tabloid 1.1.0
    const made = /^(list|progress)\/\d+$/.exec(kind);
    const to = made ? ([kind, made[1] === "list" ? "list_item" : "progress_course"] as [string, string]) : RECORDS[kind];
    if (!to || !Number(id)) return;
    const hit: Hit = { module: to[0], kind: to[1], id: Number(id), title: "", detail: null, parent: null, day: null, amount: null, currency: null, flow: null };
    tabs.open(`/${to[0]}`, { open: hit });
  };

  const total = o.entries.length;
  const back = (
    <Button variant="ghost" onClick={() => setView({ at: "years" })}>
      <ChevronLeft size={14} /> 全部年份
    </Button>
  );
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader
        title={at.at === "year" ? `${m.label} · ${at.year} 年` : at.at === "designs" ? `${m.label} · 样式` : m.label}
        right={
          <span className="flex items-center justify-end gap-3">
            {at.at === "years" ? (
              <>
                {total > 0 && (
                  <span className="pointer-events-none">
                    <b className="text-base text-foreground">{byYear.size}</b> 年 · <b className="text-base text-foreground">{total}</b> 份
                  </span>
                )}
                <Button variant="ghost" onClick={() => setView({ at: "designs" })}>
                  样式
                </Button>
                <Button variant="primary" disabled={!!o.writing} onClick={() => void run(thisYear)}>
                  <Play size={14} /> 立即运行
                </Button>
              </>
            ) : at.at === "year" ? (
              <>
                {back}
                <Button disabled={!!o.writing} onClick={() => void run(at.year)}>
                  <Plus size={14} /> 再做一份
                </Button>
              </>
            ) : (
              back
            )}
          </span>
        }
      />
      <div className="-mx-1 -mt-1 min-h-0 flex-1 overflow-y-auto p-1">
        {at.at === "years" && (
          <>
            {total === 0 && !o.writing && <EmptyState title="还没有年度小报" />}
            <Strip label="每一年的年度小报">
              {years.map((y, i) => {
                const list = byYear.get(y) ?? [];
                const latest = list[0];
                const writing = o.writing === y;
                return (
                  <div key={y} role="listitem" className="atlas-item">
                    {latest ? (
                      <button type="button" className="pm-press" aria-label={`翻开 ${y} 年最新的一份`} onClick={() => setOpen({ id: latest.id, desk: false })}>
                        <Cover design={latest.design} year={y} until={latest.until} stack={list.length > 1} tilt={TILTS[i % 3]} />
                      </button>
                    ) : (
                      <span className="atlas-cover is-none">{writing ? "正在写…" : "还没写"}</span>
                    )}
                    <div className="mt-3 font-bold tabular-nums">{y} 年</div>
                    <div className="text-xs whitespace-nowrap text-muted-foreground">{latest ? `${span(latest)} · ${told(latest)}` : records.get(y) ? `有 ${records.get(y)} 条记录` : "还没有记录"}</div>
                    <div className="mt-2 flex h-9 items-center gap-1">
                      {latest ? (
                        <>
                          <IconButton label={`时间穿梭：${y} 年做过的 ${list.length} 份`} tip="时间穿梭" onClick={() => setView({ at: "year", year: y })}>
                            <TimeTravel size={20} />
                          </IconButton>
                          <span className="text-xs text-muted-foreground tabular-nums">{writing ? "柚子在写…" : `${list.length} 份`}</span>
                        </>
                      ) : writing ? (
                        <span className="text-sm text-muted-foreground">柚子在写…</span>
                      ) : (
                        <Button disabled={!!o.writing} onClick={() => void run(y)}>
                          {y === thisYear ? "写到今天" : "补做这一年"}
                        </Button>
                      )}
                    </div>
                  </div>
                );
              })}
            </Strip>
          </>
        )}
        {at.at === "year" && (
          <Strip label={`${at.year} 年做过的每一份`}>
            {o.writing === at.year && (
              <div role="listitem" className="atlas-item is-run">
                <span className="atlas-cover is-none">正在写…</span>
                <div className="mt-3 text-sm text-muted-foreground">柚子在写…</div>
              </div>
            )}
            {runs.map((e, i) => (
              <div key={e.id} role="listitem" className="atlas-item is-run">
                <button type="button" className="pm-press" aria-label={`翻开 ${wrote(e)} 写的这一份`} onClick={() => setOpen({ id: e.id, desk: false })}>
                  <Cover design={e.design} year={e.year} until={e.until} tilt={TILTS[i % 3]} />
                </button>
                <div className="mt-3 flex items-center justify-between gap-1">
                  <span className="font-bold whitespace-nowrap tabular-nums">{wrote(e)}</span>
                  <IconButton label={`删除 ${wrote(e)} 写的这一份`} tip="删除" danger onClick={() => void remove(e)}>
                    <X size={14} />
                  </IconButton>
                </div>
                <div className="text-xs text-muted-foreground">
                  {span(e)} · {told(e)}
                </div>
                <div className="truncate text-xs text-muted-foreground">{e.modelName}</div>
                {e.error && <div className="selectable mt-1 text-xs leading-5 text-destructive">{e.error}</div>}
              </div>
            ))}
          </Strip>
        )}
        {at.at === "designs" && (
          <Strip label="Atlas 的每一版样式">
            {designList().map((d, i) => {
              // the runs drawn with it: made for it, or for an earlier patch of its line
              const made = o.entries.filter((e) => resolve(e.design) === d.key).sort(newest);
              // looked at with the newest run made for it, else with the newest run there is
              const sample = made[0] ?? [...o.entries].sort(newest)[0];
              return (
                <div key={d.key} role="listitem" className="atlas-item is-design">
                  <button type="button" className="pm-press" disabled={!sample} aria-label={`用 ${designLabel(d.key)} 翻开一份看看`} onClick={() => sample && setOpen({ id: sample.id, desk: false, design: d.key })}>
                    <Cover design={d.key} year={sample?.year ?? thisYear} until={null} tilt={TILTS[i % 3]} />
                  </button>
                  <div className="mt-3 font-bold tabular-nums">
                    {designLabel(d.key)}
                    {d.key === resolve(o.design) && <span className="ml-2 text-xs font-normal text-muted-foreground">在用</span>}
                  </div>
                  <div className="text-xs text-muted-foreground">
                    {d.frozen ? `${d.frozen} 定稿 · ` : ""}
                    {made.length ? `${made.length} 份` : "还没用过"}
                  </div>
                  {d.note && <p className="mt-1 text-xs leading-5 text-muted-foreground">{d.note}</p>}
                </div>
              );
            })}
          </Strip>
        )}
      </div>
      {open && <Journey key={`${open.id}:${open.design ?? ""}`} id={open.id} desk={open.desk} design={open.design} onOpenRecord={openRecord} onClose={() => setOpen(null)} />}
      {confirmDialog}
    </div>
  );
}
