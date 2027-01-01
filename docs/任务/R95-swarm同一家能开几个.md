# 任务：swarm 开场名单：种类、模型、强度、几个，都由用户定

2027-01-01，ranch/main 记，paddock/main 转来。原来只做数量，当天用户又提了模型、强度和 pi、omp，合成一份名单。草稿，未派；排在 R91 之后，什么时候派由用户定。
依赖：R91
优先：高

## 用户原话（2027-01-01，在 paddock 那边）

- 「现在每场的agent每种只能有一个。你觉的合适吗？还是说每种agent的数量是可以定义的？」
- 「现在能选数量，但是model和effort呢？」
- 「agent的数量以及agent的种类以及第二条的model和effort，主控是否可以先决定，然后有一个默认的（主控经过思考后的结果）」
- 「omp，pi现在是否可以派进去？」

## 要的结果（用户看过）

1. 名单里一行一种配置：种类、模型、强度、几个。同一种能有几行，例如两个 Opus high 加一个 Sonnet。
2. 模型、强度不写就是那一家的默认；什么都不写时和现在完全一样。
3. 组长能选模型和强度，种类先固定 Claude Code。
4. pi、omp 能参加。各真开一场，确认能留言、能被叫、能收场。
5. 能参加的有哪几家由公开命令给出，paddock 不写死。
6. `show` 里看得到每个成员用的模型和强度。
7. 参加的一共 2 到 10 个，组长另算。上限只写在一处，名单格式不限死人数。

## 格式

**短写法**（用户已定）：`--with claude:2,codex`。不写数量就是 1；同一个名字写两遍照旧报错；都用各家默认的模型和强度。

**完整写法**（主控提议，等用户定）：`--roster <文件>`，`-` 是从标准输入读，和 `--with` 二选一。

```json
{"members":[
  {"kind":"claude","model":"opus[1m]","effort":"high","count":2},
  {"kind":"claude","model":"sonnet"},
  {"kind":"codex"}],
 "leader":{"model":"opus[1m]","effort":"high"}}
```

- `model`、`effort` 不写就不给那一家带参数；`count` 不写是 1；`leader` 整个可以不写。
- 名字按种类从上往下编号：上面是 `claude`、`claude-2`、`claude-3`、`codex`。corral 里是 `swarm/<场>/claude-2`。
- 不认识的字段、种类、这一家不能选的强度、人数不对，都报用法不对，退出码 2，一个 agent 都不开。模型名不查，照原样交给那一家：写错了要等它开口才知道，那一家会显示 `failed`。

**能参加哪几家**（主控提议）：`ranch swarm kinds`

```json
{"ok":true,"min":2,"max":10,"kinds":[
 {"kind":"claude","efforts":["low","medium","high","xhigh","max"],"model_list":false},
 {"kind":"canter","efforts":null,"model_list":false},
 {"kind":"omp","efforts":["…"],"model_list":true}]}
```

- `efforts` 是 `null` 就是不能选。`min`、`max` 也从这里给，以后放宽只改 ranch 一处。
- `model_list` 是 `true` 的，`ranch swarm models <种类>` 给出 `{"ok":true,"models":[{"id":"…","efforts":[…]}]}`，没有按模型分的强度时 `efforts` 是 `null`。要联网，打开选单时才问，不要轮询。
- 旧版 ranch 没有 `kinds`，退出码 2：paddock 照现在的四家、每家一个来。

**`show` 的成员**加 `kind`、`model`、`effort`，后两项是开场时写的，没写是 `null`（默认）。实际用的是哪个模型，`corral transcript` 能查。

## 要做的

- 各家的启动参数收在一处，现在写死在 `corral.rs` 的 `start` 里。
- `@` 认整个名字：写 `@claude-2` 不会叫到 `claude`。现在 `postman.rs` 的 `discussion_turn` 用 `contains("@claude")`，会叫错。
- 「每 3 条叫一次组长」和「连着 3 次没人说就收场」改成「人数的一半，至少 3」（用户已定）：6 个人以内不变，10 个人是 5。过目 4 分钟、讨论时一次只叫一家都不改。理由见文末。

## 各家怎么选（2027-01-01 看 `--help`，没真开 agent 试过）

| 种类 | 模型 | 强度 | 模型列表 |
| --- | --- | --- | --- |
| claude | `--model` | `--effort` low 到 max | 没有，paddock 用自己的那份 |
| codex | `-m` | `-c model_reasoning_effort=…` | `codex debug models`，只是调试命令；paddock 用自己的那份 |
| agy | `--model` | `--effort` | `agy models`，模型名里已带强度（`gemini-4-neon-high`），和 `--effort` 一起写听谁的，要实测 |
| pi | `--model` | `--thinking` | `pi --list-models` |
| omp | `--model` | `--thinking` | `omp models --json`，带每个模型能用的强度 |
| canter | `--model` | 没有 | 没有，手填 |

pi、omp 免确认的启动命令照派活表：`pi`、`omp --approval-mode yolo`。

## 主控建议顺手修的（R91 审查提的，等用户定）

- 通知开场 agent：追问没谈成时写明；没人追问时用回原来那句「已结束」。
- `ask --help`、只写场号忘了写问题，报用法，不要真的开一轮。

## 对 paddock 的影响

兼容新增，不写名单时不用动。界面在 P5-275 里做。

## 不做

- 换组长的种类，或不要组长。改默认的次数和时长。存常用搭配。超过 10 个（R97）。

## 怎么算做完

派之前由用户定。

## 人多以后几条规矩的依据（2027-01-01 读代码，对照 `261231-1` 那一场的时间；没用多人场试过）

- 过目不是一次只叫一家，`next` 里会接连叫还没过目的。那一场三家的过目留言前后只差 3 秒，最慢的一家再晚 20 秒，4 分钟够。
- 讨论中平均约 15 秒一条。10 个人、每人 4 条、连组长约 40 次，十来分钟，在默认 20 分钟以内。
- 每 3 条叫一次组长，10 个人时组长说话会比谁都多。
- 第一轮没说的也算进「连着没人说」，10 个人里最后 3 个没说，就会跳过讨论直接写初稿。
