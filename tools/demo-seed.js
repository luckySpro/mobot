// 给空数据目录灌演示数据，供截图脚本使用。先启动服务和 tools/mock-llm.js，并建好管理员 dicky。
// 用法：node tools/demo-seed.js http://127.0.0.1:18080
const base = process.argv[2];
let token = '';
async function call(method, path, body) {
  const headers = { 'content-type': 'application/json' };
  if (token) headers.authorization = `Bearer ${token}`;
  const r = await fetch(`${base}/api${path}`, { method, headers, body: body && JSON.stringify(body) });
  const text = await r.text();
  if (!r.ok) throw new Error(`${method} ${path} ${r.status} ${text}`);
  return (r.headers.get('content-type') || '').includes('json') && text ? JSON.parse(text) : text;
}
const login = async (username) => { token = ''; token = (await call('POST', '/auth/login', { username, password: 'demo-pass-123', remember: true, device_name: null })).token; };
const say = async (assistant, content) => {
  const c = await call('POST', `/assistants/${assistant}/open`);
  await call('POST', `/conversations/${c.id}/messages`, { content });
};
const task = (assistant_id, title, schedule, prompt = title, enabled = true) => call('POST', '/tasks', { assistant_id, title, prompt, skill_id: null, schedule, timezone: 'Asia/Taipei', enabled, use_web: false, notify_url: null });
const assistant = (name, avatar, duty) => call('POST', '/assistants', { name, avatar, duty });
(async () => {
  await login('dicky');
  const p = await call('POST', '/admin/providers', { name: '演示', kind: 'openai', base_url: 'http://127.0.0.1:18090/v1', api_key: 'sk-demo', enabled: true });
  await call('POST', '/admin/models', { provider_id: p.id, model: 'demo', label: '演示模型', multiplier: '1', enabled: true, is_default: true });
  await call('PUT', '/admin/settings', { changes: [{ key: 'runtime.max_retries', value: 0 }] });
  await call('POST', '/admin/users', { username: 'xiaolin', display_name: '小林', password: 'demo-pass-123', role: 'member' });

  // 小林分享一个任务，dicky 订阅
  await login('xiaolin');
  const [own] = await call('GET', '/assistants');
  const paper = await task(own.id, '每周论文速读', { kind: 'weekly', time: '08:00', days: [1] });
  const share = await call('POST', '/shares', { task_id: paper.id, title: '每周论文速读', description: '每周一挑三篇值得读的论文，各用一句话说清楚', category: '学习', allow_copy: true });
  const publish = async (t, title, description, category, open = false) => {
    await call('POST', `/tasks/${t.id}/run`, { model_id: null });
    await new Promise((r) => setTimeout(r, 900));
    const [run] = await call('GET', `/runs?task_id=${t.id}`);
    const source = { source: 'run', id: run.id };
    const d = await call('POST', '/posts/draft', source);
    return call('POST', '/posts', { source, title, description, category, content: d.content, confirm_private: true, open_subscription: open });
  };
  await publish(paper, '三篇值得读的小模型论文', '蒸馏、协作记忆和长文本检索，各一句话', '学习');
  const fx = await task(own.id, '每日汇率', { kind: 'daily', time: '09:30' });
  await publish(fx, '美元兑新台币走势', '附近 7 日区间', '金融', true);
  const trip = await task(own.id, '周末去哪', { kind: 'weekly', time: '18:00', days: [5] }, '周末活动');
  await publish(trip, '本周末台北好去处', '', '生活', true);

  await login('dicky');
  await call('POST', `/shares/${share.id}/subscribe`, { price: 0 });
  const [mo] = await call('GET', '/assistants');
  await say(mo.id, '介绍一下 mobot');
  await call('POST', '/conversations', { assistant_id: mo.id, title: null });
  await say(mo.id, '周末去哪里玩比较好？');
  const news = await assistant('早报员', 'yin', '整理 AI 领域的新闻。每次挑三条，每条一句话，说明为什么重要，附来源链接。');
  const rate = await assistant('行情哨', 'yue', '查美元兑新台币汇率，和上次比较，变化明显时放在第一行说。');
  const week = await assistant('周报手', 'ye', '把我提到的工作整理成周报：完成、进行中、下周计划。');
  const a = await task(news.id, 'AI 早报', { kind: 'daily', time: '09:00' });
  await task(news.id, '周末好去处', { kind: 'weekly', time: '18:00', days: [5] }, '周末活动', false);
  const b = await task(rate.id, '汇率提醒', { kind: 'interval', minutes: 60 });
  const f = await task(week.id, '每周周报', { kind: 'weekly', time: '17:00', days: [5] }, '写周报 [模拟失败]');
  for (const t of [a, a, b, f]) {
    await call('POST', `/tasks/${t.id}/run`, { model_id: null });
    await new Promise((r) => setTimeout(r, 900));
  }
  await say(news.id, '以后少讲融资，多讲开源');
})().catch((e) => { console.error(e.message); process.exit(1); });
