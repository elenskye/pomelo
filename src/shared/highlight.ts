// Code's colours (highlight.js), one place for 柚子's answers, 见字如面 and its print page: the common languages at once, all of
// them (`allLanguages`, some 200) when somebody asks: they are most of a megabyte. Plain enough to run in Node (scripts/render-check.mjs).
// - highlight.js marks nothing in `git push origin main`: in Bash here a command, wherever one can stand, is a name, `--flag` an
//   attribute, `NAME=` a variable.
// - Its languages miss a few that are written often: Zig, Solidity and HCL are short grammars here, .vue / .svelte / .astro are read as HTML.
import type { HLJSApi, Language, LanguageFn, Mode } from "highlight.js";
import hljs from "highlight.js/lib/common";
import bash from "highlight.js/lib/languages/bash";

/** Where a command can stand: at a line's start (not of one that goes on with `\`), after | & ; ( ` and the words that take one. */
const COMMAND = String.raw`(?=[A-Za-z_~./])(?<=(?:(?<!\\\n[ \t]{0,40})^|[|;&(\x60]|\{(?=[ \t])|(?<![\w.-])(?:then|do|else|if|elif|while|until|time|sudo|exec|env|xargs|nohup|command)(?=[ \t]))[ \t]{0,40}(?:\w{1,60}=\S{0,200}[ \t]{1,40}){0,8})`;
const shell: LanguageFn = (h) => {
  const g = bash(h) as Language & { contains: Mode[] };
  const words = g.keywords as Record<"keyword" | "literal", string[]>;
  // (`test` in `pnpm test` is no command: by its place, not by its name)
  g.keywords = { ...words, built_in: [] };
  g.contains = [
    ...g.contains.slice(0, 5),
    { scope: "variable", match: /(?<![\w$./-])[A-Za-z_]\w*(?=\+?=)/, relevance: 0 },
    { scope: "title", match: new RegExp(`${COMMAND}(?!(?:${[...words.keyword, ...words.literal].join("|")})(?![\\w.-]))[A-Za-z_~./][\\w.+~/-]*(?![\\w=(])`), relevance: 0 },
    { scope: "attr", match: /(?<=[\s[(])--?[A-Za-z][\w-]*/, relevance: 0 },
    ...g.contains.slice(5),
  ];
  return g;
};

const like = (name: string, aliases: string[], words: { keyword: string; literal?: string; type?: string }, more: (h: HLJSApi) => Mode[]): LanguageFn => (h) => ({
  name,
  aliases,
  keywords: { $pattern: /@?[A-Za-z_]\w*/, keyword: words.keyword.split(" "), literal: (words.literal ?? "true false null").split(" "), type: (words.type ?? "").split(" ") },
  contains: [h.C_LINE_COMMENT_MODE, h.C_BLOCK_COMMENT_MODE, h.QUOTE_STRING_MODE, h.C_NUMBER_MODE, ...more(h)],
});
const named = (words: string): Mode => ({ begin: [new RegExp(`\\b(?:${words})`), /\s+/, /[A-Za-z_]\w*/], beginScope: { 1: "keyword", 3: "title" }, relevance: 0 });
const zig = like(
  "Zig",
  [],
  {
    keyword: "addrspace align allowzero and anyframe anytype asm async await break callconv catch comptime const continue defer else enum errdefer error export extern fn for if inline linksection noalias noinline nosuspend opaque or orelse packed pub resume return struct suspend switch test threadlocal try union unreachable usingnamespace var volatile while",
    literal: "true false null undefined",
    type: "bool f16 f32 f64 f80 f128 void noreturn type anyerror anyopaque comptime_int comptime_float isize usize i8 u8 i16 u16 i32 u32 i64 u64 i128 u128 c_int c_uint c_char c_long",
  },
  (h) => [named("fn"), h.APOS_STRING_MODE, { scope: "built_in", match: /@[A-Za-z_]\w*/ }, { scope: "string", match: /\\\\.*$/ }],
);
const solidity = like(
  "Solidity",
  ["sol"],
  {
    keyword: "abstract anonymous as assembly break calldata case catch constant constructor continue contract default delete do else emit enum error event external fallback for function if immutable import indexed interface internal is library mapping memory modifier new override payable pragma private public pure receive return returns revert require assert storage struct super switch this throw try type unchecked using view virtual while",
    type: "address bool string bytes byte int uint int8 uint8 int16 uint16 int32 uint32 int64 uint64 int128 uint128 int256 uint256 bytes4 bytes8 bytes16 bytes20 bytes32 fixed ufixed var",
  },
  (h) => [named("function|contract|interface|library|event|struct|enum|modifier|error"), h.APOS_STRING_MODE, { scope: "meta", match: /\bpragma\s+[^;]+/ }],
);
const hcl = like(
  "HCL",
  ["terraform", "tf"],
  { keyword: "resource data variable output locals module provider terraform moved import check removed for in if else endif endfor dynamic", type: "string number bool list map set object tuple any" },
  (h) => [h.HASH_COMMENT_MODE, { scope: "attr", match: /(?<![\w-])[A-Za-z_][\w-]*(?=\s*=(?!=))/ }, h.END_SAME_AS_BEGIN({ scope: "string", begin: /<<-?(\w+)$/, end: /^[ \t]*(\w+)$/ })],
);

const MORE: Record<string, string[]> = { xml: ["vue", "svelte", "astro"], x86asm: ["asm", "assembly", "nasm"], ini: ["dotenv", "env", "conf"], bash: ["fish", "ksh"] };
function ours() {
  for (const [name, def] of Object.entries({ bash: shell, zig, solidity, hcl })) hljs.registerLanguage(name, def);
  for (const [languageName, names] of Object.entries(MORE)) if (hljs.getLanguage(languageName)) hljs.registerAliases(names, { languageName });
}
ours();

let all: Promise<void> | null = null;
let whole = false;
const waiting = new Set<() => void>();
/** Told once, when every language is there: what was drawn without colours can have them now. (`hasAll` and this fit `useSyncExternalStore`.) */
export const onAll = (told: () => void) => (waiting.add(told), () => void waiting.delete(told));
export const hasAll = () => whole;
/** Every language there is. (They are registered on the one highlight.js there is, ours over its own.) */
export const allLanguages = () => (all ??= import("highlight.js").then(() => {
  ours();
  whole = true;
  for (const told of [...waiting]) told();
}, (e) => ((all = null), Promise.reject(e))));

/** Coloured HTML; null: nobody knows that language, or not yet (`allLanguages`). */
export function colour(code: string, lang: string): string | null {
  if (!lang) return null;
  if (!hljs.getLanguage(lang)) {
    if (!whole) void allLanguages().catch(() => {});
    return null;
  }
  try {
    return hljs.highlight(code, { language: lang, ignoreIllegals: true }).value;
  } catch {
    return null;
  }
}

/** Written first when a letter or two fit many. */
const OFTEN = "python javascript typescript bash json html css sql java swift rust go c cpp csharp yaml markdown kotlin php ruby r latex mermaid".split(" ");
/** (what is written on the fence where highlight.js has it under another name) */
const SPOKEN: Record<string, string[]> = { xml: ["html", "xml", "svg", "vue", "svelte", "astro"], ini: ["ini", "toml"], bash: ["bash", "zsh"], x86asm: ["asm"], dos: ["bat"] };
export type LanguageName = { name: string; called: string };

/** The languages a fence can name that `query` (what is written of it) may become, the likeliest first: itself, when it is one already
 * by another name (`js`, `C++`: it stays as it is written). */
export async function languages(query: string, most = 8): Promise<LanguageName[]> {
  await allLanguages();
  const q = query.toLowerCase();
  const found: { name: string; called: string; rank: number }[] = [];
  const names = hljs.listLanguages().filter((l) => !/-repl$|-template$|-html$/.test(l));
  for (const l of [...names, "mermaid"]) {
    const g = hljs.getLanguage(l), spoken = SPOKEN[l] ?? [l];
    for (const name of spoken) {
      const called = l in SPOKEN ? "" : (g?.name ?? "Mermaid");
      const others = name !== spoken[0] ? [] : [...(g?.aliases ?? []).filter((a) => !spoken.includes(a)), called.toLowerCase()].filter(Boolean);
      const often = OFTEN.indexOf(name) < 0 ? 1 : 0;
      const rank = name === q ? 0 : others.includes(q) ? 1 : name.startsWith(q) ? 2 + often : others.some((a) => a.startsWith(q)) ? 4 + often : q.length > 1 && name.includes(q) ? 6 : -1;
      if (rank >= 0) found.push({ name, called: called.toLowerCase() === name ? "" : called, rank });
    }
  }
  const known = hljs.getLanguage(q);
  if (known && !found.some((f) => f.name === q)) found.push({ name: query, called: known.name ?? "", rank: -1 });
  const place = (n: string) => (OFTEN.indexOf(n) + OFTEN.length + 1) % (OFTEN.length + 1);
  // (with one written out, only those it is the beginning of, not what is merely like it)
  const whole = found.some((f) => f.rank < 1);
  return found.filter((f) => !whole || f.rank < 4).sort((a, b) => a.rank - b.rank || place(a.name) - place(b.name) || a.name.localeCompare(b.name)).slice(0, most).map(({ name, called }) => ({ name, called }));
}
