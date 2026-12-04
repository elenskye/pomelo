// 柚子 (2.0 P3, docs/design.md「柚子」): its pages are 柚子 (the main conversation), 子对话 (Sides.tsx), 定时, 知识库 and 手册.
// The main conversation is one, with no title: a spiral notepad of days (a date line each), the big pomelo left of the
// input whose face follows what 柚子 is doing and the mood of its last reply. Enter while it writes queues the line,
// ⌘Enter cuts in (conversation.tsx). What a 定时任务 wrote joins it, tagged, with a dot until looked at. A search hit in
// a 子对话 (here or from ⌘K) opens on 子对话; one in the main conversation scrolls there (loading earlier pages).
import { useEffect, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { useQueryClient } from "@tanstack/react-query";
import { Search } from "@/shared/icons";
import { useSubNav, useSubPage } from "@/app/subpage";
import type { Face } from "@/app/Pomelo";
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

/** The big pomelo's face: what 柚子 is doing in the main conversation, else how its last reply felt, else the hour. */
function pomeloFace(shown: ChatMessage[], busy: boolean, asking: boolean, mood: MainInfo["mood"]): Face {
  const last = [...shown].reverse().find((m) => m.role === "assistant");
  if (asking || last?.asks?.some((a) => a.state === "waiting")) return "wow";
  if (busy) {
    if (last?.state === "streaming" && last.content) return "write";
    if (last?.state === "streaming" && (last.queries?.length || last.reading)) return "search";
    return "thinking";
  }
  if (last?.state === "failed") return "error";
  if (last?.card?.state === "pending" || last?.edit?.state === "pending") return "point";
  if (mood && FACES.includes(mood[0] as Face) && Date.now() - Date.parse(mood[1].includes("T") ? mood[1] : mood[1].replace(" ", "T") + "Z") < MOOD_MS) return mood[0] as Face;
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
  }, [status?.unseen]); // eslint-disable-line react-hooks/exhaustive-deps
  const unseen = info?.unseen ?? 0;
  useEffect(() => {
    if (!unseen) return;
    const t = setTimeout(() => void youziApi.mainSeen().then(() => Promise.all([qc.invalidateQueries({ queryKey: MAIN_KEY }), qc.invalidateQueries({ queryKey: STATUS_KEY })])), 3000);
    return () => clearTimeout(t);
  }, [unseen, qc]);

  /** A hit: in a 子对话 → 子对话; in the main conversation → there (earlier pages load until it is in). */
  const openAt = (sessionId: number, messageId: number | null, query: string) => {
    if (id != null && sessionId !== id) {
      void navigate("/youzi/sides", { state: { open: { module: "youzi", kind: "side", id: sessionId, title: "", detail: null, parent: messageId, day: null, amount: null, currency: null, flow: null } } });
      return;
    }
    if (messageId != null) setReveal({ id: messageId, query, key: Date.now() });
  };
  useOpenRequest((h) => openAt(h.id, h.parent ?? null, ""));
  useEffect(() => {
    if (reveal && !c.saved.some((m) => m.id === reveal.id) && c.more && !c.loading) c.loadMore();
  }, [reveal, c.saved, c.more, c.loading]); // eslint-disable-line react-hooks/exhaustive-deps

  usePageKeys({
    onFind: () => transcript.current?.openFind(),
    onEscape: () => transcript.current?.closeFind(),
  });

  const now = new Date();
  const face = pomeloFace(c.shown, c.busy, !!c.activeHere?.asking, info?.mood ?? null);
  return (
    <div className="flex h-full min-h-0 flex-col overflow-hidden">
      <header data-tauri-drag-region className="yz-top">
        <h1 className="pointer-events-none">
          {now.getMonth() + 1} 月 {now.getDate()} 日 <span>· 周{WEEK[now.getDay()]}</span>
        </h1>
        <div className="flex shrink-0 items-center justify-end gap-2 text-sm">
          <IconButton label="在对话里找" onClick={() => transcript.current?.openFind()}>
            <Search size={16} />
          </IconButton>
          {status && !status.error && <ModelMenu status={status} />}
        </div>
      </header>
      {status?.error ? (
        <div className="flex flex-1 items-center justify-center px-16">
          <p className="selectable max-w-xl text-center text-sm text-destructive">{status.error}</p>
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col pb-5">
          <ChatView c={c} kind="main" transcript={transcript} reveal={reveal} aside={<BigPomelo face={face} size={88} />} />
        </div>
      )}
    </div>
  );
}
