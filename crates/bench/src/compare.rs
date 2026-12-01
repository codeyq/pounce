//! Comparing two runs. A change counts only when it is (1) statistically significant, (2) larger than the noise floor of that kind of
//! number and (3) larger than what independent rounds of the same build differ by.
use crate::result::{Kind, Metric, Record, Results, human};
use crate::stats;
use pn_base::*;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Same,
    Better,
    Worse,
    /// Would be a change, but one of the runs was disturbed.
    Doubtful,
}
#[derive(Clone, Debug)]
pub struct Change {
    pub id: String,
    pub metric: String,
    pub kind: Kind,
    pub a: f64,
    pub b: f64,
    /// Relative change of b against a.
    pub rel: f64,
    pub p: f64,
    /// What the change had to exceed.
    pub noise: f64,
    pub verdict: Verdict,
}
const ALPHA: f64 = 0.001;

/// Judges one metric. `trusted`: neither record is flagged.
pub fn judge(id: &str, name: &str, a: &Metric, b: &Metric, trusted: bool) -> Change {
    let kind = a.kind;
    let (ma, mb) = (a.s.median, b.s.median);
    let base = if ma != 0.0 { ma.abs() } else { mb.abs().max(1e-12) };
    let tested = a.samples.len() >= 5 && b.samples.len() >= 5;
    // with several rounds the rounds are the independent observations
    let (shift, p) =
        if tested { (stats::shift(&a.samples, &b.samples), stats::mann_whitney(&a.samples, &b.samples)) } else { (mb - ma, f64::NAN) };
    let rel = if tested { shift / base } else { (mb - ma) / base };
    let between = a.between() + b.between();
    // a single number per run cannot be tested: demand twice the floor
    let noise = if tested { kind.floor().max(between) } else { (kind.floor() * 2.0).max(between) };
    let counted = matches!(kind, Kind::Allocs | Kind::Count | Kind::Bytes);
    // counts of 0 or 1 change in steps
    let step = !counted || (mb - ma).abs() >= 0.5;
    let real = rel.abs() > noise && step && (!tested || p < ALPHA);
    let worse = (rel > 0.0) != kind.higher_is_better();
    let verdict = match (real, trusted, worse) {
        (false, _, _) => Verdict::Same,
        // instruction and allocation counts do not depend on load or temperature
        (true, false, _) if !matches!(kind, Kind::Instr | Kind::Allocs | Kind::Bytes) => Verdict::Doubtful,
        (true, _, true) => Verdict::Worse,
        (true, _, false) => Verdict::Better,
    };
    Change { id: id.into(), metric: name.into(), kind, a: ma, b: mb, rel, p, noise, verdict }
}
fn records(a: &Record, b: &Record, all: bool) -> Vec<Change> {
    let trusted = a.trusted() && b.trusted();
    let mut v = vec![];
    for (name, ma) in &a.metrics {
        let Some(mb) = b.metrics.get(name) else { continue };
        if ma.kind == Kind::Info {
            continue;
        }
        // wall time of CPU work is only a worse copy of its CPU time
        let shadowed =
            name == "wall" && a.metrics.contains_key("instr") && !a.metrics.contains_key("cpu_all") && !a.metrics.contains_key("gpu");
        if shadowed && !all {
            continue;
        }
        v.push(judge(&a.id, name, ma, mb, trusted));
    }
    v
}
pub fn compare(a: &Results, b: &Results, all: bool) -> Vec<Change> {
    a.records
        .iter()
        .filter(|r| r.ok())
        .filter_map(|r| Some((r, b.get(&r.id).filter(|x| x.ok())?)))
        .flat_map(|(x, y)| records(x, y, all))
        .collect()
}
/// Prints the comparison; the number of regressions.
pub fn print(a: &Results, b: &Results, force: bool, all: bool) -> Result<usize> {
    ensure!(
        force || a.machine.key == b.machine.key,
        "the runs come from different machines ({} / {}); numbers are only comparable on one machine (--force compares anyway)",
        a.machine.line(),
        b.machine.line()
    );
    ensure!(force || a.build.profile == b.build.profile, "one run is a {} build, the other a {} build", a.build.profile, b.build.profile);
    println!("A  {}  commit {}  tree {}  ({})", a.when, a.build.commit, a.build.source, a.build.profile);
    println!("B  {}  commit {}  tree {}  ({})\n", b.when, b.build.commit, b.build.source, b.build.profile);
    let v = compare(a, b, all);
    let mut show: Vec<&Change> = v.iter().filter(|c| c.verdict != Verdict::Same).collect();
    show.sort_by(|x, y| (x.verdict != Verdict::Worse).cmp(&(y.verdict != Verdict::Worse)).then(y.rel.abs().total_cmp(&x.rel.abs())));
    if !show.is_empty() {
        println!("{:<9} {:<44} {:<16} {:>12} {:>12} {:>8} {:>8} {:>9}", "", "benchmark", "metric", "A", "B", "change", "noise", "p");
    }
    for c in &show {
        let w = match c.verdict {
            Verdict::Better => "better",
            Verdict::Worse => "WORSE",
            Verdict::Doubtful => "doubtful",
            Verdict::Same => "same",
        };
        println!(
            "{:<9} {:<44} {:<16} {:>12} {:>12} {:>+7.1}% {:>7.1}% {:>9}",
            w,
            c.id,
            c.metric,
            human(c.kind, c.a),
            human(c.kind, c.b),
            c.rel * 100.0,
            c.noise * 100.0,
            if c.p.is_nan() { "–".into() } else { format!("{:.1e}", c.p) }
        );
    }
    let n = |x: Verdict| v.iter().filter(|c| c.verdict == x).count();
    let missing: Vec<&str> = a.records.iter().filter(|r| r.ok() && !b.get(&r.id).is_some_and(Record::ok)).map(|r| r.id.as_str()).collect();
    println!(
        "\n{} metrics compared: {} better, {} worse, {} doubtful, {} unchanged",
        v.len(),
        n(Verdict::Better),
        n(Verdict::Worse),
        n(Verdict::Doubtful),
        n(Verdict::Same)
    );
    if !missing.is_empty() {
        println!("only in A: {}", missing.join(", "))
    }
    Ok(n(Verdict::Worse))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::Rng;
    fn m(kind: Kind, seed: u64, base: f64) -> Metric {
        let mut r = Rng::new(seed);
        Metric::new(kind, &(0..60).map(|_| base * (1.0 + 0.01 * -(1.0 - r.f64()).ln())).collect::<Vec<_>>())
    }
    #[test]
    fn verdicts() {
        let j = |a: &Metric, b: &Metric, t| judge("x", "m", a, b, t).verdict;
        assert_eq!(j(&m(Kind::Cpu, 1, 100.0), &m(Kind::Cpu, 2, 100.0), true), Verdict::Same);
        assert_eq!(j(&m(Kind::Cpu, 1, 100.0), &m(Kind::Cpu, 2, 103.0), true), Verdict::Same, "below the floor");
        assert_eq!(j(&m(Kind::Cpu, 1, 100.0), &m(Kind::Cpu, 2, 110.0), true), Verdict::Worse);
        assert_eq!(j(&m(Kind::Cpu, 1, 100.0), &m(Kind::Cpu, 2, 90.0), true), Verdict::Better);
        assert_eq!(j(&m(Kind::Rate, 1, 100.0), &m(Kind::Rate, 2, 90.0), true), Verdict::Worse, "fewer per second is worse");
        assert_eq!(j(&m(Kind::Cpu, 1, 100.0), &m(Kind::Cpu, 2, 110.0), false), Verdict::Doubtful);
        assert_eq!(j(&m(Kind::Instr, 1, 100.0), &m(Kind::Instr, 2, 110.0), false), Verdict::Worse, "instructions do not depend on load");
        let alloc = |v: f64| Metric::new(Kind::Allocs, &[v; 10]);
        assert_eq!(j(&alloc(0.0), &alloc(2.0), true), Verdict::Worse);
        assert_eq!(j(&alloc(1.0), &alloc(1.2), true), Verdict::Same);
    }
    #[test]
    fn rounds_that_disagree_hide_small_changes() {
        let noisy = |x: f64| Metric::pool(&[m(Kind::Wall, 1, x * 0.9), m(Kind::Wall, 2, x * 1.1), m(Kind::Wall, 3, x)]);
        assert_eq!(judge("x", "m", &noisy(100.0), &noisy(112.0), true).verdict, Verdict::Same);
        assert_eq!(judge("x", "m", &noisy(100.0), &noisy(160.0), true).verdict, Verdict::Worse);
    }
}
