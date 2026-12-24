// 助手结构的界面截图与走查：助手列表、对话、资料、新建、结果、任务、发现、搜索、设置。
// 用法：先跑 tools/demo-seed.js，再 node tools/app-shot-20.js <base> <输出目录>
const { chromium } = require('playwright');
const base = process.argv[2], out = process.argv[3];
(async () => {
  const b = await chromium.launch();
  const errs = [];
  const combos = [['light', 390, 844, 'mobile', 'zh-CN'], ['dark', 1440, 900, 'desktop', 'zh-CN'], ['dark', 390, 844, 'mobile', 'zh-CN'], ['light', 1440, 900, 'desktop', 'zh-CN'], ['light', 360, 740, 'small-en', 'en'], ['light', 1000, 760, 'tablet-ja', 'ja']];
  await Promise.all(combos.map(async ([theme, w, h, tag, lang]) => {
    const ctx = await b.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 2 });
    await ctx.addInitScript(([t, l]) => { localStorage.setItem('mobot.theme', t); localStorage.setItem('mobot.lang', l); }, [theme, lang]);
    const p = await ctx.newPage();
    const at = `${tag}/${theme}`;
    p.on('pageerror', (e) => errs.push(`${at}: ${e.message}`));
    p.on('console', (m) => m.type() === 'error' && errs.push(`${at}: ${m.text()}`));
    const shot = async (name) => {
      await p.waitForTimeout(450);
      const over = await p.evaluate(() => {
        const r = document.documentElement.scrollWidth > innerWidth ? ['PAGE'] : [];
        for (const e of document.querySelectorAll('body *')) if (e.clientWidth > 0 && e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflowX === 'visible') r.push(`${e.tagName}.${e.className}`);
        return r.slice(0, 4);
      });
      if (over.length) console.log('溢出', name, at, over.join(' | '));
      await p.screenshot({ path: `${out}/${name}-${theme}-${tag}.png` });
    };
    const go = async (path, sel) => { await p.goto(base + path); await p.waitForSelector(sel, { timeout: 8000 }); };
    try {
      await p.goto(base + '/login');
      await p.fill('input[autocomplete=username]', 'dicky');
      await p.fill('input[type=password]', 'demo-pass-123');
      await p.click('button.go');
      await p.waitForSelector('.stage .row');
      const ids = await p.evaluate(async () => {
        const k = Object.keys(localStorage).find((x) => /token/i.test(x)) ;
        const r = await fetch('/api/assistants', { headers: { Authorization: `Bearer ${localStorage.getItem(k)}` } });
        return (await r.json()).map((a) => [a.name, a.id]);
      });
      const news = ids.find(([n]) => n === '早报员')[1];
      await shot('home');
      await go(`/a/${news}`, '.scroll, .msgs, textarea'); await shot('chat');
      await go(`/a/${news}/info`, '.info'); await shot('info');
      await go('/?form=new', '[role=dialog]'); await shot('form');
      await go('/results', '.res'); await shot('results');
      await go('/tasks', '.item'); await shot('tasks');
      await go('/tasks/new', 'form, .pbody'); await shot('task-new');
      await go('/discover', '.share'); await shot('discover');
      await go('/me', '.group'); await shot('me');
      await go('/users', '.pbody'); await shot('users');
      await go('/', '.stage .row');
      if (w < 900) await p.click('.find');
      await p.fill('.search input', '早报'); await p.waitForTimeout(700); await shot('search');
      await p.fill('.search input', ''); if (w < 900) await p.click('.cancel');
      await p.click('.rows .sec + .row'); await p.waitForTimeout(400); await shot('sub');
    } catch (e) { errs.push(`${at}: ${e.message.split('\n').slice(0, 3).join(' ')}`); }
    await ctx.close();
  }));
  await b.close();
  if (errs.length) { console.log('错误\n' + [...new Set(errs)].join('\n')); process.exitCode = 1; }
})();
