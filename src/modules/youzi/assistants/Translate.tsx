// 翻译 (the first 助手; rules in Rust assistants/translate.rs): three tabs (手册: handbook/AssistantBook.tsx). 翻译: 源语言 ⇄ 目标语言, 模型 and 思考 in
// one row, 原文 above and 译文 below (copy; while it runs the status, after it the model it used and how it
// ended). 提示词: the user's own paragraph, one keyword per group (click again to drop it) and what the
// model is told. Settings are saved as they change, the 原文 as typed; only the last time is kept. A run
// goes on in Rust when the page is left: the page polls while it runs. ⌘↩ in 原文 translates. The working
// parts are in translator.tsx (the 速记小窗 translates too).
import { useQuery } from "@tanstack/react-query";
import { Button, TextArea } from "@/shared/ui";
import { youziApi, type TranslateSettings, type TranslateView } from "../api";
import { ProfilePicker } from "../ModelMenu";
import { useSubNav, useSubPage } from "@/app/subpage";
import { LanguagePickers, TranslateOutput, useTranslator } from "./translator";
import { MdField } from "@/shared/editor/MdField";
import { chipLook } from "./select";
import { AssistantBook } from "../handbook/AssistantBook";

type Tab = "translate" | "prompt" | "handbook";

export function TranslatePage() {
  const [tab, setTab] = useSubPage<Tab>("translate");
  useSubNav("translate", (p) => setTab(p as Tab));
  const { data, input, settings, typed, change, run, stop } = useTranslator();
  if (tab === "handbook")
    return (
      <div className="flex min-h-0 min-w-0 flex-1 flex-col px-8">
        <div className="-m-1 min-h-0 flex-1 overflow-y-auto p-1">
          <div className="mx-auto max-w-3xl py-5 text-sm">
            <AssistantBook id="translate" presets />
          </div>
        </div>
      </div>
    );
  if (!data || input == null || !settings) return <div className="flex-1" />;
  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col px-8 pb-1">
      <div className="mx-auto flex min-h-0 w-full max-w-4xl flex-1 flex-col gap-3">
        {tab === "translate" ? (
          <TranslateTab data={data} input={input} settings={settings} onInput={typed} onSettings={change} onRun={run} onStop={stop} />
        ) : (
          <PromptTab data={data} settings={settings} onSettings={change} />
        )}
      </div>
    </div>
  );
}

function TranslateTab(props: {
  data: TranslateView;
  input: string;
  settings: TranslateSettings;
  onInput: (v: string) => void;
  onSettings: (s: TranslateSettings) => void;
  onRun: () => void;
  onStop: () => void;
}) {
  const { data, settings: s } = props;
  return (
    <>
      <div className="flex flex-wrap items-center gap-2">
        <LanguagePickers data={data} settings={s} onSettings={props.onSettings} />
        <span className="mx-1 h-4 border-l" />
        <ProfilePicker label="模型" follow="柚子现在选的" value={s.model} onChange={(v) => props.onSettings({ ...s, model: v })} />
        <div className="flex-1" />
        {data.running ? (
          <Button onClick={props.onStop}>停止</Button>
        ) : (
          <Button variant="primary" disabled={!props.input.trim()} onClick={props.onRun}>
            翻译
          </Button>
        )}
      </div>
      <TextArea
        aria-label="原文"
        value={props.input}
        readOnly={data.running}
        onChange={(e) => props.onInput(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && !e.nativeEvent.isComposing) {
            e.preventDefault();
            props.onRun();
          }
        }}
        className="min-h-24 flex-1 font-reading text-[15px]"
      />
      <TranslateOutput data={data} className="min-h-24 flex-1" />
    </>
  );
}

function PromptTab(props: { data: TranslateView; settings: TranslateSettings; onSettings: (s: TranslateSettings, later?: boolean) => void }) {
  const s = props.settings;
  const preview = useQuery({ queryKey: ["youzi", "translate-preview", JSON.stringify({ ...s, model: null })], queryFn: () => youziApi.translatePreview(s), staleTime: 0, refetchOnMount: "always" });
  const pick = (group: string, choice: string) => {
    const keywords = { ...s.keywords };
    if (keywords[group] === choice) delete keywords[group];
    else keywords[group] = choice;
    props.onSettings({ ...s, keywords });
  };
  return (
    <div className="-m-1 flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-1 pb-4 text-sm">
      <div className="flex flex-col gap-1.5">
        <span>我的提示词</span>
        <MdField label="我的提示词" rows={5} value={s.prompt} onChange={(prompt) => props.onSettings({ ...s, prompt }, true)} className="font-reading" />
      </div>
      <div className="flex flex-col gap-2.5">
        {props.data.lists.groups.map((g) => (
          <div key={g.key} className="flex items-center gap-3">
            <span className="w-20 shrink-0 text-muted-foreground">{g.name}</span>
            <div role="radiogroup" aria-label={g.name} className="flex flex-wrap gap-1.5">
              {g.choices.map((c) => {
                const on = s.keywords[g.key] === c.key;
                return (
                  <button
                    key={c.key}
                    type="button"
                    role="radio"
                    aria-checked={on}
                    onClick={() => pick(g.key, c.key)}
                    {...chipLook(on)}
                  >
                    {c.label}
                  </button>
                );
              })}
            </div>
          </div>
        ))}
      </div>
      {preview.data && (
        <div className="flex flex-col gap-1.5 border-t pt-4">
          <span className="text-muted-foreground">发给模型的说明</span>
          <p className="selectable font-reading leading-relaxed whitespace-pre-wrap text-muted-foreground">{preview.data.replace(/^【柚子翻译】/, "")}</p>
        </div>
      )}
    </div>
  );
}
