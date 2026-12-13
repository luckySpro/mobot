// 补完阶段的界面截图：结果版本对比与修改、技能试运行、联网与沙箱、用量总览心跳、英文与日文界面。
// 需要先启动服务（演示数据）和 tools/mock-llm.js。
const { chromium } = require('playwright');
const base = process.argv[2], out = process.argv[3];
(async () => {
  const b = await chromium.launch();
  const errs = [];
  const run = async (theme, w, h, tag, lang, fn) => {
    const ctx = await b.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 1 });
    await ctx.addInitScript(([t, l]) => { localStorage.setItem('mobot.theme', t); localStorage.setItem('mobot.lang', l) }, [theme, lang]);
    const p = await ctx.newPage();
    p.on('pageerror', (e) => errs.push(`${tag}/${theme}/${lang}: ${e.message}`));
    p.on('console', (m) => m.type() === 'error' && errs.push(`${tag}/${theme}/${lang}: ${m.text()}`));
    const shot = async (name) => {
      await p.waitForTimeout(400);
      if (await p.evaluate(() => document.documentElement.scrollWidth > innerWidth)) console.log('PAGE OVERFLOW', name, theme, tag, lang);
      const over = await p.evaluate(() => [...document.querySelectorAll('body *')].filter((e) => e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflowX === 'visible' && e.clientWidth > 0).map((e) => e.className || e.tagName).slice(0, 3));
      if (over.length) console.log('elem overflow?', name, tag, lang, over.join(' | '));
      await p.screenshot({ path: `${out}/${name}-${theme}-${tag}.png` });
    };
    await p.goto(base + '/login');
    await p.fill('input[autocomplete=username]', 'dicky');
    await p.fill('input[type=password]', 'demo-pass-123');
    await p.click('button.go');
    await p.waitForSelector('.convs .conv');
    await fn(p, shot);
    await ctx.close();
  };
  const main = async (p, shot) => {
    await p.goto(base + '/results?task=1');
    await p.waitForSelector('.res');
    const cmp = p.locator('.res footer button', { hasText: /^对比$/ });
    await cmp.nth(0).click();
    await p.locator('.res footer button', { hasText: /^对比$/ }).nth(0).click();
    await p.waitForSelector('.cmp');
    await shot('results-compare');
    await p.locator('.res footer button', { hasText: '改一改' }).nth(0).click();
    await p.fill('.rv textarea', '最后加一句今天的总体判断');
    await p.locator('.cmp button[aria-label="关闭对比"]').click();
    await shot('results-revise');
    await p.goto(base + '/skills');
    await p.waitForSelector('.sk');
    await p.locator('.sk button[aria-label="试运行"]').nth(0).click();
    await p.fill('.trial textarea', '今天的科技新闻');
    await p.locator('.trial button.pri').click();
    await p.waitForSelector('.trial .out', { timeout: 10000 });
    await shot('skills-trial');
    await p.goto(base + '/egress');
    await p.waitForSelector('.item');
    await p.locator('button', { hasText: '运行自检' }).click();
    await p.waitForSelector('.res');
    await shot('egress');
    await p.goto(base + '/overview');
    await p.waitForSelector('.hl');
    await shot('overview-health');
  };
  await run('dark', 390, 844, 'mobile', 'zh-CN', main);
  await run('light', 1440, 900, 'desktop', 'zh-CN', main);
  for (const [lang, theme, w, h, tag] of [['en', 'light', 390, 844, 'mobile'], ['ja', 'dark', 390, 844, 'mobile'], ['en', 'dark', 1440, 900, 'desktop'], ['zh-TW', 'light', 390, 844, 'mobile']]) {
    await run(theme, w, h, `${tag}-${lang}`, lang, async (p, shot) => {
      await shot('i18n-home');
      for (const [path, name, sel] of [['/tasks/new', 'i18n-task-edit', 'form, .form'], ['/results', 'i18n-results', '.res'], ['/discover', 'i18n-discover', '.share'], ['/usage', 'i18n-usage', '.item'], ['/settings', 'i18n-settings', '.item']]) {
        await p.goto(base + path);
        await p.waitForSelector(sel, { timeout: 8000 });
        await shot(name);
      }
      await p.goto(base + '/');
      await p.waitForSelector('.convs .conv');
      await p.locator('button[aria-label]').first().click();
      await p.waitForTimeout(300);
      await shot('i18n-drawer');
    });
  }
  await b.close();
  if (errs.length) console.log('ERRORS\n' + errs.join('\n'));
})();
