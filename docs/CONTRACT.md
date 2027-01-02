# corral 公开约定：ranch 的新增

corral 的基础约定（命令、参数、JSON 输出、退出码、`~/.corral` 格式）仍以原 corral 仓库 `6923da1` 的 `docs/CONTRACT.md` 为准（`corral guide` 也这么指）。这里写 ranch 在它之上新增、给前端用的部分；以前的新增（`pause`／`resume`、`paused` 字段）在 `docs/DESIGN.md` §6 和 `crates/corral/README.md`。

前端读这里写的字段，遇到没写的字段要忽略，遇到不认识的取值（比如 `hooks`、`status` 的新值）要能显示、不报错。

## `corral transcript`（R71、R73、R74、R76、R77、R78、R80、R83）

`corral status NAME`、`corral wait NAME` 的状态对象（含超时）增加 `supports`，例如 `{"transcript":true,"answer":false,"steer":true}`。`transcript` 表示这一家接了读会话，目前有 Claude Code、Codex、pi、omp、agy 和 canter。`answer` 表示这一家接了 `corral answer` 且正在运行的 pen 也支持，目前只有配新版 pen 的 canter。`capabilities.answer` 仍只说明 pen 有没有这个接口，含义和值都不变。

`supports.steer`（R75）是布尔值。这一家支持干活时插话且 pen 报 `capabilities.steer:1` 时为 `true`，目前有 Claude Code、Codex、omp 和 canter。pi、agy、Kimi、amp 和未知种类为 `false`。这个字段不判断此刻能否送入。旧 pen 可能有插话接口但还没接 canter 的公开 input 接口，这时 canter 也会给 `true`，真正插话仍可能报 9 `unsupported_steer`。调用方照旧处理退出码 9，遇到没有该字段的旧版命令也沿用原处理。

以下命令只读主会话，在 agent 所在机器上运行，本地和经 ssh 调用一样。成功时退出码 0，标准输出一行 JSON。只在查询时读取，不另存会话，不记正文到日志。原文、命令、参数和输出可能含私人信息。

```text
corral transcript NAME [--limit N]
corral transcript NAME --after CURSOR [--limit N]
corral transcript NAME --before CURSOR [--limit N]
corral transcript NAME --item ID
```

前三种返回相同格式的列表。`N` 默认 50，范围 1 到 200。下面是示意，编号和游标只供原样传回。

```json
{"ok":true,"name":"demo/main","instance":"8a99340f6a6f","session":"demo-session","reset":false,
 "model":"claude-opus-5-6","effort":"high",
 "items":[
  {"id":"u1","kind":"user","at":1798340122.05,"text":"跑一下测试","truncated":false,"images":0},
  {"id":"t1","kind":"thinking","at":1798340125.1,"seconds":2.4},
  {"id":"a1","kind":"assistant","at":1798340125.99,"text":"好。","truncated":false},
  {"id":"c1","kind":"tool","at":1798340126.02,"tool":"Bash","action":"run","target":"cargo test",
   "truncated":false,"status":"running","seconds":null,"added":null,"removed":null}],
 "after":"…","before":null,"more":false}
```

**当前模型和强度（R83）**

三种列表最外层都有 `model`、`effort`，`--item` 不加。两项都是记录里的原字符串，读不到的那项给 `null`，还没有会话文件时两项都为 `null`。不从标签或启动参数推断。即使 `--after` 没有新条目，或 `--before` 翻到很早的页，也给查询时的当前值。单独改设置不产生条目，不触发 `reset` 或 `more`。

| 来源 | 取值和更新时间 |
| --- | --- |
| Claude Code | 最近一条有模型的主线 assistant 的 `message.model` 和同行顶层 `effort`。跳过 `<synthetic>` 和 `isApiErrorMessage`，同行缺强度就给 `null`。`/model` 后等下一次回复写入才变 |
| Codex | 最近一条 `turn_context` 的 `payload.model`、`payload.effort`，到下一轮写入才变。退回后新文件里还没有时，沿旧文件保留的部分找 |
| pi | 当前分支最近的 `model_change.modelId`、`thinking_level_change.thinkingLevel`，各自写入时更新 |
| omp | 同 pi，模型读 `model_change.model`，保留前缀。这一支没有切换记录时，用最近一条助手回复的 `provider` 和 `model` 拼成 `provider/model` |
| agy | 最近一条未退掉的 `PLANNER_RESPONSE` 写下的 `model`，强度在模型名里，`effort` 一直为 `null` |
| canter | 建会话和改设置时写 `session.updated`。取文件里最后一条的 `settings.model`、`settings.reasoningEffort`，回退对话不影响 |

**翻页与更新**

- 不带游标取最后一段。刚启动还没有会话时，`session` 为 `null`，`items` 为空。每段总是从旧到新，`at` 是 Unix 秒，可以有小数。`id` 在会话中唯一，条目更新时不变。
- 用最早一页的 `before` 向前翻，值为 `null` 表示已到头。另存最新的 `after` 用来轮询，往前翻时保留轮询位置。
- `--after` 给新条目和变了的旧条目。按 `id` 整条替换，没见过的按会话顺序插入。没有变化时 `items` 为空。`more:true` 表示还有增量要取，带返回的 `after` 继续。工具有结果、没有结果但这一轮已结束、命令补了输出，都可能重发原条目。已展开的细节也要重新取。
- 换会话（含 `/clear`、`/resume`）、退回旧提问、同名 agent 重开、文件变短或游标与记录对不上时，`--after` 和 `--before` 都给 `reset:true` 和当前会话最后一段。清掉原有条目、细节和两个游标，从这段重新开始。被退掉的条目不再给。压缩前的内容仍能往前翻到。

**条目**

| `kind` | 其余字段 |
| --- | --- |
| `user`、`assistant` | `text` 原文、`truncated`。用户插话也算 `user`，粘贴内容只去掉外包标签和 Claude Code 随标签加的换行。Codex 的异步提问回复仅在整段标签和 JSON 数组都符合格式时提取 `answer`，多项按顺序换行连接，其他原文照给。`user` 另给 `images` 张数，不返回图片内容 |
| `thinking` | `seconds` 为思考秒数，不知道为 `null`，不给正文 |
| `tool` | `tool` 为原名。`action` 为 `read`、`edit`、`run`、`agent`、`other`。`target` 是路径、命令或 `null`，`truncated` 表示是否截短。`status` 为 `running`、`ok`、`failed`（含拒绝）、`unknown`（一轮已结束但没结果）。有结果才给耗时 `seconds`，否则为 `null`。`added`、`removed` 是改文件增删的行数，算不出或不属 `edit`（包括用命令改文件）时为 `null` |
| `command` | `source` 为 `shell`（用户的 `!` 命令和 omp 的 `$` 命令）或 `slash`（`/` 命令）。`text` 不带标签和命令前缀 `!`、`$`，保留斜杠和参数，另有 `truncated`。输出合在同一条的细节里 |
| `event` | `event` 为 `compacted`、`interrupted`、`error`。出错的 `text` 给原因，其他为 `null` |
| `other` | 不认识的会话内容，`text` 为 `null`。无关的内部行、坏行跳过，末尾没写完的一行留到下次 |

**按编号取细节**

`--item ID` 返回 `ok`、`name`、`instance`、`session`、`item`、`detail`。`item` 和列表里的条目相同。`detail` 的 `input` 是调用参数的 JSON 文字，`output` 是结果文字，`changes` 是改动数组，每项有路径 `file` 和改动前后的 `old`、`new`。没有的值为 `null`。用户命令只提供输出。列表里截短的消息另给 `detail.text`。每段文字（`input`、`output`、`old`、`new`、`text`）形如 `{"text":"…","truncated":false}`。

列表文字每条最多 64 KiB，`target` 最多 4 KiB，细节每段最多 256 KiB，按完整 Unicode 字符截取，截短时 `truncated:true`。一次输出约 2 MiB 以内，列表装不下时少给几条，按相应方向继续翻。单条细节经 JSON 转义后仍超限时，每段上限降到 64 KiB。工具把过长的输出另存到文件时，只给会话记录里的部分并标明截短。

**错误和限制**

- 不支持读会话退出 9、`unsupported`。会话文件读不了退出 1、`transcript_unreadable`。编号不在当前会话退出 1、`item_not_found`。游标格式错误、参数冲突或条数越界退出 1、`usage`。agent 不在运行照旧退出 2、`not_found`。
- Claude Code 一段文字说完才写入，退回要到下一句写入才看得出。工具用时包含等批准的时间。子 agent 自己的会话不在里面。记录格式由各家内部使用，升级后可能需要跟着适配。
- Codex 在工具刚开始时给调用名，能直接读出命令就给 `target`，否则为 `null`。第一条完成记录沿用调用编号，可能变成具体命令或文件。其余条目各有编号，一次改几个文件就分几条。调用已返回但还没有完成记录时先给调用本身的结果，后台命令晚到仍按原编号更新。用时取条目的起止时间，是否含等批准的时间未验证。
- Codex 能读用户的 `!` 命令，读不到 `/` 命令。更新文件时 `old`、`new` 只含记录里的改动片段。`FileChange` 只有成功才给行数和片段，失败时 `added`、`removed`、`changes` 都为 `null`。退回后下一次提问才换文件，仍能翻到旧文件中保留的部分。旧文件缺失、已压缩或很旧的会话没有相应记录时，只能翻到能读的地方。
- pi 刚启动或刚 `/new` 时已有会话编号，列表为空。发出第一句、文件出现后，用之前的游标查询会收到一次 `reset:true`。只在默认目录 `~/.pi/agent/sessions` 下按编号找文件。会话放在别处或用了 `--no-session`，跑完一轮仍找不到就报 `transcript_unreadable`。
- pi 的并行工具要等最慢的跑完才一起更新，各自的用时取自 `durationMs`。旧记录可能没有工具用时，思考也没有用时，均给 `null`。`edit` 和 Codex 一样只给改动片段。`write` 整个写入文件，只给新内容，`old`、`added`、`removed` 都为 `null`。
- pi 能还原 `/skill:名字 参数`，提示词模板只看得到展开后的全文。`/tree`、`/compact` 等命令本身没有记录。退回要等分支摘要或下一条记录写入才看得出。自动重试中的失败不显示，只有这一轮结束后仍未恢复的最后一次失败才给 `error`。
- omp 只在 `~/.omp/agent/sessions` 下按编号找文件。新会话没有对话时给空列表，跑完一轮仍找不到文件才报 `transcript_unreadable`。退回要等下一条记录写入才看得出。`/new`、`/fork` 换会话。自动压缩、自动重试等可能重写文件，导致额外一次 `reset:true`，条目的 `id` 也可能变。
- omp 并行工具一起返回，各自的用时按实际起止时间算，缺记录给 `null`。思考没有用时。`write` 和 pi 一样只给新内容，不给行数。写到 `xd://` 算 `other`，没有文件改动。
- omp 的 `edit` 按结果中的差异数行，片段去掉行号。旧写法沿用参数里的路径。新写法在跑时 `target` 为 `null`，结果回来后每个文件一条，第一条沿用调用编号。路径取自结果，全失败且结果没有路径时取参数中 `@@:open` 后的路径，取不到给 `null`。状态按文件算，只改成一部分的文件标为 `failed`，仍给实际改动的行数和片段。全没改成的文件行数和 `changes` 为 `null`。
- omp 读到插话时才写入，`at` 是读到的时刻。插话可能让命令转到后台，这时工具先显示完成，真正跑完另有一条 `other`。能还原 `/skill:名字 参数`，看不到 `/new`、`/compact` 等命令本身。打断、压缩和重试后的最终错误与 pi 相同。
- agy 按会话编号读 `~/.gemini/antigravity-cli/brain/<编号>/.system_generated/logs/transcript_full.jsonl`。没有对话时给空列表，跑完一轮仍找不到文件报 `transcript_unreadable`。用户正文只去掉 `<USER_REQUEST>` 包装和首尾各一个换行。技能命令、插话都是 `user`。插话读到时才写入，`at` 是送出时刻，可能早于前一条。
- agy 一步的思考、文字和工具调用一起写入，思考用时未知。工具结果按调用顺序写入，用时取结果里的起止时间，精确到秒。后台命令的完成或取消通知按原编号更新状态、用时和输出，没有时长给 `null`，没有通知则本轮还在跑时给 `running`，结束后给 `unknown`。系统消息本身不显示。
- agy 的 `edit_file` 按结果里的增删数给行数，`changes` 按参数顺序给每处改动的前后片段。`write_file` 无法区分新建和覆盖，只给新内容，不给行数。失败都不给行数和片段。
- agy 退回后到下一句写入才重置，压缩后仍能翻到前面的内容。重试只显示这一轮结束后未恢复的最后一次错误。工具或文字被打断时给一条 `interrupted`，保留已写入的半段文字。仅在思考时打断可能没有记录。Esc 后可能收不到结束钩子，查状态时靠屏幕上的打断提示识别，没认出仍是 `working`，见「被人打断的一轮」。`/clear` 后发下一句才换会话，`/fork` 不报会话开始，状态和聊天仍停在原会话。
- canter 按公开会话文件的 `transcriptPath` 读主会话。旧版没有这个字段时要用新版 canter 重开。文件不在或 `sessionId` 与主会话不符也报 `transcript_unreadable`。`/new` 后两个编号可能短暂不同，下次再读。换会话、回退对话和撤回会重置，单独回退文件不重置。撤回的轮不留打断提示。
- canter 的插话交给模型时才显示。用户文字按片段换行连接，审查轮第一条显示审查标题。技能名没有公开记录，只给文字和图片数，两者都没有时给 `other`。模型消息和思考只读完成行，保留打断的半截回复。思考只取 `durationMs`。压缩成功才显示，后台通知不显示。
- canter 的工具沿用第一次开始的编号，第二次开始更新参数和计时起点。只有完成行时用时未知。有开始和完成行时，命令优先取 `durationMs`，其余取完成和开始的时间差。查询和抓取网页的 `target` 分别是查询词和网址。用户的 `!` 命令给 `command`。后台更新按原编号重发，状态和用时取后台记录，结束但没有退出码时为 `unknown`。输出只含转后台时的一段，标为截短。
- canter 改多个文件时按完成记录每个文件给一条。只有成功才给行数和改动片段。差异中间被截掉时不给行数，`changes` 的 `old` 和 `new` 都标为截短。失败也可能已经改了一部分。打断时工具自己的失败照报，另给整轮的 `interrupted`。
- 对 paddock 是兼容新增。按 `supports` 判断可用功能，旧版没有这个字段就只显示终端。旧版列表没有 `model`、`effort` 时，paddock 可退回标签。更新查询命令后旧游标最多多一次 `reset:true`，已开着的 Claude Code、Codex、pi、omp、agy 和带 `transcriptPath` 的 canter 也能读，不用换 helper。

## `corral quota`（R68）

不带参数。一次返回本机已有的额度，不等网络。标准输出一行 JSON，退出码 0。固定按 Claude Code、Codex、agy 的顺序列出，某一家读不到不影响另外两家。下例数字为示意。

```json
{"ok":true,"now":1798290000.0,"providers":[
  {"name":"claude","reason":null,"windows":[
    {"id":"five_hour","group":null,"minutes":300,"used_percent":42.0,"resets_at":1798293264,"at":1798289940.0},
    {"id":"seven_day","group":null,"minutes":10080,"used_percent":17.0,"resets_at":1798686064,"at":1798289940.0}]},
  {"name":"codex","reason":"no_data","windows":[]},
  {"name":"agy","reason":null,"windows":[
    {"id":"gemini-weekly","group":"Gemini Models","minutes":10080,"used_percent":null,"resets_at":null,"at":1798200000.0}]}
]}
```

- `now` 是查询所在机器的当前时间。`at` 是这份额度的取数时间。两者都是 Unix 秒，可以有小数，前端可用两者之差显示多久前取得。
- `windows` 只列来源给出的窗口，数量和长度可变。`id` 用 Claude 的窗口名、Codex 的 `primary` 或 `secondary`、agy 的桶名。`group` 是 agy 的模型组名，其他两家为 `null`。`minutes` 是窗口长度，认不出为 `null`。
- `used_percent` 是已用百分比（0 到 100），agy 由剩余比例换算。`resets_at` 是重置的 Unix 秒。未知的字段为 `null`，不能当成 0。仅在已知时用 100 减去已用百分比得到剩余百分比。
- 每个窗口单独作废。`now >= resets_at` 时，`used_percent` 和 `resets_at` 一起变为 `null`。没有重置时间时，在 `now >= at + minutes × 60` 时作废。窗口和原来的 `at` 保留。系统时间回调后，Claude 和 agy 缓存中 `at > now` 的窗口也作废，未来的时间不会阻止 Claude 存新数或 agy 重新取数。
- 有窗口时 `reason` 为 `null`，包括全部作废的情况。没有窗口时为 `not_installed`（在 PATH 的绝对目录中找不到程序）、`no_data`（尚未取得额度）或 `failed`（取数失败或格式不认识）。

**更新和限制**

- Claude Code 由新版 `corral start` 在启动时接入已有状态行。按工作目录的真实路径查找 Git 仓库，先查主仓库根的 `.claude/settings.local.json`，即使从工作树或子目录启动也一样。主仓库根是用户主目录且工作目录在别处时，跳过这一处。再依次查工作目录的 `.claude/settings.local.json`、`.claude/settings.json` 和用户的 `$CLAUDE_CONFIG_DIR/settings.json`（默认 `~/.claude/settings.json`）。遇到 Git 标记却认不准主仓库根、没有状态行、设置读不明白、用户自己带 `--settings` 或 `--setting-sources` 时不接。
  - 查主仓库根时运行的 `git` 没有单独的超时限制，若它卡住，`corral start` 也会一直等。
  - 只在本次启动的 `--settings` 里加命令，把原样输入交给原命令，不改配置。存数在后台同时跑，不占状态行输出。缓存锁最多等约 0.2 秒，helper 超过 1 秒就放弃这次。没有订阅额度、还没收到第一次回复、目录未信任、墙内不能写缓存时都可能取不到。
  - 从本会话记录末尾最多 1 MiB 取主会话助手回复时间。只认有 `message.stop_reason` 的完整回复，出错记录只认 HTTP 429。回复时间必须晚于这个 agent 当前会话最近一次 `SessionStart`，读不到事件或核对不上会话时不更新。切换权限模式、打断或 `/resume` 到另一会话不会给旧额度换上新时间。多会话只保留时间最新的一份，停止 agent 后仍可查。
  - 回复紧跟着工具结果到达时，旧额度可能先按新回复的时间存入缓存，随后同一时间的新额度会被跳过，显示可能落后一次回复。
- Codex 读 `$CODEX_HOME/sessions`（默认 `~/.codex/sessions`）里的本机会话，包括在 corral 之外开的。按日期从近到远最多检查 4096 个目录项，在其中最近修改的 8 份记录各读末尾最多 64 KiB，取最后一条带额度的 `token_count`，再按事件时间取最新的一份。没有订阅额度、记录超出范围或格式变化时可能取不到。
- 没有 agent 在跑时 Claude 和 Codex 不更新。在手机、网页或其他电脑用掉的额度，要等本机下一次收到带额度的回复才看得到。换了账号分不清，可能还显示上一个账号的数。
- agy 未安装就报 `not_installed`。首次查询或距上次尝试已满 10 分钟时，先返回缓存，由后台运行一次 `agy usage --json`，下次查询可见结果。并发查询不重复取，没人查就不取。agy 用自己的登录联网，15 秒超时。成功时 `at` 取收到结果的时间。失败时保留上次成功的窗口和原时间，没有可用窗口时报 `failed`，10 分钟后再试。

**兼容和部署**　Claude 和 agy 的缓存放在 `$CORRAL_HOME/.quota/`（默认 `~/.corral/.quota/`，目录 0700、文件 0600），不存状态行原文、会话内容或登录凭证。旧版 corral 忽略这些文件。部署时还要把共用 `.runtime/helper` 换成新版，单切 CLI 不会更新仍可用的旧 helper。helper 断链、版本旧或存数失败时原状态行照常运行。部署前已开的 Claude 需重开才会接入。

对 paddock 是兼容新增，现有调用不变。在自己的任务里接 `quota`，可每分钟查一次。旧版 corral 报 `usage`、退出码 1，前端当作额度未知。

## 出错停下的一轮（R63）

`corral status NAME` 和 `corral wait NAME` 的状态对象（含超时）增加只读字段 `failure`。只有状态为 `idle` 且认出最近一轮出错停下时才给原因，其他情况都为 `null`。示例如下。

```json
{"state":"idle","last_event":"StopFailure","interrupted":false,"failure":{"category":"limit","message":"You've hit your usage limit.","truncated":false,"at":1798266719.4}}
```

- `at` 是结束事件的 Unix 秒数。下一次 `UserPromptSubmit` 或切换主会话清空原因。仅关闭空闲时的对话框不会清掉它。
- `wait` 照常等状态稳定，出错停下返回 `result:"idle"`、退出码 0。`send --after` 照常送提醒。暂停、打断和超时规则不变。
- `corral reply NAME` 仅在 `status` 给出原因时附上同一个 `failure`。原来的 `text` 和 `at` 保留，可能来自上一轮。没有可读回复时仍报 `no_reply`、退出码 1，也会附上原因。不能凭旧回复里的 DONE 判断这一轮完成。
- `corral history` 的段仍只记状态、时间和事件名，不给原因。Codex、pi、omp 被识别为出错停下时，进入 `idle` 的事件为 `StopFailure`。

**类别和说明**

优先采用来源明确给出的类别或 HTTP 状态码，只有文字或错误名不认识时按报错文字归类。只在确认失败后才分类，单凭文字、工具出错、断流重试或静默不会结束一轮。

| `category` | 含义 | HTTP 状态码 | 典型文字 |
| --- | --- | --- | --- |
| `limit` | 限额、限速、欠费 | 402、429 | usage limit、too many requests、额度不足 |
| `auth` | 登录、凭证或权限问题 | 401、403 | unauthorized、permission denied |
| `network` | 连不上、断开、超时 | 408、504 | connection refused、stream disconnected、timeout |
| `server` | 服务端出错或过载 | 其余 5xx | server error、overloaded |
| `request` | 请求被拒、上下文过长、找不到模型、违反规定 | 其余 4xx | bad request、prompt is too long、model not found |
| `unknown` | 确认已失败，原因不明 | — | 没有说明或无法归类 |

`message` 只取报错第一行，没有文字给 `null`。对任意 `协议://` 形式的网址，去掉账号密码和从 `?` 或 `#` 开始的内容。名称以 `key`、`token`、`secret`、`password` 结尾时（不分大小写），用 `=` 或 `:` 给出的值换成 `[已隐去]`。这包括 `api_key`、`x-api-key` 和连写的 `apiKey`、`accessToken`、`clientSecret`，保留 `max_tokens: 5000`。`sk-…`、`Bearer …`、`Basic …`、`AKIA…`、`glpat-…` 和连续至少 32 个字母、数字或常见令牌字符的串也这样处理。处理后保留前 200 个 Unicode 字符，首行超过这个长度才标 `truncated:true`，其余为 `false`。这些规则无法识别所有敏感内容，显示和转发时仍要当作可能含私人信息的文字。

**各家的依据和限制**

| 程序 | 什么时候算出错停下 | 原因从哪里来 |
| --- | --- | --- |
| Claude Code | 主会话的 `StopFailure` 钩子 | `error` 中的 `rate_limit`、`billing_error` 归 limit，`authentication_failed`、`permission_denied`、`cloud_credential_error`、`account_on_hold`、`oauth_org_not_allowed` 归 auth，`server_error`、`overloaded` 归 server，`invalid_request`、`model_not_found`、`max_output_tokens` 归 request。说明取 `last_assistant_message`，旧钩子只有文字。 |
| Codex | 0.180.0 出错时不跑 `Stop` 钩子。本轮没收到 `PermissionRequest` 时，从本次输入后的 `event_msg / task_complete` 认出 `error` 对象，用记录时间 | `error.codex_error_info` 的 `usage_limit_exceeded`、`rate_limit_exceeded`、预算或消费限额归 limit，`unauthorized` 归 auth，`internal_server_error`、`server_overloaded`、`flex_unavailable`、`policy_capacity_unavailable` 归 server，`bad_request`、`context_window_exceeded`、`model_not_found`、明确的策略拒绝归 request。连接或流错误优先按 `http_status_code` 分，无状态码归 network。`other` 按 `error.message` 分。 |
| pi | 等 `agent_settled`，最后一条 assistant 的 `message_end` 带 `stopReason:"error"`。`aborted:true` 优先算打断 | 取 `errorMessage`。重试过程中的错误消息不结束这一轮，后续 assistant 会替换判断。 |
| omp | `agent_end` 没有 `willContinue:true`，最后一条 assistant 的 `stopReason:"error"`。打断仍按 R25 | 先看 `errorStatus`、`errorId` 中的 HTTP 状态码或明确标志。UsageLimit 归 limit，AuthFailed、OAuthExpiry 归 auth，Timeout 归 network，ContentBlocked、ContextOverflow、PayloadRejected 归 request。其余按 `errorMessage` 分。 |
| amp | 插件收到 `agent.end` 的 `status:"error"`，照旧写 `StopFailure` | 接口没有原因，给 unknown 和 `message:null`。 |
| agy | `Stop` 的 `terminationReason:"ERROR"` | 按钩子的 `error` 文字分。没有结束钩子时无法识别。 |
| Kimi | 主会话 wire 的 `turn.ended` 为 `failed` 或 `blocked`。仅收到 `StopFailure` 钩子不结束主轮 | 钩子的 `error_type` 和 `error_message`。按错误名（如 RateLimitError、AuthenticationError、APIConnectionError）或文字分。轮号明确且不符时不用，缺少轮号时不能完全区分同会话的子任务。钩子未到时先给 unknown。 |
| canter | `turn.completed` 为 `failed` 后等 `session.status idle`，续跑只看最后一轮。`session.status error` 也沿用 `StopFailure` | 按 `turn.error.message` 分。只有笼统说明或没有本轮错误详情时归 unknown。 |

Claude Code 的子代理会沿用主会话号。新版 helper 忽略输入带 `agent_id` 的 `StopFailure`，其余写入的 `StopFailure` 带有 `failure` 字段。即使先前已收到 `Stop`，也能认出钩子要求继续后发生的失败。旧 helper 写出的事件没有 `agent_id`，主轮还在进行时无法区分子代理和主会话的失败。主会话已经 `idle` 且本轮已结束时，只忽略旧 helper 写出的、不含 `failure` 字段的 `StopFailure`。

Codex 以主会话最近一次 `SessionStart` 给出的非空路径为准。退回旧提问重新编辑后，即使会话号不变，也会换用新文件。其他钩子只在路径缺失时补上，以免子代理覆盖它。本轮没弹过批准框时，若本轮尚未结束或状态为 `working`、`blocked`，就查询记录。非阻塞打开普通文件，检查末尾最多 64 KiB，遇到后续新轮次、正常结束、打断或不完整的尾行就不沿用旧错误。候选记录的 UTC 毫秒时间必须严格晚于最近输入，再从同一文件开头最多 1 MiB 读首行 `session_meta` 核对主会话。路径缺失、读不到、格式或时间不符合时保留原状态，下次查询再看。无人查询就开始下一轮，或旧版重建了缓存，历史可能缺少前一轮从会话记录推断的空闲段。若出错后执行 `/compact` 等操作又写入了不带错误的 `task_complete`，旧版重建缓存后，状态也可能从 `idle` 变回 `working`。

Codex 自最近一次输入（`UserPromptSubmit`）起只要弹过批准框（`PermissionRequest`），这一轮就不再从会话记录认出错停下。子代理的批准框可能还开着，误报空闲会让 `send` 把回车送进框里。自动审查代批的也算弹过。即使先认出了错误，之后弹框也会报 `blocked`，再来工具钩子会报 `working`，两种状态的 `failure` 都是 `null`。和 R63 之前一样，出错后可能一直停在这两种状态之一。新输入或切换主会话后重新判断。`--yolo` 不受影响。

上面这条有一个已知缺口（用户 12-26 定不改）：没关批准、又用旧版子代理机制的模型（按 0.180.0 源码是 `gpt-5.6-luna`、`gpt-5.5`），一个子代理的批准框还开着时，主会话再派出另一个子代理，派给它的第一句话会被当成主会话的新输入。主会话随后出错，仍会报 `idle`，这时 `send` 可能把回车送进框里，等于同意。`gpt-6` 各款和 `--yolo` 不受影响。

omp 19.8.14 决定自动重试时会给扩展发 `willContinue:true`，这种事件不结算。仍保留原来的 0.25 秒延迟，对符合原有可重试文字的错误等 2.5 秒，期间新的 `agent_start` 取消待定结束。若其他版本未给续跑标记且延迟过后才重新开始，现有采集器无法区分，可能提前报结束。

**兼容和部署**

- `events` 仍是 v1/v2，只加可选信息。新增的错误说明在写入事件和缓存前已处理，Claude 的失败事件中原有的 `last_assistant_message` 也只留处理后的内容。不会改写旧文件。pi、omp 采集器仍原样记消息。内部 `cursor` 从 11 升到 12，新旧版轮换时各自重放事件。
- 查询命令、`wait` 和提醒进程要用新版。已在跑的 Codex 不用重开，沿用 R24 起钩子记录的会话路径。pi、omp、amp 也不用重开，采集器和插件不用换。旧版已启动的等待或提醒仍按旧规则判断。
- 要拿到新钩子提供的原因，Claude Code 需把对应 `CORRAL_HOME` 的共用 `.runtime/helper` 切到新版，切好不用重开。只切 CLI 不会更新可用的旧 helper。agy、Kimi 如果启动时的 `CORRAL_HELPER` 指向共用链接，随链接更新，否则要重开。canter 的翻译在 pen 中，要重开或用新版 `corral upgrade`。旧钩子和旧 pen 没有提供的原因无法补回。
- 对 paddock 是兼容新增，现有调用不用改。要显示原因可在自己的任务里读 `failure`，旧版缺字段按 `null` 处理。

## `corral start` 修复断掉的共用 helper（R62）

启动时，若当前 `CORRAL_HOME` 的 `.runtime/helper` 链接还在，指向的程序却已不存在或不可执行，`start` 会原子换成正在运行的这份 `corral`。agent 照常启动，成功结果的 `warnings` 数组多一条提示，写明原目标、原因和新目标。已在跑且使用这个链接的 agent 不用重开，后续钩子就能继续记事件。

链接指向可执行的旧版时保留原样。没有链接时照旧创建。这两种情况都不加提示。`corral upgrade` 行为不变。沿用已有的 `warnings` 字符串数组，paddock 不用动。

## `corral history [--since <Unix 秒>]`（R61）

只读查询，一次给出最近 24 小时内运行过的 agent 和各自的状态段，包括已停止或自行退出的。成功退出码 0，标准输出一行 JSON。下例为便于阅读换了行。

```json
{
  "ok": true, "now": 1798262702.8, "oldest": 1798176302.8,
  "agents": [{
    "name": "paddock/dev-overview-1", "instance": "4de6904848c5",
    "kind": "claude", "cwd": "/work", "labels": {"task": "P5-216"},
    "started": 1798260253.2, "started_by": {"name": "paddock/main", "instance": "b0c78222058f"},
    "ended": null, "ended_estimated": false,
    "segments": [
      {"state": "starting", "start": 1798260253.2, "end": 1798260254.0, "event": null},
      {"state": "idle", "start": 1798260254.0, "end": 1798260255.0, "event": "SessionStart"},
      {"state": "working", "start": 1798260255.0, "end": 1798260900.1, "event": "UserPromptSubmit"},
      {"state": "idle", "start": 1798260900.1, "end": null, "event": "Stop"}
    ]
  }]
}
```

- 时间都是 Unix 秒，可以有小数。`now` 是执行命令的机器的当前时间，供前端对齐远程时间。`oldest` 是 `now` 往前 24 小时。不传 `--since` 或传得更早时，从 `oldest` 查起。参数无效报 `usage`，退出码 1。
- 按段的结束时间筛选，恰好在查询起点结束的段不返回。跨过起点的段完整返回，`start` 可以早于 `oldest`。每个实例最多保留最近 1000 段，按时间先后给出。仍在继续的段即使两天前就开始了也保留。没有重叠段的实例不列。
- 每次运行一条，按 `instance` 区分。同名重开各有一条，原地 `upgrade` 或 `recover` 后仍是原来的一条。`name`、`kind`、`cwd`、`labels`、`started`、`started_by` 含义同 `ls`，调用者不明时 `started_by` 为 `null`（见 R60）。
- 还在跑时，`ended` 和最后一段的 `end` 都为 `null`。退出后两处都给出 `exit.json` 的时间。以上两种情况 `ended_estimated` 都是 `false`。pen 被强杀或机器重启等没有退出记录时，用最后一个事件的时间，没有事件就用 `started`，并标记 `ended_estimated:true`。
- `state` 取 `starting`、`working`、`blocked`、`idle`、`exiting`、`unknown`。`event` 是进入该段的事件名，和 `status.last_event` 使用相同名称，初始段为 `null`。同一状态内后来的事件不另起一段。`idle` 段的 `StopFailure` 表示出错停下，`Interrupt` 表示被打断，`Stop` 表示正常结束。没有单独的出错状态。不认识的程序（如 `/bin/cat`）只有一段 `unknown`。`ls` 中 `incompatible` 的 agent 不列。

**当前状态以 `corral status` 为准。** 时间线有以下限制。

- amp、agy 和 Kimi 需要看屏幕或标题才能认出的批准框，可能记为 `working` 或 `idle`。
- Claude Code 按 Esc 打断没有钩子，期间有人查 `status` 才能从会话记录认出。没人查时，`working` 可能持续到下一个事件。Kimi 从会话记录推断的状态也只在查时更新，使用记录中的时间。
- agy 没报结束钩子时，`history` 只显示查状态时已认出的打断，不自己读屏。若提示在下次查状态前消失，历史里可能一直是 `working`，见 R79。
- canter 和服务端断开时，`status` 报 `unknown`，历史保留断开前的状态。
- 刚启动那一段有两种情况和 `status` 对不上。Kimi 打开后还没提问，`status` 是 `idle`，历史是 `starting`，到第一次提问为止；带 `--prompt` 启动、提示词还没被接收时，`status` 是 `starting`，历史已经是 `idle`。
- Codex、pi、omp 的出错结束按 R63 识别，历史只给 `StopFailure` 事件名。暂停和恢复没有时间记录，暂停期间沿用暂停前的状态。

**存档和兼容。** 运行中的状态段随增量读取位置保存在 `cursor`，版本从 10 升至 11。新旧 CLI 遇到对方的缓存会从 `events` 重算。重算补不回来自会话记录的旧状态：Claude Code 以前的打断段、Kimi 以前每轮之间的空闲段会丢，那段时间算作 `working`。部署新版时已经在跑的 agent 就是这样，24 小时后自然消失。部署前已经在跑的 agent 可以回算，部署前就停掉且已清理的没有记录。新版 `ls` 和同名重开在清理前原子写入 `$CORRAL_HOME/.history/<instance>.json`（0600），只存上面一条运行记录的字段。查询结果和存档都不含提问、命令、提示词、回复和标题。存新记录和查历史时删除已结束超过 24 小时的存档。

`ls` 不再列出刚退出的 agent 时就可以查历史。若 `stop` 仍持有 `stop.lock`，直接读取尚未清理的目录。存档失败不影响清理或 `ls`、`start`、`stop` 的输出，失败或由旧版命令清理的记录可能缺失。R51 的锁和同名重开行为不变。

对 paddock 是兼容新增，在自己的任务里接，现有命令和字段不变。旧版 corral 不认识 `history`，报 `usage`、退出码 1，前端当作没有历史。

## `corral ls` 和 `corral status` 的 `started_by`（R60）

`ls` 的每个 agent 和 `status` 的成功结果增加只读字段 `started_by`，值为调用者的名字和实例组成的对象，例如 `{"name":"paddock/main","instance":"b0c78222058f"}`，或 `null`。`start` 的输出不变。

`corral start` 按 R18 的办法，用调用环境里的 `CORRAL_NAME` 和 `CORRAL_INSTANCE` 核对本地运行锁和 `meta.json`。只有确认调用者还在跑、instance 一致，才把它记进新 agent 的 `meta.json`。调用者之后停掉或同名重开，记录不变，`corral upgrade` 也保留它。

用户直接从 shell 或 paddock 启动、缺任一环境变量、调用者已停或已重开、记录读不了或无法确认时，记 `null`，不报错、不警告、不影响启动。R18 继承档案的检查和报错规则不变。旧 agent 和旧版 corral 启动的 agent 没有记录，查询返回 `null`。`ls` 中 `starting` 和 `incompatible` 的行也返回 `null`。

这是兼容新增，paddock 在自己的任务里接。把 `started_by` 的 `name` 和 `instance` 一起与 `ls` 对照，两者都相同表示开它的那个 agent 还在跑，同名但 instance 不同表示已重开，名字不在表示已停止。旧版 CLI 没有这个字段，按 `null` 处理。

## 给 pi、omp、agy、canter 送话（R75、R76、R78、R80）

`corral send` 给 pi 送话时，终端仍写原文。比对输入事件时，每个制表符按四个空格计算，匹配后照常确认，`last_input_source` 为 `send`。

首个非空白字符为 `!` 或 `/` 时，pi 可能直接执行命令，不报输入事件。写出后最多等 2 秒，`--timeout` 更短就按它。路径或不认识的斜杠命令等有匹配输入的照常报 `confirmed:true`。没有匹配输入时退出 0，返回 `ok:true,confirmed:false`，带 `name`、`instance`、`request_id` 和 `message`。这只表示已送出，无法确认执行，不要重发。写入后遇到暂停仍优先报 `paused:true`，写入失败和发送前的拒绝照旧。普通话没有匹配输入仍报 3 `not_delivered`。

omp 按原文比对制表符。普通发送和 `send --after` 对 `!`、`/` 开头的命令沿用上面的确认规则。去掉开头空白后，`$` 或 `$$` 后面紧跟空格、制表符、换行或到此为止，也按命令处理。`$5`、`$HOME`、`${HOME}` 等仍按普通话处理，缺回执报 3 `not_delivered`。插话不变。

agy 和 pi 一样按四个空格比对制表符。只有首个非空白字符为 `/` 时才按上面的命令规则最多等 2 秒。`/help`、`/clear`、`/fork` 等本地命令可能没有回执，此时退出 0、`confirmed:false`。技能、路径等有匹配回执照常确认。`!` 开头按普通话处理，缺回执报 3 `not_delivered`。干活时 Enter 排队，终端 Option+M 插话没有钩子可确认，`supports.steer` 仍为 `false`。

canter 同 pi 按四个空格比对制表符。首词以 `!` 开头，或以 `/` 开头且词内没有第二个 `/` 时，最多等 2 秒，缺回执仍退出 0、`ok:true,confirmed:false`。不认识或没打全的斜杠命令可能留在输入框里，corral 分不出是否执行。`/Users/example/file` 这类路径和普通话仍须确认，没送到报 3 `not_delivered`。`--steer` 不变。

`send --after` 同样比对和等待，命令没有匹配输入时，`corral after` 的最终记录为 `phase:"sent"`、`result:{"ok":true,"confirmed":false}`。paddock 可显示「已送出，没法确认」。换用新版命令即可，已开的 agent 不用重开。

## `corral send NAME TEXT --steer`（R57b）

显式向当前任务插话。idle 时照常送；working 时按适配器的提交方式送入，支持 Claude Code、Codex、omp（Enter），R57e 起支持 canter（公开 input 接口）。pi、Kimi、amp、agy 和未知程序暂不支持 working 插话。不加 `--steer` 的 send、`send --after` 的行为、字段和退出码不变；`--steer` 与 `--after` 同用报 usage（1）。

canter working 的 `--steer` 不往终端打字，未发送的草稿原样保留。成功沿用 `ok:true,name,instance,request_id,confirmed,merged_with_draft,latency`，其中 `confirmed:true` 只证明 canter 已接收，`merged_with_draft:false`；新增布尔字段 `queued_for_next_turn`：false 表示回执带 turnId、目标是当前轮，true 表示 turnId 缺省或为空、canter 改成下一轮排队，两者都退出 0。回执不代表模型已经消费；不等 input.removed、不补发。发现文件、连接或首次写入失败，或 canter 明确拒绝，报 7 `steer_failed`、`written:false,submitted:false,confirmed:false`，可等空闲重送；请求开始写出后超时、断开或回执无效，报 3 `not_delivered`、`written:null,submitted:null,confirmed:false`，带 request_id，可能已被接收，不能重送。recent_sends 分别记 `state:"written"`／`"rejected"`／`"unknown"`，并保留上述结果字段（成功还带 queued_for_next_turn），不作为幂等重发凭证。等待回执不阻塞 pen；连接最多等 500 ms，发送和回执共用 2 秒截止，不受 `--timeout` 的事件确认等待控制。旧 pen 管着的 canter 仍报 9。canter idle 的 `--steer` 和其他适配器继续按下面的终端路径处理。

canter 的“明确拒绝”指完整的 4xx 错误回执；5xx 内部错误不能证明没有接收，按上述 3 `not_delivered` 处理。

`--force` 仍只跳过最近 30 秒真人输入检查，不能跳过状态、暂停、能力或提交前检查。`--timeout` 仍是写出后的输入确认等待（默认 15 秒），不含提交前最多额外 3 秒的空隙等待，不超时补发。working 时只送普通正文：首个非空白字符为 `/` 或 `!`、含换行／制表符之外的控制字符，报 usage（1）；终端未开启 bracketed paste 则报 unsupported（9）。idle 正文规则沿用普通 send。

提交前证据变了、起初和当前都是 working 且仍可插话时，每 50 ms 复查，等连续 300 ms 未观察到新事件的空隙，再核对通过才提交；从第一次发现变化起最多额外等 3 秒，新事件不延长截止时间。证据字段不减少，正文不重写。转为 idle 或原本 idle 的请求变成 working 时，仍放弃并以 state_changed 为 reason；blocked／starting 等不可输入、暂停、真人输入或状态检查失败立即放弃，不等截止时间。正文前发现变化仍直接拒绝，不进入空隙等待。

等空隙期间，后面排入非本次插话的输入块（keys、普通 send、接入窗口的输入等）就立即留草稿，返回 3 draft_not_submitted、reason 为 input_queued，后续块照常写出、不再等这次插话的 3 秒截止；发起插话的连接断开则取消提交，recent_sends 记 draft、reason 为 client_gone，可按 request_id 查询。

| 退出码／error | 含义与调用方处理 |
| --- | --- |
| 0 | 沿用 `ok:true,name,instance,request_id,confirmed,merged_with_draft,latency`；confirmed 只证明匹配到输入事件，不代表模型已处理修正。已有草稿可能合并，不能重送。 |
| 3 `not_delivered` | 已写出但没有匹配输入事件；带 request_id，不能推断对方没收到，不补发。空闲时给 pi 送 `!`、`/` 开头的话按上节报 0、`confirmed:false`。 |
| 3 `draft_not_submitted` | 正文已写入，但空隙等待到期、状态变化、暂停、真人输入或检查失败使提交取消；`written:true,submitted:false,confirmed:false`，带 request_id 和 reason。不能重送、不补回车；草稿会在下一次 send 时合并提交，必须先让人接入核对或清掉。 |
| 7 `not_idle` | blocked、starting 等不可输入状态；本次未写入，等空闲可重送。 |
| 7 `state_changed` | 正文前状态证据变化，但状态仍可输入；本次未写入，等空闲可重送。 |
| 8 `human_active` | 最近 30 秒有人操作过；本次未写入。 |
| 9 `unsupported_steer` | 适配器暂不支持 working 插话；等空闲后用普通 send，与 not_idle 分开。 |
| 9 `unsupported` | pen 缺少插话能力，或 working 的终端没有 bracketed paste；本次未写入，等空闲后用普通 send。 |
| 10 `paused` | 对方暂停中，本次未写入。 |
| 1 `state_check_failed` | 正文前计算状态发生 panic，检查失败，本次未写入，pen 与 agent 保持运行；先核对状态读取问题。提交前发生时返回 3 `draft_not_submitted`，reason 为 state_check_failed。 |

其他错误沿用既有含义。upgrade 期间插话报 upgrade_busy（1），未写入；待写插话尚未结束时 upgrade 也报 upgrade_busy，防止把缺少保护的输入交给旧 pen。正文的 PTY 写失败会取消后续提交；若返回 `written:null,submitted:false`，表示可能有部分正文写入，应核对草稿。连接断开或提交键本身写失败仍可能没有这份证据，不能据此重送。

新版 `status.capabilities.steer:1` 表示 pen 支持这个操作，不代表每个适配器都支持 working 插话。`status.recent_sends` 仍只保留最近 10 条；插话提交前被挡的记录为 `state:"draft",written:true,submitted:false,reason:<原因>`，用 request_id 对应。入队后、正文前被挡为 `state:"rejected",written:false`，入队前拒绝不记发送记录；正文写失败被提交检查发现时 written 为 null。成功写出的记录仍为 written；这些记录不是模型消费回执，也不是幂等重发凭证。

新 CLI 先查能力，再用独立 pen 操作 `steer`；能力缺失或请求遇到旧 pen 的 bad_op 都报 unsupported，不退回 send／keys。R57b 之前的 CLI 对 `--steer` 报 usage（1）；R57e 的 CLI 额外带 `api_receipt:true`，R57b 的 CLI 不带，新 pen 对它的 working canter 插话在发送前报 9 `unsupported_steer`。没有公开会话文件的 canter 也仍报 9 `unsupported_steer`，本次未写入。旧 CLI／新 pen 的普通 send 保持原样。没有新事件格式、持久文件或 turn_started 语义变更；wait、reply、after 仍按现有轮次观察。

7 只表示本次没写入，等空闲可重送；3 表示已写入，不能重送。reason 为 state_changed 表示证据变化（包括 working 一直有事件到等待截止），与不可输入的 not_idle 分开。

正文前、提交前复查只缩小误按窗口：复查后弹框、钩子滞后、未识别菜单仍可能抢走提交键，见 DESIGN §7。旧做法在审查本机日志估计约 2%–12% 的插话窗口会遇到新事件，这不是改后概率；等空隙会让留草稿少很多，但等待期间弹框的机会略多一点，用户 11-09 已接受。连续插话逐条等返回；留下草稿后，下一次 send 会将它合并提交，必须先让人核对或清掉；确认未知时也不能重送。

对 paddock：兼容新增；现有调用不用改，插话入口在 paddock 自己的任务接。R57e 沿用 capabilities.steer:1，现有插话入口即可给 canter 送话；queued_for_next_turn 可由 paddock 后续展示。pony 和 send --after 的提醒仍等接收者空闲，不因此自动插话。

## stop 与 ls 的退出记录（R51）

各家的新版 `corral stop` 对 `stop.lock` 持共享锁（`LOCK_SH`），`corral ls` 清理前非阻塞取排他锁（`LOCK_EX`）；任一个 stop 仍持共享锁时，ls 不会删除退出记录。多个 stop 互不排队，拿到共享锁后各自立刻发停止请求；同时停同一个运行中实例的几个 stop 都返回 `ok:true`、退出码 0 和同一份退出记录。命令、参数、JSON 字段和退出码不变，等锁和等 pen 停下仍共用一个 `--timeout` 截止时间。

- agent 状态目录兼容新增 `stop.lock`：stop 发请求前持有共享 flock，读完退出记录后释放并尽量删除文件；删除前须取得排他锁，没有取得时只释放自己的锁。进程中途退出时系统释放 flock，后续 ls 可继续清理。ls 不主动创建此文件。旧版 ls 不认识该文件，可能留下只有 stop.lock 的目录；同名 agent 仍可重开，后续新版 ls 能回收残留。
- 名字中任一段为 `stop.lock` 时，新版命令报 `bad_name`，与其他内部保留文件名相同。旧版允许这样的名字；已有这种名字的 agent 不能通过新版命令操作，并会使新版 ls 报错，需先用旧版处理。
- stop 进行中，ls 的 status 查询成功时照常列出；status 失败且 stop.lock 被占时不列该项，也不清理目录。因此 pen 关 socket 后，该项不再暂时显示为 `starting`。pen 卡住不回 status，或同名新实例在旧 stop 尚未结束时处于启动阶段，也可能暂时不列；status 恢复成功后照常列出。没有被 stop 持锁的启动中 agent 仍显示 `starting:true`。
- 过渡期两种混用都有原来的竞争：旧版 ls + 新版 stop，或旧版 stop + 新版 ls，都仍可能在读取前清掉退出记录，使 `exit_code`、`stopped_by` 为 `null`，Kimi 的 `remaining_pids` 也无法给出。`stopped_by:null` 表示没有取到记录，不能据此把缺少 remaining_pids 当成没有残留。

对 paddock：不读 agent 状态目录，不用动；继续调用公开命令并读取现有 JSON 字段。

## `corral terminal-colors [--fg COLOR --bg COLOR | --clear]`（R50）

设定本机新开的 agent 在没有客户端连着时，corral 拿什么颜色回答终端前景色、背景色查询（OSC 10、OSC 11）。

- `corral terminal-colors --fg '#4c4f69' --bg '#eff1f5'`：设定。COLOR 是 `#rrggbb`，大小写都行，输出一律小写；`--fg`、`--bg` 要一起给。
- `corral terminal-colors --clear`：清除。
- `corral terminal-colors`：只查。

成功都输出一行 JSON、退出码 0：

```json
{"ok":true,"terminal_colors":{"fg":"#4c4f69","bg":"#eff1f5"}}
```

没有设定时 `terminal_colors` 为 `null`。颜色格式不对、只给一个颜色、`--clear` 和颜色同时给，报 `usage`、退出码 1，原设置不变。设置存在 `$CORRAL_HOME/.runtime/terminal-colors.json`，写入是原子的。

只查时，设置文件的 JSON 或颜色内容无效，返回 `ok:false`、`error:"invalid_settings"`、退出码 1，message 包含文件路径和原因，原文件不变；这不表示命令不受支持。

从下一次 `corral start` 起生效，不管是谁调的（paddock、派活的 agent、终端里的用户），已经在跑的 agent 不变。start 起 pen 前只读一次；设置文件读不了或格式坏，当作没设置，启动照常成功，在原有 `warnings` 中提示。pen.log 记录本次颜色，不给 start、status、ls 增加颜色字段。

agent 启动后，pen 解析出 OSC 10/11 单色查询的那一刻，没有客户端 attach 且有颜色时才回答；BEL 结尾用 BEL 回，ST 结尾用 ST 回，格式如 `ESC ] 11 ; rgb:efef/f1f1/f5f5 ST`。有客户端 attach 就照旧由客户端回答，客户端不答时不补答。设置颜色的 OSC、多色连问及其他终端查询一概不答；没有设定时行为和以前一样。回答不受 send 的块间延时影响，也不插入正在写的块，不算人在打字。

`corral upgrade` 保留启动时颜色、待写回答和未完成的查询，不重新读取本机设置。快照 SCHEMA 不变：旧版升级到新版的 agent 没有颜色，继续不答；新版退回旧版时旧版忽略新增字段、不再回答。socket、attach、现有命令参数和 JSON 格式不变；旧 CLI 与新 pen、新 CLI 与旧 pen 可混用。

对 paddock：兼容新增，接入在 paddock 自己的任务做。

1. 启动时、终端主题变化时（包括跟随系统深浅变化），调用 `corral terminal-colors --fg <主题前景色> --bg <主题背景色>`；取回答 OSC 10/11 的 foreground、background，格式 `#rrggbb`。
2. 在远端机器开 agent 前，对那台机器的 corral 也调一次；每台机器各存一份。
3. 旧版不认识此命令，返回 `usage`、退出码 1；前端当作不支持，照常开 agent。
4. start、attach 等现有调用不用改。可在 Settings 说明已经在跑的 Codex 不跟随主题变化，要重开。

主控派活的 agent 读取同一份设置，不用改派活技能。本机从没设置过，就不答，和以前一样。

## `ranch dispatch cell` / `table`（R31）

只读，不调用路由服务、不启动 agent、不写文件。每次重新读取 `$HOME/.ranch/dispatch.toml`，不存在则用编入 ranch 的默认表。成功 stdout 一行 JSON、`ok:true`、退出码 0；数据错误退出码 1，`{"ok":false,"error":"invalid_data","message":"<文件路径>: <位置和原因>"}`；未知格子同样退出码 1，`error:"unknown_cell"`。命令参数错误沿用 ranch 的 `usage`、退出码 2。

`ranch dispatch cell <名字>`：

```json
{"ok":true,"cell":{"name":"middle-other","source":"builtin","agents":["codex"],"model":"gpt-6-astra","effort":"high","cross_review":null,"rework":"high-other","choices":[{"agent":"codex","source":"builtin","argv":["codex","--yolo","--disable","memories","-m","gpt-6-astra","-c","model_reasoning_effort=\"high\""],"command":"codex --yolo --disable memories -m gpt-6-astra -c 'model_reasoning_effort=\"high\"'","labels":["effort=high","model=gpt-6-astra"]}],"review":null}}
```

- `agents` 是可任选的家，按数据顺序返回；不自动挑选。`model`、`effort` 为字符串或 `null`（各家默认）。
- `choices` 每家一项，`argv` 是完整 agent 启动参数数组，`command` 是等价、已作 POSIX shell 引用的命令字符串（引用写法不是固定协议）；不含 corral 外层的名字、cwd、首句或环境参数。标签是 `key=value` 字符串数组，每项各传一次 corral 的 `--label`，空数组不传。
- `cross_review` 是审查格子名或 `null`。非空时 `review` 为 `{name,source,model,effort,choices}`，提供该格的完整启动信息，只展开一层；没有则 `review:null`。要继续读该格的其他关系，用其名字再调 `cell`。
- `rework` 是返工格子名或 `null`，只提供信息，不自动启动或升档；现有默认低档指向同类别中档、中档指向同类别高档，高和碰要害为空。技能要求每档返工一次再不过就按表升档，没有升档格子的返工一次再不过就停下问用户。
- `source` 为 `builtin` / `user`，表示该格定义是否被本机文件提及（含局部覆盖）；`choices[].source` 表示所引用家模板的来源。默认格子引用了本机修改的家时，前者仍为 `builtin`，后者为 `user`。

`ranch dispatch table`：`{ok:true, local:{path,exists}, agents:{<家名>:{source,argv,labels}}, cells:{<格子名>:<与 cell 命令相同的对象>}}`。`agents` 返回未展开的模板，`cells` 返回生效值与启动信息；名字不枚举成固定协议。

R48d：家模板增加可选 `env`（`KEY=VALUE` 字符串数组），在 `table.agents.<家>`、`cell` / `table` 的 `choices[]`（含 `review.choices[]`）原样给出；未定义时字段缺省，旧家的行为和输出不变。每项用第一个 `=` 分隔，键非空，键和值不含 NUL；值可为空、含空格或 `=`，不做模板或 shell 展开，格式错误报 `invalid_data`。调用方每项各传一个 corral `--env` 参数；`argv` / `command` 仍只含 agent 命令，不内嵌环境变量。本机表按字段覆盖，`env` 整个数组替换，`env = []` 清空。`edit` / `reset` 仍只改格子，保留家的 `env`。

内置新增 `agents.kimi` 与 `cells.kimi`，只在用户或任务文件点名 Kimi 时使用：`argv:["kimi","--auto"]`、`env:["KIMI_CODE_TRUST_WORKSPACE=1"]`、`labels:[]`，不指定模型、强度，沿用用户默认。没有默认档位引用 Kimi。启动时逐项传环境变量并照常带 `--prompt`；不写 Kimi 信任记录。对 paddock：兼容新增可选字段和一个格子，设置页可在后续任务显示 `env`，名称仍按返回数据读取。含 `env` 的本机覆盖表需使用 R48d 及以后 ranch 读写，旧版会报未知字段；新版接受没有该字段的旧表。本机表写了 `kimi` 的家或格子（包括 paddock 设置页 `edit` kimi 格写进去的 `[cells.kimi]`）时，退回 R48d 之前的 ranch 会整张表报 `invalid_data`，退回前要先删掉这些段。

本机文件格式（以下只说明覆盖用法，不代表默认分工调整）：

```toml
# 只改一格的模型；其他字段继承默认。
[cells.middle-other]
model = "用户选定的模型"

# 只改一家的命令；未写 labels 则继承该家的默认标签。
[agents.omp]
argv = ["omp", "--approval-mode", "yolo"]

# 也可增加新格子，引用任何已有的家、格子。
[cells."自定义.文档"]
agents = ["pi", "omp"]
cross_review = "review-codex"
rework = "high-other"
```

顶层只允许 `agents`、`cells` 两张表。每个家允许 `argv`（非空字符串数组，首项为程序）、`labels`（字符串数组，新增家省略时为空），R35 新增 `efforts`、`models`（字符串数组，新增家省略时为空），R48d 新增可选 `env`（格式见上）；每格允许 `agents`（字符串数组，R35 起可为空）、`model`、`effort`、`cross_review`、`rework`（可选字符串），R35 新增 `description`（字符串，新增格省略时为空）。家、格子的名字非空且数量不限。按同名条目的字段覆盖，数组整项替换；可选字符串设为 `""` 表示清除。不能删除内置条目。

家模板的 `argv`、`labels` 字符串支持 `${model}`、`${effort}`，每格展开一次，插入的值不再递归展开。未知或未闭合占位符报错。R35 起，缺少模型或强度时省略含该占位符的标签、argv 参数；该参数前一项若是独立选项（以 `-` 开头、无 `=`、不含占位符），一起省略，例如 `-m ${model}`、`-c model_reasoning_effort="${effort}"`。程序项不能因此省略。模板只生成 argv/标签，程序不执行 shell。整个表先合并再校验；TOML 错误、未知键、字段类型错误、缺少必填字段、未知引用以及交叉审查/返工引用构成环（含混合环）都直接报错；即使只读另一个正确格子也不退回默认。

对 paddock：兼容新增，不改现有 corral 和 `ranch dispatch route` 约定，paddock 不用动。首次使用需要部署新版 ranch 和技能；之后本机表随改随读，不编译、不重装技能。旧 ranch 不识别这两个命令，不能单独先更新技能。

### `ranch dispatch edit` / `reset`（R35）

```sh
ranch dispatch edit <名字> [--agents <JSON字符串数组>] [--model <字符串>] [--effort <字符串>] [--cross-review <格子名>] [--rework <格子名>] [--description <字符串>] [--if-version <版本>]
ranch dispatch reset <名字> [--if-version <版本>]
```

- `edit` 至少带一个修改字段，未传字段保持原样；每个参数只能出现一次。`--agents '["pi","omp"]'` 按给定顺序替换可选家，`--agents '[]'` 清空；其余字段传 `""` 清空，模型和强度使用各家默认，审查和返工为 `null`。说明清空后是 `""`。名字必须在当前生效表中存在。
- `reset` 删除整格本机覆盖（含说明），内置格回到默认；纯本机格会消失，若其他格仍引用它则拒绝。无覆盖时成功且不写文件。家模板的 `argv` / `labels` 和可选项不能用此命令修改，只能在本机文件中配置。
- `cell` / `table` 的格子对象新增 `description` 字符串。`table.agents.<家>` 新增 `efforts`、`models` 两个字符串数组，分别为允许强度、建议模型；默认 Claude Code / Codex 强度均为 `high, xhigh`，模型分别为 `opus[1m], sonnet` / `gpt-6-astra`，pi、omp、amp、agy 两数组为空。非空强度必须在每个所选家的 `efforts` 中；空列表表示不接受显式强度。模型不限于建议列表。
- `table.local` 新增 `version` 字符串：不存在为 `missing`，存在为 `sha256:<原始文件字节的摘要>`，空文件与不存在不同，注释变化也改变版本。前端将其作为不透明标识保存，不自行生成。内容改后又完全还原视为同版本。
- 两个写命令成功均退出 0，stdout 一行 JSON，与 `table` 的整张表格式一致，包含写后 `local.version`。写前按读表逻辑校验全表；错误文件不能靠此命令修复。保留其他格、家模板的内容、顺序、注释；同目录临时文件写完并同步后原子替换，保留已有文件权限。缺目录或文件时新建。
- 格式限制：修改前先检查 `toml_edit` 解析再输出的原文是否逐字节一致，不一致则退出 **1**、`error:"format_not_preserved"`、`ok:false`、文件不动。`message` 提示可能的点号键重排等格式问题，请用户手改或改成普通 `[cells.NAME]` 表写法；前端应显示此错误，不自动重新格式化文件。命令新建格子用普通表写法。`cell` / `table` 仍能读取这些合法 TOML。
- 带 `--if-version` 时，开始读取及最后替换前检查版本；不符退出 **3**，`{"ok":false,"error":"conflict","message":"…","expected_version":"…","actual_version":"…"}`，文件不动；即使外部把文件改成无效 TOML，也先报冲突。不带版本不做冲突检查。检查与替换之间仍有很小窗口，不承诺并发事务。
- 数据和校验错误沿用 `invalid_data` / 退出 1，含路径和字段原因；未知格子沿用 `unknown_cell` / 退出 1；写入 I/O 错误新增 `io_error` / 退出 1；缺参数、重复参数、未知参数、`--agents` 不是 JSON 字符串数组为 `usage` / 退出 2。失败均 `ok:false`，写入前失败不修改文件。
- 对 paddock：兼容新增命令和 JSON 字段；现有调用无需修改。设置页只用这些命令和 JSON，遇到 `conflict` 重读再让用户处理新旧改动。须部署 R35 版 ranch；技能不变，改表后下次派活读取立即生效。旧版 ranch 不认识本机新增说明/选项字段，读写本机表的调用方须一起使用新版。

## 被人打断的一轮（R22）

- `corral status NAME` 新增布尔字段 `interrupted`。最近结束的一轮被识别为中断时为 `true`，状态仍是 `idle`，不增加状态值；下一次 `UserPromptSubmit`（新输入开始一轮）清为 `false`。正常 `Stop`、`StopFailure` 为 `false`。没有可靠中断事件时，`false` 不保证没有被人打断。
- `corral wait NAME` 在这一轮返回 `ok: true, result: "interrupted"`（退出码 0），不返回 `idle`；原有暂停、blocked、超时等规则不变。
- `corral reply NAME` 在这一轮返回 `ok: false, error: "no_reply", interrupted: true`（退出码 1），不给出上一轮的回复。下一轮开始后恢复原有回复读取规则。
- `send --after NAME` 不因这次中断结束等待，原提醒继续等下一轮正常结束；原有 `--timeout` 截止时间不延长，到期仍照旧送。收到提醒仍要查状态和回复，不能当成做完。
- 识别范围：Codex、amp 的 Interrupt 和 pi 的 `agent_settled.aborted` 已通过真人打断、真人继续后的完整实测。amp 的中断快捷键是连续两次 Esc。
- agy（R79）：收到 `USER_CANCELED` 仍按 `Interrupt` 处理。按 Esc 没有结束钩子时，用户同意只为 agy 读屏认打断。只认最下面的输入框上沿正上方那句 `⎿  Interrupted · What should Antigravity CLI do instead?`，包括开头的 `⎿`，允许 50 列时 `instead?` 折到下一行。正文、历史和新一轮开始前的旧画面不算。没有屏幕、提示变了或窗口太窄认不全，仍报 `working`，不报错。
  - 没人查 `status` 时要等下次查才认得出，`wait`、`reply`、`send` 和提醒查状态时也会认。第一次查之前提示已被盖住就可能漏掉。认出后按本节规则报 `idle`、`interrupted:true`，再开菜单或后台工具晚报 `PostToolUse` 也不变。普通 `send` 可以接着送，下一轮输入清掉打断标记。
  - 命令、字段、退出码不变，paddock 不用改。查询和提醒用新版 corral 即可，已开着的 agy 不用重开，也不用换共用 helper。
- omp（R25）：`agent_end.willContinue` 不为 `true` 时，只看 `messages` 中最后一条 assistant 消息；同时满足 `stopReason: "aborted"`、`errorMessage: "Interrupted by user"`、整数 `errorId` 含 UserInterrupt 位（67108864）才转成 `Interrupt`，适用本节全部规则。`message_end` 的标记本身不结束这一轮；Esc 只取消命令后模型继续正常结束仍为 `Stop`，`"Request was aborted"` 等其他中止和 `willContinue` 路径照旧。出错停下按 R63 处理，原 0.25 秒结束延迟和可重试错误的 2.5 秒延迟不变。采集器已原样记录消息，不用更换采集器或重开 omp。调用方和提醒进程须用新版；内部 cursor 缓存 7 → 8，重放旧 reader 已误判为 Stop 的原始事件，新旧 reader 交替读取时各自重建，事件格式仍为 v1/v2。R25 不增加公开字段或状态值，paddock 不用动；旧版调用方和旧提醒仍有原来的误判。
- Claude Code（R24）：新版钩子记录 `transcript_path`。新版命令行对仍未收到明确结束事件的一轮，在状态为 `working` 或被空闲通知变为 `idle` 时，只读该主会话对话记录末尾最多 64 KiB。最近的用户记录须为明确的 `[Request interrupted by user]` 或 `[Request interrupted by user for tool use]`，且其 UTC 毫秒时间戳严格晚于最近一次 `UserPromptSubmit`；显式 `isSidechain: true`、其他会话、后面已有新的用户或 assistant 记录时不认旧标记。识别后按 `Interrupt` 处理并保留到后续输入或结束事件，状态为 `idle`、`interrupted: true`，适用本节的 wait、reply、提醒规则，send 可送入新话。已确认打断后若同轮工具钩子将状态拉回 working，会重新核对标记并恢复 interrupted idle；稳定的已识别 idle 不重复读取，正常 Stop 或 StopFailure 后仍不重新识别。wait 和提醒沿用原轮询，不等待空闲通知或静默超时。新输入钩子已到、对话记录尚未写入时，时间比较排除旧标记。路径缺失、文件读不到、末尾没有完整标记、格式不认识时退回原有行为，不猜打断；使用非阻塞打开并检查实际 FD 为普通文件，FIFO 及指向 FIFO 的链接不阻塞查询。`interrupted: false` 不能保证没有被打断。
- 对 paddock：兼容新增字段和 wait 结果值；现有状态显示不用动，reply 报错时不显示旧预览即可。要显示「被打断」或区分 wait 的新结果值，在 paddock 自己的任务里接；本任务不改 paddock。
- 事件格式仍为 v1/v2，旧版可忽略新增字段。内部 cursor 缓存由 4 升到 5，新旧 reader 交替读取时各自重放事件，不沿用对方的缓存判断；这是可重建缓存，不迁移或删除原事件。旧版命令行和已启动的旧版提醒进程仍不识别中断，不能保证本节行为，使用前需让调用方和提醒进程使用新版。pi 的新采集器补记 `agent_settled.aborted`；已经运行的旧采集器不会因此获得该字段，需重开 pi 才能识别这类打断。
- R24 的 cursor 缓存升到 7，重放旧缓存以恢复主会话的对话记录路径和本轮是否已有明确结束事件。识别结果可缓存，但持久证据仍是对话记录：同版 reader 过期回写或新旧 reader 交替重建导致缓存判断丢失后，即使已收到 idle_prompt，也能重新识别同一轮。正常 Stop、StopFailure、会话结束会关闭该轮，新输入与切换主会话重新限定证据范围，不重新覆盖正常结束；不新增事件文件写入方。旧版命令行忽略事件新增的 `transcript_path` 字段，重建自己的缓存，仍不会识别 Claude Code 的打断。
- R24 部署边界：调用方和提醒进程需使用新版，该 CORRAL_HOME 命名空间的 `.runtime/helper` 也必须指向能记录路径的新版程序。Claude 的钩子调用这个共享 helper；新启动在链接目标仍可执行时保留它（断链修复见 R62），所以只切 CLI 或停止再重开 Claude 并不足够。用新版执行相应 `corral upgrade` 会切换该命名空间的 helper，后续钩子才可记录路径；空 CORRAL_HOME 首次启动会创建指向启动程序的 helper。R24 不增加公开字段或状态值，paddock 不用动。

## Claude Code 提问框与框上打断（R43，R48d 增加 Kimi 题目）

`corral status NAME` 兼容新增只读字段 `questions`。仅当前状态为 `blocked`、`last_tool` 为 `AskUserQuestion` 且收到题目时给出；其他情况字段缺省或为 `null`。结构如下（`wait` 返回的状态对象及其超时报错同样带此字段）：

```json
{"questions":{"items":[{"header":"颜色","question":"选哪种颜色？","multi_select":false,"options":[{"label":"红色","description":"暖色"},{"label":"蓝色","description":"冷色"}]}],"truncated":false}}
```

- `items` 按上游顺序列出每道题。`header`、`question`、选项的 `label`、`description` 是字符串；`multi_select` 是布尔值，上游省略时为 `false`。完整保留多道题及各题选项，不从屏幕或用户输入推测。
- 只从 Claude Code 的 `PermissionRequest` 钩子的 `tool_input.questions` 取这些字段；不记录 `answers` 或其他提问参数。R47c 另只采集 Bash 原始命令，见下一节。[官方输入格式](https://code.claude.com/docs/en/hooks#permissionrequest-input) 与 [AskUserQuestion 字段](https://code.claude.com/docs/en/hooks#pretooluse-input)（2026-10-22 核对）。钩子仍只观察，不批准或回答。
- `questions` 的紧凑 JSON（UTF-8，包括结构和转义）最多 **16 KiB**。按题目顺序、每题 header → question → options（每项 label → description）分配剩余空间；字符串只保留完整 Unicode 字符的前缀，放不下的后续题目或选项省略，仍保留已列项的全部字段。任一内容被截断时 `truncated:true`，否则为 `false`；截断后可能没有选项，调用方应明确提示题目不完整。
- 新输入、工具执行/结束、会话结束或切换会清掉旧题目；permission_prompt 通知保留当前题目。旧钩子下一次不带题目的 AskUserQuestion 不会复用上次内容。
- R24 的对话记录识别扩到 `blocked`：三种框（权限、AskUserQuestion、ExitPlanMode）被 Esc，或批准后工具运行中被 Esc，仍以本主会话、非侧链、严格晚于最近输入的明确标记为依据，识别后 `idle`、`interrupted:true`，普通 `send` 可继续。没按 Esc 的框仍是 `blocked`；旧标记不能改判新一轮。已识别打断被晚到钩子拉回 blocked 时同样重新核对证据。正常结束、别家 agent 和原有字段/状态值不变。
- 事件仍为 v1，新增可选 `questions`；旧 reader 忽略它，新 reader 接受无此字段的旧事件。cursor 从 8 升到 9，新旧 reader 交替时各自重放原事件。题目采集需要命名空间的 `.runtime/helper` 使用 R43 程序；打断需要查询方使用 R43 且钩子至少能记 R24 的 transcript_path。共用 helper 的切换规矩仍见上节，单切 CLI 链接不能更新钩子。
- 对 paddock：兼容新增，现有调用无需修改，可以暂不显示题目；Esc 后从误报 blocked 变成 idle，paddock 不用动。pony 如何显示或回答题目由后续任务处理。

R48d 给 Kimi 增加题目展示；R48g2 扩为下面的主会话交互状态。Claude Code 的采集、字段清理和按键规则不变。

### Kimi 提问、批准与处理结果（R48g2）

`status`／`wait` 从本主会话 wire 读取状态、题目、命令和结果；另读同一会话 `agents/*/wire.jsonl` 的子 agent 请求／解决事件，仅统计未解决框，不把子 agent 的内容作为主状态。不改钩子。主、子框都只认 pen 提供的本实例启动时间之后的请求，恢复同一会话时不复用旧进程留下的框。兼容新增以下只读字段：

- `questions` 沿用上面的结构、字段白名单和 16 KiB 上限。后台提问另有 `background:true`（未提供等同 false），由同一 `toolCallId` 的 AskUserQuestion 参数确认。未解决的框按交互 id 跨轮保留，后续工具结果、主轮结束、新输入均不清除；对应的 `interaction.resolved` 才清除。`state_started` 是主会话最早未解决框的请求时间（Unix 秒，毫秒精度）。
- `command:{text,truncated}` 仅给 Bash 批准框且 `display.kind:"command"`，保留 `display.command` 原文；`action:{text,truncated}` 给批准框的说明。两者分别最多 16 KiB 紧凑 JSON，保留完整 Unicode 字符前缀；缺少原始字符串为 null。`action` 仅用于展示，不能代替 `command` 批准。
- `interaction:{kind,count,running}`：`kind` 为主会话最早未解决框的 `question`／`approval`，`count` 包含本实例主会话与所有子 agent 的未解决框；同类和不同类都先来先显示。只存在子框时 kind 为 null、count 大于 0，主会话状态不因此改变；有子框时禁止允许、后台答案和 Esc 类操作。`running` 表示主轮仍在运行，后台框即使 `state:"blocked"` 也可能为 true。主 wire 已读到且主、子都无框时为 `{kind:null,count:0,running:…}`；主 wire 不可读或子框计数无法核对时为 null，不能据此推断空闲。新输入已到但 wire 尚无对应 prompt 时保守为 running。
- 主会话有框时 `state:"blocked"`、`last_tool`、`state_started`、`questions`／`command`／`action` 对应主会话最早的框；不相关字段为 null。子框可能挡在它前面，因此多框时调用方不得远程按数字或 Esc，只提示回电脑。回退选择器（`Select messages to undo` 与 `Esc cancel`）也报 blocked，防止 `send` 的 Enter 选中回退点，但不提供可远程处理的 interaction。
- `resolved` 为最近一次主会话框的结果，带 `kind`、原框的 `state_started`、结果时间 `at`。提问给 `answers`（题目到答案字符串的映射，关框为 null）及 `truncated`；批准给 `decision:"approved"|"rejected"|null`。提问结果的整个紧凑 JSON 最多 16 KiB，截断结果不能用于确认。新框和后台答案引发的 task 通知轮保留上一结果，直到有更新的主框结果或新用户输入；新用户输入清除旧结果。子框结果不覆盖它。

```json
{"resolved":{"kind":"question","state_started":1000.002,"at":1005.001,"answers":{"选哪个？":"甲"},"truncated":false}}
{"resolved":{"kind":"approval","state_started":1006.002,"at":1007.001,"decision":"approved"}}
```

pony 的 Kimi 前台答案走两次 Esc、确认原轮 idle 且 interrupted、加 Claude Code 相同前缀送文字；原轮正常 idle、未 interrupted 且无 Esc 待确认时，说明答案未送并撤出队列，不阻塞后续消息。后台答案等 `interaction.running:false` 后在框内按键，并核对对应 `resolved.answers`；允许只给完整、可读、非危险的 Bash 命令，只按 `1`，只以 `resolved.decision:"approved"` 确认。单框且可核对时非 Bash 只给拒绝。框上拒绝／停两次 Esc，无框 working 一次，idle 不按；有子框或多框时全部回电脑处理。批准命令用代码块显示。核对实例、等待时间、工具、题目／原始命令、人工输入和只有一个框，不比较屏幕或 last_output。旧 corral 缺新字段时提示回电脑处理，不按键。

Kimi 内部 wire cursor 从 1 经 2 升到 3，并核对本实例启动时间，新旧 reader 交替各自重放原 wire；旧版仍有原来的后台题目遗漏，审查前的 v2 仍可能计入旧进程框，新版按本实例边界重建交互，事件格式和其他家的 cursor 不变。查询方须使用审查修复后的 R48g2，无需换共用 helper 或重开 Kimi。先让 pony 调用新版 corral 再部署新版 pony；新状态字段可由旧调用方忽略。对 paddock：公开约定只有兼容新增，现有调用不用改；如显示后台状态或交互结果，在 paddock 自己的任务里接。

## Claude Code Bash 权限框的原始命令（R47c 追加）

`corral status NAME` 兼容新增只读字段 `command`。仅 Claude Code 当前状态为 `blocked`、`last_tool` 为 `Bash` 且收到原始命令时给出；其他情况缺省或 `null`。`wait` 返回的状态对象及超时报错同样带此字段：

```json
{"command":{"text":"ping -c 1 127.0.0.1","truncated":false}}
```

- 只在 `PermissionRequest` 钩子中取 Bash 的 `tool_input.command` 字符串，保留空格、换行及其他字符，不从读屏恢复。缺少参数或参数不是字符串就不记；不记其他 Bash 参数、其他工具参数或计划正文。钩子仍只观察，不批准、不回答。
- `command` 的紧凑 JSON（UTF-8，包含结构和转义）上限为 **16 KiB**，只保留完整 Unicode 字符的前缀；超过上限时 `truncated:true`，否则为 `false`。调用方不能把截断内容当成完整命令。
- 新输入、工具执行／结束、会话结束或切换清除旧命令；permission_prompt 通知保留当前命令。旧 helper 下一次发出没有 `command` 的 Bash 权限事件时清掉上一份，不复用。离开 Bash 的 blocked 状态后不对外提供该字段。
- 事件仍为 v1，兼容新增可选 `command`；旧 reader 忽略，新 reader 接受无该字段的旧事件。cursor 从 9 升到 10，新旧 reader 交替时重放各自不认识的缓存，防止旧 reader 已消费事件但未保留命令。查询方及该命名空间的 `.runtime/helper` 均须使用本次程序；只切 CLI 链接不会更新钩子。共用 helper 的切换仍是单独部署操作。
- 对 paddock：兼容新增只读字段，现有调用无需修改，可以不显示命令。pony 用它核对 Bash 框并展示确认正文；缺少字段、截断或与读屏不符时不给批准按钮。

## `corral integration status`（R4）

只读：不写任何文件，不碰在跑的 agent；只会对找到的程序各跑一次 `--version`。要等各家的 `--version`，一般一两秒、最多三秒多：在打开设置页、用户刷新或装完技能后调，不要放进每秒一次的刷新。和其他命令一样只输出一行 JSON，没有 `--json` 参数。多余的参数、其他子命令报 `usage`，退出码 1。

```json
{"ok":true,"agents":[
  {"kind":"claude","path":"/Users/u/.local/bin/claude","version":"2.1.299 (Claude Code)","hooks":"launch",
   "skills":[{"target":"claude","path":"/Users/u/.claude/skills/corral/SKILL.md","status":"same"}]},
  {"kind":"codex","path":null,"version":null,"hooks":"launch",
   "skills":[{"target":"codex","path":"/Users/u/.agents/skills/corral/SKILL.md","status":"create"}]},
  {"kind":"pi", …},
  {"kind":"omp", …},
  {"kind":"amp", …},
  {"kind":"agy", …},
  {"kind":"kimi", …}
]}
```

- `agents`：corral 支持的每家 agent 一项，按 corral 的登记顺序（现在是 claude、codex、pi、omp、amp、agy、kimi）。以后加一家就多一项；前端照列表画，不要写死名单。
- `kind`：种类，也就是 `corral start NAME -- <程序>` 认的程序名，`status`／`ls` 里的 `kind`。
- `path`：按调用者的 PATH 找到的第一个可执行文件（只看绝对路径的目录），没找到为 `null`。从桌面启动的前端要带上登录 shell 的 PATH 再调。
- `version`：`<path> --version` 输出的第一行非空内容（去掉首尾空白）。各家并行跑，每家最多 3 秒，超时连同它起的子进程一起杀掉。没找到程序、超时、退出码非 0、没有输出时为 `null`，不影响 `ok` 和退出码。内容是各家程序自己的格式，只用来显示。
- `hooks`：corral 怎么给这家接上钩子。`"launch"`：corral 启动 agent 时用启动参数或 agent 状态目录里的文件挂上，不写全局配置，没有要装、要卸的东西。`"global"`（R6 起）：要在这家自己的配置目录里装一个文件、目录或共享文件中的标记块，见下面「要装进全局配置的 agent」。以后可能还有别的值。
- `skills`：这家 agent 会读到的、corral 能装技能的位置，按位置顺序（`claude` 在前）；一个位置可能几家共用（比如 `~/.agents/skills` Codex、pi、omp 都读）。只看用户级位置，不看项目目录；agent 自己专有、corral 不装的目录不列。
  - `target`：装这个位置要传给 `corral install-skills --target` 的值（`claude` 是 `$CLAUDE_CONFIG_DIR` 或 `~/.claude`，`codex` 是 `~/.agents`，`gemini` 是 `~/.gemini/config`，R8 起，agy 只从这里读用户级技能）。`ranch dispatch install-skills --target` 认同样的值。
  - `path`：corral 技能文件在这个位置的路径。
  - `status`：和 `corral install-skills --dry-run` 同一套判断。`create`：没装；`same`：已是这个 corral 带的最新内容；`overwrite`：有文件但内容不同（旧版或被改过），装会覆盖；`foreign`：路径上有符号链接等不归 corral 管的东西，`install-skills` 不会动它。
  - 要装或更新：用户确认后调 `corral install-skills --target <target> --yes`（同一个 target 装一次，共用它的几家都有了）。
- 读技能文件出错（比如没有权限）时整条命令按 corral 的规矩报 `ok:false`。

### 要装进全局配置的 agent（R6 起：amp；R8 起：agy）

有的 agent 不能在启动时临时挂钩子，只能在它自己的配置目录里装一个文件或一个目录（现在是 amp 和 agy）。这样的一项 `hooks` 是 `"global"`，多一个 `install` 字段：

```json
{"kind":"amp","path":"/opt/homebrew/bin/amp","version":"0.0.1791964847-g13f24a","hooks":"global",
 "install":{"path":"/Users/u/.config/amp/plugins/corral.ts","status":"same","version":1},
 "skills":[…]}
{"kind":"agy","path":"/Users/u/.local/bin/agy","version":"1.3.5","hooks":"global",
 "install":{"path":"/Users/u/.gemini/config/plugins/corral","status":"same","version":1,"enabled":true},
 "skills":[{"target":"gemini","path":"/Users/u/.gemini/config/skills/corral/SKILL.md","status":"same"}]}
```

- `install.path`：corral 装的那个文件或目录。
  - amp 是文件 `$XDG_CONFIG_HOME/amp/plugins/corral.ts`（`XDG_CONFIG_HOME` 没设或不是绝对路径时用 `~/.config`）。
  - agy 是插件目录 `~/.gemini/config/plugins/corral`，里面只有 corral 的 `hooks.json`、`plugin.json`。
- `install.status`：和技能同一套词。
  - `create`：没装，前端显示 Install。
  - `same`：装的就是这个 corral 带的内容，前端显示 Uninstall。
  - `overwrite`：装的是 corral 的旧版或被改过，装会覆盖，前端显示 Update。
  - `foreign`：那里有不归 corral 的东西，装、卸都不动它，前端只显示说明。包括：
    - 同名但不是 corral 写的文件（没有版本号）；
    - 该是文件的地方是目录，或该是目录的地方是文件；
    - agy 的插件目录里有 corral 那两个文件以外的东西（corral 写到一半留下的临时文件 `.corral-*.tmp` 不算，卸载时一起删）；
    - 那家配置目录及以下有符号链接：amp 是 `amp`、`amp/plugins` 和文件本身，agy 是 `~/.gemini/config`、`plugins`、`plugins/corral` 和里面的文件。再往上的目录（`~/.config`、`$XDG_CONFIG_HOME`、`~/.gemini`）本身是链接不算。
- `install.version`：装着的文件里写的版本号（`CORRAL_INTEGRATION = <n>`），没装或不是 corral 的为 `null`。目录里有几个文件时取第一个在的文件里的。版本号只在插件内容变了时加一，不跟 corral 的版本走。
- `install.enabled`（R8 起，只有 agy 有）：这家 agent 自己是不是开着 corral 的插件。
  - `false`：用户在 agy 里停用了它（`agy plugin disable corral`，记在 agy 的 `~/.gemini/config/config.json`）。这时装着也不起作用，corral 启动的 agy 会一直是 `starting`。前端要显示「已停用」，告诉用户用 `agy plugin enable corral` 重新启用。corral 不写 agy 的 `config.json`。
  - `true`：没停用（没装时也是 `true`）。
  - `null`：读不了 agy 的 `config.json`，不知道。
  - 别的 agent 没有这个字段，前端不要当成 `false`。
- 装上后，只有之后启动的 agent 才会加载；已经开着的要重开。
- 装上的文件只在 corral 启动的那家 agent 里起作用：要看环境变量 `CORRAL_EVENTS`、`CORRAL_KIND`，并确认它那个 agent 进程的父进程就是 `CORRAL_PEN_PID` 指的 pen。以下情况都什么都不做：
  - 用户自己开的；
  - 别的程序里跑的；
  - 在 corral 管的 amp／agy 里面再直接运行的同种 agent（环境是继承来的）。
- 也会加载这个插件的其他程序：
  - amp 的桌面版可能也会加载它，同样什么都不做；但每个加载了它的 amp 会多一个闲置的插件进程，前端要讲清楚。
  - agy 的插件是给 agy 跑的几条 shell 命令，不常驻进程。不在 corral 里时，每个事件只多跑一次 `sh` 并回 `{}`，agy 照常往下走。Antigravity IDE 和 agy 共用 `~/.gemini/config`，会不会加载这个插件没有核对（ranch 不碰 IDE）；加载了也一样什么都不记。
- `corral start --prompt`：
  - amp 不支持（报 `usage`），要启动后再发第一句。start 返回时插件不一定加载好了：先 `corral wait <名字>` 等到 `idle` 再 `send`。状态一直是 `starting`，可能是插件没装、没加载成功，或者 amp 是装插件之前开的（要重开）。
  - agy 支持，而且**必须带**：agy 在收到第一句话之前不触发任何钩子，不带 `--prompt` 启动的 agy 一直是 `starting`，`send` 报 `not_idle`。corral 用一个参数 `--prompt-interactive=<首句>` 传给 agy。带了首句还一直是 `starting`，可能是：
    - 插件没装或被停用（看 `install.status`、`install.enabled`）；
    - agy 是装插件之前开的；
    - agy 停在「是否信任这个目录」或登录的对话框上（要用户 attach 去点）。R13 起，工作目录的上级目录已被用户信任时，corral 启动 agy 前会把工作目录加进 agy 的信任列表（`~/.gemini/antigravity-cli/settings.json` 的 `trustedWorkspaces`），agy 退出后删掉，这时不再弹信任框；上级目录都没被信任的照旧弹。corral 自己加的记在 `~/.corral/.runtime/trust.json`，只删这些；例外是 agy 还开着时用户对同一目录取消再重新信任，退出时也会删掉（列表只存路径，分不出来）。退回到 R13 之前的 corral 时，它开的 agy 不加也不删；R13 的 pen 换成旧版后，agy 退出时不删，留到之后新版下次加条目时清掉。
  - R13 起，agy 的「会话开始」丢了（agy 登录慢时首句抢在钩子挂上之前送出）也不会一直 `starting`：钩子恢复后，corral 把 agy 报来的会话当主会话，状态照常变化。钩子缺席的那一段仍是 `starting`。
- 版本要求：amp 要用 R6 及以后的 corral 操作，agy 要用 R8 及以后的。
  - 旧版 corral 不认识它们：`status` 报 `unknown`，`wait` 返回 `unknown`，`send` 不检查是否空闲。
  - 旧版 corral 启动的 amp／agy 没有 `CORRAL_KIND` 等变量，插件不工作，新版看它一直是 `starting`。
  - `corral upgrade` 只换 pen，补不上已经在跑的 agent 的环境，要经用户同意重新启动。这和现有四家「不升级 pen 也能用新版命令」是两回事。
  - agy 的钩子不依赖共享 helper 先切到新版：部署新版 corral 后，不用先 `corral upgrade` 就能开 agy（那个 agy 的钩子用启动它的那份 corral）。
- 插件报不出「等批准」时，corral 看终端，在钩子报 `working`／`idle` 时报成 `blocked`（`status`、`wait` 一样）：
  - amp 看它设的终端标题（以 `◆ Input needed` 开头）。
  - agy 不设标题，corral 读屏：屏幕最下面 4 行非空的里同时有 `↑/↓ Navigate` 和 `tab Amend` 这两个按键提示时，就是在等批准（agy 的批准框最下面是 `↑/↓ Navigate · tab Amend · …`；回复正文里只出现这两个词不算）。
  - 每次按当前屏幕现算，批准框没了就回到钩子的状态。信任目录、登录这类对话框不算。
  - 不说明状态是钩子报的还是读屏推测的（用户 10-14 定，不加 `state_source`）。

## `corral integration install|uninstall`（R6）

### Kimi Code 阶段 1（R48c）

`integration status` 兼容新增 `kind:"kimi"`，技能位置沿用 `target:"codex"`（`~/.agents/skills`），不新增技能安装目标：

```json
{"kind":"kimi","path":"/Users/u/.kimi-code/bin/kimi","version":"2.3.1","hooks":"global",
 "install":{"path":"/Users/u/.kimi-code/config.toml","status":"same","version":1,"format":"marked-block"},
 "skills":[{"target":"codex","path":"/Users/u/.agents/skills/corral/SKILL.md","status":"same"}]}
```

- `install.format:"marked-block"` 表示 `install.path` 是共享配置文件，只安装、卸载 corral 的标记块；没有该字段的 amp、agy 沿用原有文件、目录方式。Kimi 的路径是 `$KIMI_CODE_HOME/config.toml`，未设时是 `~/.kimi-code/config.toml`，没有 `install.enabled` 字段。
- 标记是 `# >>> corral kimi integration` / `# <<< corral kimi integration`。块外字节、原文件权限不变；卸载只在块（含前置换行）位于文件开头、块前一字节是换行、或块位于文件末尾时连前置换行一起删除，否则保留该换行以分隔块外内容。文件本身保留（原来不存在且没有新增内容的文件卸载后为空）。`create` 表示未装块，`same` 表示块完整且与本版本相同；半块、重复标记、修改过或无法确认归属的块、配置文件或配置目录是符号链接均为 `foreign`，装卸不写。当前只认版本 1 的原样内容，不把用户改过的块报成 `overwrite`。
- `--dry-run`、`--yes`、确认和结果 JSON 沿用下述命令。即使 `--yes`，写前也重读整个文件，核对内容和文件身份；发生变化报 `changed`、什么都不写。原子改名与最后核对之间仍有不合作的编辑器并发写入的微小窗口，和 R13 信任列表相同。
- 全局钩子经 `$CORRAL_HELPER __hook kimi:<事件>`；检查 corral 环境和实际父进程链，只观察、始终空输出并成功退出，不回批准或拒绝。非 corral 启动、嵌套启动的 Kimi 不记事件；共享 helper 还是旧版时，新 Kimi 直接用启动它的这份 corral。
- 新窗口的可输入编辑器算 `idle`，不必等创建会话，`send` 不需要 `--force`；信任、登录、加载画面不算就绪。`start --prompt` 可用，等编辑器就绪后通过 PTY 送首句并提交，首句以 `-` 开头也支持；收到输入钩子前仍为 `starting`。不改变 Kimi 的模型、权限模式或信任设置。
- 输入和主轮工具为 `working`；主 wire 的批准、提问交互为 `blocked`，当前屏幕的批准／提问导航提示补漏。只在主会话 `agents/main/wire.jsonl` 确认这一轮 `completed` 后转 `idle` 并提供回复：取本轮最后一个有文字的 step，同一 step 的文字片段按顺序连接，排除前面 step 的说明、思考和工具内容；子 agent 的 `Stop`、尚未完成的主 `Stop` 不结束主轮。未完成的新轮 `reply` 报 `no_reply`，不冒充上一轮回复。
- 主轮 `cancelled` 沿用 `idle` 加 `interrupted:true`、`wait.result:"interrupted"`、`reply` 的 `no_reply`；提问框上的 Esc 只解除交互，仍为 `working`。主轮失败沿用 `StopFailure`，没有正常回复。阶段 1 不提供 pony 的结构化题目或批准按钮。
- `stop` 首先 TERM、等 3 秒后 KILL，包含 Kimi 实际派生到其他进程组的命令。父进程先退也等子树清理，但最后一步 KILL 后最多再等 5 秒；还有残留时退出 pen，R48e 起 `corral stop` 的 JSON 输出兼容新增 `remaining_pids`（残留 PID 数组），仍为 `ok:true`、命令退出码为 0，Kimi 本身未退出时 `exit_code` 为 `null`。只取本次停止实例的残留记录；没有残留时不增加该字段，输出逐字不变，其他 agent 的停止输出也不变。`stopped_by` 为 `null` 表示这次没取到退出记录，这时不能因为没有 `remaining_pids` 就认为没有残留。Kimi 有残留时停止约需 8 秒（TERM 后等 3 秒 KILL，再最多等 5 秒），调用方传 `--timeout` 时要留够时间。`pen.log` 和 `exit.json` 照旧保留残留记录。每次信号核对 PID 和进程出生标识，其他 agent 的停止行为不变。停止前已经完全脱离且失去父子关系的守护进程不在这份子树内。
- Kimi 要由 R48c 及以后版本启动并操作；旧版不认识这一家、旧进程缺少所需环境，`upgrade` 只换 pen，不能补齐，需重新启动。
- 对 paddock：兼容新增一家与可选 `install.format`，现有状态值和命令不变。列表按返回项显示；安装说明需在 paddock 自己的任务里识别 `marked-block`，说明只修改共享文件的一段、卸载保留配置文件。R48e 的 `stop.remaining_pids` 是兼容新增可选字段，现有调用不用改，可从命令输出获知残留 PID。paddock 不读 Kimi 的内部目录。

### 安装、卸载命令

```
corral integration install   --agent <kind> [--dry-run] [--yes]
corral integration uninstall --agent <kind> [--dry-run] [--yes]
```

- 只对 `hooks` 为 `"global"` 的 agent；对别的种类、不认识的种类、缺 `--agent`、多余参数都报 `usage`，退出码 1。
- 只写或删 `install.path` 那一个文件，或者那个目录和里面 corral 的文件；`install.format:"marked-block"` 时只增删文件中的 corral 块，别的都不动（上一级目录不删）。每个文件的写都是原子的：同目录下先写临时文件再改名。目录里有几个文件时按次序写，最后写让 agent 认出插件的那个（agy 是 `plugin.json`），卸的时候它先删。计划里没有的文件只新建、不覆盖：判断之后那里冒出了别人的文件，就报错、不动它（已经写好的 corral 文件留着，再判断时整个目录算 `foreign`）。卸载删不掉目录时（比如期间有人放进了别的文件），`written` 仍为 `true`，`warnings` 里说明目录留下了。
- `--dry-run`：只报会怎样，不写。
- 不带 `--yes`：终端里会问用户；不在终端里（前端调）报 `confirmation_required`，不写。前端要先让用户确认，再带 `--yes` 调。
- 输出一行 JSON：

```json
{"ok":true,"action":"install","agent":"amp","path":"/Users/u/.config/amp/plugins/corral.ts",
 "status":"create","dry_run":false,"written":true,"warnings":[]}
```

  - `action`：`install` 或 `uninstall`。
  - `status`：做之前的状态。装：`create`／`same`／`overwrite`／`foreign`；卸：`remove`（是 corral 的，会删）／`absent`（没有）／`foreign`（不是 corral 的，不动）。
  - `written`：这次有没有真的写或删。`same`、`absent`、`foreign` 和 `--dry-run` 都是 `false`。
  - `warnings`：`foreign` 时说明那里的东西不归 corral，没动它。
- 做完后再调一次 `integration status` 刷新显示。

## canter（R56）

R56b 实现、部署后生效；之前的 corral 不认识 canter，当未知程序处理。设计见 DESIGN §7「接入 canter」。下面全是兼容新增，没有不兼容的改动。

- **开**：`corral start <名字> … -- canter …`，`kind` 为 `"canter"`；`--prompt`、`--cwd`、`--env`、`--label` 照旧，首句由 corral 放进 canter 的命令行。corral 自己加 `--session-file`、`--close-on-exit`；调用方自己传 `--session-file` 报 `usage`，自己传 `--close-on-exit` 则接受，corral 不再重复加。
- **`status`、`ls`**：
  - `state` 可能是 `starting`、`working`、`idle`、`blocked`、`exiting`、`unknown`。还没进会话（刚启动或卡在 canter 的信任框上）是 `starting`。`unknown`：部署前旧 corral 开的 canter、pen 太旧、连不上 canter 服务端超过 20 秒。
  - `interrupted`、`questions`、`command` 照本文件「被人打断的一轮」「提问框」「原始命令」各节；canter 的 `command` 给 shell 批准框的命令原文，`questions` 给提问框的题目和选项，同样 16 KiB 截断。
  - `interaction:{kind,count,running}`：含义同「Kimi 提问、批准与处理结果」一节；canter 不给 `resolved`、`action`。R58 兼容新增可选 `interaction.request`，见下节。
  - `unsupported:["pause","sandbox"]`：只有 canter 有这个字段，别家输出不变。前端据此事先不给 canter 显示暂停、不给选 fence 档案。
  - `sandbox` 对 canter 恒为 `null`：这个字段只指 fence。canter 自带的沙箱 corral 不报；它和 fence 是两回事。带 `--yolo` 打开的会话不套自带沙箱，不管 canter 配置怎么写；不带时按配置（默认开）（canter P2-198）。
- **`pause`、`resume`**：对 canter 报 `{"ok":false,"error":"unsupported_kind","name":…,"message":…}`，退出码 1。例外：pen 报 `paused:true` 时允许 `resume`，用于恢复旧版 corral 已经暂停的 canter；agent 没在跑时 `resume` 报 `not_found`。和 `unsupported`（退出码 9，旧 pen 要 `corral upgrade`）是两回事，不要显示成「要升级」。
- **`start --sandbox <档案>`，或从父实例继承了 child-sandbox 档案**：开 canter 报 `unsupported_kind`，退出码 1，不起 pen，不退成无墙。
- **`stop`**：没确认 canter 服务端上的会话关掉时，输出多一个 `remaining_sessions:["s-…"]`，仍 `ok:true`、退出码 0；全关了就没有这个字段。正常停一次最多约 18 秒（HUP 3 秒、TERM 3 秒，再等会话关闭最多 12 秒）；线程异常时 pen 另设 agent 退出后 15 秒的上限，超时把跟过的会话列进 `remaining_sessions` 并退出，`--timeout` 要留够。
- **`upgrade`**：换到跟不了 canter 的程序时报 `incompatible`、退出码 9；`--all` 时该错误列在对应的 `results` 项里。
- **`integration status`**：多一行 `{"kind":"canter","path":…,"version":…,"hooks":"launch","skills":[{"target":"codex",…}],"unsupported":["pause","sandbox"]}`，登记顺序在 kimi 之后；没有 `install` 段，不加状态来源字段。
- **其余**：`reply`、`wait`、`send`、`keys`、`read`、`attach` 用法不变。

### canter 最前面的请求与 `corral answer`（R58）

`status` 的 `interaction.request` 仅提供主会话最早未解决的请求；多个主框仍只给第一个，存在任何子 agent 请求时省略。没框、旧 pen 或状态无法核对时不提供，不可推断为已回答。其他家的字段不变。

```json
{"interaction":{"kind":"approval","count":1,"running":true,"request":{"id":"r-123","kind":"approval","tool":"write","file":{"text":"notes.txt","truncated":false},"content":{"text":"hello","truncated":false},"available_decisions":["accept","acceptForSession","decline"]}}}
```

- `id` 是 canter 原请求编号；`kind` 保留 `userInput`、`approval`、`sandboxApproval`、`planApproval` 等原类型。
- `approval`／`sandboxApproval` 带 `tool`、`available_decisions`（保留服务端原决定，不代表 pony 支持全部决定）；write／edit 带 `file:{text,truncated}`，是 arguments.path 原文。write 另带可选 `content:{text,truncated}`，是 arguments.content 原文；edit 另带可选 `edits:{text,truncated}`，是 arguments.edits 数组的带缩进 JSON 文本（各项 oldText/newText），不是实际执行后的 diff。字段缺失或类型不符为 null，旧 reader 可忽略。shell 命令仍在顶层 `command`，提问题目仍在 `questions`。
- `planApproval` 带 `plan:{text,truncated}`，保存计划正文。file、content、edits、plan 各按原始 command 同样的紧凑 JSON 16 KiB 限制截断，保留 Unicode 字符边界；edits 截断后的 text 可能不是完整 JSON，必须先看 truncated。
- pony 的 shell 命令沿用 R47c 可读性限制；完整非空计划不超过 1000 字，检查 Cf 和除换行／制表符外的 Cc，不限连续空白。write／edit 必须有完整路径和内容，路径加内容不超过 1000 字且可读，edit 还核对 JSON 解码后的 oldText/newText。字段缺失、截断、超限或不可读时只给拒绝并说明原因；文件内容允许正常缩进。旧 corral 没有改动内容时不给文件允许按钮，paddock 现有调用不用动。

新命令：

```text
corral answer NAME --instance INSTANCE --request ID --option LABEL
corral answer NAME --instance INSTANCE --request ID --text TEXT
corral answer NAME --instance INSTANCE --request ID --allow-once
corral answer NAME --instance INSTANCE --request ID --approve-plan
```

四种回答恰选一种。只支持 canter 的公开回答接口，不往终端按键、不调用普通 send。实例必须匹配，原请求必须仍是可核对的最前面一个，暂停、最近 30 秒人工输入、另一回答或升级进行中均拒绝。会话从 corral 的公开 `canter-session.json` 读取并核对主会话，服务端从其中 stateDir 的 `server.json` 发现；只读这两个公开文件。向 `POST /v1/sessions/{会话}/requests/{请求}` 送 `clientName:"corral"`。

- `--option` 送 `answer:{type:"option",label:LABEL}`；`--text` 送 `answer:{type:"text",text:TEXT}`，非空白且不能含 CR/LF，原文不改写。
- `--allow-once` 仅对普通 approval、工具 shell／write／edit、available_decisions 含 accept 生效，送 `decision:"accept"`；不支持 sandboxApproval、MCP 或其他工具，不支持持久放行。
- `--approve-plan` 仅对 planApproval，送 `plan:{decision:"implement",approvalPolicy:"alwaysAsk"}`；不提供清空上下文或继续计划。
- 成功退出 **0**：`{ok:true,name,instance,request_id,written:true,submitted:true,confirmed:true,already_resolved:false}`。already_resolved 为 true 表示已被别处处理，服务端没有再次作答，仍退出 0；只证明请求已处理，不代表模型已消费答案。
- 明确没答上退出 **7**：`answer_failed`（发现／连接／首次写失败，或带 code/message 的完整 HTTP 4xx 拒绝）、`request_changed`（框或主会话换了）、`restarted`（实例变了）、`answer_busy`。发送前拒绝及 answer_failed 带 `written:false,submitted:false,confirmed:false`；restarted 来自既有实例保护，可能不带这三个字段。
- 开始写后超时、断开、5xx、损坏回执或 CLI 丢失 pen 回执退出 **3** `not_delivered`：`written:null,submitted:null,confirmed:false`，结果不明，**不能重答**。
- 不支持的 agent、旧 pen、没有可核对的公开会话／请求退出 **9** `unsupported`；近期人工输入 **8** `human_active`，暂停 **10** `paused`，参数错 **1** `usage`。这些都不回退按键。
- 退出 **1** 的 `state_check_failed` 表示 pen 算不出状态、回答没有发出，带 `written:false,submitted:false,confirmed:false`；pony 说明「无法核对 canter 的框，没答；请回电脑处理」，不报结果不明。

请求线程的连接最多等 500 ms，发送和读取回执共用 2 秒截止；pen 保持响应，线程未收回时拒绝升级。corral 不自动重试；pony 在发送前存盘消费记号，连点／重启不重答，already_resolved 或框消失时撤按钮并说明已在别处答过。线程多行答案明确未送，请改一行；文字原样发送，原提醒仅展示前 200 字，全文在用户原线程消息里。拒绝／打断仍沿用 R56c 的一次 Esc 和单框核对。

对 paddock：命令和字段均为兼容新增，现有调用不用动；若要使用回答接口，paddock 在自己的任务接。新旧 corral 可继续读同一批 agent；旧 CLI 不认识 answer，新 CLI 遇到旧 pen 报 9。部署 pony 前须使它调用新版 corral，并由用户安排目标 canter 的 pen 升级；不涉及钩子或共用 helper。

## sandbox 与 `fence`（R17b）

这些都是兼容新增。paddock 当前用法不用改；P5-120 接入档案选择、卡片小锁、拒绝记录及 Settings 规则展示。前端通过 PATH 找 `fence`；远端先 `command -v fence`，再试 `~/.local/bin/fence`，检查 `--version` 的 `contract`。未安装时不提供 sandbox 选项。

### `corral start NAME [--sandbox <档案> | --no-sandbox] … -- <命令>`

加 `--sandbox` 就通过 fence 起 agent；没设子 agent 档案时，不加参数保持原行为，派活技能不默认加。R18 起也可继承调用者当下的子 agent 档案，或用 `--no-sandbox` 让这一次不套墙（见下节）。corral 不依赖 fence 包，只调用以下命令：

```text
fence check --profile <档案> --kind <原种类> --cwd <目录>
fence run --profile <档案> --kind <原种类> --agent <名字> --instance <实例>
          [--read <路径>]… [--write <路径>]… -- <含钩子与首句的原命令>
```

先用绝对路径的 `CORRAL_FENCE`，否则用 corral 真实程序所在目录的 `fence`；CLI 检查成功后把该路径传给 pen。fence 不认识 corral 的状态目录，所需管道和 helper 只经 `--read/--write` 传入。

`start`、`status`、`ls` 中每个 agent、`where` 增加 `sandbox:{"profile":"dev"}`；未套墙或旧格式记录为 `null`。`meta.json` 增加 `sandbox:{"profile":"dev","fence":"/absolute/path/fence"}`，`argv` 仍是原来的 agent 启动参数，不含 fence 包装。原种类识别、钩子与首句不变；stop/pause/resume 沿用 pen 的进程管理。

新增启动错误（退出码 1，均不起 pen）：

- `sandbox_unavailable`：找不到或无法执行 fence，或 `CORRAL_FENCE` 非绝对路径。
- `sandbox_failed`：fence 检查未同时返回退出码 0 与 `ok:true`；`fence` 字段携带其原始 JSON 错误。

墙内继承 `FENCE_RUN`。PATH 上的 `~/.local/bin/corral` 通常处于 HOME 禁读范围，shell 常报找不到或没权限（通常退出码 127）；corral 程序读得到、能执行时，用户命令才报 `sandbox`、退出码 6，message 为 `running inside fence`，`__hook`、`guide` 仍可用。两种情况都不能再派活，不为保证退出码 6 放开 HOME。

检查与运行之间条件变化、srt 初始化失败时，start 可能已经返回成功；随后 agent 停止，退出码 125。已有运行记录的 fence 执行 runner 失败、runner 捕获的自身或 srt 错误，原因保存在 `fence denials` 的 `exit.message`；agent 退出、状态目录被清理后，`corral read` 读不到终端。创建运行记录前的失败仍只向 stderr 报错。fence 不会回退成无 sandbox 运行。runner 正常结束时透传原程序的退出码或信号；runner 意外先死时 pen 清理剩余进程组。

### `corral child-sandbox NAME [<档案> | --clear]`（R18）

给正在运行的 NAME 设定它之后通过 `corral start` 派出去的 agent 用哪个 fence 档案。随时可改，从下一次 start 起生效；不改变 NAME 自己或已经运行的子 agent。默认没有设定。corral 自己保存设置，不依赖任何前端或技能指令。

- `corral child-sandbox NAME <档案>`：先执行一次 `fence check --profile <档案>`（不带种类），成功才保存。fence 的定位和检查成功条件与 `start --sandbox` 一致；失败报 `sandbox_failed`、找不到或无法执行报 `sandbox_unavailable`，退出码 1，原设置不变。
- `corral child-sandbox NAME --clear`：清除设定，不需要 fence。
- `corral child-sandbox NAME`：只查，不需要 fence。

三种操作成功都输出一行 JSON、退出码 0：

```json
{"ok":true,"name":"ranch/main","instance":"0123abcd4567","child_sandbox":{"profile":"dev"}}
```

没有设定时 `child_sandbox:null`。NAME 不在运行时三种操作都报 `not_found`、退出码 2。档案与 `--clear` 同时给、多余或缺少参数报 `usage`、退出码 1。

设定或清除在写入前复核 instance；发现目标已停止或重开时，报 `restarted`、退出码 1，不写回旧设置。这次复核用于挡住 fence 检查期间的重开，不提供跨重启的事务保证：复核与写入之间仍有并发窗口。

`status` 和 `ls` 的每个 agent 增加 `child_sandbox`，同样为 `{"profile":"dev"}` 或 `null`。没设、旧记录没有这个文件、记录的 instance 对不上、记录读不了或格式坏时，查询显示 `null`；启动时对坏记录的处理更严格，见下文。

设置保存在 agent 状态目录的 `child-sandbox.json`，原子写入，内容为 `{"instance":"0123abcd4567","child_sandbox":{"profile":"dev"}}`；清除写成同 instance 的 `child_sandbox:null`。只认同一次运行，不向 pen 增加请求；旧 pen 管的 agent 也可设定。文件列入状态目录的清理清单；agent 退出且目录仍有 `lock` 时，由新版 `ls` 随目录清理。旧 CLI 清掉 `lock` 后留下的文件，新版 `ls` 也不会发现和清理；同名用新版 `start` 重开时才清掉，不主动扫描无 lock 的目录。

`corral start` 的优先次序：

1. 同时带 `--sandbox <档案>` 与 `--no-sandbox`，报 `usage`（退出码 1），不起 agent。
2. 显式 `--sandbox <档案>` 使用指定档案；显式 `--no-sandbox` 这次不套墙。两者都会跳过调用者的设置读取。
3. 否则，以调用环境中的 `CORRAL_NAME`、`CORRAL_INSTANCE` 识别调用者，先读取当下的 `child-sandbox.json`，以这次读取为本次 start 的设置快照。没有文件、已清除或记录属于其他 instance，直接走原行为，不查询 pen。有可能生效或损坏的设置时，以本地运行锁和 `meta.json` 的 instance 确认调用者仍是同一次运行，不等待 pen 的 socket 回复。记录 instance 匹配且设了档案，等同 `--sandbox <档案>`，照常再次执行带种类、工作目录的 fence 检查，错误码也相同。
4. 没有这两个环境变量、调用者不在跑、instance 不匹配、没有文件或已清除，都保持原行为，不额外失败。

确认调用者仍是同一次运行后，文件在但读不了、JSON 无法解析、没有有效 instance，或匹配 instance 的设置格式错误，报 `child_sandbox_unreadable`（退出码 1），不起 agent，不当作不套墙。检查运行锁失败，或锁仍被持有而 `meta.json` 读不了、格式坏、缺少有效 instance 等无法确认调用者状态时，也报这个错误，不回退为无墙。锁已释放、锁不存在、metadata 明确属于其他 instance 时，才按调用者已停止或重开处理。能读出不同 instance 的旧设置直接忽略。坏设置可用设定或清除命令覆盖。

`start` 输出和之后 `status` 的 `sandbox` 仍表示这个 agent 实际使用的档案，不另加是否继承的字段。`FENCE_RUN` 防护不变，墙内也不能靠 `--no-sandbox` 再派活。

兼容新增：旧 CLI 不认识 `child-sandbox` 命令和 `--no-sandbox`，也不读取这个文件；用旧 CLI 发起的 `start` 不会继承档案。旧 CLI 的 `ls` 不清理这个文件，并可能删除用于发现目录的 `lock`；此时新版 `ls` 也不会清理残留，同名用新版 `start` 重开时才清掉。instance 不匹配保证不会误用旧设置。要让设定生效，派活所用的 CLI 必须是 R18 或更新版本，无需升级父 agent 的 pen。

对 paddock：P5-141 调用 `corral child-sandbox`，读取 `ls` 的 `child_sandbox` 做勾选；paddock 现有调用保持兼容，在自己的任务中接入。

### fence 输出约定

前端命令均只输出一行 JSON；成功 `ok:true`、退出码 0；失败 `ok:false`、`error`、`message`、退出码 1。忽略未知字段、显示未知取值。内部 `run` 不属于前端命令，启动失败向 stderr 输出、退出码 125；启动后的终端与退出状态属于 agent。

`fence --version`：

```json
{"ok":true,"version":"0.1.0","contract":"1","srt":"0.0.80","node":"v24.13.1"}
```

`node` 是打包时记录的版本；尚未打包、没有运行时记录时为 `null`，能否运行交给 `check`。

`fence profiles`：只读，列出档案、种类数据和模型服务。

```json
{"ok":true,"profiles":[{"name":"dev","description":"在工作目录里改代码、编译、测试、提交；HOME 默认不可读。Codex 在 macOS 开启 trustd，会削弱网络隔离","source":"builtin","path":null,"overrides_builtin":false}],"kinds":[{"kind":"claude","source":"builtin","services":["anthropic"]},{"kind":"codex","source":"builtin","services":["openai"]},{"kind":"kimi","source":"builtin","services":["kimi"]},{"kind":"omp","source":"builtin","services":[]},{"kind":"pi","source":"builtin","services":[]}],"services":[{"name":"anthropic","source":"builtin"},{"name":"deepseek","source":"builtin"},{"name":"kimi","source":"builtin"},{"name":"openai","source":"builtin"},{"name":"opencode","source":"builtin"}],"local":{"path":"/Users/u/.fence/local.toml","exists":false}}
```

`source` 为 `builtin` 或 `user`。用户同名文件整份替换内置档案，`path` 为该路径、`overrides_builtin:true`。读不了或数据格式错误仍列出该项，多一个 `error` 对象；整条命令仍为 `ok:true`。

`fence check --profile <档案> [--kind <种类>] [--cwd <目录>]`：只读，不创建运行记录或 mkdir 目录。cwd 默认当前目录；不带 kind 只检查档案和本机补充；带 kind 再合并种类、模型服务与工作区 `.fence.toml`。检查程序、固定 node/srt 和 Linux 的 bwrap/socat/rg。

```json
{"ok":true,"profile":"dev","kind":"codex","platform":"macos","cwd":"/Users/u/w/x","layers":[{"source":"profile","name":"dev","origin":"builtin"},{"source":"agent","name":"codex","origin":"builtin"},{"source":"service","name":"openai","origin":"builtin"},{"source":"repo","path":"/Users/u/w/x/.fence.toml"}],"settings":{"network":{"allowedDomains":["chatgpt.com"],"deniedDomains":[],"allowUnixSockets":["<运行时才有>"]},"filesystem":{"denyRead":["/Users/u"],"allowRead":["/Users/u/w/x"],"allowWrite":["/Users/u/w/x"],"denyWrite":["/Users/u/w/x/.fence.toml","/Users/u/.fence"]},"allowPty":true,"enableWeakerNetworkIsolation":true},"env":{"TMPDIR":"<运行时才有>","TMPPREFIX":"<运行时才有>/zsh","CLAUDE_CODE_TMPDIR":"<运行时才有>"},"args":["-c","projects={\"/Users/u/w/x\"={trust_level=\"trusted\"}}"],"skipped":[],"warnings":["weaker_network_isolation: 削弱网络隔离（com.apple.trustd.agent）"],"runtime":{"node":{"path":"/Users/u/.nvm/versions/node/v24.13.1/bin/node","version":"v24.13.1","ok":true},"srt":{"version":"0.0.80","ok":true}}}
```

示例的路径、域名和参数列表已缩短。`settings` 为实际合并规则；运行时专有的 `${tmp}` 显示为 `<运行时才有>`。`skipped:[{entry,reason}]` 列出缺值或不存在的读路径，`warnings` 列出环境覆盖与平台差异。Codex 默认 trustd 规则会削弱 macOS 网络隔离。

R29：内置 `dev` 新增 `mcp.exa.ai`、`github.com`、`api.github.com`、`raw.githubusercontent.com`、`codeload.github.com`、`objects.githubusercontent.com`、`docs.rs`、`doc.rust-lang.org`、`static.rust-lang.org`。四家种类的 `args` 加入 Exa MCP 临时接入参数，提供免 key、有限频的 `web_search_exa` 和 `web_fetch_exa`；pi 的扩展、omp 的插件资源由 `run` 写到实例 `${tmp}/fence-exa`，不修改各家全局配置。用户同名覆盖仍整份替换。原读写权限不变，GitHub 推送不被专门阻止（用户 10-20 决定），任务书自行约束推送。兼容新增，paddock 不用改。

Codex 使用每次运行独立的 `fence_exa_${run_nonce}` server 名；`${run_nonce}` 是系统随机源产生的 128 位随机值，以 32 位十六进制展开，`check` 显示 `<运行时才有>`。这是为了避免 Codex 递归合并旧同名表的认证字段；fence 不读取 Codex 配置查重。Codex 工具名为 `mcp__fence_exa_<随机值>__web_search_exa`／`mcp__fence_exa_<随机值>__web_fetch_exa`，不能固定完整名称，需使用当次工具目录；其余三家名称不变。此变化不改 corral／paddock 的命令、JSON 或退出码。

R30 替代 R29 的固定资源：`data/mcp/` 提供 HTTP MCP 服务器，`$FENCE_HOME/mcp/` 同名整份替换；档案顶层 `mcp` 数组决定选择，本机 `local.toml` 顶层同名数组整份替换，空数组关闭。内置 `dev` 仍选 Exa，URL 带搜索与读网页两个工具，域名由服务器 URL 自动加入。各家接入改由种类 `[mcp]` 的参数及文件模板生成，临时资源位于 `${tmp}/mcp/<服务器名字>/`。旧自定义种类需自行补模板；不自动改用户配置。

R48f：指定种类没有 `[mcp]` 时，所选 MCP 不生成参数、文件，不额外放行其域名，`layers` 不列其 MCP 来源；选择非空时 `warnings` 给出 `mcp_skipped: <种类> 没有 [mcp] 模板，跳过所选 MCP`。自定义的无模板种类不再自动放行 MCP 域名，需要的在种类 `domains` 里自己写。所有 key 源及链接目标仍强制禁读；不指定种类的 `check` 仍验证、预览档案的 MCP。已有四家内置模板不变。Kimi 按用户决定使用自带服务端搜索、读网页，不走 Exa：2.3.1 的 [commands.ts](https://github.com/MoonshotAI/kimi-code/blob/684bae9ea6a437f3bae98bba1dcb797a917d500b/apps/kimi-code/src/cli/commands.ts) 没有一次性 MCP 配置参数，[configLoader.ts](https://github.com/MoonshotAI/kimi-code/blob/684bae9ea6a437f3bae98bba1dcb797a917d500b/packages/agent-core-v2/src/app/mcpConfig/configLoader.ts) 只加载固定用户／项目路径。不改用户全局配置。

Kimi 可显式 `--sandbox dev`，也继承主控的 `child-sandbox dev`；墙内不能再开 agent。整个 `${home}/.kimi-code` 可写以支持会话、索引及同目录原子写，config.toml、tui.toml、region、server.token、device_id、mcp.json、plugins、AGENTS.md、skills、agents、workspace-trust、bin 禁写。用户 10-24 允许 credentials 写入以自动续期：墙内原本就要读凭证，新增风险是可能改坏登录；Claude Code 经钥匙串也能在墙内续期。其余配置和身份路径仍禁写。原生缓存放本次临时目录，关闭墙内文件 watcher、自动更新和遥测。Kimi 模型服务只新增实测所需的 `api.kimi.com`、`auth.kimi.com`，不额外放行搜索、读网页的目标域名。

不提供会话间隔离：墙内能读写所有 Kimi 会话的历史、批准记录和定时任务，墙外恢复这些会话时会生效；套过墙的会话不要在墙外直接恢复。`${home}/.kimi-code` 下的 server.token、device_id、credentials/mcp/、别的项目的会话、user-history、file-history 墙里都可读；种类数据目前不支持 `deny_read`。

Kimi 全局 hook 在 `FENCE_RUN` 与实例匹配时，父进程校验容许多一层 runner；macOS 用系统进程信息接口核对父 PID，避免墙内不能执行的 setuid `/bin/ps`。嵌套 Kimi 仍不记事件，其他家的 hook 行为不变。新增种类／服务及技能说明保持兼容，命令、JSON 字段和退出码不变，paddock 不用动。

`fence profiles` 兼容新增 `mcp:[{"name":"exa","source":"builtin"}]`（用户项、错误项沿用其他数据组约定）；`check/run` 的 `layers` 新增 `{"source":"mcp","name":"exa","origin":"builtin"}`。`check` 不读取 `$FENCE_HOME/keys/<名字>` 的 key，预览的认证头为空；`run` 才将选中服务器的 key 按 `auth.header`、`auth.prefix` 注入对应配置。Claude 只传 0600 配置文件路径；Codex `env_http_headers` 只引用本次专用环境变量，真实值只通过子进程环境传入，不进入输出的规则 `env`、启动参数、shell 参数或 fence 运行记录。所有 key 源条目及符号链接真实目标均强制禁读，与 MCP 选择无关。agent 仍能看到专用环境或临时配置里的 key。准备失败清理本次新建的实例目录，保留启动前已存在的路径；清理失败在原错误上兼容新增 `cleanup_errors` 路径／原因列表。详见 `crates/fence/README.md`。命令、退出码和现有字段保留，paddock 不用改。

错误码：`usage`、`unknown_profile`、`invalid_data`（附 `problems:[{source,path,message}]`）、`unsupported_kind`（附 `supported:[…]`）、`no_service`、`program_not_found`、`bad_cwd`、`runtime_missing`、`not_found`。amp/agy 本轮无数据，使用 sandbox 时返回 `unsupported_kind`。

`check` 在合并时校验域名和可选端口，错误返回 `invalid_data`，附规则来源和 `domains[索引]`；`run` 复用同一校验，在创建运行记录和启动程序前失败。允许 `*.example.com`、`example.com:443`、`[::1]`、`[2001:db8::1]:443` 等 srt 格式；端口为 1–65535，不带前导零。

`fence denials --agent <名字> [--instance <实例>] [--limit <n>]`：只读，未给实例时取该名字最近一次运行；前端宜传 `corral status` 的 instance，避免重名混淆。limit 默认 200，取最后 n 条并保持时间顺序；`--limit 0` 返回 `denials:[]`，仍给出 `counts`；没有匹配记录返回 `not_found`。

```json
{"ok":true,"agent":"ranch/dev-x","instance":"0123abcd4567","profile":"dev","kind":"codex","started":1760760000.1,"running":false,"exit":{"code":0,"signal":null,"t":1760760200.1},"monitors":{"network":true,"files":true},"counts":{"network":1,"file-read":0,"file-write":0,"other":0},"denials":[{"t":1760760123.4,"type":"network","target":"example.com:443","detail":"deny network-outbound example.com:443 (not on the allow list)"}],"truncated":false}
```

类型为 `network`、`file-read`、`file-write`、`other`；不认识目标时 `target:null`。running 表示 runner 尚在运行；exit 来自 runner 的退出记录，没有则为 null。网络记录来自 srt 代理，macOS 文件记录来自系统日志，Linux 文件记录是 seccomp 对写尝试的诊断提示，路径可能不准且没有读记录。srt 没有监视器健康接口，因此 `files` 只有收到文件事件后才为 true；false 表示尚未证实能记录，文件拒绝还可看 agent 终端。

Linux 的 `deny <syscall> <路径>` 事件归为 `file-write`，`target` 为上游报告的路径，收到后同样置 `monitors.files:true`；不因此把写尝试诊断视为准确的文件访问审计。

R19：`counts` 按 `type` 统计这次运行全部已记录条目，不受 `--limit` 影响；`network`、`file-read`、`file-write`、`other` 四个键总在，没有为 0，未知类型按原值另加键。`truncated:true` 时也只统计已记下的条目。fence/runner 自身或 srt 失败的退出记录可带 `message`，例如 `{"code":125,"signal":null,"t":1760760200.1,"message":"srt initialization failed"}`；只保存运行时自身错误说明，不保存 agent 命令或首句。agent 自己退出（包括退出码 125）不加 `message`。旧记录可能没有这些字段。对 paddock：P5-120 按约定忽略新增字段，不改也能用；卡片若要省掉拉全量，在 paddock 自己的任务里改用 `counts`。

记录在 `$FENCE_HOME/runs/<实例>/`（默认 `~/.fence/runs/`），由墙外的 fence/runner 写：`run.json`、0600 的 `settings.json`、`denials.jsonl`、`monitor.json`、`exit.json`。拒绝日志最多 5 MiB，满了停写并报 `truncated:true`；不保存完整 agent 命令或首句。`--limit` 仅限制返回条数，不改变 truncated。文件事件可能漏记，`files:true` 只证明收到了文件事件，不保证覆盖每次拒绝；`truncated:false` 也不代表上游日志没有遗漏。

临时目录在 `${XDG_CACHE_HOME:-~/.cache}/fence/tmp/<实例>`，与记录分开，起 agent 前创建并按档案放行读写。每次启动清理已结束超过 7 天的记录和它对应的临时目录。整个 `$FENCE_HOME` 及工作区 `.fence.toml` 始终禁止写。

内置 `dev` 档案设 `TMPDIR=${tmp}`、`CLAUDE_CODE_TMPDIR=${tmp}`、`TMPPREFIX=${tmp}/zsh`。srt 0.0.80 会把墙内 `TMPDIR` 改成 `CLAUDE_CODE_TMPDIR`（其次是旧名 `CLAUDE_TMPDIR`，都没有则为 `/tmp/claude`）；R20 起 Claude Code、Codex、pi、omp 使用 `dev` 时，墙内实际 `TMPDIR` 都是各自实例的 `${tmp}`，zsh 的 heredoc 也写在这里。用户整份替换的同名档案需自行补上这些环境项；后续数据层仍可覆盖环境变量。

R20 兼容新增 `unix_sockets`：具体绝对路径的字符串数组，支持现有 `${…}` 占位符、不许 `* ? [` 通配符。档案、种类数据和本机 `local.toml`（含其 `[macos]`、`[linux]` 段）可用，按路径取并集；仓库 `.fence.toml` 不开放此键，写了返回 `invalid_data`。未配置时不放行；内置 `dev` 默认 `unix_sockets = ["${tmp}"]`。

- macOS：合并后映射到 `settings.network.allowUnixSockets`，允许所列路径及其子路径的 unix socket bind 和 connect。路径沿用写保护的逐组件符号链接解析，输出最终真实路径（如 `/tmp` → `/private/tmp`）；尚不存在的后缀保留，断链、循环或其他解析错误报 `invalid_data`。`check` 中 `${tmp}` 仍显示 `<运行时才有>`，不创建目录。
- Linux：srt 不能按路径放行 unix socket，此项不生效；有合并路径时 `check` 的 `warnings` 包含 `unix_sockets: Linux 不能按路径放行 unix socket，已忽略`，实际 `settings.network` 不含 `allowUnixSockets`。不使用 `allowAllUnixSockets`，Linux 实测留 R17c。

`unix_sockets` 不额外放行文件读写、不改变对外网络规则；默认仅放行各实例 `${tmp}` 下的 unix socket，worktree、HOME 的其他位置、`/tmp/claude`、其他临时目录和系统 socket 不因此放开。对 paddock：不用改 `.fence.toml`；合并部署后由 paddock/main 用 Claude Code、Codex 测试 agent 跑 paddock 全量测试复验。

这些强制保护路径以及数据层所有 `deny_write` 同时保护原路径、解析途中每一个符号链接节点和最终真实目标，包含中间目录组件及多跳链接，防止通过替换中间链接更换规则。末级路径尚不存在时，解析已有父目录后保留不存在的后缀；链接自身的目标必须存在，断链、循环或其他解析错误返回 `invalid_data`，拒绝启动。

新 CLI 读旧 metadata 得到 sandbox:null；旧 CLI 忽略新增字段，但不能使用 `--sandbox`。新旧 pen 升级快照原样携带 metadata，runner 不随 pen 升级切换版本；仍有 runner 使用的旧版本目录不能清理。

## `pony status`（R38）

`pony status` 是 ranch 的另一条命令（聊天软件机器人 pony，见 `docs/DESIGN.md` §10），不是 corral 的子命令，也不要求 corral 在跑。它只读本机文件（配置、`run/status.json`、锁），不联网、不调 corral、不碰 agent，几毫秒返回，可以每几秒调一次。输出一行 JSON，不输出 token、用户 ID 和消息内容。

找命令：先 PATH 上的 `pony`，找不到试 `~/.local/bin/pony`（launchd、桌面程序常没有 `~/.local/bin` 在 PATH 里），和找 corral 一样。找到后用 `pony --version` 确认，输出 `{"ok":true,"version":"0.1.0","contract":"1"}`；`contract` 不是 `"1"` 的不按这一节解析。两处都没有就是「未安装」。

成功退出 0，`ok:true`。没配置、没在跑、连不上都是 `ok:true` 里的数据，不是错误；只有参数错报 `usage`、退出 2。

```json
{"ok":true,"contract":"1","version":"0.1.0",
 "config":"ok","config_message":null,
 "service":"installed",
 "running":true,"pid":41234,"started":1792550000.5,"last_exit":null,
 "chats":[
  {"kind":"slack","connection":"connected","since":1792550003.1,"reason":null,"message":null,
   "workspace":"firegnu","bot":"pony","other_connections":0,
   "channels":[
    {"id":"C0AAAAAAAAA","name":"paddock","private":true,"repo":"paddock","problem":null},
    {"id":"C0BBBBBBBBB","name":null,"private":null,"repo":"ranch","problem":"not_member"}]}]}
```

| 字段 | 含义 |
| --- | --- |
| `ok` | 成功时为 `true`；参数错时为 `false`，报 `usage`、退出 2。 |
| `contract` | 这一节的格式版本，现在是 `"1"`。 |
| `version` | pony 的版本，只用来显示。 |
| `config` | `ok`、`missing`（没有配置文件：这台机器没开）、`invalid`。 |
| `config_message` | `config` 不是 `ok` 时的说明。`invalid` 时写文件、位置和原因；凭证文件的错不带原文。在跑的 pony 遇到改坏的配置会继续用旧的，这里照样报 `invalid`。`ok` 时为 `null`。 |
| `service` | `installed`、`not_installed`、`unsupported`（非 macOS）。 |
| `running` | 有 `pony run` 拿着锁。 |
| `pid` | 拿着锁的 `pony run` 的进程号；`running` 为真时才有。 |
| `started` | 那次运行开始的时间，Unix 秒（可带小数）；`running` 为真时才有。 |
| `last_exit` | 没在跑时上一次为什么退出：`{"at":…,"code":"secrets_too_open","message":"…"}`；不知道时为 `null`；在跑时为 `null`。`at` 是 Unix 秒。 |
| `chats` | 配置里每家一项，按 pony 的登记顺序。没配置时是空数组。 |
| `chats[].kind` | 适配器，现在只有 `slack`。前端照列表画，不写死。 |
| `connection` | `connected`、`connecting`（第一次连或正在重连）、`failed`（连不上，等着重试）、`off`（pony 没在跑）。 |
| `since` | 进入当前 `connection` 的时间，Unix 秒（可带小数）；不知道时（没跑过、或上次没留下退出记录）为 `null`。 |
| `reason`、`message` | `failed` 时的原因代码和说明；其他情况为 `null`。代码有：`secrets_missing`、`secrets_too_open`、`secrets_invalid`、`auth_failed`、`socket_mode_off`、`network`、`rate_limited`、`slack_error`；以后可能加，不认识的照 `message` 显示。 |
| `workspace`、`bot` | 连上后由 `auth.test` 得到的工作区名、机器人名；没连上过时为 `null`。 |
| `other_connections` | Slack 报的除自己以外的连接数，大于 0 说明可能有另一台机器也开着。 |
| `channels` | 配置里绑的频道，按配置顺序。 |
| `channels[].id` | 配置里写的 Slack 频道 ID，总有。 |
| `channels[].repo` | 这个频道绑的仓库，总有。 |
| `channels[].name` | 频道名；连上并查过之后才有，否则为 `null`。 |
| `channels[].private` | 是否私有；连上并查过之后才有，否则为 `null`。 |
| `channels[].problem` | `null` 或 `not_member`（机器人没被邀请进去）、`not_found`、`archived`；以后可能加。 |

paddock 怎么显示（P5-147 定样子，这里只说数据怎么对应）：

- `config: missing`：「未配置（只在要用的那台机器上配）」。
- 没在跑：显示 `last_exit.message`；`service: not_installed` 时提示怎么装。
- 连没连上：`connection` 加 `reason`、`message`；`other_connections > 0` 时显示警告。
- 绑了哪些频道：`channels` 每项 `#name`（没有就显示 `id`）→ `repo`，有 `problem` 的标出来。
- 遇到没写的字段要忽略，不认识的取值要能显示，和本文开头的规矩一样。

对 paddock：只是兼容新增，不改 corral 的命令、JSON、`~/.corral`，paddock 现有功能不用动。R38b 合并后就可以照这一节开 P5-147（用户 10-21 定）；R38c 部署之前 PATH 上还没有 `pony`，按「未安装」显示。设置页照 `chats` 列表画，不写死 `slack`。

## `ranch swarm`（R86）

讨论要用户点名才开。agent 可以建议，不能自行开讨论场。分工写由组长看过代码再拆，每场都等用户同意分法才开工（R98，见本节末尾）。各家免确认、不套沙箱。讨论场「只看材料、不改文件」靠提示约束。开场的 agent 设了 `child-sandbox` 时直接拒绝。开场者可以是用户，也可以是用户指定的 corral agent。无需 paddock 或常驻主控。

场号由本地日期和当天的序号组成，例如 `261231-1`。只有一场没解散时可省略场号。解散后凭场号仍能查看。除 `watch` 和 `guide` 外，每条命令向标准输出写一行 JSON，成功时 `ok:true`、退出码 0。

`ranch swarm --help` 或 `ranch swarm -h` 查用法，退出码 0。子命令最后一个参数是 `--help` 或 `-h` 时，只返回用法错误（`error:"usage"`，`message` 给出用法），退出码 2，不执行命令（R96）。`say --help` 不发留言、不占发言次数。paddock 现有调用不用改，插话或追问的整句话是这两个参数之一时会被拒收。从标准输入读的正文不受影响。

### 开场、旁观和管理

| 命令 | 效果 |
| --- | --- |
| `ranch swarm guide` | 给主控看什么题配什么人。向标准输出原样印出内置的 Markdown 说明，退出码 0，不读用户目录、不联网。旧版没有这条命令，退出码 2（R96） |
| `ranch swarm plan (--with <名单> \| --roster <文件或 ->)` | 只预览开场名单和分组，不开 agent（R97） |
| `ranch swarm start "<题目>" --with claude:2,codex [--task <编号>] [--advisor <corral 名字>]` | 也可以用 `--roster <文件>` 代替 `--with <名单>`。不分组时按名单新开参加者，再开一个 Claude Code 组长。开好就返回，邮差在后台主持讨论。中途开不起来则回收这次已开的 agent 并报错。超过 10 人自动分组，见下文 |
| `ranch swarm kinds` | 列出参加者人数范围、种类、强度和能否查模型 |
| `ranch swarm models <种类>` | 列出这一家可用的模型和各模型的强度 |
| `ranch swarm watch [<场>]` | 实时看留言和状态。Ctrl-C 退出观看，讨论照常进行 |
| `ranch swarm tell [<场>] "<话>"` | 插话写上留言板。写 `@codex` 下一个就叫它，写 `@组长 收场吧` 提前收场 |
| `ranch swarm ask [<场>] "<问题>"` | 结论出来以后、解散之前，让原班 agent 接着答。追问开始就返回 `show` 的整个对象，讨论在后台跑。可以一问再问 |
| `ranch swarm answer [<场>] <编号> "<回答>"` | 用户或开场时记下的主控回答总组长的第几个问题（R97b） |
| `ranch swarm stop [<场>]` | 停止叫人，不写结论。正在想的那家想完这次自己停，不能再写 |
| `ranch swarm close [<场>]` | 解散，只关本场开的实例。封存后留言板和结论只读。讨论中要先 `stop` |
| `ranch swarm show [<场>] [--after N]` | 给程序读的 JSON 快照，可只取编号大于 N 的留言 |
| `ranch swarm ls` | 列出所有场，新的在前 |

`start` 可用 `--file 题目.md` 代替直接写题目。`--cwd <目录>` 指定看材料的目录，默认当前目录。`--turns 4` 限制每人最多说几条，默认 4 条，含第一条，过目另算。`--minutes 20` 默认讨论 20 分钟，到点组长开始收场，再过 12 分钟无论如何结束。电脑睡着的时间不计入。

可用 `--task P5-266` 记下本场讨论的任务编号（R94）。编号原样保存在本场记录里，不检查格式、不查任务文件，也不加到提示词或 agent 标签里。空白、缺值或重复指定都报用法错误，退出码 2。

每人先独立说一条，之后一次叫一人。优先叫被 @ 的，否则叫最久没说话的。每 N 条参加者留言请组长协调一次。次数用完、到时间、连续 N 次没人说话或组长在留言中写【收场】，就请组长写初稿。N 是开场参加者人数的一半，向上取整，至少 3（2 到 6 人用 3，7 到 8 人用 4，9 到 10 人用 5）。追问也用这个数。各人过目，说「同意」或指出最要紧的一处错。组长改定后结束，保留所有 agent 等用户解散。

讨论、分组、追问和分工写每轮结束后，邮差只通知开场的 agent 原实例。它忙着、卡在确认框、被暂停或暂时查不到状态时一直等，不设期限。等到空闲或出错停下，且用户最近 30 秒没操作过它的窗口，才用 `corral send` 送。原实例退出或同名重开就停。`corral` 没能启动或送话明确被拒（退出码 7、8、10）就继续等。可能已经写入却没确认收到的，不重送。追问、解散都不用等通知，解散后邮差仍会送，每轮最多送到一次。

开场时各说第一条最多等 8 分钟，过目最多等 4 分钟，分别从进入该阶段算起，不计电脑睡眠时间。仅出现 `needs_you` 不会提前放行。到时跳过未交的成员，后续轮次继续，迟到的留言仍收。`--minutes` 和最后期限照旧，先到的生效。

组长写初稿或改定时，空闲满 4 秒仍未交稿，邮差会提醒用 `ranch swarm conclude` 提交，并重送该阶段的留言和改定时所需的初稿。每个阶段最多重叫 2 次，仍未交就以 `failed` 结束，保留已有的 `draft`，这一轮的 `conclusion` 为 `null`。

各说第一条时收到的 `tell` 等这个阶段结束再送。讨论中随下一次叫人送到。写初稿和过目时也收，组长改定前会收到。开始改定、结束或被叫停后拒收，退出码 4 并说明原因。

### 开场名单、种类和模型（R95）

参加者共 2 到 30 人，组长和总组长另算。`--with` 和 `--roster` 必须给一个，只能给一个。

- `--with claude:2,codex` 开两个 Claude Code、一个 Codex，模型和强度都用各家默认值。数量省略时是 1，同一种类只能写一次。写成 `--with claude:0` 时提示「名单第 1 项的数量必须大于 0」。
- `--roster 名单.json` 读文件，`--roster -` 从标准输入读同样的 JSON。同一种类可以有几行，按顺序展开。`count` 省略时是 1。`leader` 可省略，只能写 `model`、`effort`。参加者和组长没写哪一项就不传那一项参数。模型名原样交给那一家，不查模型列表。

```json
{"members":[
  {"kind":"claude","model":"opus[1m]","effort":"high","count":2},
  {"kind":"claude","model":"sonnet"},
  {"kind":"codex"}],
 "leader":{"model":"opus[1m]","effort":"high"}}
```

上例按种类编号为 `claude`、`claude-2`、`claude-3`、`codex`。留言的 `from`、`show` 的成员 `id` 和 `ls` 的成员名单都用这些名字，corral 名字如 `swarm/261231-1/claude-2`。组长仍叫「组长」，corral 名字以 `/leader` 结尾。`@claude-2` 和 `@claude` 只叫对应的人，名字后可紧跟中文或标点。`@codex-请看`、`__@codex__` 都叫 `codex`，`@claude-2-请看` 只叫 `claude-2`（R96）。未知字段或种类、这一家不支持的强度、数量不是正整数或总人数越界，都报用法错误，退出码 2，一个 agent 都不开。

`kinds` 返回如下。`min`、`max` 是不分组的人数范围，支持分组的前端可用 `grouped_max` 作上限（R97）。没有这个字段就不支持分组。同层的 `advisor:true` 表示 `start` 认 `--advisor`（R97b），没有这个字段就是不认。`efforts` 是这一家可选的强度，`null` 表示不能单选强度。旧版 ranch 不支持 `kinds`，退出码 2，paddock 可退回原来的四家和 `--with` 写法。

```json
{"ok":true,"min":2,"max":10,"grouped_max":30,"build":{"agents_max":10,"agents":4,"minutes":60},"advisor":true,"kinds":[
  {"kind":"claude","efforts":["low","medium","high","xhigh","max"],"model_list":false},
  {"kind":"codex","efforts":["low","medium","high","xhigh","max","ultra","persistent"],"model_list":false},
  {"kind":"agy","efforts":null,"model_list":true},
  {"kind":"canter","efforts":null,"model_list":false},
  {"kind":"pi","efforts":["off","minimal","low","medium","high","xhigh","max"],"model_list":true},
  {"kind":"omp","efforts":["off","minimal","low","medium","high","xhigh","max","persistent","auto"],"model_list":true}]}
```

只有 `model_list:true` 的种类能用 `models` 查询，其他种类退出码 2。最多等 15 秒，没装、没登录或超时退出码 1，`message` 说明原因。只列模型，不开 agent。`ranch swarm models omp` 的一项如下。

```json
{"ok":true,"models":[{"id":"deepseek/deepseek-flash","efforts":["low","high","max"]}]}
```

`id` 可直接填进名单的 `model`。模型的 `efforts` 是这个模型可选的强度，`[]` 表示不能选，`null` 表示不知道，按 `kinds` 给的选。

| 种类 | 启动命令 | 模型和强度参数 | 模型列表来源 |
| --- | --- | --- | --- |
| claude | `claude --dangerously-skip-permissions` | `--model`、`--effort` | 无 |
| codex | `codex --yolo --disable memories` | `-m`、`-c model_reasoning_effort="…"` | 无 |
| agy | `agy --dangerously-skip-permissions` | `--model` | `agy models` 的模型 ID，强度给 `null` |
| canter | `canter --yolo` | `--model` | 无 |
| pi | `pi` | `--model`、`--thinking` | `pi --list-models` 的 `provider/model`，thinking 为 no 给 `[]`，yes 给 `null` |
| omp | `omp --approval-mode yolo` | `--model`、`--thinking` | `omp models --json` 的 `selector` 和 `thinking`，后者为 `null` 时给 `[]` |

### 分组讨论（R97）

2 到 10 人照旧。`plan` 和 `start` 共用名单校验、分组和编号。11 到 30 人时，组数是人数除以 5 四舍五入。按种类首次出现的顺序把同种排在一起，同种内保留原顺序，从 g1 起轮流发给各组，每组 4 到 6 人。不能指定分组。每组同一种类从原名开始编号。每组另开一名 Claude Code 组长，整场另开一名 Claude Code 总组长，都用名单的 `leader` 模型和强度。

`ranch swarm plan --with claude:3,codex:3,agy:2,pi:2,omp` 返回如下。也可传 `--roster <文件或 ->`。`members` 只数参加者，`agents` 包括所有组长、总组长。`groups` 只列各组参加者，不分组时也有一项，`grouped:false`，`agents` 比 `members` 多 1。

```json
{"ok":true,"grouped":true,"members":11,"agents":14,"groups":[
 ["claude","claude-2","codex","agy","pi","omp"],
 ["claude","codex","codex-2","agy","pi"]]}
```

分组时 `start` 开好总组长就返回整场总览。总组长开不起来则报错，不留场。各组在后台并行开，同组依次开。开不起来的成员标为 `failed`，其余人照常讨论。组长开不起来或参加者不到两人，该组 `failed`。各组谈同一题，独立留言、收场、过目和改定，`--minutes`、`--turns` 分别用于每组。

所有组都结束后，至少两组谈成才开组长会。程序按组号贴出各组结论原文，原组长代表本组，不加自己的意见。总组长不属于任何组，不站队、不提方案。总组长先列分歧，没有就直接写【收场】。随后只谈分歧，一次叫一人，每位代表最多 3 条，最多谈 15 分钟，收尾最多再用 12 分钟。总组长写初稿，各组长过目，总组长改定，仍写四节，引用注明组号和留言编号（如 `g1 #3`）。代表不足两人时总组长直接用已有材料写。需要开会时总组长没了，整场这一轮 `failed`，已交的各组结论仍可看。

一组的后台线程出错，只记该组 `failed`，其余组照常谈。总组长在开会前退出也等各组谈完。只谈成一组就直接用该组结论，即使总组长已退出。一组都没谈成，整场 `failed`。有组没谈成时，程序在总结论第一行列出缺的组，如「未谈成的组：g2、g4」。开场者是 agent 时，只在整场每轮结束后通知它一次。

例如整场 `270102-1`，第一组 `270102-1/g1`，组长会 `270102-1/top`。省略场号时只数整场。组长会开始前，`meeting` 为 `null`。

| 命令 | 整场 | 某组 | 组长会 |
| --- | --- | --- | --- |
| `show`、`watch` | 看总览 | 同原来一场 | 同原来一场 |
| `tell` | 各组讨论时送到所有仍收插话的组，开会后送到组长会。返回整场 id 和首个收下插话的板上的 n | 只给本组 | 只给组长会 |
| `stop` | 全停，不写总结论，保留已有各组结论 | 只停这一组，算没谈成 | 用法错误，退出码 2 |
| `close` | 关闭所有原实例。开场途中可直接解散，等正在开的也关掉。讨论中仍要先 stop | 用法错误，退出码 2 | 用法错误，退出码 2 |
| `ask` | 有总结论且开过组长会才可追问（R97b） | 仅限总组长在会上被叫到时用。用户直接问该组退出码 4，提示追问整场 | 退出码 4，提示追问整场 |

整场 `start`、`show` 以有无 `groups` 区分是否分组。分组后没有顶层 `members`、`messages`、`last_n`、`draft`。其余公共字段与单场相同，`elapsed` 是整场用时，`phase` 依次为 `groups`（开场及各组讨论）、`meeting`（如有）、`ended`、`closed`。`end_reason` 仍用 `done`、`stopped`、`timeout`、`failed`。总结论看整场的 `conclusion`。

`groups` 每组一项。`meeting` 开始后也是同一格式。下面省略其余成员，没开好的也给出 `agent`。有人需要处理看 `state:"needs_you"`，某组 `phase:"ended"` 且 `has_conclusion:false` 表示没谈成，原因见 `end_reason`。

```json
{"id":"270102-1/g1","phase":"discussing","end_reason":null,"postman":"running",
 "started_at":1798790004.0,"ended_at":null,"last_n":7,"has_conclusion":false,
 "members":[{"id":"claude","role":"member","kind":"claude","agent":"swarm/270102-1/g1/claude","state":"waiting","problem":null},
            {"id":"组长","role":"leader","kind":"claude","agent":"swarm/270102-1/g1/leader","state":"thinking","problem":null}]}
```

各组和组长会的 `show` 字段和 `--after` 同单场，`id` 带后缀，`topic`、`cwd`、`task` 同整场。`state:"starting"` 表示待开或正在开，此时 `instance` 为空串。组长会里，程序贴的结论 `from` 是 `g1` 等，`role:"conclusion"`，不受 300 字限制。各组长在会上叫 `g1` 等，`role:"member"`，沿用本组组长的 `agent` 和 `instance`。总组长叫「总组长」，`role:"leader"`。

首轮隔离照旧。组员只能看本组的留言和结论，参加组长会的组长在开会后还可看组长会，总组长只能看组长会。程序按名字和实例检查 `show`、`watch`，按所在的板接收 `say`、`conclude`，无需指定场号。

`ls` 一整场一行，另给 `groups` 数字表示组数，`members` 如 `["g1/claude","g1/组长","g2/claude","g2/组长","总组长"]`（省略其余参加者）。corral 名字如 `swarm/270102-1/g1/claude`、`swarm/270102-1/g1/leader`、`swarm/270102-1/top/leader`，都有 `swarm=270102-1` 和 `group=g1` 或 `group=top` 标签。

**退回不支持分组的 ranch 前，先用新版将分组场逐一 `close`**。旧版 `ls` 会跳过这些场。

### 总组长提问、回答和整场追问（R97b）

`start --advisor paddock/main` 指定提建议的主控，记下开场时的 corral 名字和实例。它可以和开场者不同，开场时不在就当没带。不分组也接受这个参数，用不上，场的行为和输出不变。

组长会讨论中，轮到总组长时可以用下面一条命令代替本次 `say`。问题最多 300 字，作为总组长的一条留言写上组长会的板。拒收时退出码 4，说明原因，不占发言。成功返回组长会的 `id` 和留言编号 `n`。

- `ranch swarm ask 270102-1/g2 "请再核对这份证据"`。组长能答的先在会上问，需要组员重新查证时，总组长可让谈成过的组再谈一次，每组整场最多一次。本组板上只带问题，`from:"总组长"`、`role:"leader"`，不带别组结论。按下文追问流程谈，仍收本组的 `tell`、`stop`。结束后程序将新结论贴回组长会，`from:"g2"`、`role:"conclusion"`。没谈成就贴「g2 没谈成，结论仍是上一份」。
- `ranch swarm consult "还缺哪份材料？"`。会上查不到的材料、需要用户拿主意的才问，整场最多三问。邮差用 `corral send` 告诉原主控场号、问题编号和答法，缺材料请它直接答，需要拿主意请它转问用户。忙或用户正在打字就等空了再送，不强送、不插话。没带主控、已退出或同名重开就直接等用户。

`ranch swarm answer [<场>] <编号> "回答"` 用整场 `questions[].n`，从 1 起。用户也能答问主控的问题。只收第一份，别人答、重复答、总组长开始改定后再答都退出码 4。回答贴上组长会，`role` 为 `user` 或 `advisor`，返回整场的 `id` 和组长会的留言编号 `n`。回答和结论都不等于用户批准。

每问最多等 5 分钟，超时就不再送，接着讨论，本轮改定前仍收补答，包括以前没答的。程序在总结论最前面逐条列出未答的问题，有缺组行就紧跟在它后面。等回答或等某组时组长会不叫人，也不计入组长会时限，恢复后先叫总组长。`tell` 里写 `@总组长 收场吧` 就不等回答，直接收场。正在等一组的，等它结束再收，想提前结束可 `stop` 那组。停整场或总组长退出，正在再谈的组也停，旧结论留着。

分组总览从开场起多以下字段。没有 `questions` 表示还没装 R97b。

```json
{"head":{"id":"总组长","role":"leader","kind":"claude","model":null,"effort":null,
 "agent":"swarm/270102-1/top/leader","instance":"1a2b3c4d5e6f",
 "state":"waiting","problem":null,"turns_left":null},
 "questions":[{"n":1,"text":"还缺哪份材料？","to":"paddock/main","state":"waiting",
 "asked_at":1798790600.0,"expires_at":1798790900.0,
 "answer":null,"answered_by":null,"answered_at":null}],
 "waiting_for":"question"}
```

- `head` 和单场成员同格式。各组还在谈时也更新，卡住、出错或退出看 `state` 和 `problem`。开会后和 `meeting.members` 里的总组长一致。
- `questions` 没问过为 `[]`。`to` 为主控名字，直接问用户时为 `null`。`state` 是 `waiting`（等待）、`answered`（已答）、`expired`（没等到）。时间为 Unix 秒。`answered_by` 是「用户」或主控的名字。`waiting_for` 是 `"question"`、组号（如 `"g2"`）或 `null`。只有分组场的 `ls` 项多 `open_questions`，给出 `waiting` 的个数。
- 本组再谈看 `show <场>/g2` 的 `round` 和 `rounds`。总览里该组的阶段、结束原因和时间、最后一条编号与本组一致，`has_conclusion` 一直为 `true`。

整场有总结论、尚未解散时，用户或开场的 agent 可用 `ask [<场>] "问题"`。只谈成一组、没开过组长会的拒收，退出码 4。原组长和总组长在原组长会的板上接着谈，整场 `phase` 回到 `meeting`。不开各组，未用的提问次数仍能用，已用的不重置。轮次、限时、条数、保留旧结论和通知照下文。R97 开的场仍可查看、追问和解散。现有 paddock 不用改，新增界面由 P5-279b 接。

### 追问（R91）

和 `tell` 一样，只有用户和开场的那个 agent 可以追问整场。开场的 agent 只在用户说要追问时才用。问题以 `--` 开头，或只给一个参数且它就是现有的场号，报用法错误，退出码 2，不开始追问。还在讨论、没有结论、已解散的都拒收，退出码 4 并说明原因。两个追问同时来只收一个，另一个退出码 4。

第 1 轮通知开场的 agent「swarm X 已结束，请用 …」。之后写「swarm X 第 N 轮追问已结束」，该轮没有定稿时再写「这次没谈成，结论仍是上一份」。即使已经开始下一轮，通知仍按所报轮次的结果写。

开始前重新核对原来的实例。组长没了或剩下不到两名参加者，退出码 4，说明谁不在了，原来的状态和结论不变。人手够就继续，已退出或同名重开的标 `gone`。出错停下的（如接口报错、额度用完）也不算在内，先到它的窗口让它接着跑，再追问。上一轮的邮差还在等着通知开场者时也能马上追问。每次追问结束照常通知。追问没起来或邮差中途退出，旧结论仍在。邮差中途退出后可以先 `stop` 再 `ask`。

问题是这一轮第一条留言，用户问的 `role` 为 `user`，开场的 agent 问的为 `opener`。直接进讨论，一次叫一人。每人第一次被叫时会收到问题和上一份结论。每人最多 2 条，过目另算，最多谈 10 分钟，到点组长收场，再过 12 分钟无论如何结束。每人的发言次数和讨论时限固定，不能传参数修改。组长写初稿、各人过目、组长改定照旧。新结论仍分四节，单独读也能懂。「答案」开头写明这次问了什么、和上一份比改了什么，没改就写没改。

### 参加者命令

- `ranch swarm say "<话>"` 或 `ranch swarm say -`（从标准输入读）。按 `CORRAL_NAME` 和 `CORRAL_INSTANCE` 认人，无需场号或署名。只有参加者可以写，每次被叫最多一条，每条最多 300 字。
- `ranch swarm conclude` 从标准输入读 Markdown。只收组长在写初稿和改定时交的结论，最多 3000 字。按顺序写齐下面四节，题目另有格式要求时放在「答案」里面。
- 参加者和组长都不能 `start`、`tell`、`stop`、`close`、追问整场或往上提问。总组长在组长会上的两种提问见上文。各说第一条的阶段结束前也不能 `show`、`watch`。

```markdown
## 答案
## 怎么验证的
## 没谈拢的
## 关键留言
#5、#12、#17
```

### `watch` 示例

```text
swarm 261231-1 · 讨论中 · 已 6 分钟 · 右侧栏的网页该跟着谁走
#1 claude 11:44  我主张网页跟 agent 走，没有 agent 的 shell 跟窗格走……
#2 codex 11:44  网页跟活动 agent 的实例走，切回来保留历史……
#3 组长 11:46  跟 agent 走，两家一致，不再谈。@codex 实例号什么时候会缺？
#4 用户 11:47  先不管远端
… codex 正在想（还剩 2 次）
! agy 卡在确认框上，请去处理：corral attach swarm/261231-1/agy
```

结束时有结论就接着印出，然后自动退出。追问没谈成时先写「这次追问没谈成，下面是上一份结论」，再印出旧结论。

### `show`、`start` 和 `ask` 的 JSON

下面省略了部分留言。显示时间用本地时间，JSON 的 `started_at`、`round_started_at`、`ended_at`、`at` 用 Unix 秒，`elapsed` 是这一轮已经过的秒数。

```json
{"ok":true,"id":"261231-1","topic":"右侧栏的网页该跟着谁走","cwd":"/Users/me/demo","task":"P5-266",
 "phase":"discussing","end_reason":null,"postman":"running","notice":null,
 "opened_by":"用户","started_at":1798690000.0,"ended_at":null,"elapsed":372,"minutes":20,"turns":4,
 "round":1,"round_started_at":1798690000.0,
 "rounds":[{"round":1,"question":null,"first_n":1,"started_at":1798690000.0,"ended_at":null,"end_reason":null,"conclusion":null}],
 "members":[
  {"id":"claude","role":"member","kind":"claude","model":"opus[1m]","effort":"high","agent":"swarm/261231-1/claude","instance":"68fce5f1984e","state":"waiting","turns_left":2,"problem":null},
  {"id":"codex","role":"member","kind":"codex","model":null,"effort":null,"agent":"swarm/261231-1/codex","instance":"0c1d2e3f4a5b","state":"thinking","turns_left":2,"problem":null},
  {"id":"agy","role":"member","kind":"agy","model":null,"effort":null,"agent":"swarm/261231-1/agy","instance":"77aa88bb99cc","state":"needs_you","turns_left":3,"problem":"卡在确认框上"},
  {"id":"组长","role":"leader","kind":"claude","model":null,"effort":null,"agent":"swarm/261231-1/leader","instance":"1a2b3c4d5e6f","state":"waiting","turns_left":null,"problem":null}],
 "messages":[{"n":3,"from":"组长","role":"leader","at":1798690120.0,"text":"……"}],
 "last_n":4,"draft":null,"conclusion":null}
```

| 字段 | 取值 |
| --- | --- |
| `cwd`、`task` | 开场时的工作目录绝对路径和任务编号。没写 `--task` 或旧场没有记录时，`task` 为 `null`。解散后 `show` 和 `ls` 仍返回这两项 |
| `phase` | `first_round` 各说第一条、`discussing` 讨论中、`concluding` 组长写初稿、`reviewing` 各人过目、`revising` 组长改定、`ended` 结束还没解散、`closed` 已解散封存 |
| `end_reason` | 未结束为 `null`。`done` 结论改定、`stopped` 被叫停、`timeout` 到最后期限、`failed` 无法继续（组长没了、参加者不足两人或组长重叫后仍未交稿）。有无结论以 `conclusion` 为准 |
| `postman` | 当前轮的邮差。`running` 正在跑（含结束后等着通知开场者）、`lost` 邮差意外退出（不会再叫人，可以先 `stop` 再 `close`）、`exited` 正常收工 |
| `notice` | 当前轮通知开场者的结果，如 `{"state":"sent","at":1798895512.9}`。与 `ended_at` 一起公布，之前为 `null`。旧场没有记录、单看某组或组长会时也为 `null` |
| 成员 `kind`、`model`、`effort` | 参加者和组长都有。种类按名字和角色给出，组长固定为 `claude`。模型和强度是开场时指定的，未指定或旧版开的场给 `null` |
| 成员 `state` | `waiting` 等着、`thinking` 正在想、`needs_you` 需要用户处理（如确认框、被暂停）、`failed` 出错停下、`gone` 已退出或同名重开。后三种的 `problem` 给一句原因 |
| 留言 `role` | `member` 参加者、`leader` 组长、`user` 用户在 corral 外插话、`opener` 开场的 agent 插话（`from` 是它的名字，如 `ranch/main`）。其他 agent 插话会被拒绝 |
| `last_n` | 留言板最后一条的编号，尚无留言为 0。`--after N` 只筛选 `messages`，其他字段照给 |
| `draft`、`conclusion` | 这一轮的初稿和最近一次定稿的 Markdown 原文，未交为 `null` |

`notice`（R101）只在顶层给出，解散后仍可查。追问开始就看新一轮，上一轮的通知单独送、单独记。`at` 用墙上时钟的 Unix 秒。对 paddock 是兼容新增的只读字段，旧版 ranch 缺这个字段时可按 `null` 处理。`ls` 和 `rounds` 不变。

| `notice.state` | 意思 | `notice.at` |
| --- | --- | --- |
| `waiting` | 邮差还在等着送，`postman` 为 `running` | `null` |
| `sent` | 对方已确认收到 | 送达时间 |
| `unconfirmed` | 送了，没确认收到，不再送 | 发送时间 |
| `gone` | 开场的 agent 已退出或同名重开，没送 | 发现时间 |
| `lost` | 邮差等着送时意外退出，不再送 | `null` |
| `none` | 用户自己开的场，没有 agent 要通知 | `null` |

讨论、分组、追问和分工写里，用户操作过窗口的 30 秒内照旧不送话，分工写也不换分支。R100 起，成员照常显示状态，不因此标 `needs_you` 或填写 `problem`。字段不变，paddock 不用改。

`round` 是当前轮次，第一次为 1，每次追问加 1。`round_started_at` 是这一轮开始的时间。旧版开的场也能看、能追问，没追问过的算第 1 轮。`rounds` 按先后记录每轮的结果，`first_n` 是该轮第一条留言的编号，跨轮连续编号。第一轮的 `question` 为 `null`，之后是追问原文。尚未结束的那一轮，`ended_at`、`end_reason`、`conclusion` 都是 `null`。下面是刚开始追问时的轮次记录。

```json
{"round":2,"round_started_at":1798776000.0,
 "rounds":[
  {"round":1,"question":null,"first_n":1,"started_at":1798690000.0,"ended_at":1798690900.0,"end_reason":"done","conclusion":"……"},
  {"round":2,"question":"远端的怎么办？","first_n":19,"started_at":1798776000.0,"ended_at":null,"end_reason":null,"conclusion":null}]}
```

追问时，顶层的 `started_at` 一直是第一次开场的时间。`turns`、`minutes`、成员的 `turns_left` 和 `elapsed` 按这一轮算。

| 字段 | 追问进行中 | 追问谈成了 | 追问没谈成 |
| --- | --- | --- | --- |
| `phase` | 从 `discussing` 起，照原来的走 | `ended` | `ended` |
| `ended_at`、`end_reason` | 都是 `null` | 这次的结束时间、`done` | 这次的结束时间、仍是 `done`。实际原因 `stopped`、`timeout` 或 `failed` 只记在 `rounds` 里 |
| `conclusion`、`ls` 的 `has_conclusion` | 上一份、`true` | 新定稿、`true` | 上一份、`true`。本轮在 `rounds` 里的结论为 `null` |
| `draft` | 开始时清空，交了新初稿就显示新的 | 本轮初稿 | 本轮交过的初稿，没交为 `null` |

### 其他返回值和退出码

- `stop` 和 `conclude` 成功返回 `{"ok":true,"id":"261231-1"}`。`tell`、`say` 另带留言编号 `n`。
- `close` 另带 `closed` 和 `failed` 两个 agent 名字数组。部分关闭失败时返回 `ok:false` 和错误说明，仍给出场号和两个数组，不封存，可以重试。已经退出或换了实例的跳过。
- `ls` 返回 `{"ok":true,"swarms":[…]}`。每项有 `id`、`topic`、`cwd`、`task`、`phase`、`end_reason`、`postman`、`started_at`、`round`、`round_started_at`、`ended_at`、`members`（成员 id 数组，如 `["claude","codex","组长"]`）、`has_conclusion`（布尔值）。
- 失败返回 `{"ok":false,"error":"<英文码>","message":"<中文一句话>"}`。退出码 2 表示用法不对，3 表示找不到这一场或有多场需要指定，4 表示不允许（身份不符、没轮到、太长、已结束、结论缺节、讨论中解散等），1 表示其他错误。

`show`、`ls` 只读 swarm 的文件，不查询 corral，不阻塞写留言。成员状态由邮差更新，可每秒轮询。以后只加字段和取值，不改已有的。对 paddock 是兼容新增，现有调用无需改动。`corral ls` 会多出 `swarm/<场>/…`，带 `swarm=<场>` 标签，分组场还带 `group`，不带 `role=controller` 和 `task=`。

### 分工写代码（R92、R98、R98b、R99）

讨论场（单场、分组、追问）的命令和输出不变。分工写是**不兼容改动**：开场参数、`parts` 的含义和几个状态都变了，去掉开场时的拆法 JSON、`build --check`、`ready` 和 `files` 命令。旧 paddock 看不到 `build_max`，会当成不支持，把 Swarm 灰掉。R98 用 `build2.json` 保存分工场，R92 用 `build.json`。新旧两版的 `ls` 都跳过对方的分工场。

#### 怎么走

1. 开场只给任务和上限。先只开组长。
2. 组长看代码，报出第一版分法，停下等用户。这时没有别的 agent，也没有各人的 worktree。
3. 用户点同意，才开人动手，时限从这时算起。
4. 写的时候组长能加活、放弃活、加人、请走人、换人。在上限内自己定，超了问用户。
5. 组长逐件收下或退回，全收完统一检查，交结论。到点就停。

#### `kinds`

去掉 `build_max`，换成下面这个，和 `grouped_max` 同层。没有就是不支持分工写。`agents`、`minutes` 是开场的默认值。

```json
"build":{"agents_max":10,"agents":4,"minutes":60}
```

#### 命令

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

任务文件第一行去掉开头的 `#` 和两头空白作标题。`--task` 同讨论。`--cwd` 默认当前目录，必须是结果 worktree 根目录，拒绝主仓库工作区、main、游离 HEAD 和未解散分工场已用的 worktree。组长用 Claude Code。分工场的组长和成员都拒收 `fable` 模型和 `max`、`ultra`、`persistent` 强度，其余按上文各家的规矩。模型、强度没写就用各家默认。

##### 上限

- 人数只算写的人，组长另计，1 到 10。分钟是正整数，开工后必须大于已用时间；想马上停用 `stop`。
- 人数算名单里还没走的，含还没开的和闲着的。已请走、已退出的不算。
- 调到比现在的人还少：不关人，降到上限以下才能再加。
- 等用户看分法时，人数调到比这版分法要的还少：这版作废，`ask` 变回 `null`，组长重报。
- `ask` 在等超上限时，用户用 `limit` 把人数和分钟都调够了，就算同意，`ask` 变回 `null`，通知组长。只够一样就继续等。
- 一直没等到回答：组长在原来的上限里接着做，到点照样停。

#### 组长和写的人

用原来的 corral 名字和实例，不用写场号。以下都以 `ranch swarm` 开头。

| 命令 | 行为 |
| --- | --- |
| `split -` | 组长在 planning 从标准输入报分法，重报替换上一版。用户不同意或上限不够作废时需要重报 |
| `add -` | 同意分法以后用同样的 JSON 加人或加活，`text` 写原因 |
| `give <件> <成员> '<原因>'` | 把还没开始的活派给名单里没走的人 |
| `drop <件> '<原因>'` | 放弃没收下的活。还有活等它就拒绝，先放弃后面的 |
| `dismiss <成员> '<原因>'` | 请走一名写的人，关掉他的 agent，没收下的活都变回没人做 |
| `request [--agents N] [--minutes M] '<理由>'` | 用总数申请提高上限。新请求替换待答的请求 |
| `claim <路径>…` | 写的人改文件前为手上这件活登记。一批全成或全不成，重复登记自己的文件算成功 |
| `release <路径>…` | 写的人放开本件登记了但没用上的文件。分支、暂存区或工作目录里已有改动就拒收 |
| `done '<说明>'`、`done -` | 写的人提交后交活，直接写说明或从标准输入读，写做了什么、验证了什么、没做什么 |
| `take <件>` | 组长按交活顺序一次看一件，核对后合进结果分支。冲突撤销并自动退回，返回 `message` 和该件的 `state` |
| `back <件> '<原因>'` | 组长按交活顺序退回已交未收的活。第三次拒收，由组长换人或放弃 |
| `consult '<问题>'` | 组长问开场者，整场最多三问，每问最多 300 字。问题和回答都上板，`questions` 同组长会，`expires_at:null`，不暂停其他活和计时 |
| `halt '<原因>'` | 组长叫停，`end_reason:"halted"`，原因在最后一条留言里 |
| `conclude` | 各件收下或放弃后，组长在结果 worktree 照任务统一检查，从标准输入交最多 3000 字的结论。依次写 `## 做成了什么`、`## 怎么验证的`、`## 没做的和拿主意的`、`## 各份`。程序在首行列出没收进来的编号 |

```json
{"text":"存和切换可以分开写，先定好怎么存",
 "members":[{"id":"claude","kind":"claude","model":"opus[1m]","effort":"high"},{"id":"codex","kind":"codex"}],
 "parts":[{"title":"每个 agent 各存各的网页","detail":"怎样算完","member":"claude","files_hint":["app/src/browser.rs"]},
          {"title":"切换时换过去","member":"codex","after":[1]}]}
```

- `split` 至少一个人、一件活，`add` 可以只加人或只加活。每件必填 `title`，可稍后再派。`member` 指名单里的人，`after` 指已有或这次新增的编号，不能指放弃的活，不能成环。超人数整批不收，先用 `request` 申请。
- 有能开始的活才开 agent，按编号一次做一件，交后等收下。新活在原目录从最新结果另开分支，遇重名往后找。已开的人要本轮查到空闲、信箱已空、目录干净才换分支。送出后还没收到回执的信仍算在信箱里。放弃时先通知本人，有改动先提交到旧分支。本人出错停下或 `needs_you` 时，下一件仍是 `waiting`，原因写在 `problem`，同一原因通知组长一次，开工时清掉。没提交的改动超过 10 个时，只列前 10 个路径和总数。
- 交活和收下都检查分支、未提交的改动和新提交。意外退出时没交的变回没人做，已交的仍能收，退回才变回没人做。后面的活继续等。换人也从最新结果开始，`problem` 和接手提示都列出这件活历次分支和对应目录，不自动带入。

##### 文件登记和等待

- 路径从仓库根目录写起。只登记具体文件，包括还没建的新文件，不登记目录或通配符。`files_hint` 不限制范围。每个文件一次只归一件活，交活和退回仍占着，收下、放弃、变回没人做或停场时放开。
- `claim` 遇到别人占用，退出码 4，`message` 列出文件、件号、成员和交活情况。可以停下等通知，或用 `say` 点名请对方顺手改。没人占用，但结果分支上该文件有尚未合入的改动，也拒收，先在自己的分支合入结果再登记。
- `done` 核对本件相对结果分支共同祖先的改动。从结果带进来的不算，改名算旧名和新名。漏登的文件没人占就补登照收。有人占就拒收，退出码 4，保留提交，等对方那件收下后，合入结果再交。
- 登记或交活遇到占用，把这些文件加到本件已有的等待里。登记成功或因需要先合入结果被拒，都保留原来的等待。文件放开时只移除对该文件的等待，通知所有等待者先合入结果再登记，不排队，先登记先得。本件交活成功、收下、放弃或变回没人做时清空等待。几件活互相等成环，组长收到一次通知，写明谁在等谁的哪个文件。

##### 留言和催活

- 成员用 `say '<话>'` 或 `say -`，每条最多 300 字，不限次数。只给被 `@` 的人送，回复也要点名。工作中且 `supports.steer:true` 就用 `send --steer`，否则等空闲。只在明确没写入时重试。写的人停下一分钟没交活提醒一次，再停下仍未交记 `stuck` 并叫组长。等文件时停下不催、不记 `stuck`，也没有十分钟期限。出错停下记 `stuck`，处理后能继续。
- 还没报分法、有能开工的活没人做、派了人却有 `problem` 未开工、活还在 `stuck`、停下的人仍互等文件、有交活待看或最后检查时，组长每空闲满一分钟重叫一次，最多两次。提醒卡住、互等或待看的交活时，若还有没人做或不能开工的活，同一封信里也提醒一件。不能开工和卡住的带上原因。
- 文件互等的首次通知不看忙闲。后续催组长时，排除 `thinking` 的成员后仍成环才催，都停下后仍互等就接着催。派的人已恢复 `thinking` 时，下一件保留旧 `problem` 到开工，但不据此催组长。
- 前置件没收齐或正在等用户答复加上限时，不催没派人的活，待看的交活照常催。等用户看分法或待答的 `consult` 时不催。点名等回话最多缓催十分钟，组长等到回复或满十分钟后从头算一分钟。成功执行分工命令重计次数。两次后再空闲满一分钟或出错停下记 `stuck`，每次卡住只通知开场者一次。组长退出整场 `failed`。启动满 30 秒仍是 `starting` 标 `needs_you`，提醒开场者一次。剩 10 分钟提醒组长一次，加时后重算。

#### `show`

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
   "branch":"p5-263.1","report":"已按 agent 分开存放",
   "runs":[
    {"member":"claude","started_at":1798941600.1,"submitted_at":1798941820.4,"ended_at":1798941860.2,"result":"returned"},
    {"member":"claude","started_at":1798941860.2,"submitted_at":1798942000.0,"ended_at":1798942030.5,"result":"collected"}]},
  {"n":5,"title":"补切换的测试","detail":null,
   "member":"codex-2","after":[1],"files_hint":[],"files":["app/tests/browser.rs"],"added_at":"2027-01-03T02:10:00Z",
   "state":"working","problem":null,"waiting_for":[],"returns":0,
   "branch":"p5-263.5","report":null,
   "runs":[{"member":"codex-2","started_at":1798942201.3,"submitted_at":null,"ended_at":null,"result":null}]}],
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
- `files`：本件现在占着的文件，路径相对仓库根目录。交活、退回时保留，活结束或变回没人做时是 `[]`。
- `added_at`：第一版里的是 `null`，后来加的是时间。
- `waiting_for`：在等谁回话，以及谁占着本件在等的文件，按成员 id 去重。等前面的活看 `after`。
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

`report` 是交活说明。`repo` 是主仓库路径，`cwd` 和 `branch` 是结果 worktree 和分支。`--after` 只筛留言。`turns` 和 `turns_left` 都为 `null`。

**`parts[].runs`**（R99）：一段一项，按开工先后追加，换人、结束或解散都保留。没开过工或旧场没有记录时给 `[]`。时间和 `messages[].at` 一样，用墙上时钟的 Unix 秒。

- `member` 是这一段写的人的 id。`started_at` 是开工变成 `working` 的时间。卡住（`stuck`）再恢复仍算同一段。
- `submitted_at` 是交活成功的时间。没交或交活被拒时是 `null`。
- `ended_at` 和 `result` 在这一段结束时一起写入，之前都是 `null`。交活后意外退出仍等组长收下或退回。退回时人在就从同一时刻另起一段，人已退出就只结束这一段。

| `result` | 意思 |
|---|---|
| `collected` | 组长收下 |
| `returned` | 组长退回 |
| `conflict` | 合并冲突，自动退回 |
| `dropped` | 组长放弃这件活 |
| `left` | 写的人退出、被请走或被单独停掉，活变回没人做 |
| `stopped` | 到点、停场、叫停或出错结束整场时，这段还没结束 |

**`members[]`**：含组长。没开的 `instance` 是空串，`worktree` 是 `null`。

- `part`：手上那件活的编号，闲着和组长是 `null`。
- `worktree`：这个人的目录，从头到尾不换，每件活在里面换分支。
- `state` 新增 `dismissed`：组长请走，或被单独停掉。意外退出仍是 `gone`。
- `id` 是种类，同一种第二个起加 `-2`、`-3`，不再用。

分支名和目录名请读字段，不要自己拼，也不要从名字里认份号。

**留言板**：点过以后，加活、放弃、改派、加人、请走人，以及用户同意、不同意、改上限，程序都自动写一条，带上原因。

#### `ls`

分工项有 `mode`、`repo`、`branch`、`parts`、`collected`，新增 `ask`、`agents`、`agents_now`。`parts` 是件数，不算放弃的。

#### 停和解散

- 停一个人、停整场、到点：相应的 agent 关掉。收下的在结果分支，没收的分支、目录、没提交的改动原样留着。
- `close`：关掉本场的 agent。某个人的目录干净、里面的提交都在结果分支里，才删目录；分支的提交都在结果分支里，才删分支。不用 `--force`，不碰结果 worktree 和结果分支。
- `close` 返回的 `kept` 改成两列：

```json
"kept":{"worktrees":[{"member":"codex","path":"/work/trees/p5-263.codex","message":"有没提交的改动"}],
        "branches":[{"n":5,"name":"p5-263.5"}]}
```

- 邮差中途没了：照旧显示 `lost`，能看，只能 `stop` 再 `close`。

停场时撤销本场未完成的合并。分工场不能用 `ask` 追问。结束时通知开场原实例收进几件、哪些没成。邮差中途意外退出后，用户执行 `stop`，停场后就返回，另起的邮差在后台等着送摘要。若是开场的 agent 自己执行 `stop`，摘要直接放在返回的 `message`，`notice.state` 记为 `sent`。

#### 不变的

不套沙箱，主仓库工作区只在结束时对比，写进 `repo_changes`，列出比开场时多出改动的路径和有变化的 `HEAD`，不归因、不清理、不拦截。`questions`、`consult`（整场最多 3 问）、结论四节、结束时通知开场者一次，都照现在。

#### 对 paddock 的影响

- 任务弹框去掉拆法和 `--check`，改看 `kinds` 的 `build`。
- R98b 沿用 `parts[].files` 和 `waiting_for`，没有新增公开字段。登记命令由写的人调用，paddock 可直接显示这两个列表。
- R99 只给分工场的 `show` 兼容新增只读的 `parts[].runs`。旧 paddock 不用改，P5-283 可按每段的 `member` 画时间线。旧版 ranch 缺这个字段时按空列表处理，仍可分工写。
- `ask` 有值就变黄、响一次铃，按场号加 `n` 去重。成员 `needs_you`、整场结束照旧。
- 两边谁先装都行。缺了 R98 开场所需的字段，才当成不支持分工写。
