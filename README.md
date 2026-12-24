# mobot

云端常驻的 AI 助手：智能体在服务端按需唤醒运行，电脑关机后定时任务照常执行；手机、网页和桌面端负责对话、查看结果、审批与配置。

当前阶段：**规划**。方案、决策和进度都在 [`docs/v1`](docs/v1/)：

- [PLAN.md](docs/v1/PLAN.md)：完整方案基线（目标、架构、模块、技术选型、路线图、风险）
- [DECISIONS.md](docs/v1/DECISIONS.md)：编号决策，只追加
- [DEVPLAN.md](docs/v1/DEVPLAN.md)：执行版开发计划（阶段、切片、门槛、待拍板事项）
- [PROGRESS.md](docs/v1/PROGRESS.md)：进度日志，中断后从最后一行的“下一步”继续

![总体架构](docs/v1/images/architecture.png)

## 核心能力

- 对话形成结果，结果可多轮迭代、版本对比与回滚
- 一步导入其他平台写好的技能（SKILL.md：文件、粘贴、Git 仓库、技能市场链接）
- 定时 / 事件触发，智能体按需唤醒，无任务时不占计算资源
- 多厂商模型按协议模式配置；密钥只在出口网关注入，智能体拿不到明文
- 服务端 + 各类客户端：目前可用的是 H5 网页版；PWA 安装、桌面端（macOS / Windows / Linux）、iOS / Android 及客户端升级机制在阶段 2 规划中，尚未开始

## 技术栈

Rust（Axum、SeaORM + SQLite、apalis、Rig）· Tauri 2 · Vue 3 + Vite · Agent Skills 标准

## 开发约定

- 直接在 `main` 上开发（D17），每完成一步运行 `scripts/checkpoint.sh "<阶段>" "<完成了什么>" "<下一步>"` 提交并推送。
- 界面先出效果图，确认后再写代码；配色用鉴色（中国传统色）设计令牌。

© M&J Group · 473276@qq.com

## 截图

真实服务（`target/release/mobot`）+ 演示账号，由 `node tools/app-shot.js http://127.0.0.1:8080 docs/screenshots/app` 生成。

| 登录（深色，手机） | 抽屉（深色，手机） |
| --- | --- |
| ![](docs/screenshots/app/login-dark-mobile.png) | ![](docs/screenshots/app/drawer-dark-mobile.png) |
| 设置中心，有一项未保存（深色，电脑） | 用户管理（浅色，电脑） |
| ![](docs/screenshots/app/settings-dark-desktop.png) | ![](docs/screenshots/app/users-light-desktop.png) |

### 定时任务与共享能力（1.2–1.4）

由 `node tools/app-shot-12.js http://127.0.0.1:8080 docs/screenshots/app12` 生成（演示数据，模型为本机模拟服务 `tools/mock-llm.js`）。

| 会话列表：定时与订阅色标（浅色，电脑） | 发现：分类、出钱方式筛选（浅色，电脑） |
| --- | --- |
| ![](docs/screenshots/app12/home12-light-desktop.png) | ![](docs/screenshots/app12/discover-light-desktop.png) |
| 发现（深色，手机） | 结果库（深色，手机） |
| ![](docs/screenshots/app12/discover-dark-mobile.png) | ![](docs/screenshots/app12/results-dark-mobile.png) |
| 定时任务编辑（浅色，电脑） | 用量总览（深色，电脑） |
| ![](docs/screenshots/app12/task-edit-light-desktop.png) | ![](docs/screenshots/app12/overview-dark-desktop.png) |
| 技能（浅色，手机） | 订阅会话（深色，手机） |
| ![](docs/screenshots/app12/skills-light-mobile.png) | ![](docs/screenshots/app12/sub-chat-dark-mobile.png) |

### 补完第一阶段：版本对比、试运行、联网与沙箱、多语言

由 `node tools/app-shot-13.js http://127.0.0.1:8080 docs/screenshots/app13` 生成。

| 结果版本对比（浅色，电脑） | 按要求修改结果（深色，手机） |
| --- | --- |
| ![](docs/screenshots/app13/results-compare-light-desktop.png) | ![](docs/screenshots/app13/results-revise-dark-mobile.png) |
| 技能试运行（深色，手机） | 联网与沙箱（深色，手机） |
| ![](docs/screenshots/app13/skills-trial-dark-mobile.png) | ![](docs/screenshots/app13/egress-dark-mobile.png) |
| 英文界面（浅色，手机） | 日文抽屉（深色，手机） |
| ![](docs/screenshots/app13/i18n-results-light-mobile-en.png) | ![](docs/screenshots/app13/i18n-drawer-dark-mobile-ja.png) |

## 本地开发

```sh
cd web && pnpm install && pnpm build && cd ..   # 前端产物嵌进二进制
cargo run -p mobot-server -- create-admin --username admin   # 密码取环境变量 MOBOT_ADMIN_PASSWORD
cargo run -p mobot-server -- serve
# 前端热更新：另开终端 cd web && pnpm dev（/api 代理到 127.0.0.1:8080）
```
