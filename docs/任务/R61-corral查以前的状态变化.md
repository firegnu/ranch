# 任务：R61 corral 加一条只读命令，查 agent 最近的状态变化

2026-12-26，ranch/main 交给 ranch/dev-r61（Codex，碰要害：gpt-6.3-astra / xhigh）；交叉审查交 Claude Code（opus[1m] / xhigh）。
路由：重 / 交叉审查要 / 影响面：碰要害（路由：重（置信 0.90）、拿不准、拿不准；主控定碰要害：要改 `ls` 和同名重开时加锁清理目录的那一段，每个 agent 的启动、停止都经过它）
类型：功能变更
依据：本轮给 corral 加 `corral history` 和它要的存档；不改现有命令的字段和行为，不改 paddock。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

- 12-26 paddock 主控转来，用户已同意转给 ranch：总览页（P5-216）改版，每个 agent 右边画最近六小时的时间线，哪段在干活、哪段在等用户、什么时候开的、什么时候关的。
- paddock 要的：「一条公开的只读命令，一次给出某个时间点以后所有 agent 的状态段」「包括这段时间里已经停掉或退出的 agent，带结束时间」「每个 agent 带 name、instance、kind、cwd、labels、started、started_by」「不需要提问、命令、回复这些内容，只要状态和时间」「总览页开着时大约一分钟查一次，关着不查，所以一次调用要轻」。
- 命令名、字段、做法由 ranch 主控定，见「要做的」。
- 12-26 paddock 主控看过草稿，总体同意，「给不准的」都能接受，24 小时够；提的三点已写进第 8、11 条：按段的结束时间算 24 小时、`ls` 不列时存档已经写好、`upgrade` 后仍是一条。它按返回的 `now` 对齐远程机器的时间，`now` 要保留。

## 现状（主控查过）

- 在跑的 agent：`events` 文件从开起来一直追加，没有裁剪；`events.rs` 的 `read` 只从 `cursor` 记的位置往后读，把状态汇总在 `cursor` 里，只留当前状态。状态变化都经过 `events.rs` 的 `update`（末尾 `s["state"] != previous` 那一处）。
- 停掉的 agent：`exit.json` 有结束时间，但下一次 `corral ls` 就把 `state::FILES` 全删掉；同名重开也先删。paddock 每秒跑一次 `ls`，等于停掉就没了。
- 有几家的状态，`status` 是查的那一刻看屏幕、标题或会话记录补判的，`events` 里没有（见「给不准的」）。

## 先读

- `crates/corral/src/events.rs` 的 `update`、`read`、`observe_transcript`；`crates/corral/src/cli.rs` 的 `status_from_pen`；`crates/corral/src/state.rs` 的 `FILES`、`list`；`crates/corral/src/pen.rs` 的 `worker` 开头清旧文件的一段、结尾写 `exit.json` 的一段。
- `docs/任务/R51-stop与ls同时跑丢退出记录.md`：`stop` 和 `ls` 怎么用 `stop.lock` 协调，不能弄坏。
- `docs/CONTRACT.md`「`started_by`（R60）」一节。

## 在哪里干活

- worktree：`../ranch-worktrees/r61`，分支 `r61`（已从 main 建好）。只动 `crates/corral` 和 `docs/CONTRACT.md`、`docs/DESIGN.md`、本文件。
- 命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r61`。

## 要做的

### 命令

`corral history [--since <Unix 秒>]`，一行 JSON，退出码 0：

```json
{"ok":true,"now":1798262702.8,"oldest":1798176302.8,"agents":[
  {"name":"paddock/dev-overview-1","instance":"4de6904848c5","kind":"claude","cwd":"/…","labels":{"task":"P5-216"},
   "started":1798260253.2,"started_by":{"name":"paddock/main","instance":"b0c78222058f"},
   "ended":null,"ended_estimated":false,
   "segments":[
     {"state":"starting","start":1798260253.2,"end":1798260254.0,"event":null},
     {"state":"working","start":1798260254.0,"end":1798260900.1,"event":"UserPromptSubmit"},
     {"state":"idle","start":1798260900.1,"end":null,"event":"Stop"}]}]}
```

1. 只留最近 24 小时。`oldest` 是能查到的最早时间；`--since` 比它早时从 `oldest` 起给，不报错；不带 `--since` 就从 `oldest` 起。
2. 给出和 `--since` 之后有重叠的段，整段给，不截起止时间；这段时间里在跑过的 agent 都列出，包括已经停掉的。还在跑的 agent `ended` 为 `null`，最后一段 `end` 为 `null`；停掉的，两处都是结束时间。
3. `state` 用 `status` 的那几个词：`starting`、`working`、`blocked`、`idle`、`exiting`、`unknown`。`event` 是让它进入这一段的事件，和 `status` 的 `last_event` 同一套说法：`idle` 段的 `StopFailure` 是出错停下，`Interrupt` 是被打断，`Stop` 是正常结束。corral 没有单独的“出错”状态，这里也不新造。
4. 每次运行一条，用 `instance` 区分；同名重开过的，同一个 `name` 会有几条。
5. 正常退出的用 `exit.json` 的时间。没有退出记录的（pen 被强杀、机器重启），`ended` 用最后一个事件的时间，没有事件就用 `started`，`ended_estimated` 为 `true`。
6. 不给提问、命令、提示词、回复、标题。存档里也不写这些。
7. corral 不认识的程序（如 `/bin/cat`）只有一段 `unknown`。旧 pen 管着、版本不兼容（`ls` 里 `incompatible`）的不列。

### 怎么存

8. 在跑的：`update` 里状态变化时，顺带把这一段记进 `cursor`，和读到的位置一起原子写。`cursor` 的版本号加一：旧缓存会从 `events` 重算，所以部署前就在跑的 agent 也有从开起来到现在的记录。结束超过 24 小时的段丢掉，按结束时间算，不按开始时间算：闲了两天的主控，最后一段还没结束，必须留着。一个 agent 最多留 1000 段，超了丢最旧的。`corral upgrade`、`recover` 之后 instance 不变，仍是一条，以前的段不丢、不重。
9. 停掉的：`ls` 清理目录和同名重开清旧文件之前，在已经拿到锁的地方，把第 2 条那些字段存成一个小文件，放在 `CORRAL_HOME` 下一个以点开头的目录里（agent 名字不能以点开头，不会撞），每次运行一个文件，按 `instance` 命名，原子写，权限 0600。结束超过 24 小时的存档，在存新的和 `history` 时顺手删。
10. 存档失败（磁盘满、事件读不了）不能挡住清理、`ls`、`start`、`stop`，也不改它们的输出。
11. `ls` 已经不列的 agent，`history` 就要查得到（存档失败除外）；paddock 看到有 agent 从 `ls` 消失，会马上补查一次。包括刚停、`stop` 还拿着 `stop.lock`、目录还没清的那一瞬间：这时直接从它的目录里读。`history` 可以像 `ls` 一样顺手清理已退出的目录。

### 给不准的（写进 CONTRACT，不用想办法补）

- **amp、agy、Kimi 的批准框**：靠看屏幕或标题才知道在等人，这段会算成 `working` 或 `idle`，不是 `blocked`。
- **Claude Code 按 Esc 打断**：没有钩子，靠查 `status` 时读会话记录才认出。这期间有人在查 `status`（paddock 开着就会）时准；没人查，`working` 会一直拖到下一个事件。
- **Kimi**：状态从会话记录推出来，同样是查的时候才更新，时间取记录里的。
- **canter**：和服务端断开时 `status` 报 `unknown`，历史里仍是断开前的状态。
- **出错停下**：Codex、pi、omp 没有这种事件，出错也是 `Stop`。
- **暂停**：暂停和恢复的时间没有记录，那段仍是暂停前的状态。
- 因此在跑的 agent 当前是什么状态，以 `corral status` 为准，不拿最后一段顶替。

### 文档

12. `docs/CONTRACT.md` 加一节写清上面这些和对 paddock 的影响：兼容新增，paddock 在自己的任务里接；旧版 corral 不认识这条命令，报 `usage`、退出码 1，前端当成没有历史。部署前就停掉的 agent 没有记录。`docs/DESIGN.md` 记一两句为什么记在 `cursor`、为什么停掉的要另存。`corral --help`、`corral guide` 各加一行。

## 怎么算做完

- 「来历」里 paddock 的原话逐条做到，「要做的」1–12 条做到。
- 一次调用要轻：20 个 agent、每个 5000 条事件（合成数据），`cursor` 已经读到最新时，`corral history` 不超过 `corral ls` 耗时加 50 毫秒。量一次，数字写进完成记录。
- 验证只做这些：
  - 针对的测试，先写、确认现在失败。用隔离的 `CORRAL_HOME` 和合成程序、合成事件，不开真 agent：状态段的起止和 `event`；`--since` 的边界；停掉以后跑过 `ls` 仍查得到，结束时间对；同名重开得到两条；没有 `exit.json` 时 `ended_estimated` 为 `true`；旧版本号的 `cursor` 会重算；过期的删掉，两天前开始、还没结束的那段留着；`upgrade` 之后仍是一条、段不丢不重；输出和存档里没有提示词和回复。
  - 边角：`history`、`ls`、`stop`、同名 `start` 同时跑，`stop` 仍拿得到退出记录（R51 的测试照旧通过），停掉的那次不丢、不重，`ls` 不列它时 `history` 已经有它；存档目录写不了时，`ls`、`start`、`stop` 照常。
  - `cargo test --all-targets --no-fail-fast`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 各一次。快照测试因 `cursor` 版本号和新字段变化的，确认只有这两处不同再更新。
  觉得不够，在回复里说，不要自己加。

## 不要做

- 不改现有命令的字段、参数、退出码；不改钩子、适配器怎么判断状态；不为补准确度让 pen 去记屏幕状态。
- 不改 paddock、Saddle、pony、技能。
- 不对 `corral ls` 里已有的 agent 做 `stop`、`send`、`keys`、`upgrade`，不 attach 上去打字；不拿用户的 `~/.corral` 做测试。
- 不要按项目名或路径批量杀进程（`pkill -f corral`、`pkill -f ranch` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 不用 Python。
- 碰到要拿主意的事（包括记进 `cursor` 走不通、耗时达不到、要改加锁的次序），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r61` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

2026-12-26，ranch/dev-r61。第一轮停在需要主控决定的地方，分支只保存失败复现，不能合并。

- 做了什么：在 protocol 的隔离环境里加了五条针对性测试，覆盖状态段和进入事件、时间边界、旧缓存重放、过期、退出时间与估算、输出和存档字段、同名重开、存档目录不可用、升级和并发。并发测试让合成 pen 收到 stop 请求，写好退出记录、关监听、放运行锁，在 stop 进入等待循环之前跑 ls、history 和同名 start，等重开成功才让 stop 继续。
- 验证了什么：指定编译目录下前台跑 `cargo test -p corral-core --test protocol history:: -- --nocapture`。改生产代码前，4 条因没有 history 报 usage，另 1 条在断言 stop 输出时失败。ls 已不列旧实例，同名 /bin/cat 启动成功，stop 却报 timeout（pen keeps stopping），拿不到旧实例的退出记录。命令退出码 101，测试和子进程已结束。
- 需要主控决定：R51 审查第 5、8 条提过这个原有窗口。stop.lock 只挡 ls 清理，同名 start 拿到运行锁后仍会删 exit.json，旧 stop 会等新 socket 和运行锁。按第 9 条存下的历史没有退出码、停止步骤等信息，单加 history 和存档无法保证这个时序下 stop 仍拿到记录。建议允许一并改 stop 与同名 start 的交接：重开清理前在已有的 stop.lock 中按 instance 暂存退出记录，stop 等待时只取自己的记录，沿用原锁顺序，不让 start 等 stop，也不把退出细节写入历史。另一种是让重开先等 stop 读完，涉及加锁和启动行为，还需兼容 R51 只有遗留 stop.lock 时仍可重开。若本轮维持原行为，就需明确将这个同名重开窗口另案处理。未自行选方案。
- 没做的事：未改生产代码、设计和契约，未跑性能测量、全套测试、clippy 和 fmt 检查。未操作用户 agent，未改 paddock、合并、推送或部署。
- 踩过的坑：首次编译时测试把 JSON 值和数组切片直接比较，改为比较两个切片后才取得上述有效失败结果。
