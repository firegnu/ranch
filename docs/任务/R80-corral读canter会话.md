# 任务：`corral transcript` 接 canter，顺带修给 canter 送话的误报（R80）

2026-12-27，ranch/main 交给 ranch/dev-r80（Codex，中：`gpt-6.3-astra` / high）。
路由：中 / 交叉审查不要 / 影响面：改行为（路由：常规（置信 0.96）、拿不准、拿不准）
类型：功能变更
依据：本轮让 `corral transcript` 能读 canter 的主会话，命令、字段、退出码沿用 R71、R73、R74、R76–R78；给 canter 送带制表符的话和命令照 R75 的 pi 处理。不改 canter，不做在聊天里回答。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

聊天界面已接 Claude Code、Codex、pi、omp、agy，只剩 canter。canter 先补了公开约定（canter 的 P2-343，提交 `998b8eb`，本机已装）。用户 12-27 说「今天就剩这一个工作了，串行走吧」：这件做完、装上，paddock 再测。看过说明后说「可以，告诉 ranch 主控开工吧」，送话误报一起修。需求：`/Users/firegnu/Developer/personal_projs/paddock/docs/需求/ranch-聊天界面接其余五家.md`。接法照用户说的：「这样接一个就是一个类似的插件。公用的部分可以写到一个文件中」。

## 先读

- **约定**：`/Users/firegnu/Developer/personal_projs/canter/docs/DESIGN.md`「会话记录的公开读取约定（P2-281）」整节。只用它承诺了的东西；和本文件不一致时以它为准，并在回复里说。
- `docs/CONTRACT.md`「corral transcript」和「给 pi 送话（R75）」；`docs/DESIGN.md` §7「送达确认」「读主会话」「接入 canter」。
- `crates/corral/src/transcript.rs`（公用层）、`agents/transcript.rs`（反向读行、`Edit::unified`）、`agents/agy/transcript.rs`、`agents/codex/transcript.rs`（一次改几个文件）、`agents/canter.rs`、`agents/pi.rs`；测试 `tests/protocol/agy_transcript.rs`。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r80`，分支 `r80`（已从 main 建好）。只动 `crates/corral` 和 `docs/`。
- 编译目录：命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r80`。

## 已查清的（主控 12-27，canter `998b8eb`）

统计了本机 233 份会话的结构，又用自己开的测试 agent 实测。最大一份 38.5 MB，单行最大约 1.2 MB。

**文件**

- 路径是 agent 目录里 `canter-session.json` 的 `transcriptPath`。旧版 canter 开的没有这一项。
- `/new` 时 `canter-session.json` 马上换，corral 的事件里随后才有新会话的 `SessionStart`，中间有一小段两边的会话编号对不上。
- 约 98% 的行是 `item.delta`，用不上。最后 50 条内容往前要跨的字节，中位 2.1 MB，最多 6.2 MB。

**从后往前读时容易错的**

- 同一个 `item.id` 可以有两行 `item.started`（自动批准的命令，本机 27 次）。先读到的是第二行，这时还不知道前面有没有第一行；而接着读时，第一行可能已经给出去过。
- `session.rewound` 去掉 `beforeTurnId` 那一轮和之后的；`beforeTurnId` 也可能是前一次回退的 `record.id`，那一轮没有 `turn.started`。
- 审查轮的标题在 `turn.started`，排在用户消息前面，从后往前读是后见到。
- `backgroundCommand.updated` 和原命令的完成行先后不定，可能在这一轮之外。
- `backgroundEvent` 会排在 `turn.completed` 之后。

**实测的次序**

- 思考、文字、工具的完成行都按说的次序写。思考的完成行带 `durationMs`。
- 插话：交给模型时才写一条 `userMessage`，原文不改，只写一次；几句插话各写一条，不合并；排到下一轮的也是这样。还没交给模型就被打断的，canter 丢掉，记录里没有。
- 跑命令时按 Esc：命令记 `failed`、没有 `exitCode`，接着 `turn.completed` 为 `interrupted`。
- `!echo hi` 自成一轮，里面只有一条 `source: "userShell"` 的 `commandExecution`，没有 `userMessage`。
- `/compact` 自成一轮，里面是一条 `contextCompaction`，没有 `userMessage`。
- 后台命令跑完，canter 自己开一轮告诉模型，里面是 `backgroundEvent`，没有 `userMessage`。

**送话**

| 送出的话 | canter 怎么处理 | 现在报什么 |
|---|---|---|
| 带制表符 | 每个换成 4 个空格，收到了 | 误报 `not_delivered` |
| `!echo hi` | 执行了，corral 收到的输入是空的 | 误报 `not_delivered` |
| `/help`、`/new`、`/compact` 这类自己的命令 | 执行了，没有对应的输入 | 误报 `not_delivered` |
| `/corral …` 这类技能 | 收到了，但文字里没有技能名 | 误报 `not_delivered` |
| `/Users/x …`（第一个词里还有 `/`） | 当普通话 | 0.4 秒确认 |
| 长的话、连续空行、缩进、反引号、`$` | 原样 | 0.4 秒确认 |
| `--steer` 插话 | 走公开接口 | 正常 |

不认识的 `/` 命令 canter 不发，留在输入框里；没打全的（如 `/status`）会补全成 `/statusline` 留着。corral 分不出这两种。

## 要做的

1. **接 `corral transcript`**：`supports.transcript` 变 `true`。规则写在 canter 自己的适配器里；和别家真一样的才放公用处，公用处不写哪一家的名字。
   - **找文件**：用 `transcriptPath`，核对 `sessionId` 就是 corral 当前的主会话。没有 `transcriptPath`、编号对不上、文件不在，都报现有的 `transcript_unreadable`，说明里分别写清（旧版的写要重开 canter）。
   - **用户的话**：照约定合并文字、数图片。审查轮第一条换成标题 `turn.review`。技能名只有约定承诺了才显示；没承诺时只给文字，没有文字也没有图片的给 `other`。
   - **模型的话**：只取完成行；`interrupted` 的半截话照样给。
   - **思考**：完成后给一条，`seconds` 只用 `durationMs`，没有就 `null`。
   - **工具**：`commandExecution` 为 `run`，`fileRead` 为 `read`，`fileChange` 为 `edit`，`collabAgentToolCall` 为 `agent`，其余 `other`。`tool` 用类型名，MCP 照 Codex 现在的写法。`target` 是命令、路径、`query`、`url`，其余 `null`。
   - **状态**：`completed` 为 `ok`；`failed`、`declined`、`blocked`、`interrupted` 为 `failed`；不认识的为 `unknown`。没有完成行的，这一轮还在跑为 `running`，已经结束为 `unknown`。被打断那一轮里的 `failed` 仍是 `failed`，另由打断那一条说明。
   - **用时**：`commandExecution` 有 `durationMs` 用它；其余用两行时间相减，有两行开始时从第二行算；只有完成行的为 `null`。
   - **两行开始**：始终是同一条，编号不变，内容和用时以第二行为准。
   - **后台命令**：以 `backgroundCommand.updated` 为准更新原来那条，编号不变，接着读时要重新给出来。`running` 为真是 `running`；结束后退出码 0 为 `ok`，非 0 为 `failed`，`null` 为 `unknown`；用时用 `completedAt` 减 `startedAt`。输出只有转后台时的那一段，标成 `truncated`。
   - **改文件**：一个文件一条，和 Codex 一样。行数从 `diff` 数。只有 `completed` 才给行数和 `changes`；`diff` 里有约定的那种截断行时不给行数，`changes` 标成 `truncated`。
   - **`!` 命令**：`kind:"command"`、`source:"shell"`，输出在细节里。
   - **事件**：`contextCompaction` 有 `afterTokens` 给 `compacted`，没有就不显示；`turn.completed` 为 `interrupted` 给 `interrupted`，为 `failed` 给 `error` 带原因。
   - **回退、撤回**：去掉的轮不再给，给过的要 `reset:true`；往前能翻到头。撤回的轮不另给「打断」。
   - `backgroundEvent` 和约定外的行、条目都不显示。
2. **送话**：带制表符的话照 pi 的办法比对。`!` 开头的、第一个词以 `/` 开头且里面没有别的 `/` 的，最多等 2 秒，没等到就报 `ok:true`、`confirmed:false`，普通发送和 `--after` 都算；`--steer` 不变。
3. `docs/CONTRACT.md`、`docs/DESIGN.md` 跟着更新，写清和别家不同的地方，以及不认识的 `/` 命令会留在输入框里、corral 分不出来。

## 怎么算做完

- canter 能读整段会话、接着读、往前翻、按编号取细节；`supports.transcript` 为 `true`，`supports.steer`、`supports.answer` 不变。
- 沿用 R71 的命令、字段和退出码；一家一个适配器，公用部分不写某一家的名字。
- 接着读和往前翻都不能每次从头读整份文件；`item.delta` 很多时也不能慢下来。
- 给 canter 送带制表符的话报送到；送 `!`、`/` 命令报已送出、没法确认；普通话真没送到，照样报没送到。
- 其余五家的结果不变。
- 验证只做这些：先写会失败的测试再改，用编的会话文件，盖住：没有对话；旧版没有 `transcriptPath`、编号对不上；在跑变跑完；两行开始分两次读到，编号不变；只有完成行、没有完成行；后台命令更新在完成行之前、之后、轮外，以及退出码为 `null`；一次改几个文件、失败的、截断的 `diff`；插话、审查轮、图片、`!` 命令；打断、出错、压缩成功和失败；回退两次（第二次的 `beforeTurnId` 是第一次的 `record.id`）后的 `reset` 和翻页，撤回；`/new` 换会话；坏行、半行、文件变短。送达：制表符、`!`、`/` 命令、`/Users/…`、没送到的普通话，各一条，`--after` 一条。`cargo test --all-targets` 跑一次，`cargo clippy --all-targets -- -D warnings`，`cargo fmt --check`。真的 canter 和长会话的耗时由主控实测。觉得不够，在回复里说，不要自己加。

## 不要做

- 不做回答提问、批准；不动 canter 的状态翻译、插话、回答和 pen；不改 canter、paddock、技能、`HANDOFF.md`。
- 不改公开的命令、字段、退出码。觉得非改不可，停下来问。
- 不用约定外的字段。觉得缺，停下来说缺哪个，由主控去问 canter。
- 不写 `~/.canter` 下的任何东西。用户的真实会话只能看结构，不把内容写进仓库、测试、完成记录或回复。测试数据自己编。不读 `~/.canter/auth`、`config.json`。
- 不加新依赖，不用 Python。
- 不安装、不部署、不换 `~/.corral/.runtime/helper`；自动测试不碰真的 `~/.corral`、`~/.canter`。
- 不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral`、`pkill canter` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事，停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r80` 上提交。

## 对 paddock 的影响

兼容：命令和字段不变，canter 的 `supports.transcript` 从 `false` 变 `true`；给 canter 送 `!`、`/` 命令从退出码 3 变成 0、`confirmed:false`，和 pi 一样显示即可。旧版开的 canter 读会话报 `transcript_unreadable`，要重开。`/new` 之后有一小段时间也可能报它，下次再读就好。只更新查询命令，不用换 helper。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：canter 适配器核对主会话编号，按公开的 `transcriptPath` 读取会话，支持末页、接着读、往前翻和按编号取细节。接入消息、工具、后台更新、打断、出错、压缩、回退和撤回。普通发送和 `--after` 展开制表符比对，按首词区分命令和路径。更新了 DESIGN 和 CONTRACT。paddock 可沿用现有字段和 pi 的未确认提示，只需换查询命令，不用换 helper。
- 验证了什么：先用合成会话、合成服务端和隔离的终端复现 `unsupported`、`not_delivered`、重复开始、后台更新和回退等问题，再逐项跑通任务列的用例。`cargo test --all-targets` 跑了一次，693 项通过、21 项按原设置跳过、0 项失败。`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 通过。
- 拿主意的地方：逆读时先跳过紧凑格式的顶层 `item.delta`，其余格式照常解析。按轮收齐再从轮首配对，第一次开始定编号，第二次开始更新内容和计时。多文件改动先占一个编号，完成时按实际列出的文件拆开，避免失败后留下多余的运行中条目。技能名没有公开承诺，不猜。没有需要主控决定的事。
- 没做的事：真 canter 和长会话耗时留给主控。没有改状态翻译、插话、回答、批准或 pen，没有改 canter、paddock、技能或 HANDOFF。没有安装、部署、合并或推送。
- 踩过的坑：直接沿用 pi 的制表符比对后，送达能确认，来源却可能标成 `agent`。合成服务端复现了 R59 先记空输入、再沿用开轮时间补正文的情况。给 canter 开启同一时刻跳过空占位的比对规则后，来源恢复为 `send`。

## 主控审查

- 必须改 0 条。只动了该动的；公用处没有写哪一家的名字；「不要做」里的都没做。取舍都同意：多文件改动完成后才拆成几条，`!` 命令和后台命令沿用第一次开始的编号。
- 标准测试重跑 693 通过、0 失败、21 忽略，clippy、fmt 通过。
- 用独立算法比对本机 231 份真实会话共 6112 条，逐条一致，没有重复编号；53 份模拟一行行变长、接着读 8938 次，拼起来和整段一致。优化编译下，最大的 38.7 MB 会话打开 34 毫秒，翻页最慢 71 毫秒。
- 真的 canter 走过：改文件、命令失败、后台命令、插话、打断、退回旧提问、`/new`，制表符、`!`、`/` 命令、`/Users/…`、`--after`，都对。
- 没试过：真的整轮出错、审查轮、一次改几个文件，只有合成测试；经 ssh 在别的机器上。
- 建议先不管：`corral send` 恰好碰上 canter 自己开一轮（后台命令跑完）时，话会排到下一轮，`last_input_source` 可能标成 `agent`，不影响送达；`!` 命令也标成 `agent`。
- 退回旧提问后 canter 会把那句放回输入框，这时再 `corral send` 会和它并在一起送出。这是 canter 的行为，`merged_with_draft` 会说明。

结果：一次过
