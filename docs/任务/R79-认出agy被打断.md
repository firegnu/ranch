# 任务：认出 agy 被打断（R79）

2026-12-27，ranch/main 交给 ranch/dev-r79（Codex，碰要害：`gpt-6.3-astra` / xhigh）。
路由：碰要害 / 交叉审查要 / 影响面：碰要害（路由：重（置信 0.28）、要、碰要害）
类型：功能变更
依据：本轮让 corral 认出 agy 被人按 Esc 打断，状态变 `idle`、`interrupted:true`，后面和别家已有的打断行为一样；不做插话、`/fork` 跟踪，也不改别家。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

在 paddock 的聊天里按 Stop（就是 `corral keys` 送 Esc）打断 agy 后，agy 不发任何钩子，corral 一直报 `working`。agy 又不能插话，聊天的输入框就一直关着，要去终端发一句才恢复。前几家没有这个问题。

以前定过只认明确事件，不按输出、静默时间或读屏猜打断（R22、R26）。用户 12-27 同意为 agy 破例：认它屏幕上自己写的那行字。原话：「可以，写 R79 的任务文件给我看吧」；paddock 主控转来的原话：「同意，允许看屏幕那一行，告诉 ranch主控」；看过本文件后说「可以，等 R78 合并后派 Codex 开工吧」。只有 agy、只认这一行；「看着像空闲」「一会儿没动静」仍然不算。

## 先读

- `docs/CONTRACT.md`「被人打断的一轮（R22）」；`docs/DESIGN.md` §7「读屏兜底」「被人打断的一轮」。
- `docs/调研/R26-agy被打断时报什么.md`（agy 1.4.2 时的情况）。
- `crates/corral/src/screen.rs`、`agents/agy.rs`、`agents/mod.rs`（`screen_rules`、`waits_on_terminal`、`transcript_interrupt`）、`events.rs` 的 `observe_transcript` 和 `update`、`cli.rs` 的 `status`、`status_from_pen`；测试 `tests/interrupted.rs`、`tests/adapters.rs`。

## 在哪里干活

- R78 也改 `agents/agy.rs`，等它合并后再从 main 建 worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r79`，分支 `r79`。只动 `crates/corral` 和 `docs/`。
- 编译目录：命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r79`。

## 已查清的（主控 12-27，agy 1.6.4，自己开的测试 agent）

打断后屏幕是这样，那一行在输入框上沿的正上方：

```text
● Bash(sleep 30) (ctrl+o to expand)
  ⎿  Interrupted · What should Antigravity CLI do instead?
────────────────────────────────────────────────
>
────────────────────────────────────────────────
Gemini Neon (High) · …
```

- 还在想、写字途中、跑工具、有后台命令在跑，这四种时候按 Esc 都有这一行，三次量到的都在 0.1 秒内出现。人按的和 `corral keys … esc` 都一样。
- 干活时，那个位置是转圈的一行（`⣾ Generating...`、`⢿ Loading...`、`⣯ Running command... 2s`）。
- 发下一句后，这一行先消失，约 0.6 秒后 `UserPromptSubmit` 才来（量到 2 次），之后干活时没再出现。
- 让模型回复里照抄这句话，干活时没有误认。
- 打断后在输入框里写草稿、打开 `/` 菜单，这一行还在。退回菜单（连按两次 Esc）会盖住它。
- 窗口 50 列时折成两行，前半句 `Interrupted · What should Antigravity CLI do` 还在第一行。
- 有后台命令时，输入框下面多一栏 `● [17:52:00] sleep 25 running`，再多一条横线。
- 聊天历史里，用户说过的每句话也是「一条横线，下一行 `> 正文`」，样子像输入框，别认错。
- 打断后，后台命令跑完，会晚到一个 `PostToolUse`，把状态又变成 `working`；这时 agy 没有再动，那一行还在。
- 排着队的话，打断后会回到输入框里当草稿。
- pen 早就给 agy 留着屏幕，`status` 回复里的 `screen` 就是，已经开着的 agy 也有。

没试过：批准框弹着时按 Esc；corral 改报 `idle` 之后再 `corral send`。这两样主控审查时用真的 agy 试。

## 要做的

1. 这一轮还没结束，而屏幕上输入框正上方就是那一行时，记成被打断：走现有的 `Interrupt`，`status` 为 `idle`、`interrupted:true`，`wait`、`reply`、`send`、`send --after`、`history` 照现有打断规则，不另写一套。
2. 只认最下面那个输入框正上方的那一行，要连同 `⎿`。正文里、历史里出现同样的字不算。
3. 认到一次就记住，之后开菜单盖住它也不变回 `working`；直到新的一轮开始。晚到的工具钩子不能让它卡回 `working`。
4. **不能把新的一轮认成被打断**：屏幕是先取的，事件是后读的，中间可能正好来了新的 `UserPromptSubmit`。取屏幕之后才开始的一轮，不能用这份屏幕判。
5. 认不出（没有屏幕、那句话变了、窗口太窄）就和现在完全一样，报 `working`。
6. 规则写在 agy 自己的适配器里，公用处不写 agy 的名字。别家不建屏幕、不多花开销，行为不变。
7. `docs/CONTRACT.md`、`docs/DESIGN.md` 跟着改：写明这是用户同意的例外、只认哪一行、认不出时怎样、没人查 `status` 时要等下次查才认出来。

## 怎么算做完

- 打断 agy 后，`corral status` 报 `idle`、`interrupted:true`，`corral send` 不再报 `not_idle`。
- 打断后接着 `corral send` 下一句，能送到、报 `confirmed:true`，agy 照常开始新的一轮，状态变 `working`，`interrupted` 清掉。聊天里点 Stop 之后就靠它接着聊。真的 agy 上由主控实测，过了才合并。
- 干活中的 agy 不会被认成被打断。`send --after` 不会因为打断提前送出。
- 认不出时和现在一样，不报错，也不误报空闲。别家的行为不变。命令、字段、退出码不变。
- 验证只做这些：先写会失败的测试再改，用合成的屏幕和事件，盖住：四种时候的打断；转圈时；历史和正文里有同样的字；草稿、菜单、后台任务栏、50 列；认到后被菜单盖住；晚到的 `PostToolUse`；第 4 条的先后；没有屏幕、那句话变了；`wait`、`send`、`send --after` 各一条；下一句开始后清掉。`cargo test --all-targets` 跑一次，`cargo clippy --all-targets -- -D warnings`，`cargo fmt --check`。真的 agy 由主控实测。觉得不够，在回复里说，不要自己加。

## 不要做

- 不靠静默时间、没有转圈、`CANCELED` 记录或 agy 日志判断。
- 不改钩子、插件、pen 的协议，不改 `/fork` 跟踪、插话、读会话；不改 paddock、技能、`HANDOFF.md`。
- 不改公开的命令、字段、退出码。觉得非改不可，停下来问。
- 不写 `~/.gemini` 下的任何东西，不读里面的凭证和用户的会话。测试数据自己编。
- 不加新依赖，不用 Python。
- 不安装、不部署、不换 `~/.corral/.runtime/helper`；自动测试不碰真的 `~/.corral`、`~/.gemini`。
- 不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral`、`pkill agy` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事，停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r79` 上提交。

## 对 paddock 的影响

兼容：命令和字段不变。agy 被打断后从一直 `working` 变成 `idle`、`interrupted:true`，和前几家一样。只更新查询命令，不用换 helper，已经开着的 agy 也能用。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：agy 适配器只认最下面输入框紧上方带 `⎿` 的完整打断提示，兼容 50 列折行。命中后走已有的 `Interrupt`，记入状态和历史，盖住提示或晚到 `PostToolUse` 都保持 `idle`、`interrupted:true`，下一轮输入清掉。已更新 CONTRACT 和 DESIGN，paddock 不用改。
- 验证了什么：先在隔离的合成终端复现两条测试都拿到 `working`，改后两条通过。覆盖思考、写字、跑工具、后台命令四种打断和任务列出的画面、晚到钩子、旧画面与新输入的先后。无屏幕沿用已有回归测试。验证了 `wait` 报打断，普通 `send` 送到后报 `confirmed:true` 并开始新一轮，`send --after` 等新一轮正常结束才送。`cargo test --all-targets` 跑一次通过，`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 通过。
- 拿主意的地方：用 pen 已有的 `last_output` 给画面定时，只认严格晚于本轮输入的画面，记下的时间可能晚于按键。只给启用这条规则的游标写入方用现有事件文件加锁，避免并发查询冲掉已认出的打断。首次查状态前提示就消失仍会漏认。没有要主控决定的事。
- 没做的事：真实 agy 的批准框上按 Esc 和打断后续发留给主控实测。没改钩子、插件、pen 协议、插话、`/fork` 或会话读取，没安装、部署、合并或推送。
- 踩过的坑：工具拦下了带 `rm -rf` 清理临时目录的命令，改用本分支编译目录内的隔离 HOME 和 CORRAL_HOME。

## 主控审查

- 2026-12-27，ranch/main。看过全部 diff，没有必须改的。识别那一行的规则在 agy 适配器里，公用处不写 agy 的名字，别家不加锁、不看这句提示。
- 重跑标准测试：683 通过、0 失败、21 忽略；clippy、fmt 通过。
- 真 agy 1.6.4 实测：想的时候、写字途中、后台命令在跑、批准框弹着时按 Esc，都报 `idle`、`interrupted:true`，多数在 0.1 秒内。每次接着 `corral send` 都 `confirmed:true`（约 0.4 秒），新一轮开始后标记清掉。干活时高频查约 1700 次没有误判。`send --after` 在被打断的 7 秒里没有送出，正常结束后才送。认出后打开退回菜单不变回去。
- 交叉审查（`docs/任务/R79-审查.md`，Claude Code `opus[1m]` xhigh）：可以合并，必须改 0 条。
  - 建议改 3 是 CONTRACT 里一句旧说法，主控已改。
  - 建议改 1（旧版 corral 的等待还挂着、又有后台命令晚到时，会退回 `working`）、建议改 2（正拿着锁的查询被 `corral pause` 或 Ctrl-Z 冻住时，查这个 agy 会一直等）都很少见、恢复后不丢东西，不返工，要不要另做由用户定。
  - 可以不改 1 担心历史里还留着旧提示：真 agy 上发下一句后提示就没了，不会碰到。
- 没试：经 ssh，比 50 列更窄的窗口。
结果：一次过
