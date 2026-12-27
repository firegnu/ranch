# 任务：omp 新写法改文件，聊天里要有文件名、行数和改动（R77）

2026-12-27，ranch/main 交给 ranch/dev-r77（Codex，中：`gpt-6.3-astra` / high）。
路由：中 / 交叉审查不要 / 影响面：改行为（路由：常规（置信 0.62）、拿不准、拿不准）
类型：Bug 修复
依据：本轮让 `corral transcript` 认得 omp 新版的 `edit`，包括一次改几个文件和部分失败。命令、字段、退出码不变；不接 agy、canter。
提示：依据证据定位并修复导致问题的原因，保持无关行为不变。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

R76 部署后，主控用真的 omp 核对，发现改文件那条只有 `edit` 和状态，`target`、`added`、`removed` 是 `null`，`--item` 的 `changes` 是空的。omp 12-24 升到 19.8.14 后默认换了 `edit` 的写法，R76 只认旧写法。用户说「可以，写 R77 的任务文件给我看吧」，看过本文件后说「可以，派 Codex 开工吧」。

## 先读

- `docs/CONTRACT.md`「corral transcript」；`docs/任务/R76-corral读omp会话.md`「已查清的」。
- `crates/corral/src/agents/omp/transcript.rs`、`agents/transcript/tree.rs`（和 pi 共用，`fn tool` 只从参数的 `path` 取文件）、`agents/transcript.rs`（数改动行）、`agents/codex/transcript.rs` 的 `FileChange`（一次改几个文件怎么分条）；测试 `tests/protocol/omp_transcript.rs`、`pi_transcript.rs`。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r77`，分支 `r77`（已从 main 建好）。只动 `crates/corral` 和 `docs/`。
- 编译目录：命令前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r77`。

## 已查清的（主控 12-27，omp 19.8.14，自己开的测试 agent 实测，加上读源码）

`edit` 的参数只有 `input`（另有说明用的 `i`），没有 `path`：

```
@@:open r77/a.txt
@@:find
2
@@:rep
B
@@:open r77/b.txt
@@:find
3
@@:rep
```

结果 `toolResult.message` 的几种样子：

| 情况 | `isError` | `details` |
|---|---|---|
| 一个文件，成功 | `false` | 顶层有 `path`、`diff`、`op`、`oldText`、`newText`、`editedPaths` |
| 一个文件，几处里有的没成 | `true` | 同上，多一个 `rejected`（原因）；`diff` 是真改了的部分 |
| 一个文件，全没成 | `true` | 只有 `diff:""`、`errorKind`，没有路径 |
| 几个文件，都成功 | `false` | 顶层没有 `path`；`perFileResults` 每个文件一项，各有 `path`、`diff`、`op`、`oldText`、`newText` |
| 几个文件，有的没成 | `true` | 没成的那项带 `rejected`，`diff` 是 `""`；别的文件**已经改了** |

- 源码里还有一种没成的项：`isError:true`、`errorText`、`diff:""`，没实测到。
- `diff` 的格式和旧写法一样（`+行号|内容`）。几个文件时顶层 `diff` 是各文件拼在一起的，分不出是哪个文件，要用各项自己的。
- `path` 是绝对路径，参数里 `@@:open` 后面的是模型写的，常是相对路径。
- 旧写法（参数有 `path`、`old_string`、`new_string`）的会话在本机有五百多次，要照旧认得。
- 新写法不能新建、删除、改名文件；`write` 没变，参数仍是 `path`、`content`。
- omp 还能在设置里换成别的写法（`patch`、`hashline`、`apply_patch` 等），用户没用，没有实测。

## 要做的

- 新写法的 `edit` 给出文件名、`added`、`removed`，`--item` 的 `changes` 给改动片段，和旧写法一样。
- 一次改几个文件，就一个文件一条，和 Codex 一样；每条有自己的 `target`、行数、`changes`。第一条沿用调用在跑时的编号，其余各有编号，编号不能和同一条消息里别的块撞上，再次读取时不变。接着读、往前翻、`--item` 都要对。
- 状态按文件算：带 `rejected` 或 `isError` 的文件是 `failed`，改成了的是 `ok`。没全成但真改了一部分的文件，是 `failed`，照样给行数和改动。
- 全没成、结果里没有路径时，`target` 取参数里 `@@:open` 的路径；取不到就 `null`。在跑时怎么给由你定，不必为它多加代码。
- omp 的规则留在 omp 适配器里，公用的 `tree.rs` 不写哪一家的名字。pi 的结果不变。
- `docs/CONTRACT.md`、`docs/DESIGN.md` 里 omp 那几句跟着改对。

## 怎么算做完

- omp 新写法改文件，聊天里能看到文件名、行数和改动内容；一次改几个文件的也认得。
- 部分失败时，改成了的文件不会显示成没改。
- 旧写法的会话和 pi 的结果不变。
- 命令、字段、退出码不变。
- 验证只做这些：先写会失败的测试再改，用编的会话文件，盖住上表五种情况、旧写法、几个文件时在跑变跑完的编号和接着读、往前翻；`cargo test --all-targets` 跑一次，`cargo clippy --all-targets -- -D warnings`，`cargo fmt --check`。真的 omp 由主控实测。觉得不够，在回复里说，不要自己加。

## 不要做

- 不接 agy、canter；不动送话、钩子和插话；不改 paddock、技能、`HANDOFF.md`。
- 不为没实测的别的写法加代码；它们缺文件名时给 `null` 即可，不能报错。
- 不改公开的命令、字段、退出码。觉得非改不可，停下来问。
- 不写 `~/.omp`、`~/.pi` 下的任何东西。用户的真实会话只能看结构，不把内容写进仓库、测试、完成记录或回复。测试数据自己编。
- 不加新依赖，不用 Python。
- 不安装、不部署、不换 `~/.corral/.runtime/helper`；自动测试不碰真的 `~/.corral`、`~/.omp`。
- 不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral`、`pkill omp` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事，停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r77` 上提交。

## 对 paddock 的影响

兼容：命令和字段不变。omp 一次改几个文件会分成几条，和 Codex 一样；`failed` 的改文件条目可能带行数，表示只改成了一部分。只更新查询命令，不用换 helper，已经开着的 omp 也能用。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：omp 适配器从新版 `edit` 的结果读路径、状态和差异。一次改几个文件就给几条，部分失败也保留实际改动的行数和片段。更新了 CONTRACT 和 DESIGN。命令、字段和退出码没变，paddock 不用改，也不用换 helper。
- 验证：先用隔离目录和合成会话复现单文件路径为 `null`、多文件缺条目，再验证表中五种结果、取不到路径、旧写法、同一消息里两次多文件调用从在跑到完成的编号、逐条续读、往前翻和 `--item`。`cargo test --all-targets` 跑了一次，672 项通过、21 项忽略、0 项失败，含 pi 回归测试。`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 均通过。
- 拿主意的地方：在跑时保留一条，`target` 为 `null`。第一条沿用调用编号，其余条目在块序号后追加文件序号。全失败且结果没有路径时取第一个 `@@:open` 的路径，没改成的文件行数和 `changes` 为 `null`。没有需要主控决定的事。
- 没做的事：真实 omp 留给主控实测。没接其他编辑写法，没改送话、钩子、插话或 pi 适配器，没安装、部署、合并或推送。
- 踩过的坑：最初按文件名筛测试没有匹配到用例，改按测试函数名筛。分条后用 `--after --limit 1` 续读第二页曾返回空列表，原因是游标已指到这批结果的末尾。现在 omp 续读时会回查这批结果，直到上页最后一条。

## 主控审查

- 2026-12-27，ranch/main。看过全部 diff，没有必须改的。omp 的规则在 omp 适配器里，公用的 `tree.rs` 不写哪一家的名字。编号和游标多了可选的文件序号，只有同一次调用的第二个文件起才用。
- 重跑标准测试：672 通过、0 失败、21 忽略；clippy、fmt 通过。
- 真 omp 实测：改一个文件、一次改两个、两个里一个没成、一个文件两处里一处没成、全没成，文件名、行数、状态、改动片段都对。每次最多取 2 条接着读，和往前翻的整段一致，编号不重复。
- 隔离环境里只读比较新旧程序（`67d849c`）对本机真实会话的输出：pi 113 份全部相同；omp 113 份里 111 份相同，另两份是主控的测试会话，变的只有新写法改文件那几条。旧游标都认，没有多余的 `reset`。
- 没试：omp 的其他编辑写法，经 ssh。
- 对 paddock：兼容，按任务文件「对 paddock 的影响」。
结果：一次过
