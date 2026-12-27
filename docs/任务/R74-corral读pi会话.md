# 任务：`corral transcript` 接 pi（R74）

2026-12-27，ranch/main 交给 ranch/dev-r74（Codex，中：`gpt-6.3-astra` / high）。
路由：中 / 交叉审查不要 / 影响面：改行为（路由：常规（置信 0.55）、要、碰要害；推翻：路由判“要”是因为并发，但这件只在查询时读文件，不写任何东西，和不做交叉审查的 R71、R73 是同一种活）
类型：功能变更
依据：本轮让 `corral transcript` 能读 pi 的主会话，命令、字段、退出码沿用 R71、R73；不接别家，不做在聊天里回答。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

paddock 的聊天界面已接 Claude Code 和 Codex，用户用过 Codex 后说「不错哦」，接着接下一家。顺序改成 pi、omp、agy、canter（用户：「要不最后再接canter？」）。接法照旧：「这样接一个就是一个类似的插件。公用的部分可以写到一个文件中」。

用户 12-27 看过这份任务文件后同意开工：「派吧」。

需求：`/Users/firegnu/Developer/personal_projs/paddock/docs/需求/ranch-聊天界面接其余五家.md`。

## 先读

- `docs/CONTRACT.md`「corral transcript（R71、R73）」；`docs/DESIGN.md` §7「读主会话」。
- `crates/corral/src/transcript.rs`（公用层）、`crates/corral/src/agents/transcript.rs`（反向读行）、`agents/claude/transcript.rs`（退回也在同一个文件里，和 pi 最像）、`agents/codex/transcript.rs`、`agents/pi.rs`；测试 `crates/corral/tests/protocol/codex_transcript.rs`。
- pi 自带的说明，在 `~/.bun/install/global/node_modules/@earendil-works/pi-coding-agent/docs/` 下：`session-format.md`、`message-types.md`。

## 已查清的（主控 12-27，pi 1.12.0）

看了本机 104 份会话的结构，读了 pi 的源码，又用自己开的测试 agent 实测。最大一份不到 2 MB，单行最大约 100 KB。

**文件在哪**

- `~/.pi/agent/sessions/<目录>/<时间>_<会话编号>.jsonl`，104 份文件名都以 `_<会话编号>.jsonl` 结尾。
- **corral 现在不知道路径**：pi 的钩子只报会话编号和 `cwd`，事件快照里没有 `transcript_path`，公用层会报 `transcript_unreadable`。会话的目录名按它自己的工作目录起，`/resume` 可以打开别的目录的会话，所以不能只按 agent 的 `cwd` 找。
- **发出第一句话之后才有文件**。刚启动、刚 `/new` 时有会话编号、没有文件。

**每行是什么**：有 `type`、`id`、`parentId`、`timestamp`（和 Claude Code 同一种写法）。

| 记录 | 要点 |
|---|---|
| `message` / `user` | 开头的提问和插话都是它。`content` 是文字，或 `text`、`image` 块的数组。`/skill:名字 参数` 存成 `<skill name="…" location="…">` 加技能全文加 `</skill>`，参数在后面隔一个空行 |
| `message` / `assistant` | `content` 依次是 `thinking`、`text`、`toolCall` 块（`id`、`name`、`arguments`），说完才整条写入。`stopReason` 有 `stop`、`toolUse`、`error`（带 `errorMessage`）、`aborted` 等 |
| `message` / `toolResult` | 按 `toolCallId` 对上调用。有 `isError`、`details`，较新的有 `durationMs`（1509 条里 899 条有） |
| `message` / `bashExecution` | 用户的 `!`、`!!` 命令，一行里就有 `command`、`output`，跑完才写入 |
| `compaction` | 压缩过；之前的行还在文件里，父指针连得上 |
| `branch_summary`、`custom_message` | 前者是退回时的分支摘要；后者是扩展塞进来的话，`display` 说明终端里显不显示 |
| 其余 | `system` 消息、换模型、换思考档、`context_edit`、`custom`、`usage`、`label`、`session_info`，都不是对话 |

**工具**

- `bash` 的参数是 `command`；`read` 是 `path`；`write` 是 `path`、`content`；`edit` 是 `path` 和 `edits`（`oldText`、`newText`，一次可有好几处）。
- `edit` 成功时，`details.patch` 是带 `@@` 的改动文字，116 次都有。
- `write` 的结果不说是新建还是覆盖，也没有原内容。
- **并行的几个工具全部跑完才一起写结果**：实测一个 8 秒、一个 11 毫秒，两条结果同一时刻写入，各自的 `durationMs` 是对的。
- `bash` 输出太长时，`details.fullOutputPath` 指向另存的文件。

**出错和打断**

- 出错会自动重试：每次失败留一条 `error`，重试时再接一条 `context_edit` 和新的 `assistant`。32 条 `error` 里 14 条后面有重试，没重试的才是最终出错。
- 打断实测：先写工具结果（`isError`），再写一条空的 `assistant`，`stopReason` 为 `aborted`。

**退回和换会话**（实测）

- `/tree` 退回：不换文件、不换会话编号，也没有事件。选「不要摘要」时文件不变，下一句写入时 `parentId` 指回旧位置，才看得出；要摘要的，按 pi 的说明会马上写一条 `branch_summary`。
- pi 每写一条都接在当前位置后面，并行结果也是一条接一条。所以从最后一条沿 `parentId` 往回走，就是当前这条对话，不会漏并行的结果。104 份里没有一份出现过分叉，分叉只在测试 agent 上见过。
- `/fork`：换新文件和新会话编号，留下的对话整份抄进新文件，钩子报 `session_start`。不用回头找旧文件。

**顺便对过 omp**（17 份，只供这次别把写法写死，不接 omp）

- 消息、工具块、`toolCallId` 配对、`stopReason` 和 pi 一样。
- 不一样的：第一行是 `title`；`edit` 的参数是 `old_string`、`new_string`，结果里只有 `diff`，没有 `patch`；多出 `tool_execution_start` 等记录。
- **omp 不能照搬「沿父指针往回走」**：它后台写的 `model_usage`、`title_change` 会挂在更早的位置，后面的记录又接在它们后面，照走会漏掉真的回复和工具。3 份会话里有这种情况。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r74`，分支 `r74`（已从 main 建好）。只动 `crates/corral`、`docs/CONTRACT.md`、`docs/DESIGN.md` 和本文件。
- 命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r74`。

## 要做的

- 给 pi 适配器加 `transcript`，`supports.transcript` 随之变 `true`。pi 的规则只写在它自己那里，公用层不出现哪一家的名字，Claude Code 和 Codex 的结果不变。
- **找文件**：快照里没有路径时，由适配器按会话编号在 `~/.pi/agent/sessions` 下找，已经开着的 pi 不用重开就能读。不改钩子。
  - 还没有文件、这个会话也没有跑完过一轮：给空列表，不报错。
  - 已经跑完过一轮却找不到（会话存在别处，或用了 `--no-session`）：照旧报 `transcript_unreadable`。
- **哪些记录算当前对话**和**一条记录变成什么条目**分开写，前一半只管 pi 的父指针。以后接 omp 时后一半有机会共用，这次不为它提前抽公用代码。
- **退回后**：按现有约定给 `reset:true`，被退掉的不再给，往前能翻到更早的对话。
- **对应关系**：
  - `bash` 为 `run`；`read`、`grep`、`find`、`ls` 为 `read`；`edit`、`write` 为 `edit`；其余 `other`。`target` 是命令或路径。
  - `edit` 的行数从 `details.patch` 数，`--item` 的 `changes` 给改动片段，和 Codex 一样。`write` 的 `changes` 只给新内容，`added`、`removed` 为 `null`，因为不知道是不是覆盖。
  - 工具用时只取 `durationMs`，没有就是 `null`。思考没有自己的用时，给 `null`。
  - 没有结果的调用，那一轮还在跑就是 `running`，已结束就是 `unknown`。
  - `!`、`!!` 命令是 `command`、`source` 为 `shell`，带输出。整段符合技能格式的 `user` 是 `command`、`source` 为 `slash`，`text` 为 `/skill:名字 参数`；用户自己的话里提到 `<skill` 的原样保留。
  - `compaction` 是 `compacted`，`aborted` 是 `interrupted`。只有没被重试的 `error` 才给 `error` 事件，那一轮还在跑时先不给。
  - `branch_summary` 和 `display` 为真的 `custom_message` 给 `other`，其余不是对话的行跳过。
- `CONTRACT.md` 写明 pi 与前两家不同的地方（见下面「和前两家表现不同的」），`DESIGN.md` 的对照表加一行 pi。

## 和前两家表现不同的

字段都不用加：

1. 并行的几个工具，要等最慢的那个跑完才一起变成完成，用时各自是对的。
2. 整个写入文件的，不显示行数，也没有改动前的内容。
3. 思考没有秒数。较旧的会话里，工具也没有用时。
4. `/skill:` 能读出敲了什么。提示词模板只能读到展开后的全文；`/tree`、`/compact` 这类 `/` 命令没有记录。
5. 自动重试过程中的失败不显示，只显示最后没救回来的那次。
6. 刚启动或刚 `/new` 时列表为空，发出第一句后会给一次 `reset:true`。
7. 会话不在默认目录的，读不了。

## 怎么算做完

照抄需求：

- `corral transcript` 和 `supports.transcript` 接 pi。
- 沿用 R71 的命令、字段和退出码，不为某一家加字段。对不上的写在 ranch 的文档里；真要改公开格式，先告诉 paddock。
- 一家一个适配器，公用部分不写某一家的名字。

验证只做这些：

- 先写会失败的测试再改，用编的会话文件，盖住：还没有文件、文件在别的目录下、跑完过一轮却找不到；在跑变跑完后编号不变，并行结果；`edit` 几处改动的行数、`write`；插话和图片；`!` 命令、`/skill:`；打断、重试后成功、最终出错、压缩；`/tree` 退回后 `reset`、被退掉的不出现、往前能翻到头；换到新会话文件；坏行和半行。
- `cargo test --all-targets`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 最后各跑一次。
- 用真的 pi 实测由主控来做。觉得不够，在回复里说，不要自己加。

## 不要做

- 不接 omp、agy、canter；不做回答提问、批准；不动钩子；不改 paddock、技能、`HANDOFF.md`。
- 不改公开的命令、字段、退出码。觉得非改不可，停下来问。
- 不写 `~/.pi`、`~/.omp` 下的任何东西。
- 用户的真实会话只能看结构，不把内容写进仓库、测试、完成记录或回复。测试数据自己编。
- 不加新依赖，不用 Python。
- 不安装、不部署、不换 `~/.corral/.runtime/helper`；自动测试不碰真的 `~/.corral`、`~/.pi`。
- 不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral`、`pkill pi` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事，停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r74` 上提交。

## 对 paddock 的影响

兼容：命令和字段不变，pi 的 `supports.transcript` 从 `false` 变 `true`。只读文件，不用换 helper，已经开着的 pi 也能读。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：pi 支持 `corral transcript`，`supports.transcript` 为 `true`。在默认目录下按主会话编号找文件，沿最后一条的父指针选出当前对话，再转换消息、命令、工具和事件。和 Codex 共用补丁解析。更新了 CONTRACT 和 DESIGN。对 paddock 是兼容新增，命令、字段和退出码不变，已开着的 pi 不用重开。
- 验证了什么：先加 6 个隔离的合成会话测试，确认旧版返回 `unsupported` 或能力为 `false`，实现后 6 个都通过。覆盖缺文件、跨目录查找、换会话、并行工具和编号、改动详情、插话和图片、命令、打断、重试和最终错误、压缩、退回重置与翻页、坏行和半行。`cargo test --all-targets`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 各跑一次，都通过。
- 拿主意的地方：换会话后快照里的输入时间和回复可能属于旧会话。只在找不到文件时，回查快照范围内同一实例、同一会话的结束事件，区分尚未落盘和已跑完却没有文件。没有需要主控决定的事。
- 没做的事：真 pi 实测留给主控。没接别家、回答或批准，没改钩子、技能、paddock 或 helper，没安装、部署、合并或推送。
- 踩过的坑：只匹配文件名末尾会把自定义编号 `other_s` 当成 `s`，已改为比较时间戳后的完整编号。错误记录先落盘、结束事件后到时，若把错误记录当成结束位置，增量会漏掉无结果工具从 `running` 变为 `unknown` 的更新。两处均用合成会话复现并修正。

## 主控审查

- 2026-12-27，ranch/main。看过全部 diff：pi 的规则只在它自己的文件里；公用层只加了「快照没有路径时由适配器去找」和用户命令输出的截断标记，数改动行数的代码从 Codex 挪到公用处，没有哪一家的名字；命令、字段、退出码没变，不写文件。没有必须改。
- 重跑标准测试：656 通过、0 失败、21 忽略，clippy、fmt 通过。
- 用隔离环境核对本机全部 107 份 pi 会话，只数条数：用户的话、回复、思考、工具及其成败、打断、最终出错都逐项相符，编号不重复。只有两份主控自己做过退回的测试会话比整个文件少，少的正是被退掉的那几条。
- 另取 10 份，把文件一行一行长出来（含写到一半的行），每长一行接着读一次，共 1215 次：和整段一致，不漏、不多、不过期。
- 真 pi 实测：没说话前列表为空不报错；并行两条命令从在跑变成完成，编号不变，用时各是 6.0 秒和 0.02 秒；`/tree` 退回后发下一句给 `reset:true`，被退掉的不再出现；`/new` 后为空。
- 速度：用调试版，一页最慢 44 毫秒，接着读最慢 22 毫秒。
- 没验的：真的压缩、要摘要的 `/tree`、图片、`/skill:` 之外的扩展消息，本机记录里没有，只用合成数据测过；经 ssh 在别的机器上跑没试。
- 对 paddock：格式没变，`supports.transcript` 为 `true` 就能读。
- 顺便发现、不在这件里：`corral send` 给 pi 送 `!` 命令和 `/` 命令，执行了也报 `not_delivered`。
结果：一次过
