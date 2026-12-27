# 任务：`corral transcript`，读一个 agent 的整段会话（R71）

2026-12-27，ranch/main 交给 ranch/dev-r71（Codex，高：`gpt-6.3-astra` / xhigh）。
路由：高 / 交叉审查不要 / 影响面：改行为（路由：重（置信 0.76）、拿不准、拿不准）
类型：功能变更
依据：本轮加一条只读命令和 `status` 的一个字段，只接 Claude Code；不做在聊天里回答提问，不改 paddock。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

paddock 要给 agent 窗格加一种聊天的看法，跑的还是 corral 里原来的 agent，随时能切回终端。用户原话：

- 「我想要tern的那种。」（平时直接在聊天界面里和 agent 说话，不只是回头看）
- 「样子可以，我理解这个是纯功能的加法。如果不好用，我可以随时切换到现在终端的样子。」
- 「这个对接，我理解应该也是类似之前canter接各家模型一样。不是一股脑的赛道一个模块中，类似插件的那种思想。这样接一个就是一个类似的插件。公用的部分可以写到一个文件中」

用户 12-27 看过这份任务文件后同意开工：「可以，两件同时开工吧」（由 paddock/main 转达；另一件是 paddock 的 P5-230，它照本文件的命令和字段先用假 corral 做，所以改约定要先问主控）。

需求全文在 `/Users/firegnu/Developer/personal_projs/paddock/docs/需求/ranch-聊天界面要的两样.md`。这件活只做其中「一、读整段会话」和「怎么分」。第二样（回答提问、批准）等用户用过聊天界面再说。

## 先读

- 上面那份需求的「一」「怎么分」「不能变的」；样稿 `/Users/firegnu/Developer/personal_projs/paddock/docs/设计稿/P5-229-聊天界面/chat.html`（只读，看它要显示什么）。
- `docs/DESIGN.md` §7 开头的适配器结构；`crates/corral/src/agents/mod.rs`、`claude.rs`、`transcript.rs`；`cli.rs` 的 `reply`、`status`。
- `/Users/firegnu/Developer/personal_projs/canter/docs/DESIGN.md` 里「钩子 `transcript_path` 指向本会话的 `events.jsonl`」那几条（只读，对格式用）。

## 已查清的（主控 12-27，Claude Code 2.1.358）

会话记录是 JSONL，路径就是事件快照里的 `transcript_path`。官方写明这个格式是内部的，每次发版都可能变。

- **写入时机**：一段文字说完才整段写入；一行一个内容块，同一条回复的几块 `message.id` 相同。工具调用在开始时（框还开着时也是）就有 `tool_use` 行，结果是之后单独的 `tool_result` 行，用 `tool_use_id` 对上。两行时间一减，包含了等批准的时间。
- **思考**：`thinking` 行带 `thinkingDurationMs`。
- **细节**：结果行的 `toolUseResult` 里，Bash 有 `stdout`、`stderr`、`interrupted`，输出太大时另有 `persistedOutputPath`；改文件有 `filePath`、`oldString`、`newString`、`structuredPatch`，写文件有 `content`、`originalFile`。`structuredPatch` 每项的 `lines` 以 `+`、`-` 开头；新建文件（`type` 为 `create`）时它是空数组，行数要从 `content` 算（最近 20 天 328 次新建都是这样）。
- **干活时插的话**：不是 `user` 行，是 `attachment` 行，`attachment.type` 为 `queued_command`，`origin.kind` 为 `human`，正文在 `prompt`。同样是 `queued_command`，`task-notification` 不是用户说的。
- **不是用户说的 `user` 行**：`isMeta`、`isCompactSummary`、`origin.kind` 为 `task-notification` 的，还有工具结果。
- **带标签的 `user` 行和命令**（paddock 提出，主控核对过结构）：
  - `!` 命令：一行 `<bash-input>…`，输出是另一行 `<bash-stdout>…<bash-stderr>…`，两行都没有 `isMeta` 和 `origin`。
  - `/` 命令：两种都有，`system` 行（`subtype` 为 `local_command`）和 `user` 行；`user` 行的 `origin` 有时是 `human`、有时没有。命令在 `<command-name>`、`<command-args>` 里，输出是另一行 `<local-command-stdout>`。`<local-command-caveat>` 是 `isMeta`，跳过。
  - 粘贴的内容：正文里夹 `<pasted_content id="…">` 和 `</pasted_content id="…">`，开头和结尾的 `id` 相同。
  - 用户说的话或粘贴的内容里，可能原样提到上面这些标签（真有这样的行），那是正文，不能删，也不能因此当成命令。
- **压缩**：`system` 行，`subtype` 为 `compact_boundary`，`parentUuid` 是 `null`，前面接哪里看 `logicalParentUuid`。压缩前的行还在文件里，照样要能翻到。
- **打断**：文字为 `[Request interrupted by user]` 或 `[Request interrupted by user for tool use]` 的 `user` 行，现有的 `transcript_interrupt` 已经在认。
- **退回旧提问**：同一个文件继续追加，新的提问行 `parentUuid` 指回更早的一行，被退掉的行还在。退回那一刻文件不变，用户发出下一句才看得出来。
- **分叉不等于退回**：一次并行几个工具时，正常会话里也到处是一个父有几个子（一份 1.4 万行的会话有 274 处）。只沿 `parentUuid` 往回走，会漏掉并行工具的结果。
- **大小**：用户最大的一份有 165 MB、1.4 万行，单行最大 2.4 MB，大半是和聊天无关的行。最后 50 条用户／回复行在末尾 1.9 MB 里，最后 200 条要 18 MB。

拿来对格式的另外两家：

- Codex：`event_msg` 的 `item_completed` 有 `UserMessage`、`AgentMessage`、`Reasoning`、`CommandExecution`（`command`、`aggregated_output`、`exit_code`、`duration`）、`FileChange`（`changes`、`status`）、`ContextCompaction`，各有 `item.id` 和起止时间；另有 `turn_aborted`。
- canter：每行有递增的 `seq`，项目有 `item.id`；退回是后加的 `session.rewound`、`turn.retracted` 事件，不是分叉。它公开的约定只保证用户和模型的消息，工具细节不在内。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r71`，分支 `r71`（已从 main 建好）。只动 `crates/corral`、`docs/CONTRACT.md`、`docs/DESIGN.md` 和本文件。
- 编译前设 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r71`。

## 要做的

### 命令

```text
corral transcript NAME [--limit N]                  最后一段
corral transcript NAME --after CURSOR [--limit N]   接着上次，只要新的和变了的
corral transcript NAME --before CURSOR [--limit N]  往前翻一段
corral transcript NAME --item ID                    一条的细节
```

`--limit` 默认 50，最多 200。前三种的输出一样：

```json
{"ok":true,"name":"demo/main","instance":"8a99340f6a6f","session":"9b87205a-…","reset":false,
 "items":[
  {"id":"u1","kind":"user","at":1798340122.05,"text":"跑一下测试","truncated":false,"images":0},
  {"id":"t1","kind":"thinking","at":1798340125.10,"seconds":2.4},
  {"id":"a1","kind":"assistant","at":1798340125.99,"text":"好，我来跑。","truncated":false},
  {"id":"c1","kind":"tool","at":1798340126.02,"tool":"Bash","action":"run",
   "target":"cargo test","truncated":false,"status":"running","seconds":null,"added":null,"removed":null},
  {"id":"s1","kind":"command","at":1798340180.00,"source":"shell","text":"git status","truncated":false},
  {"id":"e1","kind":"event","at":1798340190.00,"event":"interrupted","text":null}],
 "after":"…","before":"…","more":false}
```

- `items` 总是从旧到新。`id` 不变，同一个会话里不重复，也用来取细节。时间都是 Unix 秒。
- `kind`：
  - `user`、`assistant`：`text` 是原文。`user` 的是用户当时看到的那句话，粘贴的内容留着，只去掉 Claude Code 包的标签。`images` 是图片张数，不给图片内容。
  - `thinking`：只有想了多久，正文不给。不知道多久时 `seconds` 是 `null`。
  - `tool`：`tool` 是那一家自己的工具名；`action` 是 `read`、`edit`、`run`、`agent`、`other`；`target` 是路径或命令，没有就是 `null`；`status` 是 `running`、`ok`、`failed`、`unknown`。`seconds` 在有结果后才有，包含等批准的时间。没有结果、但那一轮已经结束的写 `unknown`，不能一直写在跑。被拒绝的算 `failed`。`added`、`removed` 是改文件加了、减了几行，不是改文件或算不出时是 `null`；用命令改的文件（`action` 为 `run`）也是 `null`。
  - `command`：用户自己敲的命令。`source` 是 `shell`（`!` 命令）或 `slash`（`/` 命令）；`text` 是敲的那一句，`/` 命令连同参数，不带 `!`、不带标签。命令和它的输出合成一条，输出用 `--item` 取；输出后到的，照「变了的条目」用原来的 `id` 再给。
  - `event`：`event` 是 `compacted`、`interrupted`、`error`；出错的 `text` 给原因。
  - `other`：不认识、但看得出是会话内容的，`text` 是 `null`。和聊天无关的内部行直接跳过。
- `after`、`before` 是游标，调用方原样带回，不解析。`before` 为 `null` 表示已经到头。
- **接着读**：`--after` 返回上次之后新出现的，加上之前给过、现在变了的（比如工具跑完了），后者用原来的 `id` 整条再给，调用方按 `id` 覆盖。没有新的就是空的 `items`。一次给不完时 `more` 为 `true`，用新的 `after` 接着要。
- **不能接在一起时**：换了会话（`/clear`、`/resume`）、退回了旧提问、同名 agent 重开、文件变短或游标对不上，`--after` 和 `--before` 都返回 `reset:true` 和当前会话的最后一段。调用方看到它就清掉旧内容，从这一段重新开始。被退掉的内容不再给。
- 还没有会话（刚启动）：`ok:true`，`session` 为 `null`，`items` 为空。
- 正在写的半行留到下次；坏行、不认识的行不能让整段读不出来。

`--item ID` 返回 `{"ok":true,"name","instance","session","item":{…},"detail":{…}}`，`item` 和列表里的一样，`detail`：

- `input`：调用的参数；`output`：结果的文字；`changes`：改动，每项 `file`、`old`、`new`。没有的写 `null`。每段文字是 `{"text":"…","truncated":false}`。
- `command` 条目只有 `output`，没有输出是 `null`。
- 消息在列表里被截断的，`detail.text` 给更长的一份。
- `ID` 不在当前会话里：退出码 1，`item_not_found`。

截断：列表里每条文字最多 64 KiB，`target` 最多 4 KiB，细节每段最多 256 KiB，按完整的 Unicode 字符截，`truncated` 写明。一次输出大约不超过 2 MiB，超过就少给几条，用游标接着要。

错误：这一家不支持，退出码 9，`unsupported`；会话文件读不了，退出码 1，`transcript_unreadable`；游标格式不对、参数冲突，`usage`；没有这个 agent，照现有命令。

### `status` 的新字段

`corral status` 加 `supports:{"transcript":true,"answer":false}`，`wait` 返回的状态对象也有。

- `transcript`：这一家接没接读会话。`answer`：`corral answer` 对这个 agent 能不能用，要这一家接了、它的 pen 也支持。现在只有 canter 是 `true`。
- `capabilities.answer` 的意思和值都不变。

### 怎么分

- 每家自己的（怎么读它的记录、怎么认退回和压缩、工具归哪一类）只写在那一家；`Adapter` 加一个可选的方法，没写的默认不支持。
- 公用的放一处：输出格式、游标、翻页、截断、`reset`、错误码。公用代码里不出现哪一家的名字。
- 以后接 Codex、canter 不改公用部分。在 `docs/DESIGN.md` 写一张小表，说明这两家的记录怎么对上这套格式，对不上的写明。

### 文档

`docs/CONTRACT.md` 加一节：命令、字段、`reset` 的规矩、截断、错误码、对 paddock 的影响，以及这几条限制：文字一段说完才出来；退回要等下一句才看得出；用时包含等批准；会话格式是各家内部的，升级后可能要跟着改；子 agent 自己的会话不在里面。

## 怎么算做完

照抄需求：

- 按先后给出主会话里的：用户说的话、agent 说的话（原文、时间）；每次工具调用（是什么、对着什么、成功还是失败、用时，还在跑的也要有）；点开才看的细节（改动的前后内容、命令输出，太长的截断并标明）；压缩过、被打断、出错停下的位置。
- 能接着上次读：每条有不变的编号，能只要某处之后的新内容。agent 干活时 paddock 大约每秒问一次。
- 能从后往前翻：打开时只要最后一段，往上滚再要前面的。
- 换了会话、退回旧提问重新编辑时，能让 paddock 看出来，不会把两段接在一起。
- 经 ssh 在远程机器上跑同样的命令，结果一样。
- 不认识的记录类型跳过或标成「其他」，不让整段读不出来。
- 思考的正文不要。
- 现有命令和 JSON 字段的意思不变，只加。会话内容只在有人问时读出来给调用方，不另存一份，不写进日志。

- 验证只做这些：
  - 先写会失败的测试再改，用编的会话文件，盖住：并行工具不漏结果、退回旧提问、压缩前的能翻到、换会话、干活时插的话、`!` 和 `/` 命令、粘贴的标签（包括正文里原样提到标签的）、改文件和新建文件的行数、工具从在跑变成跑完、半行和坏行、截断。
  - 编一份 150 MB 左右的会话，取最后一段和接着读都不能从头读整份文件；报一下 release 版各用了多久。
  - 用编好的程序对 `ranch/main` 只读跑一次，只报条数、各种 `kind` 的个数、有没有报错，不输出正文。
  - `cargo test --all-targets`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 最后各跑一次。
  - 觉得不够，在回复里说，不要自己加。

## 不要做

- 不做回答提问、批准，不动钩子、不动 PermissionRequest 的等待时限。
- 不接 Codex、canter 和别家；不改 paddock、canter、技能、`HANDOFF.md`。
- 用户的真实会话只能看结构（有哪些字段、多大），不把内容写进仓库、测试、完成记录或回复。测试数据自己编。
- 不安装、不部署、不换 `~/.corral/.runtime/helper`；自动测试不碰真的 `~/.corral`、`~/.claude`。
- 不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事（包括要改上面的命令和字段），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r71` 上提交。

## 对 paddock 的影响

兼容的新增：多一条命令、`status` 多一个字段，现有的不变。旧版 corral 没有它们：没有 `supports` 就当不支持，只显示终端。这一版只读文件，不用换 helper，已经开着的 Claude 也能读。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：新增只读的 `corral transcript`，支持取末页、往前翻、接着读和按编号取细节。只有 Claude Code 实现了适配器的可选方法。公用层处理输出、游标、截断、重置和错误。补了 CONTRACT 和 DESIGN 的三家对照。对 paddock 是兼容新增，`status`、`wait` 的 `supports` 可直接用，`capabilities.answer` 没改，旧版缺字段就只显示终端。
- 验证：先用隔离的合成会话跑，旧版 5 项不认命令、1 项缺 `supports`，实现后 6 项通过。覆盖并行工具和增量更新、退回和压缩、换会话、插话、两种命令和粘贴标签、改写和新建行数、坏行和半行、Unicode 和整页截断。前台 `cargo test --all-targets` 640 通过、0 失败、21 忽略（含单独跑的计时测试），`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 均通过。
- 大文件：合成 157,906,395 字节的 JSONL，约每 40 KiB 一条提问。release 版从末尾分块取最后 50 条用了 5.03 ms，追加一句后 `--after` 取 1 条用了 2.69 ms，含命令启动和解析 JSON。前者读到第 51 条，后者核对上一个提问后就停，都不用读到文件头。对 `ranch/main` 只读一次，50 条（assistant 13、thinking 13、tool 20、user 4），无报错。
- 拿主意的地方：用完整行末位置和块序号区分条目，游标核对实例、会话、文件和已读尾部，只带位置、状态和校验信息。增量装不下时先取完同一份快照。工具参数按 JSON 文字给，单条细节经转义后过大再把每段截到 64 KiB。往前翻、取很早的细节和确认很远的退回要从末尾回查，可能读到文件头。没有改任务约定，没有要主控决定的事。
- 没做的事：没接其他家，没做回答或批准，没动钩子、技能、paddock 和 helper，没安装部署、合并或推送。按清单没有另做 ssh 实测。
- 踩过的坑：最初接着读会顺着连续提问一直往前查，计时约 92 ms，还会漏给增量页的 `before`。改成查到前一条且没有待配对的变化就停。只看父节点跳转会误删并行工具的兄弟结果，改成核对是否跨过旧提问。控制字符经 JSON 转义后会比原文大，补了按实际输出大小截断的处理。

## 主控审查

- 2026-12-27，ranch/main。看过全部 diff：命令、字段和约定一致，只动了该动的；公用代码里没有哪一家的名字；不写文件，不记正文。没有必须改。
- 重跑标准测试：640 通过、0 失败、21 忽略，clippy、fmt 通过。
- 另用隔离环境和新程序翻了本机 10 份真实会话，只数条数和时间，不看正文。用户的话、插话、工具次数、压缩次数和记录对得上，编号不重复。发出后马上退回改写的提问没有再给出来。165 MB 那份打开 11 毫秒，没有新内容时接着读 2 毫秒。
- 对本会话试过：正在跑的命令报 `running`，跑完用原编号变成 `ok` 并带用时。Codex 报 `unsupported`。
- 建议改（不挡合并，要不要做由用户定）：每翻一页都从文件末尾重新往前找，越往前越慢。165 MB 那份翻到最前面时一页要 1.3 秒；33 MB 上下的最慢约 0.1 秒。
- 没验的：经 ssh 在别的机器上跑，只确认命令不依赖本机环境。paddock 用真会话接上再看。
- 对 paddock：兼容新增，字段没变，在 P5-230 里接。只换命令，不换 helper，不用重开 agent。
结果：一次过
