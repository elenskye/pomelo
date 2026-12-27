// What the page does for the native editor's bar, menus and suggestions (Does.swift): gives it the hand-drawn icons and the
// bar's hand-drawn edge, answers what `[[`, `#` and a code block's language could become, keeps the language written last,
// and opens the boxes that stay the page's: 记到念念不忘, 柚子链接…, the icon libraries. What they put into the text goes back
// with the revision it was asked at: the editor writes it only while the text is still that one.
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useHiddenModules } from "@/app/hidden";
import { MdMenu } from "@/shared/editor/MdMenu";
import { errorText, useToast } from "@/shared/feedback";
import type { Anchor } from "@/shared/fit";
import { handNs } from "@/shared/hand";
import { languages } from "@/shared/highlight";
import { ClipBox } from "@/shared/links/ClipBox";
import { LinkPicker, linkable, linkText } from "@/shared/links/LinkPicker";
import { dayText, escapeName, linksApi } from "@/shared/links/links";
import { markSvg } from "@/shared/marks";
import { useSetting } from "@/shared/settings";
import { articlesApi } from "./api";
import type { EditorProps } from "./types";

/** Chosen in a menu of the editor's: about these words, at this place on the page, in this revision. */
export type NativeAsk = { kind: "ask"; what: "clip" | "link" | "icons" | "siteIcons"; from: number; to: number; rev: number; words: string; left: number; top: number; bottom: number };
export type NativeSuggest = { kind: "suggest"; no: number; what: "link" | "tag" | "lang"; query: string };
const isString = (v: unknown): v is string => typeof v === "string";
export type NativeDo = <T>(what: object) => Promise<T | null>;

const ICONS = ["heading", "chevron-down", "bold", "italic", "underline", "strikethrough", "highlighter", "list", "list-ordered", "list-checks", "quote", "code", "link-2", "wikilink", "paperclip", "ellipsis", "pin", "pin-off", "feather", "pen-line", "lightbulb", "star", "triangle-alert", "flame"];
/** `sizes`: every size the bar can have, the floating one's last (FormatBar.swift `sizes`). */
function dress(sizes: [number, number][]) {
  const hand = handNs();
  return {
    icons: Object.fromEntries(ICONS.flatMap((n) => { const s = markSvg(`icons/${n}`); return s ? [[n, s]] : []; })),
    edges: hand ? Object.fromEntries(sizes.map(([w, h], i) => [`${w}x${h}`, hand.wob(w, h, { r: 12, amp: 0.6, sw: 1.6, pad: 4, seed: i === sizes.length - 1 ? 1871 : 1870, fill: "currentColor" })])) : {},
  };
}

export type ToolsHandle = { ask: (a: NativeAsk) => void; suggest: (s: NativeSuggest) => void; lang: (to: string) => void };

export function NativeTools(props: { open: number; editor: EditorProps; id: () => number | null; save: () => Promise<boolean>; send: NativeDo; handle: React.RefObject<ToolsHandle | null> }) {
  const { editor: p, send } = props;
  const toast = useToast();
  const [hidden] = useHiddenModules();
  const [clip, setClip] = useState<{ at: Anchor; text: string } | null>(null);
  const [linking, setLinking] = useState<NativeAsk | null>(null);
  const [icons, setIcons] = useState<NativeAsk | null>(null);
  // a box closed: the keyboard goes back to the text, unless it was taken elsewhere
  const boxed = !!(clip || linking || icons), was = useRef(false);
  useEffect(() => {
    if (was.current && !boxed && !document.activeElement?.matches("input, textarea, [contenteditable]")) void invoke("native_focus", { open: props.open, on: true }).catch(console.error);
    was.current = boxed;
  }, [boxed]); // eslint-disable-line react-hooks/exhaustive-deps
  const report = (e: unknown) => toast(errorText(e), "error");

  useEffect(() => { void send<[number, number][]>({ act: "sizes" }).then((s) => s && send({ act: "dress", ...dress(s) })).catch(console.error); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { void send({ act: "bar", mode: p.readOnly ? "none" : p.look.bar }).catch(console.error); }, [p.look.bar, p.readOnly]); // eslint-disable-line react-hooks/exhaustive-deps

  const [lang, setLang] = useSetting("articles.codeLang", "", isString);
  useEffect(() => { void send({ act: "code", lang }).catch(console.error); }, [lang]); // eslint-disable-line react-hooks/exhaustive-deps

  const write = (a: NativeAsk, from: number, to: number, text: string) =>
    void send<boolean>({ act: "write", from, to, rev: a.rev, text }).then((ok) => { if (!ok) toast("正文变了，没写进去", "error"); }).catch(report);
  const anchor = (a: NativeAsk): Anchor => ({ left: a.left - 8, top: a.top, bottom: a.bottom });
  const clipNote = async (a: NativeAsk) => {
    const words = a.words.trim();
    if (!words) return toast("先选一段");
    // (saved first, for the title the link names)
    await props.save();
    const id = props.id();
    const title = id !== null ? (await articlesApi.get(id).catch(() => null))?.title : null;
    setClip({ at: anchor(a), text: title ? `${words}\n来自 [[${escapeName(title)}]]\n` : `${words}\n` });
  };
  props.handle.current = {
    lang: setLang,
    ask: (a) => {
      if (p.readOnly) return;
      if (a.what === "clip") void clipNote(a).catch(report);
      else if (a.what === "link") setLinking(a);
      else setIcons(a);
    },
    suggest: (s) => {
      const answer = (items: { title: string; mark: string | null; insert: string; meta?: string | null }[]) => void send({ act: "suggested", no: s.no, items }).catch(console.error);
      if (s.what === "link") {
        void linksApi.suggest(s.query, hidden, p.article ? ["articles", p.article.id] : null).then((r) => answer(r.map((t) => ({ title: t.title || "无标题", mark: t.module, insert: t.target, meta: (t.module === "articles" || t.module === "notes" ? dayText(t.date) : t.meta) || null })))).catch(() => answer([]));
        return;
      }
      if (s.what === "lang") {
        void languages(s.query).then((r) => answer(r.map((l) => ({ title: l.name, mark: null, insert: l.name, meta: l.called || null })))).catch(() => answer([]));
        return;
      }
      const q = s.query, low = q.toLowerCase();
      answer(p.tags.includes(q) ? [] : p.tags.filter((t) => t.toLowerCase().includes(low)).sort((a, b) => Number(!a.startsWith(q)) - Number(!b.startsWith(q))).slice(0, 8).map((t) => ({ title: `#${t}`, mark: null, insert: t })));
    },
  };
  return (
    <>
      {clip && <ClipBox at={clip.at} text={clip.text} onClose={() => setClip(null)} />}
      {linking && <LinkPicker at={anchor(linking)} except={p.article ? ["articles", p.article.id] : null} onPick={(t) => { setLinking(null); write(linking, linkable(linking.words) ? linking.from : linking.to, linking.to, linkText(t.target, linkable(linking.words) ? linking.words : "")); }} onClose={() => setLinking(null)} />}
      {icons && <MdMenu x={icons.left} y={icons.bottom + 6} formats={[]} libraries={[icons.what === "icons" ? "pomelo" : "site"]} host={document.body} onFormat={() => {}} onInsert={(text) => write(icons, icons.from, icons.to, text)} onClose={() => setIcons(null)} />}
    </>
  );
}
