// 发现页与分享的走查截图：搜索、筛选、详情、发布、收藏、撤下，以及付费订阅的定价、订阅和重新确认。
// 用法：先跑 tools/demo-seed.js，再 node tools/app-shot-23.js <base> <输出目录>。会往演示库里写数据。
const { chromium } = require('playwright');
const base = process.argv[2], out = process.argv[3];
(async () => {
  const b = await chromium.launch();
  const errs = [];
  const open = async (user, theme, w, h, tag, lang) => {
    const ctx = await b.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 2, timezoneId: 'Asia/Taipei' });
    await ctx.addInitScript(([t, l]) => { localStorage.setItem('mobot.theme', t); localStorage.setItem('mobot.lang', l); }, [theme, lang]);
    const p = await ctx.newPage();
    p.setDefaultTimeout(8000);
    p.on('pageerror', (e) => errs.push(`${tag}: ${e.message}`));
    p.on('console', (m) => m.type() === 'error' && errs.push(`${tag}: ${m.text()}`));
    p.shot = async (name) => {
      await p.waitForTimeout(450);
      const over = await p.evaluate(() => {
        const r = document.documentElement.scrollWidth > innerWidth ? ['PAGE'] : [];
        for (const e of document.querySelectorAll('body *')) if (!e.matches('.av') && e.clientWidth > 0 && e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflowX === 'visible') r.push(`${e.tagName}.${e.className}`);
        return r.slice(0, 3);
      });
      if (over.length) errs.push(`${tag}: ${name} 溢出 ${over.join(' | ')}`);
      await p.screenshot({ path: `${out}/${name}-${theme}-${tag}.png` });
    };
    p.api = (method, path, body) => p.evaluate(async ([m, u, x]) => {
      const k = Object.keys(localStorage).find((n) => /token/i.test(n));
      const r = await fetch('/api' + u, { method: m, headers: { Authorization: `Bearer ${localStorage.getItem(k)}`, 'content-type': 'application/json' }, body: x && JSON.stringify(x) });
      const t = await r.text();
      if (!r.ok) throw new Error(`${m} ${u} ${r.status} ${t}`);
      return t ? JSON.parse(t) : null;
    }, [method, path, body]);
    await p.goto(base + '/login');
    await p.fill('input[autocomplete=username]', user);
    await p.fill('input[type=password]', 'demo-pass-123');
    await p.click('button.go');
    await p.waitForSelector('.stage .row');
    return p;
  };
  const expect = (ok, what) => { if (!ok) errs.push(what); };
  const combos = [['light', 390, 844, 'mobile', 'zh-CN'], ['dark', 1440, 900, 'desktop', 'zh-CN'], ['light', 360, 740, 'small-en', 'en'], ['dark', 1000, 760, 'tablet-ja', 'ja']];
  for (const c of combos) {
    const [theme, , , tag] = c;
    const p = await open('dicky', ...c);
    try {
      await p.goto(base + '/discover');
      await p.waitForSelector('.post');
      await p.shot('discover');
      await p.fill('.find input', '蒸馏');
      await p.waitForFunction(() => document.querySelectorAll('.post').length === 1 && !document.querySelector('.share'));
      await p.shot('discover-search');
      await p.fill('.find input', '没有这个词');
      await p.waitForSelector('.empty .btn');
      await p.shot('discover-empty');
      await p.click('.empty .btn');
      await p.waitForSelector('.share');
      // 浏览器后退到带搜索词的地址时，输入框和结果要一起变。
      await p.evaluate(async () => {
        const r = document.querySelector('#app').__vue_app__.config.globalProperties.$router;
        await r.push('/discover?q=' + encodeURIComponent('蒸馏'));
        await r.push('/discover');
        r.back();
      });
      await p.waitForFunction(() => document.querySelector('.find input').value === '蒸馏' && document.querySelectorAll('.post').length === 1);
      await p.click('.find button');
      await p.waitForSelector('.share');
      // 搜索失败时不留旧结果，可以重试。
      await p.route('**/api/discover?q=%E8%92%B8*', (r) => r.fulfill({ status: 200, body: '坏掉的回应' }), { times: 1 });
      await p.fill('.find input', '蒸馏');
      await p.click('.empty .lnk');
      await p.waitForFunction(() => document.querySelectorAll('.post').length === 1);
      await p.click('.find button');
      await p.waitForSelector('.share');
      await p.click('.tabs button:nth-child(2)');
      await p.click('.tools .chip');
      await p.click('.tools .chip');
      await p.selectOption('.sort', 'new');
      await p.shot('discover-subs');
      // 看完详情返回，筛选还在。
      await p.click('.share');
      await p.waitForSelector('.facts');
      await p.shot('share-detail');
      await p.click('.chead .round');
      await p.waitForSelector('.sort');
      expect(await p.inputValue('.sort') === 'new', `${tag}: 返回后排序丢了`);
      await p.click('.tabs button:nth-child(3)');
      const sv = p.locator('.post .sv').first();
      const was = await sv.getAttribute('aria-pressed');
      await sv.click();
      await p.waitForFunction((w) => document.querySelector('.post .sv').getAttribute('aria-pressed') !== w || document.querySelectorAll('.post .sv.on').length, was);
      await p.locator('.post .main').first().click();
      await p.waitForSelector('.sample .md');
      await p.shot('post-detail');
      await p.goto(base + '/discover?tab=mine');
      await p.waitForSelector('section .cards');
      await p.shot('discover-mine');
      // 对话里的回答：分享、删改、发布、修改、撤下。
      await p.goto(base + '/results');
      await p.waitForSelector('.res footer');
      await p.locator('.res footer .lnk:has-text("' + { 'zh-CN': '分享', en: 'Share', ja: '共有' }[c[4]] + '")').first().click();
      await p.waitForSelector('.dlg');
      await p.shot('publish');
      await p.locator('.cats button').first().click();
      await p.locator('.fh .lnk').click();
      const text = await p.inputValue('.dlg .txt');
      await p.fill('.dlg .txt', `${text}\n\n（${tag}）`);
      if (await p.locator('.warnbox input').count()) await p.check('.warnbox input');
      await p.click('.dlg .go');
      await p.waitForSelector('.sample .md');
      expect((await p.innerText('.sample')).includes(tag), `${tag}: 删改没生效`);
      await p.shot('post-mine');
      const danger = p.locator('.cta .danger');
      await danger.click(); await danger.click();
      await p.waitForURL(/tab=mine/);
      // 对话入口
      const [mo] = await p.api('GET', '/assistants');
      await p.goto(`${base}/a/${mo.id}`);
      await p.waitForSelector('.shr');
      await p.locator('.shr').last().click();
      await p.waitForSelector('.dlg');
      await p.shot('publish-chat');
    } catch (e) { errs.push(`${tag}: ${e.message.split('\n').slice(0, 3).join(' ')}`); await p.screenshot({ path: `${out}/err-${tag}.png` }); }
    await p.context().close();
  }
  // 付费订阅：管理员打开开关，小林定价，dicky 订阅，涨价后重新确认，最后关掉开关。
  const d = await open('dicky', 'light', 390, 844, 'mobile', 'zh-CN');
  const x = await open('xiaolin', 'light', 390, 844, 'mobile', 'zh-CN');
  try {
    await d.api('PUT', '/admin/settings', { changes: [{ key: 'runtime.share_paid_enabled', value: true }] });
    const tasks = await x.api('GET', '/tasks');
    const fx = tasks.find((t) => t.title === '每日汇率');
    const price = async (n) => {
      await x.goto(`${base}/tasks/${fx.id}`);
      await x.click('button:has-text("修改")');
      await x.fill('.dialog input[type=number]', String(n));
      await x.shot(`price-${n}`);
      await x.click('.dialog .btn.pri');
      await x.waitForSelector('.dialog', { state: 'detached' });
    };
    await price(300);
    await d.goto(`${base}/discover/s/${fx.share_id}`);
    await d.waitForSelector('.facts');
    await d.shot('paid-detail');
    await d.click('.cta .pri');
    await d.waitForURL(/\/chat\//);
    await d.waitForSelector('.notice');
    await d.shot('paid-chat');
    await price(500);
    await d.goto(`${base}/discover/s/${fx.share_id}`);
    await d.waitForSelector('.warnbox');
    await d.shot('paid-changed');
    await d.click('.cta .pri');
    await d.waitForSelector('.warnbox', { state: 'detached' });
    await d.api('PUT', '/admin/settings', { changes: [{ key: 'runtime.share_paid_enabled', value: false }] });
  } catch (e) { errs.push(`付费: ${e.message.split('\n').slice(0, 3).join(' ')}`); await d.screenshot({ path: `${out}/err-paid-d.png` }); await x.screenshot({ path: `${out}/err-paid-x.png` }); }
  await b.close();
  if (errs.length) { console.log('错误\n' + [...new Set(errs)].join('\n')); process.exitCode = 1; } else console.log('全部走通');
})();
