// 1.1 界面截图：聊天（真实发送、流式回复）、用量与充值、模型与密钥、兑换码。需要先启动服务和 tools/mock-llm.js。
const { chromium } = require('playwright');
const base = process.argv[2], out = process.argv[3];
(async () => {
  const b = await chromium.launch();
  const errs = [];
  for (const theme of ['dark', 'light']) for (const [w, h, tag] of [[390, 844, 'mobile'], [1440, 900, 'desktop']]) {
    const ctx = await b.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 1 });
    await ctx.addInitScript((t) => localStorage.setItem('mobot.theme', t), theme);
    const p = await ctx.newPage();
    p.on('pageerror', (e) => errs.push(`${tag}/${theme}: ${e.message}`));
    p.on('console', (m) => m.type() === 'error' && errs.push(`${tag}/${theme}: ${m.text()}`));
    const shot = async (name) => {
      await p.waitForTimeout(300);
      if (await p.evaluate(() => document.documentElement.scrollWidth > innerWidth)) console.log('OVERFLOW', name, theme, tag);
      await p.screenshot({ path: `${out}/${name}-${theme}-${tag}.png` });
    };
    await p.goto(base + '/login');
    await p.fill('input[autocomplete=username]', 'dicky');
    await p.fill('input[type=password]', 'demo-pass-123');
    await p.click('button.go');
    await p.waitForSelector('.convs');
    await shot('home11');
    await p.click('.conv >> nth=0');
    await p.waitForSelector('textarea');
    await p.fill('textarea', '帮我列一下今天要做的三件事的模板');
    await p.click('button.send');
    await p.waitForFunction(() => !document.querySelector('.typing') && document.querySelectorAll('.meta').length > 0, null, { timeout: 15000 });
    await shot('chat11');
    for (const [path, name] of [['/usage', 'usage'], ['/keys', 'keys'], ['/codes', 'codes']]) {
      await p.goto(base + path);
      await p.waitForSelector('.group');
      await shot(name);
    }
    await ctx.close();
  }
  await b.close();
  if (errs.length) console.log('ERRORS\n' + errs.join('\n'));
})();
