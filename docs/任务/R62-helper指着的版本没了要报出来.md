# 草稿：R62 共用 helper 指着的版本没了时，要看得出来、换得掉

2026-12-26，ranch/main 记。草稿，未派；等 R61 做完、部署之后再做。做之前先由用户在下面两个做法里定一个。

## 来历

- 12-26 13:27，`~/.local/share/ranch/versions/` 下的旧版本目录被删，只剩 `b2f6477`、`c21fb1f`（谁删的没查到）。共用的 `~/.corral/.runtime/helper` 还指着被删的 `0f7cd08`，所有在跑的 agent 每个钩子都报 `helper: No such file or directory`，报不了状态。主控用 `corral upgrade` 一个 `/bin/cat` 测试 agent，把它换到 `b2f6477` 就好了，agent 不用重开。
- 用户听完主控说明「可以让 `ranch deploy` 在 helper 指的版本不存在时报出来，或顺手换到新版」，12-26 原话：「可以，记个草稿，等 R61 之后再做」。

## 现状

- 部署不切 helper 是有意的（DESIGN §3）：`ranch deploy` 只切 `~/.local/bin` 的链接，对 helper 只在计划里提醒一句。
- `crates/ranch/src/deploy.rs` 的那句提醒，把「和这一版不同」和「无法读取」写在一起，helper 已经断了也看不出来。12-26 12:39 的预览里就是这一句。
- helper 只在 `corral upgrade` 时切换（`crates/corral/src/hooks.rs` 的 `helper`）；`corral start` 发现链接已经在就不管它指着什么。

## 要的结果

helper 指着的程序不在时，部署时能明确看到；是只报还是顺手换，做之前定。

- 做法一，只报：`ranch deploy` 的计划里单独写明「helper 指的版本不在了，在跑的 agent 报不了状态」，并给出换它的命令。
- 做法二，断了就换：部署时如果 helper 指的程序不在，一起换到这一版，写进计划、照常等确认；helper 没断的照旧不动。

主控倾向做法二：断了的 helper 没有保留的价值，换掉只会更好；没断的仍不动，不改 DESIGN 定的规矩。

## 做之前要想清楚的

- 目录是在两次部署之间被删的，只改 `ranch deploy`，要到下次部署才发现。要不要让 `corral start` 碰到断掉的 helper 时也报或换，一并问用户。
- 对 paddock：预计只改 ranch 内部，paddock 不用动；定了做法再核对。
