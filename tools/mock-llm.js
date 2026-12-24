// 本机模拟 OpenAI 兼容接口，用于界面截图：流式对话 + 非流式定时任务（按标题给不同结果）。
const http = require('http');
const reply = '好的，这是 **mobot** 的简短介绍：\n\n- 一句话交代任务，按时自动执行\n- 结果直接发到会话里，需要时先问你\n- 额度以 token 计，用量清楚可查\n\n有想定时做的事，直接告诉我就行。';
const results = [
  ['早报', '**今日 AI 早报**\n\n1. 多家厂商发布新一代推理模型，长上下文成本继续下降\n2. 开源社区推出轻量级 Agent 框架，主打本地运行\n3. 欧盟 AI 法案细则进入意见征集阶段\n\n> 以上为演示数据。'],
  ['汇率', '**美元兑新台币 31.42**\n\n- 较昨日 -0.18%\n- 近 7 日区间 31.38 – 31.66\n- 尚未低于 31，暂不提醒'],
  ['周报', '**本周周报（草稿）**\n\n- 完成：mobot 定时任务与共享能力上线\n- 进行中：多语言界面\n- 下周：部署到服务器，邀请 3 位用户试用'],
  ['周末', '**本周末好去处**\n\n- 华山文创园：独立书展（免费）\n- 大安森林公园：周六早市\n- 天气：周六晴 24°C，周日午后阵雨'],
  ['论文', '**本周论文速读**\n\n1. 小模型蒸馏的新方法：用 10% 数据达到 95% 效果\n2. 多智能体协作中的记忆共享\n3. 长文本检索的评测基准'],
];
http.createServer((req, res) => {
  let body = '';
  req.on('data', (c) => (body += c));
  req.on('end', async () => {
    let j = {};
    try { j = JSON.parse(body); } catch {}
    if (!j.stream) {
      const sys = (j.messages || []).map((m) => (typeof m.content === 'string' ? m.content : '')).join('\n');
      if (sys.includes('[模拟失败]')) { res.writeHead(400, { 'content-type': 'application/json' }); res.end('{"error":{"message":"demo failure"}}'); return; }
      let content = (results.find(([k]) => sys.includes(k)) || results[0])[1];
      // 修改结果：按“第二条写详细一点”改原文第二条，其余不动。
      const m = sys.match(/【原结果】\n([\s\S]*?)\n\n【修改要求】/);
      if (m) {
        content = m[1].replace(/^2\. (.*)$/m, '2. $1。框架支持离线模型与插件沙箱，安装包不到 20 MB，适合在个人电脑上长期运行').replace(/\n\n> 以上为演示数据。$/, '\n\n> 以上为演示数据（已按要求修改第 2 条）。');
      }
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ choices: [{ message: { role: 'assistant', content } }], usage: { prompt_tokens: 420, completion_tokens: 180 } }));
      return;
    }
    res.writeHead(200, { 'content-type': 'text/event-stream' });
    for (const ch of reply.match(/.{1,6}/gs)) {
      res.write(`data: ${JSON.stringify({ choices: [{ delta: { content: ch } }] })}\n\n`);
      await new Promise((r) => setTimeout(r, 15));
    }
    res.write(`data: ${JSON.stringify({ choices: [], usage: { prompt_tokens: 86, completion_tokens: 64 } })}\n\n`);
    res.end('data: [DONE]\n\n');
  });
}).listen(18090, '127.0.0.1');
