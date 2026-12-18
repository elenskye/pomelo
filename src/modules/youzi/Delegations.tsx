// 委派卡 (delegate.rs): under the main conversation's reply that delegated, one card a task — who, what, how far
// (polled while it waits or runs), 停止; unfolded: the materials, the process and the conclusion in full. DevJanitor's cards
// hang under it (the page's own cards, the fake Mac in dev). Pub2MD stopped before its upload shows 「上传」.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { BrushCleaning, ChevronDown, CircleCheck, FileOutput, Footprints, Hourglass, Languages, Square, TriangleAlert } from "@/shared/icons";
import { errorText, useToast } from "@/shared/feedback";
import { ThinkLine, Tip } from "@/shared/handParts";
import { Button, IconButton } from "@/shared/ui";
import { JanitorCards } from "./assistants/JanitorCards";
import { MarkdownView } from "./MarkdownView";
import { youziApi, type Delegation } from "./api";

const ICONS = { translate: Languages, pub2md: FileOutput, janitor: BrushCleaning, worker: Footprints };
const COLORS = { translate: "var(--module-translate)", pub2md: "var(--module-pub2md)", janitor: "var(--module-janitor)", worker: "var(--color-primary)" };

const live = (d: Delegation) => d.state === "queued" || d.state === "running";

export function DelegationCards(props: { list: Delegation[] }) {
  if (!props.list.length) return null;
  return (
    <div data-find-skip className="mt-2 flex max-w-md flex-col gap-2">
      {props.list.map((d) => (
        <DelegationCard key={d.id} initial={d} />
      ))}
    </div>
  );
}

function DelegationCard(props: { initial: Delegation }) {
  const qc = useQueryClient();
  const toast = useToast();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const q = useQuery({
    queryKey: ["youzi", "delegation", props.initial.id],
    queryFn: () => youziApi.delegation(props.initial.id),
    initialData: props.initial,
    refetchOnMount: "always",
    refetchInterval: (query) => (query.state.data && live(query.state.data) ? 1000 : false),
  });
  const d = q.data ?? props.initial;
  const Icon = ICONS[d.agent] ?? Footprints;
  const act = (f: () => Promise<void>) => async () => {
    setBusy(true);
    try {
      await f();
      await qc.invalidateQueries({ queryKey: ["youzi", "delegation", d.id] });
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <div className="rounded-card border bg-card text-sm" data-state={d.state}>
        <div className="flex items-center gap-2 px-3 py-2">
          <Icon size={15} className="shrink-0" style={{ color: COLORS[d.agent] }} />
          <span className="shrink-0 font-bold">{d.name}</span>
          <span className="min-w-0 flex-1 truncate text-muted-foreground">{d.task}</span>
          <State d={d} />
          {live(d) && (
            <IconButton label="停止" disabled={busy} onClick={act(() => youziApi.delegationStop(d.id))}>
              <Square size={13} />
            </IconButton>
          )}
          <IconButton label={open ? "收起" : "展开"} on={open} onClick={() => setOpen((x) => !x)}>
            <ChevronDown size={14} className={open ? "rotate-180" : undefined} />
          </IconButton>
        </div>
        {d.confirm && (
          <div className="flex justify-end px-3 pb-2">
            <Button disabled={busy} onClick={act(() => youziApi.delegationUpload(d.id))}>
              上传
            </Button>
          </div>
        )}
        {open && <Detail d={d} />}
      </div>
      {d.janitor.length > 0 && <JanitorCards cards={d.janitor} streaming={false} />}
    </>
  );
}

function State(props: { d: Delegation }) {
  const d = props.d;
  if (d.state === "running") return <ThinkLine>{d.progress || "在做"}</ThinkLine>;
  const tip = d.state === "queued" ? "排队" : d.state === "done" ? "做完了" : d.state === "stopped" ? "停了" : "没成";
  const icon =
    d.state === "queued" ? <Hourglass size={13} className="text-muted-foreground" />
    : d.state === "done" ? <CircleCheck size={15} className="text-primary" />
    : d.state === "stopped" ? <Square size={12} className="text-muted-foreground" />
    : <TriangleAlert size={13} className="text-destructive" />;
  return (
    <span className="pm-tip-host flex shrink-0 items-center" aria-label={tip}>
      {icon}
      <Tip>{tip}</Tip>
    </span>
  );
}

/** Unfolded: the materials, the process (its log, a conversation's replies), the conclusion. */
function Detail(props: { d: Delegation }) {
  const d = props.d;
  const p = useQuery({ queryKey: ["youzi", "delegation", d.id, "process", d.state, d.progress], queryFn: () => youziApi.delegationProcess(d.id), refetchOnMount: "always", refetchInterval: live(d) ? 1000 : false });
  const log = p.data?.log ?? [];
  const replies = (p.data?.messages ?? []).filter((m) => m.role === "assistant" && m.content.trim() && m.content.trim() !== d.output.trim());
  return (
    <div className="space-y-3 border-t px-3 py-2.5">
      {(d.text || d.files.length > 0) && (
        <Part label="材料">
          {d.files.length > 0 && <p className="text-xs text-muted-foreground">{d.files.join("、")}</p>}
          {d.text && <p className="line-clamp-4 whitespace-pre-wrap font-reading text-[13px]">{d.text}</p>}
        </Part>
      )}
      {log.length > 0 && (
        <Part label="过程">
          <ol className="space-y-0.5 text-xs text-muted-foreground">
            {log.map((l, i) => (
              <li key={i}>{l}</li>
            ))}
          </ol>
          {replies.map((m) => (
            <MarkdownView key={m.id} className="mt-1 border-l-2 pl-3 text-[13px]" source={m.content} />
          ))}
        </Part>
      )}
      {(d.output.trim() || d.error) && (
        <Part label="结论">
          {d.error && <p className="text-xs text-destructive">{d.error}</p>}
          {d.output.trim() && <MarkdownView body source={d.output} streaming={live(d)} />}
        </Part>
      )}
    </div>
  );
}

function Part(props: { label: string; children: React.ReactNode }) {
  return (
    <div>
      <p className="mb-1 text-xs text-muted-foreground">{props.label}</p>
      {props.children}
    </div>
  );
}
