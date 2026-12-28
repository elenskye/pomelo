// Transcript.tsx's card under a reply that proposed writes (youzi/act): ticks, picks, changes marked, 取消 / 确认.
import { Fragment, useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronDown, Pencil } from "@/shared/icons";
import { errorText, useToast } from "@/shared/feedback";
import { Tip } from "@/shared/handParts";
import { Button } from "@/shared/ui";
import { youziApi, type Card, type CardDoomed, type CardField, type QueryRecord } from "./api";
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

/** Records of a delete shown before 展开. */
const FEW = 8;

/** A delete: every record with its own tick (none when there is one: the item's does), then what else changes. */
function DoomedList(props: { doomed: CardDoomed; runId: number; position: number; skip: number[]; pending: boolean; busy: boolean; keeps: (i: number) => boolean; onToggle: (i: number) => void }) {
  const { items } = props.doomed;
  // some kept: what else changes is counted again
  const some = props.pending && props.skip.length > 0 && props.skip.length < items.length;
  const fresh = useQuery({ queryKey: ["youzi", "card-doom", props.runId, props.position, items, props.skip], queryFn: () => youziApi.cardDoom(props.runId, props.position, props.skip), enabled: some, placeholderData: (old) => old });
  const notes = (some && fresh.data) || props.doomed.notes;
  const [open, setOpen] = useState(false);
  const many = items.length > FEW;
  const rows = (
    <ul className="flex flex-col gap-1 text-xs">
      {(many && !open ? items.slice(0, FEW) : items).map((r, i) => {
        const text = (
          <span className="min-w-0 flex-1 break-words">
            <span className={props.pending && props.keeps(i) ? "text-muted-foreground" : ""}>{r.title}</span>
            {r.along && <span className="ml-1.5 text-muted-foreground">{r.along}</span>}
            {r.why && <span className="block text-muted-foreground">{r.why}</span>}
          </span>
        );
        return (
          <li key={`${r.kind}:${r.id}:${r.title}`}>
            {props.pending && items.length > 1 ? (
              <label className="flex items-start gap-1.5">
                <input type="checkbox" checked={!props.keeps(i)} disabled={props.busy} onChange={() => props.onToggle(i)} className="mt-0.5 size-3 shrink-0 accent-[var(--primary)]" />
                {text}
              </label>
            ) : (
              <div className="flex">{text}</div>
            )}
          </li>
        );
      })}
    </ul>
  );
  return (
    <div className="mt-1">
      {many && open ? <div className="max-h-72 overflow-y-auto py-0.5 pr-3">{rows}</div> : rows}
      {many && (
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="mt-1 inline-flex items-center gap-1 rounded-control text-xs text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring">
          <ChevronDown size={12} className={open ? "rotate-180" : undefined} />
          {open ? "收起" : `全部 ${items.length} 条`}
        </button>
      )}
      {notes.length > 0 && (
        <ul className="mt-1.5 list-disc pl-4 text-xs text-muted-foreground">
          {notes.map((n) => (
            <li key={n} className="break-words">
              {n}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** Under a reply that proposed writes: one tick per item (several records fit: pick one; a delete: one per record too), then 取消 / 确认 (only deletes: 删除). */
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
  // a delete's records to keep, "position:index"
  const [kept, setKept] = useState<Set<string>>(() => new Set());
  const [busy, setBusy] = useState(false);
  const pending = card.state === "pending";
  // an item 柚子 replaced: what was ticked in it no longer means the same
  const shape = useRef(new Map<number, string>());
  useEffect(() => {
    const now = new Map(card.items.map((i) => [i.position, JSON.stringify([i.title, i.doomed?.items.map((x) => [x.kind, x.id, x.title]), i.options?.map((o) => [o.title, o.fields])])]));
    const moved = [...shape.current].filter(([p, s]) => now.get(p) !== s).map(([p]) => p);
    shape.current = now;
    if (!moved.length || !pending) return;
    setOff((s) => new Set([...s].filter((p) => !moved.includes(p))));
    setChosen((m) => new Map([...m].filter(([p]) => !moved.includes(p))));
    setKept((s) => new Set([...s].filter((k) => !moved.includes(Number(k.split(":")[0])))));
  }, [card.items, pending]);
  const skipOf = (i: Card["items"][number]) => (i.doomed?.items ?? []).flatMap((_, k) => (kept.has(`${i.position}:${k}`) ? [k] : []));
  const isOn = (i: Card["items"][number]) => !off.has(i.position) && !(i.doomed && skipOf(i).length === i.doomed.items.length);
  const ticked = card.items.filter(isOn);
  const deletes = ticked.some((i) => i.doomed);
  const onlyDeletes = (ticked.length ? ticked : card.items).every((i) => i.doomed);
  const unpicked = ticked.some((i) => i.options && !chosen.has(i.position));
  const decide = async (confirm: boolean) => {
    setBusy(true);
    try {
      setEdited(await (confirm ? youziApi.confirmCard(card.runId, ticked.map((i) => ({ position: i.position, option: chosen.get(i.position) ?? null, skip: skipOf(i) }))) : youziApi.cancelCard(card.runId)));
      await qc.invalidateQueries(); // the records show in their modules too
    } catch (err) {
      toast(errorText(err), "error");
    } finally {
      setBusy(false);
    }
  };
  const toggle = (i: Card["items"][number]) => {
    const p = i.position;
    const on = isOn(i);
    setOff((s) => (on ? new Set(s).add(p) : new Set([...s].filter((x) => x !== p))));
    // ticked again with every record kept: all of them
    if (!on && skipOf(i).length === i.doomed?.items.length) setKept((s) => new Set([...s].filter((x) => !x.startsWith(`${p}:`))));
  };
  const toggleOne = (i: Card["items"][number], k: number) => {
    const key = `${i.position}:${k}`;
    // the item is off: ticking one record deletes only that one
    if (off.has(i.position)) {
      setOff((s) => new Set([...s].filter((x) => x !== i.position)));
      setKept((s) => new Set([...s].filter((x) => x !== key).concat(i.doomed!.items.flatMap((_, n) => (n === k ? [] : [`${i.position}:${n}`])))));
    } else setKept((s) => (s.has(key) ? new Set([...s].filter((x) => x !== key)) : new Set(s).add(key)));
  };
  return (
    <div data-find-skip className="mt-2 max-w-md rounded-card border bg-card text-sm">
      <ul className="divide-y">
        {card.items.map((it) => {
          const w = it.written;
          const choosing = pending && it.options;
          const pick = chosen.get(it.position);
          const fields = choosing ? (pick != null ? (it.options![pick]?.fields ?? []) : []) : it.fields;
          return (
            <li key={it.position} className={`flex items-start gap-2 px-3 py-2 ${!pending && !w ? "text-muted-foreground" : ""}`}>
              <input
                type="checkbox"
                checked={pending ? isOn(it) : it.checked}
                disabled={!pending || busy}
                onChange={() => toggle(it)}
                aria-label={`${it.label}：${it.title}`}
                className="mt-1 size-3.5 shrink-0 accent-[var(--primary)]"
              />
              <div className="min-w-0 flex-1">
                <p className="flex items-center gap-1 font-bold">
                  {it.label}
                  {it.doomed && it.doomed.items.length > 1 && <span className="min-w-0 truncate font-normal text-muted-foreground">{it.title}</span>}
                  {it.doomed?.judged && <span className="shrink-0 rounded-control bg-accent px-1.5 text-xs font-normal text-accent-foreground">柚子判断的</span>}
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
                {it.doomed && <DoomedList doomed={it.doomed} runId={card.runId} position={it.position} skip={skipOf(it)} pending={pending} busy={busy} keeps={(k) => off.has(it.position) || kept.has(`${it.position}:${k}`)} onToggle={(k) => toggleOne(it, k)} />}
                {fields.length > 0 && <CardFields fields={fields} />}
              </div>
              {w &&
                (w.gone ? (
                  <span className="shrink-0 text-xs text-muted-foreground">已撤销</span>
                ) : it.doomed ? (
                  <span className="shrink-0 text-xs text-muted-foreground">已删除</span>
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
            <Button variant={deletes ? "danger" : "primary"} disabled={busy || props.streaming || !ticked.length || unpicked} onClick={() => void decide(true)}>
              {onlyDeletes ? "删除" : "确认"}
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
