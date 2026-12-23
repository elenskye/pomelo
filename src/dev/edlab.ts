// 写字的框的测试台（docs/testing.md「写字的框」）：在真页面里（所有样式都在）用三种写法（见字如面 bear.ts、念念不忘 lite.ts、
// 写提示词 markdown.ts）把一组样本各画一遍：没在写、光标停在每一行（那一行的记号露出来）、光标走过每一个字，两种宽度。查：
//   字没叠在一起（每段字的位置两两不重叠；一个盒子装得下它自己的字）    style   只被它自己的样式表画（别的模块的规则不碰框里的东西）
//   text    读回来的字和原文一样；光标放到第 i 个字、读回来还是 i     paint   只改变了的行（LiveText）和整个重画一样
//   hit     能点的（折叠箭头、「…」、待办的框、链接、标签）点得到：它在最上面
//   list    有序列表的序号（lists.ts）：编的编辑前后各算一遍；再把 LiveText 装上三种写法，真按 ↩ / Tab / ⇧Tab / ⌘Z、
//           浏览器式的退格并行、右键「编号列表」，看字、光标和撤销是一步
//   table   见字如面的表格：同一列各行的左右边逐像素对齐、记号和分隔行不露、不伸出正文；在表格里写（table.ts）的每条规则
//           先当函数算一遍，再装进 LiveText 真按 Tab / ↩ / ⌘Z、真发 beforeinput / 粘贴 / 剪切；右键菜单的每一项；列宽的读写
//   source  native/editor/corpus 的每一份样本：没在写、光标在每一行，画出来的每一行读回来等于原文；在带标题的链接、转义、没收尾的
//           代码块那几行里真打一个字，原文只多那个字
//   undo    LiveText 的撤销分段（history.ts）：纯逻辑拨时钟（60 字分段、标点、2 秒停顿、拼字时间不算、19+2、删除互换、移动光标、
//           满 20 删除、撤销后再写、选区覆写、上限 1000）和真的 LiveText（合成输入 / 拼字 / ⌘Z / ⌘⇧Z / ⌘B / 标点 / 移动光标等）
//   光标走过每一个字时，不画出来的行（分隔行）跳过：光标本来就进不去
// `?mock&edlab=1`：无头 Chrome（scripts/editor-lab.mjs 读 window.__edlab）；`&edlab=<端口>`：Safari（WebKit），结果 POST 回来。
import { createElement, createRef } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { bearFlavor, cellBreaks, cellSpans, drawDoc, tableWidths, withTableWidths, type Look } from "@/modules/articles/bear";
import { runChange, tableInput, tableKey, tableOps, tableReach, type Change, type Input } from "@/modules/articles/table";
import { renderCode, renderMath } from "@/modules/articles/render";
import { offsetOf, paint, picksAll, pointAt, select, selectionIn, serialize, lineStartsOf } from "@/shared/editor/editable";
import { History, HISTORY_LIMIT, type Snap } from "@/shared/editor/history";
import { liteFlavor } from "@/shared/editor/lite";
import { markdownFlavor } from "@/shared/editor/markdown";
import { asItems, renumberEdit } from "@/shared/editor/lists";
import { LiveText, type Flavor, type LiveTextHandle } from "@/shared/editor/LiveText";
import { showGroups } from "@/shared/editor/editable";
import { layout, titleIndex, wordBlocks } from "@/print/layout";
import printCss from "@/print/print.css?inline";
import "@/shared/editor/MdMenu"; // hands the icon drawings to the editors

type Fail = { check: string; where: string; detail: string };
type LabResult = { done: boolean; agent: string; ms: number; states: number; checks: Record<string, number>; fails: Fail[] };

const PIC = "data:image/svg+xml;utf8," + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><rect width="160" height="90" fill="#cde"/></svg>');
const LOOK: Look = {
  image: (name) => (name === "pic.png" ? PIC : null),
  file: (name) => name === "pic.png" || name === "notes.pdf",
  thing: (t) =>
    t === "不存在的一篇"
      ? null
      : t.startsWith("念念不忘/")
        ? { module: "notes", id: 7, title: "今天的云很好看", meta: null, date: "2026-11-01 10:00", text: "今天的云很好看，**像棉花糖**。", locked: false, target: t }
        : { module: "articles", id: 3, title: t, meta: null, date: "2026-11-02 09:00", text: null, locked: false, target: t },
  sticker: () => "",
  math: renderMath,
  mermaid: () => ({ svg: '<svg xmlns="http://www.w3.org/2000/svg" width="220" height="60"><rect width="220" height="60" fill="#eee"/></svg>' }),
  code: renderCode,
  folds: new Set(),
};

// made-up text covering each construct (and the one that broke: inline code before CJK, in a paragraph and a table)
const BEAR = [
  "# 写作测试 `code` 标题",
  "#测试/编辑器 #另一个",
  "",
  "依据 `docs/design.md`，分三类。中英混排 `ab` 后面紧跟中文，`很长很长的一段代码 with spaces and more` 再接着写。",
  "**加粗** *斜体* ~下划线~ ~~删除线~~ ==高亮== ==🟢绿色== ==🔴红== `代码` 和 [链接](https://example.com) 以及 <https://example.org>。",
  "嵌套：**粗体里有 `代码` 和 ==高亮==**，*斜体里的 [链接](https://a.b)*。",
  "柚子链接 [[东京的第三天]]、[[东京的第三天|换个说法]]、[[不存在的一篇]]，标签 #旅行/东京，图标 :pm-star: 在字里。",
  "脚注[^1]，公式 $E = mc^2$ 和 $\\sum_i x_i$ 在行内。",
  "一个很长的网址 https://example.com/a/very/long/path/that/should/wrap/somewhere/in/the/line?with=query&and=more 结尾。",
  "Supercalifragilisticexpialidocious_and_an_even_longer_unbroken_identifier_that_must_wrap_somewhere 结尾。",
  "",
  "## 列表",
  "- 第一项 `x`",
  "- 第二项",
  "  - 嵌套一层 **粗**",
  "    - 再嵌套",
  "1. 编号一",
  "10. 编号十",
  "- [ ] 没做完 `todo`",
  "- [x] 做完了",
  "",
  "### 引用和提示框",
  "> 一段引用，里面有 `代码` 和 **加粗**。",
  "> 第二行",
  "",
  "> [!TIP]",
  "> 提示框的正文。",
  "",
  "> [!WARNING] 带标题的提示框",
  "> 正文 `x`",
  "",
  '### 折着的标题 <!-- {"fold":true} -->',
  "被折起来的内容。",
  "",
  "#### 表格",
  "| 功能 | 循环 | 命令行 |",
  "| --- | --- | --- |",
  "| 一句话一个任务，前后各拍一份快照 | ✓ | ✓ |",
  "| 回退（`restore` / `undo` snapshot） | `a` | 中文 |",
  "| 很长的一格：同一项目一次只跑一个任务，不同项目能同时跑 |  | ✓ |",
  "",
  "```ts",
  "const x: number = 1; // 注释",
  "function f(a: string) { return a.length; }",
  "```",
  "",
  "$$",
  "\\int_0^1 x^2 \\, dx = \\frac{1}{3}",
  "$$",
  "",
  "```mermaid",
  "flowchart LR",
  "  A --> B",
  "```",
  "",
  "![](pic.png)",
  "行内图片 ![](pic.png) 后面的字，附件 [notes.pdf](notes.pdf)。",
  "![[念念不忘/2026-11-01 10:00]]",
  "",
  "---",
  "",
  "##### 五级标题",
  "###### 六级标题",
  "",
  "[^1]: 脚注的内容，`代码` 也行。",
].join("\n");

const LITE = [
  "今天 **加粗** ==高亮== ++下划线++ 和 #标签/子标签，网址 https://example.com/x 结尾。",
  "",
  "- 列表一 #旅行",
  "- 列表二 **粗**",
  "1. 编号",
  "图标 :pm-star: 在字里，柚子链接 [[见字如面/东京的第三天]]。",
  "很长的英文 Supercalifragilisticexpialidocious_and_an_even_longer_unbroken_identifier_wrap 结尾。",
].join("\n");

const MD = [
  "# 标题 `代码`",
  "写提示词：**加粗** *斜体* `code` 和 [链接](https://example.com)。",
  "",
  "- 列表 `x`",
  "1. 编号",
  "> 引用",
  "```",
  "代码块 line",
  "```",
  "{{名称}} 和 :pm-star: 图标。",
].join("\n");

type Case = { name: string; flavor: Flavor; text: string; box: (w: number) => { host: HTMLElement; el: HTMLElement }; css: RegExp; widths: number[] };
const ALLOWED_COMMON = /\/src\/(index\.css|vendor\/pomelo\/(ds|pomelo)\.css|shared\/links\/links\.css|shared\/editor\/md-menu\.css)$|katex/;

function shell(html: string, w: number) {
  const host = document.createElement("div");
  host.style.cssText = `position:fixed;left:0;top:0;width:${w}px;height:100vh;overflow:auto;z-index:99999;background:var(--background)`;
  host.innerHTML = html;
  document.body.appendChild(host);
  return { host, el: host.querySelector<HTMLElement>("[contenteditable]")! };
}
const ROOT = 'role="textbox" aria-multiline="true" contenteditable="plaintext-only" spellcheck="false"';
// 见字如面's box as Editor.tsx builds it, in the look 设置 gives it (size, line height, space after a paragraph)
const bearBox = (size: number, leading: number, para: number) => (w: number) =>
  shell(`<div class="ar-editor" style="--ar-size:${size}px;--ar-leading:${leading};--ar-para:${para}em;--ar-width:none"><div class="ar-scroll pm-scroll"><div class="ar-page"><div class="relative"><div ${ROOT} class="block w-full leading-relaxed break-words whitespace-pre-wrap outline-none ar-text"></div></div></div></div></div>`, w);
const BEAR_FLAVOR: Flavor = { caretAware: true, draw: (t, p, a, s) => drawDoc(t, p, a, LOOK, s), onCaret: showGroups };
const ARTICLES_CSS = /\/src\/modules\/articles\/articles\.css$/;
// tables: auto and hand-set widths, the three alignments, \| , empty cells, short and long rows, a wide one, a head-only one,
// tables right by a list / a quote / code, cells with bold, a link, a formula, a picture, one ending the text
const TABLES = [
  "# 表格",
  "| 城市 | 天数 | 花费 |",
  "| :--- | :---: | ---: |",
  "| 东京 | 5 | ¥8,200 |",
  "| 京都 |  | ¥4,600 |",
  "",
  "| 写法 | 意思 |",
  "| -------- | ------------ |",
  "| `a \\| b` | 管道符要转义：a \\| b |",
  "| **加粗** 和 [链接](https://example.com) | 公式 $E = mc^2$ 和 ![](pic.png) |",
  "| 只有一格 |",
  "| <br>甲<BR/><br />乙<br> | **粗<br>体** [链<BR />接](https://example.com) `<br>` <i>字</i> |",
  "| <br> | <br><br> |",
  "| 多 | 出 | 来 |",
  "||",
  "格外 <br> <BR/> <br />",
  "",
  "| 编号 | 名称 | 说明 | 状态 | 负责人 | 开始 | 结束 | 备注 |",
  "| --- | --- | --- | --- | --- | --- | --- | --- |",
  "| 1 | 整理东京的照片 | 按天分好文件夹，挑出每天最好的三张 Supercalifragilisticexpialidocious | 进行中 | 我自己 | 2026-11-01 | 2026-11-20 | 顺便把重复的删掉 |",
  "",
  "| 只有表头 | 第二列 |",
  "| --- | --- |",
  "- 列表紧挨着表格",
  "| 甲 | 乙 |",
  "| --- | --- |",
  "| 1 | 2 |",
  "> 引用紧挨着表格",
  "```",
  "代码块",
  "```",
  "| 代码块 | 后面 |",
  "|---|---|",
  "|紧挨着|没有空格|",
  "",
  "| 最后 | 一张 |",
  "| --- | --- |",
  "| 文末 | 的表 |",
].join("\n");

/** The body font measured as Editor.tsx does it. */
const canvas = typeof document === "undefined" ? null : document.createElement("canvas").getContext("2d");
const LOOK_MEASURED: Look = {
  ...LOOK,
  measure: (t, bold) => {
    canvas!.font = `${bold ? 700 : 400} 100px ${getComputedStyle(document.documentElement).getPropertyValue("--font-reading") || "sans-serif"}`;
    return (canvas!.measureText(t).width / 100) * 1.04;
  },
};
const CASES: Case[] = [
  { name: "见字如面", flavor: BEAR_FLAVOR, text: BEAR, box: bearBox(17, 1.75, 0.5), css: ARTICLES_CSS, widths: [360, 720] },
  { name: "见字如面（表格）", flavor: { caretAware: true, draw: (t, p, a, s) => drawDoc(t, p, a, LOOK_MEASURED, s), onCaret: showGroups }, text: TABLES, box: bearBox(17, 1.75, 0.5), css: ARTICLES_CSS, widths: [360, 720] },
  { name: "见字如面（大字、宽行距）", flavor: BEAR_FLAVOR, text: BEAR, box: bearBox(21, 2.1, 1), css: ARTICLES_CSS, widths: [560] },
  {
    name: "念念不忘",
    flavor: liteFlavor({ tags: true }),
    text: LITE,
    box: (w) => shell(`<div class="text-[15px]"><div class="relative"><div ${ROOT} class="block w-full leading-relaxed break-words whitespace-pre-wrap outline-none"></div></div></div>`, w),
    css: /^$/,
    widths: [360, 720],
  },
  {
    name: "写提示词",
    flavor: markdownFlavor(),
    text: MD,
    box: (w) => shell(`<div class="pm-field pm-compact pm-area flex w-full cursor-text text-sm"><div class="-mx-2.5 -my-1.5 min-h-0 flex-1 px-3 py-1.5"><div class="relative"><div ${ROOT} class="block w-full leading-relaxed break-words whitespace-pre-wrap outline-none"></div></div></div></div>`, w),
    css: /^$/,
    widths: [360, 720],
  },
];

// ---------- the checks ----------

const transparent = (c: string) => /rgba?\([^)]*,\s*0(\.0+)?\)$/.test(c) || c === "transparent";
/** Every visible piece of text in the box: its rect (cut to the boxes that clip it) and its node. */
function textRects(root: HTMLElement) {
  const out: { r: DOMRect; n: Text }[] = [];
  const range = document.createRange();
  const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode() as Text | null; n; n = walk.nextNode() as Text | null) {
    if (!n.data.trim()) continue;
    let hidden = false;
    let clip = { left: -Infinity, top: -Infinity, right: Infinity, bottom: Infinity };
    for (let e: HTMLElement | null = n.parentElement; e && e !== root.parentElement; e = e.parentElement) {
      const cs = getComputedStyle(e);
      if (cs.display === "none" || cs.visibility === "hidden" || Number(cs.opacity) === 0 || (e === n.parentElement && (transparent(cs.color) || parseFloat(cs.fontSize) === 0))) {
        hidden = true;
        break;
      }
      if (cs.overflowX !== "visible" || cs.overflowY !== "visible" || cs.clipPath !== "none") {
        const b = e.getBoundingClientRect();
        clip = { left: Math.max(clip.left, b.left), top: Math.max(clip.top, b.top), right: Math.min(clip.right, b.right), bottom: Math.min(clip.bottom, b.bottom) };
      }
    }
    if (hidden) continue;
    range.selectNodeContents(n);
    for (const r of range.getClientRects()) {
      const c = new DOMRect(Math.max(r.left, clip.left), Math.max(r.top, clip.top), 0, 0);
      c.width = Math.min(r.right, clip.right) - c.left;
      c.height = Math.min(r.bottom, clip.bottom) - c.top;
      if (c.width > 0.5 && c.height > 0.5) out.push({ r: c, n });
    }
  }
  return out;
}

const said = (n: Node) => JSON.stringify((n.textContent ?? "").slice(0, 24));
function overlaps(root: HTMLElement): string[] {
  const rs = textRects(root).sort((a, b) => a.r.top - b.r.top);
  const bad: string[] = [];
  for (let i = 0; i < rs.length; i++)
    for (let j = i + 1; j < rs.length && rs[j].r.top < rs[i].r.bottom; j++) {
      const a = rs[i];
      const b = rs[j];
      if (a.n === b.n) continue;
      const w = Math.min(a.r.right, b.r.right) - Math.max(a.r.left, b.r.left);
      const h = Math.min(a.r.bottom, b.r.bottom) - Math.max(a.r.top, b.r.top);
      if (w > 1.5 && h > 0.4 * Math.min(a.r.height, b.r.height)) bad.push(`${said(a.n)} 和 ${said(b.n)} 叠在一起（${Math.round(w)}×${Math.round(h)}）`);
    }
  return bad;
}
/** A box sized by its own rules (inline-block / grid / flex) that its own words stick out of. */
function outOfBox(root: HTMLElement): string[] {
  const bad: string[] = [];
  const range = document.createRange();
  for (const e of root.querySelectorAll<HTMLElement>("*")) {
    const cs = getComputedStyle(e);
    if (!/^inline-(block|grid|flex)$/.test(cs.display) || cs.overflowX !== "visible" || e.closest("[data-pv]")) continue;
    const b = e.getBoundingClientRect();
    if (!b.width) continue;
    for (const t of e.childNodes) {
      if (t.nodeType !== Node.TEXT_NODE || !t.textContent?.trim()) continue;
      range.selectNodeContents(t);
      const r = range.getBoundingClientRect();
      if (r.width && (r.left < b.left - 1 || r.right > b.right + 1)) bad.push(`.${[...e.classList].join(".")} 宽 ${Math.round(b.width)}，里面的字 ${said(t)} 宽 ${Math.round(r.width)}`);
    }
  }
  return bad;
}

type RuleRef = { sel: string; file: string };
let rulesByClass: Map<string, RuleRef[]> | null = null;
function ruleIndex() {
  if (rulesByClass) return rulesByClass;
  const m = new Map<string, RuleRef[]>();
  const add = (rules: CSSRuleList, file: string) => {
    for (const r of Array.from(rules)) {
      if (r instanceof CSSStyleRule) {
        for (const part of r.selectorText.split(/,(?![^(]*\))/)) {
          const key = part.trim().split(/\s*[\s>+~]\s*/).pop() ?? "";
          for (const c of key.matchAll(/\.((?:\\.|[\w-])+)/g)) {
            const k = c[1].replace(/\\(.)/g, "$1");
            (m.get(k) ?? m.set(k, []).get(k)!).push({ sel: part.trim(), file });
          }
        }
      } else if ("cssRules" in r) add((r as CSSGroupingRule).cssRules, file);
    }
  };
  for (const s of Array.from(document.styleSheets)) {
    const own = s.ownerNode as HTMLElement | null;
    const file = own?.dataset?.viteDevId ?? s.href ?? "inline";
    try {
      add(s.cssRules, file);
    } catch {
      /* a sheet from elsewhere */
    }
  }
  return (rulesByClass = m);
}
/** Rules from other modules' stylesheets that reach into the box. */
function strangers(root: HTMLElement, allowed: RegExp): string[] {
  const idx = ruleIndex();
  const bad = new Set<string>();
  for (const e of [root, ...root.querySelectorAll<HTMLElement>("*")])
    for (const c of e.classList)
      for (const r of idx.get(c) ?? []) {
        if (ALLOWED_COMMON.test(r.file) || allowed.test(r.file)) continue;
        try {
          if (e.matches(r.sel)) bad.add(`${r.file.replace(/^.*\/src\//, "src/")} 的「${r.sel}」画到了框里的 .${c}`);
        } catch {
          /* a selector this browser doesn't take */
        }
      }
  return [...bad];
}
/** What a click lands on: each clickable bit must be the topmost thing at its middle. */
function unreachable(root: HTMLElement, host: HTMLElement): string[] {
  const bad: string[] = [];
  for (const e of root.querySelectorAll<HTMLElement>("[data-fold], .folded, [data-task], [data-link], [data-href], [data-file], .pm-hashtag")) {
    // a link that wraps: its first piece
    const r0 = e.getClientRects()[0];
    if (!r0 || !r0.width || !r0.height) continue;
    host.scrollTop += r0.top - host.getBoundingClientRect().top - 100;
    const r = e.getClientRects()[0];
    const top = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    if (!top || (top !== e && !e.contains(top))) bad.push(`点 .${[...e.classList].join(".") || e.tagName} ${said(e)} 落在 .${top ? [...top.classList].join(".") || top.tagName : "（无）"} 上`);
  }
  return bad;
}

// ---------- tables ----------

/** Each table as drawn: a column's left and right edges the same in every row (to the pixel), its marks and rule line
 * not showing, no row wider than the text. */
function tableShape(root: HTMLElement): string[] {
  const bad: string[] = [];
  const groups = new Map<string, HTMLElement[]>();
  for (const r of root.querySelectorAll<HTMLElement>(":scope > .ln.tr")) {
    if (getComputedStyle(r).display === "none") continue;
    const k = /--tsx-(\d+)/.exec(r.getAttribute("style") ?? "")?.[1] ?? "?";
    (groups.get(k) ?? groups.set(k, []).get(k)!).push(r);
  }
  const box = root.getBoundingClientRect();
  for (const [k, rows] of groups) {
    const edges = (r: HTMLElement) => [...r.children].filter((x) => x.classList.contains("td")).map((td) => td.getBoundingClientRect());
    const head = edges(rows[0]);
    rows.forEach((r, i) => {
      const e = edges(r);
      const at = `第 ${Number(k) + 1} 张表第 ${i + 1} 行`;
      if (e.length !== head.length) bad.push(`${at}有 ${e.length} 格，第一行 ${head.length} 格`);
      e.forEach((b, c) => {
        if (head[c] && (Math.abs(b.left - head[c].left) > 0.5 || Math.abs(b.right - head[c].right) > 0.5)) bad.push(`${at}第 ${c + 1} 列没对齐（${b.left.toFixed(1)}–${b.right.toFixed(1)}，第一行 ${head[c].left.toFixed(1)}–${head[c].right.toFixed(1)}）`);
        if (Math.abs(b.height - e[0].height) > 0.5) bad.push(`${at}第 ${c + 1} 格和第 1 格不一样高`);
      });
      const rb = r.getBoundingClientRect();
      if (rb.right > box.right + 0.5) bad.push(`${at}伸出了正文 ${Math.round(rb.right - box.right)}`);
      for (const tp of r.querySelectorAll(".tp")) if (tp.getBoundingClientRect().width > 0.5) bad.push(`${at}的记号露出来了 ${said(tp)}`);
    });
  }
  for (const s of root.querySelectorAll(":scope > .ln.tsep")) if (getComputedStyle(s).display !== "none") bad.push("分隔行画出来了");
  return bad;
}

/** A text with the caret as ‸ or the selection as «…»: the text and the selection. */
function marked(t: string): [string, [number, number]] {
  const a = t.indexOf("«");
  if (a >= 0) {
    const b = t.indexOf("»") - 1;
    return [t.replace("«", "").replace("»", ""), [a, b]];
  }
  const c = t.indexOf("‸");
  return [t.replace("‸", ""), [c, c]];
}
/** A text and selection written back the same way. */
const marking = (t: string, [a, b]: [number, number]) => (a === b ? t.slice(0, a) + "‸" + t.slice(a) : t.slice(0, a) + "«" + t.slice(a, b) + "»" + t.slice(b));
const changed = (t: string, c: Change | null) => (c === null ? "（照常）" : c === "skip" ? "（不动）" : marking(c.text ?? t, c.sel));

const T = "前\n| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n后";
const TE = "| a | b |\n| --- | --- |\n| 1 | 2 |\n|  |  |";
// [what, the text with the caret / selection, the key or input, what comes out (marked; 照常: the browser's own way, 不动: nothing)]
const TABLE_EDITS: [string, string, { key: string; shiftKey?: boolean } | Input, string][] = [
  ["Tab 到下一格，选中它的字", T.replace("a |", "a‸ |"), { key: "Tab" }, T.replace("b", "«b»")],
  ["⇧Tab 回上一格", T.replace("1 |", "1‸ |"), { key: "Tab", shiftKey: true }, T.replace("b", "«b»")],
  ["最后一格 Tab 加一行", T.replace("4 |", "4‸ |"), { key: "Tab" }, T.replace("| 3 | 4 |", "| 3 | 4 |\n| ‸ |  |")],
  ["第一格 ⇧Tab 不动", T.replace("a |", "a‸ |"), { key: "Tab", shiftKey: true }, "（不动）"],
  ["↩ 到正下方那一格", T.replace("2 |", "2‸ |"), { key: "Enter" }, T.replace("4", "«4»")],
  ["表头 ↩ 跳过分隔行", T.replace("a |", "a‸ |"), { key: "Enter" }, T.replace("1", "«1»")],
  ["最后一行 ↩ 加一行", T.replace("3 |", "3‸ |"), { key: "Enter" }, T.replace("| 3 | 4 |", "| 3 | 4 |\n| ‸ |  |")],
  ["空的最后一行 ↩ 出表格", TE.replace(/\|  \|  \|$/, "| ‸ |  |"), { key: "Enter" }, "| a | b |\n| --- | --- |\n| 1 | 2 |\n‸"],
  ["只有表头的表 ↩ 加一行", "| a | b |\n| --- | --- |".replace("a |", "a‸ |"), { key: "Enter" }, "| a | b |\n| --- | --- |\n| ‸ |  |"],
  ["⇧↩ 不动", T.replace("1 |", "1‸ |"), { key: "Enter", shiftKey: true }, "（不动）"],
  ["格子开头退格不动", T.replace("| 1", "| ‸1"), { kind: "delete", range: [T.indexOf("| 1") + 1, T.indexOf("| 1") + 2] }, "（不动）"],
  ["格子结尾 Delete 不动", T.replace("2 |", "2‸ |"), { kind: "delete", range: [T.indexOf("2 |") + 1, T.indexOf("2 |") + 2] }, "（不动）"],
  ["格子里退格删掉最后的字：留两个空格", T.replace("2 |", "2‸ |"), { kind: "delete", range: [T.indexOf("2 |"), T.indexOf("2 |") + 1] }, T.replace("| 1 | 2 |", "| 1 | ‸ |")],
  ["一个字删到格子外：只删格子里的", "| ab | c |\n| --- | --- |".replace("ab", "‸ab"), { kind: "delete", range: [0, 3] }, "| ‸b | c |\n| --- | --- |"],
  ["空格子里退格不动", TE.replace(/\|  \|  \|$/, "| ‸ |  |"), { kind: "delete", range: [TE.length - 6, TE.length - 5] }, "（不动）"],
  ["打 | 写成 \\|", T.replace("a |", "a‸ |"), { kind: "insert", data: "|" }, T.replace("a |", "a\\|‸ |")],
  ["格子里打字照常", T.replace("a |", "a‸ |"), { kind: "insert", data: "x" }, "（照常）"],
  ["行首打字进第一格", T.replace("| 1", "‸| 1"), { kind: "insert", data: "x" }, T.replace("| 1", "| x‸1")],
  ["空格子边上打字进中间", TE.replace(/\|  \|  \|$/, "|‸  |  |"), { kind: "insert", data: "x" }, TE.replace(/\|  \|  \|$/, "| x‸ |  |")],
  ["粘贴：换行变空格、| 转义", T.replace("b |", "b‸ |"), { kind: "insert", data: "x\ny|z" }, T.replace("b |", "bx y\\|z‸ |")],
  ["粘贴已转义的不再转", T.replace("b |", "b‸ |"), { kind: "insert", data: "y\\|z" }, "（照常）"],
  ["退格删掉格子里最后的字：留两个空格", T.replace("b |", "b‸ |"), { kind: "delete", range: [T.indexOf("b"), T.indexOf("b") + 1] }, T.replace("| a | b |", "| a | ‸ |")],
  ["Delete 删掉格子里最后的字：留两个空格", T.replace("| a", "| ‸a"), { kind: "delete", range: [T.indexOf("a"), T.indexOf("a") + 1] }, T.replace("| a | b |", "| ‸ | b |")],
  ["整个词删光（⌥⌫）也留空格", "| ab | cd |\n| --- | --- |".replace("cd |", "cd‸ |"), { kind: "delete", range: [7, 9] }, "| ab | ‸ |\n| --- | --- |"],
  ["两边没空格的格子删空：补两个空格", "|a|b|\n| --- | --- |".replace("b|", "b‸|"), { kind: "delete", range: [3, 4] }, "|a| ‸ |\n| --- | --- |"],
  ["格子里还剩字的删除照常", "| ab | cd |\n| --- | --- |".replace("cd |", "cd‸ |"), { kind: "delete", range: [8, 9] }, "（照常）"],
  ["跨格删除只清字", T.replace("a | b", "«a | b»"), { kind: "delete" }, T.replace("| a | b |", "| ‸ |  |")],
  ["跨行跨格删除", T.replace("2 |\n| 3", "«2 |\n| 3»"), { kind: "delete" }, T.replace("| 1 | 2 |\n| 3 | 4 |", "| 1 | ‸ |\n|  | 4 |")],
  ["跨格打字进第一格", T.replace("1 | 2", "«1 | 2»"), { kind: "insert", data: "x" }, T.replace("| 1 | 2 |", "| x‸ |  |")],
  ["跨格粘贴进第一格", T.replace("1 | 2", "«1 | 2»"), { kind: "insert", data: "p|q\nr" }, T.replace("| 1 | 2 |", "| p\\|q r‸ |  |")],
  ["半个格子跨到下一格", "| abc | def |\n| --- | --- |".replace("bc | de", "«bc | de»"), { kind: "delete" }, "| a‸ | f |\n| --- | --- |"],
  ["表外选到表里：连表头就删整张表", T.replace("前\n| a | b |\n| --- | --- |\n| 1", "«前\n| a | b |\n| --- | --- |\n| 1»"), { kind: "delete" }, "‸\n后"],
  ["表里选到表外：从那一行起整行", T.replace("3 | 4 |\n后", "«3 | 4 |\n后»"), { kind: "delete" }, "前\n| a | b |\n| --- | --- |\n| 1 | 2 |\n‸"],
  ["表头选到表外：整张表", T.replace("b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n后", "«b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n后»"), { kind: "delete" }, "前\n‸"],
  ["表里选到表外打字：那几行换成字", T.replace("3 | 4 |\n后", "«3 | 4 |\n后»"), { kind: "insert", data: "x" }, "前\n| a | b |\n| --- | --- |\n| 1 | 2 |\nx‸"],
  ["全选删除照常", "«" + T + "»", { kind: "delete" }, "（照常）"],
  ["整张表选中照常", T.replace("| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |", "«| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |»"), { kind: "delete" }, "（照常）"],
  ["表下一行开头退格：光标回到表里", T.replace("\n后", "\n‸后"), { kind: "delete", range: [T.length - 2, T.length - 1] }, T.replace("4 |", "4‸ |")],
  ["表下的空行退格照常", T.replace("\n后", "\n‸"), { kind: "delete", range: [T.length - 2, T.length - 1] }, "（照常）"],
  ["表上一行末尾 Delete 不动", T.replace("前", "前‸"), { kind: "delete", range: [1, 2] }, "（不动）"],
  ["格内换行整段退格", "| a<br>‸b |\n| --- |", { kind: "delete", range: [6, 7] }, "| a‸b |\n| --- |"],
  ["格内换行整段 Delete", "| a‸<BR />b |\n| --- |", { kind: "delete", range: [3, 4] }, "| a‸b |\n| --- |"],
  ["几个换行一次只删一个", "| a<br><Br/>‸b |\n| --- |", { kind: "delete", range: [11, 12] }, "| a<br>‸b |\n| --- |"],
  ["行内代码的标签按字删除", "| `a<br>‸b` |\n| --- |", { kind: "delete", range: [7, 8] }, "（照常）"],
  ["成组反引号里的标签按字删除", "|``a<br>‸b``|\n|---|", { kind: "delete", range: [7, 8] }, "（照常）"],
  ["脚注里的标签按字删除", "|[^a<br>‸b]|\n|---|", { kind: "delete", range: [7, 8] }, "（照常）"],
  ["带空格的标签让它不成脚注，算换行", "|[^a<BR />‸b]|\n|---|", { kind: "delete", range: [9, 10] }, "|[^a‸b]|\n|---|"],
  ["格内脚注的 ⇧↩ 照旧不动", "|[^a<br>‸b]|\n|---|", { key: "Enter", shiftKey: true }, "（不动）"],
  ["换行退格后保留奇数反斜杠后的分隔线", "|a\\<br>‸|B|\n|---|---|", { kind: "delete", range: [6, 7] }, "|a\\‸ |B|\n|---|---|"],
  ["换行退格后偶数反斜杠不用补空格", "|a\\\\<br>‸|B|\n|---|---|", { kind: "delete", range: [7, 8] }, "|a\\\\‸|B|\n|---|---|"],
  ["选中换行删除也保留分隔线", "|a\\«<br>»|B|\n|---|---|", { kind: "delete" }, "|a\\‸ |B|\n|---|---|"],
  ["换行之前打字", "| a‸<br>b |\n| --- |", { kind: "insert", data: "x" }, "| ax‸<br>b |\n| --- |"],
  ["换行之后打字", "| <br>‸ |\n| --- |", { kind: "insert", data: "x" }, "| <br>x‸ |\n| --- |"],
  ["仅换行的格子不算空", "| a |\n| --- |\n| <br>‸ |", { key: "Enter" }, "| a |\n| --- |\n| <br> |\n| ‸ |"],
  ["格外的标签按字删除", "a<br>‸b", { kind: "delete", range: [4, 5] }, "（照常）"],
  ["表外照常", "一段字‸", { kind: "insert", data: "|" }, "（照常）"],
];
// the right-click list at the caret: [what, row ‸ is in, the row's label, the text after]
const TABLE_OPS: [string, string, string, string][] = [
  ["上面加一行", T.replace("1 |", "1‸ |"), "上面加一行", T.replace("| 1 | 2 |", "| ‸ |  |\n| 1 | 2 |")],
  ["表头上面加一行：新的表头", T.replace("a |", "a‸ |"), "上面加一行", T.replace("| a | b |\n| --- | --- |", "| ‸ |  |\n| --- | --- |\n| a | b |")],
  ["下面加一行", T.replace("1 |", "1‸ |"), "下面加一行", T.replace("| 1 | 2 |", "| 1 | 2 |\n| ‸ |  |")],
  ["表头下面加一行", T.replace("a |", "a‸ |"), "下面加一行", T.replace("| --- | --- |", "| --- | --- |\n| ‸ |  |")],
  ["左边加一列", T.replace("2 |", "2‸ |"), "左边加一列", "前\n| a |  | b |\n| --- | --- | --- |\n| 1 | ‸ | 2 |\n| 3 |  | 4 |\n后"],
  ["右边加一列", T.replace("1 |", "1‸ |"), "右边加一列", "前\n| a |  | b |\n| --- | --- | --- |\n| 1 | ‸ | 2 |\n| 3 |  | 4 |\n后"],
  ["居中", T.replace("2 |", "2‸ |"), "居中", T.replace("| --- | --- |", "| --- | :---: |").replace("2 |", "2‸ |")],
  ["右对齐", T.replace("1 |", "1‸ |"), "右对齐", T.replace("| --- | --- |", "| ---: | --- |").replace("1 |", "1‸ |")],
  ["左对齐", T.replace("1 |", "1‸ |"), "左对齐", T.replace("| --- | --- |", "| :--- | --- |").replace("1 |", "1‸ |")],
  ["删掉这一行", T.replace("1 |", "1‸ |"), "删掉这一行", T.replace("| 1 | 2 |\n| 3", "| «3»")],
  ["删掉这一列", T.replace("1 |", "1‸ |"), "删掉这一列", "前\n| b |\n| --- |\n| «2» |\n| 4 |\n后"],
  ["删掉表格", T.replace("1 |", "1‸ |"), "删掉表格", "前\n‸后"],
  ["自动列宽", T.replace("| --- | --- |", "| :--------: | ------ |").replace("1 |", "1‸ |"), "自动列宽", T.replace("| --- | --- |", "| :---: | --- |").replace("1 |", "1‸ |")],
];

function tableUnits(check: Check) {
  for (const [what, start, act, want] of TABLE_EDITS) {
    const [t, sel] = marked(start);
    const c = "key" in act ? tableKey(t, sel, act) : tableInput(t, sel, act);
    check(`表格 · ${what}`, changed(t, c), want);
  }
  for (const [what, start, label, want] of TABLE_OPS) {
    const [t, sel] = marked(start);
    const op = tableOps(t, sel[0])?.find((o) => o !== "-" && o.label === label);
    check(`表格右键 · ${what}`, op && op !== "-" ? changed(t, op.run()) : "（没有这一项）", want);
  }
  const menu = (t: string) => (tableOps(...(([x, s]) => [x, s[0]] as const)(marked(t))) ?? []).map((o) => (o === "-" ? "-" : o.label)).join(" ");
  check("表格右键 · 表头那一行", menu(T.replace("a |", "a‸ |")), "上面加一行 下面加一行 左边加一列 右边加一列 - 左对齐 居中 右对齐 - 删掉这一列 删掉表格");
  check("表格右键 · 只有一列、有手动宽度", menu("| a |\n| ------ |\n| ‸1 |"), "上面加一行 下面加一行 左边加一列 右边加一列 - 左对齐 居中 右对齐 - 自动列宽 - 删掉这一行 删掉表格");
  check("表格右键 · 表外没有", tableOps("一段‸字", 2), null);
  // a selection's ends at a row's first / last place take its unseen pipes in
  const reach = (t: string) => marking(marked(t)[0], tableReach(...marked(t)));
  const ONLY = "| a | b |\n| --- | --- |\n| 1 | 2 |";
  check("选区 · 一张表里的不变（整篇全选由 LiveText 认）", reach(ONLY.replace("a", "«a").replace("2", "2»")), ONLY.replace("a", "«a").replace("2", "2»"));
  check("选区 · 只有表头的表：连分隔行", reach("«前\n| a | b» |\n| --- | --- |"), "«前\n| a | b |\n| --- | --- |»");
  check("选区 · 表里选到表外：收进最后的竖线", reach(T.replace("前", "«前").replace("4 |", "4» |")), T.replace("前", "«前").replace("4 |", "4 |»"));
  check("选区 · 表开头选到表外：收进开头的竖线", reach(T.replace("| a", "| «a").replace("后", "后»")), T.replace("| a", "«| a").replace("后", "后»"));
  check("选区 · 表里的几格不变", reach(T.replace("| a", "| «a").replace("4 |", "4» |")), T.replace("| a", "| «a").replace("4 |", "4» |"));
  check("选区 · 一行里的不变", reach(T.replace("| a", "| «a").replace("b |", "b» |")), T.replace("| a", "| «a").replace("b |", "b» |"));
  check("选区 · 从格子中间开始的不变", reach(T.replace("前", "«前").replace("3 |", "3» |")), T.replace("前", "«前").replace("3 |", "3» |"));
  const widths = (t: string) => /--w0:([\d.]+)em/.exec(drawDoc(t, null, null, LOOK)[0])?.[1];
  check("格内换行 · 自动列宽按最长一行", widths("| abcdef<br>abcdef |\n| --- |"), widths("| abcdef |\n| --- |"));
  check("格内换行 · 手动列宽照旧", widths("| abcdef<br>abcdef |\n| -------- |"), "4");
  check("格内换行 · 代码照字面量宽", Number(widths("| `abcdef<br>abcdef` |\n| --- |")) > Number(widths("| abcdef |\n| --- |")), true);
  check("选区 · 不切破换行", reach("| a<«br»>b |\n| --- |"), "| a«<br>»b |\n| --- |");
  check("选区 · 脚注里的标签按字复制", reach("| [^a<«br»>b] |\n| --- |"), "| [^a<«br»>b] |\n| --- |");
  check("选区 · 成组反引号里的标签按字复制", reach("| ``a<«br»>b`` |\n| --- |"), "| ``a<«br»>b`` |\n| --- |");
  const mixed = "``a`<br>b``<BR/>[^x<BR/>y]<br >";
  check("换行 · 成组反引号和脚注之外才算", cellBreaks(mixed).map(([a, b]) => mixed.slice(a, b)), ["<BR/>", "<br >"]);
  const escaped = "\\`a<br>b`";
  check("换行 · 转义的反引号不开代码", cellBreaks(escaped).map(([a, b]) => escaped.slice(a, b)), ["<br>"]);
  check("格 · 转义的反引号不收代码", cellSpans("|`a\\`|b`|c|").map((c) => [c.s, c.e]), [[1, 8], [9, 10]]);
  const mixedRow = drawDoc(`|${mixed}|B|\n|---|---|`, null, null, LOOK)[0];
  check("换行 · 画出来的数量与编辑一致", (mixedRow.match(/class="tbr"/g) ?? []).length, 2);
  check("换行 · 成组反引号不影响相邻的格", (mixedRow.match(/class="td"/g) ?? []).length, 2);
  const unmatched = "``a<br>b`";
  check("换行 · 不成组的反引号不藏换行", cellBreaks(unmatched).map(([a, b]) => unmatched.slice(a, b)), ["<br>"]);
  check("换行 · 不成组的反引号照常画换行", (drawDoc(`|${unmatched}|\n|---|`, null, null, LOOK)[0].match(/class="tbr"/g) ?? []).length, 1);
  const nested = "**粗<br>体 ``a<br>b``**[^x<br>y]<BR/>";
  check("换行 · 套着的记号内外", cellBreaks(nested).map(([a, b]) => nested.slice(a, b)), ["<br>", "<BR/>"]);
  check("换行 · 套着的记号内外画法一致", (drawDoc(`|${nested}|\n|---|`, null, null, LOOK)[0].match(/class="tbr"/g) ?? []).length, 2);
  check("列宽 · 读", tableWidths("| :------: | --- | ----------: | -- |"), [3, null, 5, null]);
  check("列宽 · 写（半个 em 一个 -，至少 5 个，冒号留着）", withTableWidths("  | :------: | --- | ----------: |", [null, 4.2, 5, 1]), "  | :---: | -------- | ----------: | ----- |");
  check("列宽 · 没有开头竖线的读", tableWidths(":-----|---:"), [2.5, null]);
  check("列宽 · 没有开头竖线的写", withTableWidths(":-----|---:", [5, null]), ":----------|---:");
  check("列宽 · 改一列保留其他列原文", withTableWidths("  :----- | -- | ----: ", [5, null, 2]), "  :---------- | -- | ----: ");
  check("列宽 · 单列分隔行没有竖线", tableWidths("  :------: "), [3]);
  check("列宽 · 单列分隔行没有竖线的写", withTableWidths("  :------: ", [5]), "  :----------: ");
}

/** LiveText with 见字如面's flavor wired as Editor.tsx wires it: real keys, beforeinput, paste and cut; each one ⌘Z step. */
async function tableLive(check: Check) {
  const host = document.createElement("div");
  host.style.cssText = "position:fixed;left:0;top:0;width:520px;z-index:99999;background:var(--background)";
  document.body.appendChild(host);
  const root = createRoot(host);
  const ref = createRef<LiveTextHandle>();
  const frame = () => new Promise((r) => setTimeout(r, 10));
  const flavor = bearFlavor(() => LOOK, () => []);
  const onKey = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const c = tableKey(ref.current!.text(), ref.current!.selection(), e);
    if (!c) return false;
    e.preventDefault();
    runChange(ref.current, c);
    return true;
  };
  let n = 0;
  try {
    const mount = async (t: string) => {
      const [text, sel] = marked(t);
      flushSync(() => root.render(createElement("div", { className: "ar-text" }, createElement(LiveText, { key: n++, ref, value: text, onChange: () => {}, flavor, label: "edlab", onKey, intercept: tableInput, reach: tableReach }))));
      ref.current!.select(sel[0], sel[1]);
      await frame();
    };
    const box = () => host.querySelector<HTMLElement>("[contenteditable]")!;
    const key = (k: string, mods: { shiftKey?: boolean; metaKey?: boolean } = {}) => box().dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...mods }));
    const input = (inputType: string, data: string | null = null, dt?: DataTransfer) => box().dispatchEvent(new InputEvent("beforeinput", { inputType, data, dataTransfer: dt ?? null, bubbles: true, cancelable: true }));
    const state = () => marking(ref.current!.text(), ref.current!.selection());
    const run = async (what: string, start: string, act: () => void, want: string) => {
      await mount(start);
      act();
      await frame();
      check(`表格（LiveText）· ${what}`, state(), want);
      key("z", { metaKey: true });
      await frame();
      check(`表格（LiveText）· ${what} · ⌘Z 一步`, ref.current!.text(), marked(start)[0]);
    };
    // ← → step over the pipes and the rule line (Selection.modify moves as the arrow keys do)
    await mount(T.replace("前", "前‸"));
    const t = ref.current!.text();
    const steps: [string, string, number][] = [["a", "b", 0], ["b", "1", 0], ["1", "2", 0], ["2", "3", 0], ["4", "后", -1]];
    for (const [x, y, back] of steps) {
      const from = t.indexOf(x, 1) + 1;
      const to = t.indexOf(y, 1) + back;
      select(box(), from, from);
      window.getSelection()!.modify("move", "forward", "character");
      check(`表格（LiveText）· → 从「${x}」的末尾到「${y}」前面`, selectionIn(box())?.[0], back ? to + 1 : to);
      select(box(), back ? to + 1 : to, back ? to + 1 : to);
      window.getSelection()!.modify("move", "backward", "character");
      check(`表格（LiveText）· ← 从「${y}」前面回到「${x}」的末尾`, selectionIn(box())?.[0], from);
    }
    // A break is one caret stop and one deletion, with its source restored by undo.
    const br = "| a<br>‸b |\n| --- |";
    await run("格内换行退格", br, () => input("deleteContentBackward"), "| a‸b |\n| --- |");
    await run("格内换行退格保留竖线", "|a\\<br>‸|B|\n|---|---|", () => input("deleteContentBackward"), "|a\\‸ |B|\n|---|---|");
    await run("格内换行 Delete", "| a‸<BR />b |\n| --- |", () => input("deleteContentForward"), "| a‸b |\n| --- |");
    await run("只有换行的格子删空", "| <br>‸ |\n| --- |", () => input("deleteContentBackward"), "| ‸ |\n| --- |");
    await run("换行后写字", "| <br>‸ |\n| --- |", () => input("insertText", "字"), "| <br>字‸ |\n| --- |");
    await mount(br);
    input("deleteContentBackward");
    await frame();
    key("z", { metaKey: true });
    await frame();
    key("z", { metaKey: true, shiftKey: true });
    await frame();
    check("格内换行 · 重做", state(), "| a‸b |\n| --- |");
    await mount(br);
    for (const [from, direction, to] of [[3, "forward", 7], [7, "backward", 3]] as const) {
      select(box(), from);
      window.getSelection()!.modify("move", direction, "character");
      check("格内换行 · " + direction, selectionIn(box()), [to, to]);
    }
    for (const [from, direction] of [[3, "forward"], [7, "backward"]] as const) {
      select(box(), from);
      window.getSelection()!.modify("move", direction, "line");
      const pos = selectionIn(box())?.[0];
      check("格内换行 · 上下移动不切破记号 " + direction, pos !== undefined && (pos <= 3 || pos >= 7), true);
    }
    // The print renderer uses the same cell drawing, and Word receives actual newlines.
    const item = { id: 1, title: "标题", createdAt: "", updatedAt: "", tags: [], files: [], content:
      "# 标题\n| <br>甲<BR/><br />乙<br> | **粗<br>体** [链<BR />接](https://example.com) `<br>` <i>字</i> |\n| --- | -------- |\n| <br> | <br><br> |\n\n外面 <br>" };
    const opts = { format: "pdf", style: "print" as const, toc: false, header: false, meta: false };
    const preview = document.createElement("div");
    const printStyle = document.createElement("style");
    printStyle.textContent = printCss;
    host.append(printStyle, preview);
    await layout(item, opts, preview);
    const tds = [...preview.querySelectorAll<HTMLElement>(".td")];
    check("PDF · 格内换行显示", tds.map((td) => td.querySelectorAll("br").length), [4, 2, 1, 2]);
    check("PDF · 格内可见文字", tds.map((td) => td.innerText.replace(/\u200b/g, "")),
      ["\n甲\n\n乙\n", "粗\n体 链\n接 <br> <i>字</i>", "\n", "\n\n"]);
    check("PDF · 连续、格首和格末换行撑高行", tds[0].offsetHeight > tds[2].offsetHeight, true);
    check("PDF · 格外保持字面", preview.querySelector<HTMLElement>(".ln.p")?.innerText, "外面 <br>");
    const word = await wordBlocks(item, opts, preview, async () => null);
    const table = word.find((b) => b.k === "table");
    check("Word · 格内换行与代码", table?.rows.map((r) => r.map((c) => c.map((run) => run.t ?? "").join(""))),
      [["\n甲\n\n乙\n", "粗\n体 链\n接 <br> <i>字</i>"], ["\n", "\n\n"]]);
    check("Word · 换行保留粗体", table?.rows[0][1].find((r) => r.b)?.t, "粗\n体");
    check("Word · 换行保留链接", table?.rows[0][1].find((r) => r.href)?.t, "链\n接");
    check("Word · 代码样式", table?.rows[0][1].find((r) => r.code)?.t, "<br>");
    check("Word · 格外保持字面", word.find((b) => b.k === "p"), { k: "p", runs: [{ t: "外面 <br>" }] });
    preview.remove();
    printStyle.remove();
    // a group the caret walked into within its line (classes only) shuts when the caret leaves for another line
    {
      await mount("甲‸ **乙丙** 丁\n\n下一行");
      const walk = async (at: number) => {
        select(box(), at, at);
        await frame(); // the browser's own selectionchange, once: a second one would tidy up by itself
        return box().querySelectorAll(".fx.on").length;
      };
      check("记号 · 左右键走进去露出、直接到别的行收起", [await walk(1), await walk(5), await walk(13)], [0, 1, 0]);
    }
    // ⌘Z while an IME composes: only what is being composed goes, and it is no step of its own
    {
      await mount("甲乙‸");
      ref.current!.insertLines(["丙"]);
      await frame();
      const before = ref.current!.text();
      const at = before.indexOf("丙") + 1;
      select(box(), at, at);
      const node = window.getSelection()!.anchorNode as Text;
      box().dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
      node.insertData(window.getSelection()!.anchorOffset, "wo");
      box().dispatchEvent(new InputEvent("input", { inputType: "insertCompositionText", data: "wo", bubbles: true }));
      box().dispatchEvent(new KeyboardEvent("keydown", { key: "z", code: "KeyZ", metaKey: true, isComposing: true, bubbles: true, cancelable: true }));
      await frame();
      check("拼字中 ⌘Z · 光标拿走，让输入法收尾", window.getSelection()!.rangeCount, 0);
      box().dispatchEvent(new CompositionEvent("compositionend", { data: "wo", bubbles: true }));
      await new Promise((r) => setTimeout(r, 160));
      check("拼字中 ⌘Z · 只去掉拼着的字", [ref.current!.text(), serialize(box()), selectionIn(box())?.[0]], [before, before, at]);
      key("z", { metaKey: true });
      await frame();
      check("拼字中 ⌘Z · 再按才撤正文", ref.current!.text(), "甲乙");
      // over a selection: the selected words come back, selected
      await mount("‸甲乙丙丁");
      select(box(), 1, 3);
      box().dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
      const over = window.getSelection()!.getRangeAt(0);
      over.deleteContents();
      over.insertNode(document.createTextNode("wo"));
      box().dispatchEvent(new InputEvent("input", { inputType: "insertCompositionText", data: "wo", bubbles: true }));
      box().dispatchEvent(new KeyboardEvent("keydown", { key: "z", code: "KeyZ", metaKey: true, isComposing: true, bubbles: true, cancelable: true }));
      await frame();
      box().dispatchEvent(new CompositionEvent("compositionend", { data: "wo", bubbles: true }));
      await new Promise((r) => setTimeout(r, 160));
      check("拼字中 ⌘Z · 选中的字还回来、还选着", [ref.current!.text(), serialize(box()), ...(selectionIn(box()) ?? [])], ["甲乙丙丁", "甲乙丙丁", 1, 3]);
    }
    for (const [what, text, want] of [
      ["标题行", "#标签\n# 标题\n字", 1],
      ["第一行是表格：留着", "| 甲 | 乙 |\n| --- | --- |\n| 1 | 2 |\n\n# 标题", -1],
      ["分隔行只有一根横线的表格：留着", "| 甲 | 乙 |\n| :-: | - |\n| 1 | 2 |\n\n# 标题", -1],
      ["竖线开头、下一行只有一根横线：不是表格", "| 甲\n-\n字", 0],
      ["第一行是图片：跳过", "![](pic.png)\n\n# 标题", 2],
      ["图片旁边有字：留着", "看 ![](pic.png)\n\n# 标题", -1],
      ["代码跳过", "```\n甲\n```\n字", 3],
    ] as const)
      check(`导出的标题 · ${what}`, titleIndex(text.split("\n")), want);
    // the browser types into a cell and the column gets wider: every row only takes its new style, its nodes (the caret, an
    // input method's marked words) stay
    {
      const look = { ...LOOK, measure: (w: string) => w.length };
      const before = T.split("\n");
      const after = T.replace("| 1 |", "| 1xxxxxxx |").split("\n");
      const el = document.createElement("div");
      el.innerHTML = drawDoc(T, null, null, look).join("");
      const rows = [...el.children];
      const style0 = rows[1].getAttribute("style");
      const typed = rows[3].querySelector(".td span:not(.tp)")!.firstChild as Text;
      typed.appendData("xxxxxxx");
      paint(el, drawDoc(before.join("\n"), null, null, look), drawDoc(after.join("\n"), null, null, look));
      check("表格 · 格子里打字变宽：各行只换样式、节点不换", [...el.children].map((r, i) => r === rows[i]), after.map(() => true));
      check("表格 · 格子里打字变宽：打字的那个字还在", el.children[3].contains(typed), true);
      check("表格 · 格子里打字变宽：表头那一行的宽度也跟着变", el.children[1].getAttribute("style") !== style0, true);
    }
    await run("Tab", T.replace("a |", "a‸ |"), () => key("Tab"), T.replace("b", "«b»"));
    await run("最后一格 Tab 加一行", T.replace("4 |", "4‸ |"), () => key("Tab"), T.replace("| 3 | 4 |", "| 3 | 4 |\n| ‸ |  |"));
    await run("↩ 到下一行", T.replace("1 |", "1‸ |"), () => key("Enter"), T.replace("3", "«3»"));
    await run("空的最后一行 ↩ 出表格", TE.replace(/\|  \|  \|$/, "| ‸ |  |"), () => key("Enter"), "| a | b |\n| --- | --- |\n| 1 | 2 |\n‸");
    await run("打 |", T.replace("a |", "a‸ |"), () => input("insertText", "|"), T.replace("a |", "a\\|‸ |"));
    await run("格子开头退格", T.replace("| 1", "| ‸1"), () => input("deleteContentBackward"), T.replace("| 1", "| ‸1"));
    await run("格子结尾 Delete", T.replace("2 |", "2‸ |"), () => input("deleteContentForward"), T.replace("2 |", "2‸ |"));
    await run("跨格删除", T.replace("a | b", "«a | b»"), () => input("deleteContentBackward"), T.replace("| a | b |", "| ‸ |  |"));
    await run("退格删掉表头最后一格的字", T.replace("b |", "b‸ |"), () => input("deleteContentBackward"), T.replace("| a | b |", "| a | ‸ |"));
    await run("退格删掉最后一行最后一格的字", T.replace("4 |", "4‸ |"), () => input("deleteContentBackward"), T.replace("| 3 | 4 |", "| 3 | ‸ |"));
    // the browser's own delete (an input method's words not read back yet, so not offered to the table's rules): as WebKit
    // leaves it, a <br> where the cell's words were, before the row's closing pipe; the row stays one line
    for (const [what, word] of [["表头", "b"], ["中间一行", "2"], ["最后一行", "4"]]) {
      await run(
        `浏览器自己删空${what}的最后一格：还是一行`,
        T.replace(`${word} |`, `${word}‸ |`),
        () => {
          const words = [...box().querySelectorAll<HTMLElement>(".td > span:not(.tp)")].find((x) => x.textContent === word)!;
          const td = words.parentElement!;
          words.replaceWith(document.createElement("br"));
          const at = [...td.childNodes].findIndex((x) => x.nodeName === "BR");
          window.getSelection()!.collapse(td, at);
          box().dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "deleteContentBackward" }));
        },
        T.replace(` ${word} |`, " ‸ |"),
      );
    }
    // ⌘A as the system's menu does it (WebKit gave up, a caret at the end, with a drawn bit at the box's very start or end:
    // a heading's fold arrow, a folded line's 「…」)
    for (const [what, text, folds, ours] of [
      ["标题开头、表格结尾", "# 标题\n正文\n\n| a | b |\n| --- | --- |\n| 1 | 2 |", [], true],
      ["折着的标题结尾", "正文\n\n## 折着的\n里面", ["0:## 折着的"], true],
      ["表格开头和结尾", "| a | b |\n| --- | --- |\n| 1 | 2 |", [], true],
      ["任务开头、图片结尾", "- [ ] 一件事\n\n![](pic.png)", [], true],
      ["图片开头、公式结尾", "![](pic.png)\n\n正文\n\n$$\nx^2\n$$", [], true],
      ["只有字", "第一行\n第二行", [], false],
    ] as [string, string, string[], boolean][]) {
      LOOK.folds = new Set(folds);
      await mount(`‸${text}`);
      box().focus();
      select(box(), 1, 1);
      document.execCommand("selectAll");
      await frame();
      const got = selectionIn(box());
      check(`全选（⌘A）· ${what} · 选上了`, !!got && got[0] < got[1] && picksAll(box()), true);
      const dt = new DataTransfer();
      box().dispatchEvent(new ClipboardEvent("copy", { clipboardData: dt, bubbles: true, cancelable: true }));
      // (Safari's made-up clipboard events carry no clipboardData of ours: only checked where they do)
      if (dt.getData("text/plain")) check(`全选（⌘A）· ${what} · 复制的是全文`, dt.getData("text/plain"), text);
      const taken = !input("deleteContentBackward");
      await frame();
      check(`全选（⌘A）· ${what} · 删除由这边做`, taken, ours);
      if (taken) {
        check(`全选（⌘A）· ${what} · 删除后是空的`, ref.current!.text(), "");
        key("z", { metaKey: true });
        await frame();
        check(`全选（⌘A）· ${what} · ⌘Z 回来`, ref.current!.text(), text);
      }
      LOOK.folds = new Set();
    }
    await run("表外选到表里删除", T.replace("前\n| a | b |\n| --- | --- |\n| 1", "«前\n| a | b |\n| --- | --- |\n| 1»"), () => input("deleteContentBackward"), "‸\n后");
    await run(
      "粘贴进格子",
      T.replace("b |", "b‸ |"),
      () => {
        const dt = new DataTransfer();
        dt.setData("text/plain", "x\ny|z");
        // (Safari's made-up events drop dataTransfer: the words also as data, as LiveText reads either)
        input("insertFromPaste", "x\ny|z", dt);
      },
      T.replace("b |", "bx y\\|z‸ |"),
    );
    await run(
      "剪切跨格",
      T.replace("1 | 2", "«1 | 2»"),
      () => {
        const dt = new DataTransfer();
        box().dispatchEvent(new ClipboardEvent("cut", { clipboardData: dt, bubbles: true, cancelable: true }));
      },
      T.replace("| 1 | 2 |", "| ‸ |  |"),
    );
    await run(
      "右键删掉这一列",
      T.replace("1 |", "1‸ |"),
      () => {
        const op = tableOps(ref.current!.text(), ref.current!.selection()[0])!.find((o) => o !== "-" && o.label === "删掉这一列");
        if (op && op !== "-") runChange(ref.current, op.run());
      },
      "前\n| b |\n| --- |\n| «2» |\n| 4 |\n后",
    );
    await run(
      "拖动列宽写进分隔行",
      T.replace("1 |", "1‸ |"),
      () => {
        const t = ref.current!.text();
        const sep = "| --- | --- |";
        const at = t.indexOf(sep);
        const [s] = ref.current!.selection();
        const next = withTableWidths(sep, [6, null]);
        ref.current!.edit(at, at + sep.length, next, [s + next.length - sep.length, s + next.length - sep.length]);
      },
      T.replace("| --- | --- |", "| ------------ | --- |").replace("1 |", "1‸ |"),
    );
  } finally {
    root.unmount();
    host.remove();
  }
}

// ---------- ordered lists (lists.ts, LiveText) ----------

type Check = (what: string, got: unknown, want: unknown) => void;
const LIST_FLAVORS: [string, Flavor][] = [
  ["念念不忘", liteFlavor({ tags: true })],
  ["写提示词", markdownFlavor()],
  ["见字如面", bearFlavor(() => LOOK, () => [])],
];
/** A text with `|` where the caret is: the text and the offset. */
const caretIn = (t: string): [string, number] => [t.replace("|", ""), t.indexOf("|")];

// [what, before, after (the edit), want (renumbered; null: left as it is), the caret in `after` → where it goes]
const RENUMBER: [string, string, string, string | null, number?, number?][] = [
  ["插入一项", "1. a\n2. b\n3. c", "1. a\n2. x\n2. b\n3. c", "1. a\n2. x\n3. b\n4. c"],
  ["删掉一项", "1. a\n2. b\n3. c", "1. a\n3. c", "1. a\n2. c"],
  ["两项并成一项", "1. a\n2. b\n3. c", "1. ab\n3. c", "1. ab\n2. c"],
  ["缩进后那层从 1 数", "1. a\n2. b\n3. c", "1. a\n  2. b\n3. c", "1. a\n  1. b\n2. c"],
  ["缩进进已有的一层", "1. a\n  1. x\n2. b\n3. c", "1. a\n  1. x\n  2. b\n3. c", "1. a\n  1. x\n  2. b\n2. c"],
  ["退回外层接着数", "1. a\n  1. x\n  2. y\n  3. z\n2. b", "1. a\n  1. x\n2. y\n  3. z\n2. b", "1. a\n  1. x\n2. y\n  1. z\n3. b"],
  ["空行不断开", "1. a\n\n2. b\n3. c", "1. a\n2. n\n\n2. b\n3. c", "1. a\n2. n\n\n3. b\n4. c"],
  ["只动碰到的那段", "1. a\n2. b\n\n文字\n\n1. x\n1. y", "1. a\n2. n\n2. b\n\n文字\n\n1. x\n1. y", "1. a\n2. n\n3. b\n\n文字\n\n1. x\n1. y"],
  ["隔着文字的后一段照写的数", "5. a\n6. b\n文字\n3. x\n4. y", "5. a\n6. b\n文字\n3. x\n4. n\n4. y", "5. a\n6. b\n文字\n3. x\n4. n\n5. y"],
  ["删掉中间的文字就并成一段", "1. a\n2. b\n文字\n1. x", "1. a\n2. b\n1. x", "1. a\n2. b\n3. x"],
  ["改列表下面的文字不碰它", "1. a\n3. b\n文字", "1. a\n3. b\n文字呀", null],
  ["改第一项的数，后面跟着", "1. a\n2. b", "4. a\n2. b", "4. a\n5. b"],
  ["项目符号断开数数", "1. a\n- b\n1. c", "1. a\n2. n\n- b\n1. c", null],
  ["续行不断开", "1. a\n   续行\n2. b", "1. a\n   续行呀\n2. b\n2. c", "1. a\n   续行呀\n2. b\n3. c"],
  ["右括号照旧", "1) a\n2) b", "1) a\n2) n\n2) b", "1) a\n2) n\n3) b"],
  ["多一位数，光标跟着挪", "8. a\n9. b\n10. c", "8. a\n9. n\n9. b\n10. c", "8. a\n9. n\n10. b\n11. c", 20, 21],
];
// code fences only where the flavor has them (Markdown, 见字如面)
const FENCED: [string, string, string, string | null][] = [
  ["代码块里的不算", "```\n1. a\n1. b\n```", "```\n1. a\n1. bc\n```", null],
  ["代码块隔开两段", "1. a\n```\nx\n```\n1. b", "1. a\n2. n\n```\nx\n```\n1. b", null],
];

function listUnits(check: Check) {
  for (const [name, flavor] of LIST_FLAVORS) {
    for (const [what, before, after, want, caret, caretWant] of [...RENUMBER, ...(name === "念念不忘" ? [] : FENCED)]) {
      const r = renumberEdit(before, after, flavor.line!);
      check(`${name} · ${what}`, r?.text ?? null, want);
      if (caret !== undefined) check(`${name} · ${what}（光标）`, r?.map(caret), caretWant);
    }
    // a task's box stays (见字如面)
    if (name === "见字如面") check(`${name} · 待办的框照旧`, renumberEdit("1. [ ] a\n2. [x] b", "1. [ ] a\n2. [ ] n\n2. [x] b", flavor.line!)?.text, "1. [ ] a\n2. [ ] n\n3. [x] b");
  }
  const strip = (l: string) => l.replace(/^ *(?:[-*+] +|\d+[.)] +)/, "");
  check("编号列表 · 按层从 1 数、留着缩进", asItems(["a", "  b", "  c", "d", "    e"], "1. ", strip), ["1. a", "  1. b", "  2. c", "2. d", "    1. e"]);
  check("编号列表 · 空行留着", asItems(["a", "", "b"], "1. ", strip), ["1. a", "", "2. b"]);
  check("编号列表 · 换掉原来的记号", asItems(["- a", "  - b", "  3. c"], "1. ", strip), ["1. a", "  1. b", "  2. c"]);
  check("列表 · 留着缩进", asItems(["1. a", "  2. b"], "- ", strip), ["- a", "  - b"]);
}

/** LiveText itself with each flavor: real keys (React handles the dispatched events), the browser's own deletion
 *  (the DOM changed, then `input`), the right-click list's format; the text, the caret and one ⌘Z step. */
async function listLive(check: Check) {
  const host = document.createElement("div");
  host.style.cssText = "position:fixed;left:0;top:0;width:480px;z-index:99999;background:var(--background)";
  document.body.appendChild(host);
  const root = createRoot(host);
  const ref = createRef<LiveTextHandle>();
  const frame = () => new Promise((r) => setTimeout(r, 10)); // no rAF: Safari's background tab
  try {
    for (const [name, flavor] of LIST_FLAVORS) {
      let n = 0;
      const mount = async (t: string) => {
        const [text, at] = caretIn(t);
        flushSync(() => root.render(createElement(LiveText, { key: `${name}${n++}`, ref, value: text, onChange: () => {}, flavor, label: "edlab" })));
        ref.current!.select(at);
        await frame();
      };
      const box = () => host.querySelector<HTMLElement>("[contenteditable]")!;
      const key = (k: string, mods: { shiftKey?: boolean; metaKey?: boolean } = {}) => box().dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...mods }));
      const state = () => {
        const t = ref.current!.text();
        const [a] = ref.current!.selection();
        return t.slice(0, a) + "|" + t.slice(a);
      };
      const run = async (what: string, start: string, act: () => void, want: string, undo: string = start.replace("|", "")) => {
        await mount(start);
        act();
        await frame();
        check(`${name} · ${what}`, state(), want);
        key("z", { metaKey: true });
        check(`${name} · ${what} · ⌘Z 一步`, ref.current!.text(), undo);
      };
      await run("↩ 插入一项", "1. a|\n2. b\n3. c", () => key("Enter"), "1. a\n2. |\n3. b\n4. c");
      await run("Tab 那层从 1 数", "1. a\n2. b|\n3. c", () => key("Tab"), "1. a\n  1. b|\n2. c");
      await run("⇧Tab 接着外层数", "1. a\n  1. x\n  2. y|\n  3. z\n2. b", () => key("Tab", { shiftKey: true }), "1. a\n  1. x\n2. y|\n  1. z\n3. b");
      await run("空的子项 ↩ 退一层", "1. a\n  1. |\n2. b", () => key("Enter"), "1. a\n2. |\n3. b");
      await run("删掉一项", "1. a\n2. b\n3. c|", () => ref.current!.edit(4, 9, "", [4, 4]), "1. a|\n2. c");
      // ⌫ at the start of line 2 as the browser does it: the two lines' nodes in one div, then `input`
      await run(
        "退格并成一行",
        "1. a\n|2. b\n3. c",
        () => {
          const [l1, l2] = box().children;
          const at = serialize(l1).length;
          l1.querySelector("br")?.remove();
          l1.append(...l2.childNodes);
          l2.remove();
          select(box(), at, at);
          box().dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "deleteContentBackward" }));
        },
        "1. a|2. b\n2. c",
      );
      await run(
        "右键编号列表",
        "|a\n  b\n  c\nd",
        () => {
          ref.current!.select(0, ref.current!.text().length);
          ref.current!.applyFormat({ label: "编号列表", line: "1. " });
        },
        "1. a\n  1. b\n  2. c\n2. d|",
      );
    }
  } finally {
    root.unmount();
    host.remove();
  }
}

// ---------- the source kept (bear.ts): every line reads back as it is written ----------

const CORPUS = Object.entries(import.meta.glob<string>("/native/editor/corpus/*.md", { query: "?raw", import: "default", eager: true })).map(([f, t]) => [f.split("/").pop()!, t] as const);
/** The samples' own files (the same rule as scripts/editor-parity.mjs). */
const LOOK_CORPUS: Look = { ...LOOK, image: (n) => (!n.includes("://") && /\.(png|jpg)$/.test(n) ? PIC : null), file: (n) => !n.includes("://") && /\.(png|jpg|pdf)$/.test(n) };

function sourceUnits(check: Check) {
  const box = document.createElement("div");
  for (const [name, text] of CORPUS) {
    const lines = text.split("\n");
    const starts = lineStartsOf(text);
    for (const look of [LOOK, LOOK_CORPUS]) {
      for (let l = -1; l < lines.length; l++) {
        const end = l < 0 ? 0 : starts[l] + lines[l].length;
        box.innerHTML = (l < 0 ? drawDoc(text, null, null, look) : drawDoc(text, null, l, look, [starts[l], end])).join("");
        const back = [...box.children].map((c) => {
          const one = document.createElement("div");
          one.append(c.cloneNode(true));
          return serialize(one);
        });
        const i = lines.findIndex((x, k) => x !== back[k]);
        check(`${name} · ${l < 0 ? "没在写" : `光标在第 ${l + 1} 行`} · 第 ${i + 1} 行读回来`, [back.length, back[i]], [lines.length, lines[i]]);
      }
    }
  }
}

/** One letter typed at `‸` in LiveText: the text is what it was with that letter in it. */
const TYPED = [
  '看 [字](https://a.com/x "标题")‸ 后面',
  '看 [字‸](https://a.com/x "标题")',
  '‸看 [附件](notes.pdf "标题")',
  '看‸ ![图](pic.png "标题") 后面',
  "看 \\*星号\\*‸ 和 \\#号",
  "\\# 不是标题‸",
  "[甲](https://a.com/x_(y))‸",
  "```js\nconst a = 1;\nb‸",
  "[[a\\\\*b]]‸",
  "| a\\*b‸ | \\`c |\n| --- | --- |",
];
async function sourceLive(check: Check) {
  const host = document.createElement("div");
  host.style.cssText = "position:fixed;left:0;top:0;width:520px;z-index:99999;background:var(--background)";
  document.body.appendChild(host);
  const root = createRoot(host);
  const ref = createRef<LiveTextHandle>();
  const flavor = bearFlavor(() => LOOK, () => []);
  try {
    for (const [k, t] of TYPED.entries()) {
      const [text, at] = marked(t);
      flushSync(() => root.render(createElement("div", { className: "ar-text" }, createElement(LiveText, { key: k, ref, value: text, onChange: () => {}, flavor, label: "edlab-source", intercept: tableInput, reach: tableReach }))));
      ref.current!.select(at[0], at[1]);
      await new Promise((r) => setTimeout(r, 10));
      const box = host.querySelector<HTMLElement>("[contenteditable]")!;
      if (box.dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: "x", bubbles: true, cancelable: true }))) {
        const sel = window.getSelection()!;
        const node = document.createTextNode("x");
        sel.getRangeAt(0).insertNode(node);
        sel.collapse(node, 1);
        box.dispatchEvent(new InputEvent("input", { inputType: "insertText", data: "x", bubbles: true }));
      }
      await new Promise((r) => setTimeout(r, 10));
      check(`打一个字 · ${t}`, ref.current!.text(), t.replace("‸", "x"));
    }
  } finally {
    root.unmount();
    host.remove();
  }
}

// ---------- undo segmentation (history.ts, LiveText) ----------

function undoUnits(check: Check) {
  // helper: drive a History instance with a controllable clock
  const make = (limit?: number) => {
    let now = 1000;
    const h = new History(() => now, limit);
    let cur: Snap = { text: "", sel: [0, 0] };
    const type = (s: string, dt = 100, how: "type" | "ime" | "break" = "type") => {
      now += dt;
      const [a, b] = cur.sel;
      const next: Snap = { text: cur.text.slice(0, a) + s + cur.text.slice(b), sel: [a + s.length, a + s.length] };
      h.record(cur, next, how);
      cur = next;
    };
    const del = (n = 1, dt = 100, forward = false) => {
      now += dt;
      const [a, b] = cur.sel;
      const from = a === b ? (forward ? a : Math.max(0, a - n)) : a;
      const to = a === b ? (forward ? Math.min(cur.text.length, a + n) : a) : b;
      const next: Snap = { text: cur.text.slice(0, from) + cur.text.slice(to), sel: [from, from] };
      h.record(cur, next, "type");
      cur = next;
    };
    const undo = () => {
      const s = h.undo(cur);
      if (s) cur = s;
      return s;
    };
    const redo = () => {
      const s = h.redo(cur);
      if (s) cur = s;
      return s;
    };
    const move = (a: number, b = a) => {
      h.moved();
      cur = { text: cur.text, sel: [a, b] };
    };
    return { h, type, del, undo, redo, move, get cur() { return cur; }, set cur(s: Snap) { cur = s; }, tick: (ms: number) => (now += ms), get now() { return now; } };
  };

  // 1. 60 chars typed one by one -> 3 steps of 20, undo to empty, redo all back
  {
    const u = make();
    const s60 = "abcdefghij".repeat(6);
    for (const ch of s60) u.type(ch);
    check("纯逻辑 · 60 个字第 1 次撤销剩 40", u.undo(), { text: s60.slice(0, 40), sel: [40, 40] });
    check("纯逻辑 · 60 个字第 2 次撤销剩 20", u.undo(), { text: s60.slice(0, 20), sel: [20, 20] });
    check("纯逻辑 · 60 个字第 3 次撤销为空", u.undo(), { text: "", sel: [0, 0] });
    check("纯逻辑 · 撤空后不再撤", u.undo(), null);
    check("纯逻辑 · 重做回到 20", u.redo(), { text: s60.slice(0, 20), sel: [20, 20] });
    check("纯逻辑 · 重做回到 40", u.redo(), { text: s60.slice(0, 40), sel: [40, 40] });
    check("纯逻辑 · 重做回到 60", u.redo(), { text: s60, sel: [60, 60] });
    check("纯逻辑 · 重做到头不再重做", u.redo(), null);
  }
  // 2. sentence-ending punctuation (。！？!? and `. `), plain `.` and plain ` ` do not split
  {
    for (const p of ["。", "！", "？", "!", "?"]) {
      const u = make();
      for (const ch of `甲乙${p}丙丁`) u.type(ch);
      check(`纯逻辑 · 标点「${p}」归前一段`, [u.undo()?.text, u.undo()?.text], [`甲乙${p}`, ""]);
    }
    const u1 = make();
    for (const ch of "hi. ok") u1.type(ch);
    check("纯逻辑 · `. ` 空格写进去时切", [u1.undo()?.text, u1.undo()?.text], ["hi. ", ""]);
    const u2 = make();
    for (const ch of "3.14 ok") u2.type(ch);
    check("纯逻辑 · 单独句点和普通空格不切", u2.undo()?.text, "");
  }
  // 3. line break breaks before and after
  {
    const u = make();
    u.type("a");
    u.type("b");
    u.type("\n");
    u.type("c");
    u.type("d");
    check("纯逻辑 · 换行前后都切", [u.undo()?.text, u.undo()?.text, u.undo()?.text], ["ab\n", "ab", ""]);
  }
  // 4. 2s pause splits, <2s stays merged
  {
    const u = make();
    u.type("a", 0);
    u.type("b", 1999);
    u.type("c", 2000);
    u.type("d", 100);
    check("纯逻辑 · 停顿 2 秒切开、不到 2 秒不切", [u.undo()?.text, u.undo()?.text], ["ab", ""]);
  }
  // 5. composing time does not count as pause (measured from last write to keyStart)
  {
    const u = make();
    u.type("甲", 0, "ime");
    u.tick(1500);
    u.h.keyStart(); // started composing 1.5s after last write (< 2s)
    u.type("乙", 5000, "ime"); // spent 5s composing before committing
    check("纯逻辑 · 拼字花 5 秒但不到 2 秒开始拼：不切", u.undo()?.text, "");

    const u2 = make();
    u2.type("甲", 0, "ime");
    u2.tick(2000);
    u2.h.keyStart(); // started composing 2.0s after last write (>= 2s)
    u2.type("乙", 500, "ime");
    check("纯逻辑 · 停 2 秒才开始拼：切", [u2.undo()?.text, u2.undo()?.text], ["甲", ""]);

    // pause after IME is measured from commit time, not keyStart
    const u3 = make();
    u3.type("甲", 0, "ime");
    u3.tick(1000);
    u3.h.keyStart();
    u3.type("乙", 5000, "ime"); // committed at t = 7000
    u3.tick(1500); // 1.5s after commit
    u3.h.keyStart();
    u3.type("丙", 100, "ime");
    check("纯逻辑 · 拼字上屏后 1.5 秒再拼：从上屏算，不切", u3.undo()?.text, "");
  }
  // 6. 19 + 2 IME commit is never split; 20 compound emojis count as 20 graphemes
  {
    const u = make();
    for (let i = 0; i < 19; i++) u.type("a");
    u.type("你好", 100, "ime");
    u.type("啊", 100, "ime");
    check("纯逻辑 · 19+2 不拆，下一字另起一段", [u.undo()?.text, u.undo()?.text], ["a".repeat(19) + "你好", ""]);

    const u2 = make();
    const emoji = "👩🏽‍💻";
    for (let i = 0; i < 20; i++) u2.type(emoji);
    u2.type(emoji);
    check("纯逻辑 · 组合表情按看得见的字算 20 个", [u2.undo()?.text, u2.undo()?.text], [emoji.repeat(20), ""]);
  }
  // 7. insert / delete switch
  {
    const u = make();
    for (const ch of "abcde") u.type(ch);
    u.del(1);
    u.del(1);
    u.type("x");
    u.type("y");
    check("纯逻辑 · 打字和删除互换切开", [u.undo()?.text, u.undo()?.text, u.undo()?.text], ["abc", "abcde", ""]);
  }
  // 8. deleting 20 graphemes splits
  {
    const u = make();
    const s25 = "abcdefghijklmnopqrstuvwxy";
    u.cur = { text: s25, sel: [25, 25] };
    for (let i = 0; i < 25; i++) u.del(1);
    check("纯逻辑 · 满 20 的删除切开", [u.undo()?.text, u.undo()?.text], [s25.slice(0, 5), s25]);

    const u2 = make();
    u2.cur = { text: s25, sel: [25, 25] };
    for (let i = 0; i < 19; i++) u2.del(1);
    u2.del(3); // 19 + 3 = 22 in one step
    u2.del(1); // 23rd starts new step
    check("纯逻辑 · 删除 19+3 不拆，下一次删除另起一段", [u2.undo()?.text, u2.undo()?.text], [s25.slice(0, 3), s25]);
  }
  // 9. cursor movement (including moved() back to original spot, and changed before.sel without moved())
  {
    const u = make();
    u.type("a");
    u.type("b");
    u.move(0);
    u.move(2); // moved away and returned to 2
    u.type("c");
    u.type("d");
    check("纯逻辑 · 移走再移回原处也切", [u.undo()?.text, u.undo()?.text], ["ab", ""]);

    const u2 = make();
    u2.type("a");
    u2.type("b");
    u2.cur = { text: "ab", sel: [0, 0] }; // changed selection without calling moved()
    u2.type("x");
    check("纯逻辑 · 写之前选区和上次写完不同即切", [u2.undo()?.text, u2.undo()?.text], ["ab", ""]);
  }
  // 10. typing over a selection: replace + first typing are one step, selection restored
  {
    const u = make();
    u.cur = { text: "hello", sel: [0, 5] };
    u.type("a");
    u.type("b");
    check("纯逻辑 · 选着字打字与盖掉同一步并还原选区", u.undo(), { text: "hello", sel: [0, 5] });
  }
  // 11. writing after undo always starts a new segment and clears redo
  {
    const u = make();
    u.type("a");
    u.type("b");
    u.move(2);
    u.type("c");
    u.type("d");
    check("纯逻辑 · 撤销前一段", u.undo()?.text, "ab");
    u.type("e");
    check("纯逻辑 · 撤销后再写清重做且另起一段", [u.h.canRedo, u.undo()?.text, u.undo()?.text], [false, "ab", ""]);
  }
  // 12. break atomic, no-op keeps future, cap 1000
  {
    const u = make();
    u.type("a");
    u.type("X", 100, "break");
    u.type("b");
    check("纯逻辑 · break 前后都切", [u.undo()?.text, u.undo()?.text, u.undo()?.text], ["aX", "a", ""]);
    // no-op record must not clear future
    u.h.record(u.cur, u.cur, "ime");
    check("纯逻辑 · 无改动不丢重做历史", u.h.canRedo, true);

    const big = make();
    for (let i = 0; i < HISTORY_LIMIT + 5; i++) big.type("a", 10, "break");
    let steps = 0;
    while (big.undo()) steps++;
    check("纯逻辑 · 历史上限 1000", steps, HISTORY_LIMIT);
  }
}

/** Real LiveText undo segmentation checks: synthetic input, IME composition, shortcuts, cursor moves, formats. */
async function undoLive(check: Check) {
  const host = document.createElement("div");
  host.style.cssText = "position:fixed;left:0;top:0;width:480px;z-index:99999;background:var(--background)";
  document.body.appendChild(host);
  const root = createRoot(host);
  const ref = createRef<LiveTextHandle>();
  const frame = () => new Promise((r) => setTimeout(r, 10));
  const flavor = liteFlavor({ tags: true });
  const suggest = {
    label: "tags",
    at: (text: string, caret: number) => {
      const m = /#([^\s#]*)$/.exec(text.slice(0, caret));
      return m ? { start: caret - m[0].length, query: m[1] } : null;
    },
    items: (q: string) => ["旅行", "读书"].filter((x) => x.includes(q)),
    insert: (item: string) => `#${item} `,
  };
  let n = 0;
  try {
    const mount = async (text = "", sel?: [number, number]) => {
      flushSync(() => root.render(createElement(LiveText, { key: n++, ref, value: text, onChange: () => {}, flavor, suggest, label: "edlab-undo" })));
      const at = sel ?? [text.length, text.length];
      ref.current!.select(at[0], at[1]);
      await frame();
    };
    const box = () => host.querySelector<HTMLElement>("[contenteditable]")!;
    const key = (k: string, mods: { shiftKey?: boolean; metaKey?: boolean; code?: string } = {}) =>
      box().dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...mods }));
    const undo = () => key("z", { metaKey: true });
    const redo = () => key("z", { metaKey: true, shiftKey: true });
    const typeChar = (ch: string) => {
      box().dispatchEvent(new KeyboardEvent("keydown", { key: ch, bubbles: true, cancelable: true }));
      box().dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: ch, bubbles: true, cancelable: true }));
      const sel = window.getSelection()!;
      const r = sel.getRangeAt(0);
      r.deleteContents();
      const node = document.createTextNode(ch);
      r.insertNode(node);
      sel.collapse(node, ch.length);
      box().dispatchEvent(new InputEvent("input", { inputType: "insertText", data: ch, bubbles: true }));
    };
    const backspace = () => {
      box().dispatchEvent(new KeyboardEvent("keydown", { key: "Backspace", bubbles: true, cancelable: true }));
      box().dispatchEvent(new InputEvent("beforeinput", { inputType: "deleteContentBackward", bubbles: true, cancelable: true }));
      const [s0, s1] = selectionIn(box())!;
      const from = s0 === s1 ? Math.max(0, s0 - 1) : s0;
      const r = document.createRange();
      const [n0, o0] = pointAt(box(), from);
      const [n1, o1] = pointAt(box(), s1);
      r.setStart(n0, o0);
      r.setEnd(n1, o1);
      r.deleteContents();
      select(box(), from, from);
      box().dispatchEvent(new InputEvent("input", { inputType: "deleteContentBackward", bubbles: true }));
    };
    const compose = async (word: string) => {
      box().dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
      const sel = window.getSelection()!;
      const r = sel.getRangeAt(0);
      r.deleteContents();
      const node = document.createTextNode(word);
      r.insertNode(node);
      sel.collapse(node, word.length);
      box().dispatchEvent(new InputEvent("input", { inputType: "insertCompositionText", data: word, bubbles: true }));
      box().dispatchEvent(new CompositionEvent("compositionend", { data: word, bubbles: true }));
      await new Promise((r) => setTimeout(r, 160));
    };

    // 1. 60 consecutive inputs -> ⌘Z undoes one segment, all ⌘Z back to empty, redo all back
    {
      await mount("");
      const s60 = "abcdefghij".repeat(6);
      for (const ch of s60) typeChar(ch);
      check("LiveText · 连打 60 字全文", ref.current!.text(), s60);
      undo();
      check("LiveText · 60 字第 1 次 ⌘Z 只退一段（剩 40）", ref.current!.text(), s60.slice(0, 40));
      undo();
      check("LiveText · 60 字第 2 次 ⌘Z 剩 20", ref.current!.text(), s60.slice(0, 20));
      undo();
      check("LiveText · 60 字第 3 次 ⌘Z 回到空", ref.current!.text(), "");
      redo();
      check("LiveText · 60 字第 1 次重做回到 20", ref.current!.text(), s60.slice(0, 20));
      redo();
      check("LiveText · 60 字第 2 次重做回到 40", ref.current!.text(), s60.slice(0, 40));
      redo();
      check("LiveText · 60 字第 3 次重做全回来", ref.current!.text(), s60);
    }

    // 2. IME commit never split (19 + 2 = 21 in one step, next char starts a new step)
    {
      await mount("");
      for (let i = 0; i < 19; i++) typeChar("a");
      await compose("你好");
      typeChar("x");
      undo();
      check("LiveText · 19+2 拼字确认不拆（第 1 次 ⌘Z 留 21 字）", ref.current!.text(), "a".repeat(19) + "你好");
      undo();
      check("LiveText · 19+2 第 2 次 ⌘Z 回到空", ref.current!.text(), "");
    }

    // 3. `。` and `. ` split after punctuation; plain `.` does not
    {
      await mount("");
      for (const ch of "甲乙。丙丁") typeChar(ch);
      undo();
      const s1 = ref.current!.text();
      undo();
      check("LiveText · 中文句号切开", [s1, ref.current!.text()], ["甲乙。", ""]);

      await mount("");
      for (const ch of "hi. ok") typeChar(ch);
      undo();
      const s2 = ref.current!.text();
      undo();
      check("LiveText · `. ` 空格写进去时切开", [s2, ref.current!.text()], ["hi. ", ""]);

      await mount("");
      for (const ch of "3.14") typeChar(ch);
      undo();
      check("LiveText · 单独句点不切", ref.current!.text(), "");
    }

    // 4. ⌘B breaks before and after (both collapsed and wrapping selection)
    {
      await mount("");
      typeChar("a");
      typeChar("b");
      key("b", { metaKey: true });
      typeChar("c");
      typeChar("d");
      const seq: string[] = [];
      for (let i = 0; i < 3; i++) {
        undo();
        seq.push(ref.current!.text());
      }
      check("LiveText · ⌘B 前后都切", seq, ["ab****", "ab", ""]);

      await mount("abc", [0, 3]);
      key("b", { metaKey: true });
      typeChar("d");
      undo();
      const after1 = ref.current!.text();
      undo();
      check("LiveText · 选中 ⌘B 撤销还原选区", [after1, ref.current!.text(), ref.current!.selection()], ["**abc**", "abc", [0, 3]]);
    }

    // 5. Enter breaks before and after; insert/delete switch splits
    {
      await mount("");
      typeChar("a");
      typeChar("b");
      key("Enter");
      typeChar("c");
      typeChar("d");
      const seq: string[] = [];
      for (let i = 0; i < 3; i++) {
        undo();
        seq.push(ref.current!.text());
      }
      check("LiveText · 换行前后都切", seq, ["ab\n", "ab", ""]);

      await mount("");
      for (const ch of "abcd") typeChar(ch);
      backspace();
      backspace();
      typeChar("x");
      typeChar("y");
      const seq2: string[] = [];
      for (let i = 0; i < 3; i++) {
        undo();
        seq2.push(ref.current!.text());
      }
      check("LiveText · 打字和删除互换切开", seq2, ["ab", "abcd", ""]);
    }

    // 6. Cursor movement (away and back to same offset via selectionchange, and ref.select) splits
    {
      await mount("");
      typeChar("a");
      typeChar("b");
      select(box(), 0, 0);
      await frame();
      select(box(), 2, 2);
      await frame();
      typeChar("c");
      typeChar("d");
      undo();
      const mid = ref.current!.text();
      undo();
      check("LiveText · 光标移走又移回原处切开", [mid, ref.current!.text()], ["ab", ""]);

      await mount("");
      typeChar("a");
      typeChar("b");
      ref.current!.select(2);
      await frame();
      typeChar("c");
      undo();
      check("LiveText · 调 select 切开", ref.current!.text(), "ab");
    }

    // 7. Paste, edit, replaceRange, insertLines, suggest pick break before and after
    {
      await mount("");
      typeChar("a");
      const dt = new DataTransfer();
      dt.setData("text/plain", "XY");
      box().dispatchEvent(new InputEvent("beforeinput", { inputType: "insertFromPaste", data: "XY", dataTransfer: dt, bubbles: true, cancelable: true }));
      typeChar("b");
      const seq: string[] = [];
      for (let i = 0; i < 3; i++) {
        undo();
        seq.push(ref.current!.text());
      }
      check("LiveText · 粘贴前后切", seq, ["aXY", "a", ""]);

      await mount("");
      typeChar("a");
      ref.current!.edit(1, 1, "E", [2, 2]);
      typeChar("b");
      const seqE: string[] = [];
      for (let i = 0; i < 3; i++) {
        undo();
        seqE.push(ref.current!.text());
      }
      check("LiveText · edit 前后切", seqE, ["aE", "a", ""]);

      await mount("");
      typeChar("a");
      ref.current!.replaceRange(1, 1, "R");
      ref.current!.select(2);
      typeChar("b");
      const seqR: string[] = [];
      for (let i = 0; i < 3; i++) {
        undo();
        seqR.push(ref.current!.text());
      }
      check("LiveText · replaceRange 前后切", seqR, ["aR", "a", ""]);

      await mount("");
      typeChar("a");
      ref.current!.insertLines(["L"]);
      typeChar("b");
      const seqI: string[] = [];
      for (let i = 0; i < 3; i++) {
        undo();
        seqI.push(ref.current!.text());
      }
      check("LiveText · insertLines 前后切", seqI, ["a\n\nL\n", "a", ""]);

      await mount("");
      typeChar("x");
      typeChar("#");
      await frame();
      key("Enter");
      await frame();
      typeChar("y");
      const seqS: string[] = [];
      for (let i = 0; i < 3; i++) {
        undo();
        seqS.push(ref.current!.text());
      }
      check("LiveText · 选补全前后切", seqS, ["x#旅行 ", "x#", ""]);

      // right-click format (applyFormat) and list continuation ↩ break before and after
      await mount("");
      typeChar("a");
      typeChar("b");
      ref.current!.applyFormat({ label: "标题", line: "# " });
      typeChar("c");
      const seqF: string[] = [];
      for (let i = 0; i < 3; i++) {
        undo();
        seqF.push(ref.current!.text());
      }
      check("LiveText · 右键格式前后切", seqF, ["# ab", "ab", ""]);

      await mount("1. ");
      typeChar("a");
      typeChar("b");
      key("Enter");
      typeChar("c");
      typeChar("d");
      const seqL: string[] = [];
      for (let i = 0; i < 3; i++) {
        undo();
        seqL.push(ref.current!.text());
      }
      check("LiveText · 续列表换行前后切", seqL, ["1. ab\n2. ", "1. ab", "1. "]);

      // one character typed through intercept (a table's cell) stays in the run
      flushSync(() =>
        root.render(
          createElement(LiveText, {
            key: n++,
            ref,
            value: "",
            onChange: () => {},
            flavor,
            label: "edlab-undo-intercept",
            intercept: (text, sel, input) => (input.kind === "insert" && input.data === "|" ? { text: text.slice(0, sel[0]) + "\\|" + text.slice(sel[1]), sel: [sel[0] + 2, sel[0] + 2] } : null),
          }),
        ),
      );
      ref.current!.select(0, 0);
      await frame();
      typeChar("a");
      box().dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: "|", bubbles: true, cancelable: true }));
      typeChar("b");
      const seqInt: string[] = [];
      for (let i = 0; i < 3; i++) {
        undo();
        seqInt.push(ref.current!.text());
      }
      check("LiveText · intercept 打的字并进这一段", seqInt, ["", "", ""]);

      // caretAware redraw + programmatic select restoration during typing does not falsely split
      const bear = bearFlavor(() => LOOK, () => []);
      flushSync(() => root.render(createElement("div", { className: "ar-text" }, createElement(LiveText, { key: n++, ref, value: "", onChange: () => {}, flavor: bear, label: "edlab-undo-bear" }))));
      ref.current!.select(0, 0);
      await frame();
      for (const ch of "**ab**c") {
        typeChar(ch);
        await frame(); // let selectionchange from draw() settle between keystrokes
      }
      undo();
      check("LiveText · 程序画完放回选区不算移动光标", ref.current!.text(), "");
    }

    // 8. Typing over selection and ⌘Z while composing keeps redo history
    {
      await mount("hello", [0, 5]);
      typeChar("a");
      typeChar("b");
      undo();
      check("LiveText · 选着字打字同一步并还原选区", [ref.current!.text(), ref.current!.selection()], ["hello", [0, 5]]);

      await mount("");
      typeChar("a");
      typeChar("b");
      key("Enter");
      typeChar("c");
      typeChar("d");
      undo(); // now "ab\n", future has "ab\ncd"
      check("LiveText · 拼字取消前正文", ref.current!.text(), "ab\n");
      box().dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
      const sel = window.getSelection()!;
      const r = sel.getRangeAt(0);
      r.insertNode(document.createTextNode("wo"));
      box().dispatchEvent(new InputEvent("input", { inputType: "insertCompositionText", data: "wo", bubbles: true }));
      box().dispatchEvent(new KeyboardEvent("keydown", { key: "z", code: "KeyZ", metaKey: true, isComposing: true, bubbles: true, cancelable: true }));
      await frame();
      box().dispatchEvent(new CompositionEvent("compositionend", { data: "wo", bubbles: true }));
      await new Promise((r) => setTimeout(r, 160));
      check("LiveText · 拼字中 ⌘Z 后正文不变", ref.current!.text(), "ab\n");
      redo();
      check("LiveText · 拼字中 ⌘Z 不丢重做历史", ref.current!.text(), "ab\ncd");
    }
  } finally {
    root.unmount();
    host.remove();
  }
}

// ---------- the run ----------

export async function runEdLab(port: string): Promise<LabResult> {
  await new Promise((r) => setTimeout(r, 800));
  const t0 = performance.now();
  const res: LabResult = { done: false, agent: navigator.userAgent, ms: 0, states: 0, checks: {}, fails: [] };
  const count = (k: string) => (res.checks[k] = (res.checks[k] ?? 0) + 1);
  const fail = (check: string, where: string, detail: string) => {
    if (res.fails.length < 200 && !res.fails.some((f) => f.check === check && f.detail === detail)) res.fails.push({ check, where, detail });
  };
  for (const c of CASES)
    for (const w of c.widths) {
      const { host, el } = c.box(w);
      const text = c.text;
      const lines = text.split("\n");
      const starts = lineStartsOf(text);
      let drawn: string[] = [];
      const show = (active: number | null, sel: [number, number] | null, label: string, pending: number | null = null) => {
        const next = c.flavor.draw(text, pending, active, sel);
        // drawing from what was there (only the changed lines) comes out as drawing it whole
        if (drawn.length) {
          paint(el, drawn, next);
          const whole = document.createElement("div");
          whole.innerHTML = next.join("");
          count("paint");
          if (el.innerHTML !== whole.innerHTML) {
            const k = [...el.children].findIndex((ch, i) => ch.outerHTML !== whole.children[i]?.outerHTML);
            const a = el.children[k]?.outerHTML ?? "";
            const b = whole.children[k]?.outerHTML ?? "";
            const at = [...a].findIndex((ch, i) => ch !== b[i]);
            fail("paint", label, `只重画变了的行，和整个重画的不一样：第 ${k + 1} 行 ${JSON.stringify(a.slice(Math.max(0, at - 30), at + 50))} ≠ ${JSON.stringify(b.slice(Math.max(0, at - 30), at + 50))}`);
          }
        } else el.innerHTML = next.join("");
        drawn = next;
        res.states++;
        count("text");
        const back = serialize(el);
        if (back !== text) {
          const i = [...back].findIndex((ch, k) => ch !== [...text][k]);
          fail("text", label, `读回来的字不一样（第 ${i} 个字起：${JSON.stringify(back.slice(i, i + 20))}，原文 ${JSON.stringify(text.slice(i, i + 20))}）`);
        }
        count("layout");
        for (const d of [...overlaps(el), ...outOfBox(el)]) fail("layout", label, d);
        if (c.name.startsWith("见字如面")) {
          count("table");
          for (const d of tableShape(el)) fail("table", label, d);
        }
      };
      const where = (l: number | null) => `${c.name} · 宽 ${w} · ${l === null ? "没在写" : `光标在第 ${l + 1} 行「${lines[l].slice(0, 16)}」`}`;
      show(null, null, where(null));
      count("style");
      for (const d of strangers(el, c.css)) fail("style", where(null), d);
      count("hit");
      for (const d of unreachable(el, host)) fail("hit", where(null), d);
      for (let l = 0; l < lines.length; l++) {
        const end = starts[l] + lines[l].length;
        show(l, [end, end], where(l));
        // a blank line just made by ↩ is drawn as the line about to be written (LiveText `pending`): its own height, nothing over it
        if (!lines[l].trim()) show(l, [end, end], `${where(l)}（刚回车）`, l);
        if (l % 6 === 0) {
          count("style");
          for (const d of strangers(el, c.css)) fail("style", where(l), d);
        }
        // the caret through the line: the marks it's in show (onCaret), and it lands where it was put — or, inside a
        // unit it can't enter (a heading's marks in the margin, an icon in the words), at one of its ends
        const units = [...el.querySelectorAll<HTMLElement>('[contenteditable="false"]:not([data-pv])')].map((u) => {
          const a = offsetOf(el, u, 0, starts);
          return [a, a + serialize(u).length];
        });
        const shown = el.children[l] && getComputedStyle(el.children[l]).display !== "none";
        for (let p = starts[l]; shown && p <= end; p++) {
          c.flavor.onCaret?.(el, [p, p], starts);
          select(el, p, p, starts);
          const got = selectionIn(el, starts);
          count("caret");
          const unit = units.find(([a, b]) => p > a && p < b);
          if (unit && got && got[0] === got[1] && (got[0] === unit[0] || got[0] === unit[1])) continue;
          if (!got || got[0] !== p || got[1] !== p) fail("caret", where(l), `光标放到第 ${p} 个字，读回来是 ${JSON.stringify(got)}（「${text.slice(Math.max(starts[l], p - 6), p)}|${text.slice(p, p + 6)}」）`);
        }
      }
      host.remove();
    }
  const check: Check = (what, got, want) => {
    count("list");
    if (JSON.stringify(got) !== JSON.stringify(want)) fail("list", what, `得到 ${JSON.stringify(got)}，应该是 ${JSON.stringify(want)}`);
  };
  listUnits(check);
  await listLive(check);
  const tcheck: Check = (what, got, want) => {
    count("table");
    if (JSON.stringify(got) !== JSON.stringify(want)) fail("table", what, `得到 ${JSON.stringify(got)}，应该是 ${JSON.stringify(want)}`);
  };
  tableUnits(tcheck);
  await tableLive(tcheck);
  const scheck: Check = (what, got, want) => {
    count("source");
    if (JSON.stringify(got) !== JSON.stringify(want)) fail("source", what, `得到 ${JSON.stringify(got)}，应该是 ${JSON.stringify(want)}`);
  };
  sourceUnits(scheck);
  await sourceLive(scheck);
  const ucheck: Check = (what, got, want) => {
    count("undo");
    if (JSON.stringify(got) !== JSON.stringify(want)) fail("undo", what, `得到 ${JSON.stringify(got)}，应该是 ${JSON.stringify(want)}`);
  };
  undoUnits(ucheck);
  await undoLive(ucheck);
  res.ms = Math.round(performance.now() - t0);
  res.done = true;
  (window as unknown as { __edlab?: LabResult }).__edlab = res;
  document.title = `edlab ${res.fails.length ? "FAIL" : "ok"}`;
  if (/^\d+$/.test(port) && port !== "1") await fetch(`http://127.0.0.1:${port}/`, { method: "POST", mode: "no-cors", body: JSON.stringify(res) }).catch(() => {});
  return res;
}
