//! Command buffers that go wrong, and those that draw with what they draw.
use pn_base::fault;
use pn_gpu::*;
use std::sync::Mutex;
use std::sync::mpsc::channel;
use std::time::Duration;

/// Faults are armed for the whole process.
static TURN: Mutex<()> = Mutex::new(());
/// A pass that clears a texture, and what its callback was told.
fn clears(label: &str, after: &[&Fence]) -> (Fence, bool) {
    let q = &gpu().main;
    let t = q.texture(8, 8, fmt::RGBA16F);
    let mut c = q.cmd(label);
    after.iter().for_each(|f| c.after(f));
    c.render("clear", &[Target::clear(&t, [1.0; 4])], |_| ());
    let (tx, rx) = channel();
    c.on_done(move |g| tx.send(g.ok).unwrap());
    let f = c.commit();
    let ok = rx.recv_timeout(Duration::from_secs(20)).expect("the callback");
    (f, ok)
}
#[test]
fn what_depends_on_an_error_has_failed() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (good, ok) = clears("good", &[]);
    assert!(ok && good.wait().is_ok() && good.verdict() == Some(true));
    fault::arm("gpu.wrong", 1);
    let (wrong, ok) = clears("wrong", &[]);
    assert!(!ok && wrong.wait().is_err() && wrong.verdict() == Some(false));
    // one that draws with it, one that draws with that, one that has nothing to do with it
    let (a, ok) = clears("a", &[&good, &wrong]);
    assert!(!ok && a.wait().is_err() && a.verdict() == Some(false));
    let (b, ok) = clears("b", &[&a]);
    assert!(!ok && b.wait().is_err());
    let (c, ok) = clears("c", &[&good]);
    assert!(ok && c.wait().is_ok() && c.verdict() == Some(true));
    // the next one of that name
    let (d, ok) = clears("wrong", &[]);
    assert!(ok && d.wait().is_ok());
    // commands that were never run
    let q = &gpu().main;
    let big = q.texture(MAX_SIDE + 1, 8, fmt::RGBA16F);
    let mut x = q.cmd("big");
    x.render("clear", &[Target::clear(&big, [1.0; 4])], |_| ());
    let x = x.commit();
    assert_eq!(x.verdict(), Some(false));
    let (y, ok) = clears("y", &[&x]);
    assert!(!ok && y.wait().is_err() && y.verdict() == Some(false));
}
#[test]
fn a_verdict_is_not_given_before_the_end() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let q = &gpu().main;
    let t = q.texture(4096, 4096, fmt::RGBA32F);
    let mut seen = [0; 2];
    for _ in 0..20 {
        let mut c = q.cmd("slow");
        for _ in 0..40 {
            c.render("clear", &[Target::clear(&t, [0.5; 4])], |_| ());
        }
        let f = c.commit();
        while f.verdict().is_none() {
            seen[0] += 1;
            std::thread::yield_now();
        }
        assert!(f.is_done() && f.verdict() == Some(true) && f.wait().is_ok());
        seen[1] += 1;
    }
    assert!(seen[0] > 0 && seen[1] == 20, "{seen:?}");
}
