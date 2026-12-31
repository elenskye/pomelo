// 写字的框的测试台（docs/testing.md「写字的框」）：在真页面里（所有样式都在）用两种写法（念念不忘 lite.ts、写提示词 markdown.ts）
// 把一组样本各画一遍：没在写、光标停在每一行（那一行的记号露出来）、光标走过每一个字，两种宽度；见字如面的画法（bear.ts：
// 导出、打印和设置里的样张用，写字在原生编辑器里）只画没在写的样子。查：
//   字没叠在一起（每段字的位置两两不重叠；一个盒子装得下它自己的字）    style   只被它自己的样式表画（别的模块的规则不碰框里的东西）
//   text    读回来的字和原文一样；光标放到第 i 个字、读回来还是 i     paint   只改变了的行（LiveText）和整个重画一样
//   hit     能点的（链接、标签）点得到：它在最上面
//   list    有序列表的序号（lists.ts）：编的编辑前后各算一遍；再把 LiveText 装上两种写法，真按 ↩ / Tab / ⇧Tab / ⌘Z、
//           浏览器式的退格并行、右键「编号列表」，看字、光标和撤销是一步
//   table   见字如面画的表格：同一列各行的左右边逐像素对齐、记号和分隔行不露、不伸出正文；格里的换行、列宽；导出的 PDF、Word
//   source  native/editor/corpus 的每一份样本：bear.ts 画出来的每一行读回来等于原文
//   live    LiveText 本身：记号随光标露出和收起、拼字中按 ⌘Z、⌘A 全选（框的头尾是画出来的图标时）
//   edit    ⌘B 这类、⌫、Tab、拖动、网址粘在字上写什么（edits.ts、markdown.ts，只算文字）：选区和光标处、再按一次取消、跨行、空格、记号中间、
//           套在别的记号里、词中间不能断的不动
//   hand    LiveText 的手感：⌘← ⌘→ 和点行尾越过收起的记号、图标后面的光标、候选只为正在打的字出、占位字在拼字时让开、回车后光标在视野里、
//           离开再回来停在原处、拼字时外面换了内容、代码块里的回车和 Tab、记号前面回车、打字盖掉选中的（⌘A 也是）、拖动（⌥ 复制、别处拖来的）、网址粘在字上、点框里字下面的空处
//   notes   念念不忘：双击笔记的每一个字，光标都落在那个字；双击空处在末尾；引用一条，光标进写新笔记的框
//   ask     柚子的输入框（Composer.tsx）：空的时候 ↑ 找回上一个问题、有滚动条时垫在后面的底色和字一样宽、变窄了重新量高、Tab 选模板、点发送后还能接着写、
//           换了对话才回来的失败不落进别的对话；每种写字的地方光标都是笔的颜色
//   undo    LiveText 的撤销分段（history.ts）：纯逻辑拨时钟（60 字分段、标点、2 秒停顿、拼字时间不算、19+2、删除互换、移动光标、
//           满 20 删除、撤销后再写、选区覆写、上限 1000）和真的 LiveText（合成输入 / 拼字 / ⌘Z / ⌘⇧Z / ⌘B / 标点 / 移动光标等）
// `?mock&edlab=1`：无头 Chrome（scripts/editor-lab.mjs 读 window.__edlab）；`&edlab=<端口>`：Safari（WebKit），结果 POST 回来。
import { createElement, createRef } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { cellBreaks, cellSpans, drawDoc, type Look } from "@/modules/articles/bear";
import { renderCode, renderMath } from "@/modules/articles/render";
import { offsetOf, paint, picksAll, placeRect, pointAt, select, selectionIn, serialize, lineStartsOf } from "@/shared/editor/editable";
import { History, HISTORY_LIMIT, type Snap } from "@/shared/editor/history";
import { liteFlavor } from "@/shared/editor/lite";
import { markdownFlavor } from "@/shared/editor/markdown";
import { backEdit, carried, dropEdit, indentEdit, markEdit } from "@/shared/editor/edits";
import { asItems, renumberEdit } from "@/shared/editor/lists";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Composer } from "@/modules/youzi/Composer";
import type { Template } from "@/modules/youzi/api";
import { MemoryRouter } from "react-router";
import { TabsProvider } from "@/app/tabs";
import NotesPage from "@/modules/notes/NotesPage";
import { NoteBody, placeIn } from "@/modules/notes/NoteBody";
import { MdField } from "@/shared/editor/MdField";
import { ToastProvider } from "@/shared/feedback";
import { LiveText, type Flavor, type LiveTextHandle } from "@/shared/editor/LiveText";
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

/** `flavor`: how it is written (none: 见字如面, only drawn). */
type Case = { name: string; flavor?: Flavor; text: string; box: (w: number) => { host: HTMLElement; el: HTMLElement }; css: RegExp; widths: number[] };
const ALLOWED_COMMON = /\/src\/(index\.css|vendor\/pomelo\/(ds|pomelo)\.css|shared\/links\/links\.css|shared\/editor\/md-menu\.css)$|katex/;

function shell(html: string, w: number) {
  const host = document.createElement("div");
  host.style.cssText = `position:fixed;left:0;top:0;width:${w}px;height:100vh;overflow:auto;z-index:99999;background:var(--background)`;
  host.innerHTML = html;
  document.body.appendChild(host);
  return { host, el: host.querySelector<HTMLElement>("[contenteditable], .ar-text")! };
}
const ROOT = 'role="textbox" aria-multiline="true" contenteditable="plaintext-only" spellcheck="false"';
// 见字如面's text as the sample in 设置 has it (size, line height, space after a paragraph)
const bearBox = (size: number, leading: number, para: number) => (w: number) =>
  shell(`<div class="ar-sample" style="--ar-size:${size}px;--ar-leading:${leading};--ar-para:${para}em;padding-left:calc(${size}px * 2.7)"><div class="ar-text"></div></div>`, w);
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

const CASES: Case[] = [
  { name: "见字如面", text: BEAR, box: bearBox(17, 1.75, 0.5), css: ARTICLES_CSS, widths: [360, 720] },
  { name: "见字如面（表格）", text: TABLES, box: bearBox(17, 1.75, 0.5), css: ARTICLES_CSS, widths: [360, 720] },
  { name: "见字如面（大字、宽行距）", text: BEAR, box: bearBox(21, 2.1, 1), css: ARTICLES_CSS, widths: [560] },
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
  for (const e of root.querySelectorAll<HTMLElement>("[data-link], [data-href], .pm-hashtag")) {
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
  const groups: HTMLElement[][] = [];
  for (const r of root.querySelectorAll<HTMLElement>(":scope > .ln.tr")) r.classList.contains("th") ? groups.push([r]) : groups.at(-1)!.push(r);
  const box = root.getBoundingClientRect();
  for (const [k, rows] of groups.entries()) {
    const edges = (r: HTMLElement) => [...r.children].filter((x) => x.classList.contains("td")).map((td) => td.getBoundingClientRect());
    const head = edges(rows[0]);
    rows.forEach((r, i) => {
      const e = edges(r);
      const at = `第 ${k + 1} 张表第 ${i + 1} 行`;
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

/** A cell's breaks and the columns' widths, as drawn. */
function tableUnits(check: Check) {
  const draw = (t: string) => drawDoc(t, LOOK)[0];
  const widths = (t: string) => /--w0:([\d.]+)em/.exec(draw(t))?.[1];
  const breaks = (t: string) => cellBreaks(t).map(([a, b]) => t.slice(a, b));
  check("格内换行 · 自动列宽按最长一行", widths("| abcdef<br>abcdef |\n| --- |"), widths("| abcdef |\n| --- |"));
  check("格内换行 · 手动列宽照旧", widths("| abcdef<br>abcdef |\n| -------- |"), "4");
  check("格内换行 · 代码照字面量宽", Number(widths("| `abcdef<br>abcdef` |\n| --- |")) > Number(widths("| abcdef |\n| --- |")), true);
  const mixed = "``a`<br>b``<BR/>[^x<BR/>y]<br >";
  check("换行 · 成组反引号和脚注之外才算", breaks(mixed), ["<BR/>", "<br >"]);
  check("换行 · 转义的反引号不开代码", breaks("\\`a<br>b`"), ["<br>"]);
  check("格 · 转义的反引号不收代码", cellSpans("|`a\\`|b`|c|").map((c) => [c.s, c.e]), [[1, 8], [9, 10]]);
  const mixedRow = draw(`|${mixed}|B|\n|---|---|`);
  check("换行 · 画出来的数量与读到的一致", (mixedRow.match(/class="tbr"/g) ?? []).length, 2);
  check("换行 · 成组反引号不影响相邻的格", (mixedRow.match(/class="td"/g) ?? []).length, 2);
  const unmatched = "``a<br>b`";
  check("换行 · 不成组的反引号不藏换行", breaks(unmatched), ["<br>"]);
  check("换行 · 不成组的反引号照常画换行", (draw(`|${unmatched}|\n|---|`).match(/class="tbr"/g) ?? []).length, 1);
  const nested = "**粗<br>体 ``a<br>b``**[^x<br>y]<BR/>";
  check("换行 · 套着的记号内外", breaks(nested), ["<br>", "<BR/>"]);
  check("换行 · 套着的记号内外画法一致", (draw(`|${nested}|\n|---|`).match(/class="tbr"/g) ?? []).length, 2);
  const cols = (sep: string) => /style="(--w[^"]*)"/.exec(draw(`|a|b|c|d|\n${sep}`))?.[1];
  check("列宽和对齐 · 半个 em 一个 -，三个以内是自动", cols("| :------: | --- | ----------: | -- |"), "--w0:3em;--w1:3em;--w2:5em;--w3:3em;--a0:center;--a2:right");
  check("列宽和对齐 · 没有开头竖线", cols(":-----|---:"), "--w0:2.5em;--w1:3em;--w2:3em;--w3:3em;--a0:left;--a1:right");
}

/** An export's pages and Word blocks draw the same cells, Word with actual newlines; and which line is an article's title. */
async function printed(check: Check) {
  const preview = document.createElement("div");
  const printStyle = document.createElement("style");
  printStyle.textContent = printCss;
  document.body.append(printStyle, preview);
  try {
    const item = { id: 1, title: "标题", createdAt: "", updatedAt: "", tags: [], files: [], content:
      "# 标题\n| <br>甲<BR/><br />乙<br> | **粗<br>体** [链<BR />接](https://example.com) `<br>` <i>字</i> |\n| --- | -------- |\n| <br> | <br><br> |\n\n外面 <br>" };
    const opts = { format: "pdf", style: "print" as const, toc: false, header: false, meta: false };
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
  } finally {
    preview.remove();
    printStyle.remove();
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
}

// ---------- ordered lists (lists.ts, LiveText) ----------

type Check = (what: string, got: unknown, want: unknown) => void;
const LIST_FLAVORS: [string, Flavor][] = [
  ["念念不忘", liteFlavor({ tags: true })],
  ["写提示词", markdownFlavor()],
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
// code fences only where the flavor has them (Markdown)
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
    for (const look of [LOOK, LOOK_CORPUS]) {
      box.innerHTML = drawDoc(text, look).join("");
      const back = [...box.children].map((c) => {
        const one = document.createElement("div");
        one.append(c.cloneNode(true));
        return serialize(one);
      });
      const i = lines.findIndex((x, k) => x !== back[k]);
      check(`${name} · 第 ${i + 1} 行读回来`, [back.length, back[i]], [lines.length, lines[i]]);
    }
  }
}

// ---------- LiveText itself: the marks around the caret, an input method and ⌘Z, ⌘A ----------

async function boxLive(check: Check) {
  const host = document.createElement("div");
  host.style.cssText = "position:fixed;left:0;top:0;width:520px;z-index:99999;background:var(--background)";
  document.body.appendChild(host);
  const root = createRoot(host);
  const ref = createRef<LiveTextHandle>();
  const frame = () => new Promise((r) => setTimeout(r, 10));
  const box = () => host.querySelector<HTMLElement>("[contenteditable]")!;
  const undo = () => box().dispatchEvent(new KeyboardEvent("keydown", { key: "z", metaKey: true, bubbles: true, cancelable: true }));
  let n = 0;
  try {
    for (const [name, flavor] of LIST_FLAVORS) {
      const mount = async (text: string, at: number) => {
        flushSync(() => root.render(createElement(LiveText, { key: n++, ref, value: text, onChange: () => {}, flavor, label: "edlab" })));
        ref.current!.select(at);
        await frame();
      };
      // a group the caret walked into within its line (classes only) shuts when the caret leaves for another line
      await mount("甲 **乙丙** 丁\n\n下一行", 1);
      const walk = async (at: number) => {
        select(box(), at, at);
        await frame(); // the browser's own selectionchange, once: a second one would tidy up by itself
        return box().querySelectorAll(".fx.on").length;
      };
      check(`${name} · 记号：左右键走进去露出、直接到别的行收起`, [await walk(1), await walk(5), await walk(13)], [0, 1, 0]);
      // ⌘Z while an IME composes: only what is being composed goes, and it is no step of its own
      const compose = async (put: () => void) => {
        box().dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
        put();
        box().dispatchEvent(new InputEvent("input", { inputType: "insertCompositionText", data: "wo", bubbles: true }));
        box().dispatchEvent(new KeyboardEvent("keydown", { key: "z", code: "KeyZ", metaKey: true, isComposing: true, bubbles: true, cancelable: true }));
        await frame();
        const left = window.getSelection()!.rangeCount;
        box().dispatchEvent(new CompositionEvent("compositionend", { data: "wo", bubbles: true }));
        await new Promise((r) => setTimeout(r, 160));
        return left;
      };
      await mount("甲乙", 2);
      ref.current!.insertLines(["丙"]);
      await frame();
      const before = ref.current!.text();
      const at = before.indexOf("丙") + 1;
      select(box(), at, at);
      const node = window.getSelection()!.anchorNode as Text;
      check(`${name} · 拼字中 ⌘Z：光标拿走，让输入法收尾`, await compose(() => node.insertData(window.getSelection()!.anchorOffset, "wo")), 0);
      check(`${name} · 拼字中 ⌘Z：只去掉拼着的字`, [ref.current!.text(), serialize(box()), selectionIn(box())?.[0]], [before, before, at]);
      undo();
      await frame();
      check(`${name} · 拼字中 ⌘Z：再按才撤正文`, ref.current!.text(), "甲乙");
      // over a selection: the selected words come back, selected
      await mount("甲乙丙丁", 0);
      select(box(), 1, 3);
      await compose(() => {
        const over = window.getSelection()!.getRangeAt(0);
        over.deleteContents();
        over.insertNode(document.createTextNode("wo"));
      });
      check(`${name} · 拼字中 ⌘Z：选中的字还回来、还选着`, [ref.current!.text(), serialize(box()), ...(selectionIn(box()) ?? [])], ["甲乙丙丁", "甲乙丙丁", 1, 3]);
      // ⌘A as the system's menu does it (WebKit gives up, a caret at the end, with a drawn bit at the box's very start or end)
      for (const [what, text] of [["图标开头", ":pm-star: 字\n第二行"], ["图标结尾", "字\n字 :pm-star:"], ["只有图标", ":pm-star:"], ["只有字", "第一行\n第二行"]]) {
        await mount(text, 0);
        box().focus();
        document.execCommand("selectAll");
        await frame();
        const got = selectionIn(box());
        check(`${name} · 全选（⌘A）· ${what} · 选上了`, !!got && got[0] < got[1] && picksAll(box()), true);
        const dt = new DataTransfer();
        box().dispatchEvent(new ClipboardEvent("copy", { clipboardData: dt, bubbles: true, cancelable: true }));
        // (Safari's made-up clipboard events carry no clipboardData of ours: only checked where they do)
        if (dt.getData("text/plain")) check(`${name} · 全选（⌘A）· ${what} · 复制的是全文`, dt.getData("text/plain"), text);
        document.execCommand("delete");
        await frame();
        check(`${name} · 全选（⌘A）· ${what} · 删除后是空的`, ref.current!.text(), "");
        undo();
        await frame();
        check(`${name} · 全选（⌘A）· ${what} · ⌘Z 回来`, ref.current!.text(), text);
      }
    }
  } finally {
    root.unmount();
    host.remove();
  }
}

// ---------- what a key writes (edits.ts) ----------

/** `«…»` the selection, `|` the caret. */
function selIn(t: string): [string, [number, number]] {
  const at = t.indexOf("|");
  if (at >= 0) return [t.replace("|", ""), [at, at]];
  const a = t.indexOf("«");
  return [t.replace(/[«»]/g, ""), [a, t.indexOf("»") - 1]];
}
const selOut = (t: string, [a, b]: [number, number]) => (a === b ? `${t.slice(0, a)}|${t.slice(a)}` : `${t.slice(0, a)}«${t.slice(a, b)}»${t.slice(b)}`);

/** [what, mark, from, to]; run with both flavors. */
const MARKING: [string, string, string, string][] = [
  ["选中加上", "**", "写«粗体»字", "写**«粗体»**字"],
  ["再按取消", "**", "写**«粗体»**字", "写«粗体»字"],
  ["连记号一起选也取消", "**", "写«**粗体**»字", "写«粗体»字"],
  ["两头的空格不算", "**", "写« 粗 »字", "写 **«粗»** 字"],
  ["跨行：每行各一对，不碰列表记号", "**", "«- 一\n- 二\n\n三»", "- **«一**\n- **二**\n\n**三»**"],
  ["跨行取消", "**", "«- **一**\n- **二**»", "- «一\n- 二»"],
  ["只取消中间几个字", "**", "**甲«乙»丙**", "**甲**«乙»**丙**"],
  ["挨着的并成一对", "**", "**甲**«乙»", "**甲«乙»**"],
  ["里面有一截已经是", "**", "«甲**乙**丙»", "**«甲乙丙»**"],
  ["光标处开一对", "**", "字 |", "字 **|**"],
  ["空的一对再按去掉", "**", "字 **|**", "字 |"],
  ["在末尾：走出去", "**", "**粗|**", "**粗**|"],
  ["在开头：走出去", "**", "**|粗**", "|**粗**"],
  ["在中间：分成两段", "**", "**粗|体**", "**粗**|**体**"],
  ["只选了空格不动", "**", "甲« »乙", "甲« »乙"],
];
/** What is inside others' marks, words of Latin letters. */
const INSIDE: Record<string, [string, string, string, string][]> = {
  念念不忘: [
    ["取消一截：里面的记号整个在外面切开", "**", "**==«a»== b**", "==«a»== **b**"],
    ["取消中间一截", "**", "**a ==«b»== c**", "**a** ==«b»== **c**"],
    ["词中间不能断的：光标处不动", "==", "==he|llo==", "==he|llo=="],
    ["词中间不能断的：选一截不动", "==", "==«he»llo==", "==«he»llo=="],
    ["词中间不能起的不动", "==", "he«ll»o", "he«ll»o"],
    ["选到里面一半，把它包进来", "**", "==«a== b»", "**==«a== b»**"],
  ],
  写提示词: [
    ["取消一截：里面的记号整个在外面切开", "**", "**_«a»_ b**", "_«a»_ **b**"],
    ["取消中间一截", "**", "**a _«b»_ c**", "**a** _«b»_ **c**"],
    ["取消的是行内代码", "**", "**`«a»` b**", "`«a»` **b**"],
    ["从粗体中间选到外面：里外各一对", "~~", "**乙 «two** 丙 three» 戊", "**乙 ~~«two~~** ~~丙 three»~~ 戊"],
    ["从外面选到粗体中间", "*", "甲 «one **乙» two**", "甲 *«one* ***乙»* two**"],
    ["只取消里面的一半，不动", "**", "**_«a»b_ c**", "**_«a»b_ c**"],
    ["斜体再加粗", "**", "*«hello»*", "_**«hello»**_"],
    ["斜体再加粗，再取消", "**", "_**«hello»**_", "_«hello»_"],
    ["粗体加斜体，再取消粗体", "**", "**_«hello»_**", "_«hello»_"],
    ["词中间的斜体再加粗", "**", "he*«ll»*o", "he**_«ll»_**o"],
    ["词中间的粗斜体取消粗体", "**", "he**_«ll»_**o", "he*«ll»*o"],
    ["行内代码整个加粗", "**", "`«a»`", "**`«a»`**"],
    ["词中间不能断的：光标处不动", "*", "*he|llo*", "*he|llo*"],
    ["行内代码中间不动", "`", "`he|llo`", "`he|llo`"],
  ],
};
const MARKING_OF: Record<string, [string, string, string, string][]> = {
  念念不忘: [["套在别的里面", "==", "**«甲»**", "**==«甲»==**"], ["取消外面那层", "**", "**==«甲»==**", "==«甲»=="]],
  写提示词: [["粗体里加斜体", "*", "**«粗»**", "**_«粗»_**"], ["标题记号不进去", "**", "«## 题目»", "## **«题目»**"], ["行内代码里不动", "**", "a `«co» de` b", "a `«co» de` b"]],
};
const BACK: [string, string, string | null][] = [
  ["列表项开头：去掉记号、留着缩进", "- 甲\n  - |乙", "- 甲\n  |乙"],
  ["空的一项：整行清空", "- 甲\n  - |", "- 甲\n|"],
  ["空的一对记号", "字**|**", "字|"],
  ["字里：删一个字", "甲乙|", null],
  ["一对记号后面：删一个字", "**甲**|", null],
];
const BACK_OF: Record<string, typeof BACK> = {
  念念不忘: [["别的记号里空的一对", "**hello ==|==**", "**hello |**"]],
  写提示词: [["别的记号里空的一对", "**hello `|`**", "**hello |**"], ["空的一对 _", "**_|_hello**", "**|hello**"], ["名字中间的 _ 不算", "a_|_b", null]],
};
const INDENT: [string, boolean, string, string | null][] = [
  ["选中的几项一起进", false, "- 甲\n- «乙\n- 丙»", "- 甲\n  - «乙\n  - 丙»"],
  ["一起退", true, "- 甲\n  - «乙\n    - 丙»", "- 甲\n- «乙\n  - 丙»"],
  ["缩进一格也退得掉", true, " - 甲|", "- 甲|"],
  ["选到下一行开头，下一行不动", false, "«- 甲\n»- 乙", "  «- 甲\n»- 乙"],
  ["没有列表项", false, "甲|", null],
];
/** [what, from, to (`^` where it is dropped), moved, copied with ⌥]; null: nothing happens. */
const DRAGGING: [string, string, string | null, string | null][] = [
  ["往后", "甲«乙丙»丁^", "甲丁«乙丙»", "甲乙丙丁«乙丙»"],
  ["往前", "^甲«乙丙»丁", "«乙丙»甲丁", "«乙丙»甲乙丙丁"],
  ["落在自己中间", "甲«乙^丙»丁", null, null],
  ["落在自己边上", "甲«乙丙^»丁", null, "甲乙丙«乙丙»丁"],
  ["半截粗体：带着记号走", "**乙«丙** 丁»\n尾^", "**乙\n尾«**丙** 丁»", "**乙丙** 丁\n尾«**丙** 丁»"],
  ["到粗体中间为止", "«甲 **乙»丙**^", "丙**«甲 **乙**»", "甲 **乙丙**«甲 **乙**»"],
  ["同一段粗体里：只有字", "**甲«乙»丙**^", "**甲丙**«乙»", "**甲乙丙**«乙»"],
  ["整行", "«- 甲\n»- 乙\n^", "- 乙\n«- 甲\n»", "- 甲\n- 乙\n«- 甲\n»"],
];
const DRAGGING_OF: Record<string, typeof DRAGGING> = {
  写提示词: [
    ["半截链接：带着地址走", "«甲 [乙»丙](https://a.b)^", "丙](https://a.b)«甲 [乙](https://a.b)»", null],
    ["代码块里的记号是字", "```\n**a«b** c»\n```\n^", "```\n**a\n```\n«b** c»", null],
  ],
};
/** [what, from, the address pasted, to]; null: pasted as any text. */
const LINKING: [string, string, string, string | null][] = [
  ["选中的字变成链接", "看«这里»吧", "https://a.com/x", "看[这里](https://a.com/x)|吧"],
  ["前后的空格和换行不算", "看« 这里 »吧", " https://a.com/x\n", "看 [这里](https://a.com/x)| 吧"],
  ["地址里的括号换写法", "«字»", "https://a.com/a_(b)", "[字](https://a.com/a_%28b%29)|"],
  ["粗体里", "**«字»**", "https://a.com", "**[字](https://a.com)|**"],
  ["连记号一起", "«**字**»", "https://a.com", "[**字**](https://a.com)|"],
  ["选中的就是网址", "«https://b.com»", "https://a.com", null],
  ["跨行", "«甲\n乙»", "https://a.com", null],
  ["代码块里", "```\n«甲»\n```", "https://a.com", null],
  ["行内代码里", "`a «b» c`", "https://a.com", null],
  ["已经是链接的字", "[a «b»](https://b.com)", "https://a.com", null],
  ["字里有方括号", "«a]b»", "https://a.com", null],
  ["不只是网址", "«甲»", "看 https://a.com", null],
  ["不是网址", "«甲»", "ftp://a.com", null],
  ["只选了空格", "甲« »乙", "https://a.com", null],
];

function editUnits(check: Check) {
  for (const [name, flavor] of LIST_FLAVORS) {
    const head = (l: string) => flavor.linePrefix!.exec(l)?.[0].length ?? 0;
    const marks = (flavor.formats ?? []).flatMap((x) => (x !== "-" && "wrap" in x ? [x.wrap] : []));
    const put = (t: string, act: (text: string, sel: [number, number]) => ReturnType<typeof markEdit>) => {
      const [text, sel] = selIn(t);
      const e = act(text, sel);
      return e ? selOut(text.slice(0, e.from) + e.text + text.slice(e.to), e.sel) : null;
    };
    for (const [what, mark, from, to] of [...MARKING, ...(MARKING_OF[name] ?? []), ...INSIDE[name]]) check(`${name} · ${mark} ${what}`, put(from, (t, sel) => markEdit(t, sel, mark, flavor.pairs, marks, head)) ?? from, to);
    for (const [what, from, to] of [...BACK, ...BACK_OF[name]]) check(`${name} · ⌫ ${what}`, put(from, (t, [at]) => backEdit(t, at, flavor.line!, head, flavor.pairs, marks)), to);
    for (const [what, out, from, to] of INDENT) check(`${name} · Tab ${what}`, put(from, (t, sel) => indentEdit(t, sel, out, (l) => { const x = flavor.line!(l); return x?.kind === "list" ? x.indent : null; })), to);
    for (const [what, from, moved, copied] of [...DRAGGING, ...(DRAGGING_OF[name] ?? [])])
      for (const [copy, to] of [[false, moved], [true, copied]] as const) {
        if (DRAGGING_OF[name]?.some((x) => x[0] === what) && copy) continue;
        const at = from.replace(/[«»]/g, "").indexOf("^");
        check(`${name} · 拖动${copy ? "（⌥）" : ""} ${what}`, put(from.replace("^", ""), (t, sel) => dropEdit(t, sel, at, carried(t, sel, flavor.pairs, marks, flavor.code), copy)), to);
      }
    if (name === "念念不忘") check(`${name} · 没有链接的写法：网址照常粘`, !flavor.link, true);
    else for (const [what, from, url, to] of LINKING) check(`${name} · 网址粘在字上 ${what}`, put(from, (t, sel) => flavor.link!(t, sel, url)), to);
  }
}

// ---------- how the box feels (LiveText) ----------

async function handLive(check: Check) {
  const host = document.createElement("div");
  host.style.cssText = "position:fixed;left:0;top:0;width:480px;z-index:99999;background:var(--background)";
  document.body.appendChild(host);
  const root = createRoot(host);
  const ref = createRef<LiveTextHandle>();
  const frame = (ms = 40) => new Promise((r) => setTimeout(r, ms)); // (WebKit tells of a moved selection a little later)
  const box = () => host.querySelector<HTMLElement>("[contenteditable]")!;
  const key = (k: string, mods: { shiftKey?: boolean; metaKey?: boolean } = {}) => box().dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...mods }));
  const listed = () => !!document.querySelector("[role=listbox]");
  const suggest = {
    label: "tags",
    at: (text: string, caret: number) => {
      const m = /#([^\s#]*)$/.exec(text.slice(0, caret));
      return m ? { start: caret - m[0].length, query: m[1] } : null;
    },
    items: (q: string) => ["旅行", "旅馆"].filter((x) => x.includes(q)),
    insert: (item: string) => `#${item} `,
  };
  let n = 0;
  try {
    for (const [name, flavor] of LIST_FLAVORS) {
      const mount = async (text: string, at: number, more: object = {}) => {
        flushSync(() => root.render(createElement("div", { key: n++, style: { maxHeight: 200, overflowY: "auto" } }, createElement(LiveText, { ref, value: text, onChange: () => {}, flavor, suggest, label: "edlab-hand", ...more }))));
        ref.current!.select(at);
        await frame();
      };
      const state = () => selOut(ref.current!.text(), selectionIn(box()) ?? [-1, -1]);
      // the browser's own ⌘→ / ⌘← stops inside marks that don't show
      const walk = async (k: string, to: number) => {
        key(k, { metaKey: true });
        select(box(), to, to);
        await frame();
        return state();
      };
      await mount("**头** 中 **尾**\n下", 6);
      check(`${name} · ⌘→ 到行尾：在记号外面`, await walk("ArrowRight", 11), "**头** 中 **尾**|\n下");
      check(`${name} · ⌘← 到行首：在记号外面`, await walk("ArrowLeft", 2), "|**头** 中 **尾**\n下");
      select(box(), 6, 6);
      await frame();
      select(box(), 2, 11);
      await frame();
      check(`${name} · 选到收起的记号跟前：一起选上`, state(), "«**头** 中 **尾**»\n下");
      // behind an icon with no words after it: something of no width there, and one place only
      await mount("甲:pm-star::pm-star:\n乙", 10);
      check(`${name} · 图标后面有放光标的地方`, box().querySelectorAll(".md-ico + [data-pv]").length, 2);
      const line = box().firstElementChild!;
      const icon = [...line.childNodes].findIndex((c) => (c as Element).classList?.contains("md-ico"));
      window.getSelection()!.collapse(line, icon + 2);
      await frame();
      check(`${name} · 图标后面只停一处`, [state(), window.getSelection()!.anchorOffset], ["甲:pm-star:|:pm-star:\n乙", icon + 1]);
      // the list is for what is typed
      await mount("看 #旅 字", 3);
      ref.current!.select(4);
      await frame();
      check(`${name} · 光标走过标签不出候选`, listed(), false);
      ref.current!.edit(4, 4, "馆", [5, 5]);
      await frame();
      check(`${name} · 在标签里写就出`, listed(), true);
      key("Escape");
      await frame();
      ref.current!.edit(4, 5, "", [4, 4]);
      await frame();
      check(`${name} · Esc 后这个词不再出`, listed(), false);
      ref.current!.edit(4, 4, " #", [6, 6]);
      await frame();
      check(`${name} · Esc 后另一个词照样出`, listed(), true);
      await mount("看 #x", 3);
      ref.current!.edit(3, 4, "旅", [4, 4]);
      await frame();
      const open = listed();
      select(box(), 4, 4);
      window.getSelection()!.setBaseAndExtent(...pointAt(box(), 4), ...pointAt(box(), 3));
      await frame();
      check(`${name} · 选上字候选就收起`, [open, listed()], [true, false]);
      await mount("看 #x 字", 3);
      ref.current!.edit(3, 4, "旅", [4, 4]);
      await frame();
      ref.current!.select(4, 6); // (the caret's place the same: ⇧→)
      await frame();
      check(`${name} · ⇧→ 候选就收起`, listed(), false);
      await mount("看 #x", 3);
      ref.current!.edit(3, 4, "旅", [4, 4]);
      await frame();
      box().blur();
      await frame();
      box().dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
      box().focus();
      select(box(), 4, 4);
      await frame();
      box().dispatchEvent(new PointerEvent("pointerup", { bubbles: true }));
      await frame();
      check(`${name} · 离开再点回来不出候选`, listed(), false);
      // a value from outside while an input method is at work, or its words not read yet
      const compose = (word: string, end = true) => {
        box().dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
        const at = window.getSelection()!.getRangeAt(0);
        const typed = document.createTextNode(word);
        at.insertNode(typed);
        window.getSelection()!.collapse(typed, word.length);
        box().dispatchEvent(new InputEvent("input", { inputType: "insertCompositionText", data: word, bubbles: true }));
        if (end) box().dispatchEvent(new CompositionEvent("compositionend", { data: word, bubbles: true }));
      };
      const told: string[] = [];
      const given = async (value: string, key: string) => {
        flushSync(() => root.render(createElement(LiveText, { key, ref, value, onChange: (v: string) => void told.push(v), flavor, label: "edlab-given" })));
      };
      await given("旧的", `given${name}`);
      ref.current!.select(2);
      await frame();
      compose("字");
      await given("新的", `given${name}`);
      await frame(200);
      check(`${name} · 刚拼完，外面换了内容：旧的不写回来`, [ref.current!.text(), serialize(box()), told], ["新的", "新的", []]);
      ref.current!.select(2);
      await frame();
      compose("字", false);
      await given("换了", `given${name}`);
      check(`${name} · 正在拼，外面换了内容：框里先不动`, serialize(box()), "新的字");
      box().dispatchEvent(new CompositionEvent("compositionend", { data: "字", bubbles: true }));
      await frame(200);
      check(`${name} · 拼完写进新的内容`, [ref.current!.text(), serialize(box())], ["换了字", "换了字"]);
      // composed, a key and a letter at once, composing again: nothing lost
      await mount("", 0);
      compose("你");
      key("ArrowRight");
      const here = window.getSelection()!.getRangeAt(0);
      const letter = document.createTextNode("a");
      here.insertNode(letter);
      window.getSelection()!.collapse(letter, 1);
      box().dispatchEvent(new InputEvent("input", { inputType: "insertText", data: "a", bubbles: true }));
      compose("好");
      await frame(200);
      check(`${name} · 拼完马上打字又拼：一个不丢`, [ref.current!.text(), serialize(box())], ["你a好", "你a好"]);
      // ⌘A and at once a key
      for (const [what, act, want] of [
        ["⌫", () => box().dispatchEvent(new InputEvent("beforeinput", { inputType: "deleteContentBackward", bubbles: true, cancelable: true })), ""],
        ["打字", () => box().dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: "字", bubbles: true, cancelable: true })), "字"],
        ["回车", () => key("Enter"), "\n"],
      ] as [string, () => void, string][]) {
        await mount(":pm-star: 中 **尾**", 0);
        document.execCommand("selectAll");
        act();
        await frame();
        check(`${name} · 头尾是图标和收起的记号，⌘A 后马上${what}`, ref.current!.text(), want);
      }
      // in a code fence `- ` is two letters
      if (flavor.code) {
        await mount("```\n- a\n```", 7);
        key("Enter");
        await frame();
        check(`${name} · 代码块里回车不续列表`, state(), "```\n- a\n|\n```");
        await mount("```\n- a\n```", 7);
        key("Tab");
        await frame();
        check(`${name} · 代码块里 Tab 不缩进列表`, ref.current!.text(), "```\n- a\n```");
        check(`${name} · 代码块的头尾两行都算在里面`, [0, 3, 4, 8, 11, 12].map((at) => flavor.code!("```\n- a\n```\n字", at)), [true, true, true, true, true, false]);
      }
      // the placeholder makes way for what is being composed
      await mount("", 0, { placeholder: "占位" });
      const hint = () => [...host.querySelectorAll<HTMLElement>("div")].find((d) => d.textContent === "占位" && !d.children.length)?.style.visibility;
      box().dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
      check(`${name} · 拼字时占位字让开`, hint(), "hidden");
      box().dispatchEvent(new CompositionEvent("compositionend", { data: "", bubbles: true }));
      await new Promise((r) => setTimeout(r, 160));
      check(`${name} · 没拼成占位字回来`, hint(), "");
      // ↩ at the bottom, ⌘Z far away: the caret in view
      const long = Array.from({ length: 40 }, (_, i) => `第 ${i} 行`).join("\n");
      const seen = () => {
        const [node, o] = pointAt(box(), selectionIn(box())![0]);
        const l = (node.nodeType === Node.TEXT_NODE ? node.parentElement! : (node.childNodes[o] as Element) ?? node) as HTMLElement;
        const own = (l.closest("[contenteditable] > div") ?? l).getBoundingClientRect();
        const b = box().parentElement!.closest<HTMLElement>("[style*='max-height']")!.getBoundingClientRect();
        return own.top >= b.top - 1 && own.bottom <= b.bottom + 8;
      };
      await mount(long, long.length);
      check(`${name} · 放到末尾看得见`, seen(), true);
      for (let i = 0; i < 3; i++) key("Enter");
      await frame();
      check(`${name} · 末尾连着回车看得见`, seen(), true);
      ref.current!.select(0);
      await frame();
      key("z", { metaKey: true });
      await frame();
      check(`${name} · 撤销后看得见`, seen(), true);
      // the first line blank: a heading goes in it, nothing doubled
      await mount("\n字", 0);
      ref.current!.applyFormat({ label: "", line: "- " });
      await frame();
      check(`${name} · 开头的空行变成列表项`, state(), "- |\n字");
      // back where it was left
      await mount("第一行\n第二行", 5);
      box().blur();
      window.getSelection()!.removeAllRanges();
      ref.current!.focus();
      await frame();
      check(`${name} · 离开再回来停在原处`, state(), "第一行\n第|二行");
      // ↩ before an item's marker: a blank line above, no second item
      await mount("- 甲\n- 乙", 4);
      key("Enter");
      await frame();
      check(`${name} · 记号前面回车`, state(), "- 甲\n\n|- 乙");
      // over what is picked, what doesn't show at its ends too: one step
      const over = async (what: string, text: string, sel: [number, number] | null, inputType: string, data: string | null, want: string) => {
        await mount(text, 0);
        if (sel) ref.current!.select(...sel);
        else window.getSelection()!.selectAllChildren(box());
        await frame();
        const e = new InputEvent("beforeinput", { inputType, data, bubbles: true, cancelable: true });
        box().dispatchEvent(e);
        await frame();
        check(`${name} · ${what}`, [state(), e.defaultPrevented], [want, true]);
        key("z", { metaKey: true });
        check(`${name} · ${what} · ⌘Z 一步`, ref.current!.text(), text);
      };
      await over("打字盖掉选中的", "甲 **乙丙** 丁", [2, 8], "insertText", "字", "甲 字| 丁");
      await over("打字盖掉几行", "甲**乙**\n丙\n丁", [1, 9], "insertText", "字", "甲字|丁");
      await over("⌘A 后打字", "**头** 中 **尾**\n:pm-star:", null, "insertText", "字", "字|");
      await over("⌘A 后删除", "**头** 中 **尾**\n:pm-star:", null, "deleteContentBackward", null, "|");
      // dragged: within the box a move, ⌥ a copy; from elsewhere a copy
      const spot = (at: number) => {
        const b = placeRect(box(), at);
        return { clientX: b.left, clientY: (b.top + b.bottom) / 2 };
      };
      const drag = (type: string, at: number, more: object = {}) => {
        const e = new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: new DataTransfer(), ...spot(at), ...more });
        (box().firstElementChild ?? box()).dispatchEvent(e);
        return e;
      };
      const bar = () => [...box().parentElement!.children].some((c) => c !== box() && c.getAttribute("style")?.includes("height") && getComputedStyle(c).display !== "none");
      const dragged = async (what: string, from: string, to: number, more: object, want: string, undone?: string) => {
        const [text, sel] = selIn(from);
        await mount(text, 0);
        ref.current!.select(...sel);
        await frame();
        drag("dragstart", sel[0]);
        const over = drag("dragover", to, more);
        const shown = bar();
        const drop = drag("drop", to, more);
        await frame();
        check(`${name} · ${what}`, [state(), over.defaultPrevented, shown, drop.defaultPrevented, bar()], [want, true, true, true, false]);
        key("z", { metaKey: true });
        await frame();
        check(`${name} · ${what} · ⌘Z 一步`, state(), undone ?? from);
      };
      await dragged("拖动选中的字", "甲«乙丙»丁\n戊", 6, {}, "甲丁\n戊«乙丙»");
      await dragged("按 ⌥ 拖是复制", "甲«乙丙»丁\n戊", 6, { altKey: true }, "甲乙丙丁\n戊«乙丙»");
      await dragged("拖走一项，编号跟着", "«1. 甲\n»2. 乙\n3. 丙\n尾", 15, {}, "2. 乙\n3. 丙\n«4. 甲\n»尾");
      await dragged("拖到行尾收起的记号外面", "«甲»乙\n**丙**", 6, {}, "乙\n**丙**«甲»");
      await mount("甲乙", 0);
      ref.current!.select(0, 2);
      await frame();
      drag("dragstart", 0);
      drag("drop", 1);
      await frame();
      check(`${name} · 拖到自己里面：什么都不变`, state(), "«甲乙»");
      await mount("甲乙\n丙", 0);
      const other = new DataTransfer();
      other.setData("text/plain", "外\r\n来");
      drag("dragover", 1, { dataTransfer: other });
      drag("drop", 1, { dataTransfer: other });
      await frame();
      check(`${name} · 别处拖来的：写在落下的地方`, state(), other.types.includes("text/plain") && other.getData("text/plain") ? "甲外\n来|乙\n丙" : state());
      // (an attachment is taken elsewhere)
      await mount("甲", 1);
      const file = new DataTransfer();
      file.items.add(new File(["x"], "a.txt"));
      drag("dragover", 0, { dataTransfer: file });
      drag("drop", 0, { dataTransfer: file });
      check(`${name} · 拖来的文件不归它管`, [state(), bar()], ["甲|", false]);
      if (flavor.link) {
        await mount("看这里吧", 0);
        ref.current!.select(1, 3);
        await frame();
        box().dispatchEvent(new InputEvent("beforeinput", { inputType: "insertFromPaste", data: "https://a.com/x", bubbles: true, cancelable: true }));
        await frame();
        check(`${name} · 网址粘在字上`, state(), "看[这里](https://a.com/x)|吧");
        key("z", { metaKey: true });
        await frame();
        check(`${name} · 网址粘在字上 · ⌘Z 一步`, state(), "看«这里»吧");
      }
    }
    // the empty room under the words of a prompt's box
    flushSync(() => root.render(createElement(MdField, { key: "field", value: "一\n二", onChange: () => {}, label: "edlab-field", rows: 8 })));
    const room = box().closest<HTMLElement>(".overflow-y-auto")!;
    const press = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    room.dispatchEvent(press);
    await frame();
    check("写提示词的框 · 点字下面的空处：光标在末尾", [document.activeElement === box(), selectionIn(box()), press.defaultPrevented], [true, [3, 3], true]);
  } finally {
    root.unmount();
    host.remove();
  }
}

// ---------- 念念不忘: a note edited where it was double-clicked, quoted ----------

async function notesLive(check: Check) {
  const host = document.createElement("div");
  host.style.cssText = "position:fixed;left:0;top:0;width:420px;height:700px;z-index:99999;background:var(--background)";
  document.body.appendChild(host);
  let root = createRoot(host);
  const frame = (ms = 40) => new Promise((r) => setTimeout(r, ms));
  try {
    // every letter drawn, clicked on its left half: that letter's place in the text
    const text = "甲 **粗的** ==亮== ++线++ **==又粗又亮==** #标签/子 https://example.com/x 完\n\n- 列表 **项** 尾\n  - 里面一层，写得长一点，长到这一行放不下，折到下一行去\n12. 编号\n  缩进 :pm-star: 图标\n**一行都粗**";
    flushSync(() => root.render(createElement(QueryClientProvider, { client: new QueryClient() }, createElement(NoteBody, { id: 0, content: text }))));
    await frame();
    const body = host.querySelector<HTMLElement>("[data-note-body]")!;
    const lines = [...body.querySelectorAll<HTMLElement>(".lv-ln")];
    const wrong: string[] = [];
    let seen = 0;
    for (const piece of body.querySelectorAll<HTMLElement>("[data-at]:not([data-to])")) {
      const w = document.createTreeWalker(piece, NodeFilter.SHOW_TEXT);
      for (let t = w.nextNode() as Text | null; t; t = w.nextNode() as Text | null)
        for (let i = 0; i < t.data.length; i++) {
          const r = document.createRange();
          r.setStart(t, i);
          r.setEnd(t, i + 1);
          const b = r.getClientRects()[0];
          if (!b?.width || !t.data[i].trim()) continue;
          seen++;
          const at = placeIn(body, text, b.left + b.width * 0.25, (b.top + b.bottom) / 2);
          const want = Number(piece.dataset.at) + i;
          if (at !== want || text[want] !== t.data[i]) wrong.push(`${t.data[i]}：${at}，应该是 ${want}`);
        }
    }
    check("双击的字在原文里的位置，个个对", [seen > 40, wrong], [true, []]);
    const starts = lineStartsOf(text);
    const end = (i: number) => starts[i] + text.split("\n")[i].length;
    check("一行字的右边：那一行的末尾，在记号外面", lines.map((l, i) => placeIn(body, text, 419, l.getBoundingClientRect().bottom - 6) === end(i)), lines.map(() => true));
    const icon = body.querySelector<HTMLElement>("[data-to] svg")!.closest<HTMLElement>("[data-to]")!;
    const ib = icon.getBoundingClientRect();
    check("图标的左半、右半：它前面、后面", [0.2, 0.8].map((k) => placeIn(body, text, ib.left + ib.width * k, (ib.top + ib.bottom) / 2)), [Number(icon.dataset.at), Number(icon.dataset.to)]);
    check("字的外面：没有位置", placeIn(body, text, 100, body.getBoundingClientRect().bottom + 40), null);
    root.unmount();

    // the page itself, with the made-up notes
    root = createRoot(host);
    host.style.width = "900px";
    flushSync(() => root.render(createElement(QueryClientProvider, { client: new QueryClient() }, createElement(ToastProvider, null, createElement(MemoryRouter, null, createElement(TabsProvider, null, createElement(NotesPage)))))));
    for (let i = 0; i < 50 && !host.querySelector("article [data-note-body]"); i++) await frame();
    const cards = () => [...host.querySelectorAll<HTMLElement>("article")];
    const twice = async (card: HTMLElement, on: Element, x: number, y: number) => {
      // (a double-click has picked the word by then)
      const s = window.getSelection()!;
      s.selectAllChildren(on);
      on.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, clientX: x, clientY: y }));
      await frame(80);
      const el = card.querySelector<HTMLElement>("[contenteditable]");
      const got = el && document.activeElement === el ? [selectionIn(el), serialize(el)] : null;
      card.querySelector("[contenteditable]")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
      await frame(80);
      return got as [[number, number], string] | null;
    };
    const card = cards()[1];
    const last = [...card.querySelectorAll<HTMLElement>("[data-at]:not([data-to])")].pop()!;
    const t = document.createTreeWalker(last, NodeFilter.SHOW_TEXT).nextNode() as Text;
    const r = document.createRange();
    r.setStart(t, 2);
    r.setEnd(t, 3);
    const b = r.getBoundingClientRect();
    const [ch, want] = [t.data[2], Number(last.dataset.at) + 2];
    const hit = await twice(card, last, b.left + 2, (b.top + b.bottom) / 2);
    check("双击一个字：光标在它前面，什么也没选着", [hit?.[0], hit?.[1][want]], [[want, want], ch]);
    const time = await twice(card, card.querySelector("time")!, 0, 0);
    check("双击没有字的地方：光标在末尾", time?.[0], time && [time[1].length, time[1].length]);
    // 引用: in the box for a new note, at the end of what is there
    const wrote = host.querySelector<HTMLElement>("[contenteditable]")!;
    wrote.closest("section")!.scrollTop = 300;
    window.getSelection()!.removeAllRanges();
    card.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 300, clientY: 300 }));
    await frame(80);
    const row = [...document.querySelectorAll<HTMLElement>("button, [role=menuitem]")].find((x) => x.textContent?.trim() === "引用");
    row?.click();
    for (let i = 0; i < 40 && wrote.closest("section")!.scrollTop; i++) await frame();
    const len = serialize(wrote).length;
    check("引用一条：光标进写新笔记的框，框在视野里", [!!row, document.activeElement === wrote, selectionIn(wrote), wrote.closest("section")!.scrollTop], [true, true, [len, len], 0]);
  } finally {
    root.unmount();
    host.remove();
  }
}

// ---------- 柚子's question box (Composer.tsx), the caret's color ----------

async function askLive(check: Check) {
  const host = document.createElement("div");
  host.style.cssText = "position:fixed;left:0;top:0;width:480px;z-index:99999;background:var(--background)";
  document.body.appendChild(host);
  const root = createRoot(host);
  const qc = new QueryClient();
  const frame = () => new Promise((r) => setTimeout(r, 30));
  const area = () => host.querySelector("textarea")!;
  const mirror = () => host.querySelector<HTMLElement>(".pm-composer [aria-hidden].absolute");
  const type = (v: string) => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(area(), v);
    area().setSelectionRange(v.length, v.length);
    area().dispatchEvent(new Event("input", { bubbles: true }));
  };
  const templates = [{ id: 1, title: "润色", body: "润色：{{内容}}", category: "", pinned: true, lastUsedAt: null }] as unknown as Template[];
  let answer: (ok: boolean) => void = () => {};
  const show = async (key: string, more: object = {}) => {
    flushSync(() => root.render(createElement(QueryClientProvider, { client: qc }, createElement(Composer, { draftKey: `edlab:${key}`, busy: false, last: "", templates, onManageTemplates: () => {}, onSend: () => new Promise<boolean>((r) => (answer = r)), onStop: () => {}, ...more }))));
    await frame();
  };
  const up = async (more: object = {}) => {
    const e = new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true, cancelable: true, ...more });
    area().dispatchEvent(e);
    await frame();
    return [area().value, area().selectionStart, e.defaultPrevented];
  };
  try {
    // ↑ in an empty box: the question asked last
    await show("up", { last: "上一个\n问题 {{甲}}" });
    area().focus();
    check("空着按 ↑：上一个问题回来，光标在末尾", await up(), ["上一个\n问题 {{甲}}", 12, true]);
    check("再按 ↑ 是普通的方向键", (await up())[2], false);
    document.execCommand("undo");
    await frame();
    check("⌘Z 收回去", area().value, "");
    for (const [what, more] of [["拼字中", { isComposing: true }], ["带 ⇧", { shiftKey: true }], ["带 ⌘", { metaKey: true }]] as const) check(`${what}按 ↑ 不动`, await up(more), ["", 0, false]);
    type("草稿");
    check("写着草稿按 ↑ 不盖掉", await up(), ["草稿", 2, false]);
    type("/");
    await frame();
    check("「/」菜单开着按 ↑ 归菜单", (await up())[0], "/");
    type("");
    await show("up", { last: "问过", allowEmpty: true });
    check("带着附件按 ↑ 不动", await up(), ["", 0, false]);
    await show("up", { last: "" });
    check("没问过按 ↑ 不动", await up(), ["", 0, false]);
    await show("a");
    area().focus();
    type(`{{甲}} ${"很长的一段话".repeat(80)}`);
    await frame();
    const words = () => mirror()!.clientWidth - parseFloat(getComputedStyle(mirror()!).paddingRight);
    check("有滚动条：底色和字一样宽", [words(), mirror()!.scrollHeight], [area().clientWidth, area().scrollHeight]);
    type(`{{甲}} ${"一段话".repeat(12)}`);
    const wide = area().offsetHeight;
    host.style.width = "240px";
    await frame();
    await frame();
    check("变窄了：高度跟着变、不出滚动条", [area().offsetHeight > wide, area().scrollHeight <= area().offsetHeight], [true, true]);
    host.style.width = "480px";
    await frame();
    type("/");
    await frame();
    const tab = new KeyboardEvent("keydown", { key: "Tab", bubbles: true, cancelable: true });
    area().dispatchEvent(tab);
    await frame();
    check("「/」菜单开着：Tab 选模板、不离开", [area().value, tab.defaultPrevented], ["润色：{{内容}}", true]);
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    host.querySelector<HTMLElement>('button[aria-label="发送"]')!.dispatchEvent(down);
    check("点发送：光标留在框里", down.defaultPrevented, true);
    type("问甲");
    await frame();
    host.querySelector<HTMLElement>('button[aria-label="发送"]')!.click();
    await frame();
    await show("b");
    answer(false);
    await frame();
    const there = area().value;
    await show("a");
    check("没发出去：文字回到它的对话，不进别的", [there, area().value], ["", "问甲"]);
    type("");
    await frame();
  } finally {
    root.unmount();
    host.remove();
  }
  // the caret: the pen's color wherever one writes, a note's own ink on its paper
  const box = document.createElement("div");
  box.innerHTML = '<input><textarea></textarea><div contenteditable></div><span class="pm-field"><input></span><i></i><div class="pm-note"><input><span class="pm-field"><input></span><div contenteditable></div><b></b></div>';
  box.querySelector("i")!.style.color = "var(--color-pen)";
  box.querySelector("b")!.style.color = "var(--color-on-sticky)";
  document.body.appendChild(box);
  const hues = (sel: string) => [...new Set([...box.querySelectorAll(sel)].map((e) => getComputedStyle(e).caretColor))];
  check("光标是笔的颜色", hues(":scope > input, :scope > textarea, :scope > [contenteditable], :scope > .pm-field input"), [getComputedStyle(box.querySelector("i")!).color]);
  check("便签上是便签的墨色", hues(".pm-note input, .pm-note [contenteditable]"), [getComputedStyle(box.querySelector("b")!).color]);
  box.remove();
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

    // 7. Paste, edit, insertLines, suggest pick break before and after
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
      ref.current!.edit(1, 1, "R", [1, 2]);
      ref.current!.select(2);
      typeChar("b");
      const seqR: string[] = [];
      for (let i = 0; i < 3; i++) {
        undo();
        seqR.push(ref.current!.text());
      }
      check("LiveText · 只插一段的 edit 前后切", seqR, ["aR", "a", ""]);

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

      // caretAware redraw + programmatic select restoration during typing does not falsely split
      await mount("");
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
        const next = c.flavor ? c.flavor.draw(text, pending, active, sel) : drawDoc(text, LOOK);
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
        if (!c.flavor) {
          count("table");
          for (const d of tableShape(el)) fail("table", label, d);
        }
      };
      const where = (l: number | null) => `${c.name} · 宽 ${w} · ${l === null ? "没在写" : `光标在第 ${l + 1} 行「${lines[l].slice(0, 16)}」`}`;
      show(null, null, where(null));
      count("style");
      for (const d of strangers(el, c.css)) fail("style", where(null), d);
      if (!c.flavor) {
        host.remove();
        continue;
      }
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
  await printed(tcheck);
  const scheck: Check = (what, got, want) => {
    count("source");
    if (JSON.stringify(got) !== JSON.stringify(want)) fail("source", what, `得到 ${JSON.stringify(got)}，应该是 ${JSON.stringify(want)}`);
  };
  sourceUnits(scheck);
  const bcheck: Check = (what, got, want) => {
    count("live");
    if (JSON.stringify(got) !== JSON.stringify(want)) fail("live", what, `得到 ${JSON.stringify(got)}，应该是 ${JSON.stringify(want)}`);
  };
  await boxLive(bcheck);
  const echeck: Check = (what, got, want) => {
    count("edit");
    if (JSON.stringify(got) !== JSON.stringify(want)) fail("edit", what, `得到 ${JSON.stringify(got)}，应该是 ${JSON.stringify(want)}`);
  };
  editUnits(echeck);
  const hcheck: Check = (what, got, want) => {
    count("hand");
    if (JSON.stringify(got) !== JSON.stringify(want)) fail("hand", what, `得到 ${JSON.stringify(got)}，应该是 ${JSON.stringify(want)}`);
  };
  await handLive(hcheck);
  const acheck: Check = (what, got, want) => {
    count("ask");
    if (JSON.stringify(got) !== JSON.stringify(want)) fail("ask", what, `得到 ${JSON.stringify(got)}，应该是 ${JSON.stringify(want)}`);
  };
  await askLive(acheck);
  const ncheck: Check = (what, got, want) => {
    count("notes");
    if (JSON.stringify(got) !== JSON.stringify(want)) fail("notes", what, `得到 ${JSON.stringify(got)}，应该是 ${JSON.stringify(want)}`);
  };
  await notesLive(ncheck);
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
