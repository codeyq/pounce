//! Global allocator that counts, and on request says where allocations come from. Counts are kept per thread slot so that counting does
//! not become the contention it wants to show.
#![allow(unsafe_code)]
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

pub struct Counting;
const SLOTS: usize = 64;
/// One cache line per slot (128 bytes on Apple silicon).
#[repr(align(128))]
struct Slot {
    calls: AtomicU64,
    bytes: AtomicU64,
    freed: AtomicU64,
}
static TABLE: [Slot; SLOTS] = [const { Slot { calls: AtomicU64::new(0), bytes: AtomicU64::new(0), freed: AtomicU64::new(0) } }; SLOTS];
static NEXT: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static MINE: Cell<usize> = const { Cell::new(usize::MAX) };
    static CALLS: Cell<u64> = const { Cell::new(0) };
    static BYTES: Cell<u64> = const { Cell::new(0) };
    /// Allocations of this thread that are still to be traced.
    static TRACE: Cell<u32> = const { Cell::new(0) };
}
fn slot() -> &'static Slot {
    let i = MINE
        .try_with(|m| {
            if m.get() == usize::MAX {
                m.set(NEXT.fetch_add(1, Relaxed) % SLOTS)
            }
            m.get()
        })
        .unwrap_or(0);
    &TABLE[i]
}
fn count(bytes: usize) {
    let s = slot();
    s.calls.fetch_add(1, Relaxed);
    s.bytes.fetch_add(bytes as u64, Relaxed);
    let _ = CALLS.try_with(|c| c.set(c.get() + 1));
    let _ = BYTES.try_with(|c| c.set(c.get() + bytes as u64));
    if TRACE.try_with(Cell::get).is_ok_and(|n| n > 0) {
        record(bytes)
    }
}

// ------------------------------------------------------------------ where allocations come from
static SITES: Mutex<Option<HashMap<String, (u64, u64)>>> = Mutex::new(None);
/// Notes the call site of the next `n` allocations of this thread. Slow: for finding, not for measuring.
pub fn trace(n: u32) {
    let _ = TRACE.try_with(|t| t.set(n));
}
#[cold]
fn record(bytes: usize) {
    // capturing allocates itself
    let left = TRACE.with(|t| t.replace(0));
    let text = std::backtrace::Backtrace::force_capture().to_string();
    let site = site(&text);
    if let Ok(mut g) = SITES.lock() {
        let e = g.get_or_insert_default().entry(site).or_default();
        e.0 += 1;
        e.1 += bytes as u64;
    }
    TRACE.with(|t| t.set(left - 1));
}
/// The innermost product frames of a backtrace: "function (file:line) < caller (file:line)".
fn site(bt: &str) -> String {
    let mut v: Vec<(String, String)> = vec![];
    for l in bt.lines() {
        let l = l.trim();
        if let Some(at) = l.strip_prefix("at ") {
            if let Some(last) = v.last_mut() {
                let at = at.rsplit_once(':').map_or(at, |x| x.0);
                last.1 = at.rsplit("crates/").next().unwrap_or(at).to_string();
            }
        } else if let Some((_, f)) = l.split_once(": ") {
            v.push((f.to_string(), String::new()))
        }
    }
    let product: Vec<String> = v
        .iter()
        .filter(|(f, at)| {
            f.trim_start_matches('<').starts_with("pn_")
                || (at.contains("/src/") && !at.contains("rustc/") && !at.contains("registry/") && !at.starts_with("bench/"))
        })
        .take(3)
        .map(|(f, at)| if at.is_empty() { f.clone() } else { format!("{f} ({at})") })
        .collect();
    if product.is_empty() { "outside product code".into() } else { product.join(" < ") }
}
/// Traced sites, most frequent first: (allocations, bytes, site). Clears them.
pub fn sites() -> Vec<(u64, u64, String)> {
    let m = SITES.lock().ok().and_then(|mut g| g.take()).unwrap_or_default();
    let mut v: Vec<_> = m.into_iter().map(|(k, (n, b))| (n, b, k)).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    v
}
// SAFETY: every call is forwarded unchanged to the system allocator; the counters are plain atomics and const-initialized thread locals
// without destructors, so counting never allocates.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count(l.size());
        // SAFETY: forwarded.
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        count(l.size());
        // SAFETY: forwarded.
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        slot().freed.fetch_add(l.size() as u64, Relaxed);
        // SAFETY: forwarded.
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        count(n);
        slot().freed.fetch_add(l.size() as u64, Relaxed);
        // SAFETY: forwarded.
        unsafe { System.realloc(p, l, n) }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub calls: u64,
    pub bytes: u64,
}
impl std::ops::Sub for Count {
    type Output = Count;
    fn sub(self, o: Count) -> Count {
        Count { calls: self.calls.saturating_sub(o.calls), bytes: self.bytes.saturating_sub(o.bytes) }
    }
}
/// Heap allocations of the calling thread so far.
pub fn thread() -> Count {
    Count { calls: CALLS.with(Cell::get), bytes: BYTES.with(Cell::get) }
}
/// Bytes currently held by Rust code (not counting framework allocations).
pub fn live_bytes() -> i64 {
    TABLE.iter().map(|s| s.bytes.load(Relaxed) as i64 - s.freed.load(Relaxed) as i64).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_only_this_thread() {
        let t = thread();
        let v = std::hint::black_box(vec![0u8; 4096]);
        let d = thread() - t;
        assert_eq!(d, Count { calls: 1, bytes: 4096 });
        drop(v);
        let t = thread();
        std::thread::spawn(|| std::hint::black_box(vec![1u8; 100])).join().unwrap();
        assert!((thread() - t).bytes < 4096, "other threads are not mine");
    }
}
