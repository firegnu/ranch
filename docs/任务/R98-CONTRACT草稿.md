# R98 的 CONTRACT 草稿：`ranch swarm` 分工写

2027-01-02，ranch/main 起草，paddock/main 对过，用户当天同意。R98 实现时用它换掉 `docs/CONTRACT.md` 的「分工写代码（R92）」一节，之后以 `CONTRACT.md` 为准。标「R98b」的这次只占位。

讨论场（单场、分组、追问）的命令和输出不变。分工写是**不兼容改动**：开场参数、`parts` 的含义、几个状态都变了，`build --check` 和拆法 JSON 去掉。旧 paddock 看不到 `build_max`，会当成不支持，把 Swarm 灰掉。还没开过分工场，没有旧数据要转。

## 怎么走

1. 开场只给任务和上限。先只开组长。
2. 组长看代码，报出第一版分法，停下等用户。这时没有别的 agent，也没有各人的 worktree。
3. 用户点同意，才开人动手，时限从这时算起。
4. 写的时候组长能加活、放弃活、加人、请走人、换人。在上限内自己定，超了问用户。
5. 组长逐件收下或退回，全收完统一检查，交结论。到点就停。

## `kinds`

去掉 `build_max`，换成下面这个，和 `grouped_max` 同层。没有就是不支持分工写。`agents`、`minutes` 是开场的默认值。

```json
"build":{"agents_max":10,"agents":4,"minutes":60}
```

## 命令

都以 `ranch swarm` 开头。

| 命令 | 谁用 | 行为 |
|---|---|---|
| `build --task-file <文件> [--task <编号>] [--cwd <结果 worktree>] [--agents 4] [--minutes 60] [--leader-model <模型>] [--leader-effort <强度>]` | 用户、主控 | 开场，组长开好就返回 `show` 的整个对象。任务文件、`--task`、`--cwd` 的规矩不变：任务文件不能空，开场时存副本；`--cwd` 是预先建好的、干净的、在单独分支上的 worktree |
| `approve <场> <n>` | 只有用户 | 同意 `ask` 里编号是 `n` 的那件。同意分法就开工；同意超上限，就把上限提到 `ask` 写的数，不会调低 |
| `reject <场> <n> '<话>'` | 只有用户 | 不同意，话送给组长。不同意分法，组长重报；不同意超上限，组长在原来的上限里做 |
| `limit <场> [--agents N] [--minutes M]` | 只有用户 | 改上限，至少写一个。写的是总数，不是加多少 |
| `tell <场> '<话>'`、`tell <场>/<成员> '<话>'` | 用户、开场者 | 插话。不写成员、也没 `@` 谁，就给组长 |
| `answer <场> <编号> '<回答>'` | 用户、开场者 | 回答组长的 `consult`，不变 |
| `stop <场>` | 用户、开场者 | 停整场 |
| `stop <场>/<成员>` | 用户、开场者 | 只停这个人。他手上没收下的活变回没人做，由组长安排 |
| `close <场>` | 用户、开场者 | 解散，见「停和解散」 |

- `<成员>` 是 `members[].id`，如 `codex-2`。原来用份号的 `<场>/2` 去掉。
- `approve`、`reject` 的 `n` 和当前 `ask` 对不上就拒收，退出码 4。这样不会点到旧的那版。
- 「只有用户」是指不在 corral agent 里运行，主控和组长用都会被拒，退出码 4。这和现有的认人办法一样，只在命令入口看，不是硬防线。

### 上限

- 人数只算写的人，组长另计，1 到 10。分钟是正整数，开工后必须大于已用时间；想马上停用 `stop`。
- 人数算名单里还没走的，含还没开的和闲着的。已请走、已退出的不算。
- 调到比现在的人还少：不关人，降到上限以下才能再加。
- 等用户看分法时，人数调到比这版分法要的还少：这版作废，`ask` 变回 `null`，组长重报。
- `ask` 在等超上限时，用户用 `limit` 把人数和分钟都调够了，就算同意，`ask` 变回 `null`，通知组长。只够一样就继续等。
- 一直没等到回答：组长在原来的上限里接着做，到点照样停。

## `show`

`build` 和 `show` 的公共字段同单场。下例省略部分公共字段和成员。

```json
{"ok":true,"id":"270103-1","mode":"build","topic":"Browser 串页","task":"P5-263",
 "repo":"/work/app","cwd":"/work/trees/p5-263","branch":"p5-263",
 "phase":"building","end_reason":null,
 "agents":4,"agents_now":4,"minutes":60,"elapsed":720,
 "ask":{"n":2,"kind":"limit","text":"测试那件可以单独交给一个人","agents":5,"minutes":60},
 "parts":[
  {"n":1,"title":"每个 agent 各存各的网页","detail":"给切换入口提供按 agent 查找的方法",
   "member":"claude","after":[],"files_hint":["app/src/browser.rs"],"files":[],"added_at":null,
   "state":"collected","problem":null,"waiting_for":[],"returns":1,
   "branch":"p5-263.1","report":"已按 agent 分开存放"},
  {"n":5,"title":"补切换的测试","detail":null,
   "member":"codex-2","after":[1],"files_hint":[],"files":[],"added_at":"2027-01-03T02:10:00Z",
   "state":"working","problem":null,"waiting_for":[],"returns":0,
   "branch":"p5-263.5","report":null}],
 "members":[
  {"id":"codex-2","kind":"codex","part":5,"worktree":"/work/trees/p5-263.codex-2","state":"thinking"}],
 "repo_changes":[],"questions":[],"messages":[],"last_n":0,"conclusion":null}
```

**整场**

- `phase`：`planning` → `building` → `finishing` → `ended` → `closed`。最后检查时加了活，会从 `finishing` 回到 `building`。
- `planning` 里 `ask` 是 `null`，表示组长在看代码或重拆；有值，表示等用户。
- `agents`、`minutes` 是当前上限。`agents_now` 是名单里还没走的写的人，含还没开的，`planning` 时是 0。
- `elapsed` 从用户同意分法算起，之前是 0。等用户的时间不算，也不设期限。
- `end_reason` 不变：`done`、`timeout`、`stopped`、`halted`、`failed`。

**`ask`**：有事要用户定，没有就是 `null`，同时最多一件。

- `kind:"plan"` 是第一版分法，分法在 `parts` 和 `members` 里，`text` 写为什么这样分。
- `kind:"limit"` 是超上限，另有 `agents`、`minutes`，都是想要的总数，不变的那样写当前值。等的时候别人照常写。
- `n` 每问一次加 1，只用来对上是哪一件，不是分法的版本号。组长重报就换一个新的 `n`。
- 不通知主控。

**`parts[]`**：一件活一项，按 `n` 排。

- 点同意以前，组长重报会整个换掉，从 1 重编。点过以后只增加，不删，编号不再用，`title`、`detail` 不再变。
- `member`：谁做，没分人是 `null`，换人会变。
- `after`：要等哪几件先收下。
- `files_hint`：组长估计会动哪里，只给人看，不作限制。
- `files`：现在登记占着的文件（R98b，之前一律 `[]`）。
- `added_at`：第一版里的是 `null`，后来加的是时间。
- `waiting_for`：在等哪些成员回话，或放开文件（R98b）。等前面的活看 `after`。
- `returns`：组长退回过几次，撞冲突的不算，换人后从 0 算。
- `branch`：没开始是 `null`。换人重做会换一条新的，旧的留着。
- `state`：

| 值 | 意思 |
|---|---|
| `waiting` | 没开始：没分人、等前面的，或者那个人手上还有活。换人后也回到这里 |
| `working` | 在写 |
| `submitted` | 交了，等组长看 |
| `collected` | 已收进结果分支。收下后不再变，发现不对就加一件新的去修 |
| `stuck` | 出错停下，或催过还没交 |
| `dropped` | 组长放弃了，原因在留言板 |
| `stopped` | 整场结束时还没做完 |

`failed` 去掉。`problem` 写原因，没有就是 `null`。

**`members[]`**：含组长。没开的 `instance` 是空串，`worktree` 是 `null`。

- `part`：手上那件活的编号，闲着和组长是 `null`。
- `worktree`：这个人的目录，从头到尾不换，每件活在里面换分支。
- `state` 新增 `dismissed`：组长请走，或被单独停掉。意外退出仍是 `gone`。
- `id` 是种类，同一种第二个起加 `-2`、`-3`，不再用。

分支名和目录名请读字段，不要自己拼，也不要从名字里认份号。

**留言板**：点过以后，加活、放弃、改派、加人、请走人，以及用户同意、不同意、改上限，程序都自动写一条，带上原因。

## `ls`

分工项有 `mode`、`repo`、`branch`、`parts`、`collected`，新增 `ask`、`agents`、`agents_now`。`parts` 是件数，不算放弃的。

## 停和解散

- 停一个人、停整场、到点：相应的 agent 关掉。收下的在结果分支，没收的分支、目录、没提交的改动原样留着。
- `close`：关掉本场的 agent。某个人的目录干净、里面的提交都在结果分支里，才删目录；分支的提交都在结果分支里，才删分支。不用 `--force`，不碰结果 worktree 和结果分支。
- `close` 返回的 `kept` 改成两列：

```json
"kept":{"worktrees":[{"member":"codex","path":"/work/trees/p5-263.codex","message":"有没提交的改动"}],
        "branches":[{"n":5,"name":"p5-263.5"}]}
```

- 邮差中途没了：照旧显示 `lost`，能看，只能 `stop` 再 `close`。

## 不变的

不套沙箱，主仓库工作区只在结束时对比，写进 `repo_changes`，只报不拦。`questions`、`consult`（整场最多 3 问）、催活、结论四节、结束时通知开场者一次，都照现在。

## 对 paddock 的影响

- 任务弹框去掉拆法和 `--check`，改看 `kinds` 的 `build`。
- `ask` 有值就变黄、响一次铃，按场号加 `n` 去重。成员 `needs_you`、整场结束照旧。
- 两边谁先装都行：缺了对方的新字段，都当成不支持分工写。
