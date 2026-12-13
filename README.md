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
- 服务端 + 各类客户端：H5 / PWA、桌面端（macOS / Windows / Linux）、iOS / Android，客户端内置升级机制

## 技术栈

Rust（Axum、SeaORM + SQLite、apalis、Rig）· Tauri 2 · Vue 3 + Vite · Agent Skills 标准

## 开发约定

- 直接在 `main` 上开发（D17），每完成一步运行 `scripts/checkpoint.sh "<阶段>" "<完成了什么>" "<下一步>"` 提交并推送。
- 界面先出效果图，确认后再写代码；配色用鉴色（中国传统色）设计令牌。

© M&J Group · 473276@qq.com
