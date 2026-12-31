// The page the native editor borrows pictures from (render.html in the hidden window `render-<n>`, render.rs; asked by
// native/editor/Sources/Render/WebRenderer.swift, one job at a time). `pomeloRender(job)` draws a formula, a diagram, a
// set-in note or a sticker with the writing box's own renderers and styles, its top-left corner at the window's, waits
// until fonts and pictures are in and says how big it is; Swift then takes that box as a PDF. Code comes back as coloured
// ranges. Rules:
// - The background stays transparent. Light or dark is the job's, the palette the one chosen in 设置.
// - What WebKit's PDF draws otherwise than the screen is put right in render.css; look at new things with a PDF, not in a browser.
// - w, h are whole px, `descent` the px under the baseline (0 for a block); a spot is a box in the picture that can be clicked.
// - `error`: what the web shows in the thing's place. `gone`: there is no such note / sticker.
// - The window is hidden: no requestAnimationFrame, no timers (they are held back there); wait for the things themselves.
// - The window may only call `settings_get` and `links_lookup` (render.rs READS).
import "@/index.css";
import "@/modules/articles/articles.css";
import "@/shared/links/links.css";
import "@/shared/editor/md-menu.css";
import "./render.css";
import { effectiveLooks, readLooks, stickerHtml } from "@/app/looks";
import { ASSISTANT_MODULES, MODULES, moduleById } from "@/app/modules";
import { diagramReady, fontsIn, renderCode, renderMath } from "@/modules/articles/render";
import { DEFAULT_APPEARANCE, isAppearance } from "@/shared/appearance";
import { iconHtml, setIconDrawer } from "@/shared/editor/inlineIcon";
import { errorText } from "@/shared/feedback";
import { allLanguages } from "@/shared/highlight";
import { libraryIcon } from "@/shared/iconLibrary";
import { api } from "@/shared/ipc";
import { linksApi } from "@/shared/links/links";
import { noteCardHtml } from "@/shared/links/noteHtml";
import { markSvg } from "@/shared/marks";
import { toneSpans } from "./code";

/** RenderKey, as WebRenderer.swift writes it out. */
type Job = {
  kind: "math" | "diagram" | "code" | "note" | "mark";
  source: string;
  display: boolean;
  lang: string;
  /** `pm-<key>` an icon written in a text, `module/<id>` the sticker a module wears, `icons/<file>` a drawn icon (a callout's head). */
  mark: string;
  size: number;
  width: number;
  dark: boolean;
  colour: string;
  /** The article a set-in note stands in; 0: none yet. */
  article: number;
};
type Spot = { x: number; y: number; w: number; h: number; action: string };
/** `scale`: how many times larger than w × h it stands in the window. */
type Answer = { w: number; h: number; scale: number; descent: number; spots: Spot[] } | { spans: ReturnType<typeof toneSpans> } | { error: string } | { gone: true };

const stage = document.getElementById("stage")!;
const BASE = '<span class="rd-base"></span>';
setIconDrawer((key) => libraryIcon(key)?.body ?? null);

async function palette() {
  const a = await api.settingsGet<unknown>("appearance");
  document.documentElement.dataset.palette = isAppearance(a) ? a.palette : DEFAULT_APPEARANCE.palette;
}
/** The stickers as 见字如面 has them (the ones a link can wear are built-in modules', which made modules never displace). */
async function stickers() {
  const eff = effectiveLooks([...MODULES, ...ASSISTANT_MODULES], await readLooks());
  let n = 0;
  return (module: string) => stickerHtml(moduleById(module), eff.get(module), 16, `rd${++n}`);
}

async function show(html: string, job: Job, cls = "") {
  const root = document.documentElement;
  root.dataset.theme = root.style.colorScheme = job.dark ? "dark" : "light";
  stage.className = `ar-text ${cls}`;
  stage.style.cssText = `--ar-size:${job.size}px`;
  stage.style.color = job.colour;
  if (cls !== "rd-line" && job.width) stage.style.width = `${job.width}px`;
  stage.innerHTML = html;
  await fontsIn(stage);
  await Promise.all([...stage.querySelectorAll("img")].map((i) => i.decode().catch(() => {})));
}

/** The box round the `parts` (their margins at the sides, `edge` px more all round) goes to the window's corner. `tall`:
 *  the things that say how high it is, when the parts themselves are as high as a line. */
function shown(parts: string, edge = 0, tall = parts): Answer {
  let [l, t, r, b] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const p of stage.querySelectorAll(parts)) {
    const box = p.getBoundingClientRect();
    const s = getComputedStyle(p);
    l = Math.min(l, box.left - (parseFloat(s.marginLeft) || 0));
    r = Math.max(r, box.right + (parseFloat(s.marginRight) || 0));
  }
  for (const p of stage.querySelectorAll(tall)) {
    const box = p.getBoundingClientRect();
    t = Math.min(t, box.top);
    b = Math.max(b, box.bottom);
  }
  if (!(r > l && b > t)) return { error: "画不出来" };
  [l, t, r, b] = [l - edge, t - edge, r + edge, b + edge];
  const h = Math.ceil(b - t);
  const base = stage.querySelector(".rd-base")?.getBoundingClientRect().bottom;
  const spots = [...stage.querySelectorAll<HTMLElement>("[data-open-note]")].map((e) => {
    const box = e.getBoundingClientRect();
    return { x: box.left - l, y: box.top - t, w: box.width, h: box.height, action: `note/${e.dataset.openNote}` };
  });
  // (a filter — a sticker's shadow — is dots in the PDF, one a px: drawn larger, taken smaller)
  const scale = stage.querySelector("filter") ? 3 : 1;
  stage.style.transformOrigin = "0 0";
  stage.style.transform = `scale(${scale}) translate(${-l}px, ${-t}px)`;
  return { w: Math.ceil(r - l), h, scale, descent: base === undefined ? 0 : h - (base - t), spots };
}

async function draw(job: Job): Promise<Answer> {
  switch (job.kind) {
    case "code":
      await allLanguages();
      return { spans: toneSpans(renderCode(job.source, job.lang)?.join("\n") ?? "") };
    case "math": {
      const html = renderMath(job.source, job.display);
      if (!html) return { error: job.source };
      await show(html + (job.display ? "" : BASE), job, "rd-line");
      // each piece has a strut as tall as what is in it; 1 px for a letter leaning out of its box
      return shown(".katex-html > .katex-base, .katex-html > .katex-tag", 1, ".katex-html > * > .katex-strut");
    }
    case "diagram": {
      const d = await diagramReady(job.source, job.dark);
      // (Mermaid leaves its own picture of a mistake in the page)
      for (const e of [...document.body.children]) if (e !== stage) e.remove();
      if ("error" in d) return d;
      await show(`<div class="diagram">${d.svg}</div>`, job);
      return shown(".diagram > svg");
    }
    case "note": {
      const [[found], sticker] = await Promise.all([linksApi.lookup([{ target: job.source, from: job.article ? ["articles", job.article] : null }]), stickers(), palette()]);
      if (found?.module !== "notes") return { gone: true };
      await show(noteCardHtml(found, sticker), job);
      // (its shadow is 1 px under it)
      const a = shown(".emb-card");
      return "h" in a ? { ...a, h: a.h + 1 } : a;
    }
    case "mark": {
      const [sticker] = await Promise.all([stickers(), palette()]);
      const [set, name] = job.mark.split("/");
      const svg = set === "icons" ? markSvg(job.mark) : null;
      const html = svg
        ? `<span class="co-head">${svg.replace(/^<svg[^>]*>/, '<svg viewBox="0 0 24 24" fill="none">')}</span>`
        : set === "module"
          ? sticker(name) && `<span class="pm-lk-mk">${sticker(name)}</span>`
          : iconHtml(job.mark.replace(/^pm-/, ""));
      if (!html) return { gone: true };
      await show(html + BASE, job, "rd-line");
      return shown(svg ? ".co-head > svg" : ".pm-lk-mk, .md-ico");
    }
  }
}

const render = (job: Job): Promise<Answer> => draw(job).catch((e) => ({ error: errorText(e) }));
declare global {
  interface Window {
    /** Not there: the page isn't ready yet. */
    pomeloRender?: typeof render;
    webkit?: { messageHandlers?: { pomeloRender?: { postMessage: (m: unknown) => void } } };
  }
}
// Browser-only look (`pnpm dev`): /render.html?mock, then `pomeloRender({...})` in the console
if (import.meta.env.DEV && new URLSearchParams(location.search).has("mock")) await (await import("@/dev/mockIpc")).installMockIpc("render");
window.pomeloRender = render;
window.webkit?.messageHandlers?.pomeloRender?.postMessage("ready");
