// 本机模拟 OpenAI 兼容流式接口，用于界面截图。
const http = require('http');
const reply = '好的，这是 **mobot** 的简短介绍：\n\n- 一句话交代任务，按时自动执行\n- 结果直接发到会话里，需要时先问你\n- 额度以 token 计，用量清楚可查\n\n有想定时做的事，直接告诉我就行。';
http.createServer((req, res) => {
  let body = '';
  req.on('data', (c) => (body += c));
  req.on('end', async () => {
    res.writeHead(200, { 'content-type': 'text/event-stream' });
    for (const ch of reply.match(/.{1,6}/gs)) {
      res.write(`data: ${JSON.stringify({ choices: [{ delta: { content: ch } }] })}\n\n`);
      await new Promise((r) => setTimeout(r, 15));
    }
    res.write(`data: ${JSON.stringify({ choices: [], usage: { prompt_tokens: 86, completion_tokens: 64 } })}\n\n`);
    res.end('data: [DONE]\n\n');
  });
}).listen(18090, '127.0.0.1');
