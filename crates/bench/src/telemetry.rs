//! Temperature, load, power and GPU clock while benchmarks run, from the `thermal` helper that `tools/perf/guard` also uses.
use parking_lot::Mutex;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// From here on the chip may throttle: results are flagged. Thermal state serious or worse counts as hot too.
pub const HOT_C: f64 = 90.0;
/// Heavy benchmarks prefer to start below this, but never wait longer than `MAX_REST` for it.
pub const START_C: f64 = 80.0;
pub const MAX_REST: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reading {
    pub thermal: String,
    pub die_max_c: f64,
    pub die_avg_c: f64,
    pub cpu_busy_pct: f64,
    pub gpu_busy_pct: f64,
    pub load1: f64,
    pub mem_pressure: i64,
    pub gpu_w: Option<f64>,
    pub sys_w: Option<f64>,
    pub gpu_mhz: Option<f64>,
    pub gpu_active_pct: Option<f64>,
    pub fan_rpm: Option<f64>,
}
impl Reading {
    pub fn level(&self) -> u8 {
        match self.thermal.as_str() {
            "fair" => 1,
            "serious" => 2,
            "critical" => 3,
            _ => 0,
        }
    }
    pub fn hot(&self) -> bool {
        self.die_max_c >= HOT_C || self.level() >= 2
    }
}

/// What the machine was like while a benchmark ran.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Window {
    pub before: Reading,
    pub after: Reading,
    pub die_max_c: f64,
    pub die_avg_c: f64,
    pub thermal_worst: u8,
    pub load1: f64,
    /// Share of the whole machine used by other processes, percent.
    pub other_cpu_pct: f64,
    pub gpu_w: Option<f64>,
    pub sys_w: Option<f64>,
    pub gpu_mhz: Option<f64>,
    pub readings: usize,
    /// Seconds spent cooling down before the start.
    pub cooldown_s: f64,
}

struct Feed {
    log: Vec<(Instant, Reading)>,
    alive: bool,
}
pub struct Telemetry {
    child: Mutex<Child>,
    feed: Arc<Mutex<Feed>>,
}
impl Drop for Telemetry {
    fn drop(&mut self) {
        let mut c = self.child.lock();
        let _ = c.kill();
        let _ = c.wait();
    }
}
/// The repository; POUNCE_ROOT overrides it for builds made from a copy of the sources.
pub fn workspace_root() -> PathBuf {
    if let Some(r) = std::env::var_os("POUNCE_ROOT").filter(|r| !r.is_empty()) {
        return r.into();
    }
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.parent().and_then(Path::parent).unwrap_or(here).to_path_buf()
}
impl Telemetry {
    pub fn start(interval_ms: u32) -> Result<Telemetry> {
        let root = workspace_root();
        let tool = root.join("target/tools/thermal");
        if !tool.exists() {
            // the guard builds the helper
            let o = Command::new(root.join("tools/perf/guard")).arg("status").output().context("cannot run tools/perf/guard")?;
            ensure!(tool.exists(), "tools/perf/guard did not build the telemetry helper: {}", String::from_utf8_lossy(&o.stderr));
        }
        let mut child = Command::new(&tool)
            .args(["--watch", &interval_ms.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .with_context(|| format!("cannot start {}", tool.display()))?;
        let out = child.stdout.take().context("telemetry helper has no output")?;
        let feed = Arc::new(Mutex::new(Feed { log: vec![], alive: true }));
        let f = feed.clone();
        sys::spawn("bench.telemetry", sys::Qos::Utility, move || {
            for l in BufReader::new(out).lines() {
                let Ok(l) = l else { break };
                if let Ok(r) = serde_json::from_str::<Reading>(&l) {
                    f.lock().log.push((Instant::now(), r))
                }
            }
            f.lock().alive = false;
        });
        let t = Telemetry { child: Mutex::new(child), feed };
        let end = Instant::now() + Duration::from_secs(5);
        while t.last().is_none() {
            ensure!(Instant::now() < end && t.feed.lock().alive, "the telemetry helper reports nothing");
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(t)
    }
    pub fn last(&self) -> Option<Reading> {
        self.feed.lock().log.last().map(|x| x.1.clone())
    }
    /// The first reading that started after now.
    pub fn fresh(&self) -> Option<Reading> {
        let t = Instant::now();
        let end = t + Duration::from_secs(3);
        while Instant::now() < end {
            if let Some((at, r)) = self.feed.lock().log.last() {
                if *at > t {
                    return Some(r.clone());
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.last()
    }
    /// Readings taken in [a, b].
    pub fn between(&self, a: Instant, b: Instant) -> Vec<(Instant, Reading)> {
        self.feed.lock().log.iter().filter(|(t, _)| *t >= a && *t <= b).cloned().collect()
    }
    /// `own_cpu_ns`: CPU time this process used in [a, b], subtracted from the machine's.
    pub fn window(&self, a: Instant, b: Instant, before: Reading, own_cpu_ns: u64, cooldown_s: f64) -> Window {
        let mut v: Vec<Reading> = self.between(a, b).into_iter().map(|x| x.1).collect();
        let after = self.last().unwrap_or_default();
        if v.is_empty() {
            v.push(after.clone())
        }
        let n = v.len() as f64;
        let avg = |f: &dyn Fn(&Reading) -> f64| v.iter().map(f).sum::<f64>() / n;
        let avg_opt = |f: &dyn Fn(&Reading) -> Option<f64>| {
            let x: Vec<f64> = v.iter().filter_map(f).collect();
            (!x.is_empty()).then(|| x.iter().sum::<f64>() / x.len() as f64)
        };
        let cpus = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let own_pct = 100.0 * own_cpu_ns as f64 / ((b - a).as_nanos().max(1) as f64 * cpus);
        Window {
            die_max_c: v.iter().map(|r| r.die_max_c).fold(before.die_max_c, f64::max),
            die_avg_c: avg(&|r| r.die_avg_c),
            thermal_worst: v.iter().map(Reading::level).fold(before.level(), u8::max),
            load1: avg(&|r| r.load1),
            other_cpu_pct: (avg(&|r| r.cpu_busy_pct) - own_pct).max(0.0),
            gpu_w: avg_opt(&|r| r.gpu_w),
            sys_w: avg_opt(&|r| r.sys_w),
            gpu_mhz: avg_opt(&|r| r.gpu_mhz),
            readings: v.len(),
            cooldown_s,
            before,
            after,
        }
    }
    /// Rests until the die is below `limit` °C, at most `max`; the last reading and the seconds waited.
    pub fn cool_down(&self, limit: f64, max: Duration) -> (Reading, f64) {
        let t0 = Instant::now();
        loop {
            let r = self.fresh().unwrap_or_default();
            if (r.die_max_c < limit && r.level() <= 1) || t0.elapsed() > max {
                return (r, t0.elapsed().as_secs_f64());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reading_parses_and_judges() {
        let r: Reading = serde_json::from_str(
            r#"{"t":1.5,"thermal":"serious","die_max_c":61.2,"die_avg_c":57.5,"cpu_busy_pct":18,"gpu_busy_pct":41,"load1":8.9,"mem_pressure":1,"gpu_w":0.17,"sys_w":null,"gpu_mhz":338,"fan_rpm":4898}"#,
        )
        .unwrap();
        assert_eq!((r.level(), r.hot(), r.sys_w, r.gpu_mhz), (2, true, None, Some(338.0)));
        assert!(!Reading { thermal: "fair".into(), die_max_c: 85.0, ..Default::default() }.hot());
        assert!(Reading { thermal: "fair".into(), die_max_c: 90.5, ..Default::default() }.hot());
    }
}
