//! M-4 : when the decoders of the system fail although nothing is wrong with the files. Only on request, by hand and alone on the
//! machine: it takes as many decoders as the system gives. `cargo test -p pn-media --test pressure -- --ignored --nocapture`
#![cfg(debug_assertions)]
mod common;
use common::*;
use pn_media::*;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

fn fixture(name: &str, w: u32, h: u32, codec: &[&str]) -> Option<PathBuf> {
    make(name, |o| {
        let src = source(w, h, "25", 60);
        run("ffmpeg", &[&["-v", "error", "-y", "-f", "lavfi", "-i", &src][..], codec, &["-g", "12", "-bf", "2", o]].concat());
    })
}
/// Of this process, in MB.
fn footprint() -> u64 {
    // SAFETY: plain data of this process; the call fills in the struct of the version it is asked for.
    unsafe {
        let mut r: libc::rusage_info_v4 = std::mem::zeroed();
        libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, (&raw mut r).cast());
        r.ri_phys_footprint >> 20
    }
}
/// More and more files at once, beside some that the system decodes in software. Every frame has to be the right one in the end and no file
/// damaged, whatever the decoders say; what they say, and with how many sessions, is printed.
#[test]
#[ignore]
fn when_the_decoders_fail() {
    let x264 = ["-c:v", "libx264", "-preset", "veryfast"];
    let soft = [
        fixture("pressure10.mp4", 640, 360, &[&x264[..], &["-pix_fmt", "yuv420p10le"]].concat()),
        fixture("pressure42210.mov", 640, 360, &[&x264[..], &["-pix_fmt", "yuv422p10le"]].concat()),
    ];
    let Some(hard) = fixture("pressure8.mp4", 960, 540, &[&x264[..], &["-pix_fmt", "yuv420p"]].concat()) else { return };
    let soft: Vec<PathBuf> = soft.into_iter().flatten().collect();
    let d = dir().join("out").join(format!("{}-pressure", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let wish = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<u64>().ok());
    let steps: Vec<usize> = match std::env::var("PRESSURE") {
        Ok(v) => v.split(',').filter_map(|x| x.parse().ok()).collect(),
        _ => vec![25, 50, 100, 150, 200, 250, 300, 400],
    };
    // MB of the frame cache: pictures that are kept are memory as well
    if let Some(mb) = wish("PRESSURE_CACHE") {
        cache::set_budget(mb << 20)
    }
    for n in steps {
        cache::clear();
        inject::said();
        let t = Instant::now();
        let copy = |k: usize| {
            let q = d.join(format!("{k:03}.mp4"));
            if !q.exists() {
                std::fs::copy(&hard, &q).unwrap();
            }
            open_video(&q, 0, OpenOptions::default()).unwrap()
        };
        let all: Vec<Arc<dyn VideoSource>> = (0..n).map(copy).collect();
        let (stop, read, held) = (AtomicBool::new(false), AtomicU64::new(0), AtomicU64::new(0));
        let (hard, all_of) = (AtomicU64::new(0), AtomicU64::new(0));
        std::thread::scope(|sc| {
            sc.spawn(|| {
                while !stop.load(Relaxed) {
                    let a = inject::alive();
                    hard.fetch_max(a.0.max(0) as u64, Relaxed);
                    all_of.fetch_max((a.0 + a.1).max(0) as u64, Relaxed);
                    std::thread::sleep(Duration::from_micros(500));
                }
            });
            for p in &soft {
                for dir in [1i64, -1] {
                    let (stop, read) = (&stop, &read);
                    sc.spawn(move || {
                        let s = open_video(p, 0, OpenOptions::default()).unwrap();
                        let mut i = 0i64;
                        while !stop.load(Relaxed) {
                            i = (i + dir).rem_euclid(60);
                            let f = s.get(i).unwrap_or_else(|e| panic!("{e:#}"));
                            assert_eq!((f.concealed, number(&f)), (false, Some(i)), "{} frame {i}", p.display());
                            read.fetch_add(1, Relaxed);
                            if i == 0 {
                                cache::clear()
                            }
                        }
                        assert!(s.damage().is_empty());
                    });
                }
            }
            for i in 0..60 {
                let list: Vec<_> = all.iter().map(|s| (s.clone(), i)).collect();
                for (k, r) in need(&list, &Ask { limit: Duration::from_secs(120), ..Ask::default() }).into_iter().enumerate() {
                    let f = r.unwrap_or_else(|e| panic!("file {k} frame {i}: {e:#}"));
                    assert_eq!((f.concealed, number(&f)), (false, Some(i)), "file {k} frame {i}");
                }
                held.fetch_max(cache::stats().frames as u64, Relaxed);
            }
            stop.store(true, Relaxed);
        });
        let said = inject::said();
        let mut kinds: BTreeMap<(i32, bool), usize> = BTreeMap::new();
        said.iter().for_each(|s| *kinds.entry((s.1, s.2)).or_default() += 1);
        let first = said.first().map(|s| (s.1, s.2, s.3, s.4, (s.0 - t).as_millis()));
        println!(
            "PRESSURE {n} files: {} sessions ({} in hardware) and {} kept frames at most, {} frames beside, {} errors {kinds:?}, the first (status, hardware, sessions hw, sw, ms) {first:?}, footprint {} MB",
            all_of.load(Relaxed),
            hard.load(Relaxed),
            held.load(Relaxed),
            read.load(Relaxed),
            said.len(),
            footprint()
        );
        assert!(all.iter().all(|s| s.damage().is_empty()));
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// Pictures instead of sessions: one small file after the other, everything that is decoded stays in the frame cache (it counts bytes).
#[test]
#[ignore]
fn when_pictures_run_out() {
    let Some(p) = make("pressure_small.mp4", |o| {
        let src = source(320, 180, "25", 250);
        let codec = ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-g", "25", "-bf", "2"];
        run("ffmpeg", &[&["-v", "error", "-y", "-f", "lavfi", "-i", &src][..], &codec, &[o]].concat());
    }) else {
        return;
    };
    let d = dir().join("out").join(format!("{}-pictures", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let most: usize = std::env::var("PRESSURE").ok().and_then(|v| v.parse().ok()).unwrap_or(100);
    cache::clear();
    inject::said();
    let mut first = None;
    for k in 0..most {
        let q = d.join(format!("{k:03}.mp4"));
        std::fs::copy(&p, &q).unwrap();
        let s = open_video(&q, 0, OpenOptions::default()).unwrap();
        for i in 0..250 {
            s.hint(3, i, 1, 12, 1);
            let f = need(&[(s.clone(), i)], &Ask { limit: Duration::from_secs(60), ..Ask::default() }).pop().unwrap();
            match f {
                Ok(f) => assert_eq!((f.concealed, number(&f)), (false, Some(i)), "file {k} frame {i}"),
                Err(e) => println!("PICTURES file {k} frame {i}: {e:#}"),
            }
        }
        s.hint(3, 0, 0, 0, 1);
        assert!(s.damage().is_empty());
        let said = inject::said();
        let st = cache::stats();
        if first.is_none() && !said.is_empty() {
            first = Some(k);
            println!(
                "PICTURES first error in file {k}: {} kept, {} MB, {:?}, sessions {:?}",
                st.frames,
                st.bytes >> 20,
                said[0].1,
                inject::alive()
            );
        }
        if k % 10 == 9 {
            println!(
                "PICTURES {} files: {} kept, {} MB, {} errors, footprint {} MB",
                k + 1,
                st.frames,
                st.bytes >> 20,
                said.len(),
                footprint()
            );
        }
    }
    cache::clear();
    std::fs::remove_dir_all(&d).unwrap();
}
