// 1.2–1.4 界面截图：会话列表色标、发现、定时任务、结果库、技能、凭证、用量总览、订阅会话。
// 需要先启动服务（演示数据）和 tools/mock-llm.js。
const { chromium } = require('playwright');
const base = process.argv[2], out = process.argv[3];
(async () => {
  const b = await chromium.launch();
  const errs = [];
  const combos = [['dark', 390, 844, 'mobile'], ['light', 1440, 900, 'desktop'], ['light', 390, 844, 'mobile'], ['dark', 1440, 900, 'desktop']];
  for (const [theme, w, h, tag] of combos) {
    const ctx = await b.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 1 });
    await ctx.addInitScript((t) => { localStorage.setItem('mobot.theme', t); localStorage.setItem('mobot.lang', 'zh-CN') }, theme);
    const p = await ctx.newPage();
    p.on('pageerror', (e) => errs.push(`${tag}/${theme}: ${e.message}`));
    p.on('console', (m) => m.type() === 'error' && errs.push(`${tag}/${theme}: ${m.text()}`));
    const shot = async (name) => {
      await p.waitForTimeout(400);
      const over = await p.evaluate(() => [...document.querySelectorAll('body *')].filter((e) => e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflowX === 'visible' && e.clientWidth > 0).map((e) => e.className).slice(0, 3));
      if (await p.evaluate(() => document.documentElement.scrollWidth > innerWidth)) console.log('PAGE OVERFLOW', name, theme, tag);
      if (over.length) console.log('elem overflow?', name, tag, over.join(' | '));
      await p.screenshot({ path: `${out}/${name}-${theme}-${tag}.png` });
    };
    await p.goto(base + '/login');
    await p.fill('input[autocomplete=username]', 'dicky');
    await p.fill('input[type=password]', 'demo-pass-123');
    await p.click('button.go');
    await p.waitForSelector('.convs .conv');
    await shot('home12');
    const pages = [['/discover', 'discover', '.share'], ['/tasks', 'tasks', '.item'], ['/tasks/1', 'task-edit', '.item'], ['/results', 'results', '.res'],
      ['/skills', 'skills', '.sk'], ['/credentials', 'credentials', '.item'], ['/overview', 'overview', '.bar-row']];
    for (const [path, name, sel] of pages) {
      await p.goto(base + path);
      await p.waitForSelector(sel, { timeout: 8000 });
      await shot(name);
    }
    // 订阅会话
    await p.goto(base + '/');
    await p.waitForSelector('.conv.sub');
    await p.click('.conv.sub >> nth=0');
    await p.waitForSelector('.notice');
    await shot('sub-chat');
    // 抽屉
    if (tag === 'mobile') {
      await p.goto(base + '/');
      await p.waitForSelector('.convs .conv');
      await p.click('button.me');
      await p.waitForSelector('.drawer');
      await shot('drawer12');
    }
    await ctx.close();
  }
  await b.close();
  if (errs.length) console.log('ERRORS\n' + errs.join('\n'));
})();
