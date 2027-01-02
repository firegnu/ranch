# 任务：swarm 分工写的每件活，记下谁从几点写到几点（R99）

2027-01-02，ranch/main 交给 ranch/dev-r99（Codex，中：gpt-6.3-astra / high）。用户当天看过，同意派：「可以，先派 R99，合并后接着派 R100」。
路由：常规 / 交叉审查不要 / 影响面：改行为（路由：常规（置信 0.66）、拿不准（数据模型 0.28）、拿不准（看得见 0.04））。主控定：只在活的状态变化时多记一笔，写代码、收活、催活都不读它，记错了只会画错时间线，不用交叉审查。
类型：功能变更
依据：本轮只给 `swarm show` 的 `parts[]` 加一个只读字段 `runs`，给 paddock 画时间线（P5-283）。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。
依赖：R98b

## 用户原话

- 2027-01-02，在 paddock 那边看了样稿，选一人一条线、横着是时间、一件活一段色块：「可以，选时间线，把需求发给 ranch/main」

## 先读

- `docs/CONTRACT.md`「分工写代码（R92、R98、R98b）」的 `show` 一节。
- `crates/swarm/src/build/`，活的状态变化都在 `mod.rs`、`run.rs`、`mail.rs`、`files.rs`；测试在 `crates/swarm/tests/build.rs`。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r99`，分支 `r99`（派之前从 main 建好）。只动 `crates/swarm/`（`guide.md` 除外）、`docs/CONTRACT.md`、`docs/DESIGN.md`，以及本文件末尾的完成记录。
- 编译目录：`CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r99`。

## 要做的

`parts[]` 每项加 `runs`，一段一项，按先后排，只增加不删：

```json
"runs":[
 {"member":"codex","started_at":1798875300.1,"submitted_at":1798875520.4,"ended_at":1798875560.2,"result":"returned"},
 {"member":"codex","started_at":1798875560.2,"submitted_at":1798875700.0,"ended_at":1798875730.5,"result":"collected"}]
```

- 时间是 Unix 秒，用墙上时钟，和 `messages[].at` 一样。
- `started_at`：这件活开始写（变成 `working`）的时候。同一个人退回重写是新的一段，从退回那一刻算起。
- `submitted_at`：交活成功的时候，没交过是 `null`。交活被拒不算。
- `ended_at`、`result`：还没结束是 `null`。结束时一起写上：

| `result` | 意思 |
|---|---|
| `collected` | 组长收下 |
| `returned` | 组长退回 |
| `conflict` | 收的时候撞了，自动退回 |
| `dropped` | 组长放弃了这件活 |
| `left` | 写的人退出、被请走或被单独停掉，活变回没人做 |
| `stopped` | 整场结束时还没收下：到点、停场、叫停、出错 |

- 卡住（`stuck`）又恢复，还是同一段，不断开。
- 已经交了活的人退出，那一段不结束，等收下或退回。退回时人已经不在，照 `returned` 或 `conflict` 结束，不开新的一段。
- 没开始过的活是 `[]`。场结束、解散以后照样查得到。
- 以前的分工场没有记，给 `[]`，`show`、`ls`、`close` 都不报错。
- 只加这一个字段，别的字段、`ls`、讨论场都不变。CONTRACT 写上字段和对 paddock 的影响（兼容新增），DESIGN §11 加一两句。

## 怎么算做完

- 上面都做到，讨论、分组、追问的测试不改、照样全过。
- 验证只做这些：给下面四种情况写测试（能并进现有测试就并），项目标准测试、clippy、fmt 各跑一次。觉得不够，在回复里说，不要自己加。
  1. 退回一次再收下：两段，时间不倒着走，第二段从退回时开始。
  2. 写到一半人退出、换人做完：前一段 `left`、有结束时间，后一段是接手的人。
  3. 撞冲突、放弃、停场，各是 `conflict`、`dropped`、`stopped`；解散后还查得到。
  4. 没有 `runs` 的旧状态文件能 `show`、`ls`、`close`，给 `[]`。

## 不要做

- 不记点名等回话、等文件、空闲的时间，不加收件人字段（paddock 自己从 `@` 认）。
- 不改 corral、派活技能、`guide.md`、paddock。
- 不要按项目名或路径批量杀进程（`pkill -f ranch` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的用起的时候记下的 PID。
- 不开真的 agent，不碰 `corral ls` 里现有的 agent 和 `~/.ranch/swarm` 里的真场。
- 碰到要拿主意的事（包括上面的规矩做不到或互相矛盾），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r99` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。
