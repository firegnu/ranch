# 任务：`corral transcript` 接 omp，顺带修给 omp 送命令的误报（R76）

2026-12-27，ranch/main 交给 ranch/dev-r76（Codex，中：`gpt-6.3-astra` / high）。
路由：中 / 交叉审查不要 / 影响面：改行为（路由：常规（置信 0.53）、拿不准、拿不准）
类型：功能变更
依据：本轮让 `corral transcript` 能读 omp 的主会话，命令、字段、退出码沿用 R71、R73、R74；给 omp 送 `!`、`/` 命令照 R75 的 pi 处理。不接 agy、canter，不做在聊天里回答。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

聊天界面已接 Claude Code、Codex、pi。用户用过 pi 后说「可以，关掉 test-pi-1，开始接 omp 吧」。看过本文件后说「可以，一起修，派 Codex 开工吧」。接法照旧：「这样接一个就是一个类似的插件。公用的部分可以写到一个文件中」。需求：`/Users/firegnu/Developer/personal_projs/paddock/docs/需求/ranch-聊天界面接其余五家.md`。

## 先读

- `docs/CONTRACT.md`「corral transcript」和「给 pi 送话（R75）」；`docs/DESIGN.md` §7「送达确认」「读主会话」。
- `crates/corral/src/transcript.rs`（公用层）、`agents/transcript.rs`（反向读行、数改动行）、`agents/pi.rs`、`agents/pi/transcript.rs`（最像）、`agents/omp.rs`、`resources/hook_omp.ts`；测试 `tests/protocol/pi_transcript.rs`。

## 已查清的（主控 12-27，omp 19.8.14）

看了本机 104 份会话的结构，读了程序里带的源码，又用自己开的测试 agent 实测。最大一份 2.5 MB，单行最大约 147 KB。

**文件在哪**

- `~/.omp/agent/sessions/<目录>/<时间>_<会话编号>.jsonl`，104 份都是这个样子。同名的子目录里是工具日志，不用看。
- 钩子只报会话编号，事件快照里没有路径，和 pi 一样要按编号找。
- 实测 `/new` 之后还没发话，文件就已经有了，里面没有对话。

**哪些算当前对话**

- 每行有 `id`、`parentId`、`timestamp`（和 pi 同一种写法）。第一行是 `title`，第二行是 `session`。
- 从当前位置沿 `parentId` 往回走就是当前对话。**当前位置不一定是最后一行**：最后一行带 `activeLeafId` 时，以它指的那条为准，否则就是最后一行自己。
- 带 `activeLeafId` 的是后台记录（见过的都是 `model_usage`，记用量），挂在较早的位置，后面的记录不接在它后面。照搬 pi 会有两个错：它正好是最后一行时，短暂漏掉刚写的回复；往回走时跳过它，会被当成退回而误报 `reset:true`。它每轮都可能出现。
- 照这个规则对 104 份会话逐行核对了 12280 个「写到这一行时」的状态，都没有漏对话。R74 任务文件里「照走会漏掉回复」说得不准，以这里为准。
- 不带 `activeLeafId` 的 `model_usage`、`title_change` 就是普通的一环，后面的会接在它后面。

**退回和换会话**（实测）

- 连按两次 Esc 退回：不换文件、不换编号、没有事件；下一句写入时 `parentId` 指回旧位置，才看得出。`/tree` 切换在源码里走同样的办法，没实测。
- `/fork`、`/new`：换新文件、新编号，钩子报 `session_switch`。`/fork` 把对话整份抄进新文件，不用回头找旧文件。
- **omp 有时整份重写会话文件**（源码：自动压缩的一些情况、自动重试收尾、丢弃一条回复）。重写后同一条记录的字节位置会变。实测手动 `/compact` 没有重写。
- 开头的 `title` 行固定 256 字节，会原地改写。

**每行是什么**

| 记录 | 要点 |
|---|---|
| `message` / `user` | 提问和插话都是它，`content` 是 `text`、`image` 块。插话多一个 `steering: true` |
| `message` / `assistant` | `thinking`、`text`、`toolCall` 块，说完整条写入。`stopReason` 有 `stop`、`toolUse`、`error`、`aborted` |
| `message` / `toolResult` | 按 `toolCallId` 对上调用，有 `isError`、`details`；`message.timestamp` 是它跑完的时刻 |
| `message` / `bashExecution` | 用户的 `!` 命令，一行里有 `command`、`output`、`truncated` |
| `message` / `pythonExecution` | 用户的 `$` 命令，正文在 `code`（不带 `$`）、输出在 `output`，已实测 |
| `custom` / `tool_execution_start` | `data.toolCallId`、`data.startedAt`，每次工具调用都有 |
| `custom_message` / `skill-prompt` | 用户的 `/skill:名字 参数`，名字和参数在 `details.name`、`details.args`，`content` 是技能全文 |
| 其他 `custom_message` | `display` 说明终端里显不显示；`async-result`（后台命令跑完）是显示的 |
| `compaction` | 压缩过；之前的行还在，父指针连得上 |
| `branch_summary` | 退回时的摘要；丢弃一条回复时也会写一条，`summary` 是空的 |
| 其余 | 换模型、换思考档、`model_usage`、`title_change`、别的 `custom` 等，都不是对话 |

**工具**

- `bash` 参数是 `command`；`read`、`write`、`edit` 是 `path`。`path` 可以是网址或 `xd://` 这类内部地址；写到 `xd://` 是调用设备，不是写文件（`details.xdev`）。
- `edit` 参数是 `old_string`、`new_string`，结果有 `details.diff`，**没有 `patch`、没有 `@@`**：每行是 `+行号|内容`、`-行号|内容`、` 行号|内容`，几处改动之间隔一个空行。成功的都有。549 次里 539 次，按 `+`、`-` 数出的净增减和参数对得上；另外 10 次没有细查。
- `write` 不说是新建还是覆盖。
- 并行的几个工具，全部跑完才一起写结果。但每个的用时算得准：`message.timestamp` 减 `startedAt`，4120 次都能算；有 `details.wallTimeMs` 可对照的 2618 次，相差都不到 0.1 秒。
- 输出太长另存的，`details.meta.truncation.artifactId` 有值。
- 命令可以转到后台跑：调用很快就有结果，真正跑完时另有一条 `async-result`。

**插话**（实测，paddock 问的）

- 只写一次，在 omp 真正读到它的时候写，`at` 就是那一刻；之前文件里没有。本机另外 3 条插话也都紧接在工具结果后面，没有重复。
- 插话时正在跑的命令会被转到后台，所以那条命令会先变成完成。

**打断**（实测）：先写工具结果（`isError`），再写一条空的 `assistant`，`stopReason` 为 `aborted`。

**给 omp 送话**（实测）

| 送出的话 | corral 现在报 |
|---|---|
| 普通话、长话、`/Users/…` 开头的话、不认识的 `/` 命令、`/skill:` | 正确，约 0.4 秒确认 |
| 带制表符 | 正确，omp 收到的就是制表符，**不用像 pi 那样换算** |
| `!echo hi`、`/session`、`/new`、`/compact`、`/tree`、`/fork` | 误报 `not_delivered`，其实执行了 |
| `$ print(1+1)`、`$$ print(2+2)`、`$ 5`，前面带空格的也一样 | 误报 `not_delivered`，其实当 Python 执行了 |
| `$5 …`、`$HOME …`、`${HOME} …` | 正确，omp 当普通话，约 0.4 秒确认 |

omp 对这些命令报了 `input`，但 corral 要等 `before_agent_start` 才当成一次输入，命令不会让模型开工，就一直等不到。

omp 判断 `$` 命令的规则（源码，和实测一致）：去掉开头空白后，`$` 或 `$$` 后面紧跟空格、制表符、换行，或到此为止，才是命令；紧跟别的字符的都是普通话。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r76`，分支 `r76`（已从 main 建好）。只动 `crates/corral`、`docs/CONTRACT.md`、`docs/DESIGN.md` 和本文件。
- 命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r76`。

## 要做的

**读会话**

- 给 omp 适配器加 `transcript`，`supports.transcript` 随之变 `true`。omp 的规则写在它自己那里；和 pi 真正一样的可以提出来共用，公用的地方不写哪一家的名字，pi 的结果不变。
- **找文件**：按会话编号在 `~/.omp/agent/sessions` 下找，不改钩子，已经开着的 omp 不用重开。还没有文件、也没跑完过一轮，给空列表；跑完过一轮却找不到，报 `transcript_unreadable`。
- **当前对话**：照上面的规则。后台记录写入时不能漏掉回复，也不能给 `reset:true`；真退回时照常给 `reset:true`，被退掉的不再给，往前能翻到头。
- **整份重写后**：旧游标给 `reset:true`，重新给出的列表是对的，不能漏、不能重复。
- **对应关系**：
  - `bash` 为 `run`；`read`、`grep`、`glob`、`find` 为 `read`；`edit`、`write` 为 `edit`；其余 `other`，写到 `xd://` 的也是 `other`、没有改动。`target` 是命令或路径。
  - `edit` 的行数从 `details.diff` 数，`--item` 的 `changes` 给改动片段，不带行号。`write` 只给新内容，`added`、`removed` 为 `null`。
  - 工具用时照上面的算法，算不出给 `null`。思考给 `null`。
  - 没有结果的调用，那一轮还在跑就是 `running`，已结束就是 `unknown`。
  - `!` 命令是 `command`、`source` 为 `shell`，带输出；`$` 命令同样处理。`skill-prompt` 是 `command`、`source` 为 `slash`，`text` 为 `/skill:名字 参数`。
  - `compaction` 是 `compacted`，`aborted` 是 `interrupted`。`error` 照 pi：只给没被重试救回来的最后一次，那一轮还在跑时先不给。
  - `branch_summary`（摘要不空的）和 `display` 为真的其他 `custom_message` 给 `other`，其余不是对话的行跳过。

**送达**

- 给 omp 送首个非空白字符为 `!` 或 `/` 的话，以及符合上面规则的 `$` 命令，照 R75 的 pi：最多等 2 秒，等到输入照常报 `confirmed:true`，等不到报 `ok:true`、`confirmed:false`。`$5`、`$HOME` 这样的普通话没送到，照样报 `not_delivered`。`--after` 同样。不改事件的翻译。

**文档**：`CONTRACT.md` 写明 omp 与前几家不同的地方，`DESIGN.md` 相应补上。

## 和 pi、Codex 表现不同的

字段都不用加：

1. 工具都有用时，并行的也准；但和 pi 一样，要等最慢的那个跑完才一起变成完成。
2. 转到后台的命令会先显示完成，真正跑完时多一条 `other`。干活时插话，会让正在跑的命令变成这样。
3. 自动压缩、自动重试之后，可能多给一次 `reset:true`，条目的 `id` 也会变。
4. 插话要等 omp 读到才出现，时间是读到的那一刻，不是发出的那一刻。
5. `/skill:` 能读出敲了什么；`/new`、`/compact` 这类没有记录。
6. 整个写入文件的不显示行数，思考没有秒数，会话不在默认目录的读不了，都和 pi 一样。

## 怎么算做完

照抄需求：

- `corral transcript` 和 `supports.transcript` 接 omp。
- 沿用 R71 的命令、字段和退出码，不为某一家加字段。对不上的写在 ranch 的文档里；真要改公开格式，先告诉 paddock。
- 一家一个适配器，公用部分不写某一家的名字。

送达：给 omp 送 `!`、`/`、`$` 命令不再报「没送到」，改报「已送出，没法确认」；普通话真没送到，照样报没送到。

验证只做这些：

- 先写会失败的测试再改，用编的会话文件，盖住：没有对话的新文件、找不到文件；后台记录是最后一行、夹在中间；退回后 `reset`、往前能翻到头；整份重写后 `reset`；在跑变跑完编号不变，并行结果和用时；`edit` 几处改动的行数和片段、`write`、写到 `xd://`；插话、图片、`!` 命令、`/skill:`；打断、最终出错、重试后成功、压缩；换到新会话；坏行和半行。送达：`!`、`/`、`$` 命令，`$` 开头的普通话，一般的普通话，各一条。
- `cargo test --all-targets`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 最后各跑一次。
- 用真的 omp 实测由主控来做。觉得不够，在回复里说，不要自己加。

## 不要做

- 不接 agy、canter；不做回答提问、批准；不动钩子和插话；不改 paddock、技能、`HANDOFF.md`。
- 不改公开的命令、字段、退出码。觉得非改不可，停下来问。
- 不写 `~/.omp`、`~/.pi` 下的任何东西。
- 用户的真实会话只能看结构，不把内容写进仓库、测试、完成记录或回复。测试数据自己编。
- 不加新依赖，不用 Python。
- 不安装、不部署、不换 `~/.corral/.runtime/helper`；自动测试不碰真的 `~/.corral`、`~/.omp`。
- 不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral`、`pkill omp` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事，停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r76` 上提交。

## 对 paddock 的影响

兼容：命令和字段不变，omp 的 `supports.transcript` 从 `false` 变 `true`；给 omp 送 `!`、`/`、`$` 命令从退出码 3 变成 0、`confirmed:false`，和 pi 一样显示即可。只更新查询命令，不用换 helper，已经开着的 omp 也能用。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：omp 已接 `corral transcript` 和 `supports.transcript`。和 pi 共用按编号找文件、沿父指针读当前分支、配对工具结果和判断最终错误的代码。omp 自己处理后台记录、工具计时、带行号的差异和用户命令。普通发送和 `--after` 对 `!`、`/` 和符合规则的 `$`、`$$` 命令最多等 2 秒，没等到输入时给 `confirmed:false`。已更新 DESIGN 和 CONTRACT，paddock 可沿用现有字段和显示，不用换 helper。
- 验证：先用隔离目录、合成会话和合成 agent 复现了不支持读会话以及普通发送、延后发送误报 `not_delivered`。实现后，空会话、缺文件、后台记录、退回翻页、重写、切换会话、工具更新与用时、改动片段、插话、图片、命令、打断、重试、压缩、坏行和半行等测试通过。普通话和 `$HOME` 缺回执仍报 3。`cargo test --all-targets`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 均通过。
- 拿主意的地方：沿用任务单的公开约定。按主控审查意见，整份重写靠文件身份变化识别，接受短会话原地改标题时可能多一次重置。没有需要主控决定的事。
- 没做的事：真实 omp 实测留给主控。未改钩子、事件翻译、插话行为、paddock 或技能，未安装、部署、合并或推送。
- 踩过的坑：看记录结构时发现，工具开始记录有时会紧挨着写在调用之前。倒读时先留住那条助手消息，读完相邻的开始记录再配对，两种顺序都能算用时。
- 返工：删除 omp 整份文件校验，恢复公用的末尾 4096 字节校验，重写测试改用临时文件加 `rename`，标题测试改用长会话。

## 主控审查

- 2026-12-27，ranch/main。看过全部 diff。pi 和 omp 真正一样的部分（找文件、沿父指针、配对结果）抽到 `agents/transcript/tree.rs`，不写哪一家的名字；各自的规则留在自己的适配器里。
- 必须改一条，已改好：omp 的游标每次都校验整份文件，release 版没有新内容时 2.5 MB 要 12 毫秒、100 MB 要 386 毫秒，违反 R71「接着读不能从头读整份文件」。omp 重写用 `rename`，文件身份会变，不需要它。复核：删掉后 2.5 到 100 MB 都是 2 到 3 毫秒，和 pi 一样；公用层退回原样；transcript 相关 28 项通过。
- 重跑标准测试（返工前的提交）：670 通过、0 失败、21 忽略；返工后按预算只重跑相关测试，clippy、fmt 通过。
- 隔离环境里只读核对本机 110 份 omp 会话，只数条数：全部相符，没有重复；4125 次工具里只有 1 次没有用时。模拟一行行变长、每次接着读共 775 次，拼起来和整段一致，后台记录没有引起多余的 `reset`。
- 真 omp 实测（返工前的程序）：刚启动列表为空；并行两条命令从在跑变完成，编号不变，用时 6.05 秒和 0.05 秒；起标题、后台记录都不给 `reset`；`!`、`$`、`/session` 约 2.4 秒报 `confirmed:false`，`$5 …` 0.4 秒确认。
- 没试：真的自动压缩和自动重试（源码里看到会重写文件），经 ssh。
- 建议改（不挡合并，要不要做由用户定）：omp 忙时用 `--steer` 送 `$` 命令，仍报 `not_delivered`。`!`、`/` 命令忙时在写入前就被拒绝（`usage`），不受影响。
- 对 paddock：兼容，按任务文件「对 paddock 的影响」。
结果：返工 1 次
