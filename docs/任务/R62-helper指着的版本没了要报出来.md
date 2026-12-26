# 任务：共用 helper 指着的版本没了时，部署和 `corral start` 都能发现并换好（R62）

2026-12-26，ranch/main 交给 ranch/dev-r62（Codex，高：gpt-6.3-astra / xhigh）。
路由：高 / 交叉审查不要 / 影响面：改行为（路由：重（置信 0.85）、拿不准、拿不准）
类型：功能变更
依据：本轮让部署和 `corral start` 发现断掉的 helper 并换好；没断的 helper 照旧不动。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

- 所有 agent 的钩子都经共用链接 `~/.corral/.runtime/helper` 运行，它指向某一版 `corral`。12-26 13:27 旧版本目录被删（谁删的没查到），helper 指的 `0f7cd08` 没了，在跑的 agent 都报不了状态，钩子报 `helper: No such file or directory`。主控用 `corral upgrade` 一个测试 agent 换到新版就好了，agent 不用重开。
- 用户 12-26 看过两条建议：部署时发现断了就顺手换到新版，写进计划，照常等确认，没断的不动；`corral start` 碰到断掉的也换掉，并提示一句。原话：「都按你的建议来，写任务书给我看」。

## 现状（主控查过）

- `ranch deploy` 不切 helper，只在「不做的」里提醒一句；「和这一版不同」和「无法读取」写在一起，断了也看不出来（`crates/ranch/src/deploy.rs` 的 `plan`）。
- `corral start` 起 agent 时调用 `hooks::helper(…, false)`：链接已存在就不管它指着什么。`corral upgrade` 传 `true`，才原子替换（`crates/corral/src/hooks.rs`）。
- `corral start` 的 JSON 输出已有 `warnings` 数组，用来放「能启动，但有件事要知道」的提示。

## 先读

- `docs/DESIGN.md` 里 R41b 部署那条、「`CORRAL_HELPER` 由 pen 给 agy 设」那条。
- `docs/CONTRACT.md` 里「R24 部署边界」那条，和 `warnings` 相关的说明。
- `crates/ranch/src/deploy.rs` 的 `plan`、`preview`、`apply`、`verify`；`crates/corral/src/hooks.rs` 的 `helper`；`crates/corral/src/agents/mod.rs` 的 `argv`、`helper`；`crates/corral/src/pen.rs` 的 `worker`。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r62`，分支 `r62`（已从 main 建好）。只动 `crates/ranch`、`crates/corral` 和 `docs/`。
- 编译和测试前加 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r62`。

## 要做的

「断了」指：helper 链接在，但它指的程序不存在或不能执行。指着别的版本、程序还在的，不算断。

**`ranch deploy`**

1. helper 断了时，计划的「要做的」里单独列一步，写明它现在指哪里、程序已经不在、在跑的 agent 因此报不了状态、会换到这一版。和别的步骤一样等用户确认；`--dry-run` 只显示，不改。
2. 确认后原子替换成这一版的 `corral`，记进 `deploys.jsonl` 的步骤，最后的核对也查它。执行到这一步时发现它已经好了（例如被 `corral start` 换过），就不动，算完成。
3. 四个链接已经是这一版、只有 helper 断了时，也要能靠重跑同一条部署命令换好，不能说「没有要做的」。
4. 目标版本没有 `corral` 时不换，只写明断了。
5. helper 没断的照旧不动；提醒里把「和这一版不同」和「读不了」分开写。没装过 helper 的照旧写「未安装」，不新建。

**`corral start`**

6. 碰到断掉的 helper，原子换成正在跑的这份 `corral`，agent 照常启动，并在输出的 `warnings` 里加一句：原来指哪里、已经不在、换到了哪里。
7. 没断的 helper 一律不动，哪怕是旧版；也不多出提示。helper 不存在时照旧新建，不提示。

**文档**

8. 先改 `docs/DESIGN.md` 里「不切共用 helper（只提醒）」「不替用户切共享 helper」两处，写明断了时例外；`docs/CONTRACT.md` 写 `corral start` 的新行为和提示，并写明对 paddock 的影响（预计不用动）。

## 怎么算做完

- helper 断了时，`ranch deploy` 的计划里看得到，确认后换到新版；没断的不动。
- helper 断了时，`corral start` 把它换好并提示一句；没断的不动。
- 换好以后，断之前就在跑的 agent 不用重开，它的钩子又能记事件。
- 验证只做这些：给部署和 `corral start` 各写针对的测试（先确认它们在改之前失败），含上面第 3、5、7 条；最后 `cargo test --all-targets --no-fail-fast`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 各跑一次。觉得不够，在回复里说，不要自己加。

## 不要做

- 不加定时检查，不让 `ls`、`status` 等别的命令去换 helper；不查、不防版本目录被删。
- 不改钩子本身、事件格式和 `corral upgrade` 的行为。
- 测试只用隔离的 HOME、CORRAL_HOME 和合成程序（如 `/bin/cat`）；不碰用户的 `~/.corral`、`~/.local`，不跑真的部署。不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不用 Python。不改 paddock、Saddle 等别的仓库，不改 `HANDOFF.md`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事，停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r62` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：先改 DESIGN 和 CONTRACT。`ranch deploy` 把断链修复单列进计划，确认后复查、原子替换，写入 `deploys.jsonl` 并核对。即使四个链接已是目标版本也能修。可执行的旧版保留，比较时分开提示版本不同和无法读取。`corral start` 只在修复断链时往原有 `warnings` 追加原目标、原因和新目标，首次创建不提示。paddock 不用动。
- 验证了什么：隔离 HOME、CORRAL_HOME，用合成程序先跑新增的 4 条部署测试和 2 条启动测试，改前都因目标问题失败，改后都通过。覆盖同版重跑、预览和未确认不写、执行时已恢复、目标版本缺 corral、未安装、可用旧版、无法读取和不可执行。断链修复后执行原先交给合成 agent 的钩子，`status` 在同一实例读到 `SessionStart`。三项全量检查各跑一次，`cargo test --all-targets --no-fail-fast` 593 通过、0 失败、20 跳过，`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 均通过。命令均在前台跑完。
- 拿主意的地方：沿用 R41 对目标版本缺 corral 的拒绝规则，断链时在拒绝信息里说明原目标和影响。两个入口都按普通文件和当前用户的执行权限判断，修复前在同一个 `.runtime` 目录锁下复查，避免相互覆盖。没有需要主控决定的事。
- 没做的事：没动钩子、事件格式或 `corral upgrade` 的行为，没加定时检查，没追查版本目录被删的原因。没碰真实 agent 或用户安装，没实际部署、合并或推送。
- 踩过的坑：没有。

## 主控审查

- 「要做的」1–8 条都做到；没断的 helper 两边都不动，`corral upgrade`、钩子、事件格式没改。
- 取舍同意：目标版本没有 corral 时照旧整个拒绝部署，只是把断链一并写进错误里（原来就拒绝，任务书第 4 条写成「不换、只写明」不够准）；两个入口用同一把目录锁复查。
- 主控重跑全部测试（corral 和其余的包同时跑）：592 通过、1 失败、20 跳过，fmt 通过。失败的是 `tests/kimi.rs` 的 `stop_waits_for_the_kimi_command_tree_and_leaves_unrelated_processes_alive`，读到了还没写内容的 `command.pid`，和 R62 无关，单独跑 3 次都过；开发那次全量 593 通过、0 失败。
- 对 paddock：不用动。
- 结果：一次过
