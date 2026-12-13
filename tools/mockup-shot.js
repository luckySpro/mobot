const { chromium } = require('playwright');
(async () => {
  const [html, out] = process.argv.slice(2);
  const b = await chromium.launch();
  for (const page of ['home','chat','drawer','settings','discover']) for (const theme of ['light','dark']) for (const [w,h,tag] of [[390,844,'mobile'],[1440,900,'desktop']]) {
    const p = await b.newPage({ viewport: { width: w, height: h }, deviceScaleFactor: 1 });
    await p.goto(`file://${html}?view=${page}&theme=${theme}`, { waitUntil: 'networkidle' });
    await p.evaluate(() => document.fonts.ready);
    const over = await p.evaluate(() => document.documentElement.scrollWidth > innerWidth);
    await p.screenshot({ path: `${out}/${page}-${theme}-${tag}.png`, fullPage: false });
    if (over) console.log('OVERFLOW', page, theme, tag);
    await p.close();
  }
  await b.close();
})();
