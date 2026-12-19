# 后续计划

<p align="right">
    <a href="../roadmap.md">English</a> | <strong>中文</strong>
</p>

计划把 ZapNG 的 Agent 做成一个 Harness，也就是一个独立的开源服务。终端只是它的客户端之一，TUI、IDE 插件、云端 worker 都可以驱动同一个引擎。

## Phase 1 — 自研 Agent Harness Core

- 从零实现一个独立的 Agent 服务，包括 Agent 循环、工具运行时、会话状态、提示词模板和提供商路由。ZapNG 是它的第一个客户端。
- 定义稳定的 IPC / JSON-RPC 协议，覆盖提示词、流式 Token、工具调用、文件 diff、状态和附件。
- 协议带版本号和能力协商，客户端与 Harness 可以各自升级。
- 同一个服务还可以接入其他客户端：headless 守护进程、独立 TUI、IDE 插件和其他终端。

## Phase 2 — 托管 Agent 运行时

- 同一个 Harness 运行在服务器上，接受任意客户端下发的任务。
- 异步任务委派：下发耗时长的任务，跟踪进度，过后再回来看结果。
- 每个任务一个隔离沙箱（容器或虚拟机），预装的工具链和 setup 脚本可以配置。
- 感知仓库的执行：clone、开分支、跑测试、lint、类型检查，并给出可以核对的终端日志和测试输出。
- Git 工作流集成：创建分支、提交和 pull request，并引用 diff 和日志。
- 每个任务有自己的密钥和网络策略，默认不能出网，需要时显式加入 allowlist。
- 多个任务并行，带配额、调度和取消。
- 完全可以自托管，不依赖任何 SaaS：单节点 Docker、多节点集群或自己的 Kubernetes 都行。

## Phase 3 — 多载体协作

- ZapNG 终端、独立 TUI、IDE 插件和 Web UI 共用一个账号。
- 会话接力：在 Web 上开始，到终端里继续，或者把终端会话交给桌面端的评审者。
- 后台 Agent 和多 Agent 团队：由 Lead Agent 拆解任务，分发给其他 Agent。
- Routines：定时运行任务，或者由 API 调用、仓库事件、CI 事件和 Issue tracker 事件触发。
- 入站渠道：从聊天工具（Slack、Discord、Telegram）和 Webhook 把任务推给 Harness。
- 出站集成：GitHub、GitLab、Gitea、Issue tracker、CI 系统和代码评审。
- 实时观察远程运行：流式日志、中间 diff，以及运行中的介入和取消。
- 会话和任务可以生成分享链接，带权限范围，供团队评审。
- 全部开源并且可以自托管：Harness、沙箱运行时、Web UI 和各项集成。

> 以上各项仍在探索，可能调整。
