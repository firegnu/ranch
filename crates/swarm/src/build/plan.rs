use super::{AGENTS, MINUTES, Part, State::*, save};
use crate::{
    Member, Result,
    board::{self, Phase, Room, awake, now},
    denied, roster, usage,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

#[derive(Serialize, Deserialize)]
pub(super) struct Ask {
    n: usize,
    text: String,
    #[serde(flatten)]
    kind: Kind,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Kind {
    Plan,
    Limit { agents: usize, minutes: u32 },
}

#[derive(Default)]
pub(super) struct Limits {
    agents: Option<usize>,
    minutes: Option<u32>,
}

impl Limits {
    pub fn set(&mut self, flag: &str, value: &str) -> Result<()> {
        match flag {
            "--agents" if self.agents.is_none() => {
                self.agents = Some(
                    value
                        .parse()
                        .ok()
                        .filter(|n| (1..=roster::MAX).contains(n))
                        .ok_or_else(|| usage("人数应为 1 到 10"))?,
                );
            }
            "--minutes" if self.minutes.is_none() => {
                self.minutes = Some(
                    value
                        .parse()
                        .ok()
                        .filter(|&n| n > 0)
                        .ok_or_else(|| usage("分钟数要用正整数"))?,
                );
            }
            _ => return Err(usage("上限只用 --agents 和 --minutes，不能重复")),
        }
        Ok(())
    }

    pub fn initial(self) -> (usize, u32) {
        (
            self.agents.unwrap_or(AGENTS),
            self.minutes.unwrap_or(MINUTES),
        )
    }

    fn parse(r: &Room, flags: &[&str]) -> Result<(usize, u32)> {
        if flags.is_empty() {
            return Err(usage("请写 --agents 或 --minutes"));
        }
        let mut limits = Self::default();
        for pair in flags.chunks(2) {
            let [flag, value] = pair else {
                return Err(usage("上限缺少值"));
            };
            limits.set(flag, value)?;
        }
        let minutes = limits.minutes.unwrap_or(r.minutes);
        if r.build_seconds() >= f64::from(minutes) * 60. {
            return Err(denied("分钟数要大于已用时间，想停场请用 stop"));
        }
        Ok((limits.agents.unwrap_or(r.build().agents), minutes))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    text: String,
    #[serde(default)]
    members: Vec<Writer>,
    #[serde(default)]
    parts: Vec<Spec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Writer {
    id: String,
    kind: String,
    model: Option<String>,
    effort: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spec {
    pub title: String,
    pub detail: Option<String>,
    pub member: Option<String>,
    #[serde(default)]
    pub files_hint: Vec<String>,
    #[serde(default)]
    pub after: Vec<usize>,
}

pub(super) fn check_model(
    kind: &str,
    model: Option<&str>,
    effort: Option<&str>,
    id: &str,
) -> Result<()> {
    if model.is_some_and(|s| s.trim().is_empty() || s.to_ascii_lowercase().contains("fable"))
        || matches!(effort, Some("max" | "ultra" | "persistent"))
    {
        return Err(usage(
            "分工写不能用空模型、fable 模型或 max、ultra、persistent 强度",
        ));
    }
    roster::check_effort(kind, effort, id)
}

fn timestamp() -> String {
    let mut t: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::gmtime_r(&(now() as libc::time_t), &mut t) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min,
        t.tm_sec
    )
}

impl Room {
    fn ask_user(&mut self, kind: Kind, text: String) {
        let b = self.build_mut();
        b.last_ask += 1;
        b.ask = Some(Ask {
            n: b.last_ask,
            kind,
            text,
        });
    }

    fn clear_plan(&mut self) {
        self.members.truncate(1);
        let b = self.build_mut();
        b.parts.clear();
        b.inbox.truncate(1);
        b.leader_wait = Default::default();
        b.ask = None;
    }

    pub(super) fn propose(&mut self, dir: &Path, split: bool, data: &str) -> Result<()> {
        if split != (self.phase == Phase::Planning) {
            return Err(denied("只在规划时用 split，用户同意以后用 add"));
        }
        let input: Input =
            serde_json::from_str(data).map_err(|e| usage(&format!("分法有误，{e}")))?;
        if input.text.trim().is_empty() {
            return Err(usage("请用 text 写明原因"));
        }
        if split {
            if input.members.is_empty() || input.parts.is_empty() {
                return Err(usage("至少要有一人、一件活"));
            }
            self.clear_plan();
        } else if input.members.is_empty() && input.parts.is_empty() {
            return Err(usage("请至少加一个人或一件活"));
        }
        if !input.members.is_empty()
            && self.writer_count() + input.members.len() > self.build().agents
        {
            return Err(denied(
                "超过人数上限，请先用 ranch swarm request 申请提高上限",
            ));
        }

        let first = self.members.len();
        for w in input.members {
            check_model(&w.kind, w.model.as_deref(), w.effort.as_deref(), &w.id)?;
            let count = self
                .members
                .iter()
                .skip(1)
                .filter(|m| m.kind() == w.kind)
                .count();
            let expected = if count == 0 {
                w.kind
            } else {
                format!("{}-{}", w.kind, count + 1)
            };
            if w.id != expected {
                return Err(usage(&format!("成员 id 应为 {expected}")));
            }
            let mut m = Member::new(&self.id, &w.id, 1, w.model, w.effort);
            m.turns_left = None;
            m.state = "waiting".into();
            self.members.push(m);
            self.build_mut().inbox.push(Default::default());
        }
        let added_at = (!split).then(timestamp);
        let start = self.build().parts.len();
        for spec in input.parts {
            if spec.title.trim().is_empty() {
                return Err(usage("title 不能为空"));
            }
            if let Some(id) = &spec.member {
                self.writer(id)?;
            }
            self.build_mut()
                .parts
                .push(Part::new(spec, added_at.clone()));
        }
        self.build().check_dependencies(start)?;
        if split {
            self.ask_user(Kind::Plan, input.text);
        } else {
            let names = self.members[first..]
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>();
            let jobs = self
                .build()
                .parts
                .iter()
                .enumerate()
                .skip(start)
                .map(|(i, p)| {
                    format!(
                        "第 {} 件 {}（{}）",
                        i + 1,
                        p.spec.title,
                        p.spec.member.as_deref().unwrap_or("待派")
                    )
                })
                .collect::<Vec<_>>();
            let mut changes = vec![];
            if !names.is_empty() {
                changes.push(format!("加人 {}", names.join("、")));
            }
            if !jobs.is_empty() {
                changes.push(format!("加活 {}", jobs.join("、")));
                self.phase = Phase::Building;
            }
            self.leader_log(dir, format!("{}，{}", changes.join("，"), input.text))?;
        }
        Ok(())
    }

    pub(super) fn request(&mut self, flags: &[&str], text: &str) -> Result<()> {
        let (agents, minutes) = Limits::parse(self, flags)?;
        if agents < self.build().agents
            || minutes < self.minutes
            || (agents == self.build().agents && minutes == self.minutes)
        {
            return Err(denied("请写要提高的总人数或总分钟数"));
        }
        if self.phase == Phase::Planning {
            self.clear_plan();
        }
        self.ask_user(Kind::Limit { agents, minutes }, text.into());
        Ok(())
    }

    fn set_limits(&mut self, agents: usize, minutes: u32) {
        if minutes > self.minutes {
            self.build_mut().warned = false;
        }
        self.minutes = minutes;
        self.build_mut().agents = agents;
    }

    fn adjust(&mut self, flags: &[&str]) -> Result<String> {
        let (agents, minutes) = Limits::parse(self, flags)?;
        self.set_limits(agents, minutes);
        let mut text = format!("用户改上限为 {agents} 人、{minutes} 分钟");
        if let Some(ask) = &self.build().ask {
            match ask.kind {
                Kind::Plan if self.writer_count() > agents => {
                    self.clear_plan();
                    text.push_str("，原分法人数超过上限，已作废，请重新 split");
                }
                Kind::Limit {
                    agents: a,
                    minutes: m,
                } if agents >= a && minutes >= m => {
                    text.push_str(&format!("，已同意第 {} 次请求，{}", ask.n, ask.text));
                    self.build_mut().ask = None;
                }
                _ => {}
            }
        }
        Ok(text)
    }

    fn decide(&mut self, n: &str, rejection: Option<&str>) -> Result<String> {
        let ask = self
            .build_mut()
            .ask
            .take()
            .filter(|a| n.parse::<usize>().ok() == Some(a.n))
            .ok_or_else(|| denied("编号与当前请求不符，请重新查看"))?;
        if let Some(why) = rejection {
            let action = match ask.kind {
                Kind::Plan => {
                    self.clear_plan();
                    "请重新 split"
                }
                Kind::Limit { .. } => "请在原上限内继续",
            };
            return Ok(format!("用户不同意第 {n} 次请求，{why}。{action}"));
        }
        let action = match ask.kind {
            Kind::Plan => {
                self.phase = Phase::Building;
                self.started_tick = awake();
                "分法已通过，开始计时".to_owned()
            }
            Kind::Limit { agents, minutes } => {
                self.set_limits(agents.max(self.build().agents), minutes.max(self.minutes));
                format!("上限现为 {} 人、{} 分钟", self.build().agents, self.minutes)
            }
        };
        Ok(format!("用户同意第 {n} 次请求，{}。{action}", ask.text))
    }
}

impl super::Build {
    // Existing parts cannot depend on a later addition. Only the new batch can cycle.
    fn check_dependencies(&self, start: usize) -> Result<()> {
        let mut incoming = vec![0; self.parts.len() - start];
        let mut next = vec![vec![]; incoming.len()];
        for (i, p) in self.parts[start..].iter().enumerate() {
            for &n in &p.spec.after {
                if !(1..=self.parts.len()).contains(&n) || self.parts[n - 1].state == Dropped {
                    return Err(usage(&format!("第 {n} 件不存在或已放弃")));
                }
                if n > start {
                    incoming[i] += 1;
                    next[n - start - 1].push(i);
                }
            }
        }
        let mut ready: Vec<_> = (0..incoming.len()).filter(|&i| incoming[i] == 0).collect();
        while let Some(i) = ready.pop() {
            for &j in &next[i] {
                incoming[j] -= 1;
                if incoming[j] == 0 {
                    ready.push(j);
                }
            }
        }
        if incoming.iter().any(|&n| n > 0) {
            return Err(usage("after 形成了环"));
        }
        Ok(())
    }
}

pub(crate) fn decide(dir: &Path, op: &str, args: &[&str]) -> Result<Value> {
    let _lock = board::write_lock(dir)?;
    let mut r = board::load(dir)?;
    r.writable_build(dir)?;
    let text = match (op, args) {
        ("limit", flags) => r.adjust(flags)?,
        ("approve", [n]) => r.decide(n, None)?,
        ("reject", [n, why]) if !why.trim().is_empty() => r.decide(n, Some(why))?,
        _ => return Err(usage(crate::USAGE)),
    };
    r.build_mut().leader_note(text.clone());
    r.log(dir, "用户", "user", text)?;
    save(dir, &mut r)
}
