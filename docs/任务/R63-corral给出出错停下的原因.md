# 任务：agent 因为 API 出错停下时，corral 认得出，并给出原因（R63）

2026-12-26，ranch/main 交给 ranch/dev-r63（Codex，碰要害：gpt-6.3-astra / xhigh）。
路由：碰要害 / 交叉审查要 / 影响面：碰要害（路由：重（置信 0.97）、要、碰要害）
类型：功能变更
依据：本轮让出错停下的一轮认得出、给出原因；不做“正在自动重试”（另开 R64）。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

12-26 paddock 主控转来，用户已同意发给 ranch：agent 因为 API 出错停下时，用户想马上知道。按重要程度：

1. 「出错的原因：status 里给一个短的类别（例如限额、登录失效、网络、服务端错误、不认识），能拿到原文就再给一句截短的说明。下一次新输入后清掉。原文里可能有密钥、请求内容之类的，要不要给、怎么截，你定。」
2. 「Codex、pi、omp、amp 也能认出“出错停下”。」
3. 「正在自动重试的，能和正常干活分开」——拆到 R64，本轮不做。

「字段和做法你定，现有字段的意思请不要变。」

## 现状（主控 12-26 查过，标了怎么查的）

| 家 | 现在 corral 报什么 | 出错的原因从哪来 |
|---|---|---|
| Claude Code 2.1.358 | `StopFailure`【实测】 | 钩子输入的 `error` 就是类别（`rate_limit`、`authentication_failed`、`server_error`、`billing_error` 等，见官方 hooks 文档），`last_assistant_message` 是报错原文【实测 401、429、500】。corral 现在没记 `error` |
| Codex 0.180.0 | **一直是 `working`**【实测】。出错的一轮不跑 `Stop` 钩子，`wait` 等不到、`send --after` 提醒不来。CONTRACT 写的「出错也报 `Stop`」是错的 | 会话记录里那一轮的 `task_complete` 带 `error:{message,codex_error_info}`【实测】：429 用完额度是 `"usage_limit_exceeded"`，500 是 `"internal_server_error"`，401 是 `{"http_connection_failed":{"http_status_code":401}}`，断网是 `"other"`。正常结束没有 `error` |
| pi 1.11.0 | `Stop`【看代码】 | 采集器已经记下的最后一条 assistant 消息：`stopReason:"error"` 和 `errorMessage`，不用换采集器 |
| omp 19.8.14 | `Stop`【看代码】 | 已经记下的 `agent_end` 最后一条 assistant 消息，同上 |
| amp | 已经报 `StopFailure`【看代码】，paddock 说没有是看漏了 | 插件接口的 `agent.end` 只有 `status:"error"`，没有原因【查文档】 |
| agy | `StopFailure`【看代码】 | `Stop` 钩子的 `error` 是一句文字【查文档】，没有类别 |
| Kimi | `StopFailure`【看代码】 | `StopFailure` 钩子带错误名和说明【查源码】；本机没装，没实测 |
| canter | `StopFailure`【看代码】 | `turn.completed` 的 `turn.error.message`【R56a 实测】，是一句固定说法，没有类别 |

- Claude Code、Codex 的实测办法：隔离的 HOME／`CODEX_HOME`、假 key、本机假服务器回 401／429／500，不联网、不花钱。Codex 那次用隔离的 `CORRAL_HOME` 真的跑了界面版，出错 20 秒后 `status` 仍是 `working`、`last_event` 是 `UserPromptSubmit`。
- 出错的那一轮之后，`corral reply` 返回的是**上一轮**的回复，看不出这一轮失败了。

## 先读

- `crates/corral/src/hooks.rs` 的 `run`、`command`；`crates/corral/src/events.rs` 的 `update`、`observe_transcript`；`crates/corral/src/events/raw.rs` 的 `settle`、`apply_raw`；`crates/corral/src/agents/` 各家，尤其 `claude.rs` 的 `transcript_interrupt`；`crates/corral/src/cli.rs` 的 `status_from_pen`、`"reply"`。
- `docs/CONTRACT.md` 里 `interrupted`（含 R24、R25）、`corral history`（R61）、`command`（R47c）几节。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r63`，分支 `r63`（已从 main 建好）。只动 `crates/corral` 和 `docs/`。
- 编译和测试前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r63`。

## 要做的

1. `corral status` 加只读字段 `failure`（`wait` 的输出里有同样的状态字段，也带上）。最近一轮是出错停下的，给：

   ```json
   "failure": {"category": "limit", "message": "You've hit your usage limit. …", "truncated": false, "at": 1798266719.4}
   ```

   其他情况（没出错、被打断、认不出、不认识的程序）都是 `null`。下一次新输入开始一轮，或换了会话，就清成 `null`。
2. `category` 只取这几个：`limit`（限额、限速、欠费）、`auth`（登录失效、没有权限）、`network`（连不上、断开、超时）、`server`（服务端错误、过载）、`request`（请求被拒：内容太长、模型不存在、违反规定等）、`unknown`。来源直接给了类别或状态码的照它分，只有文字的按文字分，分不出就 `unknown`，不硬猜。各家怎么对应写进 CONTRACT。
3. `message` 只在来源有报错文字时给，否则 `null`。只取第一行，最多 200 个字符，超了截断并标 `truncated:true`。给之前去掉像密钥的部分（`sk-…`、`Bearer …`、很长的随机串等，换成 `[已隐去]`）和网址里 `?` 后面的内容。**在写进 `events`、`cursor` 之前就处理好**，不把没处理的原文新写到 corral 的文件里（pi、omp 的采集器原来就整条记下消息，照旧）。
4. Codex 出错停下时认得出：照 `transcript_interrupt` 的办法，查状态时从会话记录末尾认本会话、晚于最近一次输入的、带 `error` 的 `task_complete`，按 `StopFailure` 处理，时间用记录里的时间。这样 `status` 是 `idle`，`wait` 能返回，`send --after` 提醒能送到。已经在跑的 Codex 不用重开。
5. pi、omp 最后一轮出错的，`last_event` 从 `Stop` 改报 `StopFailure`，状态仍是 `idle`。被打断的照旧报 `Interrupt`。
6. 还在自动重试的，不能报成出错停下。omp 现有的等待时间不够区分时，看 `agent_end` 有没有别的标记能用；做不到的写进 CONTRACT 的限制，不要猜。
7. `corral reply` 的输出在最近一轮出错时多带 `failure`，`text` 照旧。没出错时不多这个字段。
8. `corral history` 不给原因，字段不变；Codex、pi、omp 出错停下的段，`event` 会变成 `StopFailure`。
9. 现有字段的意思、`state` 的取值、`wait` 的 `result` 和退出码都不变。`events` 只加字段；新旧 corral 混着读同一个 agent 时互不出错。
10. 更新 CONTRACT（字段、对应表、各家限制、对 paddock 的影响、要不要换共用 helper、哪几家要重开才生效），改掉「Codex 出错也报 `Stop`」那句；DESIGN 写一条做法和理由；`AGENT_USAGE.md` 里提一句 `failure`。

## 怎么算做完

- 出错停下以后，`status` 给得出类别；能拿到原文的，再给一句截短的说明；下一次新输入后清掉。
- Codex、pi、omp 出错停下时能认出来；amp 照旧认得出，原因给 `unknown`。
- Codex 出错以后，`wait` 会返回，`send --after` 的提醒会送到。
- 现有字段的意思没变。
- 验证：每家一条针对的测试（用上表里实测或文档里的真实格式），先确认它们在改之前失败；边角要有：正常结束、被打断、出错后马上又有新输入、自动重试中、会话记录末尾只写了一半、`message` 里夹着像密钥的串和很长的多行文字。Claude Code、Codex 各用隔离目录、假 key 和本机假服务器真跑一次。最后 `cargo test --all-targets --no-fail-fast`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 各跑一次。觉得不够，在回复里说，不要自己加。

## 不要做

- 不做“正在自动重试”的字段（R64）；不改 paddock、pony 的提醒；不改 `corral-dispatch`、corral 技能（`SKILL.md`）。
- 不用真的账号、真的 key，不向外面的服务发请求，不制造真的限额或登录失败；不读用户自己的会话记录。
- 测试只用隔离的 HOME、CORRAL_HOME；不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不用 Python。不改别的仓库，不改 `HANDOFF.md`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事，停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r63` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：八家沿用 `idle` 和 `StopFailure`，`status`、`wait` 给 `failure`，`reply` 仅出错时附上它，保留原回复和退出码。新输入、切换主会话清空原因。Codex 从会话记录补认，pi、omp 等整轮结束再判，历史只记事件名。新增说明落盘前脱敏、只留首行最多 200 字。事件仍为 v1/v2，cursor 11 → 12，更新了对应快照、CONTRACT、DESIGN 和 AGENT_USAGE。对 paddock 是兼容新增，现有调用不用改。
- 验证：先跑八家的针对测试，旧实现分别缺原因、Codex 仍 working、pi 和 omp 仍报 Stop。修改后全部通过，覆盖正常结束、打断、新输入和换会话、重试、半行、跨会话、脱敏截短、旧缓存重放、历史、Codex 的 wait 和 send --after 实际送达合成接收端。另用隔离 HOME、CORRAL_HOME、假 key、限制外连的沙箱和本机假服务器，真跑 Claude Code 2.1.358、Codex 0.180.0 交互版。401 后均报 idle / StopFailure / auth，wait 返回 idle，首轮 reply 报 no_reply 并附原因，events 和 cursor 无假密钥原文。实测实例都已停掉。前台跑完 `cargo test --all-targets --no-fail-fast`（602 通过、0 失败、原有 20 忽略）、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 和 `git diff --check`，均通过。
- 拿主意的地方：没有需要主控决定的事。Codex 的 task_complete 只有轮号，候选记录在末尾 64 KiB 内找到后，再用同一文件的首行 session_meta 核对主会话。omp 19.8.14 决定重试时会发 willContinue，保留原结算延迟。Kimi 按主 wire 确认失败，钩子只供原因。旧 omp 缺续跑标记且延迟过长、Kimi 钩子缺轮号时的限制写在 CONTRACT。
- 没做的事：未做 R64、未改前端、pony 或技能，未部署、合并或推送。除 Claude Code 和 Codex 外六家只做合成测试。部署时 Claude Code 要换共用 helper，agy、Kimi 取决于启动时的 helper 路径，canter 要新版 pen。Codex、pi、omp、amp 不用重开。
- 踩过的坑：最初 Codex 没收到本机 401，给回环地址设 NO_PROXY 且让假服务器读完请求体再回包后，才稳定拿到结构化状态码。Claude Code 遇到 401 也会自动重试，实测限制重试后才收到最终 StopFailure。

### 交叉审查后第一次返工（2026-12-26）

- Codex 每个主会话只认第一条非空会话记录路径，换会话重新取。迟到的工具或权限钩子使状态回到 `working` 或 `blocked` 时会再查记录。Claude Code 忽略带 `agent_id` 的 `StopFailure`，主会话已空闲且本轮已结束时也忽略迟到的失败。三个命令只在 `idle` 时给出原因，缓存照旧保留。paddock 不用改。
- 按主控指定范围，落盘前去掉各协议网址里的账号密码、查询串和片段，遮盖指定名称后的短密钥以及 `Basic`、`AKIA`、`glpat-` 凭证。`account_on_hold` 归 auth，`flex_unavailable` 和 `policy_capacity_unavailable` 归 server。已更新 CONTRACT 对应表和限制。旧 helper 没留下 `agent_id`，主轮进行中仍分不出子代理失败。无需主控再决定。
- 六项行为改动都先用隔离环境中的合成事件复现再修正。覆盖 Codex 换会话、wait 和提醒送达，Claude 子代理、迟到事件和 R24 打断，非空闲时输出与缓存的区别，以及错误分类和脱敏后的命令输出、events、cursor。前台跑完 interrupted、adapters、protocol 的 history、canter 和 kimi 的出错测试，合计 61 通过、0 失败、原有 3 忽略。cargo fmt --check、cargo clippy --all-targets -- -D warnings 和 git diff --check 均通过。
- 按主控判断，审查第 7 条的 64 KiB 上限不改，第 8 条只在 CONTRACT 补一句旧版重建缓存后状态可能回退。未重跑全量或真实 agent，未部署、合并或推送。
- 踩过的坑是 R24 合成钩子发送前会先查状态，复用的打断标记让下一轮在结束钩子到达前就被判为打断。调整测试里标记出现的顺序，保留原断言并核对结束事件。初版短密钥规则还漏掉了引号中的 Bearer 值和带空格的密码，补测试后已修正。

### 交叉审查后第二次返工（2026-12-26）

- 按主控判断二修正四项。Codex 的 `SessionStart` 可在会话号不变时更新路径，其他钩子只补缺失路径。`blocked` 时只认严格晚于最近输入和最近事件的失败，避免旧错误盖住批准框。Claude Code 在空闲且本轮已结束时只忽略旧 helper 写出的、没有 `failure` 字段的失败事件。脱敏覆盖 `apiKey`、`accessToken`、`clientSecret` 等连写名称，保留 `max_tokens: 5000`。已同步 CONTRACT，paddock 不用改。
- 四项均先用隔离环境和合成事件复现。改前批准框出现后，`/bin/cat` 确实收到了发送的文字。改后 `status`、`wait` 都报 `blocked`，原因是 `null`，`send` 返回 `not_idle`，终端未收到文字。工具钩子到来后恢复原来的失败原因。另验证了错误与弹框同一时刻及更晚两种情况、退回旧提问后换路径、子代理工具钩子、新旧 helper 和脱敏后的命令输出、events 和 cursor。
- 前台跑完库内 events、interrupted、adapters、protocol 的 history 及 canter、kimi 的出错测试，共 72 通过、0 失败、原有 3 忽略。`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`git diff --check` 均通过。
- 复核第 5 条的子代理输入和第 6 条的普通文字误遮按主控决定保留原状。没有需要主控再决定的事。未跑全量或真实 agent，未部署、合并或推送。
- 这次返工没有遇到额外的坑。

### 交叉审查后第三次返工（2026-12-26）

- 按主控判断三缩小 Codex 出错识别范围，取代第二次返工的弹框时间比较。自最近一次输入起收到过 `PermissionRequest`，本轮就不再从会话记录推断失败。新输入或换主会话时重新算。弹过框的轮次出错后可能一直是 `working` 或 `blocked`，没弹过框的轮次和 `--yolo` 不受影响。已更新 CONTRACT，paddock 不用改。
- 用隔离环境、合成钩子和 `/bin/cat` 复现了三种误送。先出错再弹框，之后分别来 `PreToolUse` 或 `PostToolUse`，以及先弹框再出错，改前终端都收到了文字。改后弹框报 `blocked`，后续工具钩子报 `working`，`failure` 都为 `null`，`send` 返回 `not_idle`，终端没收到文字。也验证了新输入、换主会话和未弹框时仍能认出失败。
- 前台跑完库内 events、interrupted、adapters 和 protocol 的 history，73 通过、0 失败、原有 3 忽略。`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`git diff --check` 均通过。
- 未加标题判断，主会话正常结束时子代理批准框仍开着的老问题留给 R66，普通词误遮未改。未跑全量或真实 agent，未部署、合并或推送。没有额外踩坑，也没有需要主控再决定的事。

## 主控审查

- 「要做的」1–10 条都做到；范围没越界。例外：Codex 这一轮弹过批准框就不认出错（第三次返工缩小的范围），另有一个用户定不改的已知缺口，都写在 CONTRACT。
- 交叉审查四轮，经过和每次的判断见 `docs/任务/R63-审查.md`。返工三次：第一次修 Codex 子代理干扰、网址账号密码泄露、Claude Code 子代理误判；第二次修换会话记录文件和批准框被盖住；第三次缩小范围。后两次都先问过用户。
- 主控用真的 Claude Code 2.1.358 加本机假服务器核对过：子代理出错的 `StopFailure` 用主会话号，但带 `agent_id`。
- 合并前主控重跑全部测试：616 通过、0 失败、20 跳过，clippy、fmt 通过。
- 后续草稿：R64（自动重试）、R65（子代理发话）、R66（看标题认批准框）。
- 对 paddock：兼容新增 `failure`，在自己的任务里接。
- 结果：最高档返工仍不达标，已停下问用户（返工 3 次，用户定缩小范围、留一个已知缺口后合并）
