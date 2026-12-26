# 任务：派活技能里写明，开 agent 时都带 `--label task=<编号>`（R67）

2026-12-26，ranch/main 交给 ranch/dev-r67（canter，低：canter 服务端配置的模型；用户点名）。
路由：低 / 交叉审查不要 / 影响面：看得见（路由：轻（置信 0.94）、不要、看得见）
类型：样式／文案调整
依据：本轮只改派活技能的说明文字，让所有项目的主控派活时都带任务编号；不改程序，不改 paddock。
提示：沿用现有视觉和用语约定，聚焦指定的呈现结果。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

- 用户 12-26 看 paddock 总览页：「为什么ranch是一条直线，但是paddock我能看到之前派出去的agent？」
- 原因：总览页只给带 `task` 标签的、已经关掉的 agent 画支线。paddock 自己的规矩里写了要带，别的仓库没写。ranch 的 `AGENTS.md` 刚补上。
- 用户：「只有你这个repo才起作用？其他的repo呢？」所以改到各项目共用的 `corral-dispatch` 技能里。

## 先读

- `crates/dispatch/resources/corral-dispatch/SKILL.md` 第 4 节「派出去」、第 5 节讲升档的那段、第 6 节「交叉审查」第一条。
- `crates/dispatch/resources/corral-dispatch/项目AGENTS模板.md` 第 3 节「其他准备」。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r67`，分支 `r67`（已从 main 建好）。只动上面那两个文件和本文件。

## 要做的

1. `SKILL.md` 第 4 节：
   - `corral start` 的示例和派给 amp 的那条命令，都加上 `--label task=<编号>`。
   - 讲 `--label` 的那一条补上：除了读表返回的 `labels`，每次都另加一个 `--label task=<编号>`，前端的看板和总览页靠它把 agent 和任务对上，不带的关掉以后不画。编号照抄任务文件名开头那段（`P5-29a-看板.md` 是 `P5-29a`，`R67-….md` 是 `R67`），大小写和后缀都不改；写错了看板会对不上。文件名没有编号的，用一个短名字。
   - 「空数组就不带」「标签为空」「不带 `--label`」这几处，改成只说读表的标签；`task` 标签各家都带，包括 pi、omp、amp、agy、Kimi、canter。
2. 第 5 节升档换新 agent、第 6 节交叉审查：写明也带同一个 `task` 编号。
3. `项目AGENTS模板.md`「开主控」那条命令加上 `--label role=controller`，补半句：不带的话，paddock 认不出它是主控，派出去的 agent 归不到它名下。
4. 用词和原文一致，能用一句说清的不写两句；不在多处重复同一条规矩。

## 怎么算做完

- 照技能派活的主控，不管哪个项目、派给哪家，开发的和交叉审查的 agent 都会带 `task=<编号>`。
- 两个文件里没有和这条矛盾的说法。
- 验证只做这些：`git diff --check`；`grep -n -- '--label' crates/dispatch/resources/corral-dispatch/*.md`，逐处核对。觉得不够，在回复里说，不要自己加。

## 不要做

- 不改 Rust 代码、`dispatch.toml`、corral 技能、`README.md`；不改别的仓库；不改 `HANDOFF.md`。
- 不安装技能，不动 `~/.claude/skills`、`~/.agents/skills`、`~/.gemini`。
- 不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事，停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r67` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：`SKILL.md` 第 4 节的 `corral start` 示例和 amp 命令加上 `--label task=<编号>`；`--label` 那一条补上每次另加 `task=<编号>` 的规则、编号取法和不带的影响；把「空数组就不带」「标签为空」「不带 `--label`」改成只说读表的标签，并写明 `task` 标签各家都带。第 5 节升档、第 6 节交叉审查写明带同一个 `task` 编号。`项目AGENTS模板.md`「开主控」命令加 `--label role=controller`，补了不带的影响。
- 验证了什么：`git diff --check` 通过；用 `grep -n -- '--label'` 逐处核对了两个文件，没有和 `task` 标签矛盾的说法。
- 拿主意的地方：第 4 节里 agy、Kimi、canter 只说「读表的标签」，`task` 标签统一由 `--label` 那一条和开头的通用规则管，没有在每家各重复一遍。
- 没做的事：没改 Rust 代码、`dispatch.toml`、其他文档，没装技能，没合并、没推送。
- 踩过的坑：没有。

## 主控审查

- 2026-12-26，ranch/main。看了全部 diff：只动了两个技能文件和本文件；第 4 节两条命令、标签说明、升档、交叉审查、开主控的命令都照要求改了，没有和 `task` 标签矛盾的说法。`git diff --check` 通过。
- 同意对方的取舍：各家不分别重复，统一由 `--label` 那一条管。
- 对 paddock：技能内容的兼容补充，不用动。
- 结果：一次过
