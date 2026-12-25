// 2.1 审批与通知的走查截图：任务设置里的确认 / 审核选项、审批页（联网前确认、结果审核）、处理后的记录、设置里的通知开关。
// 用法：先跑 tools/demo-seed.js 和 tools/mock-llm.js，再 node tools/app-shot-24.js <base> <输出目录>。会往演示库里写数据。
const { chromium } = require('playwright');
const base = process.argv[2], out = process.argv[3];
(async () => {
  const b = await chromium.launch();
  const errs = [];
  const open = async (theme, w, h, tag, lang) => {
    const ctx = await b.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: 2, timezoneId: 'Asia/Taipei', locale: lang });
    await ctx.addInitScript(([t, l]) => { localStorage.setItem('mobot.theme', t); localStorage.setItem('mobot.lang', l); }, [theme, lang]);
    await ctx.grantPermissions(['notifications'], { origin: base });
    const p = await ctx.newPage();
    p.setDefaultTimeout(10000);
    p.on('pageerror', (e) => errs.push(`${tag}: ${e.message}`));
    p.on('console', (m) => m.type() === 'error' && !/Failed to load resource/.test(m.text()) && errs.push(`${tag}: ${m.text()}`));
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
    await p.fill('input[autocomplete=username]', 'dicky');
    await p.fill('input[type=password]', 'demo-pass-123');
    await p.click('button.go');
    await p.waitForSelector('.stage .row');
    return p;
  };
  const waitPending = async (p, n) => {
    for (let i = 0; i < 60; i++) {
      const c = await p.api('GET', '/approvals/count');
      if (c.pending >= n) return;
      await p.waitForTimeout(250);
    }
    errs.push(`等不到 ${n} 条待审批`);
  };
  const combos = [['light', 390, 844, 'mobile', 'zh-CN'], ['dark', 1440, 900, 'desktop', 'zh-CN'], ['light', 360, 740, 'small-en', 'en'], ['dark', 1000, 760, 'tablet-ja', 'ja']];
  let first = true;
  for (const c of combos) {
    const [theme, , , tag] = c;
    const p = await open(...c);
    try {
      const tasks = await p.api('GET', '/tasks');
      const rate = tasks.find((t) => t.title.includes('汇率'));
      const news = tasks.find((t) => t.title.includes('早报'));
      if (first) {
        // 汇率：每次联网都问；早报：每次结果先审核。
        const put = (t, extra) => p.api('PUT', `/tasks/${t.id}`, { title: t.title, prompt: t.prompt, skill_id: t.skill_id, schedule: t.schedule, timezone: t.timezone, enabled: t.enabled, use_web: t.use_web, notify_url: null, ...extra });
        await put(rate, { use_web: true, confirm_web: 'all' });
        await put(news, { review_mode: 'always' });
        await p.api('POST', `/tasks/${rate.id}/run`, {});
        await p.api('POST', `/tasks/${news.id}/run`, {});
        await waitPending(p, 2);
        first = false;
      }
      await p.goto(base + `/tasks/${rate.id}`);
      await p.waitForSelector('select.field');
      await p.evaluate(() => document.querySelector('.hintline')?.scrollIntoView({ block: 'center' }));
      await p.shot('task-confirm');
      await p.goto(base + '/');
      await p.waitForSelector('.bell .badge');
      await p.shot('home-badge');
      await p.click('.bell');
      await p.waitForSelector('.card .body');
      if (!(await p.$('.card.tool .body'))) { await p.click('.card.deliver .head'); await p.click('.card.tool .head'); }
      await p.waitForSelector('.card.tool .body');
      await p.shot('approvals-tool');
      await p.click('.card.tool .head[aria-expanded="true"]').catch(() => {});
      if (!(await p.$('.card.deliver .preview'))) await p.click('.card.deliver .head');
      await p.waitForSelector('.card.deliver .preview');
      await p.shot('approvals-deliver');
      await p.goto(base + '/me');
      await p.waitForSelector('.ln .sub');
      await p.shot('me-notify');
    } catch (e) {
      errs.push(`${tag}: ${e.message}`);
      await p.screenshot({ path: `${out}/error-${tag}.png` }).catch(() => {});
    }
    await p.context().close();
  }
  // 最后在桌面宽度处理掉两条，拍处理后的记录。
  const p = await open('light', 1440, 900, 'desktop', 'zh-CN');
  try {
    await p.goto(base + '/approvals');
    await p.waitForSelector('.card .body');
    if (!(await p.$('.card.tool .body'))) await p.click('.card.tool .head');
    await p.click('.card.tool .btn.pri');
    await p.waitForFunction(() => !document.querySelector('.card.tool'));
    if (!(await p.$('.card.deliver .body'))) await p.click('.card.deliver .head');
    await p.click('.card.deliver .btn.sec');
    await p.waitForFunction(() => !document.querySelector('.card'));
    for (let i = 0; i < 40; i++) {
      const runs = await p.api('GET', '/runs');
      if (runs.some((r) => r.task_title.includes('汇率') && r.status === 'done')) break;
      await p.waitForTimeout(250);
    }
    await p.reload();
    await p.waitForSelector('.item .dot');
    await p.shot('approvals-done');
    const runs = await p.api('GET', '/runs');
    const r = runs.find((x) => x.task_title.includes('汇率'));
    if (r.status !== 'done') errs.push(`同意后汇率运行状态是 ${r.status}`);
    const n = runs.find((x) => x.task_title.includes('早报'));
    if (n.status !== 'rejected') errs.push(`拒绝后早报运行状态是 ${n.status}`);
  } catch (e) {
    errs.push(`done: ${e.message}`);
  }
  await b.close();
  console.log(errs.length ? 'ERRORS\n' + errs.join('\n') : 'OK');
})();
