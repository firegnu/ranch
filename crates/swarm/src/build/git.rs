use super::files::Files;
use crate::{
    Error, Result,
    board::{self, Room},
    denied, usage,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io,
    path::Path,
    process::{Command, Output, Stdio},
};

fn run(dir: &str, args: &[&str]) -> io::Result<Output> {
    Command::new("git")
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .arg("--no-optional-locks")
        .args(args)
        .stdin(Stdio::null())
        .output()
}

fn error(out: &Output) -> Error {
    Error::new(
        1,
        "git",
        &format!(
            "Git 操作失败，{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ),
    )
}

fn git(dir: &str, args: &[&str]) -> Result<String> {
    let out = run(dir, args)?;
    if !out.status.success() {
        return Err(error(&out));
    }
    String::from_utf8(out.stdout)
        .map(|mut s| {
            if s.ends_with('\n') {
                s.pop();
            }
            s
        })
        .map_err(|_| denied("Git 路径不能用 UTF-8 表示"))
}

fn head(dir: &str) -> Result<String> {
    git(dir, &["rev-parse", "--verify", "HEAD"])
}

pub(super) fn changes(dir: &str) -> Result<Vec<String>> {
    let status = git(
        dir,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?;
    Ok(status
        .split_terminator('\0')
        .map(|s| s[3..].to_string())
        .collect())
}

#[derive(Serialize, Deserialize)]
pub(super) struct Snapshot {
    head: String,
    paths: Vec<String>,
}

impl Snapshot {
    pub fn record(dir: &str) -> Result<Self> {
        Ok(Self {
            head: head(dir)?,
            paths: changes(dir)?,
        })
    }

    pub fn extra(&self, dir: &str) -> Result<Vec<String>> {
        let mut paths = changes(dir)?;
        paths.retain(|p| !self.paths.contains(p));
        if head(dir)? != self.head {
            paths.insert(0, "HEAD".into());
        }
        Ok(paths)
    }
}

fn checkout(dir: &str, branch: &str) -> Result<()> {
    if git(dir, &["rev-parse", "--show-toplevel"])? != dir
        || git(dir, &["branch", "--show-current"])? != branch
    {
        return Err(denied(&format!("{dir} 必须在原来的 {branch} 分支上")));
    }
    Ok(())
}

fn clean(dir: &str) -> Result<()> {
    let paths = changes(dir)?;
    if !paths.is_empty() {
        let mut list = paths[..paths.len().min(10)].join("、");
        if paths.len() > 10 {
            list.push_str(&format!(" 等 {} 个", paths.len()));
        }
        return Err(denied(&format!("{dir} 有没提交的改动：{list}")));
    }
    if run(dir, &["rev-parse", "--verify", "-q", "MERGE_HEAD"])?
        .status
        .success()
    {
        return Err(denied(&format!("{dir} 的合并还没结束")));
    }
    Ok(())
}

pub(super) fn result(cwd: &str) -> Result<(String, String)> {
    let list = git(cwd, &["worktree", "list", "--porcelain", "-z"])?;
    let paths: Vec<_> = list
        .split('\0')
        .filter_map(|s| s.strip_prefix("worktree "))
        .collect();
    let Some(&repo) = paths.first() else {
        return Err(usage("找不到主仓库工作区"));
    };
    if repo == cwd || !paths.contains(&cwd) {
        return Err(denied("请指定单独的结果 worktree，不能用主仓库工作区"));
    }
    let branch = git(cwd, &["branch", "--show-current"])?;
    let reference = format!("branch refs/heads/{branch}");
    if branch.is_empty()
        || branch == "main"
        || list.split('\0').filter(|s| *s == reference).count() != 1
    {
        return Err(denied(
            "结果 worktree 必须在单独的分支上，不能用 main 或游离 HEAD",
        ));
    }
    clean(cwd)?;
    Ok((repo.into(), branch))
}

#[derive(Serialize, Deserialize)]
pub(super) struct Branch {
    pub n: usize,
    pub member: usize,
    pub name: String,
}

fn free_path(cwd: &str, id: &str) -> Result<String> {
    let list = git(cwd, &["worktree", "list", "--porcelain", "-z"])?;
    let prefix = format!("{cwd}.{id}");
    let mut dir = prefix.clone();
    let mut n = 2;
    while list
        .split('\0')
        .any(|s| s.strip_prefix("worktree ") == Some(dir.as_str()))
        || Path::new(&dir).try_exists()?
        || Path::new(&dir).is_symlink()
    {
        dir = format!("{prefix}-{n}");
        n += 1;
    }
    Ok(dir)
}

pub(super) fn create(r: &mut Room, i: usize, j: usize) -> Result<()> {
    let result = &r.build().branch;
    checkout(&r.cwd, result)?;
    let previous = r.build().branches.iter().rev().find(|b| b.member == i);
    if let Some(old) = previous {
        let dir = r.members[i].worktree.as_deref().unwrap();
        checkout(dir, &old.name)?;
        clean(dir)?;
    }
    let branches = git(
        &r.cwd,
        &["for-each-ref", "--format=%(refname:strip=2)", "refs/heads"],
    )?;
    let mut n = j + 1;
    let mut name = format!("{result}.{n}");
    while branches.lines().any(|s| {
        s == name
            || s.strip_prefix(&name)
                .is_some_and(|tail| tail.starts_with('/'))
    }) || r.build().branches.iter().any(|b| b.name == name)
    {
        n += 1;
        name = format!("{result}.{n}");
    }
    let base = head(&r.cwd)?;
    if let Some(dir) = &r.members[i].worktree {
        git(
            dir,
            &["checkout", "--no-overwrite-ignore", "-b", &name, &base],
        )?;
    } else {
        let dir = free_path(&r.cwd, &r.members[i].id)?;
        git(&r.cwd, &["worktree", "add", "-b", &name, &dir, &base])?;
        r.members[i].worktree = Some(dir);
    }
    let b = r.build_mut();
    b.parts[j].branch = Some(name.clone());
    b.branches.push(Branch {
        n: j + 1,
        member: i,
        name,
    });
    Ok(())
}

pub(super) fn writer_dir(r: &Room, i: usize) -> Result<&str> {
    let p = &r.build().parts[i];
    let writer = r.members.iter().find(|m| p.assigned(&m.id)).unwrap();
    let dir = writer.worktree.as_deref().unwrap();
    checkout(dir, p.branch.as_deref().unwrap())?;
    Ok(dir)
}

// Compare one side only, even after a writer merged the result to resolve a conflict.
pub(super) fn changed(dir: &str, from: &str, to: &str) -> Result<Files> {
    let paths = git(
        dir,
        &[
            "diff",
            "--name-only",
            "-z",
            "--no-renames",
            "--ignore-submodules=none",
            from,
            to,
            "--",
        ],
    )?;
    Ok(paths.split_terminator('\0').map(String::from).collect())
}

pub(super) fn base(dir: &str, result: &str, tip: &str) -> Result<String> {
    git(dir, &["merge-base", &format!("refs/heads/{result}"), tip])
}

// The writer must have new commits even after incorporating the result to resolve a conflict.
pub(super) fn verify(r: &Room, i: usize) -> Result<(String, String)> {
    let dir = writer_dir(r, i)?;
    clean(dir)?;
    let tip = head(dir)?;
    let base = base(dir, &r.build().branch, &tip)?;
    if tip == base {
        return Err(denied("没有新提交"));
    }
    Ok((base, tip))
}

#[derive(Serialize, Deserialize)]
pub(super) struct Merge {
    before: String,
    tip: String,
}

// The write lock serializes take and stop. Only undo our own pending merge,
// including a commit made just before the process died publishing collected.
pub(super) fn abort(r: &mut Room) -> Result<()> {
    let Some(merge) = &r.build().merging else {
        return Ok(());
    };
    let cwd = &r.cwd;
    checkout(cwd, &r.build().branch)?;
    if head(cwd)? == merge.before {
        if run(cwd, &["rev-parse", "--verify", "-q", "MERGE_HEAD"])?
            .status
            .success()
        {
            if git(cwd, &["rev-parse", "MERGE_HEAD"])? != merge.tip {
                return Err(denied("结果 worktree 有别的合并，不能自动撤销"));
            }
            git(cwd, &["merge", "--abort"])?;
        }
    } else if git(cwd, &["show", "-s", "--format=%P", "HEAD"])?
        == format!("{} {}", merge.before, merge.tip)
    {
        clean(cwd)?;
        git(cwd, &["reset", "--merge", &merge.before])?;
    } else {
        return Err(denied("结果分支另有改动，不能自动撤销合并"));
    }
    r.build_mut().merging = None;
    Ok(())
}

pub(super) fn merge(dir: &Path, r: &mut Room, i: usize) -> Result<Option<String>> {
    let (_, tip) = verify(r, i)?;
    checkout(&r.cwd, &r.build().branch)?;
    clean(&r.cwd)?;
    let before = head(&r.cwd)?;
    r.build_mut().merging = Some(Merge {
        before,
        tip: tip.clone(),
    });
    board::save(dir, r)?;
    let result = (|| {
        let out = run(
            &r.cwd,
            &[
                "merge",
                "--no-ff",
                "--no-commit",
                "--no-autostash",
                "--no-overwrite-ignore",
                &tip,
            ],
        )?;
        if !out.status.success() {
            let paths = git(&r.cwd, &["diff", "--name-only", "-z", "--diff-filter=U"])?;
            if paths.is_empty() {
                return Err(error(&out));
            }
            return Ok(Some(format!(
                "合并冲突：{}。请在自己的分支合入 {} 并解决冲突，提交后重新交活",
                paths.trim_end_matches('\0').replace('\0', "、"),
                r.build().branch
            )));
        }
        git(&r.cwd, &["commit", "--no-edit"])?;
        if board::postman(dir, r)? == "lost" || r.expired() {
            return Err(denied("邮差已退出或已到点，已撤销合并"));
        }
        Ok(None)
    })();
    if matches!(result, Ok(None)) {
        r.build_mut().merging = None;
    } else {
        abort(r)?;
        board::save(dir, r)?;
    }
    result
}

fn included(cwd: &str, result: &str, tip: &str) -> Result<()> {
    checkout(cwd, result)?;
    if !run(cwd, &["merge-base", "--is-ancestor", tip, "HEAD"])?
        .status
        .success()
    {
        return Err(denied("还有没收进结果分支的提交"));
    }
    Ok(())
}

pub(super) fn cleanup(r: &mut Room) -> Value {
    let mut worktrees = vec![];
    let mut branches = vec![];
    let b = r.build.as_mut().unwrap();
    for (i, m) in r.members.iter_mut().enumerate() {
        let Some(dir) = &m.worktree else {
            continue;
        };
        let old = b.branches.iter().rev().find(|old| old.member == i).unwrap();
        let removed = (|| {
            checkout(dir, &old.name)?;
            clean(dir)?;
            included(&r.cwd, &b.branch, &head(dir)?)?;
            git(&r.cwd, &["worktree", "remove", dir])
        })();
        match removed {
            Ok(_) => m.worktree = None,
            Err(e) => {
                worktrees.push(json!({"member":m.id,"path":dir,"message":e.value["message"]}))
            }
        }
    }
    for old in &b.branches {
        let reference = format!("refs/heads/{}", old.name);
        if included(&r.cwd, &b.branch, &reference)
            .and_then(|_| git(&r.cwd, &["branch", "-d", "--", &old.name]))
            .is_err()
        {
            branches.push(json!({"n":old.n,"name":old.name}));
        } else if b.parts[old.n - 1].branch.as_ref() == Some(&old.name) {
            b.parts[old.n - 1].branch = None;
        }
    }
    json!({"worktrees":worktrees,"branches":branches})
}
