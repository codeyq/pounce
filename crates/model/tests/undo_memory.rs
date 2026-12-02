//! core-undo: what the history takes of the memory, counted at the allocator and not estimated.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

struct Count;
static LIVE: AtomicIsize = AtomicIsize::new(0);
// SAFETY: the system's allocator, with a count.
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        LIVE.fetch_add(l.size() as isize, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size() as isize, Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        LIVE.fetch_add(n as isize - l.size() as isize, Relaxed);
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: Count = Count;

fn film(n: usize) -> (Project, Id) {
    let mut g = Rig::new(R24);
    let t = g.tid("V1");
    let clips = (0..n)
        .map(|i| {
            let mut c = Clip { id: g.p.new_id(), media: g.m, start: g.f(i as i64 * 30), dur: g.f(20), src_in: g.f(100), name: format!("clip {i}"), ..Default::default() };
            for (k, v) in [("opacity", 80.0), ("rotation", 3.0)] {
                c.video.set_f(schemas::clip_video(), k, v).unwrap()
            }
            Arc::new(c)
        })
        .collect();
    g.p.track_mut(g.s, t).unwrap().clips = clips;
    (g.p, g.s)
}
/// Bytes that are in use when nobody works any more.
fn settled(d: &Document) -> isize {
    let mut last = -1;
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(20) {
        let r = d.undo_room();
        let n = LIVE.load(Relaxed);
        if n == last && r.window_bytes <= UndoLimits::default().window {
            break;
        }
        last = n;
        std::thread::sleep(Duration::from_millis(300))
    }
    LIVE.load(Relaxed)
}
#[test]
fn the_window_is_as_large_as_it_says() {
    let (p, s) = film(5000);
    let d = Document::new(p);
    let mid = d.snapshot().seq(s).unwrap().video[0].clips[40].id;
    let base = LIVE.load(Relaxed);
    let mb = |n: isize| n as f64 / (1 << 20) as f64;
    let mut most = 0;
    let mut each = vec![];
    for k in 0..600 {
        let t0 = Instant::now();
        d.edit("Ripple trim", "", |p| trim(p, s, mid, false, R24.from_frame(1), true, true).map(drop)).unwrap();
        each.push(t0.elapsed());
        most = most.max(LIVE.load(Relaxed) - base);
        if k == 9 {
            let r = d.undo_room();
            eprintln!("a step of 4,960 moved clips: {:.2} MB counted, {:.2} MB estimated", mb(LIVE.load(Relaxed) - base) / 10.0, mb(r.window_bytes as isize) / 10.0);
        }
    }
    let held = settled(&d) - base;
    let r = d.undo_room();
    each.sort();
    eprintln!("600 ripples: at most {:.0} MB, {:.0} MB in the end (window {:.0} MB in {} states, packed {:.1} MB, {} files of {:.1} MB); an edit {:?} in the middle, {:?} at 95 %", mb(most), mb(held), mb(r.window_bytes as isize), r.window, mb(r.packed_bytes as isize), r.files, mb(r.file_bytes as isize), each[300], each[570]);
    let l = UndoLimits::default();
    assert!(r.steps == 601 && r.gone == 0, "{r:?}");
    // the window, what is packed, what it takes to find what is shared
    assert!(held < (l.window + l.packed + (48 << 20)) as isize, "{:.0} MB", mb(held));
    assert!(most < (3 * l.window) as isize, "{:.0} MB", mb(most));
    // the estimate is worth something
    assert!(held as f64 > 0.5 * r.window_bytes as f64 && (held as f64) < 1.6 * (r.window_bytes as f64 + 32e6), "{:.0} MB counted, {:.0} MB estimated", mb(held), mb(r.window_bytes as isize));
    // all the way back and forth
    while d.undo() {}
    assert_eq!(d.position().0, 0);
    let back = settled(&d) - base;
    while d.redo() {}
    let forth = settled(&d) - base;
    eprintln!("back {:.0} MB, forth {:.0} MB", mb(back), mb(forth));
    assert!(back.max(forth) < (2 * l.window + l.packed + (48 << 20)) as isize, "{:.0} {:.0}", mb(back), mb(forth));
    drop(d);
    // (what puts states away lets go of them by itself; on a busy machine not at once)
    let t0 = Instant::now();
    let left = loop {
        std::thread::sleep(Duration::from_millis(100));
        let left = LIVE.load(Relaxed) - base;
        if left < 4 << 20 || t0.elapsed() > Duration::from_secs(30) {
            break left;
        }
    };
    assert!(left < 4 << 20, "{:.1} MB are left", mb(left));
}
/// What the thread that puts states away costs while somebody edits and nothing is undone: processor time of both, per edit.
#[test]
#[ignore = "measures"]
fn what_it_costs() {
    for (name, n) in [("ripple", 400), ("opacity", 4000)] {
        for limits in [UndoLimits { window: usize::MAX / 8, ..Default::default() }, UndoLimits::default(), UndoLimits { window: 1 << 20, ..Default::default() }] {
            let (p, s) = film(5000);
            let d = Document::new(p);
            d.set_undo_limits(limits);
            let mid = d.snapshot().seq(s).unwrap().video[0].clips[2500].id;
            let (own, t0) = (sys::thread_cpu(), Instant::now());
            let mut each = vec![];
            for k in 0..n {
                let t0 = Instant::now();
                match name {
                    "ripple" => d.edit("Ripple trim", "", |p| trim(p, s, mid, false, R24.from_frame(1), true, true).map(drop)),
                    _ => d.edit("Opacity", "", |p| p.clip_mut(s, mid)?.video.set_f(schemas::clip_video(), "opacity", (k % 90) as f32 + 0.5)),
                }
                .unwrap();
                each.push(t0.elapsed());
                // (a person makes some steps a second; here faster)
                std::thread::sleep(Duration::from_millis(1))
            }
            let own = sys::thread_cpu() - own;
            let wall = t0.elapsed();
            settled(&d);
            let others = d.undo_room().spent;
            each.sort();
            let r = d.undo_room();
            eprintln!("{name}, window {:>6} MB: {:>7.1} µs CPU of the editing thread, {:>7.1} µs for putting away per edit; an edit {:?} in the middle, {:?} at 99 %; {} of {} states in the window, {:.1} MB packed, {} files, {:.1} s", limits.window >> 20, own.as_secs_f64() * 1e6 / n as f64, others.as_secs_f64() * 1e6 / n as f64, each[n / 2], each[n * 99 / 100], r.window, r.steps, r.packed_bytes as f64 / 1e6, r.files, wall.as_secs_f64());
            // from here the undo
            let t0 = Instant::now();
            let mut one = vec![];
            for _ in 0..n.min(300) {
                let t0 = Instant::now();
                assert!(d.undo());
                one.push(t0.elapsed())
            }
            let total = t0.elapsed();
            one.sort();
            let t0 = Instant::now();
            assert!(d.jump_to(0));
            let jump = t0.elapsed();
            let t0 = Instant::now();
            assert!(d.jump_to(n / 2));
            eprintln!("    undo {:?} in the middle, {:?} at 99 %, {} in {:?}; a jump to the beginning {jump:?}, to the middle {:?}", one[one.len() / 2], one[one.len() * 99 / 100], one.len(), total, t0.elapsed());
        }
    }
}
