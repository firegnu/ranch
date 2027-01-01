use crate::{
    Error, Result,
    board::{LEADER, Member},
    capture, usage,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Seek},
    process::{Command, Stdio},
};

pub(crate) const MIN: usize = 2;
pub(crate) const MAX: usize = 10;
const GROUPED_MAX: usize = 30;
pub(crate) const LEADER_KIND: &str = "claude";

type ModelList = (&'static [&'static str], fn(&str) -> Option<Vec<Value>>);

struct Kind {
    name: &'static str,
    args: &'static [&'static str],
    model: &'static str,
    effort: Option<(&'static str, &'static [&'static str])>,
    list: Option<ModelList>,
}

const KINDS: &[Kind] = &[
    Kind {
        name: LEADER_KIND,
        args: &["--dangerously-skip-permissions"],
        model: "--model",
        effort: Some(("--effort", &["low", "medium", "high", "xhigh", "max"])),
        list: None,
    },
    Kind {
        name: "codex",
        args: &["--yolo", "--disable", "memories"],
        model: "-m",
        effort: Some((
            "-c",
            &[
                "low",
                "medium",
                "high",
                "xhigh",
                "max",
                "ultra",
                "persistent",
            ],
        )),
        list: None,
    },
    Kind {
        name: "agy",
        args: &["--dangerously-skip-permissions"],
        model: "--model",
        effort: None,
        list: Some((&["models"], agy_models)),
    },
    Kind {
        name: "canter",
        args: &["--yolo"],
        model: "--model",
        effort: None,
        list: None,
    },
    Kind {
        name: "pi",
        args: &[],
        model: "--model",
        effort: Some((
            "--thinking",
            &["off", "minimal", "low", "medium", "high", "xhigh", "max"],
        )),
        list: Some((&["--list-models"], pi_models)),
    },
    Kind {
        name: "omp",
        args: &["--approval-mode", "yolo"],
        model: "--model",
        effort: Some((
            "--thinking",
            &[
                "off",
                "minimal",
                "low",
                "medium",
                "high",
                "xhigh",
                "max",
                "persistent",
                "auto",
            ],
        )),
        list: Some((&["models", "--json"], omp_models)),
    },
];

fn kind(name: &str) -> Result<&'static Kind> {
    KINDS
        .iter()
        .find(|k| k.name == name)
        .ok_or_else(|| usage(&format!("不认识的种类「{name}」，请看 ranch swarm kinds")))
}

pub(crate) fn kinds() -> Value {
    let kinds = KINDS.iter().map(|k| json!({
        "kind": k.name, "efforts": k.effort.map(|(_, levels)| levels), "model_list": k.list.is_some()
    })).collect::<Vec<_>>();
    json!({"ok":true,"min":MIN,"max":MAX,"grouped_max":GROUPED_MAX,"build_max":MAX,"advisor":true,"kinds":kinds})
}

pub(crate) fn models(name: &str) -> Result<Value> {
    let (args, parse) = kind(name)?
        .list
        .ok_or_else(|| usage(&format!("{name} 不支持列模型")))?;
    let failed = |reason: &str| Error::new(1, "models", &format!("查询 {name} 模型失败，{reason}"));
    let mut stderr = tempfile::tempfile()?;
    let mut cmd = Command::new(name);
    cmd.args(args)
        .stdin(Stdio::null())
        .stderr(stderr.try_clone()?);
    let (code, bytes) = capture(&mut cmd, 15).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => failed("没装或不在 PATH 上"),
        io::ErrorKind::TimedOut => failed("等待 15 秒超时"),
        _ => failed(&e.to_string()),
    })?;
    let text = String::from_utf8_lossy(&bytes);
    if code != Some(0) {
        // Recognize login errors without copying account details into the response.
        stderr.rewind()?;
        let mut message = Vec::new();
        stderr.take(8192).read_to_end(&mut message)?;
        let details = format!("{text} {}", String::from_utf8_lossy(&message)).to_lowercase();
        if ["login", "log in", "logged in", "unauthenticated", "登录"]
            .iter()
            .any(|word| details.contains(word))
        {
            return Err(failed("未登录或登录已过期，请先登录"));
        }
        return Err(failed("列模型命令执行失败，请检查是否已登录"));
    }
    let models = parse(&text).ok_or_else(|| failed("无法识别返回的模型列表"))?;
    if models.is_empty() {
        return Err(failed("没有可用模型，请检查是否已登录"));
    }
    Ok(json!({"ok":true,"models":models}))
}

fn agy_models(text: &str) -> Option<Vec<Value>> {
    // Model id and display name are tab-separated. Ignore progress messages.
    Some(
        text.lines()
            .filter_map(|line| {
                let (id, _) = line.split_once('\t')?;
                Some(json!({"id":id,"efforts":null}))
            })
            .collect(),
    )
}

fn pi_models(text: &str) -> Option<Vec<Value>> {
    let mut lines = text.lines();
    let Some(header) = lines.find(|line| line.split_whitespace().next() == Some("provider")) else {
        return Some(Vec::new());
    };
    let thinking = header
        .split_whitespace()
        .position(|col| col == "thinking")?;
    lines
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let cols: Vec<_> = line.split_whitespace().collect();
            let efforts = match *cols.get(thinking)? {
                "no" => json!([]),
                "yes" => Value::Null,
                _ => return None,
            };
            Some(json!({"id":format!("{}/{}", cols.first()?, cols.get(1)?),"efforts":efforts}))
        })
        .collect()
}

fn omp_models(text: &str) -> Option<Vec<Value>> {
    let data: Value = serde_json::from_str(text).ok()?;
    data["models"]
        .as_array()?
        .iter()
        .map(|model| {
            let id = model["selector"].as_str()?;
            let efforts = match model.get("thinking")? {
                Value::Null => &[][..],
                Value::Array(levels) => levels.as_slice(),
                _ => return None,
            };
            Some(json!({"id":id,"efforts":efforts}))
        })
        .collect()
}

pub(crate) fn argv(m: &Member) -> Result<Vec<String>> {
    let k = kind(m.kind())?;
    let mut args = vec![k.name.to_owned()];
    args.extend(k.args.iter().map(|s| s.to_string()));
    if let Some(model) = &m.model {
        args.extend([k.model.into(), model.clone()]);
    }
    if let (Some((flag, _)), Some(effort)) = (k.effort, &m.effort) {
        args.push(flag.into());
        args.push(if flag == "-c" {
            format!("model_reasoning_effort=\"{effort}\"")
        } else {
            effort.clone()
        });
    }
    Ok(args)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Roster {
    members: Vec<Row>,
    #[serde(default)]
    leader: Leader,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct Leader {
    model: Option<String>,
    effort: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    kind: String,
    model: Option<String>,
    effort: Option<String>,
    #[serde(default = "one")]
    count: usize,
}

fn one() -> usize {
    1
}

fn check_effort(name: &str, effort: Option<&str>, who: &str) -> Result<()> {
    let k = kind(name)?;
    if let Some(level) = effort
        && !k.effort.is_some_and(|(_, levels)| levels.contains(&level))
    {
        return Err(usage(&format!("{who}（{name}）不能选强度「{level}」")));
    }
    Ok(())
}

impl Roster {
    pub fn parse(with: Option<&str>, path: Option<&str>) -> Result<Self> {
        let roster = match (with, path) {
            (Some(names), None) => Self::short(names)?,
            (None, Some(path)) => {
                let text = if path == "-" {
                    io::read_to_string(io::stdin())?
                } else {
                    fs::read_to_string(path)?
                };
                serde_json::from_str(&text)
                    .map_err(|e| usage(&format!("--roster 名单有误，{e}")))?
            }
            _ => return Err(usage("请用 --with 或 --roster 指定一份名单，二选一")),
        };
        roster.validate()?;
        Ok(roster)
    }

    pub(crate) fn workers(
        leader: Leader,
        members: Vec<(String, Option<String>, Option<String>)>,
    ) -> Result<Self> {
        let roster = Self {
            leader,
            members: members
                .into_iter()
                .map(|(kind, model, effort)| Row {
                    kind,
                    model,
                    effort,
                    count: 1,
                })
                .collect(),
        };
        roster.validate()?;
        Ok(roster)
    }

    fn validate(&self) -> Result<()> {
        let mut total = 0usize;
        for (i, row) in self.members.iter().enumerate() {
            let who = format!("名单第 {} 项", i + 1);
            if row.count == 0 {
                return Err(usage(&format!("{who}的数量必须大于 0")));
            }
            check_effort(&row.kind, row.effort.as_deref(), &who)?;
            total = total.saturating_add(row.count);
        }
        if !(MIN..=GROUPED_MAX).contains(&total) {
            return Err(usage(&format!(
                "参加者应有 {MIN} 到 {GROUPED_MAX} 人，名单里有 {total} 人"
            )));
        }
        check_effort(LEADER_KIND, self.leader.effort.as_deref(), "组长")
    }

    fn short(names: &str) -> Result<Self> {
        let mut members = Vec::new();
        for item in names.split(',') {
            let (name, count) = item.split_once(':').unwrap_or((item, "1"));
            if members.iter().any(|row: &Row| row.kind == name) {
                return Err(usage(&format!("--with 中的 {name} 只能写一次")));
            }
            members.push(Row {
                kind: name.into(),
                model: None,
                effort: None,
                count: count
                    .parse()
                    .map_err(|_| usage(&format!("--with 中 {item} 的数量要用正整数")))?,
            });
        }
        Ok(Self {
            members,
            leader: Leader::default(),
        })
    }

    pub fn leader(&self, room: &str, id: &str) -> Member {
        Member::new(
            room,
            id,
            1,
            self.leader.model.clone(),
            self.leader.effort.clone(),
        )
    }

    pub fn groups(&self, room: &str, turns: u32) -> Vec<Vec<Member>> {
        let mut rows: Vec<_> = self
            .members
            .iter()
            .flat_map(|row| std::iter::repeat_n(row, row.count))
            .collect();
        let count = if rows.len() > MAX {
            // Stable within each kind, with kinds ordered by first appearance.
            rows.sort_by_key(|row| self.members.iter().position(|r| r.kind == row.kind));
            (rows.len() + 2) / 5
        } else {
            1
        };
        (0..count)
            .map(|i| {
                let board = if count == 1 {
                    room.to_owned()
                } else {
                    format!("{room}/g{}", i + 1)
                };
                let mut counts = HashMap::new();
                let mut members = Vec::new();
                for row in rows.iter().skip(i).step_by(count) {
                    let n = counts.entry(&row.kind).or_insert(0);
                    *n += 1;
                    let id = if *n == 1 {
                        row.kind.clone()
                    } else {
                        format!("{}-{n}", row.kind)
                    };
                    members.push(Member::new(
                        &board,
                        &id,
                        turns,
                        row.model.clone(),
                        row.effort.clone(),
                    ));
                }
                members.push(self.leader(&board, LEADER));
                members
            })
            .collect()
    }

    pub fn plan(&self) -> Value {
        let groups: Vec<_> = self
            .groups("", 1)
            .into_iter()
            .map(|mut group| {
                group.pop();
                group.into_iter().map(|m| m.id).collect::<Vec<_>>()
            })
            .collect();
        let members = groups.iter().map(Vec::len).sum::<usize>();
        let grouped = groups.len() > 1;
        json!({"ok":true,"grouped":grouped,"members":members,
            "agents":members+groups.len()+usize::from(grouped),"groups":groups})
    }
}
