# 任务：swarm 记下这一场在商量哪件任务，ls 带上目录

2026-12-31，ranch/main 交给 ranch/dev-r94（Codex，中／其余：gpt-6.3-astra / high）。用户看过任务书后说：「可以，派 R94 吧」。
路由：中 / 交叉审查不要 / 影响面：改行为（路由：常规（置信 0.92）、拿不准（核心规则 0.24）、拿不准（看得见 0.02）；只加一个可选字段和一个只读输出，不碰留言写入、进程和身份检查，所以不交叉审查）
类型：功能变更
依据：本轮只加 `--task` 和 `ls` 的 `cwd` 两样，不改别的行为。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

paddock/main 12-31 转来（用户贴给 ranch/main）：P5-266 要从看板卡片上开 swarm 商量那件活，用户 12-31 同意，缺两样：

- 「ranch swarm start 能记下这一场是商量哪件任务，例如 --task P5-266（可选，不写就是没有）。show 和 ls 都带回 task，没写时为 null。只是记下来，ranch 不用懂它的意思。」
- 「ls 每项带上 cwd。不同仓库会有同名编号，看板要靠目录分清是哪个仓库的。」
- 「解散之后 show、ls 也要照样给得出这两样，卡片上要一直看得到结论。」

## 先读

- `docs/CONTRACT.md`「`ranch swarm`（R86）」、`docs/DESIGN.md` §11。
- `crates/swarm/src/lib.rs` 的 `Options`、`board.rs` 的 `Room`、`postman.rs` 的 `open`。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r94`，分支 `r94`（已从 main 建好）。
- 编译目录：`CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r94`。

## 要做的

- `ranch swarm start … --task <编号>`：可选，原样存下，不检查格式、不去找任务文件。空的、重复写的按现有的开场参数错误报（退出码 2）。
- `start`、`show` 的对象和 `ls` 的每一项都带 `task`，没写时是 `null`。
- `ls` 的每一项带 `cwd`，和 `show` 的一样。
- 解散以后两样都照样给。以前开的场没有这个记录，`task` 给 `null`，不能因此读不了。
- 只记在 swarm 自己的文件里：不写进给各家的话，不给 agent 加 `task=` 标签（会被看板当成那件任务的 agent）。
- 用法说明、CONTRACT 写上这两样，DESIGN §11 补一句为什么只记不懂。

## 对 paddock 的影响

兼容新增，现有调用不用动。

## 怎么算做完

- 上面「来历」里的三条都做到。
- 验证只做这些：一条针对这件活的测试，先确认它因为没有这个功能而失败；`cargo test --all-targets` 跑一次；`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`git diff --check`。觉得不够，在回复里说，不要自己加。

## 不要做

- 不改 `crates/swarm`、`docs/CONTRACT.md`、`docs/DESIGN.md` 和本文件以外的东西。
- 不顺手改 `R86-审查.md` 里的「建议改」「可以不改」，它们另外安排。
- 测试用假的 `corral` 和隔离的 HOME，不开真实 agent，不碰用户的 agent 和 `~/.ranch`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事，停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在自己的分支上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么。开场可用 `--task <编号>` 原样记录任务。`start`、`show`、`ls` 都给出 `task` 和 `cwd`，解散后仍可查。未指定和旧场缺字段时返回 `task: null`。已更新用法、CONTRACT 和 DESIGN §11。对 paddock 是兼容新增，现有调用不用改。
- 验证。新增一条隔离 HOME、使用假 corral 的测试。改动前带 `--task` 开场报用法错误、退出码 2，改动后在唯一一次 `cargo test --all-targets` 中通过，全套无失败。覆盖原样保存、解散前后查询、旧场、未指定、空值和重复参数，也检查了各家的启动参数。`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`git diff --check` 均通过。
- 拿主意的地方。沿用题目的判空规则，纯空白也算空，非空编号保留首尾空白。没有需要主控决定的事。
- 没做的事。没有改提示词和 agent 标签，没有开真实 agent、改 paddock 或处理 R86 审查建议。未合并、推送或部署。
- 踩过的坑。没有。

## 主控审查

2026-12-31，ranch/main。来历里的三条都做到，只动了允许的目录。在 `d9ba026` 上重跑全套 711 通过、0 失败、21 忽略，clippy、fmt、`git diff --check` 通过。纯空白编号当空值拒绝，同意。没有要改的。

超出预算的验证：无
中途停下来问：0 次
合并后补修：无
结果：一次过
