# 发布与强制升级

## 一次性准备：升级签名密钥

在自己的电脑上生成（只做一次，丢了私钥已安装的客户端就再也收不到升级）：

```sh
cd apps/desktop && pnpm install
pnpm tauri signer generate -w ~/.mobot/updater.key
```

- 私钥 `~/.mobot/updater.key` 的内容放进仓库 **Settings → Secrets → Actions** 的 `TAURI_SIGNING_PRIVATE_KEY`；设置了密码就再加 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。
- 公钥 `~/.mobot/updater.key.pub` 的内容放进 **Settings → Variables → Actions** 的 `TAURI_UPDATER_PUBKEY`。
- 私钥另外离线备份（U 盘或密码管理器）。不要提交到仓库。

没有设置时，发布照常出安装包，但安装包不带应用内升级能力，Actions 页面会有警告。

## 发布一个版本

1. 把版本号改成新版本并提交：根目录 `Cargo.toml` 的 `version`、`apps/desktop/Cargo.toml`、`apps/desktop/tauri.conf.json`、`apps/desktop/package.json`。四处必须一致。
2. Actions → **Release** → Run workflow，填版本号（如 `0.2.0`）。
   - **强制升级**：勾选后最低版本设为本次版本，旧客户端会弹出不能关闭的升级窗口。不勾选时最低版本取 `update-policy.json`。
   - **直接公开**：不勾选会留草稿，先下载安装包验收，再在 Releases 页面公开。
3. 草稿里应该有：服务端 `mobot-server_<版本>_linux-x64.tar.gz`、macOS 两个 dmg、Windows 安装包、Linux AppImage 和 deb、各平台 `SHA256SUMS`，以及 `latest.json`、`policy.json`、`policy.json.sig`（有签名密钥时）。

撤销强制升级的办法是发布一个更高的版本，不要删除已公开的 Release。

## 本地验证升级

`MOBOT_UPDATE_BASE` 指向一个本地目录或 http 地址（里面放 `latest.json`、`policy.json`、`policy.json.sig` 和安装包），客户端就从这里检查。测试构建要在配置里允许 http：`plugins.updater.dangerousInsecureTransportProtocol: true`，只用于测试。

## 验证记录

| 日期 | 平台 | 结果 |
| --- | --- | --- |
| 2026-12-25 | Linux x64（Xvfb，AppImage 调试构建） | 0.1.0 启动后 3 秒弹出强制升级窗口，主窗口隐藏；关闭请求和 Esc 无效；点“立即升级”下载、验签、替换 AppImage 并重启为 0.2.0，登录状态保留，不再弹窗。策略篡改、缓存不降级、网络失败不强制由单元测试覆盖。 |
| — | macOS、Windows | 未在真机验证，第一个正式版发布后补测。 |
