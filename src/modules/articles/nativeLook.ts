// What the native editor wears (Wear.swift `Worn`): 设置's sizes and articles.css's colours as they are now. It can't read
// CSS, so they are worked out here and handed over whole whenever 设置, the palette or the light changes.
import type { Look2 } from "./Editor";

const TONES = { comment: "--muted-foreground", keyword: "--chart-4", string: "--pm-up", number: "--chart-3", title: "--pm-link", meta: "--chart-2", deletion: "--destructive" };
const BOXES = { note: "sky", tip: "mint", important: "grape", warning: "orange", caution: "pink" };
const COLOURS: Record<string, string> = {
  text: "var(--foreground)",
  muted: "var(--muted-foreground)",
  pen: "var(--pm-pen)",
  link: "var(--pm-link)",
  pomelo: "var(--pm-link-pomelo)",
  code: "var(--muted)",
  border: "var(--border)",
  destructive: "var(--destructive)",
  marker: "var(--pm-marker)",
  card: "var(--card)",
  chosen: "var(--accent)",
  "tint-yuzu": "color-mix(in srgb, var(--pm-yuzu) 45%, transparent)",
  ...Object.fromEntries(["mint", "pink", "sky", "grape"].map((t) => [`tint-${t}`, `var(--pm-cat-${t}-bg)`])),
  ...Object.fromEntries(Object.entries(BOXES).flatMap(([k, t]) => [[`box-${k}`, `var(--pm-cat-${t}-tint)`], [`bar-${k}`, `var(--pm-cat-${t})`]])),
  ...Object.fromEntries(Object.entries(TONES).map(([k, v]) => [`tone-${k}`, `var(${v})`])),
};

/** `rgb(…)` or `color(srgb …)`, what a computed colour reads as. */
export function rgba(css: string): number[] | null {
  const n = (css.match(/-?[\d.]+(?:e-?\d+)?%?/g) ?? []).map((x) => (x.endsWith("%") ? parseFloat(x) / 100 : parseFloat(x)));
  if (n.length < 3) return null;
  const by = /^rgb/.test(css) ? 255 : /^color\(srgb /.test(css) ? 1 : 0;
  return by ? [n[0] / by, n[1] / by, n[2] / by, n[3] ?? 1] : null;
}

export function nativeLook(look: Look2) {
  const probe = document.createElement("i");
  probe.style.cssText = "position:absolute;visibility:hidden;transition:none";
  document.body.append(probe);
  const colours: Record<string, number[]> = {};
  for (const [name, css] of Object.entries(COLOURS)) {
    probe.style.color = "";
    probe.style.color = css;
    const c = rgba(getComputedStyle(probe).color);
    if (c) colours[name] = c;
  }
  probe.remove();
  return { dark: document.documentElement.dataset.theme === "dark", size: look.size, leading: look.leading, paragraph: look.para, width: look.width, colours };
}
