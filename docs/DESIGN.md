# ranch 设计

## 1. 是什么

每台机器、每个用户只能有一份的运行时：数据和全局位置只能有一个主人。用户 10-05 定：把它们从 Saddle 里拉出来，独立成 ranch；Saddle（TUI）和 paddock（GPUI）都只是前端（来历见 `../paddock/docs/背景与决策记录.md` §6g–§6j）。

| 部分 | 来源 | 状态 |
| --- | --- | --- |
| corral（agent 运行时，命令 `corral`） | Saddle `crates/corral-core`，提交 `a31dea2` | 第 1 步 |
| dispatch（路由命令 `ranch dispatch route`、`corral-dispatch` 技能，不带遥测） | Saddle `plugins/dispatch` | 第 2 步 |
| 遥测、Drover、插件系统 | Saddle | 不迁；用户 10-05 定砍掉，Saddle 删除代码，数据留在磁盘上 |
| fence（sandbox，命令 `fence`，`corral start --sandbox` 调它，接 srt） | 新做 | 设计中，见 §8 |
| pony（聊天软件机器人，命令 `pony`，每台机器一份、后台常驻） | 新做（R38） | 第一期，见 §10 |

## 2. 与前端的关系

- 前端只调用 ranch 装好的命令，读 JSON 输出，不在 Cargo 里引用 ranch 的包，不读内部状态目录。各自的依赖、锁文件、工具链互不进入。
- 全局位置归 ranch：`~/.corral`、`~/.local/bin/corral`、corral 技能（`~/.claude/skills/corral`、`~/.agents/skills/corral`，R8 起还有 `~/.gemini/config/skills/corral`），以后还有 `~/.local/bin/ranch` 和 `corral-dispatch` 技能目录。Saddle、paddock 不再打包、安装这些。
- pony（R38）的位置也归 ranch：`~/.pony/`（配置、凭证、状态、日志，见 §10）、`~/.local/bin/pony`、`~/Library/LaunchAgents/local.ranch.pony.plist`（launchd 用户服务）。前端同样只通过命令用它：paddock 读 `pony status` 的 JSON（`docs/CONTRACT.md`），不读 `~/.pony`。
- Saddle 是保底版（用户 10-05）：不再加新功能。用户 10-07 基本不用 Saddle 了，定“保底规矩放松吧，Saddle 不用再写影响了”：改 ranch 时只按 AGENTS.md 的规矩写明对 paddock 的影响，不再写对 Saddle 的影响，也不再问 Saddle 跟不跟。
- 单独分发 paddock 时，打包带上 ranch 的某个版本（paddock DESIGN §7）。
- R60：为让 paddock 按实际派活的 agent 分组，`corral start` 把当时确认的调用者名字和 instance 存进新 agent 的 `meta.json`，这样调用者停掉、同名重开或新 agent 原地升级后，`ls` 和 `status` 仍能给出原记录。`started_by` 只供查询，认不出就记 `null`，不拦启动，R18 的继承检查照旧。
- R61：`corral history` 把最近 24 小时的状态段和已读位置一起原子写入 `cursor`，复用状态机和增量读取，paddock 定期查询不用重放整个事件文件。`ls` 和同名重开会清掉旧目录里的记录，所以在原有锁内、清理前按 instance 单独存下那次运行的公开字段和状态段。
- R68：`corral quota` 复用 Claude 已有状态行和 Codex 会话记录里的额度，agy 只在有人查询时由它自己的命令在后台刷新缓存，这样 paddock 定期查询不用等网络，corral 也不用读登录凭证。

## 3. 安装

- 打包工具（Rust）生成不可变版本目录 `~/.local/share/ranch/versions/<ranch 提交>/`：`bin/corral`、`bin/ranch`、`share/corral/`（随程序的资源和设计文档）、`BUILD.txt`（提交、目标平台、工作区是否干净、校验和）。目录已存在就拒绝；只生成目录，不切链接、不装技能。
- R17b 起版本目录还有 `bin/fence`、`share/fence/`（`runner.mjs`、记着打包时 node 路径和版本的 `runtime.toml`）、`lib/srt/`（固定版本的 srt）；打包机器要有 node ≥ 22.12 和 npm，没有就打包失败。corral 用同一版本目录里的 fence，前端调 PATH 上的 `fence`，所以部署时 `~/.local/bin/fence` 和别的链接一起切。
- R38 起版本目录还有 `bin/pony`。部署时 `~/.local/bin/corral`、`~/.local/bin/ranch`、`~/.local/bin/fence`、`~/.local/bin/pony` 一起切；第一次装 pony 的常驻服务（`pony service install`）仍是用户在场时的单独操作，之后由 `ranch deploy` 按需更换定义或重启。没有 `~/.pony/config.toml` 的机器上 pony 什么都不连（别的机器默认关着，见 §10）。
- 切换 `~/.local/bin/corral`、`~/.local/bin/ranch` 和安装技能（`corral install-skills`、`ranch dispatch install-skills`）是单独的部署操作，用户在场时做。已在运行的 agent 由启动它的那份 corral 管理；要换过来用 `corral upgrade`（用户 10-05 定：第 1 步切换时不做）。
- R41b 起部署用 `ranch deploy <版本> [--dry-run] [--yes]`：检查不可变版本目录的 `BUILD.txt`、程序校验和和可运行性，先打印计划，用户在普通终端确认后拿部署锁、复查链接，再一起切目标版本包含的程序链接；技能有变才重装，全局插件只重装本机已装且有变的。目标没有的程序链接、foreign 技能和插件保留；不打包、不删版本、不碰在跑的 agent、不 `corral upgrade`，共用 helper 只有断了才换（R62）。R41c 起再按下面的规则处理 pony，最后核对。`--dry-run` 只预览；非终端且没有 `--yes` 时退出 1、什么都不写。中途失败不自动撤回，列出完成、失败、未做的步骤，修好后重跑同一条命令会跳过已完成的部分。真部署开始、结束各记一行到 `~/.local/share/ranch/deploys.jsonl`，下次计划会显示上一条记录及中断提示；每行单独按字节解析，截断在中文字符中间也只把那一行当作不完整。退回用打印出的当前 deploy 程序绝对路径运行 `ranch deploy <旧版本>`。混合链接按程序内容推算上一版，算不出来则打印逐个链接的恢复命令。只新增给人用的中文命令，不进 CONTRACT，paddock 不用动。
- R62：`.runtime/helper` 链接还在但目标程序不存在或不能执行时，使用它的 agent 报不了状态。即使四个程序链接已是目标版本，部署计划也单列修复这一步。确认后复查，仍断着才原子换到目标版本的 `corral`，记入部署步骤并在最后核对。目标版本没有 `corral` 时照旧拒绝部署，并说明断链。可用的旧版只提醒，没装过也不新建。换好后，已在跑的 agent 下次触发钩子就能继续记事件。

- pony：问目标版本的 `pony status` 和 `pony service install --dry-run`，用 pid 查真实程序（macOS `proc_pidpath`）并比 sha256。重启计划列出运行版本，不在版本目录内则列真实程序路径。服务未装或非 macOS 只切链接；服务装着但没在跑时说明 `last_exit`，父进程不是 launchd 时提醒自行重启，这两种都不重启、不替换定义。跳过 replace 时写明定义没换、给出会启动 pony 的安装命令，手动运行的须先自行停止。在跑的 launchd 服务若 plist 为 `replace`，用目标版本的 `pony service install --yes`；plist 相同且程序有变才 `launchctl kickstart -k gui/<uid>/local.ranch.pony`，程序相同不重启。服务装着而目标不支持 `service` 则拒绝，要求先用当前版本卸服务。重启后每半秒查状态，最多 30 秒，确认 `running:true`、pid 换了、真实程序与目标内容一致；Slack 连接状态照实打印，不作为成功条件。pony 的计划、核对和执行结果都入部署记录；已执行 pony 操作后失败才报告当前运行状态与日志，没在跑就把这句放在最前面，并列出 `~/.pony/logs/launchd.log`、`pony.log`。不只凭 plist 存在就声称 launchd 会重试，正常退出也不这样提示。
- 重跑未完成的同一目标部署时，沿用那次记录里的上一版和退回办法，并在计划中说明，不能把已切过的链接当成原始状态。当前链接已经等于目标版本时，退回办法取最近一次去该目标的部署记录。pony 每次都按实际运行进程判断，所以链接已切过但旧程序仍在跑时，续跑仍会列出重启。若未完成记录里 `pony_service` 失败且 `pony.before.running` 为 true，说明原本在跑的服务可能被 deploy 卸下：失败汇报提示先用目标版本 `pony service install --yes` 恢复；续跑也会列出并在确认后执行该安装，即使 plist 已是 same、pony 已停。再次失败仍保留最初在跑的记录；原本就没在跑的服务仍不启动。
- 追加部署记录前，文件非空且末字节不是换行时先补换行，保留旧半行，同时让新的 started／结束记录各自可解析。

### 在另一台机器（Linux）上装和升级（R10，10-16）

用户的远端多半是 Linux 或 VPS，ssh 能连上。macOS（aarch64）和 Linux（x86_64）都编得过、测得过；Linux 上的实测机器用 pi、omp 走过 start、钩子状态、send、reply、wait、pause/resume、经 ssh 的 attach、stop。

- **装**：在那台机器上取 ranch 的代码，`cargo run -p ranch-package` 打出版本目录（`BUILD.txt` 的目标是那台机器的平台）；用户在场时切 `~/.local/bin/corral`、`~/.local/bin/ranch` 的链接，跑 `corral install-skills`、`ranch dispatch install-skills`。和本机同一套规矩。
- **升级**：同上，再加 `corral upgrade --all`，把在跑的 agent 换到新版本。
- **代码怎么过去**：远端仓库设 `receive.denyCurrentBranch updateInstead`，本机用 `git push <host>:<目录> <分支>` 直接推过去，不经 GitHub。
- **前端不装、不升级远端**：那是用户在场时的部署操作。前端只读远端的状态（连不连得上、corral 在哪、`--version`）。
- **corral 不需要在非交互 ssh 的 PATH 里**：`~/.local/bin` 常常只在交互登录 shell 的 PATH 里。前端第一次连上时找一次（先 `command -v corral`，找不到试 `$HOME/.local/bin/corral`），看 `corral --version` 的 `contract` 是不是 `"1"`，记下绝对路径，以后直接用这个路径调。agent 程序（如装在 nvm 目录里的 pi）也不必在那个 PATH 里：corral 开 agent 时用 `$SHELL -l -i` 重建登录环境。
- **attach**：`ssh -tt -e none <host> <corral 绝对路径> attach <名字>`。`-tt` 是因为 `corral attach` 要求两头都是终端；`-e none` 关掉 ssh 的 `~` 转义，免得行首打 `~.` 断开。本机这头必须是真终端，窗口大小随 ssh 送过去；本机不是终端时远端拿到的是 0×0，agent 画不出东西。

## 4. 步骤

1. **corral**（任务：`../paddock/docs/任务/M2-ranch与corral.md`）：迁入、打包工具、切换 `~/.local/bin/corral`；Saddle 侧改成用 ranch 的 corral（需求交 Saddle 主控）。做到 Saddle 和 paddock 都能用为止（用户 10-05：“先把corral从saddle中拉出去，直到saddle能够和新的corral一块工作”）。
2. **dispatch**（任务：`../paddock/docs/任务/M3-dispatch进ranch.md`）：路由做成 `ranch dispatch route`，去掉遥测；`corral-dispatch` 技能归 ranch 安装（`ranch dispatch install-skills`），删去遥测部分、命令改成 ranch 的；Saddle 删掉内置 dispatch 插件、放掉技能归属（需求交 Saddle 主控）。

## 5. 待定

- （已定，用户 10-05）只再拆 dispatch（不带遥测），之后转回 paddock 开发；遥测、Drover、整个插件系统砍掉（Saddle 删代码），两个前端只靠 ranch 的 corral 和 dispatch。
- （已定，用户 10-15）~~插件协议的共享方式~~：不再需要，由 §7 的适配器结构取代（用户 10-14 定各家 agent 按代码级别的插件类型接入，编进 corral，不做运行时加载的插件协议）。
- （已定，用户 10-20、10-21）范围从「只再拆 dispatch」扩到聊天软件机器人 pony（R38）：放进 ranch，和 corral 一样每台机器一份、后台常驻，不开 paddock 也能用；照 §7 的思路按代码级插件式设计，分两期；见 §10。

## 6. corral 暂停（冻结）（用户 10-07）

用户在 paddock 提出：“agent能否有一个pause的功能。pause就是暂停而不是停止……不让其对外有连接或者之类的行为”，选“冻结”；用法是下班或网络不好时，活都做完后一键把全部 agent 冻住，第二天继续，不用一个个关掉重开（来历和原话见 `../paddock/docs/DESIGN.md` §13「agent 暂停（冻结）」）。任务 `docs/任务/R1-corral暂停与继续.md`。

- `corral pause NAME`／`corral resume NAME`：pen 对 agent 的进程组和另开进程组的子孙进程发 `SIGSTOP`，继续时发 `SIGCONT`。不改 agent 程序、配置和文件，对 claude、codex、pi、omp 和任何程序都一样。
- `status`／`ls` 多 `paused`、`paused_at`，原有 `state` 不变（兼容新增）。暂停中 `send`／`keys` 报 `paused`，attach 输入丢掉；`wait`、`--after` 不把暂停当作做完或安静；`stop` 先解冻再停；原地升级后保持暂停。
- 旧版 pen 不认 pause，报 `unsupported`，要先 `corral upgrade`；不在命令行这边直接发信号。
- 冻结范围（交叉审查 R1，用户 10-07 接受）：冻 agent 的子孙和它们所在会话里的所有进程，冻完逐个确认停住；冻结那一刻正好另开新会话、父进程又同时退出的进程（守护进程两次 fork）会漏掉。macOS 没有系统级冻结一组进程的手段（Linux 有 cgroup freezer），轮询进程表堵不死这个空隙；用户只在活都做完后暂停，这种情况一般不会发生。
- 对前端：满足下面的部署条件后，Saddle 不跟也能用（暂停的 agent 显示原来的状态，send 收到 `paused`），用户 10-07 定不跟；paddock 在 P5-33 接界面。
- 兼容边界（交叉审查 R6 指出）：旧版 corral 的命令行和后台提醒进程不读 `paused`，对暂停中的 agent 会误判：旧 `wait` 报 idle 或 stopped-quiet，旧 `send --after` 提前送或把等待记成 unknown（旧 send 被拒、旧 stop 正常）。新版无法替旧客户端纠正，所以靠部署次序保证不混用：只有换成新 pen 的 agent 才能暂停；先切 `~/.local/bin/corral`，再 `corral upgrade --all`（同一条命令把 pen 和持久提醒都交给新版），逐项 complete；还要确认没有旧版 corral 的进程还在跑（`ps` 查旧版本目录下 `corral` 的 `wait`、`__after` 等进程：切链接前就起的 `wait` 不会被换掉，无记录的旧提醒也不在 `upgrade --all` 能发现的范围内），有就等它们结束或让发起者用新入口重开。这些都满足之后才开始用暂停。Saddle 默认按 PATH 找 `corral`，切链接后即是新版；配置里固定了旧版本路径的不在保护之内。用户 10-07 同意先切链接、再 upgrade 的处理（“R6 我同意”），复核补上“确认没有旧版进程还在跑”后再次同意。

### 无客户端时的终端颜色查询（R50，用户 10-24）

本机颜色只从 `corral terminal-colors --fg '#rrggbb' --bg '#rrggbb'` 设置，存在 `$CORRAL_HOME/.runtime/terminal-colors.json`；不加 start 参数或环境变量。start 起 pen 前读一次，坏文件当没设置、在原有 warnings 中提示，不挡启动；pen.log 记录本次颜色。之后改设置不影响已启动的 agent。

pen 解析到 OSC 10/11 的单色查询时，若此刻没有 writer（没有客户端 attach）且有颜色，就用 16 位 `rgb:rrrr/gggg/bbbb` 回答，保留查询的 BEL 或 ST 结尾；有客户端就只原样转发，客户端不答也不补答。设置形式、连问多个颜色和其他查询都不答：DA1 等回答取决于真实客户端能力，不能替它猜。回答走独立队列，优先于尚未开始的输入块、不受 send 的块间延时影响，但不插进已开始写的块；不算人在打字、不记 recent。

升级快照以默认值兼容新增颜色、待写回答和写入进度，SCHEMA 保持 1；旧快照进新版没有颜色，新版之间保留本次颜色，退回旧版忽略新增字段、不再回答。socket、attach、status、ls、start 的公开格式不变。paddock 后续在启动、主题变化和远端开 agent 前调用新命令，旧版报 usage 就忽略；本任务不改 paddock。方案和理由见 `docs/调研/R50-corral回答终端颜色查询.md`。

## 7. agent 适配器（用户 10-14）

用户 10-14（paddock P5-94「Settings 里一键适配 agent」讨论时，经 paddock/main 转达）：“各个agent是按照这插件的方式接入到ranch的（代码级别的插件类型）。”“先恢复适配器结构，全局配置可以放宽。”任务 `docs/任务/R3-corral恢复适配器结构.md`。

- 结构：`crates/corral/src/agents/`，`mod.rs` 是 `Adapter` 接口和登记表 `ADAPTERS`，每家一个文件（现在 claude、codex、pi、omp、amp、agy），沿用 Python 版 corral `src/corral/agents/` 的做法。每家写明：种类（程序的文件名）、启动时加的钩子参数、停止步骤、读哪些技能位置（R4 起；见下）、原始事件（v2，pi／omp）里的分家规则。共用的代码（pen、cli、skills、events）只查登记表，不写某一家的名字；不认识的程序不加钩子、不能带 `--prompt`、状态为 `unknown`、按默认步骤停。
- 加一家：加 `<种类>.rs`、在 `ADAPTERS` 登记一行。适配器往 agent 状态目录写文件的（如 pi 的 `hook_pi.ts`），文件名还要加进 `state::FILES`：agent 名字检查和清理都靠它，加进去后同名的 agent 名字不再合法（测试会查漏）。新事件名要用到共用状态机（如 codex 的 `Interrupt`）时，改 `events.rs`，它是 v1 事件格式的一部分。
- 技能位置（R4）：按位置登记（`skills.rs` 的 `TARGETS`：`claude` 是 `$CLAUDE_CONFIG_DIR` 或 `~/.claude`，`codex` 是几家共用的 `~/.agents`），各家适配器声明自己读哪些位置（claude 读 `claude`；codex、pi 读 `codex`；omp 两个都读）。R3 时位置挂在 claude、codex 两家上，pi、omp 报没有，不符合事实。`--target codex` 的名字沿用，没改公开用法。R8 加 `gemini`：`~/.gemini/config`，agy 只从这里读用户级技能；在项目里 agy 读 `.agents`，所以 `gemini` 没有项目位置（`--project` 带 `--target gemini` 报 `usage`，`all` 带 `--project` 时跳过它）。agy 读 `gemini`。用户 10-14 选“两份都装”：corral 和 corral-dispatch 两份技能都多装这一处。
- `corral integration status`（R4）由登记表生成，给前端（paddock Settings）列出各家：程序、版本、钩子怎么接（`launch`；amp、agy 是 `global`）、技能装没装；格式见 `docs/CONTRACT.md`。
- 共用、不归某一家的：钩子写事件（`__hook`）、`.runtime/helper`、v1／v2 事件格式和读取、pi／omp 共有的原始事件翻译（`events/raw.rs`）。
- 全局配置：到 R3 为止，钩子只随 corral 启动的那个 agent 生效（启动参数或状态目录里的文件），不写任何全局配置。用户 10-14 同意放宽，条件：经用户确认才装；钩子不在 corral 启动的 agent 里就什么都不做；只动自己那块；原子写；能卸干净。R3 不改代码，留给以后装全局钩子那件。
- 全局安装（R6，先给 amp）：不能在启动时挂钩子的 agent，适配器声明一个 `Global`（配置目录、文件、内容），`corral integration install|uninstall --agent <种类>` 经用户确认后原子写或删这一个文件，别的不动；那里已有不是 corral 写的东西（没有 `CORRAL_INTEGRATION = <n>` 版本号，或者那家配置目录及以下有符号链接；配置根目录本身是链接不算，常见于 dotfiles）就报 `foreign`、不动；用户确认后重新判断一次，变了就什么都不写，新建用硬链接、目标已有文件就失败。装上的文件只在 `CORRAL_EVENTS` 有值且 `CORRAL_KIND` 是它那家时才做事；`CORRAL_KIND`、`CORRAL_CWD` 只给这类 agent 设，现有四家的环境不变（`CORRAL_KIND` 挡住别的 agent 里跑的同种程序）。pen 还给这类 agent 设 `CORRAL_PEN_PID`，插件确认自己那个 agent 的父进程就是这个 pen，挡住 corral 管的 amp 里面直接再跑的 amp（环境全是继承的，R6 审查发现）。amp 装在 `$XDG_CONFIG_HOME/amp/plugins/corral.ts`（默认 `~/.config`），插件直接写 v1 事件，读事件和状态机不改；不挂 `tool.call`（要表态，可能绕过 amp 自己的权限）；只记顶层 thread（查不出是不是顶层时这次不记、下次再查）；amp 打开或切回一个 thread 时重新报会话开始，后台别的 thread 的事件不抢主会话；amp 不支持 `--prompt`。真实 amp 实测后：插件一加载就报会话开始（占位 id），corral 才肯 send 第一句；amp 还在加载时会跳过那一轮的 `agent.start`，插件从 thread 最后一条用户消息或这一轮结束时补记输入；插件接口在等批准时仍报 `running`，所以适配器可以声明「标题说在等用户」（`title_blocked`，amp 是 `◆ Input needed` 开头），状态为 working／idle 时报成 blocked，只对声明了的适配器生效（用户 10-14 选的做法，读屏兜底之前的最小一步）。amp 只能用 R6 及以后的 corral 操作，旧版 corral 启动的 amp 要重开，见 CONTRACT。用户 10-14 定：先 amp，然后读屏兜底，再 agy；桌面版 Amp 可能也加载这个插件，用户接受，由 paddock 在 Settings 里讲清楚。来历：`docs/调研/R5-agy与amp接入、全局安装和读屏兜底.md`、`docs/任务/R6-接入amp.md`。
- 读屏兜底（R7，给 agy 这类钩子报不全的 agent 用）：适配器可以声明读屏规则（`screen_rules`，默认没有；一条规则看屏幕最下面 n 行非空的或整屏，「都要有」「不能有」哪些字；行指屏幕行，长行折成几行就算几行）。只有声明了规则的那家，pen 才用 `vt100` 常驻一份屏幕、喂输出、跟着改大小，并在它的内部状态回复里给出屏幕文字（`screen`，兼容新增）；别家的 pen 不建屏幕、不多花开销。读屏不能拖垮 pen（R7 审查发现 vt100 0.16.2 在缩窄截断宽字符时会 panic，未闭合的 OSC 会无限占内存）：解析器 panic 就丢掉这份屏幕、退回钩子的状态，pen 和 agent 照常；OSC、DCS 等控制字符串（不画字，标题另有 `terminal.rs` 跟踪）在喂给 vt100 之前就丢掉。命令行算状态时（`status`、`wait`、`send` 的空闲检查、提醒都经过这一处），钩子报 working／idle 而屏幕命中规则，就报 `blocked`；别的状态以钩子为准。每次按当前屏幕现算，不锁存：提示框没了就回到钩子的状态。和 R6 的标题规则合在同一处（`agents::waits_on_terminal`）。`corral upgrade` 的快照不带屏幕，新 pen 从输出环（512 KB）按当前大小重放，是近似：期间改过大小或提示早已滚出输出环时会和原屏幕不同，直到 agent 重绘；新版命令行碰到没有 `screen` 的旧 pen 就不读屏。这一件只建机制，没有哪家声明规则；规则只判 `blocked`，agy 的规则和是否加 `state_source` 在接 agy 时按真实画面定（用户 10-14）。
- 接入 agy（R8，Google Antigravity 的命令行版）：agy 不能为一次运行挂钩子，走全局安装。
  - `Global` 扩成可以装一个目录：`path` 加 `files`。
    - 目录里只有 corral 的文件才算 corral 的；写到一半留下的 `.corral-*.tmp` 普通文件不算，卸载时一起删，删不掉目录就给警告。
    - 判断时记下每个文件在不在，写的时候照判断来：判断为没有的只用硬链接新建，期间冒出了文件就失败，不覆盖（R8 审查发现原先按写时有没有来定，会覆盖竞争中出现的别人的文件，amp 也是）。
    - 每个文件各自原子写；按次序写，让 agent 认出插件的 `plugin.json` 最后写，卸的时候它先删，空了再删目录。
    - amp 照旧一个文件。
  - 插件是 `~/.gemini/config/plugins/corral/`，里面只有 `plugin.json` 和 `hooks.json`。
    - 只挂 `SessionStart`、`PreInvocation`、`PostToolUse`、`Stop` 四个只观察的事件。
    - 不挂 `PreToolUse`：它要表态，出错会拦下工具。
  - 每条钩子是一行 shell：`CORRAL_KIND` 是 agy、`$CORRAL_HELPER` 可执行，才 exec `"$CORRAL_HELPER" __hook agy:<事件>`；否则 `echo {}`。agy 要求每个钩子都输出 JSON。
  - `CORRAL_HELPER` 由 pen 给 agy 设（R8 审查发现）：命名空间的 `.runtime/helper` 可用时只在 `corral upgrade` 时切换，部署新版后、升级之前它可能还指着不认识 `agy:` 入口的旧版，新开的 agy 会一直 `starting`。所以共享 helper 正好是启动它的这份 corral 时用 helper（之后随 upgrade 走，和别家一样），否则直接用这份 corral 程序本身（这个 agy 就一直用它，清理旧版本时要算上）。R62 起，`corral start` 在选用程序前若发现共享 helper 已断，先原子换成启动它的这份 corral，并在 `warnings` 里提示。首次创建仍不提示。
  - `__hook <种类>:<事件>` 是全局安装的钩子共用的入口：
    - 查 `CORRAL_EVENTS`、`CORRAL_KIND`，以及钩子的父进程（agy）的父进程是不是 `CORRAL_PEN_PID`；
    - 再交给适配器的 `hook` 翻译成 v1 事件；
    - 记不记都输出 `{}`。
  - 翻译：
    - `SessionStart` → 会话开始。
    - `PreInvocation` 里 `invocationNum` 为 0（一轮的第一次调模型）→ `UserPromptSubmit`，提示词取 transcript 里最后一条用户输入的 `<USER_REQUEST>` 正文；取不到就不写提示词。
    - `PostToolUse` → 工具。
    - `Stop` 按 `terminationReason`：用户取消 → `Interrupt`；出错 → `StopFailure`；别的 → `Stop`，回复取 transcript 里最后一条用户输入之后、最后一段非空的模型文字。
    - `session_id` 用 `conversationId`。
  - 和 amp 一样直接出 v1 事件，状态机不改。任务里原写走 pi／omp 的 v2 原始事件，实现时改成这样，更简单。
  - 真实 agy 摸底（10-14，用户在场，真实 HOME，用临时探针插件，用完删掉）：
    - 钩子继承 agy 的环境；钩子的父进程是 agy，祖父是 pen。
    - 钩子同步执行，会挡住 agy，默认超时 30 秒（corral 设 10 秒）。
    - `SessionStart` 只在第一句话送进去时才触发，所以 agy 必须带 `--prompt`，不带就一直 `starting`。corral 用一个参数 `--prompt-interactive=<首句>` 传进去，首句以 `-` 开头也不会被当成选项。
    - agy 不设终端标题。批准框最下面一行是 `↑/↓ Navigate · tab Amend · ctrl+g edit/expand command`；信任目录、登录对话框是 `Navigate · enter Confirm`。所以读屏规则是：最下面 4 行非空的里同时有 `↑/↓ Navigate` 和 `tab Amend` 两个按键提示（R8 审查：只要两个词的话，回复正文提到它们就会误判）。这是 R7 机制第一次用上。不加 `state_source`（用户 10-14）。
    - HUP 一次就停干净，连同它起的 MCP 子进程。停止步骤：HUP 等 3 秒，再 TERM 等 3 秒。
    - 登录令牌在系统钥匙串里（go-keyring），临时 HOME 隔不开，用户改选在真实 HOME 实测。
    - `agy plugin validate` 认 corral 的插件目录。
  - `integration status` 的 agy 一项多报 `install.enabled`（用户 10-14 同意）：只读 agy 的 `config.json` 里 `plugins.corral.enabled`，不写。
  - 派遣：点名才派，用默认模式、不分档；派出去干活带 `--dangerously-skip-permissions`（用户 10-14）。
  - 钩子的开销（R8 审查）：环境不全（`CORRAL_EVENTS`、`CORRAL_KIND`、`CORRAL_PEN_PID`、`CORRAL_INSTANCE`、`CORRAL_CWD` 缺一个）时什么都不读；钩子输入最多读 16 MiB；transcript 逐行读，只解析用户输入和模型文字这两种行，只留这一轮要的。128 MiB 的 transcript 一次钩子约 30 ms、峰值内存约 3 MB（原先整份解析，审查测到约 346 MiB）。
  - 已知限制：
    - agy 1.6.4（R78、R79）：按 Esc 打断可能没有结束钩子，查状态时靠输入框上方的打断提示识别（见下），没看到仍报 `working`。只在思考时打断可能连会话记录也没有。`/clear` 后发下一句才报新会话，`/fork` 换了文件却不报 `SessionStart`，状态和聊天仍跟着旧会话。
    - 干活时 Enter 排队，Option+M 能插话，读到才记入会话，且没有输入钩子可确认。保留 `supports.steer:false`。
    - agy 有子 agent（`invoke_subagent`、浏览器子 agent），它们的会话会不会触发 `SessionStart` 钩子没有核实。如果会，子会话会被当成主会话（和 Claude Code 的 `/clear` 一样，最近一次会话开始成为主会话），之后主会话的事件不再算，状态可能偏。没有改成「只认第一个会话」，因为 agy 有 `/clear`（在同一进程里开新对话），那样会跟丢。遇到再按真实情况改。
    - 钩子的 shell 里 `exec` 失败（helper 可执行但跑不起来）时不会再走 `echo {}`，agy 拿不到 JSON。helper 是 corral 自己的程序或指向它的链接（原子替换），正常不会出现；为它改掉 `exec` 会多一层 shell，要连父进程检查一起改，这次不做。
  - 来历：`docs/任务/R8-接入agy.md`。
- agy 派活修整（R13，agy 1.4.0，用户 10-17）：
  - 抢跑：一次真实派活里 agy 登录慢（11 秒，平时 5–6 秒），`--prompt-interactive` 的首句没等登录就送出，那一轮没挂上钩子和技能，`SessionStart` 丢了；钩子 6 分钟后才恢复，事件全积在 `pending`，状态一直 `starting`。10 次实测没复现，首句的送法不改。
  - 状态兜底：适配器可以声明「认领会话」（`adopts_session`，只有 agy）。命令行读事件时，还没有主会话、`pending` 里有带 transcript、目录相同的会话，就把最早那条事件的会话当主会话，按时间补算它积压的事件（不先置为 idle）。之后照旧：再来的 `SessionStart` 仍按原规则换主会话。认领发生在读事件时，所以已经积压了事件的 agy，换上新版命令行就能恢复。别家不变。
    - 带首句启动的 agent，「首句还没处理就算 `starting`」的保护（`status`）对认领会话的适配器只在最后一个事件是 `SessionStart` 时生效：首句的钩子可能和会话开始一起丢了，之后来了工具、结束等事件，说明这一轮已经在走（R13 审查发现）。
  - 信任目录：agy 只信任列表里的目录本身，不认上级目录；派活每件活一个新 worktree，每次都要人点「信任」。Claude Code 往上找上级目录，Codex 归到所属主仓库，都不弹。适配器可以声明信任列表（`Trust`：配置文件、里面的字符串数组字段；agy 是 `<HOME>/.gemini/antigravity-cli/settings.json` 的 `trustedWorkspaces`），pen 替它补上「上级目录信任过就算信任」：
    - HOME 用 agent 拿到的那个（`--env HOME=` 也算）。记录和锁放在 `<HOME>/.corral/.runtime/trust.json`、`trust.lock`，跟着配置文件走，不跟 `CORRAL_HOME`：几份 `CORRAL_HOME` 共用一份 agy 配置时也共用一份记录（R13 审查发现）。
    - pen 启动 agent 之前：工作目录（规范化后）不在列表里、某个上级目录在列表里，就加进去；上级目录都不在列表里就不加，照旧弹框。记录先写成「待确认」，列表改好后再确认，没加就删掉这条记录。中途断了留下的「待确认」记录，之后清掉时只删记录、不动列表：corral 不删拿不准是不是自己加的条目，代价是最多留下一行没人认的路径（R13 复核发现：原先断在中间，会把用户本来就信任的目录当成自己加的删掉）。记录里有配置文件、字段、路径、`CORRAL_HOME`、agent 名字、实例、pen 的进程号。agent 起不来时立刻删掉。
    - 已经有 corral 别的活着的实例为同一路径记过：只加一条记录，共用；都退出了才从列表删。
    - agent 退出后（pen 的主循环结束）：列表先删、记录后删；列表删失败，或文件还在却读不了、变成了符号链接、结构认不出，记录都留着，下次再清（R13 复核发现：原先当成删完了，那条就永远没人清）。文件不在了算删完。只删一份同名条目。
    - 兜底：每次加之前，清掉 agent 已经不在、或目录已不存在的记录。判断 agent 在不在：它状态目录的 `meta.json` 实例对得上、`agent_pid` 还在；`meta.json` 还没写（pen 正在启动）时看 pen 的进程号还在不在（R13 审查发现：原先把正在启动的当成残留清掉了）。进程号被复用时，残留会多留一阵，到目录删掉为止。
    - 不写的情况：文件不存在、是符号链接（dotfiles 常见，替换会断开链接）、不是 JSON 对象、字段存在却不是字符串数组。
    - 写法：同目录临时文件写好、保留原权限；改名前再看一次，还得是同一个普通文件（设备号、inode 不变，没换成符号链接）、内容和最初读到的一样，否则整个重来（最多 5 次）（R13 复核发现：只比内容时，被换成同内容的符号链接会被覆盖）。agy 和用户编辑器不认 corral 的锁，这一步只能把丢别人改动的窗口缩到「再看」和「改名」之间；用户 10-17 接受这个窗口。对象键会按字母重排（agy 自己写回时用它的顺序），值不变。
    - 等锁最多 5 秒，等不到就放弃这次（agy 照旧弹框）。出错只记进 pen.log，不影响启动。
    - 已知限制（用户 10-17 接受）：corral 记着的目录，在这条记录删掉之前用户自己取消再重新信任，agent 正常退出或之后清残留时照样会删掉它（列表只存路径，分不出是谁加的；R13 复核发现不只是 pen 被强杀时）；后果是那个目录下次再弹一次信任框。
    - 用户 10-17 同意 corral 为它开的 agy 改写 agy 的信任列表；用户自己开的 agy 不受影响。
  - corral 技能里开 agy 改成 `-- agy --dangerously-skip-permissions`，和派活技能一致；Claude Code 不改（用户 10-17）。
  - 来历：`docs/任务/R13-agy启动抢跑与免确认.md`。
- 被人打断的一轮（R22，用户 10-19）：人在被委派 agent 的窗口里按 Esc，原先和正常结束一样置为 `idle`，提醒照送、`reply` 给上一轮的回复，主控误以为做完。现在共用状态机记下 `interrupted`（状态仍是 `idle`，不加状态值，paddock 不用动；新输入清掉；pi 关扩展对话框的空闲恢复不清）；`wait` 返回 `interrupted`，`reply` 报 `no_reply` 带 `interrupted: true`，`send --after` 只在「idle 且被打断」时跳过、`blocked` 照送、超时照送。只认明确事件，不按输出、静默时间或读屏猜：Codex、amp（连按两次 Esc）、pi（采集器补记 `agent_settled.aborted`）已真人实测；omp 当时没找到标记（R25 补上）、agy 和 Claude Code（R24 补上）没有打断事件，保留限制（用户在开发 agent 窗口里同意）。内部 cursor 缓存 4 → 5，新旧版本交替读时各自重放。来历：`docs/任务/R22-人打断被委派的agent后主控误以为做完.md`。
- Claude Code 被人打断（R24，用户 10-19：“这么长时间肯定不行啊”）：Claude Code 被 Esc 打断时不触发任何钩子，只在自己的对话记录里写 `[Request interrupted by user]` 或 `[Request interrupted by user for tool use]`。钩子记下 `transcript_path`；算状态时，这一轮还没收到明确结束事件（内部 `turn_open`），或已认出的打断被晚到的工具钩子拉回 `working`，才读对话记录末尾最多 64 KiB，只认本主会话、非侧链、时间严格晚于最近一次输入的那条标记，认出来按 `Interrupt` 处理。对话记录是持久证据：缓存被别的 reader 冲掉或新旧版本交替重建，也能重新认出同一轮；正常 Stop/StopFailure、会话结束关上这一轮，不会被旧标记改判。非阻塞打开、对打开的 FD 查普通文件。生效要该命名空间的 `.runtime/helper` 指向新版（`corral upgrade` 才切），单纯重开 Claude Code 不够。来历：`docs/任务/R24-ClaudeCode被打断后马上认出来.md`。
- Claude Code 框上打断和题目（R43，用户 10-22）：R24 的读取门槛扩到 `blocked`，包括权限框、AskUserQuestion、ExitPlanMode 被 Esc，以及批准后仍残留 blocked 的运行中打断；仍只认同一轮的明确对话标记，框开着不猜。仅 AskUserQuestion 的 PermissionRequest 钩子保留题目白名单，`status.questions` 只在该提问框 blocked 时给出题干、选项说明和多选标志，序列化总量最多 16 KiB，截断显式标记；不记其他工具参数。事件保持 v1，cursor 升版后新旧 reader 各自重放；旧钩子没有题目时留空。公开字段是兼容新增，paddock 可以不接，打断状态修正无需适配。来历：`docs/任务/R43-corral认出框上被Esc和记下提问题目.md`。
- omp 被人打断（R25，用户 10-19）：omp 在生成回复或调用工具时按 Esc 会中止整轮，最后一条 assistant 消息带 `stopReason: "aborted"`、`errorMessage: "Interrupted by user"` 和 `errorId` 的 UserInterrupt 位（67108864）。reader 在最终 `agent_end`（不是 `willContinue`）的最后一条 assistant 三个标记齐全时按 `Interrupt` 处理，其余中止、出错、重试照旧；跑命令时 Esc 只停命令、模型接着正常结束的不算打断。采集器早已原样记下 `messages`，只改 reader，omp 不用重开，helper 不用切。内部 cursor 缓存 7 → 8。来历：`docs/任务/R25-omp被打断后主控认得出.md`。
- agy 被人打断（R26 摸底，用户 10-19）：agy 1.4.2 的钩子说明写着用户取消时 `Stop` 带 `USER_CANCELED`（corral 早已转成 `Interrupt`），但写字时、命令在跑时按 Esc 实测都不发 `Stop`，对话记录没有取消标记，只有 agy 自己的诊断日志记一句 `Cancelling conversation <会话号>`。日志不是约定格式、会轮转，没接。来历：`docs/调研/R26-agy被打断时报什么.md`。
- agy 的读屏例外（R79，用户 12-27 同意）：只有 agy 可以用 R7 已有的屏幕认打断。适配器从下往上找最下面的输入框（横线下紧跟 `>` 或 `> 草稿`，下方还有横线），只认紧贴上沿的 `⎿  Interrupted · What should Antigravity CLI do instead?`，50 列时允许 `instead?` 单独折到下一行。无屏幕、改字、折得更窄或只有历史和正文里有这句话，照钩子报 `working`。没人查状态时要等下一次查，那时提示还在才能认出。
  - pen 先给屏幕，命令行再读事件。只在 `turn_open` 且本轮 `UserPromptSubmit` 严格早于这份屏幕的 `last_output` 时采信，防止用旧屏幕打断新输入。打断时间记这份屏幕的 `last_output`，可能晚于按键，不按静默时长猜。
  - 命中就按 `Interrupt` 更新状态和历史，沿用 `cursor` 记到下一轮。菜单盖住提示也保留，忽略打断后迟到的 `PostToolUse`。只有启用这条规则的适配器在读写游标时用已有的事件文件加锁，避免并发查询用旧状态冲掉这次识别。钩子、pen 协议和 paddock 不用改。
- API 出错停下（R63）：沿用 `StopFailure` 和 `idle`，在这一轮的状态里另记 `failure`，新输入或换主会话清掉。这样原来的等待和提醒照常结束，调用方也能区分出错和正常完成，避免把上一轮的回复当成这一轮的结果。Codex 出错时没有结束钩子，沿用 R24 的有界读取，从本会话最新的 `task_complete` 补认。pi 和 omp 等整轮结束才看最后一条 assistant 消息，避免重试中提前报错。新增的错误说明在落盘前统一去掉疑似密钥和网址查询串、只留首行最多 200 字，历史只记事件名。各家依据和部署边界见 CONTRACT。
- 接入 Kimi Code（R48，用户 10-24）：
  - 用户 10-24：「我觉得要做到现在已经接入的agent的所有功能（但是可以分阶段做…）」；「继续使用我现在的账号」，接受 Kimi 自己刷新配置和令牌；用户自己改默认模型，corral 不管。
  - 分阶段：0 补测（R48b，已做）→ 1 基本接入（R48c：适配器、钩子安装、状态、回复、首句、停止）→ 2 派活（分工表、提问题目给 pony）→ 3 sandbox → 4 Slack 按钮（可选）。每阶段单独派、单独验收。
  - 钩子装法（用户 10-24 同意）：Kimi 不能为一次运行挂钩子；它的钩子只能写在自己的 `~/.kimi-code/config.toml`（`$KIMI_CODE_HOME/config.toml`）的 `[[hooks]]` 里，或者做成插件、登记进共用的 `plugins/installed.json`，两处都是和用户共用的文件。照 herdr（0.9.5 已接 Kimi，同样做法）在 `config.toml` 里放一段 corral 自己的、首尾有注释标记的块，块外一个字节都不动。这放宽了 R6「只动自己那块」：原来「自己那块」只指整个文件或目录，现在也可以是共用文件里有标记的一段。条件照 R6 并加严：经用户确认才装；块里的钩子不在 corral 启动的 Kimi 里就什么都不做、不输出；装、卸只动这一段；写之前重读、比对，原子写；标记缺一半、重复、块里内容不是 corral 写的，都算 `foreign`，不动；能卸干净。herdr 的块和 corral 的块并存，各认各的环境变量。
  - 补测的事实（`docs/调研/R48b-Kimi-Code补测.md`）：钩子的父进程是 Kimi、祖父是 pen；Kimi 收到第一句话才建会话；子 agent 的 `Stop` 和主会话的 `Stop` 分不出来，`Stop` 也早于这一轮真正结束，完成要以主会话的 `agents/main/wire.jsonl` 为准，回复也从那里取；TERM、HUP 只停得掉 Kimi 自己，它跑的命令在另一个进程组里，会留下来。
  - 阶段 1 实现（R48c）：`Global` 增加共享文件标记块，`integration status` 的 `install.format` 为 `marked-block`；原有文件、目录安装不变。只认与随程序内容完全相同的块，修改过的块不覆盖；写前核对整个文件内容、设备号和 inode，保留权限，同目录原子替换。新文件只新建、不覆盖。块包括前置换行；卸载只在块位于文件开头、块前一字节是换行、或块位于文件末尾时一并删除该换行，否则保留它分隔块外内容。和 R13 一样，不合作的编辑器仍可在最后核对与原子改名之间写入。
  - Kimi 编辑器就绪由当前屏幕识别；无会话也可 `send`。`--prompt` 等编辑器就绪后走 PTY 的粘贴与提交，不传给 Kimi 的单次执行参数。全局钩子只观察、空输出；主 wire 确认主轮工具、交互、完成和打断，`Stop` 钩子本身不结束主轮。回复只取本轮最后一个有文字的 step，同一 step 的文字片段按顺序连接，排除思考和工具内容。技能沿用 `codex`（`~/.agents`）位置，不改默认模型。
  - 主 wire 的设备号、inode、已读位置和本轮累积结果保存在 cursor 中；查询只读新增完整行，半行等下一次。路径或文件身份变化、文件变短、`turn_started` 变化时从头重读，不增加常驻监视器。
  - 阶段 2（R48d）：点名派活见 §9。主 wire 的 `interaction.request(kind=question)` 含完整题目，只在主轮交互打开时沿用 R43 的 `status.questions` 和 16 KiB 截断；不从不能区分主/子的 `PreToolUse` 钩子直接置题目。回答、框上取消、整轮打断后清除。Kimi wire 缓存新增版本，旧缓存重放主 wire；原事件和其他家的 cursor 不变。R48d 的 pony 当时只展示题目；R48g2 已接入回答、按钮与 Kimi 专用核对，见 §10。
  - 阶段 4（R48g2）：主 wire 只认本实例启动后出现的请求，按交互 id 跨轮保留未解决的提问和批准，工具结果及轮结束不清后台提问；后台标记按同一 toolCallId 的 AskUserQuestion 参数读取。公开状态反映主会话最早未解决的框，另给 `interaction:{kind,count,running}`：本实例主、子 agent 的未解决框总数和主轮是否仍在运行，供 pony 核对只有一个框、后台提问已空闲；缺字段时不猜。同类和不同类均先来先显示；子 wire 只计数、不提供主状态或内容，有子框或多框不远程按键。`command` 取 Bash 批准的 display.command 原文，`action` 只显示批准说明，`resolved` 记录最近一次框的答案／决定；新框保留上一结果，新的主框结果覆盖、新用户输入清除。只改读取方，wire cursor 升到 3，按实例启动时间重放，不改钩子或共用 helper。以上均为兼容新增，paddock 不用动。
  - 停止专用于 Kimi：首个 TERM 前记录实际子孙及进程出生标识，后续信号前重新核对，跟踪存活子孙继续派生的进程；即使 Kimi 先退出，pen 仍等子树退出或到时 KILL。最后一步 KILL 后最多再等子树 5 秒，残留 PID 写进 `pen.log` 和 `exit.json` 的 `remaining_pids` 后退出；R48e 起，`corral stop` 的 JSON 也带上同一实例的非空 `remaining_pids` 数组，仍为 `ok:true`、命令退出码不变，没有残留则输出逐字不变。`stopped_by` 为 `null` 表示这次没取到退出记录，不能据此把缺少 `remaining_pids` 当成没有残留；有残留时停止约需 8 秒（TERM 后 3 秒 KILL，再最多等 5 秒），调用方的 `--timeout` 要留够。Kimi 本身仍未退出时 `exit_code` 保持未知，清理也不再阻塞等待它。别家停止步骤和输出不变，不按进程名字找目标。对 paddock：兼容新增可选字段，现有调用不用改。
  - 来历：`docs/调研/R48-接入Kimi-Code.md`、`docs/调研/R48b-Kimi-Code补测.md`、`docs/任务/R48c-Kimi-Code基本接入.md`。
- 接入 canter（R56，用户 11-03；方案 `docs/调研/R56a-接入canter方案.md`，需求和用户原话 `docs/任务/R56-接入canter.md`）：
  - canter 是用户自己写的 coding agent，一台机器一个常驻服务端，终端界面是客户端。用户定：状态来自订阅 canter 公开的快照和事件流，不靠钩子；订阅和翻译放在 canter 自己的适配器文件里，公共代码只加一个通用挂点。canter 不反向依赖 corral，corral 只用 canter 公开的接口（`--help`、canter DESIGN P2-83、P2-281 节、协议 README）。状态目录只读 `server.json` 和 R80 查询时由 `transcriptPath` 指定的主会话记录。
  - 通用挂点：`Adapter` 加可选的 `watcher()`，声明这一家带一个盯状态的线程；pen 在 `run()` 开头起线程，换 pen 前、退出前收回。线程把翻译出的 v1 事件追加到 agent 的 `events` 文件（写法同钩子），状态机、回复、送话确认、`wait` 都走现有路径。别家不起线程，行为不变。
  - 开：corral 在 canter 的参数前加 `--session-file <agent 目录>/canter-session.json --close-on-exit`，首句照默认放 `--` 后。线程读会话文件跟着会话换订阅，从 `<stateDir>/server.json` 找服务端，`GET /v1/info` 核对 `protocolVersion` 和 `features.managedClients`，订阅一律 `observe=true`（不算 canter 的客户端）。还没有会话文件（刚启动或卡在信任框）报 `starting`。corral 不替用户记 canter 的目录信任（用户 11-03 选「不记，卡住时我去点」）。
  - 状态：空闲只看 `session.status`（一轮结束不等于空闲：目标续跑、后台叫醒会再开一轮）；回到 idle 时按最后一轮的结果写 `Stop`／`Interrupt`／`StopFailure`；`request.opened` 写 `PermissionRequest`，带 `command`、`questions`；子 agent 的框也算 blocked。`status` 另报 `interaction:{kind,count,running}`（同 Kimi）。`events.rs`、`cli.rs` 里只认 `AskUserQuestion`／`Bash`／`claude` 的门槛放宽成「带了字段就留」，别家结果不变。线程断开超过 20 秒或旧 pen 报 `unknown`。
  - 送话确认（R59）：`turn.started` 没有文字时照常记空输入，立即报 working 和开轮时间；钩子放行后只取本轮第一个 `item.completed` 的 `userMessage` 正文，沿用开轮时间补记一次输入，后续插话不顶替原话。后台叫醒和钩子拦下的轮只留空输入，不能确认送达。
  - 停：只靠 `--close-on-exit`（HUP 3 秒、TERM 3 秒、KILL），不调 `DELETE`；agent 退出后线程最多再等 12 秒确认跟过的会话都 `closed`，没确认的写进 `exit.json` 和 `corral stop` 输出的 `remaining_sessions`，仍 `ok:true`（用户 11-03 选「算成功并列出没关的会话」，同 Kimi 的 `remaining_pids`）。pen 另设 agent 退出后 15 秒的上限，防止异常线程拖住退出，超时列出跟过的会话。收尾期间不重起线程，是否已收回只认 JoinHandle。不跟踪子孙：终端起的服务端是全用户共用的。
  - 升级：换 pen 前收回线程（fork 时只能有一个线程），游标存进 pen 快照的新字段（SCHEMA 不变），新 pen 用 `after=游标` 续订，不丢、不重报；目标程序跟不了 canter 就拒绝升级。canter 服务端自己换版本（`closeReason: serverShutdown` 或断流）不算停止，重读 `server.json` 重连续订。
  - 不支持：暂停、继续、显式或继承的 `--sandbox` 对 canter 报新错误码 `unsupported_kind`（退出码 1），和「旧 pen 要升级」的 `unsupported`（退出码 9）分开；CLI 和 pen 两头都拦。例外是旧版 corral 已暂停的 canter：pen 报 `paused:true` 时两端都允许 resume。`status`、`ls`、`integration status` 的 canter 项带 `unsupported:["pause","sandbox"]`。canter 自带沙箱按 canter 配置开关，带 `--yolo` 打开的会话不套（canter P2-198），JSON 里不报，只在技能和 CONTRACT 里和 fence 分开写一句。
  - `integration status`：canter 一行 `hooks:"launch"`、技能位置 `codex`，不加状态来源字段（用户 11-03 选「不加字段，显示 Built in」，沿用 10-14 不加 `state_source`）。
  - pony：canter 的框开着时每 2 秒重画，「两次画面一样才按」过不了，改用 Kimi 那套按 `interaction` 的结构化核对，拒绝、打断都只按一次 Esc；标题去掉状态符号后是 `canter · <目录>` 的不当摘要显示。
  - 派活：分工表加 `canter` 一家和同名格子，`canter --yolo`，只在点名时派；不分档、不选模型。
  - 实现：R56b corral 本体、R56c pony 和派活表、技能，见方案第 14 节。
  - 回答请求（R58）：`interaction.request` 兼容新增主会话最前面的请求编号、种类和批准内容；存在子 agent 请求时不给该字段。`corral answer NAME --instance INSTANCE --request ID` 配合 `--option LABEL`、`--text TEXT`、`--allow-once` 或 `--approve-plan`，只走适配器可选的 `answer_api`。pen 核对实例、暂停、最近人工输入和最前面的请求，适配器核对公开会话文件与主会话，再向公开 requests 接口发送 `clientName:corral`。请求在有界线程执行，升级等待线程收回；不按键、不自动重发。成功、alreadyResolved、明确拒绝和结果不明分别返回，详见 CONTRACT。

### 送达确认（R72、R75、R76、R78、R80，用户 12-27）

Claude Code 把每个制表符换成四个空格，还会给整段粘贴加标签和换行。适配器给出比对用的正文。普通发送和 `--after` 按展开制表符后的文字给 pen 记摘要，终端仍写原文。确认时保留原有的输入摘要匹配，再用最新输入去掉粘贴包装后的正文区分整段送达和混入草稿。读会话也用同一套去包装规则。

`status` 只按整段摘要认发送来源，Claude Code 的发送记录还须晚于上一条输入，以免下一轮重复的文字沿用旧来源。事件和游标保留原始记录，普通发送和新建的 `--after` 不用换共用 helper 或重开 agent。`--steer` 的发送摘要由 pen 算，旧 pen 仍按原文算，带制表符的插话可能标成 `agent`。paddock 不用动。

- pi 的输入框也把每个制表符换成四个空格，但不给长话包标签。适配器沿用同一套摘要和来源比对，终端仍写原文。
- canter 同 pi 展开制表符。R59 的空输入和随后补记的正文共用开轮时间，认发送来源时跳过同一时刻的占位输入。普通发送和 `--after` 的首词以 `!` 开头，或以 `/` 开头且不再含 `/` 时，沿用 pi 的两秒确认办法。路径仍需回执。未识别或没输完的斜杠命令可能留在输入框，corral 分不出是否执行。插话仍走原接口。
- agy 和 pi 一样展开制表符。只有首个非空白字符是 `/` 时才允许没有回执，确认时限和普通发送、`--after` 的处理同 pi。`!` 开头仍是普通话。
- pi 可能直接执行首个非空白字符为 `!` 或 `/` 的命令，不报输入事件。适配器声明这类正文，普通发送和 `--after` 写出后仍先等匹配的输入，路径等有回执的话照常确认。最多等 2 秒，`--timeout` 更短就按它。没等到只报已送出、无法确认，不重发。普通话缺回执仍报 `not_delivered`。
- omp 保留制表符。命令会报 `input`，但可能没有 `before_agent_start`，所以普通发送和 `--after` 沿用 pi 的确认办法。除 `!`、`/` 外，去掉开头空白后，单个或两个 `$` 后紧跟空格、制表符、换行或到此结束，也按命令处理。事件翻译和插话不变。

### 读主会话（R71、R73、R74、R76、R77、R78、R80、R83，用户 12-28）

paddock 的聊天视图和终端用同一个 agent。只在调用 `corral transcript` 时读事件快照指向的主会话文件，不复制会话、不建索引、不写日志。沿用 `Adapter`，可选的 `transcript` 提供读取函数，缺省不支持。各家识别自己的记录、工具、结果和退回，公用层负责编号、输出、截断、游标、翻页、重置和错误。具体约定见 CONTRACT。

从文件末尾分块往前读，先遇到结果再遇到调用，配对后才把一条交给公用层。编号用会话内的记录位置和块序号，结果更新仍用原编号。游标绑定实例、会话、文件和已读末尾的校验值，不装正文。接着读时只需回查有变化的旧项，往前翻或取细节也要核对后面有没有退回。快照没有路径时，适配器可以按主会话编号找文件。各家自己判断当前分支，Claude Code 的并行工具会共用父节点，不能只保留从末条记录沿父指针走到的行。

列表另给查询时的 `model` 和 `effort`（R83），保留原值，缺哪个给哪个 `null`。沿用已有会话路径，只从文件取这两项，不查启动标签，也不用换 pen 或钩子。初次逆读时，即使条目已满也继续找设置。两个游标都带上已读位置的设置并一起校验，轮询和翻页只从新增记录更新，重置时丢弃缓存。条目分批取时仍看最新设置，`--item` 不查设置。

- Claude Code 取主线最近一条有模型的 assistant 的 `message.model` 和同行 `effort`，排除 `<synthetic>` 和 `isApiErrorMessage`。换模型要等下次回复。Codex 取最近一轮 `turn_context.payload` 的 `model`、`effort`，新文件里还没有就沿保留的旧文件前缀找。
- pi、omp 沿当前分支分别找最近的 `model_change`（pi 读 `modelId`，omp 读 `model`）和 `thinking_level_change.thinkingLevel`。omp 没有切换记录时用最近回复的 `provider/model`，游标要区分这两种来源。
- agy 取未退掉的最后一个有 `model` 的 `PLANNER_RESPONSE`，强度在名字里，`effort` 固定为 `null`。canter 建会话和改设置时写 `session.updated`，取最后一条的 `settings.model` 和 `settings.reasoningEffort`，回退对话不影响。

| 来源 | 记录和编号 | 工具、思考与事件 | 退回和限制 |
| --- | --- | --- | --- |
| Claude Code（R71 已接入） | JSONL 中的用户、插话、命令和回复块，同一回复可分多行 | 按 `tool_use_id` 配对，思考只取时长，认压缩、打断和最终错误 | 新提问的父节点可指回旧位置，压缩用 `logicalParentUuid` 接回去。写完一块才看得见 |
| Codex（R73 已接入） | 只从 `event_msg` 的 `item_completed` 取用户和助手的话。调用一开始就占一个编号，第一条完成记录沿用，后续条目和同次改的其他文件各有编号 | `response_item` 的调用和返回按 `call_id` 配对，完成条目按开始时间落在哪次调用里配对。思考只取时长，认压缩、打断和最终错误 | 退回后下一次提问换文件，触发重置。沿首行 `session_meta.history_base` 的 `thread_id` 找旧文件，只读到 `end_byte_offset`，可以连退多次。找不到或已压缩就到头 |
| pi（R74 已接入） | 在 `~/.pi/agent/sessions` 各工作目录下按会话编号找 JSONL。取用户消息、助手块和用户命令 | 按 `toolCallId` 配对，只取 `durationMs`。认压缩、打断和重试后的最终错误 | 从末条沿 `parentId` 回到根，并行结果也逐条相连。`/tree` 写入分支摘要或下一条记录后才能看出退回。`/fork` 换文件，保留的对话已在新文件里 |
| omp（R76 已接入） | 在 `~/.omp/agent/sessions` 按编号找 JSONL，读消息、插话、`!`、`$` 和技能命令 | 按 `toolCallId` 配对，结果的 `message.timestamp` 减 `tool_execution_start` 的 `startedAt`。开始记录可能紧挨着写在调用之前。`edit` 按每个文件带行号的 `diff` 数改动 | 末条有 `activeLeafId` 就从它指定的位置沿 `parentId` 回溯，跳过后台记录。整份重写用 `rename` 替换文件，inode 变化触发重置。游标只校验已读末尾 4096 字节，短会话原地改标题可能多重置一次 |
| agy（R78 已接入） | 按主会话编号直接找 `transcript_full.jsonl`，钩子读的 `transcript.jsonl` 会截短正文。按模型一步里的思考、文字、调用次序编号 | 第 s 步的第 k 个调用（从 0 数）配第 s+k+1 步的 `GENERIC`。后台结果由 `SYSTEM_MESSAGE` 的会话编号和 `task-N` 追到第 N 步的运行记录，按原调用编号更新 | 逆序只保留比已见最小步号更小的记录，先排除退掉的行再配结果。即使这一页已满，也要检查新增记录和游标前一条的步号是否回退 |
| canter（R80 已接入） | 核对 `canter-session.json` 的 `sessionId` 后读 `transcriptPath`。按轮逆读，跳过增量，到轮首才知道审查标题和第一次开始的位置 | 按 `item.id` 配对，第一次开始定编号，最后一次开始计时，完成行定结果。后台更新跨轮追到原命令。思考只用 `durationMs` | 撤回跳过该轮，回退对话跳到 `beforeTurnId`，遇到上次回退的 `record.id` 还要应用那次回退。新撤回、回退对话触发重置 |

agy 的 `edit_file` 按结果报告的增删数算，片段取调用参数。`write_file` 的结果无法区分新建和覆盖，只给写入内容。Codex 的 `FileChange` 只在成功时给行数和片段，避免 paddock 把失败的计划改动当作部分成功。

omp 的新版 `edit`（R77）把编辑指令放在参数 `input` 里，没有单独的 `path`。单文件读结果的 `details`，多文件按 `details.perFileResults` 顺序逐项读路径、失败标记和差异。整次调用失败时有些文件仍可能改成，不能用总状态或合并的差异代替各项。第一项沿用调用编号，其余项在块序号后追加文件序号，游标也按这个顺序翻页，避免和同一消息里的其他块撞号。旧写法仍取参数的 `path`。

### 干活时显式插话（R57b，用户 11-09）

- 新增 `corral send NAME TEXT --steer`；不加参数的 send 和 `send --after` 完全沿用旧路径。`--steer` 与 `--after` 互斥，避免自动提醒变成当前任务的修正。idle 照常送；working 由适配器声明提交方式，Claude Code、Codex、omp 用 Enter 并以输入事件确认；canter 从 R57e 起走公开 input 接口。pi 的追加 input 尚未成为可确认的归一化输入，Kimi 的 Ctrl+S 没有可靠输入回执，暂不开；amp、agy 也不开。
- canter 的 working 插话（R57e，用户 11-11 选公开接口）：pen 先做原有状态、暂停、真人输入和 upgrade 检查，再交给适配器的有界请求线程；会话从 corral 交给 canter 的 `canter-session.json` 读取并核对主会话，socket 从 `<stateDir>/server.json` 发现，`POST /v1/sessions/{会话}/input` 送 `input:[{type:"text",text:正文}],mode:"steer",clientName:"corral"`。只读 R56 允许的两个公开文件，不碰输入框、不合并或清除草稿，不依赖 bracketed paste，也不等终端提交空隙；普通正文限制仍保留。这样能用 canter 自己的插话机制，避免终端按键落到别的框。idle 仍走原路径。
  - HTTP 成功回执带 `turnId` 表示目标是当前轮；缺省或为空表示 canter 转成下一轮排队，两者都成功、`confirmed:true`，新字段 `queued_for_next_turn` 分别为 false／true。只确认 canter 接收，不声称模型已消费，不等 `input.removed`，不合成输入事件、不改轮次语义。
  - 请求线程沿用已有 Unix socket 连接和 HTTP 解析，连接最多等 500 ms，发送与收回执共用 2 秒截止；pen 主循环只收已完成线程的结果，继续服务 status、终端和停止。线程收回前拒绝 upgrade，避免 fork 时残留线程；不持久化待发请求，不自动重发。
  - 没有公开会话文件时仍报 `unsupported_steer`（9）；文件存在但读不了／连接／首次写入失败，或收到 canter 明确的 4xx 错误回执，报 `steer_failed`（7）、`written:false,submitted:false,confirmed:false`，等空闲可重送。开始写请求后断开、超时、5xx 或回执损坏，报 `not_delivered`（3）、`written:null,submitted:null,confirmed:false`，不能断定没收到，禁止重送；recent_sends 保留拒绝／结果未知的证据。
  - 旧 pen 管着的 canter 仍报 9，不回退按键；新 CLI 在 `op:steer` 带 `api_receipt:true`，新 pen 对不认识 API 回执的旧 CLI 也在发送前报 `unsupported_steer`（9），避免已接收却被旧 CLI 报成输入确认超时。新旧 CLI／pen 的普通 send、共享状态格式均不变，`capabilities.steer:1` 沿用。对 paddock 是兼容新增，现有插话入口不用动；需要展示排到下一轮时可在自己的任务读取新字段。
- 暂停仍报 paused（10），blocked／starting 等仍报 not_idle（7）；working 的未支持适配器报 unsupported_steer（9），提示等 idle 后普通 send。最近 30 秒真人输入仍报 human_active（8），force 只跳过这一道。旧 pen 没有 `capabilities.steer:1` 时报 unsupported（9）；协议用独立 `op:steer`，即使能力查询后换成旧 pen 也只会 bad_op，不会退回 send／keys。旧 CLI 对新参数报 usage，新 pen 的旧 send 行为不变。
- pen 沿用同一个状态计算，在写正文前和提交键实际写出前复查实例、暂停、真人输入，以及状态／状态开始时间／轮次／最近事件／主会话证据。正文前证据变化立即拒绝，状态仍可输入时用 state_changed（7），不可输入时仍用 not_idle（7）；7 只表示本次未写入，等空闲可重送。正文已写入后放弃提交用 draft_not_submitted（3），附 request_id、written:true、submitted:false、confirmed:false 和 reason；3 表示已写入，不能重送。最近发送记录保留 draft 状态供 status 查询。不清草稿、不补键、不自动重发；草稿会被下一次 send 合并提交，必须先让人接入核对或清掉。guard 只在本次 pen 内有效，有待写插话时拒绝 upgrade，有 upgrade 进行时拒绝插话，避免退回旧 pen 丢掉提交保护；快照格式不变。
- 用户 11-09 采纳交叉审查后选择「等空隙再提交」：提交前证据变化、起初和当前都是 working 且适配器、暂停及真人输入检查都通过时，在现有事件循环中每 50 ms 复查，等待连续 300 ms 未观察到新事件的空隙；以新证据为基准再查通过才按提交键。从第一次发现变化开始，最多额外等待 3 秒（单调时钟计时，不随后续事件续期）；到期留下草稿，reason 为 state_changed。变成 idle 时不续等，reason 同为 state_changed；原本 idle 的请求也不借机转成 working 插话，因为它的正文没有经过 working 的限制。blocked／starting 等不可输入、暂停、真人输入或检查失败都立即放弃，保留各自 reason。等待不阻塞 pen 主循环，不放宽任何证据字段，也不重写正文。
- 等空隙期间，若队列后面已有非本次插话的块（包括 keys、普通 send、接入窗口的输入），立即留草稿并返回 draft_not_submitted（3）、reason 为 input_queued，后续块照常写出；若发起插话的连接已断开（按 fd 和连接序号共同核对），同样取消提交，recent_sends 记 draft、reason 为 client_gone。
- 旧的「一有新事件就留草稿」在本机审查日志估计会影响约 2%–12% 的插话窗口（不是此次改后发生率）；等短暂空隙会让留草稿少很多，但等待期间弹框的机会略多一点，用户 11-09 已接受。pen 内的 status_from_pen 调用用 catch_unwind(AssertUnwindSafe(..)) 保护；panic 转为 state_check_failed（1），正文前拒绝，已写入则按 draft_not_submitted（3）返回，不让状态解析的 panic 结束 pen 和 agent。
- working 插话只接受普通正文：不解释 slash 命令或 shell 快捷模式，首个非空白字符为 `/` 或 `!`、含控制字符（换行和制表符除外）时拒绝 usage；走终端的适配器未开启 bracketed paste 时拒绝 unsupported，避免正文中的换行被当成提交。idle 沿用普通 send 的正文规则。终端路径已有草稿仍可能一起提交，沿用 merged_with_draft；不能从终端证明草稿和补全焦点为空。连续插话逐次等待返回，缺回执或留下草稿时先人工核对，不重送。
- 送达沿用输入事件摘要／合并正文匹配，默认等 15 秒；confirmed 只证明输入已被接受，不证明模型已处理，更不表示工具被打断或已发生的副作用撤回。turn_started 仍随 UserPromptSubmit 更新，wait／reply／after 不改成按消息或原生执行轮关联；不增加“已消费”的推断。未确认仍报 not_delivered（3），已写入的消息绝不补发。
- hook、状态读取、终端绘制、PTY 处理不是原子事务；复查之后出现的框、滞后的事件、未识别菜单仍可能抢走提交键，不能给剩余窗口的毫秒上限或概率。用户 11-09 已接受这个剩余窗口。
- 对 paddock：公开命令、能力及新错误为兼容新增，现有调用不用动；插话界面在 paddock 自己的任务接，不 fallback 到 keys。pony 和派活技能本轮不改。

## 8. sandbox（用户 10-18）

用户 10-18：“先接 srt（但是要支持linux）。 另外默认委派出去的不要家srt围栏（默认保持现在）。还有架构设计上我希望还是类似插件式的（以后可以很方便的把sandbox剥离出来成为像cairn这样独立的服务）。”

- 围栏式：agent 照常在本机跑，由 srt（Anthropic sandbox-runtime）按规则管读、写、上网，一律默认不许、按需放行。不做容器式、云端。
- 支持 macOS 和 Linux。
- 是 `corral start` 的一个选项，不加就是现在的样子；派出去的 agent 默认不加。
  - R18（用户 10-19：“可以通过paddock选中的状态改为sandbox跑”）：给正在跑的 agent（一般是主控）设一个「派出去的套哪个档案」，`corral child-sandbox NAME [<档案> | --clear]`，随时可改，从它下一次 `corral start` 起生效；默认没有设定，保持上面的默认。设定是 corral 自己的状态（agent 状态目录的 `child-sandbox.json`，带 instance，只认这一次运行），corral 不读任何前端的东西。`start` 凭调用者的 `CORRAL_NAME`、`CORRAL_INSTANCE` 读当下设定；显式 `--sandbox`／`--no-sandbox` 优先。设了就要么生效、要么报错：确认调用者是否同一次运行只看本地运行锁和 `meta.json`，不问 pen（交叉审查发现问 pen 时 pen 卡住会悄悄不套墙）；确认不了报 `child_sandbox_unreadable`。fence 的插件边界不变。
- 插件式：sandbox 叫 fence（用户 10-18：“同意B，名字就叫fence”），放在 ranch 仓库里单独一块（`crates/fence`），出自己的命令 `fence`；corral 不在 Cargo 里依赖它，只按一条窄约定调它，以后能整块剥离成独立服务。
- 定下的边界（R17b 方案，用户 10-18：“五条都同意”；全文 `docs/调研/R17b-fence方案.md`）：
  - corral 只调两条命令：起 pen 前 `fence check`，pen 里用 `fence run … -- <原命令>` 代替直接起 agent。fence 用同一版本目录里的那份（可用 `CORRAL_FENCE` 改），剥离时只改这一处。出错一律启动失败，不悄悄不套墙。
  - fence 用 Node 小脚本 `runner.mjs` 调 srt 的库接口起 agent（和 `hook_pi.ts` 同类，是跑在 srt 运行时里的代码，不算工具），被拦记录单独写进 `~/.fence/runs/<实例>/`，由 `fence denials` 读。agent 的临时目录 `${tmp}` 在 `${XDG_CACHE_HOME:-~/.cache}/fence/tmp/<实例>`（R17b 实现时主控定：srt 的禁止写压过放行写，放在整个禁止写的 `~/.fence` 里就写不进；方案原写 `runs/<实例>/tmp`）。规则文件和数据里的禁止写连同符号链接途中每个节点、最终目标一起保护（R17b 交叉审查）。
  - 规则是 TOML：内置档案（只有 `dev`）、各家数据、模型服务编进 fence；用户在 `~/.fence/` 下放同名文件整份替换，`~/.fence/local.toml` 补本机的；仓库补充是工作区顶层的 `.fence.toml`，只许额外放行，墙里写不了。路径用 `${…}` 占位符、不许通配符，macOS 专有项写在 `[macos]` 段。Codex 默认开 trustd（削弱网络隔离，用户同意）。
  - 套了墙的 agent 在墙里不能再开 agent：PATH 上的 `~/.local/bin/corral` 在 HOME 禁读里，通常报 127；corral 程序读得到时报 `sandbox`（退出码 6）。不为凑出 6 放开 HOME（R19，用户 10-19 同意）。
  - R20（用户 10-19，paddock 的测试要在临时目录建 socket）：`dev` 默认放行各实例 `${tmp}` 下的 unix socket（bind、connect），macOS 用 srt 的 `allowUnixSockets` 按路径放行；Linux 的 srt 只能全开或全关，不放开，`check` 给 warning，留 R17c。srt 会把墙内 `TMPDIR` 改成 `CLAUDE_CODE_TMPDIR`，没有就用各墙共用的 `/tmp/claude`；`dev` 给四家都设 `CLAUDE_CODE_TMPDIR=${tmp}`，墙内 `TMPDIR` 都是自己的临时目录。
  - R29（2026-10-20）：四家查资料统一连接免 key、有限频的 `https://mcp.exa.ai/mcp`，使用 `web_search_exa` 和 `web_fetch_exa`，由 Exa 服务器读取目标网页。Claude Code 用 `--mcp-config`，Codex 用 `-c mcp_servers.fence_exa_${run_nonce}`；pi 用一次性扩展调用内置 `registerMcpServer`；omp 的内置 Exa 搜索不足以覆盖读网页，因此用 `--plugin-dir` 临时 MCP 插件。接入参数仍由种类数据提供；所需资源编进 fence，在实例 `${tmp}/fence-exa` 写出并随临时目录清理，不修改各家全局配置、不做 fence 上网网关。
    - Codex 会递归合并同名 MCP 表，不能用固定名称改 URL，否则可能将原有认证头带往 Exa。`${run_nonce}` 在每次 `run` 时由系统随机源生成 128 位随机值（32 位十六进制），`check` 只显示 `<运行时才有>`；fence 不读取 Codex 配置查重。工具名称因此为 `mcp__fence_exa_<随机值>__web_search_exa`／`web_fetch_exa`，按当次工具目录发现，不硬编码完整名称。Claude 的会话配置整项覆盖、pi 的配置同名项优先、omp 的插件名称空间均未发现这种认证字段递归继承，三家接法和工具名保持不变。
    - `dev` 只新增 `mcp.exa.ai`、`github.com`、`api.github.com`、`raw.githubusercontent.com`、`codeload.github.com`、`objects.githubusercontent.com`、`docs.rs`、`doc.rust-lang.org`、`static.rust-lang.org`。GitHub 和 Rust 文档供开发直接读取；其他站交 Exa 抓取，避免放开任意互联网访问。
    - pi 为免认证 Exa 显式提供空 `Authorization` 头，关闭 pi 默认的 MCP OAuth 凭证加载；否则即使服务不要求登录，pi 也会尝试创建墙内禁止写的 `~/.pi/agent/mcp-auth.json`。不提供 token、不放开该路径。
    - omp 的 MCP URL 显式带 `?tools=web_search_exa,web_fetch_exa`，以保留内置搜索未覆盖的读网页工具；不带工具列表的 Exa MCP 配置会被 omp 自动过滤。仍只访问 `mcp.exa.ai`，不引入其他服务。
    - 推送不挡、不做推送实测。第一轮撤销钥匙串读取使 Claude 无法登录；用户随后明确取消推送限制，认为平时直接使用 Claude Code、Codex 也有同类风险，且常用 bypass。各家读写路径（包括 Claude 的钥匙串读取）保持原样，不新增凭证处理；是否允许推送由任务书约束。
    - 对 paddock：兼容新增规则和种类启动参数，命令、JSON 格式、退出码不变，paddock 不用动；随 fence 部署对新运行生效。同名用户档案和种类仍整份替换内置数据，不自动改用户规则。
  - R30（2026-10-20）：查资料接哪些 MCP 服务器改成数据，替代 R29 写死的资源；fence 的 Rust 程序不识别具体服务商。
    - `data/mcp/<名字>.toml` 与模型服务同样编入程序；`~/.fence/mcp/<名字>.toml` 同名整份替换。内容为 HTTP MCP 的 `url` 和可选的 `[auth]`（`header`、`prefix`），不含 key。服务器名字仅用 ASCII 字母、数字、下划线、连字符。`dev` 的 `mcp = ["exa"]` 默认仍接 Exa；本机 `local.toml` 顶层 `mcp = ["别家"]` 整份替换选择，空列表关闭。换服务商只加一份服务器数据、改这一行，不必覆盖档案或四家种类。
    - 选中的服务器从 URL 自动提取放行的域名（显式非默认端口一起保留）；不再在 `dev.domains` 重复 Exa。内置 Exa URL 带 `tools=web_search_exa,web_fetch_exa`，四家共用这一地址，保留 omp 所需的显式工具列表；不再提供各客户端用不上的其他 Exa 工具。
    - 每家种类的 `[mcp]` 写每台服务器的 `args` 和 `[mcp.files]` 文件内容模板；资源放 `${tmp}/mcp/<名字>/`。模板使用服务器名、URL、JSON/TOML 请求头及临时目录占位符，参数仍按数组传递，不经 shell。Codex 保留每次运行随机后缀，pi 模板保留空 Authorization 默认值再叠加该服务器认证，omp 模板写插件 manifest 和 MCP 配置。只为当前种类、选中的服务器生成资源。
    - key 是墙外 `$FENCE_HOME/keys/<服务器名字>` 的单行文件，建议目录 0700、文件 0600；fence 强制禁止墙内读取 keys 目录及解析符号链接得到的真实路径，并沿用整个 FENCE_HOME 的禁止写。只有 `run` 在墙外读取选中服务器的 key，按该服务器 `auth.header` 和 `auth.prefix` 组成请求头，不注入其他服务器或全局认证。没有 key 文件即免 key；有 key 却缺认证格式、空 key 或非法请求头则启动失败，不回退成免认证。`check` 不读取 key，认证内容只在运行时生成，不进检查输出或运行记录。
    - R30 返工：Claude 的 `--mcp-config` 只传 0600 配置文件路径；Codex 模板声明 `headers_via_env = true`，用 `env_http_headers` 引用本次、该服务器专用的随机环境变量名。真实值只通过 `Command::env` 传给子进程，不进入可序列化的规则环境、启动参数或运行记录；Codex server 名仍带随机后缀。其他两家仍写 0600 临时文件。
    - 凭证只支持普通 ASCII HTTP 请求头字面值，组合后的值拒绝任何 `$`，也拒绝以 `!` 开头或含非法控制字符的值，防止客户端再次插值或求值。生成的临时文件和专用环境会进墙，agent 能看到，也能主动复制发送；这不是保护 key 不被 agent 访问的网关。客户端连接和重定向行为仍由其原生 MCP 实现负责，fence 只给对应 server 配置认证。
    - key 源禁读独立于服务器选择：每次枚举 `keys/` 全部条目，将原路径和符号链接真实目标加入禁读；改选或 `mcp = []` 不解除旧 key 的保护。仍只读取被选中服务器的 key 内容，`check` 只看路径元数据。
    - 准备阶段失败立即清理本次新建的实例记录和临时目录，启动前已存在的目录、文件或链接不删除；清理失败附带错误，不能声称已清掉。成功交给 runner 且留下 `run.json`、`exit.json` 的运行，仍在以后启动时按结束超过七天回收；异常退出缺少完整记录的残留不保证自动回收。
    - 对 paddock：命令、退出码及现有 JSON 字段保留；`profiles` 兼容新增 `mcp` 服务器列表、`check/run` 的来源列表新增 `mcp`，paddock 不用动。只在 fence 新运行生效，不修改用户全局配置；用户整份覆盖的旧种类需自行采用 `[mcp]` 模板才能切换。
  - R48f（用户 10-24）：Kimi 支持套 `dev` 墙，不注入 Exa，查资料用 Kimi 自带的服务端搜索、读网页。Kimi 2.3.1 的 [CLI 参数](https://github.com/MoonshotAI/kimi-code/blob/684bae9ea6a437f3bae98bba1dcb797a917d500b/apps/kimi-code/src/cli/commands.ts) 没有一次性 MCP 配置入口，[MCP 加载器](https://github.com/MoonshotAI/kimi-code/blob/684bae9ea6a437f3bae98bba1dcb797a917d500b/packages/agent-core-v2/src/app/mcpConfig/configLoader.ts) 只读固定的用户、项目路径；不为注入而改用户配置或重建登录数据根。种类不写 `[mcp]` 时，跳过档案／本机选中的 MCP 参数、文件和域名，并在 `check.warnings` 说明；MCP key 源禁读照旧，没有指定种类的档案检查仍预览 MCP。其余四家模板和 `dev` 档案不变。Kimi 的 `child-sandbox` 继承及墙内禁止再派 agent 沿用现有机制。对 paddock：命令、JSON 字段、退出码不变，paddock 不用动。
    - 用户随后选 B：整个 `${home}/.kimi-code` 可写，以支持工作区索引的同目录随机临时文件；config.toml、tui.toml、region、server.token、device_id、mcp.json、plugins、AGENTS.md、skills、agents、workspace-trust、bin 禁写。会话、索引、日志、缓存、占用锁及 OAuth 刷新锁可写；不扩展 fence 路径机制。原生缓存用 `KIMI_CODE_CACHE_DIR=${tmp}/kimi-cache`，关闭本次 watcher，避免读取 HOME 其他技能／原生缓存路径；本次自动更新和遥测关闭。
    - 不提供会话间隔离：墙内能读写所有 Kimi 会话的历史、批准记录和定时任务，墙外恢复这些会话时会生效；套过墙的会话不要在墙外直接恢复。`${home}/.kimi-code` 下的 server.token、device_id、credentials/mcp/、别的项目的会话、user-history、file-history 墙里都可读；种类数据目前不支持 `deny_read`。
    - 用户 10-24 再定：credentials 可写，让 Kimi 在墙内自动续期；初次实测已证明只读凭证会阻止刷新后的保存并中断模型任务。墙内本来就要读取凭证，开放写入多出的风险是 agent 也可能改坏登录，用户接受；Claude Code 经钥匙串也能在墙内续期。其余配置与身份文件继续禁写，验收改用 config.toml。`api.kimi.com`、`auth.kimi.com` 已由真机拒绝记录确认后单独放行；不放开任意互联网，也不额外放行被搜索、读取的目标网页域名。
    - corral 的全局 hook 在匹配 `FENCE_RUN == CORRAL_INSTANCE` 的 Kimi 中容许实际父进程链多一层 fence runner；macOS 用 `proc_pidinfo` 核对两级父 PID，避免执行墙内被禁止的 setuid `/bin/ps`。仍拒绝继承同一环境的嵌套 Kimi，不放宽其他家的 hook，不改 fence 路径或进程权限。
  - `packed-refs.lock` 报错不消除：提交不受影响，删除已打包的分支、`gc`、建新分支或 worktree 在墙里会失败。
- 来历：`docs/任务/R17-agent放进sandbox.md`、`docs/调研/R17a-srt小试验.md`、`docs/调研/R17b-fence方案.md`。

## 9. 派活分工数据（R31，2026-10-20）

R31 先把分工搬进数据表；R34（2026-10-21）改为按档位和类别选格子，再通过命令读取当下生效的分工。路由的判法、验证预算、任务书写法和交叉审查的判定标准不变。

- `crates/dispatch/resources/dispatch.toml` 编进 ranch。`agents` 按名字定义各家的 `argv`、`labels` 字符串数组，模板只支持 `${model}`、`${effort}`；`cells` 按名字定义 `agents`（可任选的家）、可选的 `model`、`effort`、`cross_review`、`rework`。名字和数量由数据决定，Rust 不识别具体家或格子。
- R48d：家可选 `env`，为原样传给 corral `--env` 的 `KEY=VALUE` 字符串数组，不做模板或 shell 展开；键非空，键和值不能含 NUL，值可为空或含 `=`。本机覆盖整项替换，`[]` 清空；未写的家在模板及 `choices` 输出中都不增加字段。`edit` / `reset` 仍只改格子，保留家的环境变量。增加 `kimi` 家和同名点名格：`kimi --auto`、`KIMI_CODE_TRUST_WORKSPACE=1`，不指定模型、强度，标签为空；不进入默认档位。只对派出的 Kimi 免信任确认，不写信任记录。技能逐项传 `--env`，照常用 `--prompt` 送首句。
- R48d 对 paddock：派活表增加可选 `env` 和 `kimi` 格，设置页以后可显示；`status.questions` 多 Kimi 一家会给，显示可沿用 R43 格式，不能据此调用 Claude 专用回答流程。现有调用无需修改；使用含 `env` 的本机表时读写方须用新版 ranch。R48d 当时只接题目展示；Slack 回答和按钮已由 R48g2 接入，见 §10。
- 每次调用读取 `$HOME/.ranch/dispatch.toml`，同名家、同名格子按字段覆盖；数组整项替换，未写的字段和条目继承默认，也可加新家、新格子。可选字符串写 `""` 表示清除，不能删除内置条目。不读项目文件，读表命令不写用户配置，不缓存。
- 文件不存在才用默认；读不了、格式错误、未知键、引用不存在、交叉审查或返工引用构成环（含混合环）、模板无法展开都报错，给出文件与字段位置，不退回默认。读取一格也先校验整张表。
- `ranch dispatch cell <名字>` 返回这一格的家、模型、强度、完整启动命令（shell 字符串和 argv）、标签，以及交叉审查格子的命令和标签、返工格子名。`ranch dispatch table` 返回全部生效的家模板与格子，并标记定义来源 `builtin` / `user`；格子引用的家另标来源，避免只改家时误以为启动命令仍全来自默认。
- 默认分工是四档 × 两类：`low-design` / `low-other`（低）、`middle-design` / `middle-other`（中）、`high-design` / `high-other`（高）、`critical-design` / `critical-other`（碰要害）。类别分别为「界面和设计」「其余」。低档均给 pi 或 omp，各自默认模型；中档界面和设计给 Claude Code `opus[1m]` high，其余给 Codex `gpt-6-astra` high；高、碰要害用对应家的 xhigh。
- 档位按第一条命中判定：改代码且碰要害 → 碰要害；本轮只出方案或做取舍 → 高；路由重或跨好几个文件、原因不明的 bug → 高；路由轻且不碰要害、改动点可列出、无待定设计 → 低；项目代码之外的杂活 → 低；其余 → 中。查事实、定位问题的调研同样判档；涉及界面或产品取舍的调研按只出设计判高。界面、设计及涉及界面或产品取舍的调研属于「界面和设计」，其余属于「其余」。
- 只有碰要害两格配置交叉审查：`critical-design` 指向 `review-codex`（astra xhigh），`critical-other` 指向 `review-claude`（opus xhigh），按实际开发者换家审。低档的 `rework` 指向同类别中档，中档指向同类别高档，高和碰要害没有升档格子；两格审查入口及 `amp`、`agy` 点名入口均无后续关系。
- 技能仍先遵从用户和项目指定，未指定部分通过读表补齐；主控只在用户明说或任务文件写了 `执行：主控` 时自己做。每档最多交回原 agent 返工一次、复核一次，再不过就读升档格子，在原 worktree、原分支新开 agent 接着提交做；原 agent 的完成记录先留在任务文件，再关闭，不用问用户。没有升档格子的返工一次再不过，停下问用户，给三个选项并写主控的建议：缩小范围、写成已知限制后合并、再改一次。必须改的口子（用户 12-26 定，依据 R69）：只有平常使用会碰到的（「怎么算做完」没达到，要害上有真实缺陷，或比 main 上原来的行为差；任务书要求改成这样的不算变差，main 上原来就有、这件活也没要求修的问题不因为这一种算必须改）和少见但后果重的（误批准、丢数据、泄密或越权、写坏用户的文件）算必须改，其余一律建议改；返工只改必须改，复核只答上一轮的必须改修好没有。审查结论固定写「超出预算的验证：…」「中途停下来问：N 次，<问什么>」「合并后补修：N 处，<修什么>」，都放在结果行前面，没有写「无」：超出预算的验证有就写做了什么、为什么，第 3 节这一档的预算和任务书「怎么算做完」都没列的算超出，包括另写脚本比对、代码没再改却重做通过的验证（部署后重走合并前走过的也算），真怀疑某一处单独实测那一条照旧可以做、也写进这一行；中途停下来问只数开发停下来要主控或用户拿主意的，不数信任框、被打断，只是记录不是扣分，agent 拿不准时照旧该停下来问；合并后补修算这件活带来的问题、合并后才改代码的，主控直接改 main 或另开一件活修的也算，合并后才发生的回来改这一行。任务书里点名要测的情况最多 5 种，只挑最容易错的，确实要超过的在任务书里写理由并给用户看时说明（用户 12-27 定）。一件里有的部分碰要害、有的不碰，拆开后各自能单独做完的，先建议用户拆成两件，只有碰要害的那件做交叉审查，不按功能有几样来拆。任务书里的要求默认都必须做到；技术上没把握、又不是用户要的那一条写成「试一次不行就记进完成记录」，用户要的以及关系到丢数据、隐私、弄坏现有功能的不能这样写，不用把任务书分成两栏，没做到的主控汇报时告诉用户。同一个问题第二次停下来问，主控不自己定，先问用户值不值得继续，带上主控的建议。路由的交叉审查或影响面是 `null` 时，交叉审查写 `拿不准（<分数最高的那项> <分数>）`（四项是数据模型、并发和事务、安全和隐私、核心规则），影响面写 `拿不准（看得见 <impact.visible>）`，后面写一句主控为什么这样定；交叉审查拿不准时影响面多半跟着是 `null`，同一个疑问写一句理由就够。以上按风险拆、没把握的要求和止损、第二次停下来问、路由拿不准记分数、必须改的口子里的「比 main 上原来的行为差」和审查结论两行，用户 12-29 定，依据 R85。结果行记录一次过、返工次数、升到的档位或最高档返工仍不达标；用户要时主控按档位和家汇总，用户复盘，主控不自行调规则。写任务文件正文之前先加载 corral-dispatch 技能，写、派、审查都按它做，不拿旧任务书当模板（只记标题或几句草稿时不用）；只写任务书、这次不派的，先不查 corral 能用，到要派时再查；派之前先看任务书正文是不是读过本技能之后写的，不是或照旧任务书改的，先按第 2 节自查清单过一遍，删掉写重的再派，用户看过的版本有改动要告诉用户删了什么、用户自己要求的不删。这些写在技能和项目说明（模板、项目 AGENTS.md）里，不写进某一家的全局说明，因为主控可能是 Claude Code、Codex、agy、pi、omp、canter 里任何一家（用户 12-28 定）。
- Claude Code、Codex 只用 high、xhigh；Claude Code 不用 `max` 强度和 `fable` 模型，Codex 不用 `ultra`，用户点名也先说明、不开。取消旧试用和定额汇总。读表失败或所需 `choices` 为空就停下告诉用户、不派。amp、agy 仍只在点名时派；amp 不带首句参数、agy 必须带首句参数，以及 `CAIRN_DISABLE=1` 保持原规则。数据只提供信息，不执行 agent 命令、不自动返工或审查。
- 对 paddock：R34 的分工格子名全换，可选强度从三项减为 high、xhigh 两项；命令、JSON 结构、标签、退出码和状态目录不变。设置页按 `table` 返回的格子名和选项画，不硬编码旧名字；ranch 与技能须一起更新。本机旧格覆盖不会自动迁移，旧强度覆盖可能不再通过校验，部署时需核对本机表；本轮不改用户配置。之后改本机表即在下一次读取生效，不编译、不重装技能。

### 设置页编辑分工表（R35，2026-10-20）

- 新增 `ranch dispatch edit <名字>`，用参数局部修改一格；`reset <名字>` 删除本机对这一格的覆盖，回到内置默认。只改已存在的格子，不编辑家模板。`agents` 可以清成空数组；模型、强度、审查和返工可以清成空字符串。模型或强度为空时，不传对应的模板参数及标签，让各家使用自己的默认。
- 每格新增中文 `description`；每家新增 `efforts`（允许的强度）和 `models`（建议模型），都放在数据中，可由本机文件覆盖。R35 当时不改分工，现行默认按上面的 R34。非空强度必须被所选各家接受；模型不受建议列表限制。
- `table.local.version` 是本机文件原始内容的 SHA-256 标识，不存在时为 `missing`。编辑和恢复可带 `--if-version`；开始读取时及原子替换前比对，发现变化报独立的 `conflict`。这是写前检查，不是锁或事务，最后一次检查和替换之间仍有窗口；不带版本则照常写。
- 写入先按读表的同一套逻辑校验整个候选表；用保留格式的 TOML 编辑只动目标格，其他内容、顺序和注释保留。同目录临时文件写完后原子替换，不留下半份目标文件。目录和文件缺失时新建。失败不改原文件。
- 格式保留边界（主控 R35 实现中定）：继续用 `toml_edit`，不自写源码替换器。修改前先将原文解析再输出，必须逐字节相同，否则报 `format_not_preserved`、原文件不动。例如交错的点号键会被解析器重排，需用户手改或改成普通 `[cells.NAME]` 写法；命令新建格子用普通表写法。读表仍可读这些合法 TOML。
- 对 paddock：旧调用不用改；新设置页用 `table` 取得说明、关系、下拉选项和版本，用 `edit` / `reset` 保存，成功回复整张新表，冲突后重新读取。须部署支持 R35 的 ranch；不改技能、不改 route，不需重装技能。旧版读表器不认识新增数据字段，使用本机说明或选项覆盖前应让读写方都换到新版。

## 10. 聊天软件机器人 pony（R38，2026-10-21）

用户 10-19 提：「再加一个draft task，可以接入slack等社交软件，通过社交软件AT的方式进行交互开发」；10-20 定放进 ranch（「接受你的建议，甲」），和 corral 一样每台机器一份、后台常驻，不开 paddock 也能用；按 ranch 接 agent 的插件式设计（「我觉得应该像ranch接不同agent那样的设计，类似插件的形式」），分两期（「同意，分两期」）；底线「不要动ranch中corral的核心代码」。10-21 定名字 pony（Pony Express，送信的马）。设计稿 `docs/调研/R38a-Slack机器人设计.md`，用户 10-21 定稿；这一节写定论和理由，Slack 的接法、权限、实测项和其余细节以设计稿为准。需求和验收 1–7 见 `docs/任务/R38-从Slack等聊天软件at着agent开发.md`；第 7 条是 paddock 的 Settings，数据照 `docs/CONTRACT.md` 的 `pony status`。

### 范围

- 第一期（R38c–R38f）：在绑了仓库的频道里 @ 机器人说话，送给已经在跑的 agent，这一轮结束把回复贴回同一线程，在线程里接着回就是接着聊；主控（`<仓库>/main`）每一轮的新回复、绑了频道的仓库里任何 agent 的 Needs you（`blocked`）在对应频道提醒，在提醒的线程里回就是送给它；`@pony ?` 看绑了频道的仓库里哪些 agent 在干活、在等、暂停、空闲；长回复分段贴；给 paddock 的只读命令 `pony status`。
- 第二期另开任务：在聊天里开、停 agent。
- R47a 加按钮：Needs you 提醒给「拒绝」；`@pony ?` 给本频道仓库正在干活或等你的 agent「打断」；pony 送话后观察到这一轮在干活，也在线程里给「打断」。agy 不给，不弹确认框，只按 Esc。
- R47c 加单次批准：只给认得出的 Claude Code 权限框「允许这一次」、计划批准「批准，之后的修改仍逐个问」，带确认框、按前核对六样、按后观察 10 秒；持久放行、自动接受修改、跳过权限类选项一律不给。
- 第一期不做：私聊、斜杠命令、附件内容、内容过滤、多用户、多机器、改了消息跟着改、判断用户在不在电脑前（用户 10-21 定）。R47b 已加 Claude Code 提问选项按钮。

### 结构：单独一块，和 corral 只走命令

- 单独的包 `crates/pony`、命令 `pony`，打进版本目录的 `bin/pony`，部署时切 `~/.local/bin/pony`。
- 和 corral 只通过公开命令来往：`corral ls`、`status`（含 R43 的只读 `questions`）、`reply`、`send`，读它们的 JSON；R44 加 `read`（纯文字，拿屏幕末尾给人看；R47a 在框上点按钮时再读并比对），R45 加 `keys`（Esc，amp 连按两个），R48g2 的 Kimi 框上两个、无框 working 时一个，后台答案用 `text:`、`tab`、`enter` 和 Submit 的 `text:1`；R47c 为核对通过的 Claude Code 单次批准发一个 `text:<选项号>`，不追加 Enter。Cargo 里不依赖 `corral-core`、`ranch-dispatch`、`fence`，不读 `~/.corral`。R44、R45、R47a–R47c 的 pony 交互只消费公开命令；题目采集由用户另行同意的 R43 提供，R47c 追加经用户批准只让 corral 的权限钩子记录 Bash 原始命令并兼容新增 `status.command`。
- 找 corral：配置里的 `corral`（绝对路径），没有就先 PATH，再 `~/.local/bin/corral`（launchd 起的程序 PATH 只有系统目录，会落到后一个）；起来时看 `corral --version` 的 `contract` 是不是 `"1"`。
- 照 §8 fence 的剥离办法：以后整块拆出去时把 `crates/pony` 挪到自己的仓库，自己打包、部署；corral 一侧本来就没有关于它的代码，不用改。

### 插件式

- `crates/pony/src/`：`main.rs`、`corral.rs`（调 corral 命令、解析 JSON）、`core/`（共用核心）、`chats/`（每家聊天软件一个文件）。`chats/mod.rs` 是 `Chat` 接口和登记表 `CHATS`，现在只有 `slack`。
- 接口管：`kind`（配置里的段名、凭证文件名、`pony status` 里的值）、凭证的键、读这家的配置、连接和重连、把收到的消息翻成共用格式（频道、消息 id、所在线程、发话人、有没有 @、去掉 @ 和转义后的正文、附件、删除）、上限（一条多少字、有没有线程）、发消息、频道信息。没有线程的平台退成「每句都要 @、写明 agent，回复以 `<全名>:` 开头直接发在频道里」；第一期用不到，只在接口里留着。
- 共用核心管配置、凭证、权限、路由、线程表、送话和排队、盯 agent、提醒和去重、分段、状态、日志、`pony status`。核心源码不写任何一家的名字。
- R47a 接口增加按钮能力、消息的按钮列表（名字、样式、可选确认框）、修改自己发的消息和点击事件。R47b 增加按题分组的单选／多选控件，以及勾选变化和提交时的完整选择。没有按钮的平台提示一句话「停」，沿用原入口。
- 接第二家（比如飞书）只加 `chats/<名字>.rs` 和 `CHATS` 一行，核心不改。核心测试用只登记在测试里的内存假适配器；另有一条测试断言核心源码里不出现已登记适配器的 `kind`。

### 用户 10-21 定的

1. 主控新回复和提醒每一轮都发到 Slack；提醒和每一轮回复的第一段 @ 用户，pony 不判断用户在不在电脑前，手机吵不吵靠 Slack 自己的通知设置。用户原话：「先这么定，如果以后嫌吵，咱们再改。」R38f 上线实测时核对 Slack 有没有「电脑上不活跃时才推到手机」这类设置。
2. 后台常驻用 launchd 用户服务：`pony service install` 写 `~/Library/LaunchAgents/local.ranch.pony.plist` 并加载，登录就起、崩了 10 秒后重起、没配置时正常退出不再重起；只动自己这一个文件，用户在场、先 `--dry-run` 看、确认才写，能卸干净。不用 pony 自己转后台（`pony start`/`stop`）：那样重启、注销后不会自己起来，崩了也没人重起。第一期只在这台 Mac 上开，Linux 以后另做 systemd 用户服务。
3. Needs you 提醒带题目或屏幕末尾 20 行（R44）；R45 的「停」和提问框回答只按 Esc。R47a 的「打断」「拒绝」按钮同样只按 Esc，走同一套核对；R47b 提问选项全部答完后也只按一次 Esc，再送文字。R47c 才开放 Claude Code 认得出的单次批准和逐个问修改的计划批准，见第一期的规矩·单次批准。整句「停」或「打断」只打断当前一轮（框上即拒绝），amp 连按两次，agy 不支持；Kimi 的次数、子框降级和后台回答见下文 R48g2。按前核对状态、消息时间和最近 30 秒的人工输入；离线补收的指令不按。在 Claude Code 提问提醒的线程里回答，核对实例、blocked、AskUserQuestion 和 state_started 仍相同后按一次 Esc，等空闲再沿原队列送回答，并加一句回答来历。这句说明带上提醒里各题的选项字母对照（多题按题号分开，字母与提醒一致，只列选项名），用户的原话紧跟在后、一字不改；题目被截断时注明题目不完整，对照超过上限（回答长度的两倍，至少 80、最多 300 字）时截断并注明。只有 Esc 命令成功才补「关闭提问框不表示放弃作答」；核对不过或按键失败只写「这是对刚才提问的回答」，回答仍排着。自动关框时提示「关掉提问框后就送」「提问框已关，回答这就送过去」，不说拒绝答案。同线程排着的回答都送出后清掉提问标记，后续按普通话处理；打断提示只合并同线程的一条，其他线程仍各自收到结果。按前存盘防重按；每秒查状态、最多 15 秒，超时照实说明、不重按，回答继续排着。来历：第一期不远程批准，因为误按会批准危险命令；R47c 因此最后做、单独上线，认不出的框仍须回电脑。
4. Slack 客户端自己接，用 ureq（HTTP，ranch 已在用）+ tungstenite（WebSocket，同步），不用 slack-morphism：pony 只用 4 个 Web API 加 Socket Mode，不值得为它引入一百多个包和一个异步运行时；本机可能要走代理，slack-morphism 的 Socket Mode 不支持。代价是多写约 450 行（另有测试）。
5. agent 正在干活时又来了话，排队：线程里回 `→ X（正在干活，这句排在第 n 个，这一轮结束就送）`，真送出去时说「已送给 X（排了 12 分钟）」；删掉还在排队的那条 Slack 消息就是撤回。排队的话存在 `state.json`，重启后还在。比「不送」好在手机上不用等着回头再发；过时的话可以撤回。
6. 名字 pony：包 `crates/pony`、命令 `pony`、目录 `~/.pony`。
7. paddock 的 P5-147 在 R38b 把 `pony status` 写进 CONTRACT 之后开工：数据先定下来，没配置的机器显示「未配置」，以后只做兼容新增。
8. 离线时的消息补收：Mac 睡着或 pony 没在跑时用户发的话，重连后从 Slack 历史补收并照常送，用已有的 `channels:history`、`groups:history`，不加权限；送给 agent 时开头加一句说明（「这是你 09:12 在 Slack 发的，pony 当时离线，现在才送到」）；发出超过 12 小时的不自动送，在它的线程里回「这句是 12 小时以前发的，没送；要送请重发」；第一次起来（没有记下的 `ts`）不补收，免得把频道里的旧话都送进去。

### 第一期的规矩

- **canter 的回答和批准（R58）**：沿用聊天插件的选项、确认框和线程消息接口；pony 用 `corral answer` 按请求编号答主会话最前面的框。提问按钮送原选项标签，线程整句仅为选项字母或与标签完全相同时也送该选项，其余原样送单行答案。只有原框还开着时才拦多行和不完整题目；确认原框已消失、编号变了或 agent 重开时清掉该线程的提问上下文，这句及后续消息照普通消息送或排队。unknown、starting、exiting 不能证明框已消失，说明无法核对、回电脑处理。普通 approval 仅 shell、write、edit 且包含 accept 才给「允许这一次」，命令／文件必须完整、可读；sandboxApproval、MCP 等不给。计划仅给「批准，之后的操作仍逐个问」，送 implement + alwaysAsk；完整非空计划最多 1000 字，拦 Cf 和除换行、制表符外的 Cc，不限连续空白。显示和核对只用结构化内容；点击前核对实例、原请求及内容、人工输入和频道，拒绝时只撤本请求按钮，真正提交前仍作废同实例其他按钮并存盘防重答。alreadyResolved 说明框已处理（别处答过或已取消）；明确拒绝和结果不明照实说明，结果不明不补发。多个主框只答最前一个，子框回电脑；拒绝、打断沿用一次 Esc 的既有核对。旧 corral 缺字段或入口时回电脑处理。对 paddock 是兼容新增，现有调用不用动。

- **R48g2 审查后（用户 10-24）**：交互计数包含同会话子 agent 的未解决框，子框只影响按键许可，不提供主会话状态、命令、题目或回复；存在子框时禁止允许、后台答案与 Esc 类操作。只认本 corral 实例启动后出现的框，排除恢复会话留下的旧进程请求。同类框按先来先显示；新的框不清除上一框的 resolved，留给 pony 确认。前台答案遇到原轮正常 idle、未 interrupted 且无 Esc 待确认时，明确说未送并撤出队列，后续消息继续。命令放代码块，多框只提示回电脑处理，Kimi 不套用 Claude 的读屏失败说法。旧 corral 缺交互字段时保持不按键的降级。
- **R48g2 复核后（用户 10-24）**：子 wire 末行没有换行时留待下次读取，完整但解析不了的行跳过，与主 wire 一致；interaction 为 null 而撤后台答案时说明“无法核对”。批准提醒的代码块围栏比命令中最长的连续反引号多一个，至少三个，避免命令内容提前关闭代码块。
- **Kimi 的回答和批准（R48g2，用户 10-24 五项决定）**：前台提问的线程文字和选项按钮沿用 Claude Code 的题目、前缀和排队机制，关框改为两次 Esc；必须确认原轮 idle 且 interrupted 才送答案；原轮正常 idle 且没有 Esc 待确认时说明未送并撤掉答案，新轮也撤旧答案，不能堵住后续消息。后台提问列题目和控件，文字填进第一题 Other；不按 Esc，保存答案后等主轮空闲、只有这一道框，再按数字、Tab、Other 文字与 Enter、最后 Submit 的 `1`。后台框可跨轮，不能因 turn_started 变化撤掉；按前重查实例、题目、等待时间、人工输入和 `interaction`，按后只以相同框的 `resolved.answers` 核对，完全一致才写「已答」，不一致、截断或 10 秒没结果如实说明、不重按。批准只给 Bash 的单次 `1`，使用 `command` 原文，沿用确认框、1000 字和可读性限制；额外拒绝 Kimi 标红的危险模式（递归／强制 rm、sudo、curl/wget 管道进 shell、dd of=、mkfs、写裸设备、chmod 777、fork bomb），保守匹配也可能拒绝引用这些字样的无害命令，不是 shell 安全分析器。非 Bash 显示 `action`、只给拒绝，任何会话放行项都不给。允许后等待 `resolved.decision:approved` 才报告成功，rejected 或 10 秒未确认照实报告。框上「拒绝」「停」两次 Esc，working 一次，idle 不按，15 秒内须 idle 且 interrupted 才确认停下。全部按键先存盘、一次命令发送，重启只接着确认；等待结果期间保留原控件内容，以便更新原消息的最终结果。Kimi 核对结构化字段，不用 last_output 或读屏；缺字段、框不明或多框时回电脑处理。其他六家的行为保持不变。公开约定见 CONTRACT；不改钩子、权限或 helper，paddock 不用动。来历：`docs/调研/R48g-Kimi提问和批准框.md`。
- **canter 改文件的显示（R58 审查后，用户选择 A）**：`interaction.request` 兼容新增 write 的 `content:{text,truncated}`（原文）、edit 的 `edits:{text,truncated}`（完整 edits 数组的 JSON 文本，含 oldText/newText），各按紧凑 JSON 16 KiB 截断。pony 的 Needs you 提醒显示路径和内容；确认框沿用前 200 字及未显示全提示。路径加内容不超过 1000 字、字段齐全且未截断、无 Cf 或除换行／制表符外的 Cc 才给「允许这一次」；edit 也检查解码后的原文，避免 JSON 转义掩盖控制字符。文件内容允许正常缩进，不套 shell 的连续空白限制。超限、截断、缺字段或不可读时只给拒绝并写原因。空 write 内容、空 newText（删除）照实显示。apply_patch 这次不接。
- **R58 复核后**：write/edit 路径必须单行，含 CR、LF、Tab、U+0085、U+2028、U+2029 只给拒绝并说明。路径放在内容代码块外独立一行，用行内代码；无效路径转义显示。代码块只放实际内容，空内容、缺字段等说明放在块外（如「写入内容（0 字）」），避免占位和字面内容混同。write 内容和 edit 解码后的 newText 若连续空行超过 2 行，或行首缩进以外连续空白超过 4 个，只给拒绝并说明；空白行计入连续空行，正常缩进保留，oldText、计划、shell 的既有规则不变。回答入口的 state_check_failed 明确说明无法核对、没答，不报结果不明。
- **R58 第二轮复核后**：write/edit 路径另过 `readable_command`，连续空白超过 4 个只给拒绝并说明。write 内容和 edit 的 newText 行首缩进最多 32 个空格单位，每个 Tab 算 4、其他空白字符算 1，空白行同样检查；正常缩进仍可批准。内容总行数不限，原有 1000 字、连续空行及行内空白限制保留；oldText、计划和 shell 不加缩进上限。
- **Bash 原始命令（R47c 追加，用户批准的 corral 例外）**：沿用 R43，PermissionRequest 只多记 Bash 的 `tool_input.command`，`status`／`wait` 在 Claude Code 当前 blocked、last_tool=Bash 时给只读 `command:{text,truncated}`，紧凑 JSON 上限 16 KiB，保留 Unicode 字符前缀；其他参数不记。pony 的 Bash 批准还要求这份原始命令存在、未截断，去掉所有空白后与读屏框中的完整命令逐字相同；点击前原始命令也须与提醒快照完全一致。确认正文显示原始命令的前 200 字、保留空格，超过时注明未显示全、总字数和「看不全请回电脑」，不用读屏丢空格提示。计划批准仍用读屏，不采集计划正文。事件兼容新增字段，新旧 reader 交替按各自 cursor 版本重放；旧 helper 没有命令时 pony 降级，不给 Bash 批准。公开字段和部署边界见 CONTRACT，paddock 不用动。
- **单次批准（R47c）**：识别表在 pony 的 `engine/approvals.rs`，只在整个 `read --bytes 4000` 窗口中恰有一个已知框头、`╌` 分隔线和框内固定提示行的次数恰好符合该框时识别；命令里夹框标记或窗口残留旧框都降级。目前认 Claude Code 的 Bash command（精确的 `Yes`）、带正文的 Ready to code?（`Yes, manually approve edits`）、无正文的 Exit plan mode?（`Yes, and switch to default (ask each time) for this session`）。工具名须匹配；完整正文、分隔线、连续编号选项和末尾提示均须看全，正文超过 1000 字或含省略号不给批准，其他工具／布局同样降级，写「认不出框的样子，没给按钮（允许）」并保留原「拒绝」或文字答法。Kimi 另按 R48g2 的结构化规则，其他家不给批准。两种批准都带确认框：标题「允许 <agent> 这一次？」，正文为工具名加原始 Bash 命令／读屏计划正文前 200 字；Bash 超长时注明未显示全及总字数，计划仍加「读屏会吞掉空格，看不清请回电脑」，确认「允许」、取消「算了」；标题放不下完整 agent 名也降级。不提供永远允许、会话放行、自动接受修改或跳过权限选项。
- **Bash 框按结构识别（R47d）**：真实命令的说明和持久项文案会变化，不能只按 ping 样本认。`Bash command` 与第一条分隔线之间的 Tip、命令说明不限定内容；命令之后的 `This command requires approval` 可有可无，`Do you want to proceed?` 必须有。菜单须有且只有一个精确 `Yes`、末项为 `No`，其余项只须以 `Yes,` 开头；pony 只给精确 `Yes` 的按钮并按它自己的编号，永不选择这些持久项，其他未知项仍降级。整窗计数保留：可选提示只能在命令后出现一次，多余框头、分隔线或提示仍拒绝；原始命令比对、可读性、确认框、点击核对和只按一次的规则不变。两种计划框不改，公开协议不变，paddock 不用动。
- **批准确认的可读性与发送降级（R47c 复核后）**：Bash 原始命令含 Unicode 17.0 的格式类字符（Cf）或除 `\n`、`\t` 外的控制字符（Cc）时，按认不出处理，不给批准按钮。连续空白字符（空格、制表符、换行及其他 Unicode 空白合计）最多 4 个，超过也直接不给批准，避免空白把后续命令推出视线；原文不压缩、不改写，仍保留拒绝或文字答法。带批准按钮的消息发送失败时，移除批准按钮与点批准的提示，重发一次；不保存未发出的批准记号，拒绝仍可用。发送降级同时适用于 Bash 和计划批准，不改变原有选项发送失败的降级。
- **批准的核对和结果**：提醒保存原消息、实例、kind、state_started、last_tool、last_output、last_human_input、原始 4000 字节尾部及选项号，显示的尾部来自同一快照。点击依次核对 owner／确切原消息／随机号／频道仍绑定原仓库、同实例未暂停、同一次 blocked 等待和工具、等待开始后无人输入、last_output 未变、重读尾部逐字相同且安全选项仍完整；读后再查状态，任何一项不符就撤按钮并写原因。未点时发现等待结束、电脑输入、输出变化或暂停，也撤按钮。同条的允许和拒绝共用处理记号，批准按前同时使该实例其他旧按钮失效，先存盘再按一次数字键，发送失败或崩溃结果不明都不重按。立即撤按钮、成功写「已按：允许这一次（时:分）」或计划按钮名；每秒观察，10 秒内须 last_output 变化且尾部不再是原框才报告看到反应，不靠离开 blocked 判断。没确认就在线程说「按了，没看到它有反应，没再按；请回电脑看看」；按键发送结果不明则明确说不明。重启只继续观察，不补按；消息更新沿用 R47a 的退避。新批准号单独保存，退回 R47a／R47b 会忽略批准点击，不会把它当成拒绝。
- **已知限制（R47c）**：`read` 是输出流，不是当前画面，也不是工具原始参数。第一次返工的框标记计数无法单独挡住真框头被长命令挤出窗口的情况；追加的 Bash 原始命令比对要求整条命令与框内正文去空白后一致，假框只露出后半截时因此不给批准，旧 helper 缺原始命令也不给。计划未采集原始正文，仍只按读屏识别。现有 `keys` 不带实例且不原子核对，最后核对到按键之间仍有空隙（R42 §6）：如果这时电脑上答完旧框又弹出新框，数字可能落到别的框选项上；最坏情况下 Bash 的 `1` 落到计划框会选 auto mode，计划的 `2` 落到 Bash 框会选 don't ask again。
- **选项的降级与更新（R47b 审查后）**：带选项的提问框不给「拒绝」，不想答就在线程回「停」。题目截断、超出上限、无法核对等待时间等导致不给选项时，照 R47a 的读屏核对提供「拒绝」。第一段带选项发送失败时，去掉控件、不保存选项记录，再发同一段文字；「也可以点选项」的提示只随首段选项提供，降级时一并去掉。勾选和改选先保存，接收箱这批事件处理完后统一更新一次消息。全部答完时若 corral 临时出错、答案尚未入队，撤控件并说明选项答案没送，提示在线程写回答；已入队后确认消息发不出去，照普通消息记日志并补发，不重做点击。选项点击核对被拒时明确说明「选项答案没送；要回答请在线程里写」。
- **corral 的 I/O 错误**：在 pony 内把 corral 的 `io` 记为 `corral_io`，照其他 corral 临时错误记日志并跳过这次处理，不当作 pony 自己的存储错误退出。pony 自己的存储、凭证错误仍按原规则处理。
- **提问选项（R47b）**：Claude Code 的 AskUserQuestion 有完整 `status.questions` 时，单选给一排按钮，多选给勾选框和「提交」；选择和提交进度落盘，全部答完前可改选。全部答完后按题号、header 和完整选项名拼成文字，复用 R45 的核对、一次 Esc、空闲队列和回答前缀；不识别屏幕、不在终端里选选项。按钮另核对原实例、轮次、等待状态、题目原文和人工输入，框变了或电脑上处理过就撤掉并说明。未答全时线程文字接管，撤掉按钮；按钮已答全入队时不再接收同题的第二份文字答案。无完整题目或平台无选项能力时保留原文字答法。消息显示各题已选项，完成后撤控件并注明「已答」和时间；更新失败沿用 R47a 退避。
- **按钮（R47a）**：只认 owner、已绑定频道、pony 自己发的确切那条消息和记得的随机按钮号，value 不带 agent、按键或状态。记号、消息、原实例／轮次／等待状态及屏幕快照写入 `state.json`，重启还认得。同一消息的点击共用已用记号，先存盘再走「停」的核对、Esc 和 15 秒确认，重复点和连点不重按；不弹确认框。在 blocked 时发的按钮还核对原 blocked、state_started、last_tool、等待中人工输入，重读屏幕与原文比对，读后再核对状态；发提醒时读不到屏幕就不给按钮，保留文字「停」。只有屏幕不同、状态核对都通过时，提示「画面和发提醒时不一样，没按；要拒绝请在线程回『停』」。working 时发的按钮到同轮 blocked 时照「停」处理，核对实例、轮次和人工输入，不比屏幕，确认「框已拒绝」。轮次已变或结束也不按。被动撤掉写「这一轮已结束」「框没了」「已在电脑上处理」，不写没按；点了被拒才写没按。共享 Esc 入口把同一 agent 同一实例仍有效的按钮一起撤掉，成功写「已在线程里按了 Esc」，失败或结果不明照实说明；直接点击成功仍写「已按：打断／拒绝（时:分）」。更新遇到 not_found、archived、not_member、message_not_found、cant_update_message 直接放弃；其他错误从 2 秒翻倍退避，封顶 5 分钟，首次失败满一天放弃，重启继续原退避，绝不因此重按。更新成功或放弃后丢掉正文、屏幕和完整状态，只留 value、地址、消息 id、used、outcome 及清理所需的 created／updated；所有记号创建 30 天后清理，包括未更新成功的和离线时。
- **按钮的位置**：Needs you 的第一段带「拒绝」；pony 送话后确认新一轮在 working，原线程里发一条「打断」，一轮只发一次。`?` 的原摘要照旧，随后每个本频道可打断的 agent 各发一条具名的频道顶层按钮消息，线程绑定到该 agent；这比设计稿 §3.3 的摘要行内按钮多一条消息，但保证按后「在这个线程接着说」指向正确的 agent。agy、暂停或不在 working/blocked 的不提供按钮。无按钮的平台给「停」的文字用法。
- **配置**：`~/.pony/config.toml`（可用 `PONY_HOME` 指定目录），初次配置由用户写，不含凭证。顶层只认 `corral`、`proxy` 和已登记适配器的段；每段必须有 `owner`、`channels`；`repo` 按 corral 名字一段的写法（ASCII 字母或数字开头，只含字母、数字和 `._-`）；同一家里一个频道只绑一个仓库、一个仓库也只绑一个频道，提醒发到哪才唯一。用频道 ID 不用频道名：改名不影响，也不用为了按名字查频道多要权限；名字由 pony 连上后查出来给 status。没有这个文件就什么都不连。
- **频道内绑定（R40a）**：owner 在未绑定的私有频道里发 `@pony 绑 <仓库名>`，把绑定加进这一家的 `channels`。只认「绑」加一个仓库名，不做解绑、改绑；已绑频道里这句话照旧送给主控。先用适配器查询，只有 `private: Some(true)` 才写；公开频道说明主控回复会带代码和路径、整个工作区可见，请建私有频道；查不到隐私属性也拒绝。仓库名非法、已绑别的频道、当前配置有错、磁盘原文与正在用的不同、写盘失败均在线程说明且不写；重复绑定显示原频道名，查不到才用 ID。不检查 agent 是否存在；成功回「已绑 <仓库>」及同 `?` 写法的主控状态，没在跑就说明。绑定成功后，这条消息的线程就记成 `<仓库>/main` 的线程（主控没在跑也记，R40a2），之后在里面回话带不带 @ 都照线程规则送；绑定时还没有实例号的，第一次送话不算「重开过」。写入保留注释、顺序和其余内容，支持一行数组和 `[[<家>.channels]]`；末尾缺换行时允许补一个换行，冲突检查仍比较原文。其他无法原样保留的格式报 `format_not_preserved`，回复说明格式问题、请手动添加，原文件不动。符号链接、硬链接或对当前用户只读的配置也拒绝，提示手动添加，不替换链接或顺着链接写。候选内容先过原有配置校验，同目录临时文件写好、同步、保留原权限，改名前再检查链接、写权限并比较原文。重读配置或凭证校验失败时禁用绑定，提示先修配置；重读成功才恢复。所有绑定拒绝记 `bind_failed <code>`，错误码经 `safe_code` 过滤，不记配置、路径或原始错误。写完不改内存配置，交给每 2 秒重读及原有重连生效。
- **随改随生效**：运行中每轮检查文件有没有变，变了就重读；新内容有错就继续用旧的，status 报 `config: "invalid"` 和原因；改了 `proxy` 或这一家的段就重连。代理要写在配置里：launchd 起的程序不继承 shell 的环境变量，ureq、tungstenite 也不读 macOS 系统设置里的代理；部署时先试直连，连不上再填 `proxy`。
- **只认 owner**：只处理配置里的 `owner` 发的消息；别人的消息不回、不送、不记内容（日志只记「忽略了一条别人的消息」）。没绑仓库的频道里只认上述绑定命令，@ 机器人说别的回「这个频道没绑仓库。要绑，发 `@pony 绑 <仓库名>`」，不列仓库；绑定写盘成功后才能查该仓库的主控状态，其余没绑仓库的 agent 连 `status` 都不调，一个字都不发到 Slack。
- **路由**：频道顶层 @ 机器人开一段新对话；在这条消息的线程里回，送给线程对应的 agent（整句只有 `?`、「停」或「打断」的除外）。线程里回复带不带 @ 都行；不认识的线程里 @ 就当新对话。只有 `?` 或 `？` 看状态；整句「停」或「打断」停线程对应的 agent，明确跨仓库送话建立的线程也放行。频道顶层停主控，顶层后面只跟一个本频道仓库的 agent 名字时停那个 agent；别的仓库回「只能停本频道仓库的 agent，没按」，像 agent 名但不存在时回「没有 X 这个 agent，没按」，都不转给主控。「停一下，先别提交」或「停 一下」仍是普通话。其余取 @ 之后第一个词：带斜杠的全名只送给绑了频道的仓库，没有这个 agent 就回「没有 ranch/foo 这个 agent，没送」，不转给主控；同仓库的短名送给对应 agent；其余整句送给 `<仓库>/main`，主控没在跑就回「paddock/main 没在跑，没送」。送之前先在线程里回一行 `→ <全名>`；送的就是用户打的字（`corral send <全名> -- <正文>`，不加 `--force`），例外是离线补收和提问框回答开头加一句说明（见本节用户定的第 8、3 条）；空的回一段用法。
- **送不进去时**：先 `corral status`。`idle` 立刻送；`working`、`starting`、`blocked`、暂停中排队，不替人 resume；`unknown` 照送（等不到回复）；不在了不送。`corral send` 的结果：`not_idle` 放回队首；`human_active` 30 秒后再试（不加 `--force`）；`paused` 排着；`not_delivered` 不重送，回「送了但 X 没收到（可能停在菜单或对话框上），没重送」；其他回 corral 的 `error` 和 `message`。排队的话按顺序送，一轮一句。agent 退出了，排着的都不送，在各自线程里说。
- **一轮结束贴回**：一个循环每 2 秒 `ls`、`status`，相邻两轮都是 `idle`、`[state, last_event, last_event_at]` 不变、`turn_started` 和上次处理过的不同，就算这一轮结束，调 `corral reply`。是 pony 送的话开的，就照分段贴回原线程（`no_reply` 带 `interrupted` 说被打断，退出了说没等到回复）；不是 pony 开的，按提醒的规则判断。不用 `wait`：一个循环同时管贴回和提醒，用 `wait` 每段对话要一直开着一个进程。
- **提醒**：主控新回复（这一轮不是 pony 开的、`reply.at` 比记下的新）发在频道顶层，第一段在那儿，其余在它的线程里；这条线程对应这个主控。Needs you（相邻两轮都 `blocked`）只发在该 agent 所在仓库绑定的频道顶层。R44：Claude Code 提问框有 `status.questions` 时按顺序列出所有题目、单选或可多选、字母编号的选项及说明；`truncated:true` 提示「题目不完整，请回电脑看」。其他情况附 `corral read --bytes 4000` 的末尾 20 行，连续空行并成一行、放进代码块、不遮盖；读不到仍发原提醒。R45 末尾说明：提问框在线程写答案就送；其他框回「停」拒绝、批准回电脑，其他话排着；agy 仍回电脑处理。模板见设计稿 §3.8。去重记号（实例、处理过的 `turn_started`、发过的 `reply.at`、提醒过的 `(实例, state_started)`）存在 `state.json`；提问提醒另记实例、state_started 和是否已处理，同一线程连答不重复关框。离开 `blocked` 再进来算新的一次；agent 重开从头记；pony 停着时结束的轮，重启后每个 agent 最多补发最近一条，开头写「（pony 不在线时）」。R48g2：Kimi 前台提问可在线程回答或点选项，后台提问标明后台并等空闲后填写；主、子总计多框时只提示回电脑处理。具体按键、结果核对和旧 corral 降级见本节 Kimi 规则。
- **分段**：不截、不删、不改字，上限由适配器给（Slack 10,000 字）。按行走，认围栏代码块（三个反引号或三个波浪号）；断点先用代码块外的空行、行尾，其次代码块里的行尾（本段末补上收尾的反引号，下一段用同样语言重开），一行超长就硬断；表格尽量整块放。多于一段每段末尾加 `(i/N)`；其余发在同一个线程里。发送失败对半再切（最小 1,000 字），还不行就报出来，不悄悄丢。
- **看状态**：`@pony ?` 只列绑了频道的仓库，这个频道的仓库排在最前。R44：干活、等你、空闲、暂停都带时长，分别用 `turn_started`、`state_started`（缺失时用 pony 首次看到这次 blocked 的时间）、`reply.at`（没有回复用 `state_started`）、`paused_at`；`starting`、`unknown` 保留各自说法。本频道仓库再带标题（去首尾空白和开头转圈符号，最多 40 字，空或只是程序名不显示）、在用的工具；空闲时查 `reply`，带第一行非空文字（最多 60 字），被打断写「上一轮被打断」。别的仓库只显示状态和时长，空闲用已知回复时间、没有则用 `state_started`，不为摘要额外查回复。排着话的加「排着 n 句」。
- **重启后**：`~/.pony/state.json`（0600）由拿着锁的那一份写。线程和 agent 的对应（按 30 天没用删掉；再回就说「这个线程太久没用，对应关系已清掉，请在频道里重新 @ 我」，不猜）、在等回复的对话、排队的话、去重记号、最近处理过的消息 `ts` 都还在；重连时按 `ts` 补收离线期间的话（用户定的第 8 条）。
- **Slack 接法**：Socket Mode，pony 往外连 wss，本机不要公网地址。app 级 token 换临时地址；每个事件先把这条消息记进状态文件再按 `envelope_id` 回执（Slack 要求 3 秒内，最多重发 3 次），按 `ts` 去重；`hello` 里的 `num_connections` 大于 1 说明还有别的连接（另一台机器或没退干净的 pony），status 报 `other_connections`；每几小时一次的 `disconnect` 就重新取地址再连，网络错按 1、2、4…60 秒退避，30 秒 ping、90 秒没消息算断；每次重连重读凭证。只订 `message.channels`、`message.groups`，不订 `app_mention`（同一句 @ 会来两次）。权限只有 `chat:write`、`channels:history`、`groups:history`、`channels:read`、`groups:read`。建议用私有频道：仓库的代码、路径会发进去；机器人要邀请进频道才收得到。
- **Slack 交互（R47a）**：应用打开 `interactivity.is_enabled`；Socket Mode 同时收 `interactive` 信封中的 `block_actions`，独立接收线程先落盘再在 3 秒内回执，核对和按键仍在核心循环。先开 Slack 交互再部署新版；权限和凭证键不增加，页面提示重装才重装，Bot Token 有变时更新本机凭证文件。
- **发消息**：`chat.postMessage` 带 `thread_ts`，正文用 markdown 块，另给一行 `text` 当通知里那句；有按钮时带 actions 块；R47b 每道题用一段题号／短名和一组单选按钮或原生勾选框加提交，超长控件名缩成 75 字以内、正文和送出的选项名保持完整；用 `chat.update` 修改原消息、去掉按钮，两者都只需已有的 `chat:write`。关掉链接预览（免得 Slack 的服务器去抓回复里私有仓库的链接）；要提醒的按用户定的第 1 条 @ 用户。每频道约每秒 1 条，429 照 `Retry-After` 等。

### 常驻、状态、凭证、日志

- `pony run` 前台跑，launchd 用它，调试时也能在终端直接跑。同一个 `PONY_HOME`（默认 `~/.pony`，测试用隔离的）只能有一份：`~/.pony/run/lock` 拿不到就退出 1，launchd 10 秒后再试，等前一份退了自然接上。没有配置文件就记一行日志、退出 0。`pony status` 只查锁、不拿锁。
- 服务：`pony service install|uninstall [--dry-run] [--yes]`，非 macOS 报 `unsupported`。plist 的 `ProgramArguments` 指向 `~/.local/bin/pony run`，`RunAtLoad`，`KeepAlive.SuccessfulExit` 为 false（退出码非 0 才重起）；标准输出、错误写 `~/.pony/logs/launchd.log`，只接 panic。写法照 corral integration：原子写，那里已有不是 pony 写的东西就报 `foreign`、不动。
- `~/.pony/`：`config.toml`、`secrets/<kind>.toml`、`state.json`、`run/`、`logs/`。目录 0700、凭证文件 0600、属于当前用户、是普通文件；不是就不连，报 `secrets_too_open`，拒绝符号链接，每次连之前都查。凭证只放本机，不进仓库、不进 `pony status`、不进日志。不选钥匙串：macOS 按程序授权，pony 每次部署换新程序，人不在电脑前时会卡在弹框；文件加权限检查，和 fence 存 key 一样。
- 日志 `~/.pony/logs/pony.log`，满 1 MiB 轮转留 3 份。记连接变化、路由到哪个 agent、频道 ID、消息 `ts`、corral 和 Slack 的错误码；不记消息和回复正文、任何 token、`Authorization` 头、wss 地址（地址里带一次性的 ticket）。

### 给 paddock 的 `pony status`

- 只读本机文件（配置、`run/status.json`、锁），不联网、不调 corral、不碰 agent，几毫秒，可以每几秒调一次。成功退出 0、一行 JSON；没配置、没在跑、连不上都是 `ok:true` 里的数据，不是错误；只有参数错是 `usage`、退出 2。不输出 token、用户 ID、消息内容。
- 字段：`config`、`config_message`、`service`、`running`、`pid`、`started`、`last_exit`、`chats[]`（`connection`、`since`、`reason`、`message`、`workspace`、`bot`、`other_connections`、`channels[]` 的 `id`、`name`、`private`、`repo`、`problem`）。格式、取值和显示办法见 `docs/CONTRACT.md` 的「`pony status`（R38）」。
- 前端找命令：PATH 上找不到 `pony`、`~/.local/bin/pony` 也没有，就是「未安装」，和找 corral 的办法一样。

### 对 paddock 的影响

- R40a 在频道内新增绑定入口，配置格式和 `pony status` 格式不变，旧版 pony 也认新增的绑定；新频道重读后照常出现在 `channels`，paddock 不用动。
- 只是兼容新增：新命令 `pony status`。corral 的命令、JSON、`~/.corral` 都不变，paddock 现有功能不用动。
- R38b 合并后 paddock 就可以照 CONTRACT 开 P5-147（用户 10-21 定）；R38c 部署之前 PATH 上还没有 `pony`，Settings 显示「未安装」。
- pony 送进去的话在 corral 里是 `last_input_source: "send"`，和 paddock 自己送的一样；两边都遵守 `not_idle`、`human_active`，不会硬送。主控的回复会同时出现在 paddock 收件箱和 Slack 里。

### 实现怎么拆

- R38c 包和外壳：`--version`、`status`、`run` 外壳，配置和凭证的读取、校验、权限检查，单实例锁、状态文件、日志轮转，打包工具把 `bin/pony` 放进版本目录；在隔离的 `PONY_HOME` 里测 status 的各种情况（没配置、配置错、凭证太宽、在跑、没在跑）。部署后 `pony status` 是真命令，没配置时报 `missing`。
- R38d 共用核心：路由、线程表、送话和排队、盯 agent 和提醒、去重、分段、`?`、重启恢复；用内存假适配器和假 corral 测验收 1–5 的逻辑，另加核心源码不出现适配器名的测试。
- R38e Slack 适配器：Socket Mode（代理、回执、重连、`hello` 里的连接数）、4 个 Web API、事件翻译、markdown 块、限频；和 R38d 可以同时做。
- R38f 常驻和上线：`pony service install|uninstall`、部署说明；用户在场时建 Slack 应用、写 `~/.pony`、装服务，实测验收 1–6（含 markdown 块里 `<!channel>` 和长回复的样子、要不要代理、Slack 的通知设置）。
- 每件跑 `cargo test --all-targets`、`cargo clippy --all-targets -- -D warnings`、`cargo fmt --check`。测试不连 Slack、不碰真实 agent：corral 那层用内存假实现，或用工作区编出的 corral 和 `/bin/cat` 这类合成程序，HOME、`CORRAL_HOME`、`PONY_HOME` 都隔离。设计稿 §8 有逐件的依赖和对 paddock 的影响。

来历：`docs/任务/R38-从Slack等聊天软件at着agent开发.md`、`docs/调研/R38a-Slack机器人设计.md`。

## 11. 命令行讨论 swarm（R86，2026-12-31）

用户点名才开。照第四场试验，先让各家独立看材料，再轮流讨论，定期请组长协调。能核对的拿证据，不投票。组长写初稿，各家各挑一处最要紧的错，最后由组长核对改定。讨论不需要主控在场，也不接派活、审查和前端。第一版只做这一种流程，命令和 JSON 见 CONTRACT。

- 和 §10 一样单独成包。在 `crates/swarm` 里通过 PATH 上的 `corral` 公开命令管理 agent，按名字和实例认人。入口放在 `ranch` 里，沿用现有的打包和部署。每场用启动时那份 ranch 另起会话做邮差，标准输入、输出、错误都脱离原终端。开齐并记下实例后就回报开场结果。每人都用 `start --prompt` 送第一句，agy 等在第一句之前可能一直是 starting。开场失败只回收已经开成的实例。
- 目录 `~/.ranch/swarm/<场>/` 只给本人访问。各场单独锁住写入，留言逐条追加，状态文件原子替换，里面记着已经公布到留言板的哪个字节。读者按快照读到这里就停，不拿写锁。开场时先拿写锁，早到的第一条也要等到名单完整才收。邮差另持一把进程退出就释放的锁，读者据此认出 lost，不用靠轮询时间猜，不接管。时间戳用系统时间，限时只数机器醒着的时间。
- 邮差只在叫到时开放一次发言，送前就登记，免得漏掉先于回执到达的留言。明确没有写入才撤回这次机会。停下后再等几秒，没说就往下走，仍能补交。初稿和定稿单独交，改定前在同一次写锁内截止插话、取齐留言。讨论结束只停邮差，解散才逐个关。对照开场记下的实例，已退出或同名重开都跳过。公开的 `send`、`stop` 只按名字接单，紧挨着操作前复查 `status` 仍不能排除两条命令之间恰好同名重开的竞态。
- 点击和滚轮也会更新 `last_human_input`。R100 起，邮差把最近 30 秒有没有人操作过窗口和成员状态分开记。期间照旧不送话，讨论中轮到谁、等谁的规矩不变，分工写不累计本人的空闲时间、不催本人、不切换分支。仅有窗口操作或送话返回 8 时不报 `needs_you`，也不因此告诉组长下一件不能开工。确认框、暂停等问题仍照报。
- 第一轮最多等 8 分钟，过目最多等 4 分钟，各从进入该阶段开始按机器醒着的时间算。短暂的 `needs_you` 不能提前结束第一轮，否则会漏出别家的意见。超时仍收迟到的留言，没交的人不再挡住后面的轮次。讨论时限和最后期限照旧，先到的生效。
- 组长写初稿或改定时空闲满 4 秒还没交，邮差提醒用 `ranch swarm conclude` 交，并从本阶段第一次叫组长时的位置重送留言，改定时也重送初稿。两个阶段各最多重叫 2 次，仍未交就按 `failed` 结束。保留已有初稿，不能拿未经改定的初稿代替结论。
- 用户同意各家免确认、不套沙箱。只读材料、不开子 agent 都靠提示约束，环境变量认人和首轮隔离也只限于命令入口。开场者设了 child-sandbox 就拒绝，启动时保留 corral 的继承检查。paddock 原有调用不用改，新增 agent 只有 `swarm=<场>` 标签，今后可以用 `show --after` 跟读。
- R94 由 paddock 按 `cwd` 和 `task` 区分不同仓库的同号任务。swarm 只原样记下可选的任务编号，不解释编号、不查任务文件，也不给参加者加 `task=` 标签，以免看板把他们当成接了这件活的 agent。

### 结论出来后追问（R91，2027-01-01）

解散前用 `ask` 让原班 agent 接着答，保留各自的会话和整块留言板。先按原实例重查组长和各家，组长和至少两名参加者还在才把问题和新一轮一起公布。各人已有上下文，直接轮流讨论，每人 2 条、最多 10 分钟。第一次叫到时给问题和上一份结论，方便核对哪里要改。组长仍交一份能单独读的完整结论。

状态文件保留第一轮原有的起止时间、结束原因和结论，另记每次追问。这样能直接读旧场，旧版邮差迟到的回执也仍会看到第一轮已结束。对外始终给最近一次改定的结论，追问没谈成也不丢。每轮的真实结果在 `rounds` 里，paddock 现有调用可继续用，P5-271 再按轮次显示初稿、用时和提醒。

每轮的邮差各持一把锁，只主持自己这一轮，写回送信结果时也要核对轮次。上一轮等着通知开场者时，新一轮可以立即开始，也能独立判断邮差是否还在。邮差意外退出后先 `stop` 结束这一轮，有旧结论就能另问一次。

R101 起，讨论、分组和分工写每轮结束时一起记下通知状态，邮差在写锁外等开场原实例可以收信，不限时，解散后也继续等，可能已经写入就不重送。送完只更新自己那一轮，`show` 的 `notice` 只报当前轮，等待中邮差意外退出仍按该轮的锁认出。

### 开场名单（R95，2027-01-01）

同一种 agent 可以开几个，方便用不同模型或强度独立看材料。短名单保留原来的写法，加数量即可。需要逐行指定模型、强度或给 Claude Code 组长单独设置时用 JSON。先校验整份名单再开人。按种类顺序编号，第一个保留原名，留言、点名和 corral 实例都能一一对应。每人记下开场指定的模型和强度，追问时沿用。

swarm 在一处登记各家的启动参数、强度和列模型的办法，供开场和 paddock 查询共用。只有查模型时才直接调那一家的命令，最多等 15 秒。名单不依赖登录状态或模型列表，模型名原样传入。agy 的模型名已带强度，同时给强度时谁优先还没试清楚，先不单选强度。

参加者增至 2 到 10 人，组长另计。为让大场有更多人开口再协调或收场，两处间隔都按开场人数的一半向上取整，至少 3。中途有人退出和追问时都不重算。仍一次叫一人，过目限时仍是 4 分钟。

追问保留旧结论，通知开场者要按邮差自己那一轮的结果说明有没有谈成，以免下一轮已经开始时误报。把像选项的问题和只给现有场号的写法当作用法错误，避免误开追问。

### 什么题配什么人（R96，2027-01-01）

主控根据题目建议名单，附一句理由，用户在 paddock 点 Start 才开场。试过的场次少，`guide` 只给主控一份配人的参考，不自动选人或限制模型和强度。说明单独写成 Markdown 编进程序，查阅时不用读用户目录或联网。

真开的三场里有两场，参加者用 `say --help` 查用法，白白用掉一次发言。现在各子命令先看末尾的帮助参数，再处理正文，避免查用法时发言或开场。标准输入仍只当正文。点名时保留名字里的编号，忽略末尾的连字符和 Markdown 强调用的下划线，避免漏叫或叫错人。同一种可以开几人，追问按人数算，提示也用「名」。短名单用「数量」说明错在哪，免得用户去找没写过的 `count`。

### 一场分组讨论（R97，2027-01-01）

几十人挤在同一块板上轮流说，等得久，也很难逐条核对。超过 10 人后，按每组约 5 人分，先把同一种排在一起，再轮流分给各组，让各组有不同的视角。同组名字从头编号。预览和开场共用一份分法。保留 kinds 的 max，另给 grouped_max，旧 paddock 仍只开单组，分组界面由 P5-279 接。

仍是同一个场号、一个邮差进程，只通知一次开场者。总组长先开，开成就公布带全名单的总览。每组依次开自己的成员，各组并行，便于边开边看，也限制同时启动的数量。等正在开的实例都登记完，才能按实例解散。分组场的总览另存为 grouped.json，让旧版列场时跳过，场号目录仍能防止新旧版本重号。

各组用原来的讨论流程。命令按身份和目标板检查读写权限，首轮仍隔离。组长会沿用各组组长的实例，能带着原来的上下文核对分歧。把谈成的各组结论原样贴到新板上，总组长只看这块板，先列分歧，再按原流程主持、写稿、请各组过目和改定。只有一份结论时直接采用，缺组由程序注明，以免读者误以为所有组都认同。组长会上代表不足两人时仍有各组原文供总组长汇总。

### 组长会再问和整场追问（R97b，2027-01-01）

组长能当场核对的就在会上问。需要组员重新查证时，总组长自己决定让该组再谈，只把问题带回去，以免别组的结论影响组员。会上的发言机会和等待一起登记。组长回本组期间邮差只主持这一组，谈完把结果贴回组长会，再叫总组长，避免一个实例同时在两块板上被叫。等待不占开会时间。整场停下或总组长退出也停下再谈的组，保留旧结论。

会上找不到的材料可问提建议的主控，需要拿主意的由它转问用户。主控可能和开场者不同，单独记开场时的实例，免得送给同名重开的 agent。没有它就等用户。等满五分钟继续谈，允许在改定前补答，兼顾进度和迟到的材料。由程序列出仍没答的问题，避免总结论漏掉前提。回答和结论都不代表用户批准。

整场追问沿用原来那块组长会的板和原班代表，按整场轮次认邮差、留总结论和通知开场者。每组再谈一次、往上问三次的限额跟着各自的板走，避免每次追问都重复消耗额度。R97 的场缺省为没问过。各组初次讨论期间单独跟踪总组长，组内出错只结束本组，其他组仍能谈完。只有一组谈成时直接采用，无需总组长在场。

paddock 可从 `kinds` 的 `advisor` 判断开场能否带主控，从分组总览的 `questions` 判断能否答题。已有调用兼容，界面由 P5-279b 接。

### 分工写代码（R92、R98、R98b、R99，2027-01-02）

主控预先建好结果分支和 worktree，只带任务、上限和可选的组长配置开场。组长看任务副本和代码后自己拆，按 guide 选人，自己不写代码。每场都等用户看过分法、点了同意才开工，之前只开组长，不建写的人的目录，不计时。只有用户能批准、拒绝和改上限，开场者和组长都不能代点。用递增的编号核对当前请求，避免批准旧版。

默认最多 4 人写、60 分钟，组长另计，人数最多 10。上限内组长可以加人、加活、放弃和换人。超过上限整批拒收，组长另提请求，等的时候照常做。用户调够两项也算同意加上限，调低不赶人。剩 10 分钟提醒组长一次，加时后重算。只算机器醒着的时间。人的去留、活的变更和用户决定都在留言板留记录。

沿用一块留言板、原实例身份、一个邮差和同一把写锁，状态另存 `build2.json`，与 R92 的 `build.json` 分开，新旧两版列场时都跳过对方的分工场。名单与活分开记。一个人有能做的活才开 agent，按编号一次做一件，交了也要等收下。每件都从最新结果另开分支，复用这个人的目录。换分支前要在这一轮查到本人空闲，信箱已空，目录也干净。等回执的信仍占着信箱，这样放弃时能先通知本人停手，把改动提交到旧分支。出错停下或需要人处理时，下一件先等着，记下原因并告诉组长一次。没提交的路径只报前 10 个和总数，免得通知太长堵住信箱。换人从头开新分支，把这件活历次分支和对应目录都告诉接手的人。分支和路径遇到重名往后找，保留原物。人退出时未交的活重新等分派，已交的仍能收，退回时再改成没人做。前面的活没收下，后面继续等组长安排。

组长给的文件清单只作提示。写的人按需要在改之前用 claim 登记仓库根目录起算的文件，新文件也能登记。场内写锁保证一批全成或全不成，同一文件只归一件活。重复登记自己已有的算成功。没人占的文件若在结果分支上有尚未合入的改动，先把结果合进自己的分支。用 release 放开没用上的文件，分支、暂存区或工作目录已有改动就拒绝。交活和退回都保留登记，收下、放弃、变回没人做或停场时清空。

交活和收下时核对分支、工作区和新提交。交活时从与结果分支的共同祖先比到本件提交，排除从结果带来的改动，改名算旧名和新名。漏登的无人占用就补登，有人占用就拒收并记下等待，保留原提交。按交活顺序把核过的提交合进结果分支。合并前记下原位置，冲突撤销并自动退回，不占组长两次退回的次数。第三次退回拒收，组长换人或放弃。收下的永远不退，修正另加一件，最后由组长统一检查、交四节结论。

登记或交活遇到占用，按占用的那件把文件并入原来的等待。登记成功或因需要先合入结果被拒，都保留原来的等待。文件放开时只移除对该文件的等待，通知所有等待者先合入结果再登记，谁先登记归谁，不排队。本件交活成功、收下、放弃或变回没人做时清空等待。等文件与点名等回话分开记，等文件不限十分钟，停下来不催也不记 stuck。几件活互相等成环，通知组长一次，列明谁在等谁的哪个文件，由组长协调放开、换人、放弃或另派。

只投递点名的留言和各人要处理的事。组长还没报分法、有能开工的活没人做、派了人却因故不能开工、有活卡住、停下的人仍互等文件、有交活待看或该统一检查时，每空闲满一分钟重送当前任务，最多两次。文件互等的首次通知不看忙闲，后续催活时排除正在忙（thinking）的人，剩下的人仍成环才催。都停下后仍互等就接着催。有人卡住、互等或有交活待看时，另有没人做或不能开工的活，也在同一封信里提醒一件。不能开工和卡住的带上原因。派的人已恢复忙碌时，下一件的旧原因不催组长，留到开工才清掉，避免反复催本人提交。等用户答复加上限时，没派人的活不催，待看的交活照常催。等用户看分法或等 consult 回答时不催。点名等回话最多缓催十分钟。成功执行分工命令就重新计数。两次后仍停下或出错停下记 stuck，每次卡住只通知开场者一次，保留现场等组长继续。组长和写的人各从自己的启动回执开始算，满 30 秒仍在 starting 才标 needs_you，提醒开场者一次。

到点或叫停关闭相应实例，未收的现场保留。邮差丢失后只能先停场，撤销未完成的合并，再解散。解散时按实际提交是否已合入逐一清理分支，目录还须干净。主仓库和结果 worktree 都不清理。不套沙箱，开场和结束对比主仓库的 HEAD 和未提交路径，只报多出改动，不归因。

这次分工写不兼容旧开场和输出，尚无旧场要迁。paddock 改看 kinds.build，去掉拆法输入和预检，按场号和 ask.n 提醒用户。双方缺少对应字段就禁用分工写，安装顺序不限。讨论、分组、追问不变。

R99 在每件活的状态变化时，按墙上时钟记下每段的成员、开工、交活和结束时间及结果，退回重写另起一段，卡住再恢复仍算同一段。分工场的 `show` 兼容新增 `parts[].runs` 供 paddock 画时间线，解散后保留，旧场没有记录就给空列表。
