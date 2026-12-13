// 真实服务截图：登录 → 首页 → 抽屉 → 设置中心（含未保存修改）→ 用户管理。
const { chromium } = require('playwright');
const base = process.argv[2], out = process.argv[3];
(async () => {
  const b = await chromium.launch();
  const errs = [];
  for (const theme of ['dark', 'light']) for (const [w, h, tag] of [[390, 844, 'mobile'], [1440, 900, 'desktop']]) {
    const ctx = await b.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 1 });
    await ctx.addInitScript((t) => localStorage.setItem('mobot.theme', t), theme);
    const p = await ctx.newPage();
    p.on('console', (m) => m.type() === 'error' && errs.push(`${tag}/${theme}: ${m.text()}`));
    p.on('pageerror', (e) => errs.push(`${tag}/${theme}: ${e.message}`));
    const shot = async (name) => {
      await p.waitForTimeout(250);
      const over = await p.evaluate(() => document.documentElement.scrollWidth > innerWidth);
      if (over) console.log('OVERFLOW', name, theme, tag);
      await p.screenshot({ path: `${out}/${name}-${theme}-${tag}.png` });
    };
    await p.goto(base + '/');
    await p.waitForSelector('form');
    await shot('login');
    await p.fill('input[autocomplete=username]', 'dicky');
    await p.fill('input[type=password]', 'demo-pass-123');
    await p.click('button.pri');
    await p.waitForURL(base + '/');
    await p.waitForSelector('.convs');
    await shot('home');
    await p.click('button.me');
    await p.waitForSelector('.drawer');
    await shot('drawer');
    await p.click('.drawer >> text=发现');
    await p.waitForSelector('.hello');
    await shot('discover');
    await p.click('button.me').catch(() => {});
    await p.goto(base + '/');
    await p.waitForSelector('.convs');
    await p.click('button.me');
    await p.click('.drawer >> text=设置中心');
    await p.waitForSelector('.seg');
    await p.fill('input[aria-label=新用户赠送额度]', '2000000');
    await shot('settings');
    await p.click('text=撤销');
    await p.goto(base + '/users');
    await p.waitForSelector('.item');
    await p.click('.item >> nth=1 >> text=编辑');
    await shot('users');
    await ctx.close();
  }
  await b.close();
  if (errs.length) console.log('ERRORS\n' + errs.join('\n'));
})();
