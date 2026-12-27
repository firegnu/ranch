# 任务：`corral transcript` 接 Codex（R73）

2026-12-27，ranch/main 交给 ranch/dev-r73（Codex，高：`gpt-6.3-astra` / xhigh）。
路由：高 / 交叉审查不要 / 影响面：改行为（路由：重（置信 0.48）、拿不准、拿不准）
类型：功能变更
依据：本轮让 `corral transcript` 能读 Codex 的主会话，命令、字段、退出码沿用 R71；不接别家，不做在聊天里回答。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

paddock 的聊天界面（P5-230）用户已经用上，说「看起来很cool啊」，接着要接其余五家：「接下来是接gpt，agy，pi，omp还有canter？」「那就新建几个任务吧。咱们一个个接」。Codex 是第一家，用过再接下一家。用户对接法的要求（R71）：「这样接一个就是一个类似的插件。公用的部分可以写到一个文件中」。

用户 12-27 看过这份任务文件后同意开工：「可以，派 Codex 开工吧」。

需求：`/Users/firegnu/Developer/personal_projs/paddock/docs/需求/ranch-聊天界面接其余五家.md`。

## 先读

- `docs/CONTRACT.md`「corral transcript（R71）」；`docs/DESIGN.md` §7「读主会话」。
- `crates/corral/src/transcript.rs`（公用层）、`crates/corral/src/agents/transcript.rs`（反向读行）、`agents/claude/transcript.rs`（现有的一家）、`agents/codex.rs`；测试 `crates/corral/tests/protocol/transcript.rs`。

## 已查清的（主控 12-27，Codex 0.180.0）

看了本机最近 20 份会话的结构，又用自己开的测试 agent 实测。每行有 `timestamp`、`ordinal`、`type`、`payload`。

**内容**：看 `event_msg` 的 `item_completed`，每条有不重复的 `item.id` 和 `started_at_ms`、`completed_at_ms`。`response_item` 的 `message` 是同样的话再记一遍，还混着给模型看的提示，不要用来出话。

| 记录 | 要点 |
|---|---|
| `UserMessage` | 开头的提问和干活时插的话都是它；正文在 `content` 的 `text`，图片是 `local_image`。回答 Codex 异步提问的那种，正文包着 `<send_user_message_question_reply>` 标签（20 份里 5 条，标签里的写法没细看） |
| `AgentMessage` | 过程中的话和最后的回答都是它；`send_message_to_user_async`、`request_user_input_async` 发给用户的话也在这里 |
| `Reasoning` | 只有起止时间可用 |
| `CommandExecution` | `command`、`aggregated_output`、`exit_code`、`status`（`completed`／`failed`）、`duration`。`source` 为 `user_shell` 的是用户的 `!` 命令 |
| `FileChange` | `changes` 以路径为键：`add` 带 `content`，`update` 带 `unified_diff`、`move_path`。267 次里约四成一次改几个文件 |
| `McpToolCall`、`ImageView`、`Extension` | 其他工具，`Extension` 有网页搜索和等待两种 |
| `ContextCompaction` | 压缩过；之前的行还在文件里 |
| `turn_aborted`、`task_complete` | 前者是打断；后者结束一轮，出错时带 `error`（现有 `transcript_failure` 在认） |

**在跑的工具**：命令跑完才有 `CommandExecution`。开始时只有一行 `response_item` 的 `custom_tool_call`（名字 `exec`，`input` 是一段脚本）或 `function_call`，结果是之后的 `…_output`，用 `call_id` 对上。

- 一段脚本可以跑几条命令、改几次文件：2920 次 `exec` 里，2383 次有 1 条条目，310 次有 2 条以上，228 次没有条目（查看后台命令的 `write_stdin`、纯算东西的脚本）。
- 条目自己的 `id` 和 `call_id` 对不上。用 `started_at_ms` 落在哪次调用的起止时间里来认，3056 条条目里只有 2 条对不上。
- 后台命令会在调用已经返回之后才跑完（74 条）；被打断的命令，`failed` 条目也可能写在 `turn_aborted` 之后。

**退回旧提问**（实测连退两次）：

- 用户发出下一句时才换新文件，会话编号不变，`SessionStart` 钩子报新路径，快照跟着换。
- **新文件里没有前面的对话**。第一行 `session_meta` 的 `history_base` 指回去：`{"thread_id","end_ordinal_exclusive","end_byte_offset"}`，表示旧文件到这个字节为止有效，后面的是被退掉的。
- 旧文件是文件名以 `<thread_id>.jsonl` 结尾的那份；连退两次就是一串，第二次指向第一次换出来的文件。旧文件可能在别的日期目录下（目录按创建日期分，编号是 UUIDv7，里面带时间）。

**其他**

- `/compact` 这类 `/` 命令没有记录，读不出来。
- 很旧的会话（抽查 0.94 及以前）没有 `item_completed`；0.139 起有。不活跃的旧文件会被压成 `.jsonl.zst`。
- 最近 20 份里最大 54 MB，单行最大 3 MB。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r73`，分支 `r73`（已从 main 建好）。只动 `crates/corral`、`docs/CONTRACT.md`、`docs/DESIGN.md` 和本文件。
- 命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r73`。

## 要做的

- 给 Codex 适配器加 `transcript`，`supports.transcript` 随之变 `true`。Codex 的规则只写在它自己那里；公用层为了接上「一份会话分在几个文件里」可以小改，但不出现哪一家的名字，Claude Code 的结果不变。
- **退回后**：按现有约定给 `reset:true`，最后一段和往前翻都能接着读到旧文件里仍有效的部分，被退掉的不给。旧文件找不到或已压缩，就当翻到头（`before:null`），不报错。
- **工具条目和编号**：条目给出去以后，除了 `reset` 不能消失，也不能换编号。
  - 调用刚开始就给一条 `running`，`tool` 为调用名。脚本里能直接认出命令就给 `target`，认不出为 `null`，不为此写脚本解析器。
  - 里面第一条条目完成后，沿用这个编号变成那条命令或那个文件；同一次调用里后面的条目各自新增。
  - 调用已返回、没有条目的，按调用本身给 `ok` 或 `failed`；后台命令后来跑完了，再用原编号更新。
  - 没有结果、那一轮已经结束的给 `unknown`；之后补来的结果照样更新。
- **对应关系**：
  - 命令 `action` 为 `run`，`target` 是命令本身，去掉外面的 `zsh -c` 这层。
  - 改文件 `action` 为 `edit`，一个文件一条，各有 `added`、`removed`；`--item` 的 `changes` 给这个文件的前后内容，`update` 只有改动片段，就给片段。
  - 看图 `read`，MCP、网页搜索和其余工具 `other`。`send_message_to_user_async`、`request_user_input_async` 的话已经有了，不再出工具条目。
  - `!` 命令是 `command`、`source` 为 `shell`，带输出。
- `CONTRACT.md` 写明 Codex 与 Claude Code 不同的地方（见下面「和 R71 对不上的」），`DESIGN.md` 的对照表从「仅对照」改成已接入，退回那一格补上 `history_base`。

## 和 R71 对不上的

字段都不用加，这几处含义或表现不同：

1. 在跑的工具可能只有调用名、没有命令；跑完后同一条会变成具体的命令或文件。
2. `/` 命令读不出来。
3. 改文件的 `old`、`new` 是改动片段，不是整个文件。
4. 用时取条目自己的起止时间。含不含等批准的时间没验证，主控的测试都是不弹批准框的。
5. 很旧的会话，以及退回前的旧文件已被压缩的，往前只能翻到能读的地方。

## 怎么算做完

照抄需求：

- `corral transcript` 和 `supports.transcript` 接 Codex。
- 沿用 R71 的命令、字段和退出码，不为某一家加字段。对不上的写在 ranch 的文档里；真要改公开格式，先告诉 paddock。
- 一家一个适配器，公用部分不写某一家的名字。

验证只做这些：

- 先写会失败的测试再改，用编的会话文件，盖住：一次调用一条、几条、没有条目；在跑变跑完后编号不变；后台命令晚到；改几个文件的行数；插话和图片；`!` 命令；打断、出错、压缩；连退两次后往前翻到第一个文件、被退掉的不出现；坏行和半行。
- 编好后对自己这个 agent（`ranch/dev-r73-1`，它就是 Codex）只读跑一次，只报条数、各种 `kind` 的个数、有没有报错，不输出正文。
- `cargo test --all-targets`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 最后各跑一次。
- 觉得不够，在回复里说，不要自己加。

## 不要做

- 不接 canter、pi、omp、agy；不做回答提问、批准；不动钩子；不改 paddock、技能、`HANDOFF.md`。
- 不改公开的命令、字段、退出码。觉得非改不可，停下来问。
- 不写 `~/.codex` 下的任何东西，不解压、不移动里面的文件。
- 用户的真实会话只能看结构，不把内容写进仓库、测试、完成记录或回复。测试数据自己编。
- 不加新依赖，不用 Python。
- 不安装、不部署、不换 `~/.corral/.runtime/helper`；自动测试不碰真的 `~/.corral`、`~/.codex`。
- 不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral`、`pkill codex` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事，停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r73` 上提交。

## 对 paddock 的影响

兼容：命令和字段不变，Codex 的 `supports.transcript` 从 `false` 变 `true`。只读文件，不用换 helper，已经开着的 Codex 也能读。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：Codex 适配器接了主会话、工具更新、按文件看改动和退回后的跨文件翻页。公用层把旧文件保留的部分排在当前文件之前。补了 CONTRACT 和 DESIGN。paddock 看到 Codex 的 `supports.transcript` 为 `true` 就能读，命令、字段、退出码没变，不用换 helper。
- 验证了什么：5 个合成会话测试先因 `unsupported` 失败，接入后全部通过。覆盖一次调用零条、一条和多条结果，工具编号、晚到的命令、多文件增删与细节、插话、图片、异步回答、用户命令、打断、出错、压缩、坏行、半行和连续两次退回。只读查询自己一次，共 105 条，`user` 2、`assistant` 10、`thinking` 51、`tool` 42，没有报错。`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 通过。`cargo test --all-targets` 在已有的 `history::segments_since_replay_and_archive_only_the_public_fields` 失败，后续测试目标未跑到。该次 protocol 中 R73 的 5 项均通过。
- 拿主意的地方：按主控补充要求，只有整段是异步提问回复标签，且数组每项的 `answer`、`question`、`questionItemId` 都是字符串时才按顺序换行拼接回答。正文提到标签、格式不符都原样保留。按开始时间匹配调用，第一条完成记录沿用调用位置，其余按完成记录的位置和文件序号编号。
- 没做的事：没接别家、回答或批准，没动钩子、paddock、技能或安装环境。没合并、推送。按要求最终检查各跑一次，未重跑或改动失败的历史测试。
- 踩过的坑：退回后，旧文件里的字节位置可能大于新文件的轮询位置，曾把保留的旧消息也当成增量。已用连续退回测试复现并修正，只有当前文件的变化会触发增量。全量测试中 `tests/protocol/history.rs:126` 释放测试锁后预期 `ls` 为空，实际仍有一项 `starting:true`，原因未确认。

## 主控审查

- 2026-12-27，ranch/main。看过全部 diff：Codex 的规则只在它自己的文件里；公用层只加了「把旧文件接在前面」，没有哪一家的名字；命令、字段、退出码没变，不写文件。没有必须改。
- 重跑标准测试：650 通过、0 失败、21 忽略，clippy、fmt 通过。
- 完成记录里失败的 `history::segments_since_replay_and_archive_only_the_public_fields`：主控连过 7 次（全套 1 次、单跑这一组 6 次）。它不碰这次改的代码，判断是原有测试的偶发失败，原因没查清，不挡合并。
- 用隔离环境核对本机 17 份真实会话，只数条数：各类条目和记录逐项相符，编号不重复，连退两次的那份跨 3 个文件也对。
- 另取 5 份，把文件一行一行长出来，每长一行接着读一次，共 2254 次：拼起来和整段一致，不漏、不多、不过期；`exec` 从在跑变成具体命令或文件时编号不变。
- 真 Codex 实测退回旧提问：旧游标给 `reset:true`，被退掉的提问不再出现，往前能翻到旧文件。
- 已知限制：同 R71，越往前翻越慢。54 MB 那份用调试版翻，最慢一页 1.2 秒，打开 0.07 秒，没有新内容时接着读 3 毫秒。
- 没验的：异步提问的回答只用合成数据测过；经 ssh 在别的机器上跑没试。
- 对 paddock：格式没变，`supports.transcript` 为 `true` 就能读。跑完的工具名是 `CommandExecution`、`FileChange` 等记录里的名字。
结果：一次过
