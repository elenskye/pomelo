// 柚子 (docs/design.md「柚子」): its pages are 柚子 (the main conversation), 子对话 (Sides.tsx), 定时, 知识库 and 手册.
// The main conversation is one, with no title: one page of days (a date line each), the big pomelo left of the
// input whose face follows what 柚子 is doing and the mood of its last reply. Enter while it writes queues the line,
// ⌘Enter cuts in (conversation.tsx). What a 定时任务 wrote joins it, tagged, with a dot until looked at. A search hit in
// a 子对话 (from ⌘K) opens on 子对话; one in the main conversation scrolls there (loading earlier pages).
// The date at the top opens a month calendar (a dot on days talked; a click jumps to the day); ⌘F finds in the
// whole main conversation; 「想起了」 and Atlas's months jump there too.
import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useLocation, useNavigate } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarDays, ChevronDown, ChevronLeft, ChevronRight, Search } from "@/shared/icons";
import { useSubNav, useSubPage } from "@/app/subpage";
import { usePageContext } from "@/app/pageContext";
import type { Face } from "@/app/Pomelo";
import { pad } from "@/shared/dates";
import { useFit, type Anchor } from "@/shared/fit";
import { useOpenRequest } from "@/shared/open";
import { usePageKeys } from "@/shared/panel";
import { IconButton } from "@/shared/ui";
import { MAIN_KEY, STATUS_KEY, youziApi, useMain, type ChatMessage, type MainInfo } from "./api";
import { BigPomelo } from "./BigPomelo";
import { ChatView } from "./ChatView";
import { useConversation } from "./conversation";
import { KnowledgePage } from "./Knowledge";
import { ModelMenu } from "./ModelMenu";
import { SchedulesPage } from "./Schedules";
import { SidesPage } from "./Sides";
import { HandbookPage } from "./handbook/HandbookPage";
import { sideState } from "./handbook/nav";
import type { TranscriptHandle } from "./Transcript";
import { messagesKey } from "./useChat";

type Sub = "chat" | "sides" | "schedules" | "kb" | "handbook";

/** 柚子's pages. A conversation to open (全局搜索, the 手册's 记忆) goes to 柚子 (a 子对话 on to 子对话); a 定时任务 (the
 *  「做了」 line) to 定时, a knowledge-base source to 知识库. */
export default function YouziPage() {
  const [sub, setSub] = useSubPage<Sub>("youzi");
  useSubNav("youzi", (p) => setSub(p as Sub));
  const location = useLocation();
  const navigate = useNavigate();
  const open = (location.state as { open?: { kind?: string } } | null)?.open;
  const target: Sub | null = open ? (open.kind === "schedule" ? "schedules" : open.kind === "kb" ? "kb" : open.kind === "side" ? "sides" : "chat") : null;
  useEffect(() => {
    if (target && sub !== target) void navigate(`/youzi/${target}`, { replace: true, state: target === "kb" ? null : location.state });
    else if (target === "kb") void navigate(location.pathname, { replace: true, state: null });
  }, [target, sub]); // eslint-disable-line react-hooks/exhaustive-deps
  if (target && sub !== target) return null;
  if (sub === "sides") return <SidesPage />;
  if (sub === "schedules") return <SchedulesPage />;
  if (sub === "kb") return <KnowledgePage />;
  if (sub === "handbook") return <HandbookPage />;
  return <ChatPage />;
}

const FACES: Face[] = ["success", "wink", "surprised", "worried", "sleepy", "idle"];
/** How long the last reply's mood shows. */
const MOOD_MS = 10 * 60_000;
/** After a reply that wrote the 记忆本: 柚子 is seen noting it down for a while. */
const NOTE_MS = 2 * 60_000;
/** 委派出去了 (pomelo-send, 1.3 s): right after a reply delegated. */
const SEND_MS = 1600;
/** When the shown path's last reply last delegated (0: never). */
const sentAt = (shown: ChatMessage[]) => Math.max(0, ...([...shown].reverse().find((m) => m.role === "assistant")?.delegations ?? []).map((d) => stamp(d.createdAt)));
const stamp = (t: string) => Date.parse(t.includes("T") ? t : t.replace(" ", "T") + "Z");

/** The big pomelo's face: what 柚子 is doing in the main conversation, else how its last reply felt, else the hour. */
function pomeloFace(shown: ChatMessage[], busy: boolean, asking: boolean, mood: MainInfo["mood"]): Face {
  const last = [...shown].reverse().find((m) => m.role === "assistant");
  if (asking || last?.asks?.some((a) => a.state === "waiting")) return "wow";
  if (Date.now() - sentAt(shown) < SEND_MS) return "send";
  if (busy) {
    if (last?.state === "streaming" && last.content) return "write";
    if (last?.state === "streaming" && (last.queries?.length || last.reading)) return "search";
    return "thinking";
  }
  if (last?.state === "failed") return "error";
  if (last?.card?.state === "pending" || last?.edit?.state === "pending") return "point";
  if (last?.queries?.some((q) => q.state === "done" && q.records[0]?.kind === "memo") && Date.now() - stamp(last.createdAt) < NOTE_MS) return "note";
  if (mood && FACES.includes(mood[0] as Face) && Date.now() - stamp(mood[1]) < MOOD_MS) return mood[0] as Face;
  const h = new Date().getHours();
  return h >= 23 || h < 6 ? "sleepy" : "idle";
}

const WEEK = "日一二三四五六";

function ChatPage() {
  const qc = useQueryClient();
  const navigate = useNavigate();
  const info = useMain().data;
  const id = info?.id ?? null;
  const transcript = useRef<TranscriptHandle>(null);
  const c = useConversation({ sessionId: id, kind: "main", onStart: () => transcript.current?.toBottom() });
  usePageContext({ module: "youzi", page: "柚子" });
  const status = c.status;
  const [reveal, setReveal] = useState<{ id: number; query: string; key: number } | null>(null);
  const [, tick] = useState(0);
  useEffect(() => {
    const t = setInterval(() => tick((x) => x + 1), 60_000);
    return () => clearInterval(t);
  }, []);
  useEffect(() => void youziApi.kbScan().catch(() => {}), []);

  // a 定时任务 joined something: it shows; looked at for a moment, its dot goes (on the next load)
  useEffect(() => {
    if (id != null) void qc.invalidateQueries({ queryKey: messagesKey(id) });
    void qc.invalidateQueries({ queryKey: MAIN_KEY });
    void qc.invalidateQueries({ queryKey: ["youzi", "main-days"] });
  }, [status?.unseen]); // eslint-disable-line react-hooks/exhaustive-deps
  const unseen = info?.unseen ?? 0;
  useEffect(() => {
    if (!unseen) return;
    const t = setTimeout(() => void youziApi.mainSeen().then(() => Promise.all([qc.invalidateQueries({ queryKey: MAIN_KEY }), qc.invalidateQueries({ queryKey: STATUS_KEY })])), 3000);
    return () => clearTimeout(t);
  }, [unseen, qc]);

  const jump = useCallback((messageId: number, query: string) => setReveal({ id: messageId, query, key: Date.now() }), []);
  /** The month calendar, hung under the date. */
  const [cal, setCal] = useState<Anchor | null>(null);
  /** A hit: in a 子对话 → 子对话; in the main conversation → there (earlier pages load until it is in). */
  const openAt = (sessionId: number, messageId: number | null, query: string) => {
    if (id != null && sessionId !== id) {
      void navigate("/youzi/sides", { state: sideState(sessionId, messageId) });
      return;
    }
    if (messageId != null) setReveal({ id: messageId, query, key: Date.now() });
  };
  // Atlas's month of the main conversation (`kind: "main"`, its first message)
  useOpenRequest((h) => (h.kind === "main" ? jump(h.id, "") : openAt(h.id, h.parent ?? null, "")));
  useEffect(() => {
    if (reveal && !c.saved.some((m) => m.id === reveal.id) && c.more && !c.loading) c.loadMore();
  }, [reveal, c.saved, c.more, c.loading]); // eslint-disable-line react-hooks/exhaustive-deps

  usePageKeys({
    onFind: () => transcript.current?.openFind(),
    onEscape: () => transcript.current?.closeFind(),
  });

  const now = new Date();
  const face = pomeloFace(c.shown, c.busy, !!c.activeHere?.asking, info?.mood ?? null);
  // the send face ends by itself
  const sent = sentAt(c.shown);
  useEffect(() => {
    const left = sent + SEND_MS - Date.now();
    if (left <= 0) return;
    const t = setTimeout(() => tick((x) => x + 1), left + 50);
    return () => clearTimeout(t);
  }, [sent]);
  return (
    <div className="relative flex h-full min-h-0 flex-col overflow-hidden">
      <header data-tauri-drag-region className="yz-top">
        <h1>
          <button
            type="button"
            className="yz-datebtn"
            aria-expanded={!!cal}
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              setCal(cal ? null : { left: r.left, top: r.top, bottom: r.bottom });
            }}
          >
            <CalendarDays size={18} />
            {now.getMonth() + 1} 月 {now.getDate()} 日 <span>· 周{WEEK[now.getDay()]}</span>
            <ChevronDown size={14} />
          </button>
        </h1>
        <div className="flex shrink-0 items-center justify-end gap-2 text-sm">
          <IconButton label="在对话里找" onClick={() => transcript.current?.openFind()}>
            <Search size={16} />
          </IconButton>
          {status && !status.error && <ModelMenu status={status} />}
        </div>
      </header>
      {cal && (
        <MonthCalendar
          at={cal}
          onPick={(day) => {
            setCal(null);
            void youziApi.mainDay(day).then((m) => m != null && jump(m, ""));
          }}
          onClose={() => setCal(null)}
        />
      )}
      {status?.error ? (
        <div className="flex flex-1 items-center justify-center px-16">
          <p className="selectable max-w-xl text-center text-sm text-destructive">{status.error}</p>
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col pb-5">
          <ChatView c={c} kind="main" transcript={transcript} reveal={reveal} findAll={youziApi.mainFind} onJump={jump} aside={<BigPomelo face={face} size={88} />} />
        </div>
      )}
    </div>
  );
}

/** The month calendar under the date (a floating card, fit.ts keeps it in the window): Monday first, a dot on the days
 *  talked; a click jumps to that day. */
function MonthCalendar(props: { at: Anchor; onPick: (day: string) => void; onClose: () => void }) {
  const today = new Date();
  const [at, setAt] = useState({ y: today.getFullYear(), m: today.getMonth() });
  const month = `${at.y}-${pad(at.m + 1)}`;
  const days = useQuery({ queryKey: ["youzi", "main-days", month], queryFn: () => youziApi.mainDays(month), staleTime: 0, refetchOnMount: "always" }).data ?? [];
  const box = useRef<HTMLDivElement>(null);
  const place = useFit(box, props.at);
  const close = useRef(props.onClose);
  close.current = props.onClose;
  useEffect(() => {
    const outside = (e: MouseEvent) => {
      const t = e.target as Element;
      if (!box.current?.contains(t) && !t.closest(".yz-datebtn")) close.current();
    };
    const key = (e: KeyboardEvent) => e.key === "Escape" && close.current();
    document.addEventListener("mousedown", outside);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("mousedown", outside);
      document.removeEventListener("keydown", key);
    };
  }, []);
  const first = (new Date(at.y, at.m, 1).getDay() + 6) % 7;
  const count = new Date(at.y, at.m + 1, 0).getDate();
  const isNow = at.y === today.getFullYear() && at.m === today.getMonth();
  const move = (d: number) => setAt(({ y, m }) => ({ y: m + d < 0 ? y - 1 : m + d > 11 ? y + 1 : y, m: (m + d + 12) % 12 }));
  return createPortal(
    <div ref={box} role="dialog" aria-label="月历" className="yz-cal pm-float animate-pop-in" style={place} data-hand="card" data-seed={1614} data-amp="0.8">
      <div className="yz-cal-h">
        <IconButton label="上个月" onClick={() => move(-1)}>
          <ChevronLeft size={16} />
        </IconButton>
        <b>
          {at.y} 年 {at.m + 1} 月
        </b>
        <IconButton label="下个月" disabled={isNow} onClick={() => move(1)}>
          <ChevronRight size={16} />
        </IconButton>
      </div>
      <div className="yz-cal-w">
        {"一二三四五六日".split("").map((w) => (
          <span key={w}>{w}</span>
        ))}
      </div>
      <div className="yz-cal-g">
        {Array.from({ length: first }, (_, i) => (
          <span key={`e${i}`} />
        ))}
        {Array.from({ length: count }, (_, i) => {
          const day = `${month}-${pad(i + 1)}`;
          const has = days.includes(day);
          const cls = [has ? "has" : "", isNow && i + 1 === today.getDate() ? "today" : ""].filter(Boolean).join(" ");
          return (
            <button key={day} type="button" className={cls} disabled={!has} onClick={() => props.onPick(day)}>
              {i + 1}
            </button>
          );
        })}
      </div>
    </div>,
    document.body,
  );
}
