# Roadmap

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/roadmap.md">中文</a>
</p>

The plan is to move ZapNG's agent into a harness: a standalone open-source service that the terminal drives as one client among others, such as a TUI, an IDE plugin or a cloud worker.

## Phase 1 — Build the agent harness core

- A standalone agent service written from scratch (agent loop, tool runtime, session state, prompt templates, provider routing), with ZapNG as its first client.
- A stable IPC / JSON-RPC protocol for prompts, streaming tokens, tool calls, file diffs, status and attachments.
- A protocol version and capability negotiation, so that clients and the harness upgrade independently.
- Other clients of the same service: a headless daemon, a standalone TUI, IDE plugins and other terminals.

## Phase 2 — Hosted agent runtime

- The same harness running on a server and accepting tasks from any client.
- Async task delegation: start long-running work, watch its progress, come back later.
- An isolated sandbox per task (a container or a VM), with configurable preinstalled toolchains and setup scripts.
- Repo-aware execution: clone, branch, run tests, lint and type-check, with terminal logs and test output that can be verified.
- Git workflow integration: branches, commits and pull requests that cite diffs and logs.
- Secrets and a network policy per task: offline by default, with an explicit allowlist where egress is needed.
- Several tasks in parallel, with quotas, scheduling and cancellation.
- Fully self-hostable, with no mandatory SaaS dependency: single-node Docker, a multi-node cluster, or your own Kubernetes.

## Phase 3 — Multi-surface collaboration

- One account shared across the ZapNG terminal, the headless TUI, IDE plugins and a web UI.
- Session handoff: start on the web and continue in the terminal, or hand a terminal session to a reviewer on a desktop.
- Background agents and multi-agent teams: a lead agent splits the work and dispatches subtasks to peer agents.
- Routines: a task run on a schedule, by an API call, or on repository, CI and issue-tracker events.
- Inbound channels: tasks pushed into the harness from chat (Slack, Discord, Telegram) and webhooks.
- Outbound integrations: GitHub, GitLab, Gitea, issue trackers, CI systems and code review.
- Live observation of remote runs: streaming logs, intermediate diffs, steering and cancellation mid-run.
- Shareable links to conversations and tasks for team review, with permission scopes.
- Everything open source and self-hostable: the harness, the sandbox runtime, the web UI and the integrations.

> These items are exploratory and may change.
