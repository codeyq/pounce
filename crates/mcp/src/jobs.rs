//! Long-running work: a job table that outlives calls and connections. Seen through the tools `job_wait`, `job_list`, `job_cancel` by every client, and through the Tasks
//! extension by clients that declare it, under the same id (mcp-spec.md 12).

use crate::content::ToolOutput;
use crate::ctx::Ask;
use crate::exec;
use crate::util::{hex, iso8601, random};
use crate::wire::RpcError;
use parking_lot::{Condvar, Mutex};
use pn_base::Result;
use pn_base::life::{self, Life};
use serde_json::{Map, Value, json};
use std::collections::{HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// Finished jobs and their results are kept this long.
pub(crate) const KEEP: Duration = Duration::from_secs(24 * 3600);
const MAX_FINISHED: usize = 2000;
const MAX_PARTIAL: usize = 500;
/// Waiters are notified of everything that concerns them; this only bounds a lost race.
const POLL: Duration = Duration::from_millis(500);

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum JobState {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}
impl JobState {
    pub fn done(self) -> bool {
        self >= JobState::Completed
    }
    pub fn as_str(self) -> &'static str {
        ["queued", "running", "completed", "failed", "cancelled"][self as usize]
    }
}

/// Snapshot of one job.
#[derive(Clone, Debug)]
pub struct JobInfo {
    pub id: String,
    /// Name of the tool that started it.
    pub tool: String,
    pub title: String,
    pub state: JobState,
    /// 0 to 1.
    pub progress: f64,
    pub message: String,
    pub created: SystemTime,
    pub updated: SystemTime,
    pub elapsed: Duration,
    /// Time left, at the pace of the last seconds or at that of the whole run, whichever is slower.
    pub eta: Option<Duration>,
    /// The faster of the two.
    pub eta_low: Option<Duration>,
    pub cancel_requested: bool,
    /// Results so far.
    pub partial: Vec<Value>,
    /// The client whose call it is; empty: no client's.
    pub by: String,
}
impl JobInfo {
    pub fn to_json(&self) -> Value {
        let mut m = json!({
            "job_id": self.id, "state": self.state.as_str(), "progress": (self.progress * 1000.0).round() / 1000.0, "tool": self.tool, "title": self.title,
            "elapsed_s": self.elapsed.as_secs(),
        });
        if !self.message.is_empty() {
            m["message"] = json!(self.message);
        }
        if let Some(e) = self.eta {
            m["eta_s"] = json!(e.as_secs());
        }
        if let Some(l) = self.eta_low.filter(|_| self.uncertain()) {
            m["eta_low_s"] = json!(l.as_secs());
        }
        if !self.partial.is_empty() && self.state != JobState::Completed {
            m["results_so_far"] = json!(self.partial);
        }
        m
    }
    /// The pace changes: one number would promise more than is known.
    fn uncertain(&self) -> bool {
        self.eta.zip(self.eta_low).is_some_and(|(a, b)| a.as_secs_f64() > 1.5 * b.as_secs_f64().max(1.0))
    }
    /// "18% done, about 2 min left", "40% done, 50 s to 3 min left", "3% done, too early to say how long"
    pub fn summary(&self) -> String {
        let mut s = format!("{:.0}% done", self.progress * 100.0);
        let text = |d: Duration| {
            let n = d.as_secs().max(1);
            if n < 100 { format!("{n} s") } else { format!("{} min", n.div_ceil(60)) }
        };
        match (self.eta, self.eta_low) {
            (Some(e), Some(l)) if self.uncertain() && text(e) != text(l) => s += &format!(", {} to {} left", text(l), text(e)),
            (Some(e), _) => s += &format!(", about {} left", text(e)),
            _ if self.state == JobState::Running && self.elapsed.as_secs() >= 5 => s += ", too early to say how long",
            _ => {}
        }
        if !self.message.is_empty() {
            s += &format!(" ({})", self.message);
        }
        s
    }
}

struct Rec {
    id: String,
    by: String,
    tool: String,
    title: String,
    state: JobState,
    done: f64,
    total: f64,
    message: String,
    created: SystemTime,
    updated: SystemTime,
    start: Instant,
    end: Option<Instant>,
    cancel: Arc<AtomicBool>,
    life: Arc<Life>,
    /// Progress at times of the last half minute, oldest first.
    pace: VecDeque<(Instant, f64)>,
    partial: Vec<Value>,
    out: Option<Result<ToolOutput, RpcError>>,
    asks: Vec<(String, Ask)>,
    answers: Map<String, Value>,
    used: HashSet<String>,
}
impl Rec {
    fn info(&self) -> JobInfo {
        let progress = if self.state == JobState::Completed { 1.0 } else { (self.done / self.total).clamp(0.0, 1.0) };
        let elapsed = self.end.unwrap_or_else(Instant::now) - self.start;
        // the first steps of most work say little about the rest
        let known = self.state == JobState::Running && progress > 0.03 && elapsed.as_millis() > 2000;
        let overall = known.then(|| elapsed.as_secs_f64() * (1.0 - progress) / progress);
        let recent = self.pace.front().filter(|_| known).and_then(|(t, p)| {
            let (dt, dp) = (t.elapsed().as_secs_f64(), progress - p);
            (dt > 3.0 && dp > 1e-4).then(|| dt * (1.0 - progress) / dp)
        });
        let both = overall.map(|o| (o.max(recent.unwrap_or(o)), o.min(recent.unwrap_or(o))));
        // what is far beyond any run is no forecast
        let time = |s: f64| Duration::from_secs_f64(s.clamp(0.0, 30.0 * 86400.0));
        JobInfo {
            id: self.id.clone(),
            tool: self.tool.clone(),
            title: self.title.clone(),
            state: self.state,
            progress,
            message: self.message.clone(),
            created: self.created,
            updated: self.updated,
            elapsed,
            eta: both.map(|b| time(b.0)),
            eta_low: both.map(|b| time(b.1)),
            cancel_requested: self.cancel.load(Ordering::SeqCst),
            partial: self.partial.clone(),
            by: self.by.clone(),
        }
    }
}

type Hook = Arc<dyn Fn(&JobInfo) + Send + Sync>;
/// Cheap handle to the job table of a server.
#[derive(Clone, Default)]
pub struct Jobs(Arc<Inner>);
#[derive(Default)]
struct Inner {
    recs: Mutex<Vec<Rec>>,
    cv: Condvar,
    hooks: Mutex<Vec<Hook>>,
}
/// What a job that was cancelled has done, in words.
fn stopped(message: &str, did: &[String]) -> String {
    let m = message.strip_prefix("Cancelled by request").or(message.strip_prefix("cancelled")).unwrap_or(message);
    let m = m.trim_start_matches([';', ':', ' ', ',']);
    match (did, m) {
        ([], "") => "Cancelled by request; nothing was changed".into(),
        ([], m) => format!("Cancelled by request; {m}"),
        // the tool knows better what it was
        (d, "" | "nothing was changed") => format!("Cancelled by request; before that: {}", d.join(", ")),
        (_, m) => format!("Cancelled by request; {m}"),
    }
}
impl Jobs {
    /// Runs `f` on its own thread and returns the job id (`job_` and 128 random bits). Use it directly for work that the GUI starts; tools use `CallCtx::job`.
    pub fn start(&self, tool: &str, title: &str, f: impl FnOnce(&JobCtx) -> Result<ToolOutput> + Send + 'static) -> String {
        self.launch("", tool, title, Value::Null, f)
    }
    /// May this client stop it, or answer what it asks? A device of another machine has its own jobs and no others.
    pub(crate) fn may(&self, client: &str, id: &str) -> bool {
        !client.starts_with(crate::remote::DEVICE_NAME) || self.get(id).is_some_and(|i| i.by == client)
    }
    /// `by`: the client whose call it is. `caps`: capabilities of the client that polls the job as a task, else null.
    pub(crate) fn launch(
        &self,
        by: &str,
        tool: &str,
        title: &str,
        caps: Value,
        f: impl FnOnce(&JobCtx) -> Result<ToolOutput> + Send + 'static,
    ) -> String {
        let (now, cancel, own) = (SystemTime::now(), Arc::new(AtomicBool::new(false)), Life::new());
        let id = format!("job_{}", hex(&random::<16>()));
        let rec = Rec {
            id: id.clone(),
            by: by.into(),
            tool: tool.into(),
            title: title.into(),
            state: JobState::Queued,
            done: 0.0,
            total: 1.0,
            message: String::new(),
            created: now,
            updated: now,
            start: Instant::now(),
            end: None,
            cancel: cancel.clone(),
            life: own.clone(),
            pace: VecDeque::new(),
            partial: vec![],
            out: None,
            asks: vec![],
            answers: Map::new(),
            used: HashSet::new(),
        };
        {
            let mut v = self.0.recs.lock();
            v.retain(|r| r.end.is_none_or(|t| t.elapsed() < KEEP));
            if v.iter().filter(|r| r.state.done()).count() >= MAX_FINISHED {
                let i = v.iter().position(|r| r.state.done()).unwrap_or(0);
                v.remove(i);
            }
            v.push(rec);
        }
        let ctx = JobCtx { jobs: self.clone(), id: id.clone(), cancel, life: own.clone(), caps };
        let started = exec::spawn(&format!("job {tool}"), move || {
            // (what an agent started goes on at the pace of the machine, not of a napped process)
            let _working = pn_base::sys::working();
            ctx.jobs.update(&ctx.id, |r| r.state = JobState::Running);
            let out = catch_unwind(AssertUnwindSafe(|| life::of(own, || f(&ctx))))
                .unwrap_or_else(|_| Err(RpcError::internal("The job stopped unexpectedly").into()));
            ctx.jobs.finish(&ctx.id, out);
        });
        if !started {
            self.finish(&id, Err(RpcError::internal("The job could not be started").into()));
        }
        id
    }
    fn finish(&self, id: &str, out: Result<ToolOutput>) {
        self.update(id, |r| {
            let out = out.or_else(|e| e.downcast::<RpcError>().map_or_else(|e| Ok(ToolOutput::error(format!("{e:#}"))), Err));
            let message = match &out {
                Ok(o) if o.is_error => o.all_text(),
                Ok(_) => String::new(),
                Err(e) => e.message.clone(),
            };
            r.state = match &out {
                Ok(o) if !o.is_error => JobState::Completed,
                _ if r.cancel.load(Ordering::SeqCst) => JobState::Cancelled,
                _ => JobState::Failed,
            };
            r.message = if r.state == JobState::Cancelled { stopped(&message, &r.life.did()) } else { message };
            r.end = Some(Instant::now());
            r.asks.clear();
            r.out = Some(out);
        });
    }
    fn update(&self, id: &str, f: impl FnOnce(&mut Rec)) {
        let info = {
            let mut v = self.0.recs.lock();
            let Some(r) = v.iter_mut().find(|r| r.id == id && !r.state.done()) else { return };
            f(r);
            r.updated = SystemTime::now();
            r.info()
        };
        self.0.cv.notify_all();
        let hooks: Vec<Hook> = self.0.hooks.lock().clone();
        hooks.iter().for_each(|h| h(&info));
    }
    fn with<T>(&self, id: &str, f: impl FnOnce(&mut Rec) -> T) -> Option<T> {
        self.0.recs.lock().iter_mut().find(|r| r.id == id).map(f)
    }
    pub fn get(&self, id: &str) -> Option<JobInfo> {
        self.with(id, |r| r.info())
    }
    /// Newest first.
    pub fn list(&self) -> Vec<JobInfo> {
        self.0.recs.lock().iter().rev().map(Rec::info).collect()
    }
    /// Result of a finished job. `Err` is a protocol-level failure.
    pub fn output(&self, id: &str) -> Option<Result<ToolOutput, RpcError>> {
        self.with(id, |r| r.out.clone()).flatten()
    }
    /// Asks a job to stop; it does so at its next `JobCtx::check`. False if there is no such job.
    pub fn cancel(&self, id: &str) -> bool {
        self.call_off(id, |l| l.stop())
    }
    /// Nobody knows of the job and nobody waits for it: it ends, and changes nothing from here on, not even what there is so far.
    pub fn abandon(&self, id: &str) -> bool {
        self.call_off(id, |l| l.end())
    }
    fn call_off(&self, id: &str, how: impl FnOnce(&Life)) -> bool {
        let life = self.with(id, |r| {
            r.cancel.store(true, Ordering::SeqCst);
            r.life.clone()
        });
        if let Some(l) = &life {
            how(l)
        }
        self.0.cv.notify_all();
        life.is_some()
    }
    /// Called on every state or progress change, on the job's thread.
    pub fn on_change(&self, f: impl Fn(&JobInfo) + Send + Sync + 'static) {
        self.0.hooks.lock().push(Arc::new(f))
    }
    /// Blocks until the job is done, `limit` has passed or `stop` says so. `tick` sees every change.
    pub fn wait(&self, id: &str, limit: Duration, stop: &dyn Fn() -> bool, tick: &mut dyn FnMut(&JobInfo)) -> Option<JobInfo> {
        let end = Instant::now() + limit;
        loop {
            let info = self.get(id)?;
            tick(&info);
            if info.state.done() || Instant::now() >= end || stop() {
                return Some(info);
            }
            let mut v = self.0.recs.lock();
            if v.iter().any(|r| r.id == id && r.updated == info.updated) {
                self.0.cv.wait_until(&mut v, end.min(Instant::now() + POLL));
            }
        }
    }
    /// Makes waiting calls look at their `stop` condition.
    pub(crate) fn poke(&self) {
        _ = self.0.cv.notify_all()
    }
    // -------------------------------------------------------------- tasks view
    /// `Task` members plus, for `detailed`, the status-specific payload. `result` turns an output into a `CallToolResult`.
    pub(crate) fn task(&self, id: &str, detailed: bool, result: impl FnOnce(&str, ToolOutput) -> Value) -> Option<Map<String, Value>> {
        let (info, out, asks) = self.with(id, |r| (r.info(), r.out.clone(), r.asks.clone()))?;
        let status = match (&out, info.state) {
            (_, JobState::Cancelled) => "cancelled",
            (Some(Err(_)), _) => "failed",
            (Some(Ok(_)), _) => "completed",
            _ if !asks.is_empty() => "input_required",
            _ => "working",
        };
        let poll = [(10, 1000), (60, 3000)].iter().find(|p| info.elapsed.as_secs() < p.0).map_or(10_000, |p| p.1);
        let mut m = Map::from_iter([("taskId".to_string(), json!(info.id)), ("status".into(), json!(status))]);
        let message = if info.message.is_empty() && status == "working" {
            format!("{}: {}", info.title, info.summary())
        } else {
            info.message.clone()
        };
        if !message.is_empty() {
            m.insert("statusMessage".into(), message.into());
        }
        for (k, v) in [("createdAt", iso8601(info.created)), ("lastUpdatedAt", iso8601(info.updated))] {
            m.insert(k.into(), v.into());
        }
        m.insert("ttlMs".into(), json!(KEEP.as_millis() as u64));
        m.insert("pollIntervalMs".into(), json!(poll));
        if detailed {
            match (status, out) {
                ("input_required", _) => {
                    _ = m.insert(
                        "inputRequests".into(),
                        asks.iter().map(|(k, a)| (k.clone(), a.to_json(true))).collect::<Map<_, _>>().into(),
                    )
                }
                ("completed", Some(Ok(o))) => _ = m.insert("result".into(), result(&info.tool, o)),
                ("failed", Some(Err(e))) => _ = m.insert("error".into(), e.body()),
                _ => {}
            }
        }
        Some(m)
    }
    /// Answers outstanding questions; unknown keys are ignored.
    pub(crate) fn answer(&self, id: &str, responses: &Map<String, Value>) -> bool {
        let known = self.with(id, |r| {
            for (k, v) in responses {
                if let Some(i) = r.asks.iter().position(|a| a.0 == *k) {
                    r.asks.remove(i);
                    r.answers.insert(k.clone(), v.clone());
                }
            }
        });
        self.0.cv.notify_all();
        known.is_some()
    }
}

/// What a running job sees.
pub struct JobCtx {
    jobs: Jobs,
    id: String,
    cancel: Arc<AtomicBool>,
    life: Arc<Life>,
    caps: Value,
}
impl JobCtx {
    pub fn id(&self) -> &str {
        &self.id
    }
    /// `done` of `total` units, e.g. frames.
    pub fn progress(&self, done: f64, total: f64, message: impl Into<String>) {
        self.jobs.update(&self.id, |r| {
            (r.done, r.total, r.message) = (done, if total > 0.0 { total } else { 1.0 }, message.into());
            let (now, p) = (Instant::now(), (r.done / r.total).clamp(0.0, 1.0));
            if r.pace.back().is_none_or(|l| now - l.0 > Duration::from_millis(500)) {
                r.pace.push_back((now, p));
            }
            while r.pace.front().is_some_and(|f| now - f.0 > Duration::from_secs(30)) {
                r.pace.pop_front();
            }
        });
    }
    /// Takes results while the work goes on: whoever asks for the job sees them.
    pub fn partial(&self) -> impl Fn(Value) + Send + Sync + 'static {
        let (jobs, id) = (self.jobs.clone(), self.id.clone());
        move |v| {
            jobs.update(&id, |r| {
                if r.partial.len() < MAX_PARTIAL {
                    r.partial.push(v)
                }
            })
        }
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst) || self.life.is_over()
    }
    pub fn life(&self) -> &Arc<Life> {
        &self.life
    }
    /// Call often; clean up partial output when it fails.
    pub fn check(&self) -> Result<()> {
        pn_base::ensure!(!self.is_cancelled(), "Cancelled by request");
        Ok(())
    }
    /// Asks the user, if the client polls this job as a task and can show the question; otherwise `None` at once. Prefer to ask before starting the job.
    pub fn ask(&self, asks: &[(&str, Ask)]) -> Result<Vec<Option<Value>>> {
        let able = |a: &Ask| self.caps[a.capability()].is_object();
        self.jobs.update(&self.id, |r| {
            for (k, a) in asks.iter().filter(|(_, a)| able(a)) {
                if r.used.insert(k.to_string()) {
                    r.asks.push((k.to_string(), a.clone()));
                }
            }
        });
        loop {
            self.check()?;
            let mut v = self.jobs.0.recs.lock();
            let Some(r) = v.iter().find(|r| r.id == self.id) else { pn_base::bail!("job is gone") };
            if !asks.iter().any(|(k, _)| r.asks.iter().any(|a| a.0 == *k)) {
                let out = asks.iter().map(|(k, _)| r.answers.get(*k).cloned()).collect();
                drop(v);
                self.jobs.update(&self.id, |_| {});
                return Ok(out);
            }
            self.jobs.0.cv.wait_for(&mut v, POLL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NEVER: &dyn Fn() -> bool = &|| false;
    const S: Duration = Duration::from_secs(5);

    #[test]
    fn lifecycle() {
        let jobs = Jobs::default();
        let seen = Arc::new(Mutex::new(vec![]));
        let s2 = seen.clone();
        jobs.on_change(move |i| s2.lock().push(i.state));
        let ok = jobs.start("render", "Render", |j| {
            j.progress(1.0, 4.0, "frame 1");
            Ok("done".into())
        });
        assert!(ok.len() == 36 && ok.starts_with("job_"));
        let i = jobs.wait(&ok, S, NEVER, &mut |_| {}).unwrap();
        assert!(i.state == JobState::Completed && i.progress == 1.0);
        assert_eq!(jobs.output(&ok).unwrap().unwrap(), ToolOutput::text("done"));
        assert_eq!(*seen.lock(), [JobState::Running, JobState::Running, JobState::Completed]);
        let bad = jobs.start("render", "Render", |_| pn_base::bail!("disk full"));
        let i = jobs.wait(&bad, S, NEVER, &mut |_| {}).unwrap();
        assert!(i.state == JobState::Failed && i.message == "disk full");
        assert!(jobs.output(&bad).unwrap().unwrap().is_error);
        let boom = jobs.start("render", "Render", |_| panic!("expected"));
        assert_eq!(jobs.wait(&boom, S, NEVER, &mut |_| {}).unwrap().state, JobState::Failed);
        assert!(jobs.output(&boom).unwrap().is_err());
        assert_eq!(jobs.list().iter().map(|i| i.id.clone()).collect::<Vec<_>>(), [boom.clone(), bad, ok]);
        assert_eq!(jobs.task(&boom, true, |_, _| Value::Null).unwrap()["status"], "failed");
        assert!(jobs.get("job_x").is_none() && !jobs.cancel("job_x") && jobs.wait("job_x", S, NEVER, &mut |_| {}).is_none());
    }
    #[test]
    fn cancel_and_wait() {
        let jobs = Jobs::default();
        let id = jobs.start("render", "Render", |j| {
            for i in 0..1000 {
                j.check()?;
                j.progress(i as f64, 1000.0, "");
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok("done".into())
        });
        let t = Instant::now();
        let i = jobs.wait(&id, Duration::from_millis(60), NEVER, &mut |_| {}).unwrap();
        assert!(!i.state.done() && t.elapsed() < Duration::from_secs(1));
        assert!(
            jobs.wait(&id, S, &|| t.elapsed() > Duration::from_millis(100), &mut |_| {}).is_some() && t.elapsed() < Duration::from_secs(2)
        );
        assert!(jobs.cancel(&id));
        assert_eq!(jobs.wait(&id, S, NEVER, &mut |_| {}).unwrap().state, JobState::Cancelled);
        assert!(t.elapsed() < Duration::from_secs(2));
        assert_eq!(jobs.task(&id, true, |_, _| Value::Null).unwrap()["status"], "cancelled");
    }
    /// N10 of  a run that gets slower does not promise the pace it had, and what is found is told on the way.
    #[test]
    fn forecasts_are_honest_and_results_come_early() {
        let mut r = Rec {
            by: String::new(),
            id: "job_x".into(),
            tool: "t".into(),
            title: "T".into(),
            state: JobState::Running,
            done: 0.02,
            total: 1.0,
            message: String::new(),
            created: SystemTime::now(),
            updated: SystemTime::now(),
            start: Instant::now() - Duration::from_secs(10),
            end: None,
            cancel: Arc::default(),
            life: Life::new(),
            pace: VecDeque::new(),
            partial: vec![],
            out: None,
            asks: vec![],
            answers: Map::new(),
            used: HashSet::new(),
        };
        assert!(r.info().eta.is_none() && r.info().summary().contains("too early to say"), "{}", r.info().summary());
        // half done in 10 s, but the last 10 % took 8 s: 10 to 40 s are left
        r.done = 0.5;
        r.pace.push_back((Instant::now() - Duration::from_secs(8), 0.4));
        let i = r.info();
        let (hi, lo) = (i.eta.unwrap().as_secs_f64(), i.eta_low.unwrap().as_secs_f64());
        assert!((hi - 40.0).abs() < 2.0 && (lo - 10.0).abs() < 1.0, "{hi} {lo}");
        assert!(i.summary().contains(" to ") && i.to_json()["eta_low_s"].is_number(), "{}", i.summary());
        // an even pace: one number
        r.pace = VecDeque::from([(Instant::now() - Duration::from_secs(5), 0.25)]);
        assert!(r.info().summary().contains("about 10 s left"), "{}", r.info().summary());
        let jobs = Jobs::default();
        let gate = Arc::new(AtomicBool::new(false));
        let g = gate.clone();
        let id = jobs.start("media_analyze", "Analyse", move |j| {
            let tell = j.partial();
            tell(json!({"clip": "clip:1"}));
            while !g.load(Ordering::SeqCst) {
                j.check()?;
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok("done".into())
        });
        let t = Instant::now();
        while jobs.get(&id).unwrap().to_json()["results_so_far"] != json!([{"clip": "clip:1"}]) {
            assert!(t.elapsed() < S, "{}", jobs.get(&id).unwrap().to_json());
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(jobs.cancel(&id));
        assert_eq!(jobs.wait(&id, S, NEVER, &mut |_| {}).unwrap().state, JobState::Cancelled);
        // what was found before it was cancelled is not lost
        assert_eq!(jobs.get(&id).unwrap().partial.len(), 1);
    }
    /// A device of another machine stops its own jobs, and answers what they ask, and no others'.
    #[test]
    fn a_device_has_its_own_jobs() {
        let jobs = Jobs::default();
        let go = |by: &str| jobs.launch(by, "x", "X", Value::Null, |_| Ok(ToolOutput::default()));
        let (theirs, mine, own) = (go("remote Pad"), go("cursor"), jobs.start("x", "X", |_| Ok(ToolOutput::default())));
        assert!(jobs.may("remote Pad", &theirs) && !jobs.may("remote Pad", &mine) && !jobs.may("remote Pad", &own));
        assert!(!jobs.may("remote Other", &theirs) && jobs.may("cursor", &theirs) && jobs.may("cursor", &own));
    }
    #[test]
    fn questions() {
        let jobs = Jobs::default();
        let form = || Ask::form("Continue?", crate::s::obj());
        let f = form();
        let id = jobs.launch("", "x", "X", json!({"elicitation": {}}), move |j| {
            let a = j.ask(&[("q1", f.clone()), ("q2", f.clone())])?;
            Ok(json!(a).into())
        });
        while jobs.task(&id, false, |_, _| Value::Null).unwrap()["status"] != "input_required" {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(jobs.task(&id, true, |_, _| Value::Null).unwrap()["inputRequests"].as_object().unwrap().len(), 2);
        jobs.answer(&id, &Map::from_iter([("q1".into(), json!(1)), ("zzz".into(), json!(1))]));
        assert_eq!(jobs.task(&id, true, |_, _| Value::Null).unwrap()["inputRequests"].as_object().unwrap().len(), 1);
        jobs.answer(&id, &Map::from_iter([("q2".into(), json!(2))]));
        jobs.wait(&id, S, NEVER, &mut |_| {});
        assert_eq!(jobs.output(&id).unwrap().unwrap().structured.unwrap(), json!([1, 2]));
        let f = form();
        let id = jobs.start("x", "X", move |j| Ok(json!(j.ask(&[("q", f.clone())])?).into()));
        jobs.wait(&id, S, NEVER, &mut |_| {});
        assert_eq!(jobs.output(&id).unwrap().unwrap().structured.unwrap(), json!([null]));
    }
}
