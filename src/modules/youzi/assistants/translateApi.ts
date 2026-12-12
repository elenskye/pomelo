// Translator (Rust youzi/assistants/translate.rs).
import { invoke } from "@tauri-apps/api/core";

/** 翻译 (assistants/translate.rs): its settings (`model` a 预设, null = 柚子现在选的; `keywords`: group → choice). */
export type TranslateSettings = { source: string; target: string; model: string | null; prompt: string; keywords: Record<string, string> };
type TranslateGroup = { key: string; name: string; choices: { key: string; label: string; says: string }[] };
/** The last time (input, output, how it ended) and, while it runs, its status. */
export type TranslateView = {
  settings: TranslateSettings;
  input: string;
  output: string;
  error: string | null;
  modelName: string | null;
  running: boolean;
  status: string | null;
  lists: { languages: { code: string; name: string }[]; groups: TranslateGroup[] };
};

export const translateApi = {
  // ---- 助手 · 翻译 (assistants/translate.rs) ----
  translate: () => invoke<TranslateView>("youzi_translate"),
  translateSettings: (settings: TranslateSettings) => invoke<TranslateView>("youzi_translate_settings", { settings }),
  translateInput: (input: string) => invoke<void>("youzi_translate_input", { input }),
  translatePreview: (settings: TranslateSettings) => invoke<string>("youzi_translate_preview", { settings }),
  /** Returns at once; poll `translate` while it runs. */
  translateRun: (input: string, settings: TranslateSettings) => invoke<TranslateView>("youzi_translate_run", { input, settings }),
  translateStop: () => invoke<TranslateView>("youzi_translate_stop"),
};
