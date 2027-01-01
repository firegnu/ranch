use crate::{
    Result,
    roster::{self, Roster},
    usage,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, io};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    #[serde(default = "hour")]
    minutes: u32,
    #[serde(default)]
    leader: roster::Leader,
    parts: Vec<Spec>,
}

fn hour() -> u32 {
    60
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spec {
    pub title: String,
    pub detail: Option<String>,
    kind: String,
    model: Option<String>,
    effort: Option<String>,
    pub files: Vec<String>,
    #[serde(default)]
    pub after: Vec<usize>,
}

pub(super) fn parse(path: &str) -> Result<(u32, Roster, Vec<Spec>)> {
    let data = if path == "-" {
        io::read_to_string(io::stdin())?
    } else {
        fs::read_to_string(path).map_err(|e| usage(&format!("拆法 {path} 读不到，{e}")))?
    };
    let input: Input = serde_json::from_str(&data).map_err(|e| usage(&format!("拆法有误，{e}")))?;
    let parts = input.parts;
    if !(roster::MIN..=roster::MAX).contains(&parts.len()) || input.minutes == 0 {
        return Err(usage("拆法要有 2 到 10 份，minutes 要用正整数"));
    }
    let roster = Roster::workers(
        input.leader,
        parts
            .iter()
            .map(|s| (s.kind.clone(), s.model.clone(), s.effort.clone()))
            .collect(),
    )?;
    check(&parts.iter().collect::<Vec<_>>(), |_| true, None)?;
    Ok((input.minutes, roster, parts))
}

pub(crate) fn preview(path: &str) -> Result<Value> {
    let (_, _, parts) = parse(path)?;
    Ok(json!({"ok":true, "parts":parts.len(), "agents":parts.len()+1}))
}

pub(super) fn covers(scope: &str, path: &str) -> bool {
    scope == path || (scope.ends_with('/') && path.starts_with(scope))
}

pub(super) fn check(
    parts: &[&Spec],
    active: impl Fn(usize) -> bool,
    reopening: Option<usize>,
) -> Result<Vec<Vec<bool>>> {
    let mut waits = vec![vec![false; parts.len()]; parts.len()];
    for (i, s) in parts.iter().enumerate() {
        let n = i + 1;
        if s.title.trim().is_empty() || s.files.is_empty() {
            return Err(usage(&format!("第 {n} 份的 title、files 不能为空")));
        }
        for file in &s.files {
            if file.trim().is_empty()
                || file.contains(['*', '?', '[', ']', '\0'])
                || file
                    .strip_suffix('/')
                    .unwrap_or(file)
                    .split('/')
                    .any(|p| matches!(p, "" | "." | ".." | ".git"))
            {
                return Err(usage(&format!(
                    "第 {n} 份的「{file}」要用相对仓库的路径，不支持通配符"
                )));
            }
        }
        for &j in &s.after {
            if !(1..=parts.len()).contains(&j) {
                return Err(usage(&format!("第 {n} 份要等的第 {j} 份不存在")));
            }
            waits[i][j - 1] = true;
        }
    }
    // Transitive closure covers indirect ordering as well as cycles.
    for k in 0..parts.len() {
        let prior = waits[k].clone();
        for row in &mut waits {
            if row[k] {
                for (dest, &src) in row.iter_mut().zip(&prior) {
                    *dest |= src;
                }
            }
        }
    }
    let cycles: Vec<_> = (0..parts.len())
        .filter(|&i| waits[i][i])
        .map(|i| i + 1)
        .collect();
    if !cycles.is_empty() {
        return Err(usage(&format!("这些份的 after 形成了环：{cycles:?}")));
    }
    for (i, a) in parts.iter().enumerate() {
        for (j, b) in parts.iter().enumerate().skip(i + 1) {
            // A returned writer resumes immediately, bypassing the original start order.
            let wait_for = match reopening {
                Some(n) if n == i && active(j) => Some(j + 1),
                Some(n) if n == j && active(i) => Some(i + 1),
                None if active(i) && active(j) && !waits[i][j] && !waits[j][i] => None,
                _ => continue,
            };
            let mut files = BTreeSet::new();
            for x in &a.files {
                for y in &b.files {
                    if covers(x, y) {
                        files.insert(y);
                    } else if covers(y, x) {
                        files.insert(x);
                    }
                }
            }
            if !files.is_empty() {
                let pair = [i + 1, j + 1];
                let message = match wait_for {
                    Some(n) => format!("双方都要改 {files:?}，请等第 {n} 份结束后再退回"),
                    None => format!(
                        "第 {} 份和第 {} 份没有先后，文件重叠：{files:?}",
                        i + 1,
                        j + 1
                    ),
                };
                let mut e = usage(&message);
                e.value["clash"] = json!({"parts":pair,"files":files});
                return Err(e);
            }
        }
    }
    Ok(waits)
}
