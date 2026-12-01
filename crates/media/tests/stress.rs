//! Behaviour under load, damage, cancellation and teardown.
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::time::{Duration, Instant};

fn h264() -> Option<PathBuf> {
    make("h264_closed.mp4", |out| {
        run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                &source(640, 360, "30", 150),
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-g",
                "30",
                "-bf",
                "3",
                "-x264-params",
                "b-pyramid=normal:scenecut=0",
                out,
            ],
        );
    })
}
fn hevc() -> Option<PathBuf> {
    make("hevc_open.mp4", |out| {
        run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                &source(640, 360, "24", 150),
                "-pix_fmt",
                "yuv420p10le",
                "-c:v",
                "libx265",
                "-preset",
                "medium",
                "-tag:v",
                "hvc1",
                "-x265-params",
                "log-level=error:keyint=24:min-keyint=24:scenecut=0:bframes=4:open-gop=1",
                out,
            ],
        );
    })
}
fn prores() -> Option<PathBuf> {
    make("prores_422.mov", |out| {
        run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                &source(640, 360, "24000/1001", 48),
                "-pix_fmt",
                "yuv422p10le",
                "-c:v",
                "prores_ks",
                "-profile:v",
                "2",
                out,
            ],
        );
    })
}
fn copy(p: &Path, name: &str) -> PathBuf {
    let d = dir().join("out");
    std::fs::create_dir_all(&d).unwrap();
    let q = d.join(format!("{}-{name}", std::process::id()));
    std::fs::copy(p, &q).unwrap();
    q
}
fn open(p: &Path) -> Arc<dyn VideoSource> {
    open_video(p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{e:#}"))
}
fn until(what: &str, secs: u64, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(secs), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(1))
    }
}

/// The cache budget belongs to the process: tests that change it run alone.
static BUDGET: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// Ten thousand random seeks: the memory of the process stays flat.
#[test]
#[ignore = "about a minute"]
fn no_leak_in_ten_thousand_seeks() {
    let _budget = BUDGET.write().unwrap_or_else(|e| e.into_inner());
    let (Some(a), Some(b)) = (h264(), hevc()) else { return };
    let s = [open(&a), open(&b)];
    cache::set_budget(64 << 20);
    let mut r = Rng(42);
    let mut base = 0;
    let t = Instant::now();
    for k in 0..10_000 {
        let s = &s[k % 2];
        let i = r.below(s.frame_count() as usize) as i64;
        let f = s.get(i).unwrap();
        assert_eq!(f.index, i);
        if k == 2000 {
            base = footprint()
        }
        if k % 1000 == 0 {
            eprintln!("{k}: {} MB", footprint() >> 20)
        }
    }
    let end = footprint();
    eprintln!("10000 seeks in {:.1} s, {} -> {} MB", t.elapsed().as_secs_f64(), base >> 20, end >> 20);
    assert!(end < base + (24 << 20), "{} MB -> {} MB", base >> 20, end >> 20);
    cache::set_budget(0);
}
/// Sources are opened, used and dropped at random moments: every callback fires exactly once and nothing hangs.
#[test]
fn drop_while_busy() {
    let _budget = BUDGET.read().unwrap_or_else(|e| e.into_inner());
    let (Some(a), Some(b), Some(c)) = (h264(), hevc(), prores()) else { return };
    let files = [a, b, c];
    let asked = Arc::new(AtomicUsize::new(0));
    let answered = Arc::new(AtomicUsize::new(0));
    let th: Vec<_> = (0..4u64)
        .map(|t| {
            let (files, asked, answered) = (files.clone(), asked.clone(), answered.clone());
            std::thread::spawn(move || {
                let mut r = Rng(100 + t);
                for k in 0..40 {
                    let s = open(&files[r.below(3)]);
                    let n = s.frame_count() as usize;
                    s.hint(t, r.below(n) as i64, if k % 2 == 0 { 1 } else { -1 }, 20, 1 + r.below(3) as u32);
                    for _ in 0..r.below(12) {
                        let answered = answered.clone();
                        asked.fetch_add(1, SeqCst);
                        let keep = if r.below(3) == 0 { Some(s.clone()) } else { None };
                        s.request(
                            r.below(n) as i64,
                            [Priority::Interactive, Priority::Prefetch, Priority::Background][r.below(3)],
                            Box::new(move |f| {
                                if let Err(e) = f {
                                    assert!(format!("{e:#}").contains("cancelled"), "{e:#}")
                                }
                                // the callback may hold the last reference to its source
                                drop(keep);
                                answered.fetch_add(1, SeqCst);
                            }),
                        );
                    }
                    if r.below(2) == 0 {
                        let _ = s.get(r.below(n) as i64).unwrap();
                    }
                    if r.below(4) == 0 {
                        std::thread::sleep(Duration::from_millis(r.below(8) as u64))
                    }
                    drop(s);
                }
            })
        })
        .collect();
    for t in th {
        t.join().unwrap()
    }
    until("all callbacks", 20, || asked.load(SeqCst) == answered.load(SeqCst));
}
#[test]
fn callbacks_may_use_the_source() {
    let _budget = BUDGET.read().unwrap_or_else(|e| e.into_inner());
    let Some(p) = h264() else { return };
    let p = copy(&p, "callbacks.mp4");
    let s = open(&p);
    let (tx, rx) = crossbeam_channel::bounded(1);
    let t = s.clone();
    s.request(
        40,
        Priority::Interactive,
        Box::new(move |f| {
            // blocking inside a callback must not deadlock
            let a = f.unwrap().index;
            let b = t.get(100).unwrap().index;
            let u = t.clone();
            t.request(
                7,
                Priority::Background,
                Box::new(move |f| {
                    let _ = tx.send((a, b, f.unwrap().index, u.frame_count()));
                }),
            );
        }),
    );
    assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), (40, 100, 7, 150));
    std::fs::remove_file(&p).unwrap();
}
/// Scrubbing: hundreds of requests arrive faster than they can be decoded; the last one is always answered, the queue stays short.
#[test]
fn scrubbing_drops_stale_requests() {
    let _budget = BUDGET.read().unwrap_or_else(|e| e.into_inner());
    let Some(p) = hevc() else { return };
    let p = copy(&p, "scrub.mp4");
    let s = open(&p);
    let done = Arc::new(AtomicUsize::new(0));
    let cancelled = Arc::new(AtomicUsize::new(0));
    let mut r = Rng(8);
    let total = 400;
    for _ in 0..total {
        let (done, cancelled) = (done.clone(), cancelled.clone());
        s.request(
            r.below(150) as i64,
            Priority::Interactive,
            Box::new(move |f| {
                if f.is_ok() {
                    done.fetch_add(1, SeqCst);
                } else {
                    cancelled.fetch_add(1, SeqCst);
                }
            }),
        );
    }
    let (tx, rx) = crossbeam_channel::bounded(1);
    let t = Instant::now();
    s.request(
        149,
        Priority::Interactive,
        Box::new(move |f| {
            let _ = tx.send(f.map(|f| f.index));
        }),
    );
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap(), 149);
    eprintln!("last scrub position after {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    until("all answers", 10, || done.load(SeqCst) + cancelled.load(SeqCst) == total);
    assert!(cancelled.load(SeqCst) > total / 4, "{} of {total} cancelled", cancelled.load(SeqCst));
    std::fs::remove_file(&p).unwrap();
}
#[test]
fn playback_windows_fill_and_stay() {
    let _budget = BUDGET.write().unwrap_or_else(|e| e.into_inner());
    let (Some(a), Some(b)) = (h264(), hevc()) else { return };
    // a private copy: other tests must not put its frames into the cache
    let a = copy(&a, "windows.mp4");
    let s = open(&a);
    let have = |s: &Arc<dyn VideoSource>, lo: i64, hi: i64| (lo..=hi).all(|i| s.try_get(i).is_some());
    until("forward window", 10, || {
        s.hint(5, 37, 1, 24, 1);
        have(&s, 37, 61)
    });
    until("reverse window", 10, || {
        s.hint(5, 97, -1, 24, 1);
        have(&s, 73, 97)
    });
    until("double speed", 10, || {
        s.hint(5, 10, 1, 10, 2);
        (0..=10).all(|k| s.try_get(10 + 2 * k).is_some())
    });
    // key frames only: the source has one every 30 frames
    until("shuttle", 10, || {
        s.hint(5, 0, 1, 5, 30);
        (0..5).all(|k| s.try_get(k * 30).is_some())
    });
    assert_eq!(s.try_get_near(139, 25).map(|f| f.index), Some(120));
    // a window that is in use survives any amount of other decoding
    cache::set_budget(48 << 20);
    until("window", 10, || {
        s.hint(5, 37, 1, 12, 1);
        have(&s, 37, 49)
    });
    let t = open(&b);
    for i in 0..150 {
        t.get(i).unwrap();
        s.hint(5, 37, 1, 12, 1)
    }
    assert!(have(&s, 37, 49));
    let st = cache::stats();
    assert!(st.bytes <= st.budget, "{st:?}");
    s.hint(5, 0, 0, 0, 1);
    cache::set_budget(0);
    std::fs::remove_file(&a).unwrap();
}
/// Bit errors in the media data: pictures may look bad, but every frame is answered and nothing hangs.
#[test]
fn damaged_media() {
    let _budget = BUDGET.read().unwrap_or_else(|e| e.into_inner());
    let (Some(a), Some(b), Some(c)) = (h264(), hevc(), prores()) else { return };
    for (p, name) in [(a, "bad.h264.mp4"), (b, "bad.hevc.mp4"), (c, "bad.prores.mov")] {
        let q = copy(&p, name);
        let mut d = std::fs::read(&q).unwrap();
        let at = d.windows(4).position(|w| w == b"mdat").unwrap() + 8;
        let end = d.windows(4).rposition(|w| w == b"moov").filter(|m| *m > at).unwrap_or(d.len()) - 8;
        let mut r = Rng(77);
        for _ in 0..8 {
            let i = at + 3000 + r.below(end - at - 4000);
            d[i] ^= 1 << r.below(8)
        }
        std::fs::write(&q, &d).unwrap();
        let s = open(&q);
        let (mut ok, mut bad, mut marked) = (0, vec![], 0);
        for i in (0..s.frame_count()).chain((0..s.frame_count()).rev().step_by(5)) {
            match s.get(i) {
                Ok(f) => {
                    assert_eq!(f.index, i);
                    marked += f.concealed as i64;
                    ok += 1
                }
                Err(e) => bad.push(format!("{i}: {e:#}")),
            }
        }
        eprintln!("{name}: {ok} frames ({marked} marked), {bad:?}, {:?}", s.damage());
        assert_eq!(marked > 0, !s.damage().is_empty(), "{name}");
        assert!(bad.is_empty(), "{name}: {ok} frames, {bad:#?}");
        drop(s);
        std::fs::remove_file(&q).unwrap();
    }
}
#[test]
fn truncated_and_vanishing_files() {
    let _budget = BUDGET.read().unwrap_or_else(|e| e.into_inner());
    let Some(p) = prores() else { return };
    let q = copy(&p, "short.mov");
    let full = open(&q).frame_count();
    let len = std::fs::metadata(&q).unwrap().len();
    // moov first? ffmpeg puts it last: keep it by rewriting the file with faststart
    let f = copy(&p, "fast.mov");
    run("ffmpeg", &["-v", "error", "-y", "-i", p.to_str().unwrap(), "-c", "copy", "-movflags", "faststart", f.to_str().unwrap()]);
    std::fs::OpenOptions::new().write(true).open(&f).unwrap().set_len(len * 2 / 3).unwrap();
    let s = open(&f);
    assert!(s.frame_count() > full / 3 && s.frame_count() <= full);
    let unreadable = |r: pn_base::Result<FrameRef>| MediaError::of(&r.err().expect("an error")) == Some(Fault::Unreadable);
    for i in 0..s.frame_count() {
        match s.get(i) {
            Ok(f) => assert_eq!((number(&f), f.concealed), (Some(i), false)),
            Err(e) => assert!(i > full / 3 && MediaError::of(&e) == Some(Fault::Unreadable), "frame {i}: {e:#}"),
        }
    }
    // a file cut while it is open: what is gone is an error
    let s = open(&q);
    s.get(0).unwrap();
    std::fs::OpenOptions::new().write(true).open(&q).unwrap().set_len(len / 2).unwrap();
    cache::clear();
    let first = number(&s.get(3).unwrap()).unwrap();
    assert_eq!(first, 3);
    assert!(unreadable(s.get(full - 1)));
    // deleted while open: the right picture from the open handle, or an error
    std::fs::remove_file(&q).unwrap();
    cache::clear();
    match s.get(5) {
        Ok(f) => assert_eq!(number(&f), Some(5)),
        Err(e) => assert_eq!(MediaError::of(&e), Some(Fault::Missing)),
    }
    std::fs::remove_file(&f).unwrap();
}
#[test]
fn many_sources_at_once() {
    let _budget = BUDGET.read().unwrap_or_else(|e| e.into_inner());
    let (Some(a), Some(b), Some(c)) = (h264(), hevc(), prores()) else { return };
    let th: Vec<_> = (0..12usize)
        .map(|t| {
            let p = copy([&a, &b, &c][t % 3], &format!("m{t}.{}", ["mp4", "mp4", "mov"][t % 3]));
            std::thread::spawn(move || {
                let s = open(&p);
                let n = s.frame_count();
                for i in 0..n {
                    s.hint(1, i, 1, 8, 1);
                    assert_eq!(number(&s.get(i).unwrap()), Some(i))
                }
                for i in (0..n).rev().step_by(3) {
                    assert_eq!(number(&s.get(i).unwrap()), Some(i))
                }
                drop(s);
                std::fs::remove_file(&p).unwrap();
            })
        })
        .collect();
    for t in th {
        t.join().unwrap()
    }
}
/// Requests a thousand times faster than callbacks run: memory and queues stay bounded, every callback still fires.
#[test]
fn slow_callbacks_push_back() {
    let _budget = BUDGET.read().unwrap_or_else(|e| e.into_inner());
    let Some(p) = h264() else { return };
    let p = copy(&p, "slow.mp4");
    let s = open(&p);
    s.get(0).unwrap();
    let before = footprint();
    let done = Arc::new(AtomicUsize::new(0));
    let total = 20_000;
    for k in 0..total {
        let done = done.clone();
        s.request(
            (k % 150) as i64,
            Priority::Interactive,
            Box::new(move |_| {
                std::thread::sleep(Duration::from_micros(50));
                done.fetch_add(1, SeqCst);
            }),
        );
    }
    let grown = footprint().saturating_sub(before) >> 20;
    until("all callbacks", 30, || done.load(SeqCst) == total);
    assert!(grown < 400, "{grown} MB");
    std::fs::remove_file(&p).unwrap();
}
