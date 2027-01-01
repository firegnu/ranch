# 任务：swarm 开场名单能定种类、模型、强度、几个，pi 和 omp 能参加（R95）

2027-01-01，ranch/main 交给 ranch/dev-r95（Codex，碰要害：gpt-6.3-astra / xhigh）；交叉审查交 Claude Code（opus[1m] / xhigh）。用户当天同意开工。
路由：碰要害 / 交叉审查要 / 影响面：碰要害（路由：常规（置信 0.46）、要、碰要害）
类型：功能变更
依据：本轮做开场名单和两个列种类、列模型的只读命令，接进 pi、omp，顺带修追问的两处小毛病；没有界面，不分组。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。
依赖：R91
优先：高

## 来历

现在一场 2 到 4 家、每家一个，都用各家默认的模型。用户原话（2027-01-01，在 paddock 那边）：

- 「现在每场的agent每种只能有一个。你觉的合适吗？还是说每种agent的数量是可以定义的？」
- 「现在能选数量，但是model和effort呢？」
- 「omp，pi现在是否可以派进去？」
- 看过下面的格式和两处小毛病以后：「都同意，转给 ranch」

界面由 paddock 在 P5-275 里做。

## 先读

- `docs/CONTRACT.md` 的「`ranch swarm`（R86）」一节、`docs/DESIGN.md` §11。
- `crates/swarm/src/` 四个文件，测试在 `crates/swarm/tests/`。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r95`，分支 `r95`（已从 main 建好）。只动 `crates/swarm/`、`crates/ranch/src/main.rs` 的用法说明、`docs/CONTRACT.md`、`docs/DESIGN.md`，以及本文件末尾的完成记录。
- 编译目录：`CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r95`。

## 命令和输出

### 名单

种类：`claude`、`codex`、`agy`、`canter`、`pi`、`omp`。参加的一共 2 到 10 个，组长另算。

短写法：`--with claude:2,codex`。不写数量就是 1；同一个名字写两遍照旧报错；都用默认的模型和强度。

完整写法：`--roster <文件>`，`-` 是从标准输入读，和 `--with` 二选一，必须有一个。

```json
{"members":[
  {"kind":"claude","model":"opus[1m]","effort":"high","count":2},
  {"kind":"claude","model":"sonnet"},
  {"kind":"codex"}],
 "leader":{"model":"opus[1m]","effort":"high"}}
```

- 同一种能有几行。`model`、`effort` 不写就不给那一家带参数；`count` 不写是 1；`leader` 整个可以不写，种类固定 Claude Code。
- 名字按种类从上往下编号：上面是 `claude`、`claude-2`、`claude-3`、`codex`。corral 里是 `swarm/<场>/claude-2`。留言的 `from`、`show`、`ls` 都用这个名字。
- 不认识的字段或种类、这一家不能选的强度、数量是 0、总人数不在范围里：退出码 2，写明哪里不对，一个 agent 都不开。
- 模型名不查，照原样交给那一家。

### `ranch swarm kinds`

```json
{"ok":true,"min":2,"max":10,"kinds":[
 {"kind":"claude","efforts":["low","medium","high","xhigh","max"],"model_list":false}]}
```

六种都列。`efforts` 是 `null` 表示不能选。`min`、`max` 和开场时查人数用的是同一处。

### `ranch swarm models <种类>`

`{"ok":true,"models":[{"id":"deepseek/deepseek-flash","efforts":["low","high","max"]}]}`

- `id` 是能直接写进名单 `model` 的写法。`efforts`：这个模型能选的；`[]` 是它不能选；`null` 是不知道，照 `kinds` 给的选。
- 只有 `model_list` 是 `true` 的能问，别的退出码 2。最多等 15 秒；那一家没装、没登录、超时，退出码 1，写明原因。

### 各家

| 种类 | 启动命令 | 模型 | 强度 | `model_list` |
| --- | --- | --- | --- | --- |
| claude | 照现在 | `--model` | `--effort`：low medium high xhigh max | false |
| codex | 照现在 | `-m` | `-c model_reasoning_effort="…"`：low medium high xhigh max ultra persistent | false |
| agy | 照现在 | `--model` | 先不能选，`efforts` 给 `null`（模型名里已带强度，和 `--effort` 一起写听谁的还没试清楚；用户 2027-01-01 定） | true，`agy models`，`efforts` 给 `null` |
| canter | 照现在 | `--model` | 不能选 | false |
| pi | `pi` | `--model` | `--thinking`：off minimal low medium high xhigh max | true，`pi --list-models`，`id` 是「provider/model」，thinking 是 no 的给 `[]`，yes 的给 `null` |
| omp | `omp --approval-mode yolo` | `--model` | `--thinking`：off minimal low medium high xhigh max persistent auto | true，`omp models --json`，`id` 用 `selector`，`thinking` 是 `null` 的给 `[]` |

### `show` 的成员

加 `kind`、`model`、`effort`，组长也有。后两项是开场时写的，没写是 `null`。旧版开的场：`kind` 照名字和角色给，另两项是 `null`。

## 要做的

- 上面的格式。以后加一种 agent，只改 `crates/swarm` 里的一处。
- `@` 认整个名字：写 `@claude-2` 只叫它，写 `@claude` 不会因为别人叫 `claude-2` 而叫错。后面直接跟中文、标点的照样认得出。
- 「每 3 条叫一次组长」和「连着 3 次没人说就收场」都改成「开场人数的一半，向上取整，至少 3」。追问也一样。过目 4 分钟、讨论时一次只叫一家不改。
- R91 审查提的两处一起修：
  - 通知开场的 agent：第 1 轮用回原句「swarm X 已结束，请用 …」；追问谈成写「第 N 轮追问已结束」，没谈成再写明「这次没谈成，结论仍是上一份」。谈没谈成看那一轮自己的结果，不看当前轮。
  - `ask` 的问题以 `--` 开头，或只给了一个参数而它就是现有的场号：报用法，退出码 2，不开始追问。
- 写进 `docs/CONTRACT.md`，理由写进 `docs/DESIGN.md` §11。

## 对 paddock 的影响

兼容新增，现有调用不用动：`--with claude,codex` 开出来的和现在一样。`show` 的成员只多三个字段。旧版 ranch 没有 `kinds`，退出码 2，paddock 据此退回现在的四家。

## 怎么算做完

- 上面「命令和输出」「要做的」都做到。
- 现有测试一个不改，全过。
- 验证只做这些：
  - 新增测试只挑最容易错的五种：
    1. 名单有两行 claude、带组长：编号、各家启动参数、`show` 都对，没写的不带参数；
    2. 名单写错（不认识的字段、canter 写了强度、一共 11 个）：退出码 2，一个 agent 都没开；
    3. `@claude-2` 和 `@claude` 各叫对人；
    4. 10 个人时，连着 3 次没人说不收场、每 5 条叫一次组长；
    5. `ask` 用错不开始；追问没谈成的通知写明了。
  - 真跑一次 `ranch swarm models agy`、`pi`、`omp`，看输出对不对。只列模型，不开 agent。
  - `cargo build -p ranch` 之后 `cargo test --all-targets` 跑一次；`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`git diff --check`。

  觉得不够，在回复里说，不要自己加。
- 部署以后，主控在用户在场时用真的 pi、omp 各开一场，看能留言、能被叫、能收场。这一步你不用做。

## 不要做

- 不做：换组长的种类或不要组长、存常用搭配、超过 10 个、分组、给 agy 选强度、「什么题配什么人」的说明、改默认的次数和时长、替用户挑模型或拦下某个模型。
- 不改 `crates/corral`、`crates/pony`、`crates/dispatch`、`crates/fence`、打包、部署、技能和现有测试。不读派活表。
- 测试用假的 `corral` 和隔离的 HOME，不开真实 agent，不碰用户的 agent，不动 `~/.ranch/swarm/` 里已有的场。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事（包括想改「命令和输出」里的任何一处），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r95` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

2027-01-01，ranch/dev-r95 在 `r95` 完成。

- **做了什么**　开场支持 `--with 种类:数量` 和文件或标准输入的 `--roster`，先校验整份名单，再按顺序开 2 到 10 名参加者和 Claude Code 组长。六种都能参加，新增 `kinds`、`models`，补了成员的种类、模型和强度。点名按完整名字匹配，协调和连续沉默的间隔按开场人数算。修了 `ask` 误开追问和结束通知。用法、CONTRACT 和 DESIGN §11 已更新，paddock 现有调用不用改。
- **验证了什么**　隔离 HOME 和 CORRAL_HOME，用假 corral 追加指定的五个测试，旧程序上五个都失败，改完全部通过。原有 16 个 swarm 测试未改。`cargo build -p ranch` 后跑了一次 `cargo test --all-targets`，721 个通过，0 个失败，21 个按原设置忽略。`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`git diff --check` 通过。实现时看了 agy、omp 原始列表的格式。本分支的 `ranch swarm models` 对 agy、pi、omp 各跑一次，分别列出 23、102、183 个模型，核对了 ID 和强度。
- **拿主意的地方**　各家参数和模型列表解析集中在 `roster.rs`。前台先把 `--roster -` 的输入读到匿名临时文件再交给邮差，避免邮差占着终端或管道。种类从成员编号和组长身份得出，旧场不用迁移。没有需要主控决定的事。
- **没做的事**　没开真实 agent，没改 paddock，没部署、合并或推送。pi 和 omp 真开场由主控部署后在用户在场时验证。
- **踩过的坑**　十人场测试起初靠 `thinking` 判断叫到了谁，刚交完留言时状态还没刷新，会把上一位误当成下一位。改看假 corral 的实际送信记录。

## 主控审查

2027-01-01，ranch/main。可以合并。只动了允许的目录，现有测试一个没改，命令和输出格式跟任务书一致。完成记录里「拿主意的地方」都同意。

- 测试：主控重跑，720 通过、1 失败、21 忽略。失败的是 `crates/corral/tests/kimi.rs` 的 `prompt_waits_for_the_editor_and_keeps_a_leading_dash`，HANDOFF 里记过的偶发失败，这件活没动那个包；单独重跑 kimi 那组 19 条全过，没有再重跑全套。clippy、fmt、`git diff --check` 通过。
- 交叉审查（`R95-审查.md`）：可以合并，必须改 0、建议改 1、可以不改 1。建议改的是名字后面紧跟 `-` 或 `_` 时叫不到人（`@codex-请看`），比原来差、估计少见，留言不丢；可以不改的是两句提示的用词。都没改，要不要做由用户定。
- 没验的：真的 pi、omp 还没开过场，部署后用户在场时做。

超出预算的验证：无
中途停下来问：0 次
合并后补修：0 处
结果：一次过
