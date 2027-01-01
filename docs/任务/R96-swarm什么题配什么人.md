# 任务：加 `ranch swarm guide`，说明什么题配什么人；顺带修三处小毛病（R96）

2027-01-01，ranch/main 交给 ranch/dev-r96（Codex，中档：gpt-6.3-astra / high）。用户当天让主控和 paddock/main 商量是否开工，两边同意。
路由：中 / 交叉审查不要 / 影响面：改行为（路由：常规（置信 0.9）、拿不准（安全和隐私 0.25）、拿不准（看得见 0.03）；只多印一份写死的说明，另改几处命令的小毛病，不碰权限和存的数据）
类型：功能变更
依据：本轮加一个只读命令印说明，顺带修三处小毛病；不写 swarm 技能。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。
依赖：R95
优先：高

## 来历

用户 2027-01-01，在 paddock 那边：「agent的数量以及agent的种类以及第二条的model和effort，主控是否可以先决定，然后有一个默认的（主控经过思考后的结果）」。

主控把题目、名单和一句理由交给 paddock（P5-277 做），用户点 Start 才开。主控配名单时要有一份依据，就是这份说明。

## 先读

- `docs/CONTRACT.md` 的「`ranch swarm`（R86）」一节，`docs/DESIGN.md` §11。
- `crates/swarm/src/lib.rs`、`postman.rs` 的 `mentions` 和 `ask`、`roster.rs` 的 `parse`。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r96`，分支 `r96`（已从 main 建好）。只动 `crates/swarm/`、`crates/ranch/src/main.rs` 的用法说明、`docs/CONTRACT.md`、`docs/DESIGN.md`，以及本文件末尾的完成记录。
- 编译目录：`CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r96`。

## 要做的

### 1. `ranch swarm guide`

把下面「说明正文」一字不改地印到标准输出，退出码 0。只印文字，不是 JSON；不读用户的目录，不联网。正文放成单独一个文件编进程序，以后只改那个文件。用法说明里加上这条命令。

### 2. 查用法不再被当成留言

swarm 的子命令，最后一个参数是 `--help` 或 `-h` 时，只给用法，退出码 2（和现在的 `ask --help` 一样），什么都不做。最要紧的是 `say`：不发出去，不占这次发言。从标准输入读的正文不管。

来历：真开的三场里有两场，codex 和 agy 第一次发言前敲了 `ranch swarm say --help` 查用法，结果「--help」被当成留言发出去，那次发言就没了。

### 3. R95 交叉审查提的两处（`docs/任务/R95-审查.md`）

- 名字后面紧跟 `-` 或 `_` 时也叫得到人：`@codex-请看`、`__@codex__`。`@claude-2-请看` 仍只叫 `claude-2`。
- 两句提示：`--with claude:0` 说「数量必须大于 0」，不提 `count`；追问人手不够时「两家」改成「两名」。

### 4. 文档

写进 `docs/CONTRACT.md`，理由写进 `docs/DESIGN.md` §11。

## 说明正文

````markdown
# swarm：什么题配什么人

给准备建议用户开 swarm 的主控看。

**你只能建议，不能自己开场。** 把题目、名单和一句「为什么这样配」交给用户，用户点头才开。在 paddock 里照 paddock 技能交，用户点 Start 才开。结论不等于用户批准。

依据很少：到 2027-01-01 只有 7 场，都是 3 到 4 家、每种一个、各家默认模型。下面标「没试过」的是判断，用户另有说法就听用户的。

## 先想要不要开

一个 agent 几分钟能答的，不要开。同一道题比过一次：小组 14 分半，一个 agent 4 分半，小组没有更好。

适合开的：

- 有真正的取舍，几种做法各有代价。
- 改法拿不准，想在动手前让别人挑错。
- 各家能去查不同的材料，拿证据来对。

答案能用程序直接算出来、测出来的，不用讨论。

## 配几个、哪几家

| 题 | 名单 | 依据 |
| --- | --- | --- |
| 一般的取舍 | claude、codex、agy 各一个 | 试过 |
| 要翻代码核对、牵涉好几处 | 再加 canter，共四个 | 试过一场，几家都改过主意 |
| 难，做错代价大 | 同上，claude、codex 和组长按下面写模型和强度 | 没试过 |
| 想多几个角度 | 5 到 6 个，加 pi、omp，或同一种换个模型 | 没试过 |

- 先配不同的种类，再考虑同一种开几个。
- 每多一个就多一份额度，组长另算一个。没有说得出的理由，不要超过 4 个。

## 模型和强度

- 默认不写，用各家自己的设置。写了就要说得出理由。
- 难题：claude 和组长写 `opus[1m]`、`xhigh`；codex 只写强度 `xhigh`。写之前先看各家现在的默认，不要配得比默认还低。
- 不要配 `max`、`ultra`、`persistent`，paddock 的开场窗口里选不到。也不要配 `fable` 模型。
- agy、canter 不能选强度。能选的以 `ranch swarm kinds` 为准；agy、pi、omp 的模型名用 `ranch swarm models <种类>` 查，不要凭记忆写。

## 每家几条、多久

- 用默认的 4 条、20 分钟。谈拢了组长会提前收，没用完的不算浪费；真开的三场都在 7 分钟内谈完。
- 不要为了省而改成 2 条：第一条各说各的，第二条多半在答组长，来不及互相反驳。试过一场就是这样。
- 结论出来后还想深挖，请用户追问，比重开一场省，原班人也记得刚才谈了什么。

## 名单的写法

都用默认时写 `claude,codex,agy`。要写模型、强度、几个时用 JSON：

```json
{"members":[
  {"kind":"claude","model":"opus[1m]","effort":"xhigh"},
  {"kind":"codex","effort":"xhigh"},
  {"kind":"agy"},
  {"kind":"canter"}],
 "leader":{"model":"opus[1m]","effort":"xhigh"}}
```
````

## 对 paddock 的影响

兼容新增，现有调用不用动。旧版 ranch 没有 `guide`，退出码 2。插话或追问的整句就是 `--help` 或 `-h` 时会被拒收，别的话不受影响。

## 怎么算做完

- 「要做的」四条都做到，说明正文和上面一字不差。
- 现有测试一个不改，全过。
- 验证只做这些：
  - 新增测试只测三样：`guide` 印出说明、退出码 0；`say --help` 不发出去，接着还能正常发言；`@codex-请看` 叫得到人，`@claude-2-请看` 只叫 `claude-2`。
  - `cargo build -p ranch` 之后 `cargo test --all-targets` 跑一次；`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`git diff --check`。

  觉得不够，在回复里说，不要自己加。

## 不要做

- 不做：swarm 技能，怎么出题、结论怎么接着用、怎么分工干（R87）；按题目自动配名单；改默认的次数和时长；拦下某个模型或强度。
- 不改 `crates/corral`、`crates/pony`、`crates/dispatch`、`crates/fence`、打包、部署、技能和现有测试。
- 测试用假的 `corral` 和隔离的 HOME，不开真实 agent，不碰用户的 agent，不动 `~/.ranch/swarm/` 里已有的场。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事（包括想改说明正文），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r96` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：从任务书原样提取说明到 `crates/swarm/src/guide.md`，编进 `ranch swarm guide`。补了两处用法、CONTRACT 和 DESIGN §11。子命令末尾的 `--help`、`-h` 只查用法，退出码 2，不占发言。修了名字后跟连字符、下划线时的点名和两句提示。paddock 现有调用不用改，整句就是帮助参数的插话或追问会被拒收。
- 验证了什么：先 `cargo build -p ranch`，再跑一次 `cargo test --all-targets`，所有启用的测试通过。swarm 原有 21 项未改，新增 3 项通过，覆盖说明原文和退出码、查用法后第一条仍可正常发出、连字符前的普通名和带编号的名字。`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`git diff --check` 通过。
- 拿主意的地方：沿用顶层 `swarm --help` 的退出码 0，子命令在读 HOME 和标准输入前识别帮助参数。点名按 R95 审查建议保留编号、去掉末尾连字符。没有要主控决定的事。
- 没做的事：没做技能、自动配人或模型限制，没改默认次数和时长。用隔离的 HOME 和假 corral，没开真实 agent，没部署、合并或推送。
- 踩过的坑：没有。

## 主控审查

2027-01-01，ranch/main。可以合并。四条都做到，`guide.md` 和说明正文逐字节一致，只动了允许的文件，现有测试一个没改。完成记录里「拿主意的地方」都同意。

- 测试：主控重跑，723 通过、1 失败、21 忽略。失败的是 `crates/corral/tests/kimi.rs` 的 `prompt_waits_for_the_editor_and_keeps_a_leading_dash`，HANDOFF 里记过的偶发失败，这件活没动那个包；单独重跑 kimi 那组 19 条全过，没有再重跑全套。clippy、fmt 是开发跑的，主控没重跑；`git diff --check` 通过。
- 说明里标「没试过」的几条是判断，以后有了结果再改。

超出预算的验证：无
中途停下来问：0 次
合并后补修：0 处
结果：一次过
