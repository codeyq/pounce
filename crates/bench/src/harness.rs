//! Sampling: warm-up, calibrated batches, per-sample counters. A benchmark body gets a `Cx` and reports metrics through it.
use crate::result::{Kind, Metric, Record, Status, timestamp};
use crate::telemetry::{HOT_C, MAX_REST, Reading, START_C, Telemetry, Window};
use crate::{alloc, sys};
use pn_base::*;
use std::collections::BTreeMap;
use std::hint::black_box;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::time::{Duration, Instant};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Speed {
    Quick,
    Normal,
    Thorough,
}
#[derive(Clone, Debug)]
pub struct Opts {
    pub speed: Speed,
    /// Length of one soak test.
    pub soak: Duration,
    /// Report where the measured code allocates (slow, numbers are useless).
    pub sites: bool,
    /// Keep every benchmark busy this long, for profilers.
    pub hold: Option<Duration>,
}
impl Default for Opts {
    fn default() -> Opts {
        Opts { speed: Speed::Quick, soak: Duration::from_secs(20), sites: false, hold: None }
    }
}
/// Longest soak without `--long`: a Mac is not a toaster.
pub const MAX_SOAK: Duration = Duration::from_secs(180);

/// The key tier answers "are the promises kept" in under 90 s; everything else runs on request, at version gates.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Tier {
    Key,
    Full,
}

/// What a benchmark loads; decides cool-down before it and which disturbance matters.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Weight {
    /// One thread for a second or two.
    Cpu,
    Gpu,
    /// Media engine, usually with the GPU.
    Media,
    /// Everything at once, for tens of seconds.
    System,
}
pub type Body = Box<dyn Fn(&mut Cx) -> Result<()>>;
pub struct Case {
    pub id: String,
    pub about: String,
    pub weight: Weight,
    pub tier: Tier,
    /// Uses the hardware video encoder (see `encoder`).
    pub encodes: bool,
    pub body: Body,
}
/// Collects the cases of all suites.
#[derive(Default)]
pub struct Suite {
    pub cases: Vec<Case>,
}
impl Suite {
    pub fn add(&mut self, weight: Weight, id: impl Into<String>, about: impl Into<String>, body: impl Fn(&mut Cx) -> Result<()> + 'static) {
        let id = id.into();
        debug_assert!(self.cases.iter().all(|c| c.id != id), "duplicate benchmark {id}");
        self.cases.push(Case { id, about: about.into(), weight, tier: Tier::Full, encodes: false, body: Box::new(body) })
    }
    /// Belongs to the key tier: the case added last.
    pub fn key(&mut self) {
        if let Some(c) = self.cases.last_mut() {
            c.tier = Tier::Key
        }
    }
    /// Uses the hardware video encoder: the case added last.
    pub fn encodes(&mut self) {
        if let Some(c) = self.cases.last_mut() {
            c.encodes = true
        }
    }
    /// A promise of the product that cannot be measured yet.
    pub fn pending(&mut self, id: impl Into<String>, about: impl Into<String>, why: impl Into<String>) {
        let why = why.into();
        self.add(Weight::Cpu, id, about, move |_| Err(pending(&why)))
    }
}

/// Reasons for not measuring travel as errors.
#[derive(Debug)]
pub struct NoResult(pub Status);
impl std::fmt::Display for NoResult {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}: {}", self.0.name(), self.0.reason())
    }
}
impl std::error::Error for NoResult {}
/// The error type of `pn_base::Result`.
pub type Error = <Result<()> as IntoErr>::E;
pub trait IntoErr {
    type E;
}
impl<E> IntoErr for std::result::Result<(), E> {
    type E = E;
}
pub fn pending(why: &str) -> Error {
    NoResult(Status::Pending(why.into())).into()
}
pub fn skipped(why: &str) -> Error {
    NoResult(Status::Skipped(why.into())).into()
}
fn status_of(e: &Error) -> Status {
    if let Some(n) = e.downcast_ref::<NoResult>() {
        return n.0.clone();
    }
    // results are shared: paths are relative to the repository
    let s = format!("{e:#}").replace(&format!("{}/", crate::telemetry::workspace_root().display()), "");
    // contract stubs of crates under construction
    if s.contains("not implemented") || s.contains("not available") { Status::Pending(s) } else { Status::Failed(s) }
}

struct Plan {
    warm: Duration,
    budget: Duration,
    min: usize,
    max: usize,
}
/// Per-sample deltas of everything that can be counted on this thread.
struct Sample {
    wall: f64,
    c: sys::Counters,
    a: alloc::Count,
}
fn sample<R>(f: impl FnOnce() -> R) -> (R, Sample) {
    let (a0, c0, t0) = (alloc::thread(), sys::counters(), Instant::now());
    let r = f();
    let wall = t0.elapsed().as_nanos() as f64;
    let (c, a) = (sys::counters() - c0, alloc::thread() - a0);
    (r, Sample { wall, c, a })
}
/// Events of several kinds in one sequence (a film opened, then its first edit, ...): each is timed and counted where it happens and reported under its
/// own name (`Cx::steps`).
pub struct Steps(Vec<Vec<Sample>>);
impl Steps {
    pub fn new(kinds: usize) -> Steps {
        Steps((0..kinds).map(|_| vec![]).collect())
    }
    pub fn time<R>(&mut self, kind: usize, f: impl FnOnce() -> R) -> R {
        let (r, s) = sample(f);
        self.0[kind].push(s);
        r
    }
}
/// Allocations traced per benchmark with `--sites`.
const TRACED: u32 = 600;
/// Traces the allocations of one extra call.
pub fn traced<R>(on: bool, f: impl FnOnce() -> R) -> Option<R> {
    if !on {
        return None;
    }
    alloc::trace(TRACED);
    let r = f();
    alloc::trace(0);
    Some(r)
}

pub struct Cx {
    pub opts: Opts,
    pub telemetry: Option<Arc<Telemetry>>,
    metrics: BTreeMap<String, Metric>,
    params: BTreeMap<String, String>,
    notes: Vec<String>,
    /// GPU samples vary far more than a fixed amount of work alone on the GPU does.
    gpu_contended: bool,
}
impl Cx {
    fn plan(&self) -> Plan {
        let ms = Duration::from_millis;
        if let Some(d) = self.opts.hold {
            return Plan { warm: ms(40), budget: d, min: 8, max: usize::MAX };
        }
        match self.opts.speed {
            Speed::Quick => Plan { warm: ms(40), budget: ms(250), min: 8, max: 64 },
            Speed::Normal => Plan { warm: ms(150), budget: ms(900), min: 20, max: 200 },
            Speed::Thorough => Plan { warm: ms(400), budget: ms(3000), min: 40, max: 500 },
        }
    }
    /// Scales a repetition count with the chosen speed.
    pub fn scaled(&self, normal: usize) -> usize {
        if let Some(d) = self.opts.hold {
            return normal * (d.as_secs_f64() * 4.0).ceil() as usize;
        }
        match self.opts.speed {
            Speed::Quick => (normal / 4).max(3),
            Speed::Normal => normal,
            Speed::Thorough => normal * 3,
        }
    }
    pub fn secs(&self, normal: f64) -> Duration {
        if let Some(d) = self.opts.hold {
            return d;
        }
        Duration::from_secs_f64(match self.opts.speed {
            Speed::Quick => normal * 0.4,
            Speed::Normal => normal,
            Speed::Thorough => normal * 2.5,
        })
    }
    pub fn param(&mut self, k: &str, v: impl ToString) {
        self.params.insert(k.into(), v.to_string());
    }
    pub fn note(&mut self, s: impl Into<String>) {
        self.notes.push(s.into())
    }
    pub fn metric(&mut self, name: &str, kind: Kind, v: &[f64]) {
        if !v.is_empty() {
            self.metrics.insert(name.into(), Metric::new(kind, v));
        }
    }
    pub fn value(&mut self, name: &str, kind: Kind, v: f64) {
        self.metric(name, kind, &[v])
    }
    fn report(&mut self, prefix: &str, s: &[Sample], iters: f64) {
        let name = |n: &str| if prefix.is_empty() { n.to_string() } else { format!("{prefix}.{n}") };
        let per = |f: &dyn Fn(&Sample) -> f64| s.iter().map(|x| f(x) / iters).collect::<Vec<_>>();
        self.metric(&name("wall"), Kind::Wall, &per(&|x| x.wall));
        self.metric(&name("cpu"), Kind::Cpu, &per(&|x| x.c.cpu_ns as f64));
        if s.iter().any(|x| x.c.instructions > 0) {
            self.metric(&name("instr"), Kind::Instr, &per(&|x| x.c.instructions as f64));
            self.metric(&name("cycles"), Kind::Cycles, &per(&|x| x.c.cycles as f64));
        }
        self.metric(&name("allocs"), Kind::Allocs, &per(&|x| x.a.calls as f64));
        self.metric(&name("alloc_bytes"), Kind::Bytes, &per(&|x| x.a.bytes as f64));
        let e: f64 = s.iter().map(|x| x.c.e_cycles as f64).sum();
        let all: f64 = s.iter().map(|x| x.c.cycles as f64).sum();
        if all > 0.0 && e / all > 0.05 {
            self.note(format!("{:.0} % of the cycles ran on efficiency cores", 100.0 * e / all))
        }
    }
    /// Deterministic work on this thread. Batches are sized so that clock resolution does not matter.
    pub fn cpu<R>(&mut self, mut f: impl FnMut() -> R) {
        self.cpu_with(|| (), |()| f())
    }
    /// Like `cpu` with fresh input for every call; preparing inputs and dropping results is not measured.
    pub fn cpu_with<S, R>(&mut self, setup: impl FnMut() -> S, f: impl FnMut(S) -> R) {
        self.cpu_named("", setup, f)
    }
    pub fn cpu_named<S, R>(&mut self, name: &str, mut setup: impl FnMut() -> S, mut f: impl FnMut(S) -> R) {
        let p = self.plan();
        sys::use_performance_cores();
        // warm up and find the batch size
        let (t0, mut iters, mut spent) = (Instant::now(), 0u64, Duration::ZERO);
        while iters < 3 || (t0.elapsed() < p.warm && iters < 1_000_000) {
            let s = setup();
            let t = Instant::now();
            black_box(f(black_box(s)));
            spent += t.elapsed();
            iters += 1;
        }
        if self.opts.sites {
            let s = setup();
            traced(true, || black_box(f(black_box(s))));
        }
        let one = spent.as_secs_f64() / iters as f64;
        let batch = ((300e-6 / one.max(1e-10)).ceil() as usize).clamp(1, if size_of::<S>() == 0 { 10_000_000 } else { 4096 });
        let (t0, mut v) = (Instant::now(), vec![]);
        while v.len() < p.min || (t0.elapsed() < p.budget && v.len() < p.max) {
            // slow bodies: give up on many samples rather than run for minutes
            if t0.elapsed() > p.budget * 8 && v.len() >= 5 {
                break;
            }
            if size_of::<S>() == 0 && size_of::<R>() == 0 {
                let (_, s) = sample(|| {
                    for _ in 0..batch {
                        black_box(f(black_box(setup())));
                    }
                });
                v.push(s);
            } else if size_of::<S>() == 0 {
                let (_, s) = sample(|| {
                    for _ in 0..batch {
                        drop(black_box(f(black_box(setup()))));
                    }
                });
                v.push(s);
            } else {
                let inputs: Vec<S> = (0..batch).map(|_| setup()).collect();
                let mut out: Vec<R> = Vec::with_capacity(batch);
                let (_, s) = sample(|| {
                    for x in inputs {
                        out.push(black_box(f(black_box(x))));
                    }
                });
                drop(out);
                v.push(s);
            }
        }
        self.report(name, &v, batch as f64);
    }
    /// Single events whose distribution matters (an edit, a seek). `f` gets the event number.
    pub fn events(&mut self, name: &str, n: usize, mut f: impl FnMut(usize) -> Result<()>) -> Result<()> {
        sys::use_performance_cores();
        let mut v = Vec::with_capacity(n);
        let u0 = sys::usage();
        for i in 0..n {
            let (r, s) = sample(|| f(i));
            r?;
            v.push(s);
        }
        if let Some(r) = traced(self.opts.sites, || f(n)) {
            r?
        }
        let u = sys::usage() - u0;
        self.report(name, &v, 1.0);
        // work done by other threads on behalf of the events
        let key = if name.is_empty() { "cpu_all".to_string() } else { format!("{name}.cpu_all") };
        self.value(&key, Kind::Cpu, u.cpu_ns as f64 / n.max(1) as f64);
        Ok(())
    }
    /// What `Steps` timed, each kind under its name.
    pub fn steps(&mut self, names: &[&str], s: Steps) {
        for (n, v) in names.iter().zip(&s.0) {
            self.report(n, v, 1.0)
        }
    }
    /// GPU work: `f` encodes and commits one frame. One frame at a time: a command buffer's time includes whatever overlaps it, and buffers
    /// in flight overlap each other. A GPU that idles between frames lowers its clock, so the minimum is the cost. Reports GPU time, wall
    /// time from encoding to completion, and the CPU cost of encoding.
    pub fn gpu(&mut self, mut f: impl FnMut(usize) -> Result<GpuSample>) -> Result<()> {
        let p = self.plan();
        sys::use_performance_cores();
        let mut i = 0;
        let mut frame = || -> Result<(f64, f64, Sample)> {
            let t = Instant::now();
            let (gpu, encode) = f(i)?.finish()?;
            i += 1;
            Ok((gpu, t.elapsed().as_nanos() as f64, encode))
        };
        // caches, pipelines and clocks settle
        let (t0, mut k) = (Instant::now(), 0);
        while k < 8 || (t0.elapsed() < p.warm * 2 && k < 60) {
            frame()?;
            k += 1;
        }
        if self.opts.sites {
            // ends when the encode part does
            alloc::trace(TRACED);
            frame()?;
        }
        let (t0, mut gpu, mut wall, mut enc) = (Instant::now(), vec![], vec![], vec![]);
        while gpu.len() < p.min || (t0.elapsed() < p.budget && gpu.len() < p.max) {
            if t0.elapsed() > p.budget * 8 && gpu.len() >= 5 {
                break;
            }
            let (g, w, e) = frame()?;
            gpu.push(g);
            wall.push(w);
            enc.push(e);
        }
        self.metric("gpu", Kind::Gpu, &gpu);
        self.metric("wall", Kind::Wall, &wall);
        self.report("encode", &enc, 1.0);
        self.gpu_spread(&gpu);
        Ok(())
    }
    /// Flags the result when equal frames took very different GPU time: alone on the GPU they spread by clock steps only.
    pub fn gpu_spread(&mut self, gpu: &[f64]) {
        let s = crate::stats::Summary::of(gpu);
        self.gpu_contended |= s.n > 4 && s.median > s.min * 2.0 && s.median > 200e3;
    }
}
/// One committed GPU frame: its encode cost, and how to wait for it.
pub struct GpuSample {
    encode: Sample,
    finish: Box<dyn FnOnce() -> Result<f64>>,
}
impl GpuSample {
    /// `encode` runs on the CPU and is measured; `finish` waits and returns GPU milliseconds.
    pub fn run<T: 'static>(encode: impl FnOnce() -> Result<T>, finish: impl FnOnce(T) -> Result<f64> + 'static) -> Result<GpuSample> {
        let (r, s) = sample(encode);
        alloc::trace(0);
        let t = r?;
        Ok(GpuSample { encode: s, finish: Box::new(move || finish(t)) })
    }
    /// GPU nanoseconds and encode cost.
    fn finish(self) -> Result<(f64, Sample)> {
        Ok(((self.finish)()? * 1e6, self.encode))
    }
}

/// Follows the memory footprint while a benchmark runs.
struct MemoryWatch {
    stop: Arc<AtomicBool>,
    peak: Arc<AtomicU64>,
    h: Option<std::thread::JoinHandle<()>>,
}
impl MemoryWatch {
    fn start() -> MemoryWatch {
        let (stop, peak) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(sys::usage().footprint)));
        let (s, p) = (stop.clone(), peak.clone());
        let h = pn_base::sys::spawn("bench.memory", pn_base::sys::Qos::Utility, move || {
            while !s.load(Relaxed) {
                p.fetch_max(sys::usage().footprint, Relaxed);
                std::thread::sleep(Duration::from_millis(25));
            }
        });
        MemoryWatch { stop, peak, h: Some(h) }
    }
    fn finish(mut self) -> u64 {
        self.stop.store(true, Relaxed);
        if let Some(h) = self.h.take() {
            let _ = h.join();
        }
        self.peak.load(Relaxed)
    }
}

pub struct Runner {
    pub opts: Opts,
    pub telemetry: Option<Arc<Telemetry>>,
    pub source: String,
    pub last_heavy: std::cell::Cell<Option<Instant>>,
    /// How long this run may still wait for calm moments (`--patient`). Waiting blocks nobody.
    pub patience: std::cell::Cell<Duration>,
    /// How long this run may still rest in total: on a machine that others keep warm, resting before every benchmark cools nothing.
    pub rest_left: std::cell::Cell<Duration>,
}
/// Nobody else is using what this benchmark measures.
fn calm(w: Weight, r: &Reading) -> bool {
    let (cpu, gpu) = match w {
        Weight::Cpu => (70.0, 101.0),
        Weight::Gpu => (95.0, 20.0),
        Weight::Media | Weight::System => (25.0, 20.0),
    };
    r.cpu_busy_pct < cpu && r.gpu_busy_pct < gpu && !r.hot()
}
impl Runner {
    fn wait_for_calm(&self, w: Weight) {
        let Some(t) = &self.telemetry else { return };
        let t0 = Instant::now();
        let mut good = 0;
        while good < 3 && t0.elapsed() < self.patience.get() {
            good = if t.fresh().is_some_and(|r| calm(w, &r)) { good + 1 } else { 0 };
        }
        self.patience.set(self.patience.get().saturating_sub(t0.elapsed()));
    }
    /// A short rest before heavy work when the chip is warm, so that consecutive benchmarks start alike. Never refuses.
    fn rest(&self, w: Weight) -> (Reading, f64) {
        let Some(t) = &self.telemetry else { return Default::default() };
        if !self.patience.get().is_zero() {
            self.wait_for_calm(w)
        }
        // a profiler waits for the code, not for the chip
        if self.opts.hold.is_some() {
            return (t.last().unwrap_or_default(), 0.0);
        }
        let cool = || {
            let (r, secs) = t.cool_down(START_C, MAX_REST.min(self.rest_left.get()));
            self.rest_left.set(self.rest_left.get().saturating_sub(Duration::from_secs_f64(secs)));
            (r, secs)
        };
        match w {
            Weight::Cpu => (t.last().unwrap_or_default(), 0.0),
            Weight::Gpu => cool(),
            Weight::Media | Weight::System => {
                // the GPU load reading must not be our own previous benchmark
                if let Some(at) = self.last_heavy.get() {
                    std::thread::sleep(Duration::from_millis(1200).saturating_sub(at.elapsed()))
                }
                cool()
            }
        }
    }
    pub fn run(&self, c: &Case) -> Record {
        let mut rec =
            Record { id: c.id.clone(), about: c.about.clone(), source: self.source.clone(), when: timestamp(), ..Default::default() };
        if let Some(why) = c.encodes.then(crate::encoder::refusal).flatten() {
            rec.status = Status::Skipped(why.into());
            return rec;
        }
        let (before, rested) = self.rest(c.weight);
        let mut cx = Cx {
            opts: self.opts.clone(),
            telemetry: self.telemetry.clone(),
            metrics: Default::default(),
            params: Default::default(),
            notes: vec![],
            gpu_contended: false,
        };
        let watch = (c.weight != Weight::Cpu).then(MemoryWatch::start);
        let (u0, t0) = (sys::usage(), Instant::now());
        let r = catch_unwind(AssertUnwindSafe(|| (c.body)(&mut cx)));
        let t1 = Instant::now();
        let u = sys::usage() - u0;
        rec.secs = ((t1 - t0).as_secs_f64() * 100.0).round() / 100.0;
        if let Some(w) = watch {
            let peak = w.finish();
            self.last_heavy.set(Some(Instant::now()));
            cx.value("mem_peak", Kind::Bytes, peak as f64);
            cx.value("mem_growth", Kind::Info, u.footprint as f64 - u0.footprint as f64);
        }
        rec.status = match r {
            Ok(Ok(())) => Status::Ok,
            Ok(Err(e)) => status_of(&e),
            Err(p) => {
                let m = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                Status::Failed(format!("panic: {m}"))
            }
        };
        let contended = cx.gpu_contended;
        (rec.metrics, rec.params, rec.notes) = (cx.metrics, cx.params, cx.notes);
        if let Some(t) = &self.telemetry {
            rec.env = t.window(t0, t1, before, u.cpu_ns, (rested * 10.0).round() / 10.0);
            rec.flags = flags(c.weight, &rec.env);
        }
        if contended {
            rec.flags.push("GPU shared with another process".into())
        }
        rec
    }
}
/// What may have disturbed the measurement.
fn flags(weight: Weight, w: &Window) -> Vec<String> {
    let mut f = vec![];
    if w.die_max_c >= HOT_C || w.thermal_worst >= 2 {
        f.push(format!("hot ({:.0} °C)", w.die_max_c))
    }
    // one thread on a 14-core machine does not notice a few busy neighbours, and GPU time hardly depends on the CPU at all; decoding,
    // playback and export need several cores at once
    let limit = match weight {
        Weight::Cpu => 70.0,
        Weight::Gpu => 101.0,
        Weight::Media | Weight::System => 25.0,
    };
    if w.other_cpu_pct > limit {
        f.push(format!("busy ({:.0} % CPU by others)", w.other_cpu_pct))
    }
    if matches!(weight, Weight::Media | Weight::System) && w.before.gpu_busy_pct > 30.0 {
        f.push(format!("GPU busy ({:.0} % before)", w.before.gpu_busy_pct))
    }
    if w.before.mem_pressure >= 2 {
        f.push("memory pressure".into())
    }
    f
}

#[cfg(test)]
impl Cx {
    /// A case outside of a run. `hold`: how long it measures.
    pub fn bare(hold: Option<Duration>) -> Cx {
        Cx {
            opts: Opts { hold, ..Opts::default() },
            telemetry: None,
            metrics: Default::default(),
            params: Default::default(),
            notes: vec![],
            gpu_contended: false,
        }
    }
    /// Median of a metric of it.
    pub fn median(&self, name: &str) -> f64 {
        self.metrics[name].s.median
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn cx() -> Cx {
        Cx::bare(None)
    }
    #[test]
    fn cpu_measures_per_iteration() {
        let mut c = cx();
        c.cpu(|| (0..1000u64).fold(1u64, |a, i| black_box(a.wrapping_mul(i | 1))));
        let instr = c.metrics["instr"].s.median;
        assert!((2000.0..40_000.0).contains(&instr), "{instr}");
        assert_eq!(c.metrics["allocs"].s.max, 0.0);
        let mut c = cx();
        c.cpu_with(|| vec![3u8; 100], |v| v.len());
        // the input is prepared outside the measurement
        assert_eq!(c.metrics["allocs"].s.max, 0.0);
        let mut c = cx();
        c.cpu(|| vec![3u8; 100]);
        assert!((c.metrics["allocs"].s.median - 1.0).abs() < 0.01);
    }
    #[test]
    fn events_and_failures() {
        let mut c = cx();
        c.events("seek", 5, |_| Ok(())).unwrap();
        assert_eq!(c.metrics["seek.wall"].s.n, 5);
        let r = Runner {
            opts: Opts::default(),
            telemetry: None,
            source: "src".into(),
            last_heavy: Default::default(),
            patience: Default::default(),
            rest_left: Default::default(),
        };
        let case = |body: Body| Case { id: "x".into(), about: String::new(), weight: Weight::Cpu, tier: Tier::Full, encodes: false, body };
        assert!(matches!(r.run(&case(Box::new(|_| bail!("trim is not implemented yet")))).status, Status::Pending(_)));
        assert!(matches!(r.run(&case(Box::new(|_| bail!("boom")))).status, Status::Failed(_)));
        assert!(matches!(r.run(&case(Box::new(|_| panic!("boom")))).status, Status::Failed(_)));
        assert!(matches!(r.run(&case(Box::new(|_| Err(skipped("no fixture"))))).status, Status::Skipped(_)));
        assert!(r.run(&case(Box::new(|_| Ok(())))).ok());
    }
}
