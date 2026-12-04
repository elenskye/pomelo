// 速记小窗 · 问柚子 (Rust capture.rs, 2.0 P3): chats right in the window, in a temp session of its own (slot "capture":
// 柚子's persona, data and cards, apart from the main conversation); 新对话 throws it away, 存成子对话 keeps it as a
// 子对话 and opens it in the main window. Records a reply links open in the main window. Loaded only when the tab is
// (it brings 柚子's Markdown).
import { useEffect, useRef, type Ref } from "react";
import { createPortal } from "react-dom";
import { MemoryRouter, useLocation, useNavigate } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Send, Square, SquarePen } from "@/shared/icons";
import { errorText, useToast } from "@/shared/feedback";
import { Button, IconButton, TextArea } from "@/shared/ui";
import { onLocal } from "@/modules/youzi/api";
import { useConversation } from "@/modules/youzi/conversation";
import { RememberDialog } from "@/modules/youzi/Memory";
import { openFile } from "@/modules/youzi/Files";
import { IssueNotice, ModelMenu } from "@/modules/youzi/ModelMenu";
import { Transcript, type TranscriptHandle } from "@/modules/youzi/Transcript";
import { PrepNotices } from "@/modules/youzi/useChat";
import { captureApi } from "./api";

const CHAT_KEY = ["capture", "chat"];

type Props = {
  text: string;
  onText: (text: string) => void;
  inputRef: Ref<HTMLTextAreaElement>;
  /** The header's place for the model menu. */
  slot: HTMLElement | null;
};

export default function CaptureChat(props: Props) {
  return (
    <MemoryRouter>
      <Forward />
      <Chat {...props} />
    </MemoryRouter>
  );
}

/** A record opened from the transcript (it navigates, as on the 柚子 page) goes to the main window. */
function Forward() {
  const loc = useLocation();
  const navigate = useNavigate();
  const toast = useToast();
  const hit = (loc.state as { open?: unknown } | null)?.open;
  useEffect(() => {
    if (!hit) return;
    void navigate("/", { replace: true, state: null });
    captureApi.open(loc.pathname, hit).catch((e) => toast(errorText(e), "error"));
  }, [hit]); // eslint-disable-line react-hooks/exhaustive-deps
  return null;
}

function Chat(props: Props) {
  const qc = useQueryClient();
  const toast = useToast();
  const chat = useQuery({ queryKey: CHAT_KEY, queryFn: captureApi.chat });
  const transcript = useRef<TranscriptHandle>(null);
  const c = useConversation({ sessionId: chat.data?.id ?? null, kind: "temp", onStart: () => transcript.current?.toBottom() });
  const { status, busy } = c;
  const talking = c.shown.length > 0;
  const issue = onLocal(status) ? status!.local.issue : null;

  // the window is taller while there's a conversation (and back when the tab goes)
  useEffect(() => void captureApi.fit(talking).catch(() => {}), [talking]);
  useEffect(() => () => void captureApi.fit(false).catch(() => {}), []);

  const send = async () => {
    const text = props.text.trim();
    if (!text || busy) return;
    props.onText("");
    if (!(await c.send(text))) props.onText(text);
  };
  const clear = () =>
    void captureApi.chatClear().then(
      () => qc.invalidateQueries({ queryKey: CHAT_KEY }),
      (e) => toast(errorText(e), "error"),
    );
  const keep = () =>
    void captureApi.chatKeep().then(
      () => qc.invalidateQueries({ queryKey: CHAT_KEY }),
      (e) => toast(errorText(e), "error"),
    );

  return (
    <>
      {props.slot && status && !status.error && createPortal(<ModelMenu status={status} />, props.slot)}
      <div className="flex min-h-0 flex-1 flex-col gap-2">
        {status?.error ? (
          <p className="selectable flex-1 px-2 pt-6 text-center text-sm text-destructive">{status.error}</p>
        ) : (
          talking && (
            <Transcript
              ref={transcript}
              compact
              sessionKey={`capture-${c.current}`}
              messages={c.shown}
              busy={busy}
              onAskFollowUp={c.followUp}
              empty={null}
              onEdit={(m, text) => void c.versionRun(m, text)}
              onRegenerate={(m) => void c.versionRun(m, null)}
              onSwitch={c.switchVersion}
              onOpenFile={(id) => openFile(id, toast)}
              onStop={c.stop}
            />
          )
        )}
        {issue && <IssueNotice issue={issue} />}
        <PrepNotices prep={c.prep} />
        <TextArea
          ref={props.inputRef}
          value={props.text}
          onChange={(e) => props.onText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && e.keyCode !== 229) {
              e.preventDefault();
              void send();
            }
          }}
          placeholder={talking ? "接着问……" : "问柚子……"}
          aria-label="问柚子"
          rows={talking ? 2 : undefined}
          className={talking ? "max-h-28 shrink-0" : "min-h-0 flex-1"}
          autoFocus
        />
      </div>
      <footer className="flex shrink-0 items-center gap-1.5">
        {talking && (
          <IconButton label="新对话" disabled={busy} onClick={clear}>
            <SquarePen size={15} />
          </IconButton>
        )}
        <span className="flex-1" />
        {talking && c.current != null && (
          <Button variant="ghost" onClick={keep}>
            去 Pomelo 接着聊
          </Button>
        )}
        {c.live || c.activeHere ? (
          <Button onClick={c.stop}>
            <Square size={12} className="fill-current" /> 停止
          </Button>
        ) : (
          <Button variant="primary" disabled={!props.text.trim() || busy || !status || !!status.error} onClick={() => void send()}>
            <Send size={14} /> 问
          </Button>
        )}
      </footer>
      {c.remember && <RememberDialog entries={c.remember.entries} projects={[]} projectId={null} onSave={c.saveRemember} onClose={() => c.setRemember(null)} />}
    </>
  );
}
