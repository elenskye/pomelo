// Transcript.tsx's card under a reply that proposed writes (youzi/act): ticks, picks, changes marked, 取消 / 确认.
import { Fragment, useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Pencil } from "@/shared/icons";
import { errorText, useToast } from "@/shared/feedback";
import { Tip } from "@/shared/handParts";
import { Button } from "@/shared/ui";
import { youziApi, type Card, type CardField, type QueryRecord } from "./api";
import { DiffView } from "./DiffView";
import { SideItemDialog } from "./SideSetup";

/** One item's lines: a value, 改前 → 改后, or (long text) the new text with the changes marked. */
function CardFields(props: { fields: CardField[] }) {
  return (
    <dl className="mt-0.5 grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5 text-xs">
      {props.fields.map((f) =>
        f.long ? (
          <Fragment key={f.label}>
            <dt className="col-span-2 text-muted-foreground">{f.label}</dt>
            <dd className="col-span-2 min-w-0 text-[13px]">{f.before != null ? <DiffView from={f.before} to={f.after} /> : <p className="max-h-60 overflow-y-auto pr-3 break-words whitespace-pre-wrap">{f.after}</p>}</dd>
          </Fragment>
        ) : (
          <Fragment key={f.label}>
            <dt className="text-muted-foreground">{f.label}</dt>
            <dd className="min-w-0 break-words">
              {f.before != null && <s className="text-muted-foreground">{f.before}</s>}
              {f.before != null && " → "}
              {f.after}
            </dd>
          </Fragment>
        ),
      )}
    </dl>
  );
}

/** Under a reply that proposed writes: one tick per item (several records fit: pick one), then 取消 / 确认. */
export function ProposalCard(props: { card: Card; streaming: boolean; onOpen: (r: QueryRecord) => void }) {
  // 开子对话: changed on the card (Rust answers with the card as it is now)
  const [edited, setEdited] = useState<Card | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  useEffect(() => setEdited(null), [props.card]);
  const card = edited ?? props.card;
  const qc = useQueryClient();
  const toast = useToast();
  const [off, setOff] = useState<Set<number>>(() => new Set());
  const [chosen, setChosen] = useState<Map<number, number>>(() => new Map());
  const [busy, setBusy] = useState(false);
  const pending = card.state === "pending";
  const ticked = card.items.filter((i) => !off.has(i.position));
  const unpicked = ticked.some((i) => i.options && !chosen.has(i.position));
  const decide = async (confirm: boolean) => {
    setBusy(true);
    try {
      setEdited(await (confirm ? youziApi.confirmCard(card.runId, ticked.map((i) => ({ position: i.position, option: chosen.get(i.position) ?? null }))) : youziApi.cancelCard(card.runId)));
      await qc.invalidateQueries(); // the records show in their modules too
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      setBusy(false);
    }
  };
  const toggle = (p: number) => setOff((s) => (s.has(p) ? new Set([...s].filter((x) => x !== p)) : new Set(s).add(p)));
  return (
    <div data-find-skip className="mt-2 max-w-md rounded-card border bg-card text-sm">
      <ul className="divide-y">
        {card.items.map((it) => {
          const w = it.written;
          const choosing = pending && it.options;
          const pick = chosen.get(it.position);
          const fields = choosing ? (pick != null ? it.options![pick].fields : []) : it.fields;
          return (
            <li key={it.position} className={`flex items-start gap-2 px-3 py-2 ${!pending && !w ? "text-muted-foreground" : ""}`}>
              <input
                type="checkbox"
                checked={pending ? !off.has(it.position) : it.checked}
                disabled={!pending || busy}
                onChange={() => toggle(it.position)}
                aria-label={`${it.label}：${it.title}`}
                className="mt-1 size-3.5 shrink-0 accent-[var(--primary)]"
              />
              <div className="min-w-0 flex-1">
                <p className="flex items-center gap-1 font-bold">
                  {it.label}
                  {pending && it.side && (
                    <button type="button" aria-label="改" disabled={busy || props.streaming} onClick={() => setEditing(it.position)} className="pm-tip-host rounded-control p-0.5 font-normal text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
                      <Pencil size={12} />
                      <Tip>改</Tip>
                    </button>
                  )}
                </p>
                {it.side && <p className="mt-0.5 text-xs">{it.title}</p>}
                {choosing && (
                  <div role="radiogroup" aria-label={`${it.label}：选是哪一条`} className="mt-1 flex flex-col gap-1 text-xs">
                    {it.options!.map((o, k) => (
                      <label key={k} className="flex items-start gap-1.5">
                        <input
                          type="radio"
                          name={`card-${card.runId}-${it.position}`}
                          checked={pick === k}
                          disabled={busy}
                          onChange={() => setChosen((m) => new Map(m).set(it.position, k))}
                          className="mt-0.5 size-3 shrink-0 accent-[var(--primary)]"
                        />
                        <span className="min-w-0 break-words">{o.title.split("：")[0]}</span>
                      </label>
                    ))}
                  </div>
                )}
                {!pending && it.options && !w && <p className="mt-0.5 text-xs">{it.title}</p>}
                {fields.length > 0 && <CardFields fields={fields} />}
              </div>
              {w &&
                (w.gone ? (
                  <span className="shrink-0 text-xs text-muted-foreground">已撤销</span>
                ) : (
                  <button
                    type="button"
                    onClick={() => props.onOpen(w.kind === "side" ? { module: "youzi", kind: "side", id: w.id, title: it.title, parent: null, day: null } : { module: w.module, kind: w.kind, id: w.id, title: it.title, parent: w.parent, day: w.day })}
                    className="shrink-0 rounded-control text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
                  >
                    {w.kind === "side" ? "打开" : it.fields.some((f) => f.before != null) ? "已改好" : "已记下"}
                  </button>
                ))}
            </li>
          );
        })}
      </ul>
      <div className="flex items-center justify-end gap-2 border-t px-3 py-2">
        {pending ? (
          <>
            <Button disabled={busy || props.streaming} onClick={() => void decide(false)}>
              取消
            </Button>
            <Button variant="primary" disabled={busy || props.streaming || !ticked.length || unpicked} onClick={() => void decide(true)}>
              确认
            </Button>
          </>
        ) : (
          <span className="text-xs text-muted-foreground">{card.state === "confirmed" ? "已确认" : "已取消"}</span>
        )}
      </div>
      {editing != null && card.items.find((i) => i.position === editing)?.side && (
        <SideItemDialog item={card.items.find((i) => i.position === editing)!.side!} onClose={() => setEditing(null)} onSave={(item) => youziApi.cardSideEdit(card.runId, editing, item).then(setEdited)} />
      )}
    </div>
  );
}
