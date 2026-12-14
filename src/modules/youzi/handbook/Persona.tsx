// 手册 → 人格: 柚子's persona, which the main conversation, the temp ones, 定时任务, 今日简报 and 年度总结 are told
// (Rust prompts.rs; only a changed one is stored). It saves when the field loses focus, one ⌘Z step; 恢复默认 goes back
// to the program's. Below it the 底线, read only: it comes before the persona.
import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Lock, RotateCcw } from "@/shared/icons";
import { MdField } from "@/shared/editor/MdField";
import { errorText, useToast } from "@/shared/feedback";
import { Tip } from "@/shared/handParts";
import { Button } from "@/shared/ui";
import { PERSONA_KEY, youziApi } from "../api";

export function PersonaChapter() {
  const qc = useQueryClient();
  const toast = useToast();
  const persona = useQuery({ queryKey: PERSONA_KEY, queryFn: youziApi.persona }).data;
  const [text, setText] = useState<string | null>(null);
  // a save, ⌘Z or 恢复默认 elsewhere: the field follows unless it holds other text (typed during a save, a failed one)
  useEffect(() => setText((t) => (t === persona?.text ? null : t)), [persona?.text]);
  const shown = text ?? persona?.text ?? "";
  const sent = useRef<string | null>(null);
  const save = async (value: string | null) => {
    sent.current = value;
    if (value === null) setText(null); // 恢复默认: the field's text goes too
    try {
      await youziApi.personaSave(value);
      await qc.invalidateQueries({ queryKey: PERSONA_KEY });
    } catch (e) {
      sent.current = null;
      toast(errorText(e), "error");
      return; // the typed text stays in the field
    }
    setText((t) => (t === value ? null : t)); // typed during the round trip: stays, saved on the next blur
  };
  // the field going away while focused fires no blur
  const live = useRef({ text, saved: persona?.text, save });
  live.current = { text, saved: persona?.text, save };
  useEffect(
    () => () => {
      const { text: t, saved, save: go } = live.current;
      if (t != null && t !== saved && t !== sent.current && t.trim()) void go(t);
    },
    [],
  );
  if (!persona) return null;
  return (
    <div className="space-y-6 pb-4">
      <section className="space-y-2">
        <div className="flex items-center justify-end gap-2">
          <Button variant="ghost" disabled={!persona.changed && text == null} onClick={() => void save(null)}>
            <RotateCcw size={14} /> 恢复默认
          </Button>
        </div>
        <MdField
          label="人格"
          rows={18}
          value={shown}
          onChange={setText}
          onBlur={() => {
            if (text == null || text === persona.text) return setText(null);
            if (!text.trim()) {
              toast("人格不能为空", "error");
              return setText(null);
            }
            void save(text);
          }}
        />
      </section>
      <section className="space-y-2">
        <h2 className="flex items-center gap-1.5 text-base font-bold">
          底线
          <span className="pm-tip-host inline-flex text-muted-foreground">
            <Lock size={14} />
            <Tip>改不了</Tip>
          </span>
        </h2>
        <ul className="list-disc space-y-0.5 pl-5 text-sm text-muted-foreground">
          {persona.floor.map((f) => (
            <li key={f}>{f}</li>
          ))}
        </ul>
      </section>
    </div>
  );
}
