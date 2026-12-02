//! Who begins a command buffer while others keep the queue busy. A program of its own: it fills a queue.
use pn_gpu::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const N: usize = 160;
fn alone() -> MutexGuard<'static, ()> {
    static M: Mutex<()> = Mutex::new(());
    M.lock().unwrap_or_else(|e| e.into_inner())
}
fn until(what: &str, mut is: impl FnMut() -> bool) {
    let t0 = Instant::now();
    while !is() {
        assert!(t0.elapsed() < Duration::from_secs(60), "{what}");
        std::thread::sleep(Duration::from_millis(2))
    }
}
/// Pictures that are recorded at the same time, each with a part that is handed over by itself before it (a title): more of them than Metal has buffers for, and they
/// are all drawn.
#[test]
fn recorders_that_begin_a_second_one_do_not_wait_for_each_other() {
    let _a = alone();
    let (tx, rx) = channel();
    let begun = Arc::new(AtomicUsize::new(0));
    for k in 0..N {
        let (tx, begun) = (tx.clone(), begun.clone());
        std::thread::spawn(move || {
            autorelease(|| {
                let q = &gpu().main;
                let t = q.texture(16, 16, fmt::RGBA16F);
                let mut picture = q.cmd("picture");
                picture.render("p", &[Target::clear(&t, [0.0; 4])], |_| ());
                // until as many are recorded at once as there can be
                begun.fetch_add(1, SeqCst);
                let t0 = Instant::now();
                while begun.load(SeqCst) < 64 && t0.elapsed() < Duration::from_millis(1500) {
                    std::thread::sleep(Duration::from_millis(1))
                }
                for _ in 0..3 {
                    let mut part = q.cmd("part");
                    part.render("t", &[Target::clear(&t, [1.0; 4])], |_| ());
                    part.commit();
                }
                let ok = picture.commit().wait().is_ok_and(|t| t.ok);
                let _ = tx.send((k, ok));
            })
        });
    }
    let t0 = Instant::now();
    for n in 0..N {
        let (k, ok) = rx.recv_timeout(Duration::from_secs(60).saturating_sub(t0.elapsed())).unwrap_or_else(|_| panic!("{n} of {N} are drawn, and nothing goes on"));
        assert!(ok, "{k}");
    }
}
/// While the GPU does nothing those that lose interest leave the line, without a place in it; the others get theirs when it goes on. (The system takes the GPU away from
/// what holds it after some seconds: what was slower than that is tried again.)
#[test]
fn who_loses_interest_leaves_the_line() {
    let _a = alone();
    let q = &gpu().background;
    for _ in 0..8 {
        let hold = q.hold().unwrap();
        let held = q.cmd("held").commit();
        let (stop, left, drawn) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let start = |patient: bool| {
            let (stop, left, drawn) = (stop.clone(), left.clone(), drawn.clone());
            std::thread::spawn(move || {
                autorelease(|| {
                    let q = &gpu().background;
                    let cmd = if patient { Some(q.cmd("patient")) } else { q.cmd_unless("impatient", &|| stop.load(SeqCst)) };
                    let Some(cmd) = cmd else { return drop(left.fetch_add(1, SeqCst)) };
                    assert!(cmd.commit().wait().unwrap().ok);
                    drawn.fetch_add(1, SeqCst);
                })
            })
        };
        let first: Vec<_> = (0..N).map(|_| start(false)).collect();
        std::thread::sleep(Duration::from_millis(200));
        let patient: Vec<_> = (0..10).map(|_| start(true)).collect();
        std::thread::sleep(Duration::from_millis(100));
        stop.store(true, SeqCst);
        // all that have none: at most 40 have one
        until("they leave", || left.load(SeqCst) + drawn.load(SeqCst) >= N - 40);
        let in_time = !held.is_done() && drawn.load(SeqCst) == 0;
        drop(hold);
        let _ = held.wait();
        for t in first.into_iter().chain(patient) {
            t.join().unwrap();
        }
        assert_eq!(left.load(SeqCst) + drawn.load(SeqCst), N + 10);
        // and every place is free again
        let fences: Vec<_> = (0..200).map(|_| q.cmd("after").commit()).collect();
        assert!(fences.iter().all(|f| f.wait().is_ok_and(|t| t.ok)));
        if in_time {
            return;
        }
    }
    panic!("they left when the GPU went on");
}
