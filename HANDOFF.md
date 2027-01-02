# 交接

本文件只记照着执行的事实：本机和 5090 装的是哪一版、怎么退回，机器和环境的长期事实，还没派的草稿，已知没修的问题。只在这些变了时更新。

- 会话经过、待定的事、约定和经验由 cairn 记（接续摘要、项目的账、经验），开局自动注入；这里不重复。
- 设计和理由在 `docs/DESIGN.md`，公开格式在 `docs/CONTRACT.md`，每件活的经过在 `docs/任务/`。
- 2026-10-22 之前的版本（每版部署经过、R1–R40 的进度流水）在 git 历史里：`git log -p -- HANDOFF.md`。

## 本机安装

- 现装：四个链接（`corral`、`ranch`、`fence`、`pony`）都指 `versions/c1ff65c`（2027-01-02，R101，swarm 一场结束后一直等到能通知开场的 agent，`show` 顶层多 `notice`，看得出送到没有；只有 ranch 程序变了，技能没变，pony 没重启）。共用 helper 仍指 `versions/394d74b/bin/corral`（这一版没改钩子，不用换），所以 `394d74b` 目录不能删。退回：先看 `ranch swarm ls`，有场在跑就等它结束（讨论也算），再跑 `~/.local/share/ranch/versions/c1ff65c/bin/ranch deploy 6e6a947`，helper 不用动。部署记录在 `~/.local/share/ranch/deploys.jsonl`。
- 上一版 `6e6a947`（2027-01-02，R99 + R100，swarm 分工写的每件活记下每一段谁写的、几点到几点（`show` 的 `parts[].runs`），用户点过窗口不再误报 Needs you；只有 ranch 程序变了，技能没变，pony 没重启）。
- 上一版 `0c5e7e6`（2027-01-02，R98 + R98b + R98c，swarm 分工写放开：组长到场后自己拆、用户点同意才动手、中途能加活加人、改文件前先登记；`kinds` 的 `build_max` 换成 `build`；派活技能第 9 节和 `ranch swarm guide` 跟着改；只有 ranch 程序和派活技能变了，pony 没重启）。第一场真的分工写 `270102-1` 用的是这一版。再往前退到 `7169b02` 时，先 `ranch swarm close` 解散分工的场（旧版看不见），派活技能会一起换回旧的。
- 上一版 `7169b02`（2027-01-01，R92 + R92b，swarm 分工写代码第一版：加 `ranch swarm build` 和 `--check`，`kinds` 多 `build_max`；派活技能加第 9 节；只有 ranch 程序和派活技能变了，pony 没重启）。没开过真场。再往前退到 `49da0c0` 时，旧版看不见分工的场，也要先解散。
- 上一版 `49da0c0`（2027-01-01，R97b，分组的场里总组长能让某一组再谈、能问主控或用户，整场能追问，加 `ranch swarm consult`、`answer` 和 `start --advisor`；只有 ranch 程序变了）。
- 上一版 `1ee5e2c`（2027-01-01，R97，swarm 11 到 30 人自动分组、组长开会、交一份总结论，加 `ranch swarm plan`，`kinds` 多 `grouped_max`；只有 ranch 程序变了，技能没变，pony 没重启）。再往前退到 `870248e` 时，旧版看不见分组的场，也要先解散。
- 再上一版 `870248e`（2027-01-01，R96，加 `ranch swarm guide` 说明什么题配什么人，`say --help` 不再被当成留言，`@codex-请看` 叫得到人；只有 ranch 程序变了，技能没变，pony 没重启）。
- 再上一版 `8fd9b89`（2027-01-01，R95，swarm 开场名单能定种类、模型、强度、几个，pi、omp 能参加，加 `ranch swarm kinds`、`models`；只有 ranch 程序变了，技能没变，pony 没重启）。
- 再上一版 `0b13d69`（2027-01-01，R91，加 `ranch swarm ask`：结论出来后追问，`show`、`ls` 带 `round`；只有 ranch 程序变了，技能没变，pony 没重启）。再往前退到 `251a19d` 时，先用新版 `ranch swarm close` 解散追问过的场，旧版解散会丢追问记录。
- 再上一版 `251a19d`（12-31，R94，`ranch swarm start` 可用 `--task` 记下任务编号，`show`、`ls` 带回 `task`，`ls` 带 `cwd`；只有 ranch 程序变了，技能没变，pony 没重启）。
- 再上一版 `ff8d3c5`（12-31，R86，加 `ranch swarm`：几家 agent 在留言板上轮流讨论、组长写结论，数据在 `~/.ranch/swarm/`；只有 ranch 程序变了，技能没变，pony 没重启）。再往前退到 `c318711` 时，有没解散的场要先 `ranch swarm close`，旧版没有这个命令。
- 再上一版 `c318711`（12-29，R85，派活技能五处小改：没把握的要求写「试一次不行就记下」、同一个问题第二次停下来先问用户、按风险拆任务、比 main 上原来差的算必须改、审查结论加两行、路由拿不准时记分数；只有 ranch 程序变了，三份 corral-dispatch 技能已重装，pony 没重启）。
- 再上一版 `3ab8ab1`（12-28，R84，派活技能要求派之前补查没读技能就写的任务书，项目模板改成写正文之前先加载技能；只有 ranch 程序变了，三份 corral-dispatch 技能已重装，pony 没重启）。
- 再上一版 `5676dd5`（12-28，R83，`corral transcript` 给出六家 agent 当前在用的 `model`、`effort`；只有 corral 程序变了，技能、插件没变，pony 没重启）。
- 再上一版 `1cb9fbd`（12-27，R81，派活技能要求任务书点名要测的情况最多 5 种、审查结论固定写「超出预算的验证」；只有 ranch 程序变了，三份 corral-dispatch 技能已重装，pony 没重启）。
- 再上一版 `1d07baa`（12-27，R80，`corral transcript` 能读 canter 的整段会话，给 canter 送话不再误报；只有 corral 程序变了，pony 没重启）。
- 再上一版 `e7d423f`（12-27，R78 + R79，`corral transcript` 能读 agy 的整段会话，给 agy 送话不再误报，Codex 改文件失败不给行数；agy 被打断后报 `idle`、`interrupted:true`；只有 corral 程序变了，pony 没重启）。
- 再上一版 `030ee83`（12-27，R77，`corral transcript` 读 omp 新写法的改文件有文件名、行数和改动，一次改几个文件分几条；只有 corral 程序变了，pony 没重启）。
- 再上一版 `67d849c`（12-27，R76，`corral transcript` 能读 omp 的整段会话，给 omp 送 `!`、`/`、`$` 命令改报 `confirmed:false`；只有 corral 程序变了，pony 没重启）。
- 再上一版 `d0320b7`（12-27，R75，给 pi 送带制表符的话不再误报没送到，送 `!`、`/` 命令改报 `confirmed:false`，`supports` 加 `steer`；只有 corral 程序变了，pony 没重启）。
- 再上一版 `2f03ee7`（12-27，R74，`corral transcript` 能读 pi 的整段会话；只有 corral 程序变了，pony 没重启）。
- 再上一版 `803c139`（12-27，R73，`corral transcript` 能读 Codex 的整段会话；只有 corral 程序变了，pony 没重启）。
- 再上一版 `bdee4ff`（12-27，R72，`corral send` 给 Claude Code 不再误报没送到或混了草稿，`last_input_source` 不再把送的长话标成 `agent`；只有 corral 程序变了，pony 没重启）。
- 再上一版 `ca1c45c`（12-27，R71，加只读命令 `corral transcript` 读 Claude Code 的整段会话，`corral status`、`wait` 加字段 `supports`；只有 corral 程序变了，pony 没重启）。
- 再上一版 `73fb828`（12-26，R70，派活技能收紧交叉审查和返工；只有 ranch 程序变了，三份 corral-dispatch 技能已重装，pony 没重启）。
- 上一版 `394d74b`（12-26，R68，加只读命令 `corral quota`，查 Claude、Codex、agy 各用了多少额度，存在 `~/.corral/.quota/`；共用 helper 是那次一起换的，旧 helper 存不了 Claude 的额度）。那次部署前已开着的 Claude 要重开才会存额度。
- 再上一版 `ac82ce7`（12-26，R67，派活技能写明开 agent 都带 `--label task=<编号>`，开主控带 `--label role=controller`；只有 ranch 程序变了，三份 corral-dispatch 技能已重装，pony 没重启）。
- 上一版 `1f51ca6`（12-26，R63，`corral status`、`wait` 加只读字段 `failure`，给出 agent 出错停下的原因；Codex、pi、omp 也认得出出错停下；只有 corral 程序变了，技能、插件没变，pony 没重启）。那次部署前已在跑的 canter 要重开或 `corral upgrade` 才有出错原因。
- 上一版 `b1b4b8c`（12-26，R62，共用 helper 指的程序没了时，`ranch deploy` 和 `corral start` 都会换好，没断的不动；corral、ranch 程序变了，技能、插件没变，pony 没重启）。
- 上一版 `02d2060`（12-26，R61，加只读命令 `corral history`，查最近 24 小时每个 agent 的状态段，停掉的存在 `~/.corral/.history/`；只有 corral 程序变了，技能、插件没变，pony 没重启）。
- 上一版 `b2f6477`（12-26，R60，`corral ls`、`corral status` 加只读字段 `started_by`，给出是哪个 agent 开的；只有 corral 程序变了，技能、插件没变，pony 没重启）。那次部署后新开的 agent 才有这条记录，之前开的是 `null`。
- 上一版 `c21fb1f`（12-12，R59，corral 给配了 UserPromptSubmit 钩子的 canter 送话不再误报 not_delivered；只有 corral 程序变了，pony 没重启）。修好的翻译跑在每个 agent 的 pen 里：那次部署前已在跑的 canter 要重开或 `corral upgrade` 才生效。
- 上一版 `42f3477`（11-23，corral 技能 description 删掉 "even if you are Claude Code or Codex yourself"：agy 拒收这种措辞，报 429；只有 corral 程序变了，三份 corral 技能已重装，pony 没重启）。
- 上一版 `b02679a`（11-11，R58，pony 在 Slack 上回答 canter 的提问框、给批准框「允许这一次」和计划批准；corral 加 `corral answer`；corral、pony 程序变了，技能没变，pony 已重启）。Slack 应用已打开交互（Interactivity）。共用 helper 指 `versions/0f7cd08/bin/corral`（R58 没改钩子，不用换）。canter 要用新版 pen（部署后新开，或 `corral upgrade`）才能在 Slack 上答；旧 pen 的 canter，pony 照旧说「请回电脑处理」。canter 主控的频道还没绑（`#canter` 绑的 canter 仓库主控是 Claude Code）。退回：`~/.local/share/ranch/versions/b02679a/bin/ranch deploy 0f7cd08`。部署记录在 `~/.local/share/ranch/deploys.jsonl`。
- 再上一版 `0f7cd08`（11-11，R57e，canter 干活时经公开接口插话）。再上一版 `864d900`（11-09，R57b，`corral send --steer` 干活时插话）、`d20e05f`（11-03，R56 后续：技能说明改成 canter `--yolo` 不套自带沙箱）、`5f065af`（11-03，R56b + R56c，corral、pony、派活表接 canter）、`f4a9a29`（10-28，R55，派活技能要求 `corral start` 单独一条运行）、`2867360`（10-25，R51 + R52，`corral stop` 与 `ls` 用 stop.lock 协调；部署前已在跑的 agent 仍用旧 pen，对它们 stop 和 ls 同时跑仍可能丢退出记录）、`78cdf10`（10-24，R48g2，pony 在 Slack 上回答 Kimi 的提问框、批准框）、`25b4598`（10-24，R48f，Kimi 能套 `dev` 墙）、`03c265e`（10-24，R50b，`corral terminal-colors`）、`8a6b239`（10-24，R48e）、`5abf1f8`（10-24，R48d，Kimi 进派活表、题目给 pony）、`0232198`（10-24，R48c，Kimi 基本接入；本机 `~/.kimi-code/config.toml` 装了 corral 的标记块）、再上一版 `dd4d661`（10-23，R47c + R47d）、`dd02e36`（R47c）、`a04f7dd`（R47a + R47b）。本机派活表写了 `kimi` 的段时，退到 R48d 之前要先删掉这些段（见 CONTRACT）。再往前退回用 `versions/b02679a/bin/ranch deploy <版本>`，它会按程序内容列出要做的事；helper 退到 R47c（`dd02e36`）之前时，pony 拿不到原始命令，只是不给 Bash 的「允许」按钮，一般不用退 helper；退到 R43（`2d63ee1`）之前的版本时，helper 要另外用旧版 corral 对一个 `/bin/cat` 测试 agent 做 `corral upgrade`。
- 旧版本目录按规矩都保留、不删。但 12-26 13:27 发现只剩 `b2f6477` 和 `c21fb1f`（之后新装了 `02d2060`、`b1b4b8c`、`1f51ca6`、`ac82ce7`、`394d74b`、`73fb828`），更早的都没了，谁删的没查到。下面和上面写的退回办法，凡是要用更早版本的，都要先从那个提交重新打包。helper 指着的版本被删时，所有在跑的 agent 报不了状态（钩子报 `helper: No such file or directory`），新开任意一个 agent 就会自动换好（R62），也可以照下面「共用的 helper」那条手动换，不用重开 agent。
- 技能：corral 技能（`corral install-skills`）和 corral-dispatch 技能（`ranch dispatch install-skills`）装在 `~/.claude/skills/`、`~/.agents/skills/`、`~/.gemini/config/skills/`；技能内容编进程序，改技能要先打新版本再重装。
- 全局插件：amp 在 `~/.config/amp/plugins/corral.ts`；agy 在 `~/.gemini/config/plugins/corral/`。两个 `integration status` 都是 same。
- pony：launchd 用户服务 `local.ranch.pony`（`~/Library/LaunchAgents/local.ranch.pony.plist`）；配置和凭证在 `~/.pony`（目录 0700、凭证 0600），直连 Slack 不用代理；工作区里只有用户一人；绑了哪些频道看 `pony status`。
- `~/.fence/local.toml`（10-19 用户同意、主控写）：放行 IP Guardian 的 4 个查 IP 网站，允许读 `~/.ip_guardian_bin`、`~/.ip_guardian_allowed`；不写的话墙里的 codex、claude 会被 IP Guardian 拦下（退出码 1）。

## 部署时要记得

- 部署由用户在普通终端里跑 `~/.local/share/ranch/versions/<新版本>/bin/ranch deploy <新版本>`；主控先跑 `--dry-run` 给用户看计划，事后核对链接、`deploys.jsonl`、`pony status`。
- 共用的 `~/.corral/.runtime/helper` 指 `versions/394d74b/bin/corral`（12-26 随 `corral upgrade` 换），`ranch deploy` 不会跟着换。改了钩子代码（`hooks.rs`）或 Claude 额度存数（`agents/quota/claude.rs`）的版本要换：部署后在普通终端跑 `corral start ranch/test-helper --label role=test -- /bin/cat`、`corral upgrade ranch/test-helper`、`corral stop ranch/test-helper`，不动用户的 agent。
- 部署前起的 pen 还是旧版，只对新开的 agent 生效；没跑过 `corral upgrade --all`。
- pony 换程序要 `kickstart`、plist 变了要 `pony service install --yes`：`ranch deploy` 会自己判断、自己做。它在重装服务时如果被 Ctrl-C 打断，重跑不会自动把服务装回来，要手动跑目标版本的 `pony service install --yes`。
- fence 用的 node 是 `~/.nvm/versions/node/v24.13.1/bin/node`，这个版本不能卸；srt 0.0.80。
- 打包时主仓库有未跟踪的草稿，`BUILD.txt` 会记成 `working-tree: modified`，程序和提交一致。

## 5090（用户的 Linux 实测机器，主机名不进仓库）

- 代码在 `~/Develop/ranch`，在 main 上（远端设了 `receive.denyCurrentBranch updateInstead`，本机 `git push <host>:~/Develop/ranch main` 过去）。装的是 `versions/5de4583/`（R14，程序同 9683ab4）；代码已推到 R16 之后，R16 只改测试，没重新打包。退回：链接切回 `versions/53fe6fc/bin/`，重跑两份 `install-skills`。没装 cairn。
- 那台机器上只用 pi、omp，不跑 Claude Code、Codex，主控（Claude Code）经 ssh 去敲命令也不行（用户 10-19）；那边的活交给那台机器上的 pi、omp。
- 经非交互 ssh 装技能要先把 `~/.local/bin` 加进 PATH，否则 corral 技能会写成「corral 没装」。

## 仓库

- `origin` = `github.com/firegnu/ranch`（public，不加许可证）。`.gitleaks.toml` 只放行 ureq 的公开测试私钥。
- 前端 paddock 只调用 `corral`、`ranch`、`pony` 命令，进度看 paddock 的 HANDOFF。

## 还没派的草稿

- swarm 后面几张（文件在 `docs/任务/`），顺序用户 2027-01-01 定（R91、R95、R96、R97、R97b 已装，分组的场真开过两场，都是 11 个人：`270101-5` 走通了，`270101-6` 往下再问、问用户、整场追问也都成了；问主控、过期后补答、总组长出错、30 个人没试过）（R92 分工写代码、R92b 派活技能讲分工写 2027-01-01 已装，派活技能也一起装了）：2027-01-02 改：R98 分工写放开、组长自己拆（已装，格式见 `docs/CONTRACT.md`）→ R98b 登记文件（已装）→ R98c 改技能文字（已装），三件 2027-01-02 一起装好；等 paddock 的 P5-274b、P5-274c 装好，开第一场真的分工写；第一场真的 `270102-1` 已跑通（3 个人 6 件，没有退回）；接着 R99 记下每件活的时间、R100 去掉用户点过窗口的误报（2027-01-02 一起装了），paddock 的时间线 P5-283 已装；R101 结束通知一直等到送达、`show` 加 `notice`（2027-01-02 已装，paddock 的 P5-286 可以做了）；R93 只剩验收员，开过真场再定 → R87 swarm 技能其余部分 → 游戏 R88、R89；R90 先不排，用户说要再做。都改 `crates/swarm`，前一件合并了后一件才动手。paddock 那边 P5-279、P5-279b 分组的界面已装，P5-274 等 R92。
- `docs/任务/R64-corral认出正在自动重试.md`：能看出 agent 正在自动重试；R63 已部署，做不做等用户定。
- `docs/任务/R65-codex子代理发话算成主会话新输入.md`：用户切到 Codex 子代理里发话，会清掉主会话的出错原因；R63 已部署，做不做等用户定。
- `docs/任务/R66-看标题认出codex子代理的批准框.md`：没关批准的 Codex，主会话停了、子代理的批准框还开着时，发话可能误点同意（老问题）；R63 已部署，做不做等用户定。
- `docs/任务/R39-pony后续想法.md`：pony 后续各条，按档排好，各条写了什么时候再做；手机上答确认框那条已由 R46、R47a–R47d 做完。
- `docs/任务/R40b-pony-setup新机器一条命令装好.md`：新机器上 `pony setup`，要给别的机器装 pony 时再做。
- `docs/任务/R17c-Linux上验sandbox.md`：5090 上验 sandbox，暂缓（用户 10-19：「先不做R17c了，先把全部的在macos上跑通」）。
- `docs/任务/R17-agent放进sandbox.md`：sandbox 的总任务书，R17a、R17b 已做完，剩 R17c。
- `docs/任务/R57d-corral区分插话和新一轮.md`、`docs/任务/R57c-pony干活时插话.md`：在 Slack 上插话，搁置（用户 11-09 选「停在 R57b+paddock」）；要做时先 R57d，部署后再 R57c。

## 已知没修的（不主动追，碰到再看）

- srt：文件拦截日志会漏条（Codex、pi 写主仓库被拦没进 `fence denials`，只在终端可见）；Codex 要开 `enableWeakerNetworkIsolation`；Claude Code 要读 `~/Library/Keychains`；worktree 提交成功但报 `packed-refs.lock` 被拒，原因没查清；Linux 上墙里的 unix socket 只能全拦（R17c 时再定）。
- `~/.cache` 是指向 HOME 外的符号链接时，墙里连临时目录都建不了（R20 审查；用户的不是链接）。
- R18：旧运行的慢 `child-sandbox` 设定请求遇到同名重开，复核和写入之间还剩很小的窗口（CONTRACT 写明了）。
- corral 对 Codex 在同一轮里会短暂报 idle，派活时提醒会提前到。
- `send --steer`（R57b 审查）：插话等空隙时，接入窗口里终端自动发的回报（如切窗格时的焦点事件）也会让它放弃、留草稿，不会误按；在 paddock 里看着 agent 切窗格时会多留草稿。改法见 `docs/任务/R57b-审查.md` 第二轮复核第 1 条。pen 用系统时钟控制输入间隔，时钟往回调时排队的输入会停住（复核第 3 条，旧问题）。
- pony 没接插话（R57c 搁置）：有人用 `send --steer`（主控、终端、paddock 回复框）插进 pony 正在跟踪的一轮时，插话会刷新 `turn_started`，pony 可能把回复贴错线程、贴两遍或漏贴，旧的「打断」按钮可能报「已经开了新的一轮」不按。不会误按危险操作。canter 的插话（R57e）不开新轮、不刷新 `turn_started`，不受这条影响。
- pony 答 canter（R58）：用 apply_patch 改文件的模型（canter `apply_patch_models`），改文件框在 Slack 上只给「拒绝」；canter 子 agent 的框照旧「回电脑处理」；Slack 真机验收不专门做（用户 11-11：先接入，实际用到有问题再修）。
- 全套测试偶有 1 个失败、再跑就过：hook 协议测试等合成 agent 写参数文件超时（R17b 见过一次，没复现，原因未查明；最像 `protocol.rs` 的 `injected_hooks_use_the_namespace_entry_and_adapter_arguments_are_preserved`，R54 在它的等待处加了诊断，再失败时断言信息里有 status、read、pen.log，照这些查）。
- `crates/corral/tests/protocol.rs` 的 `pi_send_prefers_a_matching_input_even_for_a_slash_prefix` 偶发失败（2027-01-01 R91 审查时见过一次，`confirmed` 是 `false`，当时另有 agent 在跑；接着全套重跑就过，原因没查明）。
- `tests/kimi.rs` 的 `prompt_waits_for_the_editor_and_keeps_a_leading_dash`、`stop_waits_for_the_kimi_command_tree_and_leaves_unrelated_processes_alive` 偶发失败（12-26 各见过一次，都是机器忙时，单独跑 3 次都过；前一条 2027-01-01 R95、R96 审查时各又见一次，都是把全套拆成两组同时跑的时候，单独重跑就过）：测试等文件出现就读，可能读到还没写内容的空文件。
- `corral history`（R61 审查第 3、4 条）：每次存档都要把 `.history` 里全部旧存档读一遍，存档特别多时 `ls` 清理和同名重开变慢（300 份、每份 1000 段时约 0.1 秒）；磁盘写满时会留下不会自动删的 `.tmp` 小文件。改法见 `docs/任务/R61-审查.md`。
- agy 的已知限制见 DESIGN §7「接入 agy」。
- agy 打断认的是它屏幕上那行 `⎿  Interrupted · What should Antigravity CLI do instead?`（R79）。agy 升级后先用真的 agy 打断一次看认不认得出；认不出就一直是 `working`。
- agy 查状态时要锁 `events`（R79 交叉审查，没修，很少见）：正拿着锁的 `corral` 被 `corral pause` 或 Ctrl-Z 冻住时，查这个 agy 的 `status`、`wait` 和所有 `history` 会一直等，恢复那个进程就好。
- Kimi（R48g2 审查，可以不改的）：Kimi 子 agent 的 wire 每次 `status` 都从头读（8 个 8 MB 时约 38 ms）；子框和主框同时开、子框先关后，主框不重发提醒，仍停在「回电脑处理」。Kimi 的按键和框的行为照 2.3.1 摸的，Kimi 升级后要重新核对（见 `docs/调研/R48g-Kimi提问和批准框.md`）。
- 套墙的 Kimi（R48f 审查）：墙内能读写所有 Kimi 会话（含批准记录、定时任务），墙外恢复时会生效，套过墙的会话不要在墙外直接恢复；`server.token`、`device_id`、`credentials/mcp/`、别的项目的会话墙里可读；种类数据不支持 `deny_read`。要隔离另开任务。
- `corral transcript`（R71 审查）：每翻一页都从文件末尾重新往前找，会话特别长时越往前越慢（165 MB 的翻到最前面一页 1.3 秒，33 MB 上下最慢约 0.1 秒）。
- `last_input_source`（R72 审查）：用 `--steer` 连着插两句话，第二句可能标成 `agent`（看代码发现，没实测）；R72 之前的版本启动的 agent，用 `--steer` 插带制表符的话也可能标错，重开就好。都不影响送达。
- 偶发失败的测试（R73）：`history::segments_since_replay_and_archive_only_the_public_fields` 在全套测试里失败过一次（`tests/protocol/history.rs:126`，放掉锁后 `ls` 仍有一项 `starting:true`），主控连过 7 次，原因没查清。再出现就单独查。
- 给 pi 送 `!`、`/` 命令（R75）：pi 执行了也不报输入事件，所以只报 `confirmed:false`；碰上 pi 正开着菜单、真没收到时也是这个结果，分不出来。
- omp 的 `edit`：设置里能换成别的写法（`patch`、`hashline`、`apply_patch` 等），`corral transcript` 只认旧写法和现在默认的写法（R77），别的可能缺文件名和行数，没实测。omp 升级后先用真的 omp 试一次改文件。
- `corral transcript` 读 canter 要 `998b8eb` 或更新的 canter（`canter-session.json` 里有 `transcriptPath`），旧版开的报 `transcript_unreadable`，要重开；5090 和 gcp 上的 canter 还是旧版。用技能命令送的话只看得到后面的文字，技能名不在 canter 的约定里（12-27 问过 canter/main，还没回）。不认识或没打全的 `/` 命令会留在 canter 输入框里，之后送的话会接在后面。
- omp 干活时用 `--steer` 送 `$` 命令（R76 审查）：仍误报 `not_delivered`；`!`、`/` 命令在写入前就被拒绝（`usage`），不受影响。
- swarm 追问可能漏送用户插的话（用户 2027-01-01 说暂时先不修）：上一轮追问没谈成或被停掉时，用户那一轮插的话可能有人还没收到；再追问时 `postman.rs` 的 `ask` 把每个人的已读位置推到板尾，只另送上一份结论，那几句不会再送，留言板上原话还在。读代码看出来的，没复现，也没实际碰到过。`270101-4` 建议的改法：补送上次定稿以后、没谈成的轮次里用户和开场者的话，标明是历史补充。
- swarm 各家自带的记忆没有都关（用户 2027-01-01 说暂时先不修）：开场只关了 cairn（`CAIRN_DISABLE=1`）和 Codex 的记忆。Claude Code 没关，`270101-5` 的 g1 组长就拿记忆当材料问过（g1 #7），别人查不到出处；agy、canter、pi、omp 开没开没查过。可能先入为主，好处坏处都没量过，要不要关没定。
- swarm 分工写（R92 审查留下、R98 以后还在的，都少见或影响小，写好的代码不会丢；看代码核对的，没实测；改法见 `docs/任务/R92-审查.md`）：正在开 agent 时邮差被杀，开出来的可能漏关，`corral ls` 里看得到；刚开工就 `show` 可能被拒，再试就好；过时的提醒可能晚到；`done` 后面什么都不写，提示说的是没权限。
- swarm 分工写放开（R98、R98b 审查留下的）：仓库的 `post-checkout` 钩子返回非零时，接着做的那件一直开不了，组长会收到一次原因（`docs/任务/R98-审查.md` 第 7 条）；请对方顺手改过文件的人忘了交活，要等对方那件放开才会被催（`docs/任务/R98b-审查.md` 第 5 条，审查者建议不改）。部署和退回都要先看 `ranch swarm ls`，有分工场在跑就等它结束：旧版邮差不认识文件登记，会把记录丢掉。
- swarm 分工写（R100 审查留下的，都少见、后果轻，改法见 `docs/任务/R100-审查.md`）：用户刚点掉成员的确认框，30 秒内组长可能收到一封过时的「第 N 件暂时不能开工」，R100 以前也会发；组长停住记了 `stuck` 后，用户点一下它的窗口，提示会消失约一分半钟，之后再标、再通知开场者一次。
- swarm 结束通知（R101 审查留下的，都少见，改法见 `docs/任务/R101-审查.md`）：分工场邮差意外退出后用户 `stop`，又有 agent 关不掉时，开场者收不到通知，`notice` 是 `lost`，用户当场看得到报错；从 R101 之前的版本升级时还在跑的场（讨论也算），通知送到了 `notice` 也报 `lost`，所以装之前等所有场都结束。等着送的邮差只看开场者在不在，场的目录被手动删掉它也不退，要按 PID 停。
- `crates/swarm/tests/meeting.rs` 的 `failed_worker_does_not_block_other_groups_or_the_single_result` 偶发失败（2027-01-01 R92 复核时见过一次，当时交叉审查也在跑；单独重跑和之后重跑都过，原因没查明）。
