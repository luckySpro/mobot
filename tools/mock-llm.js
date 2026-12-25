// 本机模拟 OpenAI 兼容接口，用于界面截图：流式对话 + 非流式定时任务（按标题给不同结果）。
const http = require('http');
const reply = '好的，这是 **mobot** 的简短介绍：\n\n- 一句话交代任务，按时自动执行\n- 结果直接发到会话里，需要时先问你\n- 额度以 token 计，用量清楚可查\n\n有想定时做的事，直接告诉我就行。';
const results = [
  ['早报', '**今日 AI 早报**\n\n1. 多家厂商发布新一代推理模型，长上下文成本继续下降\n2. 开源社区推出轻量级 Agent 框架，主打本地运行\n3. 欧盟 AI 法案细则进入意见征集阶段\n\n> 以上为演示数据。'],
  ['汇率', '**美元兑新台币 31.42**\n\n- 较昨日 -0.18%\n- 近 7 日区间 31.38 – 31.66\n- 尚未低于 31，暂不提醒'],
  ['周报', '**本周周报（草稿）**\n\n- 完成：mobot 定时任务与共享能力上线\n- 进行中：多语言界面\n- 下周：部署到服务器，邀请 3 位用户试用'],
  ['周末', '**本周末好去处**\n\n- 华山文创园：独立书展（免费）\n- 大安森林公园：周六早市\n- 天气：周六晴 24°C，周日午后阵雨'],
  ['摘要要求', '**昨天的进展**\n\n- **早报员**：AI 早报运行了 2 次，重点是推理模型的长上下文成本继续下降\n- **行情哨**：美元兑新台币 31.42，较前一日 -0.18%\n\n**需要你处理**\n\n- 周报手的“每周周报”运行失败，模型服务报错，可以点重跑'],
  ['论文', '**本周论文速读**\n\n1. 小模型蒸馏的新方法：用 10% 数据达到 95% 效果\n2. 多智能体协作中的记忆共享\n3. 长文本检索的评测基准'],
];
// 对话里提到这些词时调用工具，用来演示确认卡片和联网过程。
const toolCalls = [
  ['每天', 'propose_task', { title: '开源早报', prompt: '整理过去 24 小时最值得关注的 3 个开源项目动态，每条一句话，说明为什么重要，附来源链接。', schedule: { kind: 'daily', time: '09:00' }, use_web: true }],
  ['以后都', 'remember', { content: '汇报先说结论，再说细节，不用寒暄' }],
  ['记住这个格式', 'propose_skill', { name: '周报格式', description: '按固定三段写周报', body: '1. 本周完成：每条一行，写结果不写过程\n2. 进行中：写进度和卡点\n3. 下周计划：不超过 3 条' }],
  ['私有仓库', 'request_credential', { name: 'GitHub', domain: 'api.github.com', reason: '读取私有仓库需要访问令牌，可以在 GitHub 的 Settings → Developer settings 里创建。' }],
  ['看看', 'fetch_url', { url: 'https://example.com/' }],
];
const afterTool = {
  propose_task: '可以。我每天早上 9 点整理一次，只讲开源、不讲融资。',
  remember: '好，点一下“记住”，以后都这样来。',
  propose_skill: '好，这个格式以后可以直接用 `/周报格式` 调用。',
  request_credential: '要先有访问令牌才能读私有仓库，请在下面填写。',
  fetch_url: '这个网页是一个示例页面，用来放在文档里举例，没有实际内容。',
};
http.createServer((req, res) => {
  let body = '';
  req.on('data', (c) => (body += c));
  req.on('end', async () => {
    let j = {};
    try { j = JSON.parse(body); } catch {}
    if (!j.stream) {
      const sys = (j.messages || []).map((m) => (typeof m.content === 'string' ? m.content : '')).join('\n');
      if (sys.includes('[模拟失败]')) { res.writeHead(400, { 'content-type': 'application/json' }); res.end('{"error":{"message":"demo failure"}}'); return; }
      // 从对话生成技能。
      if (sys.includes('可复用的技能')) {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ choices: [{ message: { role: 'assistant', content: '```json\n' + JSON.stringify({ name: 'AI早报', description: '每天整理 3 条 AI 要闻，每条一句话', body: '## 目标\n整理过去 24 小时最重要的 3 条 AI 新闻。\n\n## 步骤\n1. 只选有实际影响的发布、开源和政策\n2. 每条一句话，先说结论\n3. 末尾注明数据来源\n\n## 格式\n- 标题：**今日 AI 早报**\n- 编号列表，最多 3 条' }) + '\n```' } }], usage: { prompt_tokens: 640, completion_tokens: 120 } }));
        return;
      }
      // 定时任务联网演示：标题含“汇率”时先要求抓网页，用来演示联网前确认。
      if (j.tools && sys.includes('汇率') && !(j.messages || []).some((m) => m.role === 'tool')) {
        res.writeHead(200, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ choices: [{ message: { role: 'assistant', content: null, tool_calls: [{ id: 'c1', type: 'function', function: { name: 'fetch_url', arguments: JSON.stringify({ url: 'https://rate.example.com/usd-twd?key={{cred:行情}}' }) } }] } }], usage: { prompt_tokens: 380, completion_tokens: 40 } }));
        return;
      }
      let content = (results.find(([k]) => (k === '摘要要求') === sys.includes('【摘要要求】') && sys.includes(k)) || results[0])[1];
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
    const last = (j.messages || []).at(-1) || {};
    const ask = typeof last.content === 'string' ? last.content : '';
    const tool = j.tools && last.role === 'user' && toolCalls.find(([k]) => ask.includes(k));
    if (tool) {
      res.write(`data: ${JSON.stringify({ choices: [{ delta: { tool_calls: [{ index: 0, id: 'c1', function: { name: tool[1], arguments: JSON.stringify(tool[2]) } }] } }] })}\n\n`);
      res.end(`data: ${JSON.stringify({ choices: [], usage: { prompt_tokens: 900, completion_tokens: 60 } })}\n\ndata: [DONE]\n\n`);
      return;
    }
    const prev = last.role === 'tool' ? (j.messages.at(-2).tool_calls?.[0]?.function?.name ?? '') : '';
    const answer = afterTool[prev] ?? (ask.includes('早报') ? results[0][1].replace('3. 欧盟 AI 法案细则进入意见征集阶段', '3. 欧盟公布 AI 法案细则的征求意见稿') : null) ?? (ask.includes('详细') ? (reply + '\n\n').repeat(12) : reply);
    for (const ch of answer.match(/.{1,6}/gs)) {
      res.write(`data: ${JSON.stringify({ choices: [{ delta: { content: ch } }] })}\n\n`);
      await new Promise((r) => setTimeout(r, 15));
    }
    res.write(`data: ${JSON.stringify({ choices: [], usage: { prompt_tokens: 86, completion_tokens: 64 } })}\n\n`);
    res.end('data: [DONE]\n\n');
  });
}).listen(18090, '127.0.0.1');
