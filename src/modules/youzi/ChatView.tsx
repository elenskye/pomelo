// What the main conversation and an open 子对话 look like (2.0 P3, docs/design.md「柚子」): the transcript, then the input
// with its chips (skills, attachments) and tools (+ attachments, 模板, 联网, 知识库, 记忆 — not in a 子对话). The main one
// queues and cuts in, and has the big pomelo left of the input (`aside`). Files dropped on the window join the draft.
import { useEffect, useRef, useState, type ReactNode, type Ref } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Globe, Plus } from "@/shared/icons";
import { Dropdown } from "@/shared/Dropdown";
import { errorText, useToast } from "@/shared/feedback";
import { MEMORIES_KEY, WEB_SKILL, onCloud, onLocal, youziApi, useTemplates, type FileInfo } from "./api";
import { Composer, toolClass } from "./Composer";
import type { useConversation } from "./conversation";
import { AttachmentLibrary, FileChip, WebDialog, openFile, useImport } from "./Files";
import { KnowledgeButton } from "./Knowledge";
import { MemoryButton, RememberDialog } from "./Memory";
import { IssueNotice } from "./ModelMenu";
import { SkillChips } from "./Plugins";
import { Transcript, type TranscriptHandle } from "./Transcript";
import { useYouziNav } from "./handbook/nav";
import { PrepNotices } from "./useChat";

type Conversation = ReturnType<typeof useConversation>;

export function ChatView(props: {
  c: Conversation;
  kind: "main" | "side";
  transcript: Ref<TranscriptHandle>;
  aside?: ReactNode;
  reveal?: { id: number; query: string; key: number } | null;
  /** The main conversation: ⌘F over all of it, and jumping to a message (YouziPage loads back to it). */
  findAll?: (q: string) => Promise<number[]>;
  onJump?: (id: number, query: string) => void;
}) {
  const { c } = props;
  const qc = useQueryClient();
  const toast = useToast();
  const go = useYouziNav();
  const templates = useTemplates().data ?? [];
  const { choose, importPaths, importPasted } = useImport();
  const [webOpen, setWebOpen] = useState(false);
  const [libraryOpen, setLibraryOpen] = useState(false);
  const [dropping, setDropping] = useState(false);
  const main = props.kind === "main";
  const status = c.status;
  const web = c.ask.skills.find((s) => s.key === WEB_SKILL);
  const issue = onLocal(status) ? status!.local.issue : null;
  /** An image the local model can't see says so on its chip. */
  const unseen = (f: FileInfo) => (f.format === "图片" && !onCloud(status) ? "本地模型看不了" : null);

  // files dropped on the window join the draft
  const add = useRef(c.addFiles);
  add.current = c.addFiles;
  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    import("@tauri-apps/api/webview")
      .then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((e) => {
          const d = e.payload;
          if (d.type === "enter" || d.type === "over") setDropping(true);
          else if (d.type === "leave") setDropping(false);
          else {
            setDropping(false);
            void importPaths(d.paths).then((fs) => add.current(fs));
          }
        }),
      )
      .then((f) => (alive ? (unlisten = f) : f()))
      .catch(() => {});
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <>
      <Transcript
        ref={props.transcript}
        sessionKey={String(c.current)}
        messages={c.shown}
        busy={c.busy}
        main={main}
        queued={main ? c.queued : undefined}
        onUnqueue={main ? c.unqueue : undefined}
        more={c.more}
        onMore={() => !c.loading && c.loadMore()}
        onAskFollowUp={c.followUp}
        empty={null}
        onEdit={(m, text) => void c.versionRun(m, text)}
        onRegenerate={(m) => void c.versionRun(m, null)}
        onSwitch={c.switchVersion}
        onOpenFile={(id) => openFile(id, toast)}
        onStop={c.stop}
        reveal={props.reveal}
        findAll={props.findAll}
        onJump={props.onJump}
      />
      <div className={main ? "pt-2 pr-8 pl-4" : "px-8 pt-2"}>
        <div className={`mx-auto space-y-2 ${main ? "max-w-[50rem]" : "max-w-3xl"}`}>
          {issue && <IssueNotice issue={issue} />}
          <PrepNotices prep={c.prep} />
          <Composer
            ref={c.composer}
            aside={props.aside}
            draftKey={`s${c.current}`}
            busy={c.busy}
            onQueue={main ? c.enqueue : undefined}
            onCut={main ? c.cut : undefined}
            placeholder={main ? "跟柚子说…" : undefined}
            templates={templates}
            onManageTemplates={() => go.handbook("manage", "templates")}
            allowEmpty={c.atts.length > 0}
            dropping={dropping}
            skills={main ? c.ask.usable : []}
            onAskSkill={c.ask.toggle}
            onPasteFiles={(files) => void importPasted(files).then(c.addFiles)}
            chips={
              (c.atts.length > 0 || c.ask.asked.length > 0) && (
                <div className="flex flex-wrap gap-1.5 px-3 pt-2.5">
                  <SkillChips skills={c.ask.skills} asked={c.ask.asked} onRemove={c.ask.toggle} />
                  {c.atts.map((f) => (
                    <FileChip key={f.id} file={f} note={unseen(f)} onOpen={() => openFile(f.id, toast)} onRemove={() => c.removeFile(f.id)} />
                  ))}
                </div>
              )
            }
            before={
              <Dropdown<string | null>
                plain
                ariaLabel="附件"
                value={null}
                options={[
                  { value: "file", label: "添加文件…" },
                  { value: "web", label: "添加网页…" },
                  { value: "library", label: "附件库…" },
                ]}
                onChange={(v) => {
                  if (v === "file") void choose(true).then(c.addFiles);
                  else if (v === "web") setWebOpen(true);
                  else if (v === "library") setLibraryOpen(true);
                }}
                renderTrigger={() => <Plus size={15} />}
                triggerClassName={toolClass}
              />
            }
            tools={
              <>
                {main && web?.enabled && (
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
                {main && (
                  <MemoryButton
                    plan={c.memory.plan}
                    nextOn={c.memory.on}
                    conversationOff={c.memory.plan?.conversationOff ?? false}
                    onNext={c.memory.setOn}
                    onConversation={(off) =>
                      c.current != null &&
                      void youziApi.conversationMemory(c.current, off).then(
                        () => qc.invalidateQueries({ queryKey: MEMORIES_KEY }),
                        (e) => toast(errorText(e), "error"),
                      )
                    }
                    onManage={() => go.handbook("manage", "memories")}
                  />
                )}
              </>
            }
            onSend={(t) => c.send(t)}
            onStop={c.stop}
          />
        </div>
      </div>
      {c.remember && <RememberDialog entries={c.remember.entries} projects={[]} projectId={null} onSave={c.saveRemember} onClose={() => c.setRemember(null)} />}
      {webOpen && <WebDialog onAdded={(f) => c.addFiles([f])} onClose={() => setWebOpen(false)} />}
      {libraryOpen && <AttachmentLibrary pickLabel="使用" disabled={(f) => c.atts.some((a) => a.id === f.id)} onPick={(f) => c.addFiles([f])} onClose={() => setLibraryOpen(false)} />}
    </>
  );
}
