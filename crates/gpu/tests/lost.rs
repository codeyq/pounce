//! A GPU that gives up. Nothing here brings one to a hang: commands are told to fail (`lost::pretend`, `fault`).
use parking_lot::Mutex;
use pn_base::{Result, fault};
use pn_gpu::lost::{self, State};
use pn_gpu::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// There is one GPU for the process.
static TURN: Mutex<()> = Mutex::new(());
/// Whatever happens to a test, the GPU is well for the next one.
struct Turn(#[allow(dead_code)] parking_lot::MutexGuard<'static, ()>);
fn turn() -> Turn {
    Turn(TURN.lock())
}
impl Drop for Turn {
    fn drop(&mut self) {
        lost::pretend(0);
        lost::again();
        let t = Instant::now();
        while lost::state() != State::Well && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5))
        }
    }
}
const FILL: &str = "#include <metal_stdlib>\nusing namespace metal;\nkernel void fill(device uchar *o [[buffer(0)]], uint i [[thread_position_in_grid]]) { o[i] = 7; }";
/// A kernel writes, and what it wrote is read.
fn draws(label: &str) -> Result<()> {
    let g = gpu();
    let k = g.compute_pipeline(&g.compile("fill", FILL)?, "fill", &[])?;
    let q = &g.main;
    let b = q.buffer(64);
    b.fill_zero();
    let mut c = q.cmd(label);
    c.compute("fill", |e| {
        e.pipeline(&k);
        e.buf(0, &b);
        e.dispatch(64, 1)
    });
    c.commit().wait()?;
    pn_base::ensure!(b.read::<u8>(0, 64) == [7; 64], "nothing was drawn");
    Ok(())
}
fn heard() -> Arc<Mutex<Vec<State>>> {
    let l = Arc::new(Mutex::new(vec![]));
    let w = Arc::downgrade(&l);
    lost::on_change(move |s| w.upgrade().map(|l| l.lock().push(s)).is_some());
    l
}
#[track_caller]
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(60), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}
/// All that is drawn fails: after a few of them everything is made anew, and the same is drawn again with the same pipeline, by whoever asks next.
#[test]
fn everything_is_made_anew() {
    let _turn = turn();
    draws("ok").unwrap();
    // (it was not asked a moment ago)
    std::thread::sleep(Duration::from_millis(600));
    let (l, life) = (heard(), lost::lives());
    let kept = Kept::new();
    let made = std::cell::Cell::new(0);
    let one = || *kept.get_or_init(|| made.replace(made.get() + 1));
    assert_eq!((one(), one()), (0, 0));
    let idle = {
        drop(gpu().main.texture(333, 222, fmt::RGBA16F));
        gpu().main.pool_bytes()
    };
    assert!(idle > 0);
    let held = gpu().main.texture(444, 222, fmt::RGBA16F);
    lost::pretend(1);
    let first = draws("a").unwrap_err();
    assert!(first.chain().any(|e| e.is::<lost::Failed>()), "{first:#}");
    assert_eq!((lost::lives(), lost::state()), (life, State::Well), "one failure is none");
    for _ in 1..lost::MANY {
        assert!(draws("a").is_err());
    }
    until("made anew", || l.lock().len() == 2);
    assert_eq!((l.lock().clone(), lost::lives()), (vec![State::Lost, State::Well], life + 1));
    let idle = gpu().main.pool_bytes();
    drop(held);
    assert_eq!(gpu().main.pool_bytes(), idle, "what was made before is not used again");
    assert!(idle < 444 * 222 * 8, "{idle}");
    let made_before = made_here();
    draws("a").unwrap();
    assert_eq!(made_here(), made_before, "nobody who draws waits for a compiler");
    assert_eq!((one(), one()), (1, 1), "what is made once for it is made once more");
    lost::pretend(0);
}
/// It does not help: that is said once, nobody is asked all the time, and it is over with the first thing that is drawn, or when somebody asks again.
#[test]
fn it_is_gone_after_two_tries_until_something_is_drawn() {
    let _turn = turn();
    let (l, life) = (heard(), lost::lives());
    lost::pretend(u32::MAX / 2);
    until("given up", || draws("a").is_err() && l.lock().len() == 2);
    assert_eq!((l.lock().clone(), lost::lives(), lost::state()), (vec![State::Lost, State::Gone], life + 2, State::Gone));
    for _ in 0..20 {
        assert!(draws("a").is_err());
    }
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!((l.lock().len(), lost::lives()), (2, life + 2), "it is not tried for ever");
    // asked again in vain, and then not
    lost::again();
    until("tried again", || lost::lives() == life + 4 && l.lock().len() == 4);
    assert_eq!(lost::state(), State::Gone);
    lost::pretend(0);
    lost::again();
    until("it is back", || lost::state() == State::Well);
    // the same without anybody asking
    lost::pretend(u32::MAX / 2);
    until("given up", || draws("a").is_err() && lost::state() == State::Gone);
    lost::pretend(0);
    draws("a").unwrap();
    until("it is back", || lost::state() == State::Well);
    assert_eq!(l.lock().last(), Some(&State::Well));
}
/// Who is told takes his time with it: what came meanwhile is said afterwards, and the last word is how it is.
#[test]
fn the_last_word_is_how_it_is() {
    let _turn = turn();
    let l = Arc::new(Mutex::new(vec![]));
    let w = Arc::downgrade(&l);
    lost::on_change(move |s| {
        let Some(l) = w.upgrade() else { return false };
        if s == State::Gone {
            std::thread::sleep(Duration::from_millis(150))
        }
        l.lock().push(s);
        true
    });
    lost::pretend(u32::MAX / 2);
    until("given up", || draws("a").is_err() && lost::state() == State::Gone);
    // it is well again while that is still being said
    lost::pretend(0);
    assert_eq!(lost::ask(&|| false), State::Well);
    until("the last word", || l.lock().last() == Some(&State::Well));
    assert_eq!(*l.lock(), [State::Lost, State::Gone, State::Well]);
}
/// A shader that fails every time is wrong: the GPU is asked, and is well.
#[test]
fn work_that_is_wrong_is_no_loss() {
    let _turn = turn();
    let (l, life) = (heard(), lost::lives());
    fault::arm("gpu.wrong", 40);
    for _ in 0..40 {
        assert!(draws("wrong").is_err());
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!((l.lock().len(), lost::lives(), lost::state()), (0, life, State::Well));
    // who must not lose its work does it a second time, not a third
    fault::arm("gpu.wrong", 40);
    let mut n = 0;
    let e = lost::retried(&|| false, || {
        n += 1;
        draws("wrong")
    });
    assert!(e.is_err() && n == 2, "{n}");
    fault::arm("gpu.wrong", 0);
    assert_eq!(lost::lives(), life);
}
/// Work that must not be lost is done again when everything was made anew; when that does not help it says so.
#[test]
fn work_is_done_again() {
    let _turn = turn();
    lost::pretend(1);
    let mut n = 0;
    lost::retried(&|| false, || {
        n += 1;
        draws("job")
    })
    .unwrap();
    assert_eq!(n, 2);
    lost::pretend(u32::MAX / 2);
    let e = format!("{:#}", lost::retried(&|| false, || draws("job")).unwrap_err());
    assert!(e.contains("the GPU draws nothing") && e.contains("GPU error"), "{e}");
    lost::pretend(0);
    lost::retried(&|| false, || draws("job")).unwrap();
    until("it is back", || lost::state() == State::Well);
}
/// What is under way ends before the queues are changed: many threads draw while everything is made anew, and nothing is mixed up.
#[test]
fn many_draw_meanwhile() {
    let _turn = turn();
    let life = lost::lives();
    std::thread::scope(|s| {
        for k in 0..6 {
            s.spawn(move || {
                for i in 0..60 {
                    if k == 0 && i == 20 {
                        lost::pretend(1)
                    }
                    lost::retried(&|| false, || draws("many")).unwrap();
                }
            });
        }
    });
    lost::pretend(0);
    assert_eq!(lost::lives(), life + 1);
    draws("after").unwrap();
}
