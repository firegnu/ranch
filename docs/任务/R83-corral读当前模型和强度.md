# 任务：`corral transcript` 给出 agent 当前的模型和强度（R83）

2026-12-28，ranch/main 交给 ranch/dev-r83（Codex，高：`gpt-6.3-astra` / xhigh）。
路由：高 / 交叉审查不要 / 影响面：改行为（路由：重（置信 0.36）、拿不准、拿不准）
类型：功能变更
依据：本轮让 `corral transcript` 的列表多两个字段，给出六家 agent 当前的模型和强度。不做显示，不改 pen、钩子、状态和送话。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

- 用户 12-27 问 paddock 主控：「这些agent的chat模式难道都显示不了当前使用模型以及effort等信息吗？」12-28 开了几家看过：「pi，omp，canter，codex只能看到当前目录，其他都不显示。claude多了一个当前模型。」Claude 那个也只是开的时候贴的标签，中途换了不变。
- 显示由 paddock 做（P5-241），等这件装好它才开工。字段叫什么、放哪由 ranch 定。

## 先读

- `docs/CONTRACT.md`「corral transcript」；`docs/DESIGN.md` §7「读主会话」。
- `crates/corral/src/transcript.rs`（公用层、游标）、`agents/transcript.rs`、`agents/transcript/tree.rs`，六家各自的 `agents/<家>/transcript.rs`。
- canter 的约定：`/Users/firegnu/Developer/personal_projs/canter/docs/DESIGN.md`「会话记录的公开读取约定（P2-281）」。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r83`，分支 `r83`（已从 main 建好）。只动 `crates/corral` 和 `docs/`。
- 编译目录：命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r83`。

## 字段

列表（不带游标、`--after`、`--before`）的最外层加两个字段，`--item` 不加：

```json
{"ok":true,…,"model":"claude-opus-5-6","effort":"high","items":[…]}
```

- 都是字符串或 `null`，一直都有。写记录里的原值，不改写、不去前缀。
- 两个各管各的，读不到哪个哪个就是 `null`。不猜，不看标签和启动参数。
- 给的是查询那一刻的当前值：没有新条目的 `--after` 也给，`--before` 翻到多早的页都给当前的。
- 只是模型或强度变了，`items` 照样为空，不算 `reset`，也不让 `more` 变成 `true`。

## 各家从哪取（主控 12-28 核对过本机会话的字段）

取文件里最近的一条，模型和强度分开找。

| 家 | 模型 | 强度 | 注意 |
|---|---|---|---|
| Claude Code | assistant 行的 `message.model` | 同一行顶层的 `effort` | 跳过 `<synthetic>`、`isApiErrorMessage` 的行和侧链。强度只看给出模型的那一行，那行没写就是 `null` |
| Codex | `turn_context` 的 `payload.model` | 同一行的 `payload.effort` | 每轮一条，长的一轮里离文件末尾可以有 9 MB。退回后换了新文件、里面还没有的，沿旧文件找 |
| pi | `model_change` 的 `modelId` | `thinking_level_change` 的 `thinkingLevel` | 只算当前那一支。看过的 100 份里 99 份只在开头有 |
| omp | `model_change` 的 `model`（带 `deepseek/` 这种前缀） | `thinking_level_change` 的 `thinkingLevel` | 同 pi。12-27 有 4 份会话有回复却没有 `model_change`，这时用当前那一支最近一条回复的 `provider`、`model` 拼成 `provider/model`，和 `model_change` 的写法一样 |
| agy | `PLANNER_RESPONSE` 的 `model` | 一直是 `null`，强度在模型名里 | 退掉的步不算 |
| canter | `session.updated` 的 `settings.model` | 同一行的 `settings.reasoningEffort` | 建会话就写第一行，以后改设置才再写。回退对话不影响，取文件里最后一条 |

- pi、omp 的回复里也带模型，和当时的切换记录比过 4756 条，全部一致，所以有切换记录就只看它。
- Claude Code 在 `/model` 之后、下一次回复之前仍给旧的，Codex 也要到下一轮才变，这是预期的。
- 还没有会话文件时（pi 等刚打开没说过话）两个都是 `null`。canter 一打开就有。

**canter 走文件，不走事件流。** 走事件流要换 pen，已经开着的 canter 都得重开；走文件不用，和其余五家也一样。`session.updated` 现在不在 canter 的会话记录约定里，由 canter 那边补一句（见末尾「要请 canter 补的」），本件照那句做。

## 要做的

1. 公用层加这两个字段，六家各自从自己的记录里取。公用处不写某一家的名字。
2. 不能变慢：第一次打开可以往前找到那条记录为止，接着读和往前翻都不能每次再从头找。做法由你定，比如把上次的值记在游标里，只看后来新增的行。游标的写法变了，部署后旧游标最多多一次 `reset:true`，不能报错。
3. 会话被退回、换文件、变短时，值跟着重新算，不能留着旧的那一支的。
4. 更新 `docs/CONTRACT.md` 和 `docs/DESIGN.md`：字段、各家取哪里、什么时候会变。

## 怎么算做完

- 能聊天的六家都用同一套字段，给的是记录里的原值。模型和强度分开给，读不到哪个就给 `null`，不猜、不拿标签顶。
- 中途换了模型或强度，下一次回复之后读到的跟着变。
- 新开还没说过话时，记录里已经有的就给。
- `--after` 读到没有新条目时也给当前值；`--before` 往前翻页时，给的也是当前的。
- 原有的字段、退出码和 `items` 的内容不变。
- 验证只做这些：先写会失败的测试再改，用编的会话文件。每家一条基本的（换过一次模型，读到新的），另外点名这 5 种：
  1. 记录只在开头的长会话，`--after` 没有新条目、`--before` 翻页，都给当前值；
  2. pi 或 omp 退回到换模型之前的那一支，给那一支的；
  3. Claude Code 最后一条是 `<synthetic>`，给它前面真的那条；
  4. 只换了模型、没有新条目，`items` 为空、`reset` 为 `false`，值是新的；
  5. 只有模型没有强度，强度是 `null`。

  `cargo test --all-targets` 跑一次，`cargo clippy --all-targets -- -D warnings`，`cargo fmt --check`。觉得不够，在回复里说，不要自己加。

## 不要做

- 不改 pen、钩子、事件格式、状态、送话、`corral status`、标签和技能；不改 canter、paddock、`HANDOFF.md`。
- 用户的真实会话只能看结构，不把内容写进仓库、测试、完成记录或回复。测试数据自己编。
- 不加新依赖，不用 Python。
- 不安装、不部署、不换 `~/.corral/.runtime/helper`；自动测试不碰真的 `~/.corral` 和各家的会话目录。
- 不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事，停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r83` 上提交。

## 对 paddock 的影响

兼容新增：列表最外层多 `model`、`effort`，旧版没有这两个字段，按「没有」处理、退回标签。只换查询命令，已经开着的六家都不用重开（canter 仍要是带 `transcriptPath` 的版本，和现在读会话一样），也不用换 helper。部署后旧游标可能多一次 `reset:true`。远程机器上的 corral 不在这件里。

## 要请 canter 补的

只改文档，程序不用动，不用重装。在 `docs/DESIGN.md`「会话记录的公开读取约定（P2-281）」补一句：

> `session.updated` 的 `settings` 是写下时完整的公开设置，其中 `model` 是模型名，`reasoningEffort` 是思考档位。建会话时写第一条，以后每次修改各写一条，以文件里最后一条为准，回退对话不影响它。老会话缺 `reasoningEffort` 时按未知处理。

本件可以先开工，canter 那句合进去之后再合并。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：六家的 `corral transcript` 列表都给查询时的 `model` 和 `effort`，缺项为 `null`。`--item` 不变。已更新 CONTRACT 和 DESIGN。对 paddock 是兼容新增，旧版命令缺字段时可退回标签。
- 验证：用隔离的合成会话先看到新增测试因读不到模型而失败，再逐家改到通过。7 条测试覆盖六家换模型、长会话空轮询和翻页、pi 退回分支、Claude Code 跳过合成回复、只换模型没有新条目、只有模型没有强度。`cargo test --all-targets` 跑一次，700 通过、21 忽略、0 失败。`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 均通过。
- 拿主意的地方：两个游标都缓存设置并参与校验，复用原有的退回和换文件判断。旧游标可解析，校验时重置一次。分批取增量时仍给最新值，游标只缓存校验位置覆盖的值，单独追加设置不多报一页。omp 把回复拼出的模型单独记，优先用切换记录。
- 没做的事：没改 pen、钩子、状态、送话、canter 或 paddock，没用真实会话测试，没安装、部署、合并或推送。合并前仍需等 canter 补上 `session.updated` 的公开约定。
- 踩过的坑：一次把两个测试过滤词都放在 `cargo test` 的 `--` 前，Cargo 拒绝了第二个参数。把第二个词放到 `--` 后，pi 和 omp 的定向测试就一起跑完了。

## 主控审查

- 2026-12-28，ranch/main。看过全部 diff，必须改 0 条。只动了 `crates/corral` 和 `docs/`，「不要做」里的都没做；点名的 5 种情况都有测试，断言对得上「怎么算做完」。
- 标准测试重跑 700 通过、0 失败、21 忽略，clippy、fmt 通过，和对方说的一致。
- 取舍都同意：两个游标都带设置并一起校验；分批取增量时返回最新值，游标只记校验范围内的；omp 从回复拼出的模型单独记，有切换记录就让位。
- 可以不改：Claude Code 换过模型又退回到换之前的提问时，在下一次回复写入之前给的是退回处那条回复的模型，回复一写就对。
- 没试过：真的 agent 和本机长会话的耗时。canter 第一次打开要往前找到最后一条 `session.updated`，它常在文件开头。装好后由 paddock 用真的 agent 逐家看。
- 合并要等 canter 把 `session.updated` 写进会话记录约定。

超出预算的验证：无
结果：一次过

2026-12-28 补：canter 已写进约定（canter 提交 `3c7e09a`，「当前模型和思考档位」一节），并按代码核对过。和本件的读法一致：以文件里最后一行为准，不按 `timestamp` 排，回退和撤回不影响，每一行都是完整设置，只有值变了才算换模型。代码不用改，可以合并。
