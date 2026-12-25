// 记忆与每日摘要的走查截图。
// 用法：先跑 tools/demo-seed.js，再 node tools/app-shot-22.js <base> <输出目录>。会往演示库里写数据。
const { chromium } = require('playwright');
const base = process.argv[2], out = process.argv[3];
(async () => {
  const b = await chromium.launch();
  const errs = [];
  for (const [theme, w, h, tag, lang] of [['light', 390, 844, 'mobile', 'zh-CN'], ['dark', 1440, 900, 'desktop', 'zh-CN'], ['light', 360, 740, 'small-en', 'en']]) {
    const ctx = await b.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 2, timezoneId: 'Asia/Taipei' });
    await ctx.addInitScript(([t, l]) => { localStorage.setItem('mobot.theme', t); localStorage.setItem('mobot.lang', l); }, [theme, lang]);
    const p = await ctx.newPage();
    p.setDefaultTimeout(8000);
    p.on('pageerror', (e) => errs.push(`${tag}: ${e.message}`));
    p.on('console', (m) => m.type() === 'error' && errs.push(`${tag}: ${m.text()}`));
    const shot = async (name) => {
      await p.waitForTimeout(400);
      if (await p.evaluate(() => document.documentElement.scrollWidth > innerWidth)) errs.push(`${tag}: ${name} 横向溢出`);
      await p.screenshot({ path: `${out}/${name}-${theme}-${tag}.png` });
    };
    try {
      await p.goto(base + '/login');
      await p.fill('input[autocomplete=username]', 'dicky');
      await p.fill('input[type=password]', 'demo-pass-123');
      await p.click('button.go');
      await p.waitForSelector('.stage .row');
      await p.click('.rows .row:nth-child(1)');
      await p.waitForSelector('.composer textarea');
      const home = p.url();
      await p.waitForTimeout(500);
      await p.fill('.composer textarea', '以后都先说结论');
      await p.click('.composer .send');
      await p.waitForSelector('.prop');
      await shot('card-memory');
      await p.click('.prop .pri');
      await p.waitForSelector('.prop', { state: 'detached' });
      // 资料页：第一次走查时开启摘要，之后已经在任务里。
      await p.goto(home + '/info');
      await p.waitForSelector('.info .lb');
      await p.waitForTimeout(500);
      await shot('info-mo');
      const on = p.locator('.group .line .btn.sec').first();
      if (await on.count()) await on.click();
      await p.waitForSelector('.sw');
      const add = p.locator('.lb button');
      await add.click();
      await p.fill('.mem textarea', `住在台北，时间都按台北算（${tag}）`);
      await shot('memory-edit');
      await p.click('.mem .btn.pri');
      await p.waitForSelector('.mem', { state: 'detached' });
      await shot('memory');
      await p.locator('.line:has(svg)', { hasText: tag }).click();
      await p.click('.mem .btn.danger');
      await p.waitForSelector('.mem', { state: 'detached' });
      if (await p.locator('.line', { hasText: `（${tag}）` }).count()) errs.push(`${tag}: 记忆没删掉`);
      // 摘要：打开任务，立即运行，回到对话看结果。
      await p.locator('.info .group a.g[href^="/tasks/"]').first().click();
      await p.waitForSelector('.pbody form');
      await shot('digest-edit');
      await p.locator('.pbody .row .btn.pri').click();
      await p.waitForTimeout(2500);
      await p.goto(home);
      await p.waitForFunction(() => /需要你处理/.test(document.body.innerText));
      await shot('digest');
    } catch (e) { errs.push(`${tag}: ${e.message.split('\n').slice(0, 3).join(' ')}`); await p.screenshot({ path: `${out}/err-${tag}.png` }); }
    await ctx.close();
  }
  await b.close();
  if (errs.length) { console.log('错误\n' + [...new Set(errs)].join('\n')); process.exitCode = 1; } else console.log('全部走通');
})();
