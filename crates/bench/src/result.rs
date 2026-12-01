//! What a run leaves behind: machine identity, build identity, one record per benchmark. Times are nanoseconds everywhere.
use crate::stats::{Summary, decimate};
use crate::telemetry::{Window, workspace_root};
use crate::{stats, sys};
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const SCHEMA: u32 = 1;
/// Samples kept per metric: enough for rank tests, small enough to commit.
const KEEP: usize = 128;

/// What a number is, which decides its unit, how it is formatted and what change counts as real.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Elapsed time, ns. Disturbed by everything else that runs.
    Wall,
    /// CPU time of the measured thread or process, ns.
    Cpu,
    /// GPU time, ns.
    Gpu,
    /// Retired instructions: the steadiest measure of CPU work.
    Instr,
    Cycles,
    /// Heap allocations.
    Allocs,
    Bytes,
    /// Events per second; more is better.
    Rate,
    /// Dimensionless; more is better (real-time factors).
    Factor,
    /// Dimensionless; less is better.
    Ratio,
    Count,
    /// nJ.
    Energy,
    Watts,
    Celsius,
    /// Informational, never judged.
    Info,
}
impl Kind {
    pub fn higher_is_better(self) -> bool {
        matches!(self, Kind::Rate | Kind::Factor)
    }
    /// Relative change below which a difference is called noise, whatever the test says.
    pub fn floor(self) -> f64 {
        match self {
            Kind::Instr | Kind::Allocs | Kind::Bytes | Kind::Count => 0.01,
            Kind::Cycles => 0.03,
            Kind::Cpu | Kind::Gpu | Kind::Rate | Kind::Factor => 0.04,
            Kind::Wall | Kind::Energy | Kind::Watts | Kind::Celsius => 0.06,
            Kind::Ratio => 0.05,
            Kind::Info => f64::INFINITY,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Metric {
    pub kind: Kind,
    #[serde(flatten)]
    pub s: Summary,
    /// Medians of independent rounds (fresh processes), when more than one was run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rounds: Vec<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<f64>,
}
/// Five significant digits are far below any noise.
fn short(v: f64) -> f64 {
    if v == 0.0 || !v.is_finite() { v } else { format!("{v:.4e}").parse().unwrap_or(v) }
}
impl Metric {
    pub fn new(kind: Kind, v: &[f64]) -> Metric {
        let mut s = Summary::of(v);
        for x in [&mut s.min, &mut s.p10, &mut s.median, &mut s.mean, &mut s.p90, &mut s.p95, &mut s.p99, &mut s.max, &mut s.mad] {
            *x = short(*x)
        }
        Metric { kind, s, rounds: vec![], samples: decimate(v, KEEP).into_iter().map(short).collect() }
    }
    /// Pools rounds of the same benchmark.
    pub fn pool(rounds: &[Metric]) -> Metric {
        let all: Vec<f64> = rounds.iter().flat_map(|m| m.samples.iter().copied()).collect();
        let mut m = Metric::new(rounds[0].kind, &all);
        m.s.n = rounds.iter().map(|m| m.s.n).sum();
        m.rounds = rounds.iter().map(|m| m.s.median).collect();
        m
    }
    /// Relative spread of the round medians (half range), 0 with a single round.
    pub fn between(&self) -> f64 {
        if self.rounds.len() < 2 {
            return 0.0;
        }
        let s = stats::sorted(&self.rounds);
        let m = stats::quantile(&s, 0.5);
        if m == 0.0 { 0.0 } else { (s[s.len() - 1] - s[0]) / 2.0 / m.abs() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "status", content = "reason")]
pub enum Status {
    #[default]
    Ok,
    /// The product cannot do this yet, or a hook is missing.
    Pending(String),
    /// Cannot run here (fixture missing, feature not built).
    Skipped(String),
    Failed(String),
}
impl Status {
    pub fn name(&self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Pending(_) => "pending",
            Status::Skipped(_) => "skipped",
            Status::Failed(_) => "FAILED",
        }
    }
    pub fn reason(&self) -> &str {
        match self {
            Status::Ok => "",
            Status::Pending(r) | Status::Skipped(r) | Status::Failed(r) => r,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub id: String,
    pub about: String,
    #[serde(flatten)]
    pub status: Status,
    pub metrics: BTreeMap<String, Metric>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// Why the numbers deserve suspicion: hot, busy, GPU busy, memory pressure. Disturbed results are kept and flagged, never refused.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<String>,
    pub env: Window,
    /// Source state and time of measurement.
    pub source: String,
    pub when: String,
    pub secs: f64,
}
impl Record {
    pub fn ok(&self) -> bool {
        self.status == Status::Ok
    }
    pub fn trusted(&self) -> bool {
        self.ok() && self.flags.is_empty()
    }
    /// How much the machine was busy with other things; 0 for an undisturbed result.
    pub fn disturbance(&self) -> f64 {
        if self.flags.is_empty() {
            0.0
        } else {
            1.0 + self.env.other_cpu_pct + self.env.before.gpu_busy_pct + (self.env.die_max_c - 80.0).max(0.0) * 5.0
        }
    }
    pub fn stat(&self, metric: &str, stat: &str) -> Option<f64> {
        self.metrics.get(metric)?.s.get(stat)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Machine {
    /// Results are only comparable between equal keys.
    pub key: String,
    pub model: String,
    pub chip: String,
    pub p_cores: u64,
    pub e_cores: u64,
    pub gpu_cores: u64,
    pub memory_gb: u64,
    pub os: String,
}
impl Machine {
    pub fn this() -> Machine {
        let gpu_cores = std::process::Command::new("/usr/sbin/ioreg")
            .args(["-r", "-d", "1", "-w", "0", "-c", "IOAccelerator"])
            .output()
            .ok()
            .and_then(|o| {
                let s = String::from_utf8_lossy(&o.stdout).into_owned();
                let i = s.find("\"gpu-core-count\" = ")? + 19;
                s[i..].chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
            })
            .unwrap_or(0);
        let mut m = Machine {
            key: String::new(),
            model: sys::sysctl_str(c"hw.model").unwrap_or_default(),
            chip: sys::sysctl_str(c"machdep.cpu.brand_string").unwrap_or_default(),
            p_cores: sys::sysctl_u64(c"hw.perflevel0.physicalcpu").unwrap_or(0),
            e_cores: sys::sysctl_u64(c"hw.perflevel1.physicalcpu").unwrap_or(0),
            gpu_cores,
            memory_gb: pn_base::sys::physical_memory() >> 30,
            os: format!(
                "{} ({})",
                sys::sysctl_str(c"kern.osproductversion").unwrap_or_default(),
                sys::sysctl_str(c"kern.osversion").unwrap_or_default()
            ),
        };
        let id = format!("{:02x?}{}{}{}{}", sys::host_uuid(), m.model, m.chip, m.memory_gb, m.gpu_cores);
        m.key = format!("{:016x}", hash64(id.as_bytes(), 0x70_65_72_66));
        m
    }
    pub fn line(&self) -> String {
        format!(
            "{} ({}, {}P+{}E, {}-core GPU, {} GB), macOS {}",
            self.chip, self.model, self.p_cores, self.e_cores, self.gpu_cores, self.memory_gb, self.os
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Build {
    pub version: String,
    /// Hash of every source of the tree this binary was built from, compiled in by build.rs: what is measured, whatever the folder says.
    pub source: String,
    /// Its commit; "+changes" when it had uncommitted ones.
    pub commit: String,
    pub profile: String,
    pub features: Vec<String>,
}
impl Build {
    pub fn this() -> Build {
        Build {
            version: env!("CARGO_PKG_VERSION").into(),
            source: env!("PN_TREE")[..10].into(),
            commit: env!("PN_COMMIT").into(),
            profile: if cfg!(debug_assertions) { "debug" } else { "release" }.into(),
            features: features().into_iter().map(String::from).collect(),
        }
    }
}
pub fn features() -> Vec<&'static str> {
    let all: &[(&str, bool)] = &[
        ("color", cfg!(feature = "color")),
        ("model", cfg!(feature = "model")),
        ("demux", cfg!(feature = "demux")),
        ("gpu", cfg!(feature = "gpu")),
        ("media", cfg!(feature = "media")),
        ("render", cfg!(feature = "render")),
        ("audio", cfg!(feature = "audio")),
        ("engine", cfg!(feature = "engine")),
        ("commands", cfg!(feature = "commands")),
        ("mcp", cfg!(feature = "mcp")),
        ("ui", cfg!(feature = "ui")),
        ("views", cfg!(feature = "views")),
    ];
    all.iter().filter(|x| x.1).map(|x| x.0).collect()
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Results {
    pub schema: u32,
    pub when: String,
    pub machine: Machine,
    pub build: Build,
    pub records: Vec<Record>,
}
impl Results {
    pub fn new() -> Results {
        Results { schema: SCHEMA, when: timestamp(), machine: Machine::this(), build: Build::this(), records: vec![] }
    }
    pub fn get(&self, id: &str) -> Option<&Record> {
        self.records.iter().find(|r| r.id == id)
    }
    pub fn load(p: &Path) -> Result<Results> {
        let s = std::fs::read_to_string(p).with_context(|| format!("cannot open {}", p.display()))?;
        let r: Results = serde_json::from_str(&s).with_context(|| format!("{} is not a benchmark result", p.display()))?;
        ensure!(r.schema == SCHEMA, "{} has result format {}, this build reads {SCHEMA}", p.display(), r.schema);
        Ok(r)
    }
    pub fn save(&self, p: &Path) -> Result<()> {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?
        }
        write_atomic(p, serde_json::to_string_pretty(self)?.as_bytes())
    }
    /// Newer records replace older ones of the same id, except that of two measurements of the same source the less disturbed one stays.
    pub fn merge(&mut self, newer: Results) {
        for r in newer.records {
            match self.records.iter_mut().find(|x| x.id == r.id) {
                Some(old) if old.ok() && r.ok() && old.source == r.source && old.disturbance() < r.disturbance() => {}
                // an attempt that was skipped does not erase a measurement; one that failed does
                Some(old) if r.ok() || !old.ok() || matches!(r.status, Status::Failed(_)) => *old = r,
                Some(_) => {}
                None => self.records.push(r),
            }
        }
        (self.schema, self.when, self.machine, self.build) = (newer.schema, newer.when, newer.machine, newer.build);
        self.records.sort_by(|a, b| a.id.cmp(&b.id));
    }
    /// Without raw samples, for the history.
    pub fn compact(&self) -> Results {
        let mut r = self.clone();
        for x in &mut r.records {
            for m in x.metrics.values_mut() {
                m.samples.clear()
            }
        }
        r
    }
}
/// Local time as "2026-11-25 00:40:12".
pub fn timestamp() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    pn_base::sys::local_time(t as i64)
}
/// Merged latest results of this machine.
pub fn store_path() -> PathBuf {
    workspace_root().join("target/perf/latest.json")
}

/// "1.23 ms", "4.5 M", "12.3 fps".
pub fn human(kind: Kind, v: f64) -> String {
    if !v.is_finite() {
        return "–".into();
    }
    let si = |v: f64, unit: &str| {
        let a = v.abs();
        let (k, p) = if a >= 1e9 {
            (1e9, " G")
        } else if a >= 1e6 {
            (1e6, " M")
        } else if a >= 1e4 {
            (1e3, " k")
        } else {
            (1.0, if unit.is_empty() { "" } else { " " })
        };
        format!("{}{p}{unit}", digits(v / k))
    };
    match kind {
        Kind::Wall | Kind::Cpu | Kind::Gpu => {
            let a = v.abs();
            if a >= 1e9 {
                format!("{} s", digits(v / 1e9))
            } else if a >= 1e6 {
                format!("{} ms", digits(v / 1e6))
            } else if a >= 1e3 {
                format!("{} µs", digits(v / 1e3))
            } else {
                format!("{} ns", digits(v))
            }
        }
        Kind::Bytes => {
            let a = v.abs();
            if a >= 1073741824.0 {
                format!("{} GB", digits(v / 1073741824.0))
            } else if a >= 1048576.0 {
                format!("{} MB", digits(v / 1048576.0))
            } else if a >= 1024.0 {
                format!("{} kB", digits(v / 1024.0))
            } else {
                format!("{} B", digits(v))
            }
        }
        Kind::Energy => {
            if v.abs() >= 1e9 {
                format!("{} J", digits(v / 1e9))
            } else if v.abs() >= 1e6 {
                format!("{} mJ", digits(v / 1e6))
            } else {
                format!("{} µJ", digits(v / 1e3))
            }
        }
        Kind::Rate => format!("{} /s", digits(v)),
        Kind::Factor => format!("{}×", digits(v)),
        Kind::Watts => format!("{} W", digits(v)),
        Kind::Celsius => format!("{v:.1} °C"),
        Kind::Instr | Kind::Cycles | Kind::Allocs | Kind::Count | Kind::Ratio | Kind::Info => si(v, "").trim().to_string(),
    }
}
fn digits(v: f64) -> String {
    let a = v.abs();
    if a == 0.0 {
        "0".into()
    } else if a >= 100.0 {
        format!("{v:.0}")
    } else if a >= 10.0 {
        format!("{v:.1}")
    } else if a >= 1.0 {
        format!("{v:.2}")
    } else {
        format!("{v:.3}")
    }
}
/// "8.33 ms", "100 µs", "60 fps", "1.5", "2 GB" in the base unit of results.
pub fn parse_amount(s: &str) -> Result<f64> {
    let s = s.trim();
    let i = s.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e'))).unwrap_or(s.len());
    let v: f64 = s[..i].parse().with_context(|| format!("'{s}' does not start with a number"))?;
    Ok(v * match s[i..].trim() {
        "" | "ns" | "fps" | "/s" | "°C" | "W" | "x" | "×" | "nJ" | "B" => 1.0,
        "us" | "µs" | "uJ" | "µJ" | "k" => 1e3,
        "ms" | "mJ" | "M" => 1e6,
        "s" | "J" | "G" => 1e9,
        "kB" => 1024.0,
        "MB" => 1048576.0,
        "GB" => 1073741824.0,
        "%" => 0.01,
        u => bail!("unknown unit '{u}' in '{s}'"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn amounts() {
        for (s, v) in
            [("8.33 ms", 8.33e6), ("100µs", 1e5), ("2 GB", 2147483648.0), ("1.5", 1.5), ("60 fps", 60.0), ("5 %", 0.05), ("12 °C", 12.0)]
        {
            assert!((parse_amount(s).unwrap() - v).abs() < 1e-6 * v, "{s}");
        }
        assert!(parse_amount("3 bananas").is_err() && parse_amount("ms").is_err());
        assert_eq!(human(Kind::Wall, 8.33e6), "8.33 ms");
        assert_eq!(human(Kind::Instr, 1_234_567.0), "1.23 M");
        assert_eq!(human(Kind::Bytes, 3.0 * 1048576.0), "3.00 MB");
    }
    #[test]
    fn round_trip_and_merge() {
        let mut a = Results { schema: SCHEMA, ..Default::default() };
        a.records.push(Record {
            id: "x".into(),
            metrics: [("wall".to_string(), Metric::new(Kind::Wall, &[1.0, 2.0, 3.0]))].into(),
            ..Default::default()
        });
        let s = serde_json::to_string(&a).unwrap();
        let b: Results = serde_json::from_str(&s).unwrap();
        assert_eq!(a, b);
        let mut c = a.clone();
        c.records[0].status = Status::Skipped("no fixture".into());
        c.records.push(Record { id: "a".into(), ..Default::default() });
        a.merge(c);
        assert_eq!(a.records.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a", "x"]);
        assert!(a.get("x").unwrap().ok(), "a skip keeps the last measurement");
        let mut busy = a.clone();
        let r = busy.records.iter_mut().find(|r| r.id == "x").unwrap();
        (r.flags, r.secs) = (vec!["busy".into()], 9.0);
        a.merge(busy.clone());
        assert_eq!(a.get("x").unwrap().secs, 0.0, "an undisturbed measurement of the same source stays");
        busy.records[1].source = "newer".into();
        a.merge(busy);
        assert_eq!(a.get("x").unwrap().secs, 9.0, "new source, new result");
        let mut broken = a.clone();
        broken.records.iter_mut().for_each(|r| r.status = Status::Failed("no picture".into()));
        a.merge(broken);
        assert!(!a.get("x").unwrap().ok(), "a failure is not hidden by an older success");
    }
    #[test]
    fn pooled_rounds() {
        let m = Metric::pool(&[Metric::new(Kind::Cpu, &[10.0; 5]), Metric::new(Kind::Cpu, &[12.0; 5])]);
        assert_eq!((m.s.n, m.rounds.clone()), (10, vec![10.0, 12.0]));
        assert!((m.between() - 1.0 / 11.0).abs() < 1e-9);
    }
}
