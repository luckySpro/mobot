// 2.2 对话沉淀为技能的走查截图：从对话生成草稿、回放对比、保存后一键设为定时（前几次先审核）。
// 用法：先跑 tools/demo-seed.js 和 tools/mock-llm.js，再 node tools/app-shot-25.js <base> <输出目录>。会往演示库里写数据。
const { chromium } = require('playwright');
const base = process.argv[2], out = process.argv[3];
(async () => {
  const b = await chromium.launch();
  const errs = [];
  const combos = [['light', 390, 844, 'mobile', 'zh-CN'], ['dark', 1440, 900, 'desktop', 'zh-CN'], ['light', 360, 740, 'small-en', 'en'], ['dark', 1000, 760, 'tablet-ja', 'ja']];
  for (const [theme, w, h, tag, lang] of combos) {
    const ctx = await b.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 2, timezoneId: 'Asia/Taipei' });
    await ctx.addInitScript(([t, l]) => { localStorage.setItem('mobot.theme', t); localStorage.setItem('mobot.lang', l); }, [theme, lang]);
    const p = await ctx.newPage();
    p.setDefaultTimeout(10000);
    p.on('pageerror', (e) => errs.push(`${tag}: ${e.message}`));
    p.on('console', (m) => m.type() === 'error' && !/Failed to load resource/.test(m.text()) && errs.push(`${tag}: ${m.text()}`));
    const shot = async (name) => {
      await p.waitForTimeout(450);
      const over = await p.evaluate(() => {
        const r = document.documentElement.scrollWidth > innerWidth ? ['PAGE'] : [];
        for (const e of document.querySelectorAll('.dlg *, .chead *')) if (e.clientWidth > 0 && e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflowX === 'visible') r.push(`${e.tagName}.${e.className}`);
        return r.slice(0, 3);
      });
      if (over.length) errs.push(`${tag}: ${name} 溢出 ${over.join(' | ')}`);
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
      await p.waitForTimeout(400);
      await p.click('.chead button[aria-label]:has(svg)', { trial: true }).catch(() => {});
      // 开新话题，免得和之前的对话混在一起。
      const fresh = p.locator('.chead button.round').filter({ has: p.locator('svg') }).last();
      await fresh.click().catch(() => {});
      await p.waitForTimeout(400);
      await p.fill('.composer textarea', '帮我整理今天的 AI 早报');
      await p.click('.composer .send');
      await p.waitForFunction(() => document.body.innerText.includes('欧盟公布'), null, { timeout: 15000 });
      await p.waitForTimeout(600);
      const btn = p.locator('.chead button.round').filter({ has: p.locator('svg') });
      const n = await btn.count();
      let opened = false;
      for (let i = 0; i < n && !opened; i++) {
        const label = await btn.nth(i).getAttribute('aria-label');
        if (label && /技能|skill|スキル/i.test(label)) { await btn.nth(i).click(); opened = true; }
      }
      if (!opened) throw new Error('没有找到“存成技能”按钮');
      await p.waitForSelector('.dlg textarea');
      await shot('distill-draft');
      await p.click('.dlg .fld .btn.sec');
      await p.waitForSelector('.dlg .diff');
      await p.evaluate(() => document.querySelector('.dlg .diff')?.scrollIntoView({ block: 'center' }));
      await shot('distill-replay');
      // 名称每次不同，免得重名。
      await p.fill('.dlg input.field', `AI早报${tag.replace(/[^a-z]/g, '')}`);
      await p.click('.dlg footer .btn.pri');
      await p.waitForSelector('.dlg footer .ok');
      await shot('distill-saved');
      await p.click('.dlg footer .btn.pri');
      await p.waitForURL(/\/tasks\/new/);
      await p.waitForFunction(() => [...document.querySelectorAll('select.field')].some((s) => s.value === 'first'));
      const skillPicked = await p.evaluate(() => [...document.querySelectorAll('select.field')].some((s) => s.value && /^\d+$/.test(s.value)));
      if (!skillPicked) errs.push(`${tag}: 设为定时后没有选中技能`);
      await p.evaluate(() => [...document.querySelectorAll('select.field')].find((s) => s.value === 'first')?.scrollIntoView({ block: 'center' }));
      await shot('distill-schedule');
    } catch (e) {
      errs.push(`${tag}: ${e.message}`);
      await p.screenshot({ path: `${out}/error-${tag}.png` }).catch(() => {});
    }
    await ctx.close();
  }
  await b.close();
  console.log(errs.length ? 'ERRORS\n' + errs.join('\n') : 'OK');
})();
