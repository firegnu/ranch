# 草稿：R64 正在自动重试的，能和正常干活分开

2026-12-26，ranch/main 记。草稿，未派；等 R63 做完、部署后再定做不做。

## 来历

paddock 主控 12-26 转来的第 3 条（最不急的一条）：「正在自动重试的，能和正常干活分开；有第几次、多久后再试更好。」

## 各家能做到哪一步（主控 12-26 查过）

| 家 | 能不能 | 依据 |
|---|---|---|
| Claude Code | 能，第几次、最多几次、多久后再试都有 | 会话记录里每次重试写一条 `system`／`api_error`，带 `retryAttempt`、`maxRetries`、`retryInMs`【实测 2.1.358，用的是 `-p`，界面版没测】。要查状态时读，没有钩子 |
| omp | 能，都有 | 扩展事件 `auto_retry_start`（`attempt`、`maxAttempts`、`delayMs`）【看 19.8.14 程序】。要换采集器，已经开着的要重开 |
| canter | 能，都有 | 事件流的 `ModelRetry`（`attempt`、`maxRetries`、`delaySeconds`）【看源码】 |
| pi | 只能推断在重试、第几次；多久后再试没有 | 重试事件不给扩展【查 1.11.0 类型定义】；出错的消息之后没有 `agent_settled` 就是还在重试 |
| Kimi | 不确定 | 程序内部有 `turn.step.retrying`，会不会写进会话记录没查到；本机没装，没测 |
| Codex | 不能 | 重试（`Reconnecting... 1/5`）只在屏幕上，不进会话记录，也没有钩子【查源码】 |
| amp | 不能 | 文档写明等重试时也报 `running` |
| agy | 不能 | 钩子文档里没有 |
