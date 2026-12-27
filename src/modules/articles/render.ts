// 见字如面's renders, cached across articles: formulas (KaTeX), code (highlight.js, cut into lines), Mermaid diagrams.
// The native editor (through src/render) and the print page (src/print) draw with the same ones.
import katex from "katex";
import "katex/dist/katex.min.css";
import { errorText } from "@/shared/feedback";
import { colour } from "@/shared/highlight";

/** What was drawn, the latest used last: every step of typing a formula or a block of code is one more, so the oldest go. */
class Drawn<V> extends Map<string, V> {
  constructor(private most: number) {
    super();
  }
  get(k: string) {
    const v = super.get(k);
    if (v !== undefined && super.delete(k)) super.set(k, v);
    return v;
  }
  set(k: string, v: V) {
    super.set(k, v);
    if (this.size > this.most) this.delete(this.keys().next().value!);
    return this;
  }
}

/** Waits for the fonts `e`'s words need. They are asked for only when the words are laid out; measured before they are there,
 *  a formula is narrower than it will be drawn. */
export async function fontsIn(e: HTMLElement) {
  void e.offsetHeight;
  await Promise.all([...document.fonts].filter((f) => f.status === "loading").map((f) => f.loaded.catch(() => {})));
  await document.fonts.ready;
}

const mathCache = new Drawn<string | null>(4000);
export function renderMath(tex: string, display: boolean): string | null {
  const k = `${display ? "D" : "I"}\u0000${tex}`;
  if (!mathCache.has(k)) {
    try {
      mathCache.set(k, katex.renderToString(tex, { displayMode: display, throwOnError: true, strict: "ignore", trust: false, maxSize: 20, maxExpand: 500 }));
    } catch {
      mathCache.set(k, null);
    }
  }
  return mathCache.get(k) ?? null;
}

const codeCache = new Drawn<string[]>(1000);
/** hljs HTML cut into lines, every line closing and reopening the spans it is inside. */
function splitLines(html: string): string[] {
  const out: string[] = [];
  const open: string[] = [];
  let cur = "";
  for (const part of html.split(/(<span[^>]*>|<\/span>|\n)/)) {
    if (part === "\n") {
      out.push(cur + "</span>".repeat(open.length));
      cur = open.join("");
    } else if (part.startsWith("<span")) {
      open.push(part);
      cur += part;
    } else if (part === "</span>") {
      open.pop();
      cur += part;
    } else cur += part;
  }
  out.push(cur);
  return out;
}
/** null: no colours (a language nobody knows, or one that isn't loaded yet: `allLanguages` first where it is drawn only once). */
export function renderCode(src: string, lang: string): string[] | null {
  const k = `${lang}\u0000${src}`, had = codeCache.get(k);
  if (had) return had;
  const html = colour(src, lang);
  if (html === null) return null;
  const lines = splitLines(html);
  codeCache.set(k, lines);
  return lines;
}

type Diagram = { svg: string } | { error: string };
const diagramCache = new Drawn<Diagram>(300);
const diagramWaits = new Map<string, Promise<void>>();
let mermaidSeq = 0;
function renderDiagram(src: string, dark: boolean, then: () => void): Diagram | null {
  const k = `${dark ? "d" : "l"}\u0000${src}`;
  const done = diagramCache.get(k);
  if (done) return done;
  if (!diagramWaits.has(k)) {
    const job = import("mermaid")
      .then(async ({ default: mermaid }) => {
        mermaid.initialize({ startOnLoad: false, securityLevel: "strict", theme: dark ? "dark" : "neutral", fontFamily: "PingFang SC, sans-serif" });
        const { svg } = await mermaid.render(`pm-mmd-${++mermaidSeq}`, src);
        diagramCache.set(k, { svg });
      })
      .catch((e) => void diagramCache.set(k, { error: `画不出来：${errorText(e).split("\n")[0]}` }))
      .finally(() => {
        diagramWaits.delete(k);
        then();
      });
    diagramWaits.set(k, job);
  } else void diagramWaits.get(k)!.then(then);
  return null;
}

/** A diagram once drawn (for the print page, which waits for it). */
export function diagramReady(src: string, dark: boolean): Promise<Diagram> {
  return new Promise((done) => {
    const now = renderDiagram(src, dark, () => done(renderDiagram(src, dark, () => {}) ?? { error: "画不出来" }));
    if (now) done(now);
  });
}
