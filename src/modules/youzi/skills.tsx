// Asking for skills from the input (the 柚子 page, the 小窗, Rater's 复盘): 「/名称」 and 联网 pick them for the next question;
// chips above the input show them.
import { useState } from "react";
import { X } from "@/shared/icons";
import { useToast } from "@/shared/feedback";
import { useSkills, type Skill } from "./api";

/** The skills each draft asks for (「/名称」, 联网): only for its next question. */
export function useAskedSkills(draftKey: string) {
  const skills = useSkills().data ?? [];
  const toast = useToast();
  const [asked, setAsked] = useState<Record<string, string[]>>({});
  const now = asked[draftKey] ?? [];
  const usable = skills.filter((s) => s.enabled && s.ready);
  const toggle = (key: string) => {
    const s = skills.find((x) => x.key === key);
    if (!s?.enabled) return;
    if (!s.ready) return toast(`${s.name}缺 ${s.keys.filter((k) => k.required).map((k) => k.label).join("、")}`, "error");
    setAsked((m) => ({ ...m, [draftKey]: now.includes(key) ? now.filter((k) => k !== key) : [...now, key] }));
  };
  const clear = (key: string) => setAsked(({ [key]: _, ...rest }) => rest);
  return { skills, asked: now, usable: usable.map((s) => ({ key: s.key, name: s.name })), toggle, clear };
}

/** Above the input: the skills the next question asks for. */
export function SkillChips(props: { skills: Skill[]; asked: string[]; onRemove: (key: string) => void }) {
  return (
    <>
      {props.asked.map((k) => {
        const s = props.skills.find((x) => x.key === k);
        return (
          <span key={k} className="inline-flex h-6 items-center gap-1 rounded-full bg-accent pr-1 pl-2.5 text-xs text-accent-foreground">
            {s?.command ?? k}
            <button type="button" aria-label={`不用${s?.name ?? k}`} onClick={() => props.onRemove(k)} className="rounded-full p-0.5 outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring">
              <X size={11} />
            </button>
          </span>
        );
      })}
    </>
  );
}
