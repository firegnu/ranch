# 任务：`corral quota`，查 Claude、Codex、agy 各用了多少额度（R68）

2026-12-26，ranch/main 交给 ranch/dev-r68（Codex，碰要害：`gpt-6.3-astra` / xhigh）。
路由：碰要害 / 交叉审查要 / 影响面：碰要害（路由：重（置信 0.49）、要、碰要害）
类型：功能变更
依据：本轮加一条只读命令和它要的取数办法；不改现有命令的输出，不改 paddock。
提示：围绕已确认的使用目标完成变更，优先沿用现有机制。
你是被委派的 agent：照本文件做，不要再开别的 agent。

## 来历

paddock/main 12-26 转来（用户看过样稿，让它直接送来）：

- 「用户想在 paddock 的总览页和菜单栏看到各家还剩多少额度，请 ranch 给一条只读的查询命令，paddock 只调用它。」
- 「按家列出 Claude、Codex、agy 的每个时间窗：叫什么或多长、用了百分之几、几点重置（Unix 秒）、这个数是什么时候取到的。读不到的写明不知道，不要当成 0；过了重置时间的旧数作废。一家出错不影响别家。」
- 「用户自己的状态行（ccstatusline）必须照旧显示，也不要改他的配置文件。」
- 「不要：读登录凭证，或自己拿凭证去调接口；把真实用量写进仓库或日志。」「上下文用量这次不要。」

## 先读

- `docs/CONTRACT.md`：「`corral history`」「出错停下的一轮（R63）」「`corral start` 修复断掉的共用 helper（R62）」。
- `crates/corral/src/agents/claude.rs` 的 `hook_args`、`hooks.rs` 的 `helper`、`agents/transcript.rs` 的 `tail`、`history.rs`。
- `/Users/firegnu/Developer/personal_projs/paddock/docs/调研/P5-223-额度能从哪里读.md`（只读）。

## 已查清的（主控 12-26 实测，Claude Code 2.1.358、Codex 0.180.0、agy 1.6.4）

**Claude Code**（隔离目录、假凭证、本机假服务器，额度数字是编的）
- `--settings` 里的 `statusLine` 会盖过用户设置里的命令，标准输入里有 `rate_limits.five_hour`、`seven_day`，各带 `used_percentage`（0 到 100）、`resets_at`（Unix 秒）。
- 先存一份、再把同样的内容交给用户原来的命令：渲染出来的画面和不接时一样（两行、颜色、宽高、缩进）。只给 `command` 时，用户设置里的 `padding` 仍生效。
- 用户没设状态行时，接了哪怕什么都不输出，输入框下面的「? for shortcuts」提示也会消失。
- 官方文档：只有订阅账号有这两项，会话第一次收到回复以后才有，两项可能各自缺，过了重置时间会去掉；命令退出码不是 0 或没有输出，状态行就变空；新的更新会取消还没跑完的命令；切权限模式等也会重跑状态行，这时没有新回复，数还是旧的。
- 没查清：用户命令行自己也带 `--settings` 时两份怎么合。

**Codex**
- 会话记录 `token_count` 事件的 `payload.rate_limits`：`primary`、`secondary` 可以是 `null`，各有 `used_percent`、`window_minutes`、`resets_at`（Unix 秒）；记录行有 `timestamp`。本机最近两周只有 `primary` 一个窗，`window_minutes` 是 10080。没有订阅额度的会话 `rate_limits` 可能是 `null`。
- 最近十来个会话里，最后一条带额度的事件离文件末尾都在 6 KB 以内。

**agy**
- `agy usage --json` 的 `command.data.groups[]`（`name`）、`buckets[]`（`id`、`window` 是 `weekly` 或 `5h`、`remaining_fraction` 0 到 1、`reset_time` 是 ISO 时间，可能没有）。一次约 6 秒，要联网，用的是它自己的登录。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r68`，分支 `r68`（已从 main 建好）。只动 `crates/corral`、`docs/CONTRACT.md`、`docs/DESIGN.md` 和本文件。
- 编译前设 `CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r68`。

## 要做的

### 命令和字段

`corral quota`，没有参数，固定列三家：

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

- `used_percent`：已用的百分比；agy 由剩余换算。不知道就是 `null`，绝不写 0。
- `resets_at`：Unix 秒，不知道就是 `null`。
- `at`：这个数是什么时候由那一家给出的，不是命令运行或状态行重跑的时间。
- 作废：`now` 到了 `resets_at`，这个窗的 `used_percent`、`resets_at` 都变成 `null`，窗和 `at` 照样列。没有 `resets_at` 的，从 `at` 起过了 `minutes` 那么长就作废。
- `minutes`：窗有多长，照来源给的换算，认不出就是 `null`；窗有几个、多长都不写死。`id`：Claude、agy 用来源里的名字，Codex 用 `primary`、`secondary`。`group`：只有 agy 有。
- `reason`：有窗可列时是 `null`；没有时写原因：`not_installed`、`no_data`（装了，还没取到过）、`failed`（取了但失败或格式不认识）。
- 一家出错只影响它自己，命令照样 `ok:true`、退出码 0。
- 只读本机已有的数，不等网络；和 `corral ls` 一样轻，paddock 大约一分钟调一次。

### 取数

1. **Claude**：`corral start` 开 Claude 时，在现有的 `--settings` 里加上状态行命令：把额度交给 corral 存一份，再把同样的内容交给用户原来生效的命令。
   - 用户原来的命令照 Claude 自己的次序找：项目 `.claude/settings.local.json`、项目 `.claude/settings.json`、用户设置（认 `CLAUDE_CONFIG_DIR`），开的那一刻定下。只读，不写这些文件。
   - 都没设时不接，Claude 那家就取不到新数。用户自己命令行带了 `--settings` 的，他的状态行不能被盖掉；先查清两份怎么合，做不到就不接。
   - 存数那一步失败、`helper` 断了或还是不认识这个入口的旧版，用户的状态行都要照旧显示。部署后 helper 会有一段时间还是旧版。
   - 只存百分比、重置时间、取到的时间，内容里的其他东西（目录、会话、花费）一概不存。
   - 闲着的会话重跑状态行，不能把旧数记成刚取到的。内容里 `cost.total_api_duration_ms` 之类只在收到新回复时变的字段也许能用，先验证。
   - 多个会话同时写，不能写坏，也不能让旧数盖掉新数。agent 停掉以后，数还在。
   - 墙（fence）里的写不进去就算了，不报错，不为它改墙的规则。
2. **Codex**：读本机会话记录（认 `CODEX_HOME`）末尾的最后一条额度，在最近改过的几份里取最新的；不限于 corral 开的。读多少要有上限。只取额度那几个数。
3. **agy**：`corral quota` 先给上次存的数；存的数超过 10 分钟、又没有别的在取，就在后台起一次 `agy usage --json`，这次不等它，下次调用就是新的。设超时，失败也隔 10 分钟再试。没人调 `corral quota` 时不取。没装就是 `not_installed`。
4. 存下的文件放 `~/.corral` 下，权限只给自己。旧版 corral 不认识它们也不能出错。

### 文档

`docs/CONTRACT.md` 加一节：字段、作废的规矩、每家多久更新一次、给不出的情况（没有 agent 在跑时 Claude、Codex 不更新；部署前已开着的 Claude 不更新；没设状态行的不更新；在别处用掉的要等下一次回复；换了账号分不清），以及部署时要换 helper。`docs/DESIGN.md` 写一句为什么这样取。

## 怎么算做完

- `corral quota` 按上面的字段给出三家；读不到的是 `null` 加原因，过了重置时间的旧数作废，一家出错不影响别家。
- 接上以后，用户原来的状态行画面和不接时一样；用户的配置文件没有被写过。
- 没读登录凭证；仓库、日志、测试、完成记录里没有真实用量（测试数字用编的，真实数据只看结构）。
- 现有命令的输出、启动流程不变。
- 验证只做这些：
  - 先写会失败的测试再改。至少盖住：作废、缺一个窗、`null`、坏文件；旧数不盖新数、多个同时写；闲着重跑不更新 `at`；存数失败、helper 断了、helper 是旧版时用户命令照样拿到原样内容；agy 用假程序测后台取、超时、失败后不连着重试。
  - 真的 Claude Code 用隔离的 HOME、`CLAUDE_CONFIG_DIR`、`CORRAL_HOME`、假凭证和本机假服务器跑一次，对比接和不接的画面。不用用户的账号，不花额度。
  - `cargo test --all-targets`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 最后各跑一次。

## 不要做

- 不读 `auth.json`、钥匙串或任何登录凭证，不自己调额度接口，不用 `codex app-server`。
- 不改用户的 Claude、Codex、agy 配置和状态行脚本；不改 paddock、fence、技能、`HANDOFF.md`。
- 不做上下文用量、历史、图表，不加别的家。
- 不安装、不部署、不换 `~/.corral/.runtime/helper`；测试不碰真的 `~/.corral`。
- 不对 `corral ls` 里现有的 agent 做 `stop`、`send`、`keys`、`upgrade`、`attach`。
- 不要按项目名或路径批量杀进程（`pkill -f ranch`、`pkill -f corral` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的进程用起的时候记下的 PID。
- 碰到要拿主意的事（包括要改上面的字段），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r68` 上提交。

## 对 paddock 的影响

兼容的新增：多一条命令，现有的不变。旧版 corral 没有它，报 usage（退出码 1），paddock 当作不知道。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- 做了什么：新增 `corral quota`，按窗口给出三家的已用百分比、重置时间和取数时间。Claude 接已有状态行，按主会话回复时间加锁比较、原子落盘。Codex 读最近修改的会话记录末尾。agy 按需在后台刷新，超时或失败后隔 10 分钟再试，已有的数保留原时间。补了 CONTRACT 和 DESIGN。对 paddock 是兼容新增，现有调用不用改。
- 验证了什么：先看测试因缺少目标行为失败，再实现并复测。新增 7 项通过，覆盖缺窗、空值、作废、坏文件、并发、旧会话重绘、存数失败和 helper 断链或过旧时的原样转交，以及假 agy 的后台刷新、超时、并发和退避。用隔离 HOME、CLAUDE_CONFIG_DIR、CORRAL_HOME、假凭证和仅本机可达的假服务器跑了 Claude Code 2.1.358，接入前后两行共 240 格的文字、位置和前景色一致，设置文件字节不变。接入后首次回复取得两个模拟窗口，切换权限模式重绘后两个窗口和时间均不变，测试 agent 已停。
- 全量检查：`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 通过。`cargo test --all-targets` 中 corral 286 项通过、12 项按原设置忽略，工作区测试在 ranch-dispatch 的 `resource_tests::original_template_is_pinned_to_bytes` 失败。只读核对了分支起点和 R67 的 `df7f345` 前后版本，测试期望值对应修改前的模板，实际值对应修改后的模板。本任务未改 dispatch，未绕过断言。
- 拿主意的地方：没有改约定，也没有待主控决定的 R68 问题。Claude 用助手回复的时间，取不到就不更新，无需存会话标识或花费。Codex 最多检查 4096 个目录项、8 个文件各 64 KiB。agy 超时设为 15 秒。
- 没做的事：没读登录凭证，没用真实账号、真实额度或真实 agy 验证。没改用户配置、paddock、fence、技能或 HANDOFF，没安装、部署、切换用户的 helper、合并或推送。部署需另换共用 helper，已开的 Claude 要重开才接入。
- 踩过的坑：实测两次 `--settings` 只取最后一份，后者没写状态行也不会继承前一份里的命令，所以用户自带时跳过接入。Claude 一句短回复后面也有超过 64 KiB 的记录，最初沿用 64 KiB 找不到回复时间，改为仅 Claude 额度读取最多 1 MiB 并加了回归用例。

### 第一次返工（2026-12-26，按主控判断）

- 做了什么：按主控采纳的 7 条修改。Claude 先查主仓库根的本地设置，遇到 Git 标记却认不准根目录就不接。只认有 `stop_reason` 的回复，出错只认 HTTP 429。还要核对当前实例最近的 `SessionStart`，会话不符、事件读不到或回复不晚于开始时间都不存。存数转后台，原命令不等它。agy 成功、失败和超时都清理本次进程组，版本检查行为不变。总帮助列出 `quota`。Claude 和 agy 缓存里将来的时间作废，仍可正常存数和刷新。更新了 CONTRACT，字段不变，paddock 不用动。
- 验证了什么：每条先用失败测试复现。返工后 `quota` 16 项、`adapters` 11 项、`integration` 13 项、相关 `--lib` 6 项全部通过。`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check` 和 `git diff --check` 通过。
- 真机验证：在隔离的 HOME、CLAUDE_CONFIG_DIR、CORRAL_HOME 下用假凭证和本机假服务器跑 Claude Code 2.1.358。从工作树子目录启动，主仓库、工作树、工作目录和用户设置各有状态行，接与不接都显示主仓库的本地命令。两行共 240 格的文字、位置、前景色一致，设置文件内容未变。正常分段回复更新，第一段后按 Esc 打断和 HTTP 400 后重绘都保留旧数和原时间，HTTP 429 更新数和时间。两个测试 agent 已停，临时探针已删。
- 拿主意的地方：按主控判断，缓存锁最多等约 0.2 秒。用启动时的 corral 在后台给共用 helper 设 1 秒期限，整个后台管道都不占状态行的输出。没有待主控决定的问题。
- 没做的事：审查第 7、9、10 条不改。按主控指定范围验证，没重跑全量，没用真实账号、真实额度或真实 agy，没部署、合并或推送。
- 踩过的坑：只让未来的缓存让位还不够。时间回调后，旧会话重绘还能拿将来的回复覆盖已经存好的新数，已在存数前跳过这类回复并补测试。占锁测试首次并发运行把程序首次启动时间也算进去了，改成计时前先用空输入运行一次，原来的时间断言不变。

### 第二次返工（2026-12-26，按主控判断二）

- 做了什么：Claude 只取本实例当前会话最后一次 `SessionStart`，其他会话启动不再挡住额度更新。按工作目录的真实路径往上找 `.git`，主仓库根是用户主目录且工作目录在别处时，跳过主目录的本地设置。公开字段不变，paddock 不用动。
- 验证了什么：先用测试复现了后台会话最后启动、从软链接进入仓库子目录、主目录本身是仓库这三种情况，修复后 `--test quota` 18 项全过，`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 通过。
- 真机验证：用隔离环境、假凭证和本机假服务器跑 Claude Code 2.1.358。按「←」后回到原对话，确认备用会话的 `SessionStart` 排在当前会话之后，收到新回复后缓存的模拟额度和时间都更新了。测试 agent 和残留的后台进程已停，临时探针已删。
- 拿主意的地方：按主控判断二只改复核第 1、2 条，没有待主控决定的问题。
- 没做的事：第 3、4 条只在 CONTRACT 里写明限制。同一时间的新额度可能被跳过，显示落后一次回复。查根目录的 `git` 卡住时启动也会等。没跑全量，没部署、合并或推送。
- 踩过的坑：按「←」再回来，原对话的会话编号可能改变，两个会话的启动顺序也不固定。实测按返回后状态行里的会话编号核对事件顺序。

## 主控审查

- 2026-12-26，ranch/main。看过三次提交的全部 diff：字段和约定一致，只动了该动的，没读登录凭证。用本机真实的 Codex 记录只看结构试过一次，读得出来，约 0.02 秒。
- 交叉审查（`docs/任务/R68-审查.md`）：第一轮 4 条必须改，第二轮 2 条，第三轮「可以合并」。主控查出 1 条：断网报错会给旧额度带上新时间。
- 合并后在 main 上重跑全量：634 通过、0 失败、20 跳过，clippy、fmt 通过。
- 用户同意的收紧：只改会弄坏状态行或平常会显示错数的，其他写进 CONTRACT 的限制。
- 对 paddock：兼容新增，字段没变，在它自己的任务里接。部署要换共用 helper。
- 结果：返工 2 次
