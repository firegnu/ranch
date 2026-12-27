# 任务：给 pi 送话的误报，和 `supports.steer`（R75）

2026-12-27，ranch/main 交给 ranch/dev-r75（Codex，高：`gpt-6.3-astra` / xhigh）。
路由：高 / 交叉审查不要 / 影响面：改行为（路由：重（置信 0.64）、拿不准、拿不准）
类型：Bug 修复
依据：本轮修正给 pi 送话的两种误报，并让 `status` 说清这一家能不能在干活时插话；不让 pi 学会插话。
提示：依据证据定位并修复导致问题的原因，保持无关行为不变。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

paddock 用真的 pi 跑 R74 时发现制表符误报和「看不出能不能插话」两处，主控审 R74 时发现 `!`、`/` 命令误报一处。用户 12-27 看过三处的说明后说「可以，写 R75 的任务文件给我看吧」，看过本文件后说「可以，派 Codex 开工吧」。

## 先读

- `crates/corral/src/cli.rs` 的 `deliver`、`send_once`、`confirmation`，和 `status_from_pen` 里算 `supports`、`last_input_source` 的两段；`crates/corral/src/after.rs` 里 `sending`、`sent` 两个阶段。
- `crates/corral/src/agents/mod.rs` 的 `PromptFormat`、`steer_key`、`steer_api`；`agents/claude.rs` 的 `prompt_format`（R72 的做法）；`agents/pi.rs`。
- `docs/CONTRACT.md` 开头的 `supports`、`--steer` 一节的退出码表；`docs/DESIGN.md` §7「送达确认（R72）」。

## 已查清的（主控 12-27，用真 pi 1.12.0 和现装的 `2f03ee7` 实测）

| 送出的话 | pi 报的输入事件 | corral 现在报 |
|---|---|---|
| 普通话 | 有，约 0.4 秒内确认 | 正确 |
| 带制表符 | 有，每个制表符换成 4 个空格 | `not_delivered`，`last_input_source` 标成 `agent` |
| `!echo hi`，前面带空格的也一样 | **没有**，命令执行了 | `not_delivered` |
| `/session`、`/tree` 这类 pi 自己的命令 | **没有**，命令执行了 | `not_delivered` |
| `/Users/…` 开头的话、不认识的 `/` 命令 | 有，和普通话一样 | 正确 |
| 菜单开着时送普通话 | 没有，**真没收到** | `not_delivered`，正确 |

- 制表符是 pi 的输入框换的（`pi-tui` 的 `editor.js`），固定 4 个空格，不按列对齐。pi 不给长话包标签。
- pi 提交前会去掉首尾空白，再看是不是 `!` 或 `/` 开头。
- `ok:true`、`confirmed:false` 是现成的结果：没有状态快照的 agent、暂停中的 agent 已经这样报，`--after` 的 `sent` 阶段也是。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r75`，分支 `r75`（派的时候从 main 建好）。只动 `crates/corral/`、`docs/CONTRACT.md`、`docs/DESIGN.md` 和本文件。
- 命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r75`。

## 要做的

1. **制表符**：给 pi 适配器加 `prompt_format`，照 R72 的办法认。
2. **`!`、`/` 命令**：由适配器声明「这样开头的话可能没有输入事件」，公用代码不写 pi 的名字，别家不变。
   - 照旧先等输入事件，等到了就照旧报 `confirmed:true`。
   - 最多等 2 秒（`--timeout` 更短就按它），没等到就报 `ok:true`、`confirmed:false`、退出码 0，带 `request_id` 和一句 `message`，不报 `not_delivered`。
   - 暂停中的照旧报 `paused:true` 那种结果。写入失败、有人在打字等拒绝都不变。
   - `--after` 一样处理，沿用 `sent` 和 `{"ok":true,"confirmed":false}`。
3. **`supports.steer`**：`status`、`wait` 的状态对象（含超时）的 `supports` 加布尔字段 `steer`。这一家接了干活时插话（`steer_key` 或 `steer_api`），且 `capabilities.steer` 为 1 时为 `true`，否则 `false`。
   - 现在应当是：Claude Code、Codex、omp、canter 为 `true`；pi、agy、Kimi、amp 和不认识的种类为 `false`。
   - `capabilities.steer` 和真插话时的行为都不变。它只说支不支持，不说这一刻能不能送。
4. **文档**：`CONTRACT.md` 写明 `supports.steer`，写明旧 pen 管着的 canter 可能给 `true` 但真插话仍报 9，所以调用方照旧要处理这个错误；写明给 pi 送 `!`、`/` 命令时的新结果。`DESIGN.md`「送达确认」补上 pi 的两条。

## 怎么算做完

- 给 pi 送带制表符的话，送到了就报送到，`last_input_source` 标成 `send`。
- 给 pi 送 `!` 命令和 `/` 命令，不再报「没送到」，改报「已送出，没法确认」，也不用白等 15 秒。
- 给 pi 送普通的话，真没送到的照样报没送到，不为了少误报而放宽。
- `corral send --after` 送的话同样适用。
- 看 `corral status` 就知道这个 agent 干活时能不能插话。
- 别家送话的结果都不变。
- 验证只做这些：先写测试复现上面的误报，确认它们因为这个问题失败，再改；`supports.steer` 用合成的 agent 查每一家的值，加一个 `capabilities.steer` 不是 1 的。用合成程序和合成事件，不开真实 agent。然后跑一次 `cargo test --all-targets`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`。用真的 pi 实测由主控来做。觉得不够，在回复里说，不要自己加。

## 不要做

- 不让 pi、agy、Kimi、amp 支持插话；不改 omp 的送达确认（接 omp 时再看）；不动钩子。
- 不改别的命令、字段、退出码；不改送出去的正文（不能把制表符先换成空格再送）；不加自动重发。
- 不改技能文件、`HANDOFF.md`、paddock。
- 不碰用户正在用的 agent，不对任何现有 agent `send`、`keys`、`stop`、`upgrade`；不部署，不切 `~/.local/bin`。
- 用户的真实会话不读、不写进测试和记录。
- 不用 Python；不加新依赖。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事（包括不改事件或游标格式就做不到），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r75` 上提交。

## 对 paddock 的影响

兼容：`supports.steer` 是新增字段，没有它时照旧。给 pi 送 `!`、`/` 命令从退出码 3 变成 0 加 `confirmed:false`，paddock 可以显示「已送出，没法确认」。只换查询和送话的命令，已经开着的 agent 不用重开。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：pi 适配器按每个制表符四个空格比对送达和来源，终端仍收原文。首个非空白字符是 `!` 或 `/` 时，普通发送和 `--after` 先等匹配输入，最多 2 秒，`--timeout` 更短就按它，没等到只报已送出、没法确认。`status`、`wait`（含超时）增加 `supports.steer`。已更新 DESIGN 和 CONTRACT，写明 paddock 可用新字段和未确认结果，旧 pen 管着的 canter 仍要处理退出码 9。
- 验证了什么：先用隔离的合成程序和事件复现制表符、`!`、`/` 误报，旧版两条 `--after` 记录都在写出约 15 秒后报 `not_delivered`。改后送达和来源断言通过，带回执的路径照常确认，普通正文缺回执仍报 3。八家适配器、未知种类和 `capabilities.steer:0` 的合成 pen 都查过，新增字段从缺失到符合预期。`cargo test --all-targets` 一次通过（662 通过，0 失败，21 忽略），`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 均通过。
- 拿主意的地方：`--after` 在正常写出、按写入证据恢复、暂停后继续时共用同一确认时长。等不到可选输入事件时才沿用 `known:false` 的 `sent` 终态，旧版也能认出已经结束。没有需要主控决定的事。
- 没做的事：真 pi 实测留给主控。没改插话行为、钩子、事件或游标格式、技能、paddock，没动用户的 agent，没部署、合并或推送。
- 踩过的坑：没有。

## 主控审查

- 2026-12-27，ranch/main。看过全部 diff：pi 的规则只在它自己的适配器里，公用代码只问「这样的话是不是可能没有输入事件」；别家送话的路径没变；送出去的正文没变，不自动重发。没有必须改。
- 重跑标准测试：662 通过、0 失败、21 忽略，clippy、fmt 通过。
- 真 pi 实测（测试 agent 用现装的旧版开，命令用这一版）：
  - 带制表符、多行加缩进和反引号的话约 0.4 秒内报送到，`last_input_source` 都是 `send`。
  - `!echo hi`（前面带空格的也一样）、`/session`、`/tree` 约 2.4 秒报 `ok:true`、`confirmed:false`；`!` 命令在会话记录里确实执行了。
  - `/Users/…` 开头的话照旧 `confirmed:true`；`/tree` 菜单开着时送普通话，照旧报 `not_delivered`。
  - `--after` 送 `!` 命令记成 `sent`，送带制表符的话记成 `confirmed`。
- `supports.steer`：真的 Claude Code、Codex 是 `true`，pi 是 `false`；其余各家用合成 agent 测过。
- 已知限制：`!`、`/` 命令碰上菜单开着真没收到时，也只说没法确认，用户已知道。
- 对 paddock：可以接 `supports.steer`，并把 `confirmed:false` 显示成「已送出，没法确认」。
结果：一次过
