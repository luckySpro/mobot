#!/usr/bin/env bash
# 外部心跳：每分钟由 cron 调用。服务挂掉、调度器停转或有逾期任务时发群通知；恢复后再发一次。
# 服务进程内的看门狗只能在进程活着时告警，这个脚本覆盖“进程已经停了”的情况。
# 用法（crontab）：* * * * * MOBOT_URL=https://你的域名 ALERT_WEBHOOK=https://open.feishu.cn/... /opt/mobot/heartbeat.sh
set -uo pipefail
url="${MOBOT_URL:-http://127.0.0.1:8080}"
hook="${ALERT_WEBHOOK:?请设置 ALERT_WEBHOOK（飞书、企业微信或钉钉机器人地址）}"
state="${HEARTBEAT_STATE:-/var/lib/mobot/heartbeat.state}"
quiet="${HEARTBEAT_REPEAT_MINUTES:-30}"

body="$(curl -fsS --max-time 10 "$url/api/health" 2>&1)"
code=$?
if [ $code -ne 0 ]; then
  problem="服务无响应：$body"
elif ! grep -q '"status":"ok"' <<<"$body"; then
  problem="服务状态异常：$body"
else
  problem=""
fi

send() {
  local text="$1" payload
  text="${text//\\/\\\\}"; text="${text//\"/\\\"}"
  if [[ "$hook" == *feishu* || "$hook" == *larksuite* ]]; then
    payload="{\"msg_type\":\"text\",\"content\":{\"text\":\"$text\"}}"
  else
    payload="{\"msgtype\":\"text\",\"text\":{\"content\":\"$text\"}}"
  fi
  curl -fsS --max-time 10 -H 'Content-Type: application/json' -d "$payload" "$hook" >/dev/null
}

now=$(date +%s)
last=0
[ -f "$state" ] && last=$(cat "$state" 2>/dev/null || echo 0)
if [ -n "$problem" ]; then
  if [ $((now - last)) -ge $((quiet * 60)) ]; then
    send "【mobot】$problem（$(hostname)，$(date '+%F %T %Z')）" && echo "$now" >"$state"
  fi
  exit 1
fi
if [ "$last" != "0" ] && [ -f "$state" ]; then
  send "【mobot】服务已恢复（$(hostname)，$(date '+%F %T %Z')）" && rm -f "$state"
fi
