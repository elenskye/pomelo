import { diff } from "@/shared/diff";

/** The new text with what changed marked: removed struck through, added on 浅柚红. */
export function DiffView(props: { from: string; to: string }) {
  return (
    <p className="selectable max-h-60 overflow-y-auto rounded-control bg-background px-2.5 py-2 leading-relaxed whitespace-pre-wrap">
      {diff(props.from, props.to).map((p, i) =>
        p.kind === "same" ? (
          <span key={i}>{p.text}</span>
        ) : p.kind === "del" ? (
          <del key={i} className="text-muted-foreground decoration-destructive/60">
            {p.text}
          </del>
        ) : (
          <ins key={i} className="rounded-[3px] bg-accent text-accent-foreground no-underline">
            {p.text}
          </ins>
        ),
      )}
    </p>
  );
}
