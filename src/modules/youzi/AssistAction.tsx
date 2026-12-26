// The way from a module's page to 柚子's assistants (做简历, 呦呦漫游's English drafts). Light on purpose: module pages
// import this (no Markdown / formula libraries).
import type { ReactNode } from "react";
import { Sparkles } from "@/shared/icons";
import { useHiddenModules } from "@/app/hidden";

/** A small button in a field's label row (淡墨, a star). */
export function AssistAction(props: { onClick: () => void; disabled?: boolean; children: ReactNode }) {
  return (
    <button
      type="button"
      disabled={props.disabled}
      onClick={props.onClick}
      className="-my-0.5 inline-flex shrink-0 items-center gap-1 rounded-control px-1.5 py-0.5 text-xs text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60"
    >
      <Sparkles size={12} className={props.disabled ? "animate-pulse" : ""} /> {props.children}
    </button>
  );
}

/** They are 柚子's: gone while 柚子 is hidden. */
export function useAssistOn() {
  const [hidden] = useHiddenModules();
  return !hidden.includes("youzi");
}
