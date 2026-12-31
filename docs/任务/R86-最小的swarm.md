# 任务：最小的 agents swarm，只有命令（R86）

2026-12-31，ranch/main 交给 ranch/dev-r86（Codex，碰要害：gpt-6.3-astra / xhigh）；交叉审查交 Claude Code（opus[1m] / xhigh）。
路由：碰要害 / 交叉审查要 / 影响面：碰要害（路由：重（置信 0.96）、要、碰要害）
类型：功能变更
依据：本轮只做第 1 步：留言板、邮差、组长，照第四场那一种流程；没有界面。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。
优先：高

## 来历

用户 12-31 在 paddock 那边试了四场（几家 agent 在一块留言板上轮流讨论，组长最后交结论），同意先做最小的一版，由 paddock/main 转来。用户原话：

- 「另外请他注意下，做swarm的时候不要破坏现有的任何已有逻辑」
- 「这个需要主控吗？我能不能实时看到留言板的留言？」
- 「我不想swarm和现在的审查流程捆绑的太紧，这样swarm甚至可以脱离paddock。」
- 「一下子铺开，我也掌控不了」

- 同一天，看过「命令和输出」、免确认启动且不套沙箱、在 `crates/ranch` 加入口三样之后：「都同意，派 R86 吧」

## 先读

- `/Users/firegnu/Developer/personal_projs/paddock/docs/任务/P5-261-尝试引入swarm.md` 的「四场试验」「分几步做」。那份里别的内容是以后的，不在本轮。
- `/Users/firegnu/swarm-lab/04-browser/` 的 `题目.md`、`邮差.ts`、`留言板.md`：流程照它，代码不照搬。
- `docs/CONTRACT.md` 的 `corral send`、canter 两节；`corral guide`。
- `docs/DESIGN.md` §10「结构：单独一块，和 corral 只走命令」：swarm 照同样的办法隔开。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r86`，分支 `r86`（已从 main 建好）。只动 `crates/swarm/`（新）、`crates/ranch/src/main.rs`、`crates/ranch/Cargo.toml`、根目录 `Cargo.toml` 和 `Cargo.lock`、`docs/CONTRACT.md`、`docs/DESIGN.md`，以及本文件末尾的完成记录。
- 编译目录：`CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r86`。

## 流程

1. 开场：按名单新开各家，再开一个组长（Claude Code），都用各自的默认模型。
2. 各家先各说一条，互相不看。
3. 一次叫一家：先叫被 @ 的，否则叫最久没说话的。每 3 条留言叫一次组长。
4. 次数用完、到时间、连着 3 次没人说话，或组长自己觉得够了，组长写初稿。
5. 各家过目，说「同意」或指出最要紧的一处错。
6. 组长改定，结束。agent 都留着，等用户解散。

## 命令和输出

都在 `ranch swarm` 下面。`<场>` 是编号，如 `261231-1`（日期加当天第几场）；只有一场没解散时可以不写。

### 用户（或开场的主控）用的

| 命令 | 做什么 |
| --- | --- |
| `ranch swarm start "<题目>" --with claude,codex,agy,canter` | 开场，马上返回，讨论在后台跑 |
| `ranch swarm watch [<场>]` | 实时看，给人读的；Ctrl-C 只是不看了，讨论照跑 |
| `ranch swarm tell [<场>] "<话>"` | 插话，写上留言板；写 `@codex` 下一个就叫它，写 `@组长 收场吧` 就提前收 |
| `ranch swarm stop [<场>]` | 停：不再叫人，也不写结论。正在想的那家想完这一下自己停，写不上去了 |
| `ranch swarm close [<场>]` | 解散并封存：只关这一场自己开的 agent，留言板和结论留着、只能看。还在讨论时不让关，要先 `stop` |
| `ranch swarm show [<场>] [--after N]` | 同样的内容给程序读（JSON），解散后也能看 |
| `ranch swarm ls` | 列出所有场，新的在前 |

`start` 的其他参数：`--file 题目.md` 代替直接写题目；`--cwd <目录>` 在哪个目录里看材料，默认当前目录；`--turns 4` 每家最多说几条（过目那一条另算）；`--minutes 20` 讨论多久，到点组长开始收场，再过 12 分钟无论如何结束。`--with` 必须写，2 到 4 家，每家一个，没有默认名单。

插的话谁会看到（`tell`）：

- 各说第一条时：收下，第一轮说完再给各家看。
- 讨论中：跟着下一次叫人送到。
- 写初稿、各家过目时：收下，组长改定之前一定看到。
- 开始改定以后、已结束、已停：不收，退出码 4，说明原因。

### 参加的 agent 用的

- `ranch swarm say "<话>"`（或 `say -`，从标准输入读）：不写场，也不写自己是谁，命令按 `CORRAL_NAME` 加 `CORRAL_INSTANCE` 认。不在任何一场里就写不进去。每条最多 300 字，叫一次只能说一条。
- `ranch swarm conclude`（从标准输入读）：只有组长、只在写初稿和改定时能用。最多 3000 字，必须有下面四节，缺了不收。
- 参加的 agent 不能 `start`、`tell`、`stop`、`close`；第一轮没说完之前 `show`、`watch` 也不给看。

### `watch` 的样子

```text
swarm 261231-1 · 讨论中 · 已 6 分钟 · 右侧栏的网页该跟着谁走
#1 claude 11:44  我主张网页跟 agent 走，没有 agent 的 shell 跟窗格走……
#2 codex 11:44  网页跟活动 agent 的实例走，切回来保留历史……
#3 组长 11:46  跟 agent 走，两家一致，不再谈。@codex 实例号什么时候会缺？
#4 用户 11:47  先不管远端
… codex 正在想（还剩 2 次）
! agy 卡在确认框上，请去点：corral attach swarm/261231-1/agy
```

结束时接着印出结论，然后自己退出。

### 结论的固定格式

```markdown
## 答案
## 怎么验证的
## 没谈拢的
## 关键留言
#5、#12、#17
```

题目自己要求的格式写在「答案」里面。

### `show` 的 JSON（paddock 照它做）

除了 `watch`，每条命令都输出一行 JSON，`ok:true` 退出码 0。

```json
{"ok":true,"id":"261231-1","topic":"右侧栏的网页该跟着谁走","cwd":"/Users/me/demo",
 "phase":"discussing","end_reason":null,"postman":"running",
 "opened_by":"用户","started_at":1798690000.0,"ended_at":null,"elapsed":372,"minutes":20,"turns":4,
 "members":[
  {"id":"claude","role":"member","agent":"swarm/261231-1/claude","instance":"68fce5f1984e","state":"waiting","turns_left":2,"problem":null},
  {"id":"codex","role":"member","agent":"swarm/261231-1/codex","instance":"0c1d2e3f4a5b","state":"thinking","turns_left":2,"problem":null},
  {"id":"agy","role":"member","agent":"swarm/261231-1/agy","instance":"77aa88bb99cc","state":"needs_you","turns_left":3,"problem":"卡在确认框上"},
  {"id":"组长","role":"leader","agent":"swarm/261231-1/leader","instance":"1a2b3c4d5e6f","state":"waiting","turns_left":null,"problem":null}],
 "messages":[{"n":3,"from":"组长","role":"leader","at":1798690120.0,"text":"……"}],
 "last_n":4,"draft":null,"conclusion":null}
```

- `phase`：`first_round` 各说第一条、`discussing` 讨论中、`concluding` 组长写初稿、`reviewing` 各家过目、`revising` 组长改定、`ended` 结束还没解散、`closed` 已解散封存。
- `end_reason`：没结束是 `null`；`done` 结论改定、`stopped` 被叫停、`timeout` 到了最后期限、`failed` 走不下去（组长没了，或剩下不到两家）。有没有结论看 `conclusion`，不看这个字段。
- `postman`：`running`；`lost` 邮差意外没了，不会再叫人，可以 `stop`、`close`；`exited` 正常收工。
- 成员 `state`：`waiting` 等着、`thinking` 正在想、`needs_you` 要用户去它窗口处理（确认框、被暂停、用户正在里面打字）、`failed` 出错停下、`gone` 已退出。后三种 `problem` 写一句人话。
- 留言 `role`：`member`、`leader`、`user`（不是从 corral 的 agent 里跑的 `tell`）、`opener`（开场的 agent 跑的 `tell`，`from` 写它的名字，如 `ranch/main`，不冒充用户）。别的 agent 跑 `tell` 不收。
- `--after N` 只给编号大于 N 的留言，其他字段照给。界面每秒问一次就能跟上。`draft`、`conclusion` 是 Markdown 原文。
- `start` 返回和 `show` 一样的对象；`stop`、`close`、`tell` 返回 `{"ok":true,"id":…}`，`tell`、`say` 另带 `n`；`close` 另带 `closed:[…]` 和 `failed:[…]`（没关掉的 agent），有没关掉的就是 `ok:false`、仍不封存，可以再跑。
- `ls` 返回 `{"ok":true,"swarms":[{"id","topic","phase","end_reason","postman","started_at","ended_at","members":["claude",…],"has_conclusion"}]}`。
- 出错是 `{"ok":false,"error":"<英文码>","message":"<中文一句话>"}`。退出码：2 用法不对；3 找不到这一场，或有好几场要写明；4 不让做（不是参加的、没轮到、太长、已结束、格式缺节、还在讨论不能解散）；1 其他。
- `show`、`ls` 只读 swarm 自己的文件，不去问 corral，也不挡住正在写留言的人；界面可以每秒跑一次。成员状态由邮差写进文件。
- 以后只加字段和取值，不改已有的。

## 要做的

- 新开一个包 `crates/swarm`，流程、留言板、邮差都在里面。只调用 PATH 上 `corral` 的公开命令，不在 Cargo 里依赖 `corral-core`、`ranch-dispatch`、`pony`，不读 `~/.corral`，不读派活表。
- 讨论到一半跑 `ranch deploy`，正在跑的邮差不能断：它一直用自己启动时那一版的程序。
- 现有代码只动一处：`crates/ranch` 加 `swarm` 这一个入口（用法说明里加几行，Cargo 加一条依赖；根目录 `Cargo.toml` 的成员名单加上 `crates/swarm`，`Cargo.lock` 跟着变）。
- `ranch swarm` 的用法说明里写明：用户点名才开；agent 可以建议，不能自己开。
- 数据放 `~/.ranch/swarm/<场>/`，只有本人能读。留言板只往后加，几家同时写不能丢、不能串号。
- 邮差每场一个后台进程，开场起、结束退；和开场的终端、agent 脱开，那边关了它照跑。电脑睡着的时间不算进时限。
- 各家免确认启动、不套沙箱、用各自的默认模型：`claude --dangerously-skip-permissions`、`codex --yolo --disable memories`、`agy --dangerously-skip-permissions`、`canter --yolo`，都带 `--env CAIRN_DISABLE=1`。「只看材料、不改」只写在给它们的说明里，拦不住；`ranch swarm` 的用法说明里照实写一句。（用户 12-31 同意）
- `start` 开到一半有一家开不起来：把这次已经开的关掉，报错，不留下半场。
- 开场的 agent 设了 `child-sandbox` 时直接报错不开，不去掉墙重试。
- 叫人时遇到：
  - 正忙：等一会儿再送。用户正在它窗口里打字、被暂停、卡在框上：标 `needs_you`，先叫别家，过后再试；不替用户恢复、不替用户点。
  - `corral send` 说「送没送到不清楚」：不重送，等着看有没有留言。
  - 停了但没留言：再等一小会儿；还没有就算用掉一次，继续叫下一家。它这一次晚点才说的照样收。
  - 退出、重开过、出错停下：不再叫它，其他家继续。
- 组长只协调，不提自己的方案、不站队。给每家的说明里写清：能核对的拿证据，不靠投票；留言不等于用户批准；只看材料，不改 `--cwd` 里的东西；不开子 agent。
- 开场的是 corral 里的 agent 时，结束后用 `corral send` 告诉它一声；它在忙就等，最多等 10 分钟。
- 把上面「命令和输出」写进 `docs/CONTRACT.md`，设计和理由写进 `docs/DESIGN.md` 新的一节。

## 对 paddock 的影响

兼容新增，现有调用不用动。开着的场在 `corral ls` 里会多出 `swarm/<场>/…` 这几个 agent，带标签 `swarm=<场>`。参加者和组长都不带 `role=controller`（会被当成主控），也不带 `task=`（会被当成那件任务的 agent）。

paddock/main 12-31 对着自己的代码核过：字段够用，侧栏、收件箱不会弄乱；总览页、看板有两处小的显示问题，以后由 paddock 改。以后可以兼容新增、这次不做的：`problem` 的英文码、成员的 `kind`。

## 已查清的

- canter 里跑的命令认得出是它（12-31 主控用真的 canter 实测）：`CORRAL_NAME`、`CORRAL_INSTANCE` 和它自己的实例一致，PATH 上也有 `ranch`、`corral`。
- 做成 `ranch` 的子命令，打包和部署不用改；做成单独的 `swarm` 程序，要改打包和 `ranch deploy` 两处现有代码。所以选前一种，paddock/main 也同意。

## 怎么算做完

- 用命令行跑通一场，四家都参加，用户看。这一场由主控在用户在场时开。
- 「不要破坏现有的任何已有逻辑」：现有测试一个不改，全过。
- 验证只做这些：针对 swarm 的测试，含最容易错的几种情况（几家同时写留言板；第一轮互相看不到；叫人时对方忙、退出或停了没留言；开场开到一半失败；`close` 只关这一场自己开的）；`cargo test --all-targets` 跑一次；`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`git diff --check`。觉得不够，在回复里说，不要自己加。第一条的真场子由主控开，你不用开。

## 不要做

- 不改 `crates/corral`、`crates/pony`、`crates/dispatch`、`crates/fence`、打包、部署、三份技能和现有测试。做着做着发现绕不开，停下来问，由用户定。
- 不做：界面、任务弹框里的开关、swarm 的技能或说明书、存常用搭配、追问、没有组长的场、同一家开几个、「各做各的再互查」、内鬼局、拉正在干活的 agent 进来、邮差没了以后接着跑、删除封存的场。
- 测试用假的 `corral` 和隔离的 HOME，不开真实 agent，不碰用户的 agent。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事（包括想改「命令和输出」里的任何一处），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在自己的分支上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么。新增独立的 `crates/swarm`，在 `ranch` 接入开场、观看、插话、叫停、解散、查询、留言和交结论。邮差照第四场走完独立首轮、轮流讨论、组长协调、初稿、过目和改定。追加留言与公布状态共用每场的写锁，读者按快照取数。命令和 JSON 见 CONTRACT，设计与理由见 DESIGN §11。对 paddock 是兼容新增，原调用不用动。
- 验证。先在隔离的 HOME、CORRAL_HOME 和假 corral 下确认旧入口报 unknown command。新增 6 个命令行测试，覆盖并发编号、首轮隔离、身份和权限、开场失败回收、忙碌与确认框、未知回执、退出与同名重开、停下没说与迟到补交、组长收场和改定、开场者通知、解散失败重试。现有测试未改。`cargo test --all-targets` 跑一次，706 通过，0 失败，21 个原有忽略项。`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`git diff --check` 都通过。
- 拿主意的地方。按 `corral guide` 用 `start --prompt` 送第一句，组长先等候。组长在协调留言里写【收场】后，邮差另叫它交初稿。按试验，空闲后再等 4 秒才算没说。操作前核对本场保存的实例，遇到同名重开就跳过。公开的 send 和 stop 没有指定实例的参数，复核到执行之间仍有同名重开的竞态。没有需要主控另定的事项。
- 没做的事。没开真实 agent，四家真场按约定由主控在用户在场时开。没改 corral、pony、dispatch、fence、打包、部署、技能和前端。没合并、推送或部署。
- 踩过的坑。按最新留言编号轮换时，停下没留言会让两家排序相同，测试复现了连续叫同一家的问题，改为记叫人和发言的时间。最初一结束就报邮差 exited，测试发现这时可能还在等开场者空闲，改为看邮差持锁和正常退出的记号。

### 返工

按主控决定只改审查「必须改」第 1、2 条。第一轮从开场起最多等 8 分钟，过目从收到初稿起最多等 4 分钟，都扣除睡眠时间。短暂出现 `needs_you` 不提前放行，到时不再等缺席者，也不让它占住下一阶段的轮次，晚到的留言照收。`--minutes` 和最后期限仍按先到的生效。

写初稿和改定分别计次。组长空闲满 4 秒仍未交稿，邮差提醒用 `ranch swarm conclude` 交，重新带上本阶段的留言，改定时附初稿。每个阶段最多重叫 2 次，仍未交则按 `failed` 结束，保留已有初稿，`conclusion` 为 `null`。已补 CONTRACT 和 DESIGN。命令及输出格式不变，paddock 不用动。

先用 4 个新增测试复现第一轮和过目超时不推进、初稿和改定漏交后不重叫。过目的计时起点与开场不同，测试把开场和过目的时钟起点分别往前挪，组长空闲满 4 秒则实际等待。改后按要求先跑 `cargo build -p ranch`，再跑 `cargo test -p ranch-swarm`，10 个测试全过，`git diff --check` 通过。未重跑全套，未动其余审查意见。没有需要主控再定的事。

## 主控审查

2026-12-31，ranch/main。只动了允许的目录，现有测试一个没改；合并前在 `c76dcf3` 上跑全套 710 通过、0 失败、21 忽略，clippy、fmt、`git diff --check` 通过。交叉审查（`R86-审查.md`）提必须改 2 条：一家卡住会拖住全场、组长停了没交没人再叫。返工一次，复核可以合并。

主控定的（事后告诉用户）：第一轮最多等 8 分钟、过目最多等 4 分钟（照第四场的脚本）；组长漏交每个阶段最多重叫 2 次，还不交按 `failed` 结束，初稿留着、不当结论。

没做、要不要另开由用户定的建议改 5 条：两家的场里组长改定时有一家退出，整场算失败；用户接连 @ 两家只有一家被提前叫；没有结论就结束时 `watch` 不说原因、不提初稿；`cargo test -p ranch-swarm` 单独跑可能测到旧程序；第 8 分钟一家都没说完会跳过讨论直接写初稿。

还没做：四家都参加的那一场，部署后主控在用户在场时开。

超出预算的验证：无
中途停下来问：0 次
合并后补修：无
结果：返工 1 次
