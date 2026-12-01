//! Budgets: what Pounce promises, in numbers, with the reason for each number (docs/perf/budgets.json).
use crate::result::{Kind, Record, Results, human, parse_amount};
use crate::telemetry::workspace_root;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Active,
    /// Cannot be measured yet; `needs` says why.
    Pending,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Budget {
    /// Benchmark id, `*` matches anything.
    pub id: String,
    /// Metric and statistic: "gpu.p95".
    pub metric: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<String>,
    /// Why this number.
    pub reason: String,
    /// Heading in the report.
    pub group: String,
    pub state: State,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub needs: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Budgets {
    pub schema: u32,
    /// Chip the numbers are meant for; other machines get a warning.
    pub reference: String,
    pub notes: Vec<String>,
    pub budgets: Vec<Budget>,
}
pub fn path() -> PathBuf {
    workspace_root().join("docs/perf/budgets.json")
}
impl Budgets {
    pub fn load(p: &Path) -> Result<Budgets> {
        let s = std::fs::read_to_string(p).with_context(|| format!("cannot open {}", p.display()))?;
        let b: Budgets = serde_json::from_str(&s).with_context(|| format!("{} is damaged", p.display()))?;
        for x in &b.budgets {
            x.validate()?
        }
        Ok(b)
    }
}
pub fn matches(pattern: &str, id: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = id.strip_prefix(first) else { return false };
    let tail: Vec<&str> = parts.collect();
    let Some((last, mid)) = tail.split_last() else { return rest.is_empty() };
    for m in mid {
        match rest.find(m) {
            Some(i) => rest = &rest[i + m.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Value and how much of the budget is left (0.2 = 20 %).
    Pass {
        value: f64,
        margin: f64,
    },
    Over {
        value: f64,
        margin: f64,
    },
    /// Over budget in a disturbed run: measure again.
    Unreliable {
        value: f64,
        margin: f64,
        why: String,
    },
    /// The benchmark ran and the product failed it.
    Broken(String),
    /// No result, with the reason.
    Missing(String),
    Pending(String),
}
#[derive(Clone, Debug)]
pub struct Check {
    pub budget: Budget,
    pub id: String,
    pub kind: Kind,
    pub outcome: Outcome,
    pub die_c: f64,
    pub other_cpu_pct: f64,
}
impl Budget {
    fn validate(&self) -> Result<()> {
        let what = format!("budget {} {}", self.id, self.metric);
        ensure!(self.max.is_some() != self.min.is_some(), "{what}: exactly one of max and min");
        ensure!(self.metric.rsplit_once('.').is_some(), "{what}: the metric needs a statistic, like gpu.p95");
        ensure!(!self.reason.trim().is_empty() && !self.group.is_empty(), "{what}: a budget needs a reason and a group");
        ensure!(self.state == State::Active || !self.needs.is_empty(), "{what}: a pending budget says what it needs");
        self.limit().with_context(|| what)?;
        Ok(())
    }
    pub fn limit(&self) -> Result<f64> {
        parse_amount(self.max.as_deref().or(self.min.as_deref()).unwrap_or_default())
    }
    pub fn limit_text(&self) -> String {
        match (&self.max, &self.min) {
            (Some(x), _) => format!("≤ {x}"),
            (_, Some(x)) => format!("≥ {x}"),
            _ => String::new(),
        }
    }
    fn judge(&self, r: &Record) -> Check {
        let limit = self.limit().unwrap_or(f64::NAN);
        let (metric, stat) = self.metric.rsplit_once('.').unwrap_or((&self.metric, "median"));
        let kind = r.metrics.get(metric).map_or(Kind::Info, |m| m.kind);
        let outcome = match r.stat(metric, stat) {
            _ if !r.ok() => match &r.status {
                crate::result::Status::Pending(w) => Outcome::Pending(w.clone()),
                crate::result::Status::Failed(w) => Outcome::Broken(w.clone()),
                s => Outcome::Missing(format!("{}: {}", s.name(), s.reason())),
            },
            None => Outcome::Missing(format!("no metric {}", self.metric)),
            Some(value) => {
                let (ok, margin) = match self.max {
                    Some(_) => (value <= limit, if limit != 0.0 { 1.0 - value / limit } else { -value }),
                    None => (value >= limit, if limit != 0.0 { value / limit - 1.0 } else { value }),
                };
                match (ok, r.flags.is_empty() || matches!(kind, Kind::Instr | Kind::Allocs | Kind::Bytes)) {
                    (true, _) => Outcome::Pass { value, margin },
                    (false, true) => Outcome::Over { value, margin },
                    (false, false) => Outcome::Unreliable { value, margin, why: r.flags.join(", ") },
                }
            }
        };
        Check { budget: self.clone(), id: r.id.clone(), kind, outcome, die_c: r.env.die_max_c, other_cpu_pct: r.env.other_cpu_pct }
    }
}
pub fn check(b: &Budgets, r: &Results) -> Vec<Check> {
    let mut out = vec![];
    for x in &b.budgets {
        let none = |o: Outcome| Check { budget: x.clone(), id: x.id.clone(), kind: Kind::Info, outcome: o, die_c: 0.0, other_cpu_pct: 0.0 };
        if x.state == State::Pending {
            out.push(none(Outcome::Pending(x.needs.clone())));
            continue;
        }
        let hits: Vec<&Record> = r.records.iter().filter(|y| matches(&x.id, &y.id)).collect();
        if hits.is_empty() {
            out.push(none(Outcome::Missing("not run".into())));
        }
        out.extend(hits.into_iter().map(|y| x.judge(y)));
    }
    out
}
/// Prints the verdicts. 0 = within budget, 1 = violated, 2 = only disturbed measurements are over, 3 = required results missing.
pub fn print(checks: &[Check], verbose: bool, require_all: bool) -> i32 {
    let (mut over, mut doubt, mut missing, mut pass, mut pending) = (0, 0, 0, 0, 0);
    for c in checks {
        let (word, text, show) = match &c.outcome {
            Outcome::Pass { value, margin } => {
                pass += 1;
                ("ok", format!("{:>12}  {:>6.0}% left", human(c.kind, *value), margin * 100.0), verbose)
            }
            Outcome::Over { value, margin } => {
                over += 1;
                ("OVER", format!("{:>12}  {:>6.0}% over", human(c.kind, *value), -margin * 100.0), true)
            }
            Outcome::Unreliable { value, margin, why } => {
                doubt += 1;
                ("doubtful", format!("{:>12}  {:>6.0}% over, but measured {why}", human(c.kind, *value), -margin * 100.0), true)
            }
            Outcome::Broken(w) => {
                over += 1;
                ("BROKEN", w.clone(), true)
            }
            Outcome::Missing(w) => {
                missing += 1;
                ("missing", w.clone(), verbose || require_all)
            }
            Outcome::Pending(w) => {
                pending += 1;
                ("pending", w.clone(), verbose)
            }
        };
        if show {
            println!("{word:<9} {:<42} {:<18} {:>14}  {text}", c.id, c.budget.metric, c.budget.limit_text());
        }
    }
    println!("{pass} within budget, {over} over or broken, {doubt} doubtful, {missing} without a result, {pending} not measurable yet");
    if over > 0 {
        1
    } else if doubt > 0 {
        2
    } else if require_all && missing > 0 {
        3
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::result::Metric;
    #[test]
    fn patterns() {
        for (p, s, y) in [
            ("a.b", "a.b", true),
            ("a.b", "a.bc", false),
            ("a.*", "a.b.c", true),
            ("*.seek", "fmt.x.seek", true),
            ("f*k", "fmt.seek", true),
            ("a*b*c", "axxbyyc", true),
            ("a*b*c", "axxc", false),
            ("*", "anything", true),
        ] {
            assert_eq!(matches(p, s), y, "{p} {s}");
        }
    }
    #[test]
    fn outcomes() {
        let rec = |v: f64, flags: &[&str]| Record {
            id: "gpu.x".into(),
            metrics: [("gpu".to_string(), Metric::new(Kind::Gpu, &[v]))].into(),
            flags: flags.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let b = Budget {
            id: "gpu.*".into(),
            metric: "gpu.p95".into(),
            max: Some("5 ms".into()),
            reason: "r".into(),
            group: "g".into(),
            ..Default::default()
        };
        b.validate().unwrap();
        assert!(matches!(b.judge(&rec(4e6, &[])).outcome, Outcome::Pass { margin, .. } if (margin - 0.2).abs() < 1e-9));
        assert!(matches!(b.judge(&rec(6e6, &[])).outcome, Outcome::Over { .. }));
        assert!(matches!(b.judge(&rec(6e6, &["hot"])).outcome, Outcome::Unreliable { .. }));
        let broken = Record { status: crate::result::Status::Failed("no picture".into()), ..rec(1e6, &[]) };
        assert_eq!(b.judge(&broken).outcome, Outcome::Broken("no picture".into()));
        assert_eq!(print(&[b.judge(&broken)], false, false), 1, "a broken promise fails the gate");
        let all = Budgets {
            budgets: vec![b, Budget { id: "nothing".into(), metric: "x.max".into(), min: Some("1".into()), ..Default::default() }],
            ..Default::default()
        };
        let r = Results { records: vec![rec(6e6, &[])], ..Default::default() };
        assert_eq!(check(&all, &r).len(), 2);
        assert!(
            Budget { id: "x".into(), metric: "gpu.p95".into(), reason: "r".into(), group: "g".into(), ..Default::default() }
                .validate()
                .is_err()
        );
    }
    #[test]
    fn the_budget_file_is_valid() {
        let b = Budgets::load(&path()).unwrap();
        assert!(b.budgets.len() > 20);
    }
}
