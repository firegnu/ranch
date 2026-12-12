# 任务：R59 corral 给配了 UserPromptSubmit 钩子的 canter 送话，不再误报 not_delivered

2026-12-12，ranch/main 交给 ranch/dev-r59（Codex，中档：gpt-6.3-astra / high）。
路由：常规 / 交叉审查不要 / 影响面：改行为（路由：常规（置信 0.85）、拿不准、拿不准）
类型：Bug 修复
依据：本轮只改 corral 对 canter 帧的翻译，让 `corral send` 能认出送进去的话；不改送达核对逻辑、不改别的 agent、不改 canter。
提示：依据证据定位并修复导致问题的原因，保持无关行为不变。
你是被委派的 agent：照本文件做，不要再开别的 agent（下面写明的测试 agent 除外）。

## 来历和用户原话

- 12-12 paddock 主控转来（用户让它直接问 ranch）：对 canter agent 用 `corral send`，话每次都送进去了，canter 也答完了，但 `corral send` 每次都返回 `{"ok":false,"error":"not_delivered","message":"no matching input event; not resending"}`。paddock 的语音大主控就是 canter，每转一句都念「无法确认大主控收到这句话」。
- 主控查明：canter 配了 UserPromptSubmit 钩子（本机 cairn 装了）时，`turn.started` 帧的 `turn.input` 是 `[]`，钩子放行后才发 `item.completed`（`item.type: userMessage`，原话在 `item.content` 的 text 里），`turn.completed` 的 `turn.input` 再回填。这是 canter 有意的设计（canter 仓库 `docs/DESIGN.md` 第 704 行）。corral 的 `Translation::event` 只从 `turn.started` 取 prompt，记成空串，摘要对不上。主控实测帧序：seq 3 `turn.started`（input 空）→ seq 4 `session.status: working` → seq 6 `item.completed` userMessage（约 50ms 后）→ 模型输出 → `turn.completed`（input 已回填）。
- 用户：问「这个爆炸半径大不大？是不是只是集成canter那块的代码？」，主控说明只改 canter 翻译后：「把你的决定给paddock，看看是否能满足他的需求」。
- paddock 主控回：能满足，第 5 条可以接受；「第 2 条很要紧，请保住：paddock 靠 status 里的 turn_started 和 state 认大主控的一轮……turn_started 要仍是 turn.started 那一刻，state 照常马上变 working」；paddock 还用 `corral reply` 取这一轮的回复原文。

## 先读

- `crates/corral/src/agents/canter.rs`：`Translation::event` 和它的测试（`translates_a_turn_only_when_the_session_becomes_idle` 一带）。
- `crates/corral/src/events.rs` 的 `update` 里 `UserPromptSubmit` 分支（`inputs`、`turn_started`、`last_prompt` 怎么记）；`crates/corral/src/cli.rs` 的 `confirmation`（怎么用 `inputs` 和 `last_prompt` 核对）。只读，不改。
- `docs/DESIGN.md` §7 接入 canter（R56）一段。
- canter 的帧格式（权威，只读）：`/Users/firegnu/Developer/personal_projs/canter/crates/canter-protocol/README.md` 里 `turn.started`、`item.completed`、`userMessage` 相关段落；`/Users/firegnu/Developer/personal_projs/canter/docs/DESIGN.md` 第 674、704 行。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r59`，分支 `r59`（已从 main 建好）。
- 编译目录：命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r59`。
- 只动 `crates/corral/src/agents/canter.rs`、`docs/DESIGN.md` §7 canter 那一段（补一两句），以及本任务文件末尾。

## 要做的

`turn.started` 的输入没有文字时，用这一轮第一个 `userMessage` 项目的文字作为这一轮的原话，让 `corral send` 核对得上。具体（主控定、用户同意、paddock 确认）：

1. 对 canter 的 `corral send`，话送进去了就返回 ok（confirmed），不再报 not_delivered。
2. `status` 的 `turn_started` 仍是 `turn.started` 帧那一刻的时间；`state` 照常在一轮开始时马上变 `working`，不等 `userMessage`。
3. `turn.started` 本来就带文字的（没配钩子），行为一点不变。
4. 后台叫醒轮（没有 `userMessage`，DESIGN 第 98 行）照现在记一次空输入，`input_count`、`turn_started` 和现在一样。
5. 被钩子拦下的轮（没有 `userMessage`）不再算作这句话送到：`corral send` 报 not_delivered。这是唯一有意改变的结果。
6. `corral reply`、`wait`、`after` 取到的结果不变。

插话（steer）也会产生 `userMessage`，不能把插话的文字当成这一轮的原话；只有 `turn.started` 输入为空的那一轮、它的第一个 `userMessage` 才算。怎么在翻译里记这个状态你定；不改 `events.rs` 的汇总和 `cli.rs` 的核对。

## 怎么算做完

- paddock 的原话：对 canter agent 用 corral send，话送进去了、canter 也答完了，corral send 不再返回 `{"ok":false,"error":"not_delivered",...}`。
- 上面「要做的」1–6 条做到。
- 验证只做这些：
  - `canter.rs` 里针对的单元测试，先写、确认现在失败：输入为空的 `turn.started` 后跟 `userMessage` 时，记下的原话是这句、时间是 `turn.started` 的时间、状态马上变 working；带文字的 `turn.started` 照旧；后台叫醒轮、被拦下的轮各一条；插话的 `userMessage` 不顶替原话。
  - 真 canter 实测一次：开 `ranch/test-r59`（`--label role=test`，cwd 用你的 worktree，命令用你编出来的 corral 在隔离的 `CORRAL_HOME` 下跑 `canter --yolo`），等 idle 后 `corral send` 一句短话，返回 ok/confirmed；用完 `corral stop`。如果卡在 canter 的信任框，停下来在回复里说，不要自己按。
  - `cargo test --all-targets --no-fail-fast`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 各一次。
  觉得不够，在回复里说，不要自己加。

## 不要做

- 不改 `events.rs`、`cli.rs`、别的 agent 的适配器，不改公开约定（命令、参数、JSON 字段、退出码）。
- 不改 canter 仓库，不改 paddock、Saddle。
- 不对 `corral ls` 里已有的 agent 做 `stop`、`send`、`keys`、`upgrade`，不 attach 上去打字；测试只用自己开的 `ranch/test-r59`，并且用隔离的 `CORRAL_HOME`。
- 不要按项目名或路径批量杀进程（`pkill -f corral`、`pkill -f ranch` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 不用 Python。
- 碰到要拿主意的事（包括发现要改 `events.rs` 或 `cli.rs` 才做得到、canter 的帧和上面写的不一样），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r59` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：只改 canter 帧翻译和对应单测，补了 DESIGN §7。开轮没有文字时照常立即记空输入、报 working，保留开轮时间。只用同一轮第一条完成的 `userMessage` 补记原话，插话不顶替。开轮已有文字、后台叫醒和被拦下的轮都不补记。
- 验证：先跑 canter 单测，钩子放行用例的 `last_prompt` 实际为空串，预期是「原话」。修复后 14 条全过。全量 `cargo test --all-targets --no-fail-fast` 579 条通过、19 条按原标记忽略、零失败，`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 均通过。
- 真机：在隔离的 `CORRAL_HOME` 用本分支编出的 corral 启动 `ranch/test-r59`（`canter --yolo`）。送话返回 `ok:true, confirmed:true, merged_with_draft:false`，耗时 0.457 秒。等到 idle，`last_input_source` 为 `send`，`last_input_at` 和 `turn_started` 相同，`reply` 取到「R59 OK」。已用 `corral stop` 停掉，退出码 0。
- 拿主意的地方：主控同意放行后用开轮时间再记一次输入，内部 `input_count` 多计一次。CLI 只用它判断是否从未输入，补记的真实摘要让 `last_input_source` 能认出 send。后台叫醒仍只计一次。公开约定不变，paddock 不用动。
- 没做的事：未改公共汇总、送达核对、其他适配器或其他仓库，未部署、合并或推送。
- 踩过的坑：canter 等目录信任，停下后由用户点了 Trust and continue。第一次送话被 `human_active` 挡住，按主控意见等了 17 秒再送成功，没加 `--force`。

## 主控审查

- diff 只动 `crates/corral/src/agents/canter.rs`、DESIGN §7 一句和本文件；没碰 `events.rs`、`cli.rs`、别的适配器、公开约定。「要做的」1–6 条和插话不顶替原话都有单测，真机送话 confirmed、`turn_started` 与 `last_input_at` 相同、reply 取到原文。
- 取舍「放行后沿用开轮时间再记一次输入、`input_count` 多计一次」同意：`input_count` 只在 `cli.rs` 判断从未输入时用；后台叫醒靠 `clientName == "background"` 认，canter `background.rs` 确实如此，认漏了也只是不补记。
- 主控重跑 `cargo test --all-targets --no-fail-fast`：579 通过、0 失败、19 忽略，与完成记录一致。
- paddock 主控事先确认这套行为能满足需要（第 2 条 turn_started 和 working 不变是它点名要保的）。
- 结果：一次过
