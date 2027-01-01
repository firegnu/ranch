# 任务：swarm 超过 10 个人时自动分组，组长再开会，交一份总结论（R97）

2027-01-01，ranch/main 交给 ranch/dev-r97（Codex，碰要害：gpt-6.3-astra / xhigh）；交叉审查交 Claude Code（opus[1m] / xhigh）。上限 30、先做这件由 paddock/main 和主控商量定，用户当天说「你们俩商量好就可以各干各的了」。
路由：碰要害 / 交叉审查要 / 影响面：碰要害（路由：重（置信 1.0）、要、碰要害）
类型：功能变更
依据：本轮做分组、各组谈、组长会、总结论这一条完整的路；往下再问、往上问、整场追问放在 R97b。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。
依赖：R96
优先：高

## 用户原话（2027-01-01，在 paddock 那边）

- 「现在你规划了10个，如果后期我加了几十个呢？」
- 「agent超过多少就开始分小组，小组中每一个小组配多少人。组长之间怎么沟通，组长们和大leader怎么沟通。大leader和主控又怎么沟通。这个要讨论清楚」
- 「没有就不要模拟，需要ranch做，就让他做」（不先手工试，直接做）

用户要的是：只开一场，填一个题目、选几十个人、点一次 Start，里面自动分组，组长们开会，最后一份总结论。界面由 paddock 在 P5-279 里做。

## 先读

- `docs/CONTRACT.md` 的「`ranch swarm`（R86）」一节、`docs/DESIGN.md` §11。
- `crates/swarm/src/` 全部，测试在 `crates/swarm/tests/`。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r97`，分支 `r97`（已从 main 建好）。只动 `crates/swarm/`、`crates/ranch/src/main.rs` 的用法说明、`docs/CONTRACT.md`、`docs/DESIGN.md`，以及本文件末尾的完成记录。
- 编译目录：`CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r97`。

## 规矩

1. **2 到 10 个人：行为和输出跟现在一模一样**，不多字段，不少字段。
2. **11 到 30 个人自动分组**，不能指定谁在哪组。组数是人数除以 5 四舍五入，人平均摊，每组 4 到 6 人。先把同一种排在一起，再像发牌一样一组一个，每组就混着不同种类。每组另加一个组长，整场另加一个总组长。名单里 `leader` 的模型和强度，组长和总组长都用。
3. **各组谈同一题**，每组就照现在的一场谈：条数、时长、收场、过目、四节结论都不变。组和组互相看不见。
4. **组长会**：各组都结束以后开始，有自己的留言板。
   - 程序先把各组的结论原文贴上去，不用组长再说一遍。
   - 总组长先开口，列出各组对不上的地方；没有对不上的就直接【收场】。之后只谈对不上的，一次叫一个，叫人和收场的规矩照现在的。每个组长最多 3 条，最多谈 15 分钟，到点后收尾最多再要 12 分钟。
   - 组长代表本组，不加自己的意见。总组长不属于任何组，不站队，不提自己的方案。
   - 总组长写总结论初稿，组长们过目，总组长改定。格式还是那四节，引用写明是哪一组的第几条。
5. **少了人接着谈**：
   - 某个人开不起来，标成 `failed`，那一组少一个接着谈。组长开不起来，或参加的不到两个，这一组算没谈成。
   - 有的组没谈成：还剩两组以上就照常开组长会；只剩一组就不开会，直接用那组的结论当总结论；一组都没有，整场 `failed`。缺了哪组，由程序写在总结论最前面一行，不靠总组长记得写。
   - 组长会上组长剩下不到两个：总组长直接拿现有的材料写。总组长没了：整场 `failed`，各组的结论照样能看。
6. **各看各的**（程序拦住，不只写在提示里）：

   | 谁 | 能看 |
   | --- | --- |
   | 组员 | 本组的留言和结论 |
   | 组长 | 本组的；组长会开始后，另加组长会的 |
   | 总组长 | 组长会的。各组的原始留言不能看 |

   第一条说完之前不能看留言板，照旧。组长在两块板上发言，用的还是 `ranch swarm say`、`conclude`，不用写场号：哪块板叫的就发到哪块。

## 命令

场号：整场 `270102-1`，第一组 `270102-1/g1`，组长会 `270102-1/top`。不写场号时，一整场只算一场。

| 命令 | 整场 | 某一组 `…/g1` | 组长会 `…/top` |
| --- | --- | --- | --- |
| `start` | 人数超过 10 就自动分组，写法不变 | – | – |
| `show`、`watch` | 总览 | 和现在看一场一样 | 和现在看一场一样 |
| `tell` | 各组在谈时送给每个没结束的组；组长会时送给组长会 | 只给这组 | 只给组长会 |
| `stop` | 全停，不写总结论，已谈成的组留着结论 | 只停这组，算没谈成 | 用法错误 |
| `close` | 全关，一个都不留 | 用法错误 | 用法错误 |
| `ask` | 先拒收，退出码 4，说明还不支持（R97b 做） | 拒收 | 拒收 |
| `ls` | 一整场一行 | 不列 | 不列 |

**`start` 先返回，后面边开边看**：总组长开好就返回总览，各组在后台几个几个地同时开。总组长开不起来，报错，什么都不留。开场途中也能 `stop`、`close`，正在开的也要关掉。

**`ranch swarm plan (--with <名单> | --roster <文件或 ->)`**：只算不开，给 paddock 在开场前显示分几组。名单写错照 `start` 报错。

```json
{"ok":true,"grouped":true,"members":11,"agents":14,"groups":[
 ["claude","claude-2","codex","agy","pi","omp"],
 ["claude","codex","codex-2","agy","pi"]]}
```

`agents` 是连组长、总组长一共开几个。10 个人以内 `grouped` 是 `false`，`groups` 只有一项。例子只示意格式，分法以规矩第 2 条为准。

**`kinds`** 加一个字段 `"grouped_max":30`。`max` 仍是 10，意思变成「不分组最多几个」：现在装着的 paddock 拿它当上限，改了会让用户在还不认识分组的窗口里开出 30 个。没有 `grouped_max` 就是不支持分组。两个上限各只写在一处。

## 输出

### 整场的 `show`

```json
{"ok":true,"id":"270102-1","topic":"…","cwd":"…","task":null,
 "phase":"groups","end_reason":null,"postman":"running",
 "opened_by":"用户","started_at":1798790000.0,"ended_at":null,
 "round":1,"round_started_at":1798790000.0,"rounds":[…],
 "elapsed":95,"minutes":20,"turns":4,
 "groups":[
  {"id":"270102-1/g1","phase":"discussing","end_reason":null,"postman":"running",
   "started_at":1798790004.0,"ended_at":null,"last_n":7,"has_conclusion":false,
   "members":[
    {"id":"claude","role":"member","kind":"claude","agent":"swarm/270102-1/g1/claude","state":"waiting","problem":null},
    {"id":"agy","role":"member","kind":"agy","agent":"swarm/270102-1/g1/agy","state":"failed","problem":"没能启动"},
    {"id":"组长","role":"leader","kind":"claude","agent":"swarm/270102-1/g1/leader","state":"thinking","problem":null}]}],
 "meeting":null,
 "conclusion":null}
```

- **有没有分组，看有没有 `groups`**。分了组的总览没有 `members`、`messages`、`last_n`、`draft`，要看就 `show` 某一组或组长会。
- `groups`、`meeting` 里的 `members`，每一项的 `id`、`role`、`kind`、`agent`、`state`、`problem` 和现在一场的同名同义。`agent` 是 corral 里的名字，没开好、开不起来的也给：paddock 点卡住的那个要直接打开它的窗口。组长会里 `g1` 的 `agent` 就是第一组组长的。
- `phase`：`groups` 各组在开、在谈，`meeting` 组长会在谈，`ended`，`closed`。只剩一组时从 `groups` 直接到 `ended`。
- `end_reason` 和现在一样：`done`、`stopped`、`timeout`、`failed`。
- 哪组卡住：看那组 `members` 里有没有 `needs_you`。哪组没了：`phase` 是 `ended` 而 `has_conclusion` 是 `false`，原因在它的 `end_reason`。
- `meeting`：没开始是 `null`，开始后和 `groups` 里的一项同样格式。它的成员叫 `g1`、`g2`…… 和 `总组长`。
- 总结论只在整场的 `conclusion`。

### 某一组、组长会的 `show`

和现在一场的 `show` 一样的字段，`--after` 照用。`id` 带后缀（`270102-1/g1`），`topic`、`cwd`、`task` 和整场一样。只有三处新值：

- 成员的 `state` 多一个 `starting`：还没开，或正在开，`instance` 是空串。
- 组长会里，程序贴的各组结论是留言，`from` 是 `g1`，`role` 是 `conclusion`，不受 300 字限制。组长发言的 `role` 是 `member`，总组长是 `leader`。
- 某一组的成员名字在本组里编号，所以每组都从 `claude` 开始。

### `ls`

一整场一行，字段和现在一样，多一个 `"groups":3`（几组）；`members` 是 `["g1/claude",…,"g1/组长",…,"总组长"]`。

### corral 里的名字

`swarm/270102-1/g1/claude`、`swarm/270102-1/g1/leader`，总组长 `swarm/270102-1/top/leader`。都带标签 `swarm=270102-1`，另加 `group=g1` 或 `group=top`。

## 另外要做到的

- 由 agent 开的场，只在整场结束时通知它一次，各组结束不通知。
- 退回旧版 ranch 以后，有分组的场不能让旧版的 `ls` 报错；旧版看不见这些场就行。CONTRACT 写明退回前要先 `close`。
- `crates/swarm/src/guide.md` 改四处，别的不动：
  - 「只有 7 场，都是 3 到 4 家、每种一个、各家默认模型」改成「只有 9 场，都是 3 到 5 家、每种一个，几乎都用默认模型」；
  - 表里「想多几个角度」一行改成「| 想多几个角度 | 再加 pi、omp，共 5 个左右 | 试过两场 |」；
  - 表里加一行「| 想要很多份独立意见，再互相对照 | 11 到 30 个，自动分组 | 没试过，额度要花好几倍 |」；
  - 「真开的三场都在 7 分钟内谈完」改成「真开的五场都在 7 分钟内谈完」。
- 写进 `docs/CONTRACT.md`，理由写进 `docs/DESIGN.md` §11。

## 对 paddock 的影响

兼容新增。10 个人以内什么都没变，paddock 现在装着的版本不用动。分组的界面由 P5-279 接。

## 怎么算做完

- 上面「规矩」「命令」「输出」「另外要做到的」都做到。
- 现有测试一个不改，全过。
- 验证只做这些：
  - 新增测试只挑最容易错的五种，用假的 `corral`：
    1. 11 个人从头走到总结论：分两组、种类混开、名字和标签对，总览和 `ls` 对，只通知开场者一次；
    2. 三组里有一组没谈成，接着开会，总结论最前面写明缺了哪组；两组里有一组没谈成，不开会，直接交剩下那组的；
    3. 开场途中 `stop` 再 `close`，一个 agent 都不留；
    4. 组长先后在两块板上发言都发对地方；组员、总组长看不了不该看的；
    5. 31 个人一个都不开；`plan` 算出来的和真开的一样。
  - `cargo build -p ranch` 之后 `cargo test --all-targets` 跑一次；`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`git diff --check`。

  觉得不够，在回复里说，不要自己加。
- 部署以后，主控在用户在场时真开一场 11 到 15 个人的。这一步你不用做。

## 不要做

- 不做：让某一组回去再谈、总组长问主控或用户、整场追问（R97b）；指定谁在哪组；各组谈不同小题；组长上面再加一层；超过 30 个；换组长的种类。
- 不改 `crates/corral`、`crates/pony`、`crates/dispatch`、`crates/fence`、打包、部署、技能和现有测试。
- 测试用假的 `corral` 和隔离的 HOME，不开真实 agent，不碰用户的 agent，不动 `~/.ranch/swarm/` 里已有的场。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事（包括想改「规矩」「命令」「输出」里的任何一处），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r97` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：`plan` 和 `start` 共用名单校验、分组和编号。11 到 30 人先开总组长，返回总览后并行开各组。各组独立讨论，组长在新板上核对分歧，总组长交一份总结论。处理了缺人、缺组、开场中叫停和解散、按实例隔离读写、只通知一次。更新了用法、guide 指定四处、CONTRACT 和 DESIGN §11。现有 paddock 仍按 `max` 开单场，不用动，分组界面由 P5-279 接。
- 验证了什么：隔离 HOME、CORRAL_HOME，用假 corral 验了 11 人全程、缺组时开会或直接采用、开场中 stop 再 close、组长跨板发言和查看权限、plan 与实际名单一致。`cargo build -p ranch` 后跑一次 `cargo test --all-targets`，729 项通过，0 项失败，21 项按原设置忽略。`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`、`git diff --check` 均通过。
- 拿主意的地方：原越界测试把 11 人判为错误，和新上限冲突。主控决定只将 `roster_errors_before_any_start` 中该组数据改成 1 个 codex 加 30 个 omp，核对的上限改为 30，保留原断言验证 31 人一个都不开。其他现有测试不改，新增第五种只比对 plan 和实际名单。整场插话沿用 n，取首块收下插话的板上的编号。
- 没做的事：没有做 R97b、改 paddock、部署、开真实 agent、合并或推送。部署后由主控在用户在场时真开一场 11 到 15 人的讨论。
- 踩过的坑：没有。
