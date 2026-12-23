// Highlighted code as ranges, for the native editor: highlight.js's classes put into the groups articles.css colours
// (CodeTone in native/editor/Sources/Render/Renders.swift has the same names). Plain enough to run in Node
// (scripts/render-check.mjs holds the groups against articles.css).

const GROUPS = {
  comment: ["comment", "quote"],
  keyword: ["keyword", "selector-tag", "built_in", "literal", "type"],
  string: ["string", "regexp", "addition", "attribute", "template-tag"],
  number: ["number", "symbol", "bullet", "variable", "template-variable"],
  title: ["title", "section", "name"],
  meta: ["meta", "tag", "attr", "property"],
  deletion: ["deletion"],
} as const;
type Tone = keyof typeof GROUPS;
export const TONES = new Map<string, Tone>(Object.entries(GROUPS).flatMap(([t, names]) => names.map((n) => [n, t as Tone] as const)));

/** highlight.js's HTML → [from, to, tone] in the code it was made of (UTF-16). A span of no group reads as the one around it. */
export function toneSpans(html: string): [number, number, Tone][] {
  const out: [number, number, Tone][] = [];
  const open: (Tone | null)[] = [];
  let at = 0;
  for (const part of html.split(/(<span[^>]*>|<\/span>)/)) {
    if (part === "</span>") open.pop();
    else if (part.startsWith("<span")) open.push(TONES.get(/class="hljs-([\w-]+)/.exec(part)?.[1] ?? "") ?? open.at(-1) ?? null);
    else if (part) {
      // (an escaped character is one)
      const to = at + part.replace(/&(?:amp|lt|gt|quot|#x27);/g, "&").length;
      const tone = open.at(-1);
      const last = out.at(-1);
      if (tone && last?.[1] === at && last[2] === tone) last[1] = to;
      else if (tone) out.push([at, to, tone]);
      at = to;
    }
  }
  return out;
}
