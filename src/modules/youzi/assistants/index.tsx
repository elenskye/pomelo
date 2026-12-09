// 助手 (v0.4.5 阶段 8; Rust youzi/assistants/): small agents with their own page. Built in: Translator,
// Pub2MD, Seeker, Rater, Importer and DevJanitor; their names are the user's to choose. Since v0.7 each one is a
// module of its own (`/translate`, `/pub2md`, `/seeker`, `/rater`, `/janitor`; app/modules.ts), still listed in
// 柚子's left column. Importer has no page: it is 钱来钱往 · 导入账单 (`to` in modules.ts).
import { Bird } from "@/shared/icons";
import { moduleById, splitPath } from "@/app/modules";
import { usePageContext } from "@/app/pageContext";
import { useLocation } from "react-router";
import { markSvg, YouziBadge } from "@/shared/marks";
import { PageHeader } from "@/shared/ui";
import { JanitorPage } from "./Janitor";
import { Pub2mdPage } from "./Pub2md";
import { RaterPage } from "./Rater";
import { SeekerPage } from "./Seeker";
import { TranslatePage } from "./Translate";

/** A 助手 as a module: its title (with 柚子's bird) over its page. */
export default function AssistantModule(props: { which: "translate" | "pub2md" | "seeker" | "rater" | "janitor" }) {
  const m = moduleById(props.which);
  const sub = splitPath(useLocation().pathname).sub;
  // 柚子 小窗 knows which 助手 page (its 手册 too)
  usePageContext({ module: props.which, page: m.subs?.find((s) => s.value === sub)?.label ?? null });
  return (
    <div className="relative flex h-full min-h-0 flex-col">
      <PageHeader title={m.label} badge={markSvg("pomelo-normal") ? <YouziBadge size={18} /> : <Bird size={14} aria-label="柚子的助手" style={{ color: "var(--module-youzi)" }} />} />
      {props.which === "translate" ? <TranslatePage /> : props.which === "pub2md" ? <Pub2mdPage /> : props.which === "rater" ? <RaterPage /> : props.which === "janitor" ? <JanitorPage /> : <SeekerPage />}
    </div>
  );
}
