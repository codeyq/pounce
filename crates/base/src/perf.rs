//! Rolling timing statistics, globally named: `perf::scope("render.frame")`.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

#[derive(Default)]
pub struct Stat {
    inner: Mutex<Inner>,
}
#[derive(Default)]
struct Inner {
    ring: Vec<f32>,
    pos: usize,
    count: u64,
    last: f32,
}
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct Snapshot {
    pub count: u64,
    pub mean: f32,
    pub p50: f32,
    pub p95: f32,
    pub p99: f32,
    pub max: f32,
    pub last: f32,
}
impl Stat {
    pub fn add(&self, ms: f32) {
        let mut i = self.inner.lock().unwrap();
        if i.ring.len() < 1024 {
            i.ring.push(ms)
        } else {
            let p = i.pos % 1024;
            i.ring[p] = ms;
            i.pos += 1
        }
        i.count += 1;
        i.last = ms;
    }
    pub fn reset(&self) {
        *self.inner.lock().unwrap() = Inner::default()
    }
    pub fn snapshot(&self) -> Snapshot {
        let i = self.inner.lock().unwrap();
        if i.ring.is_empty() {
            return Snapshot::default();
        }
        let mut v = i.ring.clone();
        v.sort_by(f32::total_cmp);
        let at = |q: f32| v[((q * v.len() as f32) as usize).min(v.len() - 1)];
        Snapshot {
            count: i.count,
            mean: v.iter().sum::<f32>() / v.len() as f32,
            p50: at(0.5),
            p95: at(0.95),
            p99: at(0.99),
            max: v[v.len() - 1],
            last: i.last,
        }
    }
}
fn all_map() -> &'static Mutex<BTreeMap<&'static str, Arc<Stat>>> {
    static M: OnceLock<Mutex<BTreeMap<&'static str, Arc<Stat>>>> = OnceLock::new();
    M.get_or_init(Default::default)
}
pub fn stat(name: &'static str) -> Arc<Stat> {
    all_map().lock().unwrap().entry(name).or_default().clone()
}
pub fn all() -> Vec<(&'static str, Snapshot)> {
    all_map().lock().unwrap().iter().map(|(k, v)| (*k, v.snapshot())).collect()
}
pub fn reset_all() {
    for s in all_map().lock().unwrap().values() {
        s.reset()
    }
}
pub struct Scope {
    name: &'static str,
    t: Instant,
}
pub fn scope(name: &'static str) -> Scope {
    Scope { name, t: Instant::now() }
}
impl Drop for Scope {
    fn drop(&mut self) {
        stat(self.name).add(self.t.elapsed().as_secs_f32() * 1e3)
    }
}
