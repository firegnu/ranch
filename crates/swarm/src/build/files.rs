//! File ownership and waits are part of the same locked snapshot as submissions.
use super::{Build, Part, State::*, git};
use crate::{
    Result,
    board::{self, Room},
    denied, usage,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
};

pub(super) type Files = BTreeSet<String>;

fn file_path(dir: &str, name: &str) -> Result<String> {
    let invalid = || denied(&format!("请从仓库根目录写具体文件路径：{name}"));
    if name.ends_with('/') || name.ends_with("/.") || name.contains(['*', '?']) {
        return Err(invalid());
    }
    let mut path = PathBuf::new();
    for part in Path::new(name).components() {
        match part {
            Component::CurDir => continue,
            Component::Normal(s) if s != ".git" => path.push(s),
            _ => return Err(invalid()),
        }
    }
    if path.as_os_str().is_empty() {
        return Err(invalid());
    }
    let full = Path::new(dir).join(&path);
    if full.is_dir()
        || full
            .ancestors()
            .skip(1)
            .take_while(|p| *p != Path::new(dir))
            .any(|p| p.is_symlink() || p.is_file())
    {
        return Err(invalid());
    }
    Ok(path.to_str().unwrap().into())
}

// Like dirty-worktree notices, keep mail short enough for corral send's argv.
fn mail_list(files: &Files) -> String {
    let mut text = files
        .iter()
        .take(10)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("、");
    if files.len() > 10 {
        text.push_str(&format!(" 等 {} 个文件", files.len()));
    }
    text
}

impl Build {
    pub(super) fn waiting_for(&self, p: &Part) -> Vec<String> {
        let mut ids = p.replies.waiting_for.clone();
        for &owner in p.file_wait.keys() {
            let id = self.parts[owner].spec.member.as_ref().unwrap();
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
        ids
    }

    fn label(&self, j: usize) -> String {
        format!(
            "第 {} 件 @{}",
            j + 1,
            self.parts[j].spec.member.as_deref().unwrap()
        )
    }

    // An edge belongs to a cycle exactly when its owner also waits on the requester,
    // directly or through other owners. There are at most ten active writers.
    fn reaches(&self, from: usize, target: usize, busy: &[&str]) -> bool {
        let mut todo = vec![from];
        let mut seen = BTreeSet::new();
        while let Some(j) = todo.pop() {
            if busy.iter().any(|id| self.parts[j].assigned(id)) {
                continue;
            }
            if j == target {
                return true;
            }
            if seen.insert(j) {
                todo.extend(self.parts[j].file_wait.keys());
            }
        }
        false
    }

    pub(super) fn file_cycle(&self, busy: &[&str]) -> Option<String> {
        let mut lines = Vec::new();
        for (j, p) in self.parts.iter().enumerate() {
            for (&owner, files) in &p.file_wait {
                if self.reaches(owner, j, busy) {
                    lines.push(format!(
                        "{} 等 {} 放开 {}",
                        self.label(j),
                        self.label(owner),
                        mail_list(files)
                    ));
                }
            }
        }
        (!lines.is_empty()).then(|| {
            format!(
                "文件互等：{}。请协调先放开没改的文件，或换人、放弃、另派。",
                lines.join("；")
            )
        })
    }
}

impl Room {
    pub(super) fn change_files(
        &mut self,
        dir: &Path,
        j: usize,
        names: &[&str],
        release: bool,
    ) -> Result<()> {
        if names.is_empty() {
            return Err(usage("请写至少一个文件路径"));
        }
        let worktree = git::writer_dir(self, j)?;
        let paths = names
            .iter()
            .map(|s| file_path(worktree, s))
            .collect::<Result<Files>>()?;
        if !release {
            return self.claim(dir, j, paths, false);
        }
        let b = self.build();
        if let Some(path) = paths.difference(&b.parts[j].files).next() {
            return Err(denied(&format!("本件未登记 {path}")));
        }
        let base = git::base(worktree, &b.branch, "HEAD")?;
        let mut changed = git::changed(worktree, &base, "HEAD")?;
        changed.extend(git::changes(worktree)?);
        if let Some(path) = paths.intersection(&changed).next() {
            return Err(denied(&format!("{path} 已改过，不能放开")));
        }
        self.free_files(j, Some(&paths));
        Ok(())
    }

    pub(super) fn claim(
        &mut self,
        dir: &Path,
        j: usize,
        mut paths: Files,
        submitting: bool,
    ) -> Result<()> {
        let b = self.build();
        paths.retain(|name| !b.parts[j].files.contains(name));
        let mut waits = BTreeMap::new();
        let mut conflicts = Vec::new();
        for (owner, p) in b.parts.iter().enumerate() {
            let taken: Files = paths.intersection(&p.files).cloned().collect();
            if !taken.is_empty() {
                let status = if p.state == Submitted {
                    "已交活"
                } else {
                    "未交活"
                };
                conflicts.push(format!(
                    "{} 由 {} 占用（{status}）",
                    taken
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join("、"),
                    b.label(owner)
                ));
                waits.insert(owner, taken);
            }
        }
        if !waits.is_empty() {
            let action = if submitting {
                format!(
                    "提交已保留，等组长收下对方的活后，先合入结果分支 {} 再交活",
                    b.branch
                )
            } else {
                "可以停下等通知，也可以用 ranch swarm say '@成员 …' 请对方顺手改".into()
            };
            let reason = denied(&format!("{}。{action}。", conflicts.join("；")));
            // Only reminders exclude busy writers. Announce a new cycle immediately.
            let new_cycle = waits.keys().any(|&owner| {
                !b.parts[j].file_wait.contains_key(&owner) && b.reaches(owner, j, &[])
            });
            let b = self.build_mut();
            let p = &mut b.parts[j];
            for (owner, files) in waits {
                p.file_wait.entry(owner).or_default().extend(files);
            }
            p.reminded = false;
            p.set(Working, None);
            if new_cycle && let Some(note) = b.file_cycle(&[]) {
                b.leader_note(note);
            }
            // A refusal still publishes the wait, never a partial claim.
            board::save(dir, self)?;
            return Err(reason);
        }
        if !submitting && !paths.is_empty() {
            let writer = format!("refs/heads/{}", b.parts[j].branch.as_deref().unwrap());
            let base = git::base(&self.cwd, &b.branch, &writer)?;
            let result = format!("refs/heads/{}", b.branch);
            let changed = git::changed(&self.cwd, &base, &result)?;
            if let Some(path) = paths.intersection(&changed).next() {
                return Err(denied(&format!(
                    "{path} 在结果分支上有改动，请先在自己的分支合入 {} 再登记",
                    b.branch
                )));
            }
        }
        self.build_mut().parts[j].files.extend(paths);
        Ok(())
    }

    pub(super) fn free_files(&mut self, owner: usize, only: Option<&Files>) {
        let b = self.build_mut();
        if b.parts[owner].files.is_empty() {
            return;
        }
        b.parts[owner]
            .files
            .retain(|name| only.is_some_and(|paths| !paths.contains(name)));
        for i in 1..self.members.len() {
            let Some(j) = self.current_part(i) else {
                continue;
            };
            let b = self.build_mut();
            let waits = &mut b.parts[j].file_wait;
            let Some(waiting) = waits.get_mut(&owner) else {
                continue;
            };
            let released: Files = waiting
                .extract_if(.., |name| only.is_none_or(|paths| paths.contains(name)))
                .collect();
            if waiting.is_empty() {
                waits.remove(&owner);
            }
            if !released.is_empty() {
                b.inbox[i].note(format!(
                    "第 {} 件等的 {} 已放开。请先合入结果分支 {}，再用 ranch swarm claim 登记，先登记先得。",
                    j + 1, mail_list(&released), b.branch
                ));
                self.members[i].idle_since = None;
            }
        }
    }
}
