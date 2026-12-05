// A flow drawn as boxes and lines (Rust's `Flow`: a skill's in 手册 → 技能, a 子代理's in 手册 → 子代理, 年度总结's in 定时).
import { Fragment, type ReactNode } from "react";
import { RefreshCw } from "@/shared/icons";
import type { SkillFlowNode } from "./api";

type Check = Extract<SkillFlowNode, { kind: "check" }>;
/** merge: the check's 是 side goes on at a later step, the other side (`rest`: the steps until then) too,
 * and both meet there; else its 是 side ends (or goes back) and the line goes straight on. */
type Tree = Exclude<SkillFlowNode, Check> | { kind: "fork"; check: Check; merge: boolean; rest: Tree[] };

/** The flow as a tree; `exit`: the step this run flows into (where an outer fork meets). */
function grow(nodes: SkillFlowNode[], exit: string | null): Tree[] {
  const out: Tree[] = [];
  for (let i = 0; i < nodes.length; i++) {
    const n = nodes[i];
    if (n.kind !== "check") {
      out.push(n);
      continue;
    }
    const rest = nodes.slice(i + 1);
    const at = n.join ? rest.findIndex((m) => m.kind === "step" && m.text === n.join) : -1;
    if (at >= 0) {
      out.push({ kind: "fork", check: n, merge: true, rest: grow(rest.slice(0, at), n.join) });
      i += at;
    } else if (n.join && n.join === exit) {
      out.push({ kind: "fork", check: n, merge: true, rest: grow(rest, exit) });
      break;
    } else out.push({ kind: "fork", check: n, merge: false, rest: [] });
  }
  return out;
}

/** A line down (`grow`: as long as its branch). */
const Down = (props: { grow?: boolean; short?: boolean }) => <span aria-hidden className={`block w-px shrink-0 bg-muted-foreground/60 ${props.grow ? "min-h-3 flex-1" : props.short ? "h-2" : "h-3.5"}`} />;
/** A branch's half of the bar it hangs from (top) or meets the other on (bottom): the half toward the middle. */
const Half = (props: { side: "left" | "right"; at: "top" | "bottom" }) => <span aria-hidden className={`absolute h-px bg-muted-foreground/60 ${props.at === "top" ? "top-0" : "bottom-0"} ${props.side === "left" ? "right-0 left-1/2" : "right-1/2 left-0"}`} />;

function Box(props: { tone?: "first" | "last" | "check"; narrow?: boolean; children: ReactNode }) {
  const fill = props.tone === "first" ? "var(--accent)" : props.tone === "check" ? "var(--muted)" : "var(--card)";
  const text = typeof props.children === "string" ? props.children : "";
  return (
    <span
      data-hand="frame"
      data-r={props.tone === "check" ? "18" : "10"}
      data-sw={props.tone === "last" ? "1.8" : "1.3"}
      data-amp="0.5"
      data-fill={fill}
      data-stroke={props.tone === "last" ? "var(--primary)" : undefined}
      data-seed={seedOf(text)}
      className={`relative block px-3 py-1.5 text-center ${props.narrow ? "max-w-[9rem] text-xs" : "max-w-[15rem] text-sm"} ${props.tone === "first" ? "text-accent-foreground" : ""}`}
    >
      {props.children}
    </span>
  );
}

/** A steady seed per box, so its hand-drawn edge doesn't change between renders. */
const seedOf = (text: string) => 1700 + ([...text].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 997, 7) % 300);

/** One side of a fork: hangs from the bar, its label, its steps; `on`: goes on down to where both meet. */
function Branch(props: { side: "left" | "right"; label: string; on: boolean; children?: ReactNode }) {
  return (
    <div className="relative flex flex-col items-center px-2.5">
      <Half side={props.side} at="top" />
      <Down short />
      <span className="py-0.5 text-xs text-muted-foreground">{props.label}</span>
      <Down short />
      {props.children}
      {props.on && (
        <>
          <Down grow />
          <Half side={props.side} at="bottom" />
        </>
      )}
    </div>
  );
}

function Run(props: { items: Tree[]; ends: string[]; narrow?: boolean }) {
  return (
    <div className="flex flex-col items-center">
      {props.items.map((t, i) => (
        <Fragment key={i}>
          {i > 0 && <Down />}
          <Node t={t} ends={props.ends} narrow={props.narrow} />
        </Fragment>
      ))}
    </div>
  );
}

function Node(props: { t: Tree; ends: string[]; narrow?: boolean }) {
  const t = props.t;
  if (t.kind === "step") return <Box narrow={props.narrow} tone={t.text === props.ends[0] ? "first" : t.text === props.ends[1] ? "last" : undefined}>{t.text}</Box>;
  if (t.kind === "again")
    return (
      <span data-hand="frame" data-r="10" data-sw="1.1" data-amp="0.5" data-stroke="var(--muted-foreground)" data-seed={seedOf(t.text)} className={`relative flex items-center gap-1.5 px-3 py-1 text-xs text-muted-foreground ${props.narrow ? "max-w-[9rem]" : "max-w-[15rem]"}`}>
        <RefreshCw size={12} className="shrink-0" />
        <span className="min-w-0">{t.text}<span className="block opacity-80">回到「{t.back}」</span></span>
      </span>
    );
  const c = t.check;
  const side = (
    <div className="flex flex-col items-center">
      {c.side.map((s, j) => (
        <Fragment key={j}>
          {j > 0 && <Down />}
          <Box narrow>{s}</Box>
        </Fragment>
      ))}
      {!t.merge && c.join && (
        <>
          <Down short />
          <span className="flex max-w-[9rem] items-center gap-1 text-center text-xs text-muted-foreground">
            <RefreshCw size={12} className="shrink-0" />
            回到「{c.join}」
          </span>
        </>
      )}
    </div>
  );
  return (
    <div className="flex flex-col items-center">
      <Box tone="check" narrow={props.narrow}>{c.ask}</Box>
      <Down />
      {t.merge ? (
        <div className="flex">
          <Branch side="left" label={c.yes} on>{side}</Branch>
          <Branch side="right" label={c.no} on>{t.rest.length > 0 && <Run items={t.rest} ends={props.ends} narrow />}</Branch>
        </div>
      ) : (
        // the line goes straight on: the 是 side to the left, as much room kept on the right
        <div className="grid grid-cols-[1fr_auto_1fr]">
          <Branch side="left" label={c.yes} on={false}>{side}</Branch>
          <div className="relative flex flex-col items-center">
            <Half side="right" at="top" />
            <Down short />
            <span className="px-1 py-0.5 text-xs text-muted-foreground">{c.no}</span>
            <Down grow />
          </div>
          <span />
        </div>
      )}
    </div>
  );
}

/** A flow (a skill's; 年度总结's in 定时) as a tree, in the middle: boxes top to bottom (the input tinted, the result with a 柚红
 * edge, a check filled) joined by solid lines; a check splits into two labelled lines, which meet again
 * where its 是 side goes on, or its 是 side branches off and ends (or says where it goes back to) while
 * the line goes straight on. A loop is a box saying where it goes back to. Wider than the pane: scrolls. */
export function FlowChart(props: { flow: SkillFlowNode[] }) {
  const steps = props.flow.flatMap((n) => (n.kind === "step" ? [n.text] : []));
  return (
    <div aria-label="流程" className="-m-1 overflow-x-auto p-1">
      <div className="mx-auto flex w-max min-w-full justify-center py-1">
        <Run items={grow(props.flow, null)} ends={[steps[0], steps[steps.length - 1]]} />
      </div>
    </div>
  );
}
