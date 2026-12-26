# 任务：R60 corral 记下每个 agent 是哪个 agent 开的，在 ls 和 status 里给出

2026-12-26，ranch/main 交给 ranch/dev-r60（Codex，中档：gpt-6.3-astra / high）。
路由：常规 / 交叉审查不要 / 影响面：改行为（路由：常规（置信 0.82）、拿不准、拿不准）
类型：功能变更
依据：本轮只给 corral 加一个只读字段；不改现有字段、命令、参数和启动流程，不改 paddock。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

- 12-26 paddock 主控转来：paddock 要做总览页（P5-216），按主控列出它派出去的每个 agent。现在 `corral ls`、`corral status` 看不出一个 agent 是谁开的，paddock 只能按同仓库加 `task` 标签去猜，没带标签的、跨仓库派的会归错。
- 用户（paddock 主控转述）：「如果需要改corral，我没什么意见的」「通知一下ranch的主控」。
- 字段名、取值由 ranch 主控定，见「要做的」。

## 先读

- `docs/CONTRACT.md`「`corral child-sandbox`（R18）」一节：现在怎么用 `CORRAL_NAME`、`CORRAL_INSTANCE` 认调用者。
- `crates/corral/src/child_sandbox.rs` 的 `inherited`、`current_instance`；`crates/corral/src/cli.rs` 的 `start` 分支和 `status_from_pen`；`crates/corral/src/state.rs` 的 `list`；`crates/corral/src/pen.rs` 里写 `meta.json` 的地方（`sandbox` 字段就是这么存、这么给出的）。

## 在哪里干活

- worktree：`../ranch-worktrees/r60`，分支 `r60`（已从 main 建好）。只动 `crates/corral` 和 `docs/CONTRACT.md`、`docs/DESIGN.md`、本文件。
- 命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r60`。

## 要做的

`corral start` 时记下是哪个 agent 开的，`corral ls` 的每个 agent 和 `corral status` 里多一个字段：

```json
"started_by": {"name": "paddock/main", "instance": "b0c78222058f"}
```

1. 认调用者沿用 R18 的办法：调用环境里的 `CORRAL_NAME`、`CORRAL_INSTANCE`，并且确认这个 agent 此刻还在跑、instance 对得上，才记。
2. 其他情况一律是 `null`：用户自己在 shell 或 paddock 里开的、环境变量缺一个、调用者已经停了或重开过、读不了或确认不了。不报错、不出警告、不影响启动（R18 在确认不了时会拦下启动，这里不拦）。
3. 存进新 agent 的 `meta.json`，开的那一刻记下，之后不变。开它的 agent 停掉、重开、换了 instance，这里仍是当时的名字和 instance；`corral upgrade` 之后也还在。
4. 旧 agent、旧 corral 开的 agent 没有这条记录，给 `null`。`ls` 里 `starting`、`incompatible` 的行也给 `null`。
5. `start` 的输出不加这个字段。
6. `docs/CONTRACT.md` 加一节写清楚字段、取值和对 paddock 的影响：兼容新增，paddock 在自己的任务里接；拿 `name` 加 `instance` 去和 `ls` 对，两样都对上就是开它的那个还在跑，名字在、instance 不同就是重开过，名字不在就是停了。`docs/DESIGN.md` 补一两句为什么存在 `meta.json`、为什么认不出不拦启动。

## 怎么算做完

- paddock 转来的原话：「`corral start` 时记下是哪个 agent 开的（名字和 instance），在 `corral ls` 和 `corral status` 里只读给出。用户自己在 shell 或 paddock 里开的、认不出调用者的，给空值，不报错，也不影响启动。只加字段，不改现有的。」
- 上面「要做的」1–6 条做到。
- 验证只做这些：
  - 针对的测试，先写、确认现在失败：在跑的 agent 开的，`ls` 和 `status` 都给出它的名字和 instance，它停掉以后仍不变；没有环境变量、instance 对不上、调用者的 `meta.json` 坏了，都是 `null` 且启动成功。用隔离的 `CORRAL_HOME` 和合成程序，不开真 agent。
  - `cargo test --all-targets --no-fail-fast`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 各一次。
  觉得不够，在回复里说，不要自己加。

## 不要做

- 不改现有字段、命令、参数、退出码，不改 R18 继承墙的行为。
- 不改 paddock、Saddle，不改 pony、技能。
- 不对 `corral ls` 里已有的 agent 做 `stop`、`send`、`keys`、`upgrade`，不 attach 上去打字。
- 不要按项目名或路径批量杀进程（`pkill -f corral`、`pkill -f ranch` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 不用 Python。
- 碰到要拿主意的事（包括发现存 `meta.json` 走不通、必须改现有字段），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r60` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：`start` 复用 R18 的环境变量、运行锁和实例核对，把确认的名字和 instance 或 `null` 写进新 agent 的 `meta.json`。只在 `ls` 和 `status` 公开 `started_by`，旧记录、`starting` 和 `incompatible` 行给 `null`。已补 CONTRACT、DESIGN，paddock 在自己的任务里接这个兼容新增字段。
- 验证了什么：隔离 HOME、CORRAL_HOME，用 `/bin/cat` 跑两个针对测试，先确认因缺字段失败，改后通过。覆盖调用者运行中和停止后两处查询结果不变，以及无环境变量、instance 不同、调用者元数据损坏时无警告启动并返回 `null`。`cargo test --all-targets --no-fail-fast` 通过 581 项、忽略 19 项、失败 0 项，`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 均通过，各跑一次。
- 拿主意的地方：查询时核对被查 agent 的元数据与状态回复是否属于同一次运行，避免同名重开时串用记录。现有升级流程整份复制元数据，无需改动。没有需要主控决定的事。
- 没做的事：没改 `start` 输出、R18 继承规则、前端、pony 或技能。没开真实 agent，没合并、推送或部署。
- 踩过的坑：没有。

## 主控审查

- diff 只动 `crates/corral` 和三份文档；没改现有字段、命令、退出码、`start` 的输出，也没改 R18 继承墙的行为（`inherited` 只是把读环境变量那几行抽成共用的 `caller`）。「要做的」1–6 条都做到。`protocol.rs` 一处断言多了 `started_by:null`，是新字段带来的，不是放宽。
- 取舍「查询时核对 `meta.json` 的 instance，避免同名重开时串用记录」同意。
- `corral upgrade` 之后仍在：看代码确认升级是整份复制元数据，没有专门的测试。
- 主控重跑 `cargo test --all-targets --no-fail-fast` 的全部测试：581 通过、0 失败、19 忽略，与完成记录一致。
- 对 paddock：兼容新增，paddock 在自己的任务里接；经 `paddock ctl` 代开的会是 `null`，已告诉 paddock 主控。
- 结果：一次过
