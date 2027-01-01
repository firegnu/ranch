# 任务：swarm 分工写代码：拆好的活几家同时写，收到一个分支上（R92）

2027-01-01，ranch/main 交给 ranch/dev-r92（Codex，碰要害：gpt-6.3-astra / xhigh）；交叉审查交 Claude Code（opus[1m] / xhigh）。用户当天看过，同意开工（由 paddock/main 转来）。
路由：碰要害 / 交叉审查要 / 影响面：碰要害（路由：重（置信 1.00）、要、碰要害）
类型：功能变更
依据：本轮给 swarm 加第二种用法「分工写」；现有的讨论一点不动。主控技能的文字另在 R92b。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。
依赖：R97b

## 用户原话和定下的

- 12-31：「不但所谓的内鬼局，狼人杀之类的这种能玩，而且主业写代码，做架构也可以吧？」「这几个任务做完之后要能对齐现在swarm的主流。」
- 12-31：「我不想swarm和现在的审查流程捆绑的太紧，这样swarm甚至可以脱离paddock。」
- 12-31：「如果是蜂群，是不是不需要通知所有的蜜蜂」
- 2027-01-01（在 paddock 那边）：两种 swarm「一个是头脑风暴，一个是并行实现」。「我觉得还是要主控来决定这个任务是否使用swarm，但是我可以改变」「要明确任务才能开」。
- 2027-01-01 同意的两条：拆法由主控写任务时就写好，用户只在放开执行前审一次，组长开工时照当时的代码核一遍，小出入自己调，拆错了停下报主控；用户放开执行就算同意，主控直接开场。
- 2027-01-01 沙箱：「沙箱的话，先不套吧，不然各种权限问题会不停的冒出来。你觉得呢？」第一版不套，六种 agent 都能参加。

## 先读

- `docs/CONTRACT.md` 的「`ranch swarm`（R86）」一节、`docs/DESIGN.md` §11。
- `crates/swarm/src/` 全部，测试在 `crates/swarm/tests/`。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r92`，分支 `r92`（已从 main 建好）。只动 `crates/swarm/`（`guide.md` 除外，归 R92b）、`crates/ranch/src/main.rs` 的用法说明、`docs/CONTRACT.md`、`docs/DESIGN.md`，以及本文件末尾的完成记录。
- 编译目录：`CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r92`。

## 要做的

### 1. 开场

`ranch swarm build <拆法.json 或 -> --task-file <任务文件> [--task <编号>] [--cwd <结果 worktree>]`

- **结果 worktree 由主控先建好**，和现在派活一样：一个 worktree、一个分支。`--cwd` 指它，默认当前目录。各份写完都收进它的分支。它得干净、在一个分支上、没有别的分工场在用；指到主仓库自己的工作区就拒收。main 和主仓库工作区全程不碰。
- **必须有任务文件**，空的不收。开场时存一份副本给大家看，之后改原文件不影响这一场。标题取它第一行，去掉开头的 `#`。
- 开好组长就返回 `show` 的整个对象，后面在后台跑。拆法有错，一个 agent 都不开。
- `ranch swarm build --check <拆法.json 或 ->`：只检查拆法，不开 agent。
- 用法说明里写明：讨论要用户点名才开；分工写是用户放开执行了选 swarm 的任务，主控就可以开。

拆法：

```json
{"minutes":60,
 "leader":{"model":"opus[1m]","effort":"high"},
 "parts":[
  {"title":"每个 agent 各存各的网页","detail":"怎样算完、和别份怎么对接",
   "kind":"claude","model":"opus[1m]","effort":"high","files":["app/src/browser.rs"],"after":[]},
  {"title":"切换 agent 时换过去","kind":"codex","effort":"high",
   "files":["app/src/browser_view.rs","app/src/sidebar.rs"],"after":[1]}]}
```

- 2 到 10 份，一份一个 agent，按顺序编号，从 1 起。组长另算，种类固定 Claude Code。
- `title`、`kind`、`files` 必填。`model`、`effort` 不写就是那一家的默认，规矩同现在的名单。`after` 不写就是马上开工。`minutes` 不写是 60。
- `files` 写相对仓库的路径，可以是还没有的新文件；以 `/` 结尾表示整个目录。不支持通配符。
- 两份的文件有重叠、又不分先后（隔着几份也算有先后），拒收；`after` 绕成圈、写了没有的编号，也拒收。写明是哪几份、哪个文件。

### 2. 过程

1. **组长先核拆法**：对照任务和当时的代码。对得上就开工；小出入自己改某一份的文件范围；拆错了停下报主控，这时还没有人动手。
2. **各写各的**：每份在自己的 worktree、自己的分支里写。没有要等的同时开；要等的，等前面几份都收进来，再从那时的结果分支开出来，那时才开它的 agent，之前不耗额度。
3. **交活**：写的人提交好，再交一段说明：做了什么、验证了什么、没做什么。程序当场检查：还有没提交的改动、没有新提交、改了范围以外的文件，都不收，写明是哪些文件，不算退回。
4. **组长看**：一次看一份，看完收下或退回。收下由程序合进结果分支；撞了就撤掉这次合并，自动退给写的那个改。
   收下之前再查一遍改了哪些文件，交活以后又改到范围外的同样不收。
5. **都收齐**：组长在结果 worktree 里照任务文件跑一遍检查。哪份不对还能退回那一份；没问题就交结论。组长自己不写代码。

- **同一份最多退回 2 次**，组长退的和撞了退的一起算。第三次还不行，这份记成 `failed`，马上通知主控；等它的几份不再开，别的照常写完收好。
- 收齐以前有份没成，组长照样对收进来的部分跑检查、写结论，程序在结论第一行写明哪几份没收进来。
- 某个 agent 出错停下：记成 `stuck`，写明原因，用户去它窗口处理好能接着写。退出了才算 `failed`。

### 3. 说话和叫人

- 留言板接着用：`ranch swarm say`，每条最多 300 字，写的时候随时能说，不限次数。
- 只叫醒有关的：`@` 到谁才送给谁，只送那几条；没 `@` 的留在板上自己去看。写到一半又能插话的（`corral status` 的 `supports.steer`）直接插进去，其余等它停下再送。送不进去照现在的规矩再试，不强送。
- 停下一分钟还没交，提醒一次；再停下还没交，记成 `stuck`，叫组长。它 `@` 了别人还没等到回话的，先不催，最多等 10 分钟。
- 文件不够用：写的人 `@组长`，组长改它的范围。会和同时在写的人重叠的，程序不收。
- 组长拿不准、要主控或用户拿主意的：沿用 `consult`、`questions`、`answer`，问的是开场的人。整场最多 3 个。等回答时别的份照常写，没有 5 分钟的期限，`expires_at` 是 `null`。

agent 用的命令：

| 命令 | 谁用 |
|---|---|
| `ranch swarm say '<话>'` | 都能用 |
| `ranch swarm done -`（说明从标准输入读） | 写的人交活 |
| `ranch swarm ready` | 组长：拆法没问题，开工 |
| `ranch swarm files <份> <路径…>` | 组长：改某一份的文件范围 |
| `ranch swarm take <份>`、`back <份> '<哪里不对>'` | 组长：收下、退回 |
| `ranch swarm consult '<问题>'`、`halt '<原因>'` | 组长：往上问、整场停下报主控 |
| `ranch swarm conclude` | 组长：交结论 |

结论最多 3000 字，按顺序写四节：`## 做成了什么`、`## 怎么验证的`、`## 没做的和拿主意的`、`## 各份`。

### 4. 停、到点、邮差没了、解散

- 用户和开场的人能插话 `tell`（不写 `@` 就给组长；`<场>/2` 直接给第 2 份）、停一份 `stop <场>/2`、停整场 `stop`。停了一份，等它的几份也不再开。开工后人和拆法不能改。
- 停一份、停整场、到点、`halt`：还在写的 agent 关掉。已经写的都留着：收进来的在结果分支，没收的留在它自己的分支和 worktree 里，没提交的改动也不动。到点就停，不再加时。
- 邮差中途没了：照现在显示 `lost`，写的东西同样留着，`show` 里照样查得到每份在哪。第一版不能接着跑，只能 `stop`、`close`。正合到一半的，`stop` 时撤掉，结果分支停在上一次收好的地方。
- `close`：关掉本场的 agent；已经收进结果分支、又没有剩余改动的那几份，worktree 和分支一起删掉。没收的一律留着，在返回里列出来。不用 `--force`。结果 worktree 和结果分支不碰。
- 结束时通知开场的人一次，写明收进了几份、哪几份没成。

### 5. 不套沙箱，用什么补

- 每份只在自己的 worktree 里写，提示里写明只动哪些文件；交活和收下时程序核对改了哪些文件（第 2 节）。
- 开场时记下主仓库工作区的样子（在哪个提交、哪些文件有没提交的改动），结束时再看一次。多出来的改动列进 `repo_changes`，通知开场的人时也说一句；只报，不清理、不拦。用户或主控自己在这段时间改的也会列出来，所以只写「多出改动」，不说是谁改的。
- 照实写进 `docs/CONTRACT.md`：这些都是事后才发现，拦不住；改到仓库外面的，查不出来。

### 6. 给写的人和组长的提示里要有

- 你是谁、哪一份、管哪些文件，任务文件副本在哪，别份各管什么、谁等你。
- 照仓库的 AGENTS.md 写，但你是被委派的：不再往下派，不合 main、不推送，不按名字批量杀进程，不动自己 worktree 以外的东西。编译目录各用各的，照仓库的规矩用自己的分支名。
- 写的人只跑和自己这份有关的检查；全套由组长在最后跑一次。

## 输出

`kinds` 加 `"build_max":10`，和 `grouped_max` 同层。没有就是不支持分工写。

分工场的 `show`、`build` 返回，和现在一场同名的字段意思不变，多出来的：

```json
{"id":"270102-1","mode":"build","topic":"Browser 串页","task":"P5-263",
 "repo":"/…/paddock","cwd":"/…/paddock-worktrees/p5-263","branch":"p5-263",
 "phase":"building","end_reason":null,"minutes":60,"elapsed":720,
 "parts":[
  {"n":1,"title":"每个 agent 各存各的网页","files":["app/src/browser.rs"],"after":[],
   "member":"claude","state":"collected","problem":null,"waiting_for":[],"returns":1,
   "branch":"p5-263.1","worktree":"/…/paddock-worktrees/p5-263.1","report":"…"},
  {"n":2,"title":"切换 agent 时换过去","files":["app/src/browser_view.rs","app/src/sidebar.rs"],"after":[1],
   "member":"codex","state":"working","problem":null,"waiting_for":[],"returns":0,
   "branch":"p5-263.2","worktree":"/…/paddock-worktrees/p5-263.2","report":null}],
 "repo_changes":[],"questions":[],"members":[…],"messages":[…],"last_n":7,"conclusion":null}
```

- `mode` 只有分工场有，讨论场不加任何字段。
- `branch`：最后收到的分支。`repo`：主仓库的路径，方便对上是哪个仓库的任务。
- `parts[].state`：`waiting` 没开始，`working` 在做，`submitted` 交了、等组长看，`collected` 已收进来，`stuck` 卡住，`stopped` 被停，`failed` 没成。卡住、没成的原因在 `problem`。
- `waiting_for`：在等谁，写成员的 `id`。没开始的是它要等的那几份的人，在做的是它 `@` 了还没回话的人，没有就是 `[]`。
- `returns`：退回过几次。`worktree`、`branch`：没开始的是 `null`；解散时删掉的也变 `null`。
- `repo_changes`：开场以后主仓库工作区多出来的改动，列文件路径；提交变了也列一项，写成 `HEAD`。结束前是 `[]`。
- `members`：格式同现在，含组长，多一个 `part`（组长是 `null`），`turns_left` 一律 `null`。还没开的 `instance` 是空串。
- `phase`：`checking` 组长核拆法，`building`，`finishing` 收齐了在检查和写结论，`ended`，`closed`。`end_reason` 多一个 `halted`（组长停下报主控），原因写在留言板最后一条；其余四个照旧。
- `ls` 里分工场多 `mode`、`repo`、`branch`、`parts`（几份）、`collected`（收了几份）。
- `--check` 成功返回 `{"ok":true,"parts":2,"agents":3}`；有错退出码 2，`message` 写明哪里错，文件撞了另给 `"clash":{"parts":[2,3],"files":["app/src/browser_view.rs"]}`。

各份的 worktree 和分支，是结果 worktree 的路径、结果分支的名字后面加 `.1`、`.2`。已经有同名的就不开场，写明是哪个，不覆盖、不删。agent 名字沿用 `swarm/270102-1/codex-2` 这种，标签加 `part=2`，不带 `task=`。

paddock 是兼容新增，界面由它的 P5-274 接。旧版 ranch 列场时要能跳过分工场，做法照分组场。

## 怎么算做完

- 上面几节都做到；现有的讨论、分组、追问，行为和输出不变，现有测试不改、照样全过。
- 验证只做这些：给下面五种情况各写测试（用假的 `corral` 和临时 git 仓库），项目标准测试、clippy、fmt 各跑一次。觉得不够，在回复里说，不要自己加。
  1. 三份、后两份等第一份：第一份收进来才开后两份，最后结果分支里三份都在，main 和主仓库工作区没动。
  2. 改了范围以外的文件、有没提交的改动：交不上，不算退回；主仓库工作区多出来的改动报得出来，原样没动。
  3. 合并撞了：自动退回，结果分支保持干净；退满 2 次还不行，那一份没成、等它的不开，别的照收。
  4. 到点、停整场、邮差没了之后再解散：没收的那份分支、worktree 和没提交的改动都还在。
  5. 拆法有错（同时改同一个文件、绕成圈）：一个 agent、一个 worktree 都没建。

## 不要做

- 不套沙箱、不做中途续跑、不做验收员（R93）、不做自己领活。
- 不改 corral、不改派活技能和 `guide.md`（R92b）、不改 paddock。
- 不要按项目名或路径批量杀进程（`pkill -f ranch` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的用起的时候记下的 PID。
- 不开真的 agent，不碰 `corral ls` 里现有的 agent 和 `~/.ranch/swarm` 里的真场。
- 碰到要拿主意的事（包括上面的命令、字段做不到或互相矛盾），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r92` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：加了 `swarm build` 和 `--check`，组长先核拆法，按依赖并行开分支、worktree 和成员。交活和收下都核对范围，逐份合并，冲突撤销并退回。接了点名送信、催交、提问回答、结论、停场和解散，结束时对比主仓库工作区。更新了用法、DESIGN §11 和 CONTRACT。对 paddock 是兼容新增，由 P5-274 接，旧版 ranch 列场跳过分工场。
- 验证了什么：先确认旧命令对文件冲突没有返回 `clash`。用假 corral 和临时 Git 仓库单跑指定五种场景，5 项都通过。随后自查调整了开场身份登记、重复检出、退回与送信等边界。最终 `cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 通过。`cargo test --all-targets` 跑了一次，在 corral 的 protocol 测试中断，没跑到 swarm，不能确认最终版本的五项和原有讨论、分组、追问回归全过。按验证预算未重跑。
- 拿主意的地方：按交活顺序逐份看，用与结果分支的共同祖先核对改动，解决冲突时可在本份合入结果分支。最后检查退回时保留已合入的提交，原成员接着修。解散返回 `kept` 列出保留的分支和 worktree。邮差已丢失且原开场者自己发 `stop` 时，直接在返回的 `message` 里给结束摘要，避免等正在执行 stop 的人空闲。没有另请主控决定的功能问题。
- 没做的事：未改现有测试、corral、guide、派活技能或 paddock，未开真实 agent、未碰真场，未加沙箱、续跑、验收员或自行领活。未合 main、推送或部署。
- 踩过的坑：全套遇到 HANDOFF 已记的 `history::segments_since_replay_and_archive_only_the_public_fields` 偶发失败，`crates/corral/tests/protocol/history.rs:126` 放锁后 `ls` 仍有 `lab/main`、`starting:true`，预期为空。建议主控审查时补跑未覆盖的回归。

- 审查后按主控决定只返工三处：组长有事且不等回答时每空闲一分钟重送一次，最多两次，成功执行分工命令后重新计数，仍不动或出错停下就标 `stuck` 并通知开场者一次；组长和写的人各从启动回执算，满 30 秒仍在 `starting` 就标 `needs_you` 并通知一次，恢复后清除提示。
- `files` 查重叠时跳过已收、已停和失败的份，保留原份号与依赖，开场和 `--check` 仍查全部，其他审查意见未动。
- 三处各先补一条测试，复现失败后修好；`cargo build -p ranch` 后 `cargo test -p ranch-swarm` 42 项全过，`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`git diff --check` 通过，按要求未重跑全仓测试。

- 复核后按主控决定只改五处，已收的份可以连续退回，每次重查直接、间接依赖和当前文件范围，返工没成就在结论首行、结束通知和 `problem` 单列退回前的版本，`collected` 仍只数最终收下的份。
- 交活后原成员退出仍能收下，`done` 支持直接写说明和从标准输入读，组长点名等回话最多十分钟，收到回复或满十分钟再从头算空闲一分钟，已同步 CONTRACT、DESIGN、用法和开场提示，paddock 不用改。
- 五处都先补测试复现再修，`cargo build -p ranch` 后 `cargo test -p ranch-swarm --no-fail-fast` 44 项全过，未遇到提过的 meeting 偶发失败，`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`git diff --check` 通过，未重跑全仓测试。
- 按主控补充，退回已收的份时只要和未结束的份文件重叠就返回 `clash`，即使原有先后也要等对方结束再退，不计退回，开场、`--check` 和 `files` 规则不变，先在原测试复现再修，重新构建后分工场 10 项测试、Clippy、格式和差异检查均通过。
