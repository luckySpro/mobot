# 部署到 AWS Lightsail（D16）

一台 2 GB 以上的 Lightsail 实例 + 自有域名。服务是一个二进制和一个 SQLite 文件。

## 首次部署

1. Lightsail 控制台：绑定静态 IP；防火墙只开 22、80、443；开启自动快照。
2. 域名 A 记录指向静态 IP。
3. 在实例上：

   ```sh
   sudo useradd --system --home /var/lib/mobot --create-home --shell /usr/sbin/nologin mobot
   sudo install -m 755 mobot /usr/local/bin/mobot          # CI 产物 mobot-linux-x64
   sudo install -m 644 deploy/mobot.service /etc/systemd/system/mobot.service
   sudo systemctl daemon-reload && sudo systemctl enable --now mobot
   # 创建第一个管理员（密码走环境变量，不进命令历史）
   read -rs MOBOT_ADMIN_PASSWORD && export MOBOT_ADMIN_PASSWORD
   sudo -u mobot -E MOBOT_DATA_DIR=/var/lib/mobot /usr/local/bin/mobot create-admin --username dicky
   ```

4. 安装 Caddy，把 `deploy/Caddyfile` 里的域名改成自己的，放到 `/etc/caddy/Caddyfile`，`sudo systemctl reload caddy`。
5. 浏览器打开 `https://你的域名/api/version` 确认。

## 主密钥

首次启动会在 `/var/lib/mobot/master.key` 生成主密钥，用来加密设置中心里的敏感项。
**请立即离线备份**；丢失后已保存的密钥类配置无法解密，需要重新填写。
也可以改用环境变量：在 `/etc/mobot/env`（权限 600）里写 `MOBOT_MASTER_KEY=<base64 32 字节>`。

## 升级

替换 `/usr/local/bin/mobot` 后 `sudo systemctl restart mobot`。数据库迁移在启动时自动执行；
升级前 `deploy/backup.sh` 先备份一次。

## 心跳告警

服务里自带看门狗：调度器超过 2 分钟没检查、或有任务逾期超过设置中心“通知 · 逾期告警分钟数”，会给管理员的通知地址发消息（30 分钟内最多一次）。进程本身停掉时它发不出来，所以再加一个外部心跳：

```sh
sudo install -m 755 deploy/heartbeat.sh /opt/mobot/heartbeat.sh
# crontab -e（mobot 用户）
* * * * * MOBOT_URL=https://你的域名 ALERT_WEBHOOK=https://open.feishu.cn/open-apis/bot/v2/hook/xxx /opt/mobot/heartbeat.sh
```

服务无响应或 `/api/health` 不是 `ok` 时发群通知，之后每 30 分钟重复一次，恢复后再发一条“已恢复”。

## 脚本沙箱（可选）

带脚本的技能（B 类）需要 Docker 和 gVisor：

```sh
sudo apt-get install -y docker.io
# 按 https://gvisor.dev/docs/user_guide/install/ 安装 runsc 并注册为 Docker 运行时
sudo usermod -aG docker mobot && sudo systemctl restart mobot
docker pull python:3.12-slim
```

然后在“设置中心 · 出口”打开“脚本沙箱”，在“联网与沙箱”页点“运行自检”，看到“可用”即可。没开时，B 类技能只把说明交给模型，脚本不执行。

## 备份

`deploy/backup.sh` 做在线一致性备份并上传 S3（需要实例上装 `sqlite3` 与 `aws` CLI，并给实例一个只允许写该桶的 IAM 凭证）。

## Docker（可选）

```sh
docker build -t mobot .
docker run -d --name mobot -p 127.0.0.1:8080:8080 -v mobot-data:/data mobot
```
