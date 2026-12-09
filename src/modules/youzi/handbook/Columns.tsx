// 手册: what several chapters share. Columns: a chapter's sections in two columns when the chapter is wide (handbook.css,
// like DevJanitor's 环境), split where the two come closest in height (by `weight`, about rows) — the left column takes the
// first ones, so one column (narrow) reads in the same order. ViewDialog: a row's dialog (工具, 提示词, 看全文, 历史).
import type { ReactNode } from "react";
import { Modal } from "@/shared/Modal";
import "./handbook.css";

export type ColumnItem = { key: string; weight: number; node: ReactNode };

/** The split index: items[0..k] left, the rest right, the taller of the two as short as it gets. */
function split(weights: number[]): number {
  const total = weights.reduce((a, w) => a + w, 0);
  let best = weights.length;
  let bestMax = total;
  let left = 0;
  for (let k = 1; k < weights.length; k++) {
    left += weights[k - 1];
    const max = Math.max(left, total - left);
    if (max < bestMax) {
      bestMax = max;
      best = k;
    }
  }
  return best;
}

/** `roomy`: two columns only from a wider chapter (cards with flow charts). */
export function Columns(props: { items: ColumnItem[]; roomy?: boolean }) {
  const items = props.items.filter((i) => i.node != null && i.node !== false);
  const k = split(items.map((i) => i.weight));
  return (
    <div className="hb-wide">
      <div className={`hb-cols ${props.roomy ? "hb-roomy" : ""}`}>
        {[items.slice(0, k), items.slice(k)].filter((col) => col.length).map((col, c) => (
          <div key={c} className="hb-col">
            {col.map((i) => (
              <div key={i.key}>{i.node}</div>
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}

/** A row in a chapter's card that opens its dialog. */
export const ROW = "flex w-full items-center gap-3 px-4 py-2.5 text-left outline-none hover:bg-muted/40 focus-visible:ring-2 focus-visible:ring-ring";

/** A row's dialog: what it shows scrolls inside, 关闭 (and Esc) closes. */
export function ViewDialog(props: { title: string; onClose: () => void; children: ReactNode; footerLeft?: ReactNode; narrow?: boolean }) {
  return (
    <Modal title={props.title} size={props.narrow ? undefined : "xl"} wide={props.narrow} error={null} onClose={props.onClose} cancelLabel="关闭" footerLeft={props.footerLeft}>
      <div className="-m-1 max-h-[62vh] overflow-y-auto p-1">{props.children}</div>
    </Modal>
  );
}
