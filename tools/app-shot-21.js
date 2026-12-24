// 对话里的确认卡片、联网过程、停止与中途补充的走查截图。
// 用法：先跑 tools/demo-seed.js，再 node tools/app-shot-21.js <base> <输出目录>。会往演示库里写数据。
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
    const send = async (text) => { await p.fill('.composer textarea', text); await p.click('.composer .send'); };
    try {
      await p.goto(base + '/login');
      await p.fill('input[autocomplete=username]', 'dicky');
      await p.fill('input[type=password]', 'demo-pass-123');
      await p.click('button.go');
      await p.waitForSelector('.stage .row');
      await p.click('.rows .row:nth-child(2)');
      await p.waitForSelector('.composer textarea');
      await p.waitForTimeout(500);
      await p.click('.chead button.round');
      await p.waitForTimeout(500);
      await send('以后每天早上帮我整理开源新闻');
      await p.waitForSelector('.prop');
      await shot('card-task');
      await p.click('.prop .pri');
      await p.waitForSelector('.end a');
      await send('记住这个格式');
      await p.waitForSelector('.prop');
      await shot('card-skill');
      await p.click('.prop .sec');
      await p.waitForSelector('.prop', { state: 'detached' });
      await send('看看我的私有仓库');
      await p.waitForSelector('.prop input');
      await p.fill('.prop input', 'Bearer demo');
      await shot('card-cred');
      await p.click('.prop .pri');
      await p.waitForSelector('.prop', { state: 'detached' });
      await send('看看 example.com 写了什么');
      await p.waitForSelector('.steps span');
      await shot('steps');
      await p.waitForFunction(() => !document.querySelector('.typing'));
      await send('详细讲讲');
      await p.waitForTimeout(700);
      await shot('streaming');
      await p.click('.composer .send');
      await p.waitForFunction(() => !document.querySelector('.typing'));
      const n = await p.locator('.me-msg').count();
      await send('再详细讲讲');
      await p.waitForTimeout(500);
      await send('算了，简短点');
      await p.waitForFunction((k) => document.querySelectorAll('.me-msg').length === k + 2 && !document.querySelector('.typing'), n);
      await shot('steered');
      await send('详细讲讲');
      await p.waitForTimeout(300);
      await p.reload();
      await p.waitForSelector('.typing');
      await p.waitForFunction(() => !document.querySelector('.typing'), null, { timeout: 15000 });
    } catch (e) { errs.push(`${tag}: ${e.message.split('\n').slice(0, 3).join(' ')}`); await p.screenshot({ path: `${out}/err-${tag}.png` }); }
    await ctx.close();
  }
  await b.close();
  if (errs.length) { console.log('错误\n' + [...new Set(errs)].join('\n')); process.exitCode = 1; } else console.log('全部走通');
})();
