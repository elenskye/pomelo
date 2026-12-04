// 问柚子 小窗 (2.0 P3): a column on the right of any page (⌘J / the 柚子瓣; not on the 柚子 page) holding a temp session
// (Rust talk.rs, slot "side"): 柚子 with its persona, data and cards, apart from the main conversation. 新对话 clears it,
// 存成子对话 keeps it as a 子对话 (opened there). Above the input a pill names the page (or the open / picked records);
// it goes with the next question unless × — ids only, Rust fetches the content under its rules (芝麻开门 sends nothing).
// Skills can be asked for here too (「/名称」, 联网), and the 知识库 button works as on the page.
import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Bird, FolderPlus, Globe, MapPin, SquarePen, X } from "@/shared/icons";
import { moduleLabel } from "@/app/modules";
import { payload, pillText, type PageContext } from "@/app/pageContext";
import { useTabs } from "@/app/tabs";
import { errorText, useToast } from "@/shared/feedback";
import { IconButton } from "@/shared/ui";
import { SIDES_KEY, WEB_SKILL, onLocal, youziApi, useTemplates, type Query } from "./api";
import { Composer, toolClass } from "./Composer";
import { useConversation } from "./conversation";
import { SkillChips } from "./Plugins";
import { openFile } from "./Files";
import { RememberDialog } from "./Memory";
import { IssueNotice } from "./ModelMenu";
import { KnowledgeButton } from "./Knowledge";
import { useYouziNav } from "./handbook/nav";
import { Transcript, type TranscriptHandle } from "./Transcript";
import { PrepNotices, messagesKey } from "./useChat";

export const TEMP_KEY = (slot: "side" | "capture") => ["youzi", "temp", slot];

export function SideChat(props: { context: PageContext | null; floating: boolean; leaving?: boolean; ask?: { text: string; n: number } | null; onClose: () => void }) {
  const qc = useQueryClient();
  const toast = useToast();
  const tabs = useTabs();
  const templates = useTemplates().data ?? [];
  const temp = useQuery({ queryKey: TEMP_KEY("side"), queryFn: () => youziApi.temp("side") });
  const transcript = useRef<TranscriptHandle>(null);
  const go = useYouziNav();
  const c = useConversation({ sessionId: temp.data ?? null, kind: "temp", onStart: () => transcript.current?.toBottom() });
  const status = c.status;
  /** The pill × : this context (by its contents) stays out until the page says something else. */
  const [dropped, setDropped] = useState<string | null>(null);
  const ctxKey = props.context ? JSON.stringify(props.context) : null;
  useEffect(() => setDropped((d) => (d === ctxKey ? d : null)), [ctxKey]);
  const pill = props.context && ctxKey !== dropped ? pillText(props.context, props.context.module === "home" ? "首页" : props.context.module === "settings" ? "设置" : moduleLabel(props.context.module)) : null;
  const web = c.ask.skills.find((s) => s.key === WEB_SKILL);
  const fail = (e: unknown) => toast(errorText(e), "error");

  const send = (text: string) => {
    const page: { ctx: ReturnType<typeof payload>; shown: Query } | null = pill && props.context ? { ctx: payload(props.context), shown: { module: props.context.module, label: pill, state: "ok", result: "", records: [] } } : null;
    return c.send(text, page);
  };
  // a question from the 柚子瓣: asked here once the temp session is there
  const [asking, setAsking] = useState<string | null>(null);
  useEffect(() => {
    if (props.ask) setAsking(props.ask.text);
  }, [props.ask?.n]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (asking == null || c.current == null || c.busy) return;
    setAsking(null);
    void send(asking);
  });

  const clear = () =>
    void youziApi.tempClear("side").then(async () => {
      await qc.invalidateQueries({ queryKey: TEMP_KEY("side") });
      await qc.invalidateQueries({ queryKey: messagesKey(c.current) });
      setTimeout(() => c.composer.current?.focus());
    }, fail);
  const keep = () =>
    void youziApi.tempKeep("side").then(async (id) => {
      await Promise.all([qc.invalidateQueries({ queryKey: TEMP_KEY("side") }), qc.invalidateQueries({ queryKey: SIDES_KEY })]);
      tabs.open("/youzi/sides", { open: { module: "youzi", kind: "side", id, title: "", detail: null, parent: null, day: null, amount: null, currency: null, flow: null } });
    }, fail);
  const empty = c.saved.length === 0 && !c.live;
  const issue = onLocal(status) ? status!.local.issue : null;

  return (
    <aside
      aria-label="问柚子"
      // grows out of the top bar's 问柚子 and shrinks back into it (motion part chat-pop); a hand-drawn card like the
      // detail panel (its edge and paper are the painted layer: frame.css .pm-sidechat)
      className={`pm-chat-pop pm-sidechat ${props.leaving ? "is-closing" : "is-open"} flex w-[380px] shrink-0 flex-col ${props.floating ? "is-floating absolute inset-y-3.5 right-4 z-20" : "relative mr-4 ml-1"}`}
      data-hand="card"
      data-seed="1530"
      data-amp="0.8"
    >
      <header className="flex h-14 shrink-0 items-end gap-1.5 px-4 pb-3">
        <Bird size={16} className="mb-1.5 shrink-0" style={{ color: "var(--module-youzi)" }} />
        <span className="mb-1 min-w-0 flex-1 truncate font-bold">问柚子</span>
        <IconButton label="存成子对话" disabled={empty || c.busy} onClick={keep}>
            <FolderPlus size={15} />
          </IconButton>
        <IconButton label="新对话" disabled={empty || c.busy} onClick={clear}>
            <SquarePen size={15} />
          </IconButton>
        <IconButton label="关上" onClick={props.onClose}>
            <X size={16} />
          </IconButton>
      </header>
      {status?.error ? (
        <p className="selectable flex-1 px-6 pt-10 text-center text-sm text-destructive">{status.error}</p>
      ) : (
        <>
          <Transcript
            onAskFollowUp={c.followUp}
            ref={transcript}
            compact
            sessionKey={`temp-${c.current}`}
            messages={c.shown}
            busy={c.busy}
            empty={null}
            onEdit={(m, text) => void c.versionRun(m, text)}
            onRegenerate={(m) => void c.versionRun(m, null)}
            onSwitch={c.switchVersion}
            onOpenFile={(id) => openFile(id, toast)}
            onStop={c.stop}
          />
          <div className="space-y-2 px-4 pt-2 pb-4">
            {issue && <IssueNotice issue={issue} />}
            <PrepNotices prep={c.prep} />
            <Composer
              ref={c.composer}
              draftKey={`temp:${c.current}`}
              busy={c.busy}
              templates={templates}
              onManageTemplates={() => go.handbook("manage", "templates")}
              skills={c.ask.usable}
              onAskSkill={c.ask.toggle}
              tools={
                <>
                  {web?.enabled && (
                    <button
                      type="button"
                      aria-pressed={c.ask.asked.includes(WEB_SKILL)}
                      onClick={() => c.ask.toggle(WEB_SKILL)}
                      className={`${toolClass} ${c.ask.asked.includes(WEB_SKILL) ? "bg-accent text-accent-foreground" : ""}`}
                    >
                      <Globe size={14} /> 联网
                    </button>
                  )}
                  <KnowledgeButton kb={c.knowledge} plan={null} onManage={go.kb} />
                </>
              }
              chips={
                (pill || c.ask.asked.length > 0) && (
                  <div className="flex flex-wrap gap-1.5 px-3 pt-2.5">
                    <SkillChips skills={c.ask.skills} asked={c.ask.asked} onRemove={c.ask.toggle} />
                    {pill && (
                      <span className="flex max-w-full items-center gap-1 rounded-full bg-accent py-0.5 pr-1 pl-2 text-xs text-accent-foreground">
                        <MapPin size={12} className="shrink-0" />
                        <span className="truncate">{pill}</span>
                        <button
                          type="button"
                          aria-label="这次不带"
                          onClick={() => setDropped(ctxKey)}
                          className="shrink-0 rounded-full p-0.5 outline-none hover:bg-black/5 focus-visible:ring-2 focus-visible:ring-ring dark:hover:bg-white/10"
                        >
                          <X size={12} />
                        </button>
                      </span>
                    )}
                  </div>
                )
              }
              onSend={send}
              onStop={c.stop}
            />
          </div>
        </>
      )}
      {c.remember && <RememberDialog entries={c.remember.entries} projects={[]} projectId={null} onSave={c.saveRemember} onClose={() => c.setRemember(null)} />}
    </aside>
  );
}
