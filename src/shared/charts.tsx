// Small SVG charts on the theme tokens (--chart-*, docs/design.md). Method (dataviz skill): thin
// marks with 4px rounded data-ends on one baseline, hairline solid grid, one y-axis, hover tooltips
// (crosshair on lines, per-band on columns), text in text colors only — a colored key sits beside it.
// Every chart here is paired with a list or table on its page, so no value is hover-only.
// Drawn by hand like the rest of the frame (visual-atelier canvases/pomelo-pages Stats): columns and donut slices are
// hand-cut fills with a pen outline, lines are hand strokes, the grid is dashed (the Design System's handmade.js).
import { useEffect, useRef, useState, type ReactNode } from "react";
import { toYmd } from "./dates";
import { handNs } from "./hand";

const drawn = new Map<string, string>();
/** A path drawn by hand (cached: hovering re-renders the chart). `d` uses M / L / Q / Z with spaces. */
function byHand(d: string, kind: "fill" | "stroke", seed: number, amp = 0.5): string {
  const key = `${kind}${seed}${amp}${d}`;
  const hit = drawn.get(key);
  if (hit) return hit;
  const h = handNs();
  if (!h || !d) return d;
  const out = kind === "fill" ? h.handFill(h.P(d), { amp, seed, sp: 3, keep: 3 }) : h.handStroke(h.P(d), { amp, seed, wave: 14, sp: 1.5, keep: 3 });
  if (drawn.size > 4000) drawn.clear();
  drawn.set(key, out);
  return out;
}
const n2 = (v: number) => +v.toFixed(1);

type Fmt = (n: number) => string;

/** Container width, kept current. */
function useWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(0);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setW(Math.floor(e.contentRect.width)));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  return [ref, w] as const;
}

/** min … max in clean steps (1 / 2 / 2.5 / 5 × 10^k); min defaults to 0. `integer`: whole steps (counts). */
function niceTicks(max: number, count = 4, min = 0, integer = false): number[] {
  if (!(max > min)) return max > 0 ? [0, max] : [0, 1];
  const raw = (max - min) / count;
  const mag = 10 ** Math.floor(Math.log10(raw));
  const nice = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw)!;
  const step = integer ? Math.max(1, Math.ceil(nice)) : nice;
  const ticks: number[] = [];
  for (let v = Math.floor(min / step) * step; v < max + step * 0.001; v += step) ticks.push(v);
  if (ticks[ticks.length - 1] < max) ticks.push(ticks[ticks.length - 1] + step);
  return ticks;
}

function Tip(props: { x: number; width: number; children: ReactNode }) {
  const w = 168;
  const left = Math.max(0, Math.min(props.x - w / 2, props.width - w));
  return (
    <div
      role="status"
      className="pointer-events-none absolute top-0 z-20 rounded-control border bg-popover px-2.5 py-1.5 text-xs shadow-lg"
      style={{ left, width: w, transform: "translateY(-100%)" }}
    >
      {props.children}
    </div>
  );
}

/** Tooltip row: short line key, value first (strong), name after. */
function TipRow(props: { color: string; value: string; name: string }) {
  return (
    <div className="flex items-center gap-1.5 tabular-nums">
      <span className="h-0.5 w-2.5 shrink-0 rounded-full" style={{ background: props.color }} />
      <span className="font-bold text-foreground">{props.value}</span>
      <span className="truncate text-muted-foreground">{props.name}</span>
    </div>
  );
}

/** Legend for ≥ 2 series (rect keys, like the marks). */
function Legend(props: { items: { name: string; color: string }[] }) {
  return (
    <div className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
      {props.items.map((s) => (
        <span key={s.name} className="flex items-center gap-1.5">
          <span className="size-2.5 rounded-sm" style={{ background: s.color }} />
          {s.name}
        </span>
      ))}
    </div>
  );
}

const PAD = { top: 10, right: 4, bottom: 22 };
/** Left margin that fits the widest y label (11px digits ≈ 6.6px, CJK ≈ 11px). */
const leftFor = (labels: string[]) => Math.max(28, 10 + Math.max(...labels.map((l) => [...l].reduce((w, ch) => w + (ch.charCodeAt(0) > 255 ? 11 : 6.6), 0))));

/** Rounded data-end (top), square at the baseline. */
function columnPath(x: number, y: number, w: number, h: number) {
  if (h <= 0) return "";
  const r = Math.min(5, w / 2, h);
  return `M${n2(x)} ${n2(y + h)} L${n2(x)} ${n2(y + r)} Q${n2(x)} ${n2(y)} ${n2(x + r)} ${n2(y)} L${n2(x + w - r)} ${n2(y)} Q${n2(x + w)} ${n2(y)} ${n2(x + w)} ${n2(y + r)} L${n2(x + w)} ${n2(y + h)} Z`;
}

function YGrid(props: { ticks: number[]; y: (v: number) => number; width: number; format: Fmt; left: number }) {
  return (
    <g>
      {props.ticks.map((t) => (
        <g key={t}>
          <line
            x1={props.left}
            x2={props.width - PAD.right}
            y1={props.y(t)}
            y2={props.y(t)}
            stroke={t === props.ticks[0] ? "var(--color-pen)" : "var(--color-line)"}
            strokeWidth={t === props.ticks[0] ? 1.4 : 1}
            strokeDasharray={t === props.ticks[0] ? undefined : "3 4"}
          />
          <text x={props.left - 6} y={props.y(t)} dy="0.32em" textAnchor="end" className="fill-muted-foreground text-[11px] tabular-nums">
            {props.format(t)}
          </text>
        </g>
      ))}
    </g>
  );
}

/** Grouped columns: `values[s][i]` for series s at x label i. One series → no legend. */
export function ColumnChart(props: {
  labels: string[];
  series: { name: string; color: string }[];
  values: number[][];
  format: Fmt;
  axisFormat?: Fmt;
  title?: (i: number) => string;
  /** Show every nth x label (others stay in the tooltip). */
  labelEvery?: number;
  /** Values are counts: whole-number ticks. */
  integer?: boolean;
}) {
  const [ref, width] = useWidth();
  const [hover, setHover] = useState<number | null>(null);
  const height = 180;
  const n = props.labels.length;
  const max = Math.max(0, ...props.values.flat());
  const ticks = niceTicks(max, 4, 0, props.integer);
  const top = ticks[ticks.length - 1];
  const axisFmt = props.axisFormat ?? props.format;
  const left = leftFor(ticks.map(axisFmt));
  const plotH = height - PAD.top - PAD.bottom;
  const y = (v: number) => PAD.top + plotH - (v / top) * plotH;
  const band = n > 0 ? (width - left - PAD.right) / n : 0;
  const s = props.series.length;
  const barW = Math.max(2, Math.min(24, (band * 0.72 - (s - 1) * 2) / s));
  const groupW = s * barW + (s - 1) * 2;
  const every = props.labelEvery ?? 1;
  return (
    <div className="space-y-2">
      {s > 1 && <Legend items={props.series} />}
      <div ref={ref} className="relative" onPointerLeave={() => setHover(null)}>
        {width > 0 && (
          <svg width={width} height={height} role="img" aria-label={props.series.map((x) => x.name).join("、")}>
            <YGrid ticks={ticks} y={y} width={width} format={axisFmt} left={left} />
            {props.labels.map((label, i) => {
              const x0 = left + i * band;
              const gx = x0 + (band - groupW) / 2;
              return (
                <g key={i}>
                  {hover === i && <rect x={x0} y={PAD.top} width={band} height={plotH} className="fill-muted" />}
                  {props.series.map((ser, k) => {
                    const v = props.values[k][i] ?? 0;
                    const d = columnPath(gx + k * (barW + 2), y(v), barW, y(0) - y(v));
                    return (
                      <g key={k}>
                        <path d={byHand(d, "fill", 300 + i * 7 + k)} fill={ser.color} />
                        <path d={byHand(d, "stroke", 301 + i * 7 + k)} fill="none" stroke="var(--color-pen)" strokeWidth={1.2} strokeLinejoin="round" />
                      </g>
                    );
                  })}
                  {i % every === 0 && (
                    <text x={x0 + band / 2} y={height - 6} textAnchor="middle" className="fill-muted-foreground text-[11px] tabular-nums">
                      {label}
                    </text>
                  )}
                  <rect x={x0} y={0} width={band} height={height} fill="transparent" onPointerEnter={() => setHover(i)} />
                </g>
              );
            })}
          </svg>
        )}
        {hover !== null && (
          <Tip x={left + (hover + 0.5) * band} width={width}>
            <div className="mb-1 text-muted-foreground">{props.title ? props.title(hover) : props.labels[hover]}</div>
            {props.series.map((ser, k) => (
              <TipRow key={k} color={ser.color} value={props.format(props.values[k][hover] ?? 0)} name={ser.name} />
            ))}
          </Tip>
        )}
      </div>
    </div>
  );
}

/** One series over time; gaps (null) break the line. Crosshair snaps to the nearest point.
 * `baseline="auto"` fits the y-range to the data (no area fill, which would need a zero baseline). */
export function LineChart(props: {
  labels: string[];
  values: (number | null)[];
  name: string;
  format: Fmt;
  axisFormat?: Fmt;
  title?: (i: number) => string;
  labelEvery?: number;
  baseline?: "zero" | "auto";
}) {
  const [ref, width] = useWidth();
  const [hover, setHover] = useState<number | null>(null);
  const height = 180;
  const color = "var(--chart-1)";
  const n = props.values.length;
  const present = props.values.filter((v): v is number => v !== null);
  const auto = props.baseline === "auto" && present.length > 0;
  const ticks = auto ? niceTicks(Math.max(...present), 4, Math.min(...present)) : niceTicks(Math.max(0, ...present));
  const [lo, top] = [ticks[0], ticks[ticks.length - 1]];
  const axisFmt = props.axisFormat ?? props.format;
  const left = leftFor(ticks.map(axisFmt));
  const plotH = height - PAD.top - PAD.bottom;
  const y = (v: number) => PAD.top + plotH - ((v - lo) / (top - lo || 1)) * plotH;
  const step = n > 1 ? (width - left - PAD.right - 16) / (n - 1) : 0;
  const x = (i: number) => left + 8 + (n > 1 ? i * step : (width - left - PAD.right) / 2);
  const segments: { i: number; v: number }[][] = [];
  props.values.forEach((v, i) => {
    if (v === null) return;
    const last = segments[segments.length - 1];
    if (last && last[last.length - 1].i === i - 1) last.push({ i, v });
    else segments.push([{ i, v }]);
  });
  const lastIdx = props.values.reduce<number>((acc, v, i) => (v !== null ? i : acc), -1);
  const every = props.labelEvery ?? 1;
  return (
    <div
      ref={ref}
      className="relative"
      onPointerLeave={() => setHover(null)}
      onPointerMove={(e) => {
        if (n === 0) return;
        const r = e.currentTarget.getBoundingClientRect();
        const i = n > 1 ? Math.round((e.clientX - r.left - left - 8) / step) : 0;
        setHover(Math.max(0, Math.min(n - 1, i)));
      }}
    >
      {width > 0 && (
        <svg width={width} height={height} role="img" aria-label={props.name}>
          <YGrid ticks={ticks} y={y} width={width} format={axisFmt} left={left} />
          {segments.map((seg, k) => (
            <g key={k}>
              {seg.length > 1 && !auto && (
                <path
                  d={`M${x(seg[0].i)},${y(0)}${seg.map((p) => `L${x(p.i)},${y(p.v)}`).join("")}L${x(seg[seg.length - 1].i)},${y(0)}Z`}
                  fill={color}
                  opacity={0.1}
                />
              )}
              <path d={byHand(seg.map((p, j) => `${j ? "L" : "M"}${n2(x(p.i))} ${n2(y(p.v))}`).join(" "), "stroke", 90 + k, 0.6)} fill="none" stroke={color} strokeWidth={2.4} strokeLinejoin="round" strokeLinecap="round" />
            </g>
          ))}
          {/* the last label always shows, ending at the edge (centred it would be cut); one too close before it gives way */}
          {props.labels.map((label, i) =>
            i === n - 1 && n > 1 ? (
              <text key={i} x={width - 1} y={height - 6} textAnchor="end" className="fill-muted-foreground text-[11px] tabular-nums">
                {label}
              </text>
            ) : n === 1 || (i % every === 0 && (n - 1 - i) * step > 56) ? (
              <text key={i} x={x(i)} y={height - 6} textAnchor="middle" className="fill-muted-foreground text-[11px] tabular-nums">
                {label}
              </text>
            ) : null,
          )}
          {hover !== null && <line x1={x(hover)} x2={x(hover)} y1={PAD.top} y2={y(lo)} stroke="var(--chart-axis)" strokeWidth={1} />}
          {lastIdx >= 0 && <circle cx={x(lastIdx)} cy={y(props.values[lastIdx]!)} r={4} fill={color} stroke="var(--card)" strokeWidth={2} />}
          {hover !== null && props.values[hover] !== null && hover !== lastIdx && (
            <circle cx={x(hover)} cy={y(props.values[hover]!)} r={4} fill={color} stroke="var(--card)" strokeWidth={2} />
          )}
        </svg>
      )}
      {hover !== null && (
        <Tip x={x(hover)} width={width}>
          <div className="mb-1 text-muted-foreground">{props.title ? props.title(hover) : props.labels[hover]}</div>
          <TipRow color={color} value={props.values[hover] === null ? "—" : props.format(props.values[hover]!)} name={props.name} />
        </Tip>
      )}
    </div>
  );
}

/** Several series on shared x labels (e.g. update days): a series skips the labels where it has no
 * value (null) and its line joins across them; each real point gets a dot. y-range fits the data. */
export function MultiLineChart(props: {
  labels: string[];
  series: { key: string; name: string; color: string; values: (number | null)[] }[];
  format: Fmt;
  axisFormat?: Fmt;
  title?: (i: number) => string;
  labelEvery?: number;
}) {
  const [ref, width] = useWidth();
  const [hover, setHover] = useState<number | null>(null);
  const height = 200;
  const n = props.labels.length;
  const present = props.series.flatMap((s) => s.values.filter((v): v is number => v !== null));
  const ticks = present.length > 0 ? niceTicks(Math.max(...present), 4, Math.min(...present)) : niceTicks(0);
  const [lo, top] = [ticks[0], ticks[ticks.length - 1]];
  const axisFmt = props.axisFormat ?? props.format;
  const left = leftFor(ticks.map(axisFmt));
  const plotH = height - PAD.top - PAD.bottom;
  const y = (v: number) => PAD.top + plotH - ((v - lo) / (top - lo || 1)) * plotH;
  const step = n > 1 ? (width - left - PAD.right - 16) / (n - 1) : 0;
  const x = (i: number) => left + 8 + (n > 1 ? i * step : (width - left - PAD.right) / 2);
  const every = props.labelEvery ?? 1;
  return (
    <div
      ref={ref}
      className="relative"
      onPointerLeave={() => setHover(null)}
      onPointerMove={(e) => {
        if (n === 0) return;
        const r = e.currentTarget.getBoundingClientRect();
        const i = n > 1 ? Math.round((e.clientX - r.left - left - 8) / step) : 0;
        setHover(Math.max(0, Math.min(n - 1, i)));
      }}
    >
      {width > 0 && (
        <svg width={width} height={height} role="img" aria-label={props.series.map((s) => s.name).join("、")}>
          <YGrid ticks={ticks} y={y} width={width} format={axisFmt} left={left} />
          {props.labels.map((label, i) =>
            i % every === 0 || i === n - 1 ? (
              <text key={i} x={x(i)} y={height - 6} textAnchor="middle" className="fill-muted-foreground text-[11px] tabular-nums">
                {label}
              </text>
            ) : null,
          )}
          {hover !== null && <line x1={x(hover)} x2={x(hover)} y1={PAD.top} y2={y(lo)} stroke="var(--chart-axis)" strokeWidth={1} />}
          {props.series.map((s) => {
            const pts = s.values.flatMap((v, i) => (v === null ? [] : [{ i, v }]));
            return (
              <g key={s.key}>
                <path d={byHand(pts.map((p, j) => `${j ? "L" : "M"}${n2(x(p.i))} ${n2(y(p.v))}`).join(" "), "stroke", 110 + s.key.length, 0.6)} fill="none" stroke={s.color} strokeWidth={2.4} strokeLinejoin="round" strokeLinecap="round" />
                {pts.map((p) => (
                  <circle key={p.i} cx={x(p.i)} cy={y(p.v)} r={p.i === hover ? 4 : 2.5} fill={s.color} stroke="var(--card)" strokeWidth={p.i === hover ? 2 : 1} />
                ))}
              </g>
            );
          })}
        </svg>
      )}
      {hover !== null && (
        <Tip x={x(hover)} width={width}>
          <div className="mb-1 text-muted-foreground">{props.title ? props.title(hover) : props.labels[hover]}</div>
          {props.series.map((s) => (
            <TipRow key={s.key} color={s.color} value={s.values[hover] === null ? "—" : props.format(s.values[hover]!)} name={s.name} />
          ))}
        </Tip>
      )}
    </div>
  );
}

/** Part-to-whole at a glance (≤ 6 slices; fold the rest into 其他 before calling). */
export function Donut(props: { slices: { key: string; label: string; value: number; color: string }[]; format: Fmt; center?: ReactNode }) {
  const size = 168;
  const [hover, setHover] = useState<number | null>(null);
  const total = props.slices.reduce((s, x) => s + x.value, 0);
  const R = size / 2;
  const r0 = R - 18;
  const gap = props.slices.length > 1 ? 0.012 : 0; // radians of surface gap on each side
  let a = -Math.PI / 2;
  const arcs = props.slices.map((s) => {
    const span = total > 0 ? (s.value / total) * Math.PI * 2 : 0;
    const [a0, a1] = [a + gap, a + span - gap];
    a += span;
    if (a1 <= a0) return "";
    // the hand-drawn lines don't take arcs (A): each ring is short straight steps
    const pt = (rad: number, ang: number) => `${n2(R + rad * Math.cos(ang))} ${n2(R + rad * Math.sin(ang))}`;
    const ring = (rad: number, from: number, to: number) => {
      const n = Math.max(2, Math.ceil(Math.abs(to - from) / 0.08));
      return Array.from({ length: n + 1 }, (_, k) => pt(rad, from + ((to - from) * k) / n));
    };
    if (span >= Math.PI * 2 - 1e-6) {
      const o = ring(R - 1, 0, Math.PI * 2 - 0.02);
      const inn = ring(r0, Math.PI * 2 - 0.02, 0);
      return `M${o[0]} ${o.slice(1).map((q) => `L${q}`).join(" ")} L${inn[0]} ${inn.slice(1).map((q) => `L${q}`).join(" ")} Z`;
    }
    const o = ring(R - 1, a0, a1);
    const inn = ring(r0, a1, a0);
    return `M${o[0]} ${o.slice(1).map((q) => `L${q}`).join(" ")} L${inn[0]} ${inn.slice(1).map((q) => `L${q}`).join(" ")} Z`;
  });
  const h = hover !== null ? props.slices[hover] : null;
  return (
    <div className="relative shrink-0" style={{ width: size, height: size }} onPointerLeave={() => setHover(null)}>
      <svg width={size} height={size} role="img" aria-label={props.slices.map((s) => s.label).join("、")}>
        {total === 0 && <circle cx={R} cy={R} r={(R + r0) / 2} fill="none" stroke="var(--chart-grid)" strokeWidth={R - r0} />}
        {arcs.map((d, i) => (
          <g key={props.slices[i].key} opacity={hover === null || hover === i ? 1 : 0.45} className="transition-opacity duration-150" onPointerEnter={() => setHover(i)}>
            <path d={byHand(d, "fill", 530 + i, 0.6)} fill={props.slices[i].color} />
            <path d={byHand(d, "stroke", 540 + i, 0.6)} fill="none" stroke="var(--color-pen)" strokeWidth={1.3} strokeLinejoin="round" />
          </g>
        ))}
      </svg>
      <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center text-center">
        {h ? (
          <>
            <span className="text-xs text-muted-foreground">{h.label}</span>
            <span className="text-base font-bold">{props.format(h.value)}</span>
            <span className="text-xs text-muted-foreground tabular-nums">{total > 0 ? Math.round((h.value / total) * 100) : 0}%</span>
          </>
        ) : (
          props.center
        )}
      </div>
    </div>
  );
}

/** A ring of the sunburst: one node, its children drawn on the next ring out. */
export type SunNode = { key: string; label: string; value: number; color?: string; children?: SunNode[] };

const arc = (c: number, r0: number, r1: number, a0: number, a1: number) => {
  const pt = (rad: number, ang: number) => `${(c + rad * Math.cos(ang)).toFixed(2)},${(c + rad * Math.sin(ang)).toFixed(2)}`;
  if (a1 - a0 >= Math.PI * 2 - 1e-6) {
    const m = a0 + Math.PI;
    return `M${pt(r1, a0)}A${r1},${r1} 0 1 1 ${pt(r1, m)}A${r1},${r1} 0 1 1 ${pt(r1, a0)}ZM${pt(r0, a0)}A${r0},${r0} 0 1 0 ${pt(r0, m)}A${r0},${r0} 0 1 0 ${pt(r0, a0)}Z`;
  }
  const large = a1 - a0 > Math.PI ? 1 : 0;
  return `M${pt(r1, a0)}A${r1},${r1} 0 ${large} 1 ${pt(r1, a1)}L${pt(r0, a1)}A${r0},${r0} 0 ${large} 0 ${pt(r0, a0)}Z`;
};

/** Sunburst (DevJanitor's 磁盘): the center is `root`, each ring one level down, angles by size (a child's
 * share of its parent; what's too small to draw is left empty). The first ring takes `color` or the chart
 * colors in order; deeper rings are their first-ring ancestor's color, lighter. Hover names a segment in the
 * middle; clicking one calls `onPick`. The page lists the same nodes beside it. */
export function Sunburst(props: { root: SunNode; format: Fmt; size?: number; onPick?: (n: SunNode) => void; center?: ReactNode }) {
  const size = props.size ?? 320;
  const rings = 3;
  const c = size / 2;
  const hole = size * 0.2;
  const band = (c - hole - 2) / rings;
  const [hover, setHover] = useState<SunNode | null>(null);
  const segs: { n: SunNode; d: string; color: string; depth: number; top: number }[] = [];
  const walk = (n: SunNode, a0: number, a1: number, depth: number, color: string | null, top: number) => {
    if (depth >= rings || !n.children?.length || n.value <= 0) return;
    let a = a0;
    n.children.forEach((k, i) => {
      const span = (k.value / n.value) * (a1 - a0);
      const b0 = a;
      a += span;
      if (span < 0.006 || k.value <= 0) return;
      const own = color ?? k.color ?? (i < 6 ? `var(--chart-${i + 1})` : "var(--chart-other)");
      const t = depth === 0 ? i : top;
      const gap = span > 0.02 ? 0.0035 : 0;
      segs.push({ n: k, d: arc(c, hole + depth * band + 1, hole + (depth + 1) * band - 1, b0 + gap, b0 + span - gap), color: own, depth, top: t });
      walk(k, b0, b0 + span, depth + 1, own, t);
    });
  };
  walk(props.root, -Math.PI / 2, Math.PI * 1.5, 0, null, 0);
  const total = props.root.value;
  return (
    <div className="relative shrink-0" style={{ width: size, height: size }} onPointerLeave={() => setHover(null)}>
      <svg width={size} height={size} role="img" aria-label={(props.root.children ?? []).map((s) => s.label).join("、")}>
        <circle cx={c} cy={c} r={hole + band / 2} fill="none" stroke="var(--chart-grid)" strokeWidth={band - 2} />
        {segs.map((s) => (
          <path
            key={s.n.key}
            d={s.d}
            fill={s.color}
            fillOpacity={hover === null ? 1 - s.depth * 0.28 : hover === s.n ? 1 : 0.35 - s.depth * 0.08}
            className={`transition-[fill-opacity] duration-150 ${props.onPick ? "cursor-pointer" : ""}`}
            onPointerEnter={() => setHover(s.n)}
            onClick={() => props.onPick?.(s.n)}
          />
        ))}
      </svg>
      <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center px-[22%] text-center">
        {hover ? (
          <>
            <span className="max-w-full truncate text-xs text-muted-foreground">{hover.label}</span>
            <span className="text-base font-bold tabular-nums">{props.format(hover.value)}</span>
            <span className="text-xs text-muted-foreground tabular-nums">{total > 0 ? Math.round((hover.value / total) * 100) : 0}%</span>
          </>
        ) : (
          props.center
        )}
      </div>
    </div>
  );
}

/** Ranked rows: label · thin bar · value (also the table view of a chart). */
export function BarList(props: {
  rows: { key: string; label: ReactNode; value: number; color?: string; detail?: ReactNode }[];
  format: Fmt;
  max?: number;
}) {
  const max = props.max ?? Math.max(0, ...props.rows.map((r) => r.value));
  return (
    <ul className="space-y-1.5">
      {props.rows.map((r) => (
        <li key={r.key} className="grid grid-cols-[minmax(4rem,8rem)_1fr_auto] items-center gap-3 text-sm">
          <span className="flex min-w-0 items-center gap-1.5">
            {r.color && <span className="size-2.5 shrink-0 rounded-sm" style={{ background: r.color }} />}
            <span className="truncate">{r.label}</span>
          </span>
          <span className="h-2 overflow-hidden rounded-full bg-muted">
            <span className="block h-full rounded-full" style={{ width: `${max > 0 ? (r.value / max) * 100 : 0}%`, background: r.color ?? "var(--chart-1)" }} />
          </span>
          <span className="text-right tabular-nums">
            {props.format(r.value)}
            {r.detail && <span className="ml-2 text-xs text-muted-foreground">{r.detail}</span>}
          </span>
        </li>
      ))}
    </ul>
  );
}

/** One horizontal bar split into parts of a whole (`total`; what's left stays empty); hover a part for its
 * value, and the legend below lists every part with its value (nothing hover-only). */
export function StackBar(props: { segments: { key: string; label: string; value: number; color: string }[]; total: number; format: Fmt; label: string }) {
  const [ref, w] = useWidth();
  const [hover, setHover] = useState<number | null>(null);
  const total = Math.max(props.total, props.segments.reduce((a, s) => a + s.value, 0), 1);
  let at = 0;
  const parts = props.segments.map((s) => {
    const p = { ...s, left: at / total, width: s.value / total };
    at += s.value;
    return p;
  });
  const h = hover == null ? null : parts[hover];
  return (
    <div>
      <div ref={ref} className="relative" onMouseLeave={() => setHover(null)}>
        <div role="img" aria-label={`${props.label}：${props.segments.map((s) => `${s.label} ${props.format(s.value)}`).join("、")}`} className="flex h-2.5 gap-px overflow-hidden rounded-full bg-muted">
          {parts.map((p, i) => (
            <div key={p.key} className="h-full shrink-0 transition-opacity" style={{ width: `${p.width * 100}%`, background: p.color, opacity: hover == null || hover === i ? 1 : 0.5 }} onMouseEnter={() => setHover(i)} />
          ))}
        </div>
        {h && w > 0 && (
          <Tip x={(h.left + h.width / 2) * w} width={w}>
            <TipRow color={h.color} value={props.format(h.value)} name={h.label} />
          </Tip>
        )}
      </div>
      <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
        {props.segments.map((s) => (
          <span key={s.key} className="flex items-center gap-1.5">
            <span className="size-2.5 rounded-sm" style={{ background: s.color }} />
            {s.label}
            <span className="text-foreground tabular-nums">{props.format(s.value)}</span>
          </span>
        ))}
      </div>
    </div>
  );
}

/** Budget meter: fill turns amber near the limit and red past it; the label says so too. */
export function Meter(props: { value: number; max: number }) {
  const ratio = props.max > 0 ? props.value / props.max : 0;
  const color = ratio > 1 ? "var(--destructive)" : ratio >= 0.9 ? "var(--status-doing-fg)" : "var(--status-done-fg)";
  return (
    <div className="h-2 overflow-hidden rounded-full bg-muted" role="meter" aria-valuenow={props.value} aria-valuemax={props.max}>
      <div className="h-full rounded-full" style={{ width: `${Math.min(1, ratio) * 100}%`, background: color }} />
    </div>
  );
}

/** Activity grid (after Flomo / GitHub): one column per week, Monday on top, the last 16 weeks
 * up to `today`; 4 steps of --chart-3 by share of the busiest day. Hover = native title; click a
 * day with entries to select it (the page lists them, so nothing is hover-only). */
export function Heatmap(props: {
  counts: Map<string, number>;
  today: string;
  selected?: string | null;
  onSelect?: (day: string) => void;
  title: (day: string, n: number) => string;
}) {
  const weeks = 16;
  const t = new Date(`${props.today}T00:00:00`);
  const monday = new Date(t);
  monday.setDate(t.getDate() - ((t.getDay() + 6) % 7) - (weeks - 1) * 7);
  const cols: { day: string; month: number; date: number }[][] = [];
  for (let w = 0; w < weeks; w++) {
    const col = [];
    for (let i = 0; i < 7; i++) {
      const d = new Date(monday);
      d.setDate(monday.getDate() + w * 7 + i);
      col.push({ day: toYmd(d), month: d.getMonth() + 1, date: d.getDate() });
    }
    cols.push(col);
  }
  const max = Math.max(1, ...cols.flat().map((c) => props.counts.get(c.day) ?? 0));
  const fill = (n: number) =>
    n === 0 ? "var(--chart-grid)" : `color-mix(in srgb, var(--chart-3) ${[0, 35, 60, 80, 100][Math.min(4, Math.ceil((n / max) * 4))]}%, transparent)`;
  return (
    <div role="group" aria-label="每天记了几条">
      <div className="mb-1 grid gap-[3px] text-[10px] leading-none text-muted-foreground" style={{ gridTemplateColumns: `repeat(${weeks}, minmax(0, 1fr))` }}>
        {cols.map((col, w) => {
          const first = col.find((c) => c.date === 1);
          return <span key={w} className="overflow-visible whitespace-nowrap">{first ? `${first.month}月` : w === 0 && !cols.slice(1, 3).flat().some((c) => c.date === 1) ? `${col[0].month}月` : ""}</span>;
        })}
      </div>
      <div className="grid grid-flow-col grid-rows-7 gap-[3px]" style={{ gridTemplateColumns: `repeat(${weeks}, minmax(0, 1fr))` }}>
        {cols.flat().map((c) => {
          if (c.day > props.today) return <span key={c.day} />;
          const n = props.counts.get(c.day) ?? 0;
          const on = props.selected === c.day;
          return (
            <button
              key={c.day}
              type="button"
              title={props.title(c.day, n)}
              aria-label={props.title(c.day, n)}
              aria-pressed={on}
              disabled={n === 0 && !on}
              onClick={() => props.onSelect?.(c.day)}
              className={`aspect-square rounded-[3px] outline-none focus-visible:ring-2 focus-visible:ring-ring ${on ? "ring-2 ring-foreground" : ""}`}
              style={{ background: fill(n) }}
            />
          );
        })}
      </div>
    </div>
  );
}

/** The box a chart sits in on a stats page (钱来钱往 报表, 求职 统计): small title, optional actions on its right. */
export function ChartCard(props: { title: string; actions?: ReactNode; children: ReactNode }) {
  return (
    <section className="rounded-card border bg-card px-4 py-3">
      <div className="mb-3 flex items-center justify-between">
        <h3 className="text-sm text-muted-foreground">{props.title}</h3>
        {props.actions}
      </div>
      {props.children}
    </section>
  );
}
