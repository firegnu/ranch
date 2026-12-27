# 任务：`corral transcript` 接 agy，顺带修给 agy 送话的误报和 Codex 改文件失败的行数（R78）

2026-12-27，ranch/main 交给 ranch/dev-r78（Codex，中：`gpt-6.3-astra` / high）。
路由：中 / 交叉审查不要 / 影响面：改行为（路由：常规（置信 0.26）、拿不准、拿不准）
类型：功能变更
依据：本轮让 `corral transcript` 能读 agy 的主会话，命令、字段、退出码沿用 R71、R73、R74、R76、R77；给 agy 送带制表符的话和 `/` 命令照 R75 的 pi 处理；Codex 改文件失败时不给行数。不接 canter，不做在聊天里回答，不修打断后的状态。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

聊天界面已接 Claude Code、Codex、pi、omp。用户用过 omp 后说「试好了，关掉 test-omp-1，开始接 agy 吧」。看过说明后说「可以，派 Codex 开工吧」，Codex 那处小修一起做。接法照旧：「这样接一个就是一个类似的插件。公用的部分可以写到一个文件中」。需求：`/Users/firegnu/Developer/personal_projs/paddock/docs/需求/ranch-聊天界面接其余五家.md`。

## 先读

- `docs/CONTRACT.md`「corral transcript」和「给 pi 送话（R75）」；`docs/DESIGN.md` §7「送达确认」「读主会话」「接入 agy」。
- `crates/corral/src/transcript.rs`（公用层）、`agents/transcript.rs`（反向读行）、`agents/transcript/tree.rs`、`agents/omp/transcript.rs`、`agents/pi.rs`（`prompt_format`、`input_event_optional`）、`agents/agy.rs`、`agents/codex/transcript.rs` 的 `FileChange`；测试 `tests/protocol/omp_transcript.rs`、`codex_transcript.rs`。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r78`，分支 `r78`（已从 main 建好）。只动 `crates/corral` 和 `docs/`。
- 编译目录：命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r78`。

## 已查清的（主控 12-27，agy 1.6.4）

看了本机 163 份会话的结构，又用自己开的两个测试 agent 实测。最大一份 6.2 MB，单行最大约 168 KB。

**文件在哪**

- `~/.gemini/antigravity-cli/brain/<会话编号>/.system_generated/logs/transcript_full.jsonl`，按编号直接拼得出来，不用搜。事件快照里有会话编号，没有路径。
- 同目录的 `transcript.jsonl` 行数一样，但长文字会截短（带 `truncated_fields`），钩子现在读的是它。`transcript_full.jsonl` 才是全的，163 份都有。`chunks/` 和数据库不用看。
- 写得及时：用户的话马上写；模型的一段话和它的工具调用一起，说完才写；工具跑完写结果，几个一起跑时等前面的都完了才按次序写。只往后追加，没见过改写旧行或换 inode。

**一行的样子**

每行有 `step_index`、`source`、`type`、`status`、`created_at`（精确到秒），多半有 `content`。

| `type` | 是什么 |
|---|---|
| `USER_INPUT` | 用户的话，正文在 `content` 的 `<USER_REQUEST>`、`</USER_REQUEST>` 之间，前后各一个换行是 agy 加的；后面的 `<ADDITIONAL_METADATA>`、`<USER_SETTINGS_CHANGE>` 不是用户说的 |
| `PLANNER_RESPONSE` | 模型的一步：`thinking`、`content`、`tool_calls`（各为 `name`、`args`）都可有可无，次序就是思考、文字、工具。`created_at` 是开始的时刻 |
| `GENERIC` | 一次工具调用的结果，`content` 前两行是 `Created At:`、`Completed At:`；命令另有 `exit_code`。`status` 有 `DONE`、`RUNNING`、`ERROR`（另有 `error`）、`CANCELED` |
| `SYSTEM_MESSAGE` | agy 塞给模型的话，不是用户说的 |
| `ERROR_MESSAGE` | 调模型出错，原因在 `error`；后面多半自动重试成功 |
| `CHECKPOINT` | 压缩过上下文。前面的行都还在 |

**工具怎么配结果**

- 调用没有编号。`step_index` 为 s 的那步里第 k 个调用（从 0 数），结果就是 `step_index` 为 s+k+1 的 `GENERIC`。1.9 万次全对得上，只有 1 次没有结果。
- 转到后台的命令：`GENERIC` 是 `RUNNING`，正文说 `Tool is running as a background task`。跑完后另有一行 `SYSTEM_MESSAGE`，里面是 `Task id "<会话编号>/task-<N>" finished with result:` 或 `was canceled with result:`，**N 就是那条 `GENERIC` 的 `step_index`**；有时带 `Duration: 9s`、`9m9s`，多半带 `Command exited with code N.`。928 次里 917 次有这一行。
- 参数：`run_command` 是 `CommandLine`；`read_file`、`write_file`、`edit_file` 是 `Path`；其余（`manage_task`、`update_steps`、`search_web`、`schedule`）没有路径。
- `edit_file` 有两种写法：`Target`、`Replacement`，或 `Edits` 数组，每项各有 `Target`、`Replacement`。一次只改一个文件。成功的结果都有 `(+2/-1 lines)`，2724 次无一例外；失败的是整次没改，没有这一段。
- `write_file` 是 `Content`，可带 `Overwrite`、`Append`。覆盖旧文件也说 `Created file.`，分不出新建还是覆盖。

**退回、打断、换会话**

- 退回（`/rewind` 或连按两次 Esc）：文件不动，等下一句写入时，`step_index` 从退回的那一步重新往下数。例如 …35 36 37 之后又来 35 36 37，前一组 35 起的都作废。所以从后往前读，步号不比已经见过的最小步号小的行，就是退掉的。上面「第 s+k+1 步」「task-N」也都只在没退掉的行里找。
- 打断：正在跑工具时按 Esc，工具那行是 `CANCELED`；正在写文字时按 Esc，那条 `PLANNER_RESPONSE` 是 `CANCELED`，`content` 是写了一半的话；还在想、什么都没写出来时按 Esc，文件里什么都不写，看不出来。
- 打断之后 agy 不报钩子，`corral status` 一直是 `working`，直到用户在终端里发下一句并跑完。这是 R26 查过的旧限制，这次不修，要不要修由用户另定。
- `/clear` 后发下一句才换新编号、新文件，会报 `SessionStart`。
- `/fork` 换了新编号、新文件，但 agy 不报 `SessionStart`，corral 还跟着旧会话，状态和聊天都停在分叉前。旧限制，这次不修，写进文档。

**送话**（实测）

| 送出的话 | agy 怎么处理 | 现在报什么 |
|---|---|---|
| 带制表符 | 每个换成 4 个空格，收到了 | 误报 `not_delivered` |
| `/help`、`/clear`、`/fork` 这类 agy 自己的命令 | 执行了，不报事件 | 误报 `not_delivered` |
| `/corral …` 这类技能、不认识的 `/` 命令、`/Users/…` | 当普通话，原文写进记录 | 0.4 秒确认 |
| `!echo hi` | 当普通话 | 0.4 秒确认 |
| 长的话、有连续空行和缩进、反引号、`$` | 原样 | 0.4 秒确认 |

- 干活时：默认按回车是排队，等这一轮完才算下一轮。Option+M 能送进当前这一轮，agy 读到时才写进文件（`created_at` 是送出的时刻，比前一行早），但不报任何钩子，corral 没法确认。所以 `supports.steer` 仍是 `false`。

**Codex 改文件失败**

- `agents/codex/transcript.rs` 的 `FileChange` 不管成没成，都给想改的行数和片段。paddock 把「`failed` 又有行数」当成「改了一部分」（omp 是这样），碰到就会显示错。本机 258 次都是 `completed`，没有失败的样本。

## 要做的

1. **接 `corral transcript`**：`supports.transcript` 变 `true`。规则写在 agy 自己的适配器里；和别家真一样的才放公用处，公用处不写哪一家的名字，也不为套用 `tree.rs` 硬改它。
   - 用户的话只给 `<USER_REQUEST>` 里的正文，去掉 agy 加的首尾换行，其余一字不动。插话、技能命令也是 `user`。
   - 思考给 `thinking`，`seconds` 为 `null`。
   - 工具：`run_command` 为 `run`；`read_file` 为 `read`；`edit_file`、`write_file` 为 `edit`；其余 `other`。`target` 是命令或路径。`ERROR`、`CANCELED`、退出码不是 0 的命令怎么算状态，和 omp、Codex 现在的做法一致。用时按 `Created At`、`Completed At` 算。
   - 后台命令：跑完的那行 `SYSTEM_MESSAGE` 来了，就更新原来那条的状态、用时和输出，编号不变，接着读时要重新给出来。还没跑完时，这一轮在跑就是 `running`，否则 `unknown`。
   - `edit_file` 的行数取结果里的 `(+a/-b lines)`；`--item` 的 `changes` 给改动片段。`write_file` 只给新内容，不给行数，和 pi、omp 一样。失败的都不给行数和 `changes`。
   - `SYSTEM_MESSAGE` 本身不显示；`CHECKPOINT` 为 `compacted`；打断（工具或文字是 `CANCELED`）只给一条 `interrupted`，写了一半的话照样给；`ERROR_MESSAGE` 只在后来没恢复时给 `error`，和 pi、omp 一致。不认识的 `type` 给 `other`。
   - 退回后给 `reset:true`，退掉的不再给，往前能翻到头。
2. **送话**：带制表符的话照 pi 的办法比对；`/` 开头的话照 pi 最多等 2 秒，没等到就报 `ok:true`、`confirmed:false`，普通发送和 `--after` 都算。`!` 开头的不放进来。
3. **Codex**：改文件的状态不是成功时，`added`、`removed`、`changes` 都是 `null`。成功的不变。
4. `docs/CONTRACT.md`、`docs/DESIGN.md` 跟着更新，写清和别家不同的地方，以及上面几条旧限制。

## 怎么算做完

- agy 能读整段会话、接着读、往前翻、按编号取细节；`supports.transcript` 为 `true`，`supports.steer` 仍为 `false`。
- 沿用 R71 的命令、字段和退出码；一家一个适配器，公用部分不写某一家的名字。
- 接着读和往前翻都不能每次从头读整份文件。
- 给 agy 送带制表符的话报送到；送 `/` 命令报已送出、没法确认；普通话真没送到，照样报没送到。
- Codex 改文件失败不再给行数。Claude Code、pi、omp 的结果不变。
- 验证只做这些：先写会失败的测试再改，用编的会话文件，盖住：没有对话、找不到文件；用户正文里带尖括号和空行；一步里几个调用的配对和在跑变跑完；后台命令跑完、取消、没有下文；两种 `edit_file`、`write_file`、失败的改文件；连退两次后的 `reset`、翻页、配对和后台命令；工具跑着和文字写了一半时的打断、出错重试成功、出错没恢复、压缩；换会话；坏行和半行。送达：制表符、`/` 命令、没送到的普通话，各一条，`--after` 一条。Codex 失败的 `FileChange` 一条。`cargo test --all-targets` 跑一次，`cargo clippy --all-targets -- -D warnings`，`cargo fmt --check`。真的 agy 和长会话的耗时由主控实测。觉得不够，在回复里说，不要自己加。

## 不要做

- 不接 canter；不做回答提问、批准；不动钩子、插话、打断和 `/fork` 之后的状态；不改 paddock、技能、`HANDOFF.md`。
- 不改公开的命令、字段、退出码。觉得非改不可，停下来问。
- 不写 `~/.gemini`、`~/.codex` 下的任何东西。用户的真实会话只能看结构，不把内容写进仓库、测试、完成记录或回复。测试数据自己编。不读 `~/.gemini` 下的凭证。
- 不加新依赖，不用 Python。
- 不安装、不部署、不换 `~/.corral/.runtime/helper`；自动测试不碰真的 `~/.corral`、`~/.gemini`。
- 不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral`、`pkill agy` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事，停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r78` 上提交。

## 对 paddock 的影响

兼容：命令和字段不变，agy 的 `supports.transcript` 从 `false` 变 `true`；给 agy 送 `/` 命令从退出码 3 变成 0、`confirmed:false`，和 pi 一样显示即可。Codex 失败的改文件不再有行数。只更新查询命令，不用换 helper，已经开着的 agy 也能用。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：agy 适配器按会话编号读完整记录，支持末页、增量、向前翻页和按编号取细节。先按步号排除退掉的行，再配工具和后台结果，保留原调用编号。普通发送和 `--after` 展开制表符比对，只有斜杠命令允许无回执。Codex 的 `FileChange` 只有成功才给行数和片段。已更新 DESIGN 和 CONTRACT。paddock 可沿用现有字段和显示方式，只需更新命令，无须换 helper。
- 验证：先跑合成会话和送达测试，旧版报不支持、误报没送到，Codex 失败仍有行数。修正后 11 项定向测试都通过。`cargo test --all-targets` 跑了一次，681 项通过、0 项失败、21 项按原设置忽略。`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 都通过。
- 拿主意的地方：复用原有的带时区时间解析、缺文件时核对当前会话结束事件、制表符比对。agy 的退回和结果配对独立实现。并行工具取消时用最先写入的取消记录给打断事件编号。没有要主控决定的事。
- 没做的事：真 agy 和长会话耗时留给主控实测。没有接 canter、回答或批准，没有改钩子、插话、打断和 `/fork` 后的状态。没有改 paddock、技能或 HANDOFF，没有安装、部署、合并或推送。
- 踩过的坑：通用测试钩子没拿到路径会写 `has_transcript:false`，主会话选不上。改用合成的 agy 全局钩子事件，只有 `has_transcript:true` 和会话编号，没有路径。并行工具分批取消时，直接取逆序遇到的第一条会让打断编号变化，改为回到调用时再发一条。

## 主控审查

- 2026-12-27，ranch/main。看过全部 diff，没有必须改的。agy 的规则在 agy 适配器里；挪到公用处的三样（带时区的时间、缺文件时核对会话、制表符比对）没写哪一家的名字，pi、omp、额度查询照旧用。
- 重跑标准测试：681 通过、0 失败、21 忽略；clippy、fmt 通过。
- 隔离环境里只读核对本机 168 份真实会话，共 24800 条：各类条目、工具状态、有行数的改文件，和另写的一份算法全部一致，编号没有重复。60 份一行一行变长、每次接着读，共 6106 次，拼起来和整段一致。调试版最慢：打开 43 毫秒，往前翻一页 125 毫秒，没有新内容时问一次 11 毫秒（最大一份 6 MB）。
- 真 agy 实测：改文件、失败的命令、后台命令跑完更新原条目、跑工具和写字途中打断、退回后 `reset` 并翻到头、制表符、`/help`，都对。
- 没试：真的 Codex 改文件失败（本机没有这种记录），真的压缩之后接着聊，经 ssh。
- 对 paddock：兼容，按任务文件「对 paddock 的影响」。
结果：一次过
