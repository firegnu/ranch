# 任务：`corral send` 给 Claude Code 的送达误报（R72）

2026-12-27，ranch/main 交给 ranch/dev-r72（Codex，高：`gpt-6.3-astra` / xhigh）。
路由：高 / 交叉审查不要 / 影响面：改行为（路由：重（置信 0.52）、拿不准、拿不准）
类型：Bug 修复
依据：本轮修正送达确认的两种误报、`last_input_source` 标错和读会话多出的空行；不改命令、字段和退出码。
提示：依据证据定位并修复导致问题的原因，保持无关行为不变。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

paddock 用真会话跑 R71 时发现两处，主控又查出一处同源的。用户 12-27 看过下面「怎么算做完」的前四条，同意做；看过本文件后说「可以，一起修，派 Codex 开工吧」，「一起修」指 `last_input_source`。

## 先读

- `crates/corral/src/cli.rs` 的 `send_once`、`confirmation`、`status` 里算 `last_input_source` 的那段；`crates/corral/src/after.rs` 里调用 `confirmation` 的那段；`crates/corral/src/events.rs` 的 `normalize`、`digest`、`update`。
- `crates/corral/src/agents/claude/transcript.rs` 的 `unpaste`；`docs/DESIGN.md` §7 开头的适配器结构；`docs/CONTRACT.md`「corral transcript（R71）」。

## 已查清的（主控 12-27 用真 Claude Code 2.1.358 实测）

`UserPromptSubmit` 钩子里的 `prompt` 和会话记录里的正文一字不差，都是 Claude Code 改过的：

| 送出的话 | agent 收到的 | corral 现在报 |
|---|---|---|
| `a\tbc\td` | 每个制表符固定换成 4 个空格，不按列对齐 | `not_delivered` |
| 长文字（测的是 40 行），或带连续空行的短文字 | `\n\n<pasted_content id="…">\n原文\n</pasted_content id="…">\n` | `confirmed:true`、`merged_with_draft:true`，其实没有草稿 |
| 长文字又带制表符 | 上面两种一起 | `not_delivered` |
| 普通短文字 | 原样 | 正确 |

- 标签里的原文连行尾空格、连续空行都保留。本机最近 10 天的 37 处粘贴标签，紧挨标签的换行都是这个样子：开标签前 2 个、开标签后 1 个、闭标签前 1 个、闭标签后 1 个；前后另有文字时，多出来的换行是用户自己的。
- 原因：`confirmation` 先比摘要、再看 `last_prompt` 是否包含原文。包了标签时摘要不同但包含，就报成混了草稿；制表符换掉后两样都对不上。
- `cli.rs` 里算 `last_input_source` 的那段也是比摘要，所以送的长话被标成 `agent`（实测确认）。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r72`，分支 `r72`（已从 main 建好）。只动 `crates/corral/` 和 `docs/CONTRACT.md`、`docs/DESIGN.md`、本文件。
- 命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r72`。

## 要做的

- 送达确认和读会话都按 Claude Code 的实际改写来认。Claude Code 特有的规则放在它的适配器里，公用代码不写它的名字；别家的确认行为不变。
- 不改事件文件、游标和共用 helper 的格式：过渡期有旧版 corral 同时操作同一批 agent，已经开着的 Claude 不用重开就要生效。
- `CONTRACT.md` 补一句：粘贴内容去掉外包标签和 Claude Code 随标签加的换行。

## 怎么算做完

- 带制表符的话，送到了就报送到。
- 长的话不再误报「和草稿并在一起」；真有草稿时照样提示（草稿在标签外面，或和短的话直接相连）。
- 聊天里读出来的粘贴内容，前后不再多出 Claude Code 加的空行；用户自己打的空行和标签外的文字不丢。
- 真没送到的，照样报没送到，不为了少误报而放宽。
- `corral send --after` 送的话同样适用。
- `corral status` 的 `last_input_source`：用 `corral send` 送的长话、带制表符的话标成 `send`；人自己打的、agent 自己开的轮照旧，不会误标成 `send`。
- 验证只做这些：先写测试复现上表的三种误报、`last_input_source` 标错和多余空行，确认它们因为这个问题失败，再改；用合成程序和合成事件，不开真实 agent。然后跑一次 `cargo test --all-targets`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`。觉得不够，在回复里说，不要自己加。

## 不要做

- 不改命令、参数、字段、退出码；不改送出去的正文（不能把制表符先换成空格再送）；不加自动重发。
- 不碰用户正在用的 agent，不对任何现有 agent `send`、`keys`、`stop`、`upgrade`；不部署，不切 `~/.local/bin`，不改 `HANDOFF.md`。
- 用户的真实会话不读、不写进测试和记录。
- 不用 Python；不加新依赖。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事（包括不改事件或游标格式就做不到），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r72` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：Claude Code 适配器按每个制表符四个空格比对输入，送出的正文保持原样。`send` 和 `--after` 能认出整段粘贴，标签外有草稿或短话接着草稿时仍提示。修正了 `last_input_source`。读会话只剥掉配对标签和外包装自带的五个换行。已更新 DESIGN §7 和 CONTRACT 的会话说明，paddock 不用动。
- 验证了什么：用隔离的 HOME、CORRAL_HOME、`/bin/cat` 和合成事件先跑五项测试。改前两项含制表符的发送报 `not_delivered`，长话误报混入草稿，`--after` 的来源报 `agent`，会话多出五个换行。改后五项都通过，也核对了两种真草稿、重复同文的 agent 和人工输入、标签内外的空行和行尾空格。`cargo test --all-targets` 通过 645 项，失败 0 项，忽略 21 项。`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 都通过。三条命令各跑一次。
- 拿主意的地方：只把整条输入外的一对粘贴标签当作整段送达的包装，避免拼接不同片段后误认。来源须匹配整段摘要，Claude Code 的发送记录还须晚于上一条输入，避免下一轮同文沿用旧来源。没有要主控决定的事。
- 没做的事：没改事件、游标、共用 helper 或公开接口，没加重发。没开真实 agent、读真实会话、部署、合并或推送。新版命令发普通消息和新建 `--after` 不用换旧 pen。另一路 `--steer` 的发送摘要由 pen 自己算，新 pen 已同步使用适配器，旧 pen 插话带制表符时仍可能把来源标成 `agent`。
- 踩过的坑：第一次把两个测试名直接传给 `cargo test`，Cargo 拒绝第二个参数。改为用 `--` 把两个筛选词传给测试程序后，才跑到上述五项失败。

## 主控审查

- 2026-12-27，ranch/main。看过全部 diff：Claude Code 的改写规则只在它的适配器里，别家行为不变；送出去的正文、命令、字段、退出码、事件和游标格式都没动。没有必须改。
- 重跑标准测试：645 通过、0 失败、21 忽略，clippy、fmt 通过。
- 用真 Claude Code 验过（主控自己开的测试 agent，用现装的旧版启动，再用新程序送，已关）：制表符、长话、长话带制表符、连续空行、普通短话都报送到、没有草稿，来源是 `send`，读回来的文字和送出的一致（制表符是 4 个空格）。输入框里真有草稿时，短话、带制表符的、长话、草稿本身是粘贴的，四种都照样提示。
- 同意的取舍：发送记录须晚于上一条输入才算 `send`，免得下一轮同样的文字沿用旧来源。
- 建议改（不挡合并）：连着插两句话（`--steer`），两句都送出后才各自记下输入的话，第二句的来源会标成 `agent`。从代码看出来的，没实测，多常见不知道；只影响这个字段，不影响送达。
- 已知限制：旧版启动的 agent，用 `--steer` 插带制表符的话，来源仍可能标成 `agent`；重开或升级后就好。
- 对 paddock：命令和字段不变，不用动。
结果：一次过
