// 界面检查（docs/testing.md「界面检查」）：无头 Chrome 把 ?mock 的每一页和几个编辑面板走一遍，找
//   board        盖在纸上的整块实心底（白板）          plain        浏览器画的直线框（不是手画的）
//   frame-*      手画的边画在会滚、会裁的盒子里，或被外面裁掉   covers-frame 里面涂了底色的东西压在手画的边上
//   orphan       元素已经不是手画的了，画过的那层还留着（飘成黑块）   scroll-past-frame 会滚的盒子伸出了套着它的手画框（字从框底穿出去）
//   text-out / child-out  字、格子伸出框外                BLANK        整页白了
// 用 visual-atelier 的 playwright-core 和装好的 Chrome（那边 npm ci 过）；`pnpm dev` 开着时：
//   node scripts/ui-lint.mjs [地址=http://localhost:1420] [结果.json] [窗口=1440x900,1180x780] [配色=yellow] [明暗=light]
// ROUTES=/finance,/todo 只查这几页；SHOTS=<文件夹> 存编辑面板的截图。跑的时候别改仓库里的文件（页面会刷新）。
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { writeFileSync } from 'node:fs';
const require = createRequire(`${process.env.VA_DIR ?? `${import.meta.dirname}/../../visual-atelier`}/package.json`);
const { chromium } = require('playwright-core');

const base = process.argv[2] || 'http://localhost:1420';
const outFile = process.argv[3] || `${tmpdir()}/pomelo-ui-lint.json`;
const sizes = (process.argv[4] || '1440x900,1180x780').split(',').map((s) => s.split('x').map(Number));
const palette = process.argv[5] || 'yellow';
const theme = process.argv[6] || 'light';
const only = process.env.ROUTES ? process.env.ROUTES.split(',') : null;

const ROUTES = ['/', '/todo', '/books', '/films', '/games', '/drawing', '/packing', '/finance', '/finance/assets', '/finance/reports', '/finance/import', '/jobs', '/jobs/table', '/jobs/stats', '/notes', '/articles', '/articles/write', '/articles/settings', '/days', '/site', '/site/publish', '/site/works', '/site/now', '/site/about', '/site/career', '/site/assets', '/site/site', '/canvas', '/atlas', '/atlas/handbook', '/vault', '/bookmarks', '/youzi', '/youzi/chat', '/youzi/sides', '/youzi/schedules', '/youzi/kb', '/youzi/handbook', '/translate', '/translate/prompt', '/translate/handbook', '/pub2md', '/pub2md/work', '/pub2md/prompt', '/pub2md/settings', '/seeker', '/seeker/resume', '/seeker/library', '/seeker/dossiers', '/seeker/rules', '/seeker/apply', '/seeker/history', '/seeker/settings', '/rater', '/rater/bank', '/rater/cards', '/rater/interview', '/rater/rules', '/rater/settings', '/janitor', '/janitor/disk', '/janitor/clean', '/janitor/backup', '/janitor/env', '/janitor/agent', '/janitor/settings', '/calendar', '/settings', '/settings/general', '/settings/data', '/settings/api', '/settings/modules', '/settings/health'];

// extra states: [route, label, async (page) => void | 'skip' (not at this window size)]; each starts from a fresh load
// (else a bare /finance shows the module's last page, an open panel stays over the next button, the mock keeps the last one's import)
const EXTRA = [
  // 柚子手册's chapters (the default one is the route itself)
  ...['技能', '提示词', '人格', '记忆本', '子对话模板', '提示词模板', '子代理', '看全文', '预设', '每处的预设', '服务', '隐私'].map((ch) => ['/youzi/handbook', ch, async (p) => p.getByRole('navigation', { name: '章' }).getByRole('button', { name: new RegExp(`^${ch}\\s*(内置的更新了)?$`) }).click({ timeout: 2000 })]),
  ['/youzi/handbook', 'new profile', async (p) => { await p.getByRole('navigation', { name: '章' }).getByRole('button', { name: '预设', exact: true }).click({ timeout: 2000 }); await p.getByRole('button', { name: '新增预设' }).click({ timeout: 2000 }); }],
  ['/youzi/handbook', 'new model', async (p) => { await p.keyboard.press('Escape'); await p.waitForTimeout(300); await p.getByRole('navigation', { name: '章' }).getByRole('button', { name: '预设', exact: true }).click({ timeout: 2000 }); await p.getByRole('button', { name: '新增模型' }).click({ timeout: 2000 }); }],
  ['/youzi/chat', 'delegation', async (p) => { await p.getByPlaceholder('跟柚子说…').fill('委派：把「早上好」翻成日文，看看磁盘空间', { timeout: 2000 }); await p.keyboard.press('Enter'); await p.waitForTimeout(8000); await p.getByRole('button', { name: '展开' }).last().click({ timeout: 2000 }); }],
  ['/youzi/chat', 'calendar', async (p) => { await p.locator('.yz-datebtn').click({ timeout: 2000 }); await p.locator('.yz-cal').waitFor({ timeout: 2000 }); }],
  ['/youzi/sides', 'open side', async (p) => { await p.getByRole('button', { name: '新增', exact: true }).first().click({ timeout: 2000 }); await p.getByText('空白', { exact: true }).click({ timeout: 2000 }); await p.getByRole('button', { name: /^配置/ }).click({ timeout: 2000 }); }],
  ['/atlas', 'a year', async (p) => p.getByRole('button', { name: /^时间穿梭：2025/ }).click({ timeout: 2000 })],
  ['/atlas', 'designs', async (p) => { const back = p.locator('.pm-page-head button', { hasText: '全部年份' }); if (await back.count()) await back.click(); await p.locator('.pm-page-head button', { hasText: '样式' }).click({ timeout: 2000 }); }],
  ['/finance', 'entry panel', async (p) => p.locator('.pm-sheet tbody tr').first().click({ timeout: 2000 })],
  ['/finance', 'picked and done', async (p) => { await p.getByRole('button', { name: '多选', exact: true }).click({ timeout: 2000 }); await p.waitForTimeout(300); await p.getByRole('button', { name: '完成', exact: true }).click({ timeout: 2000 }); }],
  ['/finance', 'new entry', async (p) => p.getByRole('button', { name: '记一笔', exact: true }).click({ timeout: 2000 })],
  ['/finance/assets', 'account panel', async (p) => p.locator('.pm-sheet tbody tr').first().click({ timeout: 2000 })],
  ['/finance/import', 'imported', async (p) => { await p.getByRole('button', { name: '导入', exact: true }).click({ timeout: 2000 }); await p.waitForTimeout(2500); }],
  ['/finance/import', 'imported row', async (p) => { await p.getByRole('button', { name: '导入', exact: true }).click({ timeout: 2000 }); await p.waitForTimeout(2500); await p.locator('.pm-sheet tbody tr:visible').first().click({ timeout: 2000 }); }],
  ['/todo', 'task panel', async (p) => p.locator('.pm-sheet .task-title').first().click({ timeout: 2000 })],
  ['/books', 'book panel', async (p) => p.locator('.pm-sheet [data-auto-card] button, .pm-sheet tbody tr').first().click({ timeout: 2000 })],
  ['/games', 'game panel', async (p) => p.locator('.pm-sheet tbody tr').last().click({ timeout: 2000 })],
  ['/jobs/table', 'job panel', async (p) => p.locator('.pm-sheet tbody tr').first().click({ timeout: 2000 })],
  ['/days', 'day panel', async (p) => p.locator('.pm-sheet [data-auto-card] button').first().click({ timeout: 2000 })],
  // the 速记小窗 is its own page
  ['/capture.html', 'note', async () => {}],
  ['/capture.html', 'prompts', async (p) => p.getByText('提示词', { exact: true }).first().click({ timeout: 2000 })],
  // the drawers are only below xl (1280px); wider, both columns lie on the page
  ['/seeker/resume', 'drawer assistant', async (p) => p.viewportSize().width >= 1280 ? 'skip' : p.locator('.pm-page.front').getByRole('button', { name: '助手', exact: true }).click({ timeout: 2000 })],
  ['/seeker/resume', 'drawer materials', async (p) => p.viewportSize().width >= 1280 ? 'skip' : p.locator('.pm-page.front').getByRole('button', { name: '选材', exact: true }).click({ timeout: 2000 })],
  ['/janitor/backup', 'list', async (p) => p.getByRole('radio', { name: '清单' }).click({ timeout: 2000 })],
  ['/janitor/backup', 'unfolded', async (p) => { const more = p.getByRole('button', { name: '看看有什么' }); for (let i = 0; i < 20 && (await more.count()); i++) await more.first().click({ timeout: 2000 }); }],
];

const lint = () => {
  const out = [];
  const sheet = document.querySelector('.pm-page.front main.pm-sheet') || document.querySelector('.deskpage') || document.body;
  const root = document.querySelector('#root');
  const vis = (el) => { const cs = getComputedStyle(el); if (cs.display === 'none' || cs.visibility === 'hidden' || Number(cs.opacity) === 0) return false; const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0; };
  const name = (el) => `${el.tagName.toLowerCase()}${el.id ? '#' + el.id : ''}.${String(el.className).replace(/\s+/g, '.').slice(0, 90)}${el.getAttribute('aria-label') ? `[${el.getAttribute('aria-label')}]` : ''}`;
  const alpha = (c) => { if (!c || c === 'transparent') return 0; const m = c.match(/\/\s*([\d.]+)\)/) || c.match(/rgba\([^,]+,[^,]+,[^,]+,\s*([\d.]+)\)/); return m ? Number(m[1]) : 1; };
  const clips = (cs) => cs.overflowX !== 'visible' || cs.overflowY !== 'visible';
  const sr = sheet.getBoundingClientRect();
  // 1. white boards: big opaque fills on the paper that aren't a painted card
  for (const el of sheet.querySelectorAll('*')) {
    if (el.closest('[data-hand-painted]') || el.matches('.cap') || !vis(el)) continue;
    if (el.closest('[data-hand]:not(.pm-sheet), [data-auto-card], .pm-panel, [role=dialog], dialog, [popover]') ) continue;
    const cs = getComputedStyle(el);
    if (alpha(cs.backgroundColor) < 0.85) continue;
    const r = el.getBoundingClientRect();
    if (r.width * r.height < 0.12 * sr.width * sr.height && !(r.width > 220 && r.height > 320)) continue;
    out.push({ kind: 'board', el: name(el), w: Math.round(r.width), h: Math.round(r.height), bg: cs.backgroundColor });
  }
  // 2. plain CSS boxes: drawn by the browser (straight lines), not by hand. Atlas's covers are drawn by a frozen design
  //    (its 「截至」 stamp is a rubber stamp on purpose) and checked in visual-atelier, like the 小报 in its frame.
  //    Dialogs and popovers keep their lines (design.md: what's in 菜单、弹窗 isn't hand-drawn).
  //    A table in 见字如面's text is the text's own, framed as Bear frames it (站主 2026-12-17).
  for (const el of root.querySelectorAll('*')) {
    if (el.closest('[data-hand-painted],[data-nolint],.atlas-cover-art,dialog,[popover],.ar-text .tr') || el.dataset.hand || el.hasAttribute('data-auto-card') || !vis(el)) continue;
    // small chips (附件、文件名的小签) keep a fine line on purpose
    if (el.tagName === 'BUTTON' && el.getBoundingClientRect().height <= 34 && el.getBoundingClientRect().width <= 240) continue;
    if (/^(INPUT|IMG|IFRAME|VIDEO|CANVAS|TEXTAREA|SELECT|svg|path)$/i.test(el.tagName)) continue;
    const cs = getComputedStyle(el);
    const sides = ['Top', 'Right', 'Bottom', 'Left'].filter((s) => cs[`border${s}Style`] === 'solid' && parseFloat(cs[`border${s}Width`]) >= 1 && alpha(cs[`border${s}Color`]) > 0.25).length;
    if (sides < 3) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 90 || r.height < 28) continue;
    out.push({ kind: 'plain', el: name(el), w: Math.round(r.width), h: Math.round(r.height) });
  }
  // 3. hand frames cut off: the frame lives inside its own scroller / clip, or an ancestor clips its edge
  for (const p of root.querySelectorAll('[data-hand-painted]')) {
    const host = p.parentElement;
    if (!host || !vis(host) || host.matches('.pm-sheet, body')) continue;
    if (['strike', 'pick', 'underline', 'line', 'stitch', 'mark'].includes(host.dataset.hand)) continue;
    const hcs = getComputedStyle(host);
    const hr = host.getBoundingClientRect();
    if (clips(hcs) && (host.scrollHeight > host.clientHeight + 2 || host.scrollWidth > host.clientWidth + 2)) out.push({ kind: 'frame-scrolls', el: name(host), hand: host.dataset.hand });
    else if (clips(hcs) && hcs.overflowX !== 'clip') out.push({ kind: 'frame-self-clip', el: name(host), hand: host.dataset.hand, ov: `${hcs.overflowX}/${hcs.overflowY}` });
    for (let a = host.parentElement; a && a !== document.body; a = a.parentElement) {
      const cs = getComputedStyle(a);
      if (!clips(cs)) continue;
      const ar = a.getBoundingClientRect();
      const cl = { l: ar.left + a.clientLeft, t: ar.top + a.clientTop, r: ar.left + a.clientLeft + a.clientWidth, b: ar.top + a.clientTop + a.clientHeight };
      const ex = { l: cl.l - hr.left, t: cl.t - hr.top, r: hr.right - cl.r, b: hr.bottom - cl.b };
      const more = { t: a.scrollTop > 0, b: a.scrollTop + a.clientHeight < a.scrollHeight - 1, l: a.scrollLeft > 0, r: a.scrollLeft + a.clientWidth < a.scrollWidth - 1 };
      const cut = Object.entries(ex).filter(([k, v]) => v > -1.5 && v <= 10 && !more[k]).map(([k, v]) => `${k}${v.toFixed(1)}`);
      // partly scrolled out of a page that scrolls is fine, so is one sliding away (a toast caught leaving); a frame that
      // touches / pokes the clip edge isn't
      if (cut.length && !Object.values(ex).some((v) => v > 10) && !host.classList.contains('is-leaving')) out.push({ kind: 'frame-cut', el: name(host), by: name(a), cut: cut.join(' ') });
      break;
    }
  }
  // 8. a painted layer whose host is no longer hand-drawn (React reused the element): it floats as a black box
  for (const p of root.querySelectorAll(':not([data-hand]) > [data-hand-painted]')) out.push({ kind: 'orphan', el: name(p.parentElement) });
  // 9. a scroller reaching past the hand frame around it: what scrolls by shows outside the frame
  for (const el of root.querySelectorAll('[data-hand] *')) {
    const cs = getComputedStyle(el);
    if (!/(auto|scroll)/.test(cs.overflowY + cs.overflowX) || !vis(el)) continue;
    const host = el.closest('[data-hand=card], [data-hand=field], [data-auto-card]');
    if (!host || host === el || host.matches('.pm-sheet') || el.closest('dialog, [popover]') !== host.closest('dialog, [popover]')) continue;
    const r = host.getBoundingClientRect(), c = el.getBoundingClientRect();
    const d = Math.max(c.right - r.right, r.left - c.left, c.bottom - r.bottom, r.top - c.top);
    if (d > 0.5) out.push({ kind: 'scroll-past-frame', el: name(el), by: name(host), text: el.textContent.trim().slice(0, 20), d: Math.round(d) });
  }
  // 4. text past its frame
  const boxes = [...root.querySelectorAll('[data-hand]:not(.pm-sheet):not([data-hand=strike]):not([data-hand=pick]), .pm-seg, button')].filter(vis);
  for (const el of boxes) {
    const cs = getComputedStyle(el);
    if (cs.overflowX !== 'visible' && el.scrollWidth > el.clientWidth + 1 && !/(auto|scroll)/.test(cs.overflowX)) { out.push({ kind: 'text-clipped', el: name(el), sw: el.scrollWidth, cw: el.clientWidth, text: el.textContent.trim().slice(0, 40) }); continue; }
    const r = el.getBoundingClientRect();
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let bad = null;
    for (let n = walker.nextNode(); n && !bad; n = walker.nextNode()) {
      if (!n.textContent.trim()) continue;
      const pe = n.parentElement;
      if (!pe || pe.closest('[data-hand-painted],[data-nolint],.sr-only,[aria-hidden=true]')) continue;
      // a nested scroller / clip owns its own text
      let inner = false;
      for (let a = pe; a && a !== el; a = a.parentElement) { const c = getComputedStyle(a); if (clips(c) || c.position === 'absolute' || c.position === 'fixed') { inner = true; break; } }
      if (inner || !vis(pe)) continue;
      const range = document.createRange();
      range.selectNodeContents(n);
      for (const t of range.getClientRects()) {
        if (t.width < 1) continue;
        const d = Math.max(t.right - r.right, r.left - t.left, t.bottom - r.bottom - 2, r.top - t.top - 2);
        if (d > 1.5) { bad = { text: n.textContent.trim().slice(0, 30), d: Math.round(d) }; break; }
      }
    }
    if (bad) out.push({ kind: 'text-out', el: name(el), ...bad });
  }
  // 6. a child box past its hand frame (a segmented item, a field's contents)
  for (const host of [...root.querySelectorAll('[data-hand]')].filter(vis)) {
    if (['sheet', 'strike', 'pick', 'underline', 'line', 'stitch', 'mark'].includes(host.dataset.hand)) continue;
    const hcs = getComputedStyle(host);
    if (clips(hcs)) continue;
    const r = host.getBoundingClientRect();
    let bad = null;
    for (const c of host.querySelectorAll('*')) {
      if (c.closest('[data-hand-painted],[data-nolint],[popover],dialog') || !vis(c)) continue;
      let inner = false;
      for (let a = c; a && a !== host; a = a.parentElement) { const cc = getComputedStyle(a); if (cc.position === 'absolute' || cc.position === 'fixed' || (a !== c && clips(cc))) { inner = true; break; } }
      if (inner) continue;
      const cr = c.getBoundingClientRect();
      if (cr.width < 2 || cr.height < 2) continue;
      const d = Math.max(cr.right - r.right, r.left - cr.left, cr.bottom - r.bottom, r.top - cr.top);
      if (d > 2) { bad = { child: name(c).slice(0, 60), text: c.textContent.trim().slice(0, 24), d: Math.round(d) }; break; }
    }
    if (bad) out.push({ kind: 'child-out', el: name(host), ...bad });
  }
  // 7. an opaque box inside a hand card / field lying over its edge (the frame is drawn under the contents)
  for (const host of [...root.querySelectorAll('[data-hand=card], [data-hand=field], [data-auto-card]')].filter(vis)) {
    const r = host.getBoundingClientRect();
    for (const c of host.querySelectorAll('*')) {
      if (c.closest('[data-hand-painted],[popover],dialog,[role=menu],[role=listbox]') || c.dataset.hand || !vis(c)) continue;
      if (c.closest('[data-hand]') !== host && c.closest('[data-hand]') && host.contains(c.closest('[data-hand]')) && c.closest('[data-hand]') !== host) continue;
      const cs = getComputedStyle(c);
      if (alpha(cs.backgroundColor) < 0.85) continue;
      const cr0 = c.getBoundingClientRect();
      const ins = (cs.clipPath.match(/inset\(([^)]*)\)/)?.[1] ?? '0').split(/\s+/).map(parseFloat);
      const [it, ir = it, ib = it, il = ir] = ins;
      const cr = { left: cr0.left + il, right: cr0.right - ir, top: cr0.top + it, bottom: cr0.bottom - ib, width: cr0.width - il - ir, height: cr0.height - it - ib };
      const near = [cr.left - r.left < 3 && cr.height > r.height * 0.3, r.right - cr.right < 3 && cr.height > r.height * 0.3, cr.top - r.top < 3 && cr.width > r.width * 0.3, r.bottom - cr.bottom < 3 && cr.width > r.width * 0.3];
      if (near.some(Boolean)) { out.push({ kind: 'covers-frame', el: name(host), child: name(c).slice(0, 70), bg: cs.backgroundColor }); break; }
    }
  }
  // 6. wheel traps: inside an area that scrolls, a box with overflow: hidden that does hide something — in WebKit the
  //    mouse wheel stops at it and the area doesn't scroll (a box that only cuts things off uses overflow: clip)
  for (const el of root.querySelectorAll('*')) {
    const cs = getComputedStyle(el);
    if ((cs.overflowX !== 'hidden' && cs.overflowY !== 'hidden') || /(auto|scroll)/.test(cs.overflowX + cs.overflowY)) continue;
    if (!(el.scrollHeight > el.clientHeight + 1 || el.scrollWidth > el.clientWidth + 1) || !vis(el)) continue;
    let sc = el.parentElement;
    while (sc && sc !== document.body && !(/(auto|scroll)/.test(getComputedStyle(sc).overflowY) && sc.scrollHeight > sc.clientHeight + 1)) sc = sc.parentElement;
    if (sc && sc !== document.body) out.push({ kind: 'wheel-trap', el: name(el), by: name(sc).slice(0, 60) });
  }
  // 5. render errors shown by the page boundary
  if (!root.children.length || (root.innerText || '').trim().length < 5) out.push({ kind: 'BLANK' });
  return out;
};

const browser = await chromium.launch({ channel: 'chrome', args: ['--hide-scrollbars'] });
const report = [];
for (const [w, h] of sizes) {
  const ctx = await browser.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 1 });
  const page = await ctx.newPage();
  const errs = [];
  page.on('pageerror', (e) => errs.push(String(e.message)));
  page.on('console', (m) => { if (m.type() === 'error') errs.push(m.text().slice(0, 300)); });
  await page.addInitScript(([pal, th]) => { if (location.protocol.startsWith('http')) localStorage.setItem('pomelo.appearance', JSON.stringify({ palette: pal, theme: th })); }, [palette, theme]);
  await page.goto(`${base}/?mock#/`);
  await page.waitForTimeout(1500);
  await page.evaluate(([pal, th]) => { document.documentElement.dataset.palette = pal; document.documentElement.dataset.theme = th; }, [palette, theme]);
  const settle = async () => { await page.waitForTimeout(900); await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 120))))); };
  const go = async (route) => { await page.evaluate((r) => { location.hash = '#' + r; }, route); await settle(); await page.evaluate(([pal, th]) => { document.documentElement.dataset.palette = pal; document.documentElement.dataset.theme = th; }, [palette, theme]); await settle(); };
  for (const route of ROUTES) {
    if (only && !only.includes(route)) continue;
    errs.length = 0;
    await go(route);
    report.push({ size: `${w}x${h}`, route, state: '', items: await page.evaluate(lint), errs: [...errs] });
  }
  for (const [route, label, act] of EXTRA) {
    if (only && !only.includes(route)) continue;
    errs.length = 0;
    await page.goto('about:blank');
    await page.goto(route.endsWith('.html') ? `${base}${route}?mock&youzi=ready` : `${base}/?mock#${route}`);
    await page.waitForTimeout(1500);
    await page.evaluate(([pal, th]) => { document.documentElement.dataset.palette = pal; document.documentElement.dataset.theme = th; }, [palette, theme]);
    let ok = true;
    try { if ((await act(page)) === 'skip') continue; } catch (e) { ok = false; }
    await settle();
    report.push({ size: `${w}x${h}`, route, state: label + (ok ? '' : ' (not reached)'), items: ok ? await page.evaluate(lint) : [], errs: [...errs] });
    if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/${w}-${route.replace(/\//g, '_')}-${label.replace(/\s/g, '_')}.png` });
  }
  await ctx.close();
}
await browser.close();
writeFileSync(outFile, JSON.stringify(report, null, 1));
const flat = report.flatMap((r) => r.items.map((i) => ({ at: `${r.size} ${r.route}${r.state ? ' · ' + r.state : ''}`, ...i })));
const by = {};
for (const f of flat) (by[f.kind] ??= []).push(f);
for (const [k, v] of Object.entries(by)) {
  console.log(`\n## ${k} (${v.length})`);
  const seen = new Set();
  for (const f of v) { const key = `${f.el} ${f.cut ?? ''} ${f.text ?? ''}`; if (seen.has(key)) continue; seen.add(key); console.log(`- ${f.at} | ${f.el}${f.by ? ' ⟵ ' + f.by : ''}${f.cut ? ' ' + f.cut : ''}${f.text ? ` "${f.text}" +${f.d ?? ''}` : ''}${f.w ? ` ${f.w}x${f.h}` : ''}${f.ov ? ' ' + f.ov : ''}${f.child ? ' ⊃ ' + f.child : ''}`); }
}
const errAll = report.filter((r) => r.errs.length).map((r) => `${r.size} ${r.route} ${r.state}: ${r.errs.slice(0, 3).join(' | ')}`);
if (errAll.length) console.log('\n## errors\n' + errAll.join('\n'));
const missed = report.filter((r) => r.state.endsWith('(not reached)')).map((r) => `${r.size} ${r.route} · ${r.state}`);
if (missed.length) console.log('\n## not reached\n' + missed.join('\n'));
