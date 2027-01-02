# 任务：用户在 agent 窗口里点过、滚过，swarm 不再误报 Needs you（R100）

2027-01-02，ranch/main 交给 ranch/dev-r100（Codex，碰要害：gpt-6.3-astra / xhigh），再由 Claude Code（opus[1m] / xhigh）交叉审查。用户当天看过，同意派：「可以，先派 R99，合并后接着派 R100」。
路由：重 / 交叉审查要 / 影响面：碰要害（路由：重（置信 0.61）、要、碰要害）。
类型：Bug 修复
依据：本轮只去掉「用户刚操作过」引起的假提醒，讨论和分工写怎么推进、什么时候送话都不变。
提示：依据证据定位并修复导致问题的原因，保持无关行为不变。
你是被委派的 agent：照本文件做，不要再开别的 agent。
依赖：R99（都改 `build/run.rs` 和 CONTRACT，R99 合并后再建分支）

## 用户原话

- 2027-01-02，在 paddock 那边：「可以，信任框不改，误报 Needs you 两边一起改，发给 ranch/main」

## 现在怎样

第一场真的分工写里，claude 正在写，用户在它窗口里操作了一下，`swarm show` 就把它标成 `needs_you`，30 秒后才消。corral 把点击、滚轮也算人的输入，只是翻着看也会标。两处来源：

- `crates/swarm/src/corral.rs` 的 `classify`：30 秒内有 `last_human_input` 就返回 `Needs("用户刚在窗口里输入过")`，没再看 `state`。
- `crates/swarm/src/postman.rs` 收回执：`corral send` 退出 8 时标 `needs_you`「用户正在窗口里输入」。

## 先读

- `crates/swarm/src/corral.rs`、`postman.rs`、`build/run.rs`、`build/mail.rs`。
- `docs/CONTRACT.md` 讨论场的成员 `state` 表，和「分工写代码」一节。

## 在哪里干活

- worktree：`/Users/firegnu/Developer/personal_projs/ranch-worktrees/r100`，分支 `r100`（派之前从 main 建好）。只动 `crates/swarm/`（`guide.md` 除外）、`docs/CONTRACT.md`、`docs/DESIGN.md`，以及本文件末尾的完成记录。
- 编译目录：`CARGO_TARGET_DIR=$HOME/Developer/personal_projs/ranch-worktrees/.target/r100`。

## 要做的

- 用户刚操作过，不再算 `needs_you`，也不写 `problem`，照它真实的状态显示。讨论场、分组、追问、分工写都一样。
- 30 秒内不往里送话的保护照旧，送之前再查一次的那道也照旧。
- 卡在确认框、被暂停、没启动好、查不到状态、没能关掉，照旧标 `needs_you`；用户同时刚操作过，也照样标。
- 讨论怎么走不变：轮到谁、等谁、跳过谁、计时，都和现在用户刚操作过时一样。现在这些地方拿 `state` 是不是 `needs_you` 来判断，去掉假提醒时别把它们一起改了。
- 分工写里，用户刚操作过的那 30 秒，空闲计时、催活、换到下一件的分支照旧不动；不再因此告诉组长「暂时不能开工」。
- 旧的状态文件照样能读。CONTRACT 的成员 `state` 表去掉「用户正在窗口打字」，写一句对 paddock 的影响（字段不变，不用跟着改）；DESIGN 有相关的话就跟着改。

## 怎么算做完

- 上面都做到，现有测试照样全过。有测试专门断言旧的假提醒的，改成新的预期，在完成记录里列出来。
- 验证只做这些：先写测试复现误报、确认因为这个问题失败，再改；下面五种情况有测试（能并进现有测试就并），项目标准测试、clippy、fmt 各跑一次。觉得不够，在回复里说，不要自己加。
  1. 正在干活和空闲的成员刚被操作过，讨论场和分工写里都不标 `needs_you`、`problem` 是 `null`。
  2. 刚操作过的 30 秒内没有话送进去，过后照常送。
  3. 刚操作过又卡在确认框或被暂停，照样标 `needs_you`。
  4. 讨论场里轮到的人刚被操作过，接下来轮到谁、等不等他，和改之前一样。
  5. 分工写里刚操作过的人有下一件活，30 秒内不换分支，组长不会收到「不能开工」，过后照常开工。

## 不要做

- 不改信任框（用户定了不改），不改 corral、派活技能、`guide.md`、paddock。不改 30 秒这个数。
- 不加新的公开字段或状态。
- 不要按项目名或路径批量杀进程（`pkill -f ranch` 这类）：主控和别的 agent 的进程命令行里都带着项目名和工作目录，一条命令能把它们全杀掉。停自己起的用起的时候记下的 PID。
- 不开真的 agent，不碰 `corral ls` 里现有的 agent 和 `~/.ranch/swarm` 里的真场。
- 碰到要拿主意的事（包括上面的规矩做不到或互相矛盾），停下来，在回复里写清问题、可选办法和你的建议，然后结束这一轮，等主控回复再接着做；不在自己窗口里问用户，不开着命令等，不要自己换别的办法。主控的决定写进完成记录。
- 不合并到 main，不推送。只在 `r100` 上提交。

## 做完

在本文件末尾追加「## 完成记录」（在你的分支里提交）：做了什么、验证了什么、拿主意的地方、没做的事、踩过的坑，各几句话。踩过的坑指试了不行、换了办法的，工具或环境的行为和预想不一样的；没有就写「没有」，不要凑。回复里只写这几样，加上有没有要主控决定的事。命令都在前台跑完，全部做完后，回复最后一行写 DONE。

## 完成记录

- **做了什么**　讨论、分组、追问和分工写都把窗口操作与成员状态分开处理。刚操作过或送话返回 8 不再引起 `needs_you` 和 `problem`，确认框、暂停等真问题仍照报。保留 30 秒保护、送前复查、讨论的轮次与等待、分工写的空闲计时和催活规则。保护期内不换分支，也不因此告诉组长「暂时不能开工」。已更新 CONTRACT 和 DESIGN，公开字段和状态不变，paddock 不用改。
- **验证了什么**　先跑讨论的 `recent_input_skips_turns_without_hiding_real_problems` 和分工写的 `one_writer_switches_cleanly_from_latest_result_after_a_drop`，两项都因预期 `thinking`、实际为 `needs_you` 失败。用合成 corral 覆盖忙闲显示、保护期内外的送话、确认框和暂停、点名跳过和不等回话、下一件换分支和组长通知，也检查了退出码 8 的回执。没有旧测试专门断言假提醒。修复后在前台各跑一次，`cargo test --all-targets` 通过 757 项，失败 0 项，忽略 21 项，`cargo clippy --all-targets -- -D warnings` 和 `cargo fmt --check` 均通过。
- **拿主意的地方**　用成员内部的 `recent_input` 记住送话返回 8 后两秒重试期间要跳过此人，保留和退出码 7 的区别。旧状态文件缺此项按 `false` 读。没有需要主控决定的事。
- **没做的事**　未改信任框、corral、派活技能、guide.md 或 paddock。没开真实 agent，没碰真场，没合并、推送或部署。
- **踩过的坑**　没有。
