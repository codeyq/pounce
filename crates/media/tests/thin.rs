//! A seek decodes what the picture needs, not everything between the sync picture and it; the pictures are the same. Counts, not times.
mod common;
#[path = "common/hevc.rs"]
mod hevc;
use common::*;
use pn_media::*;
use std::path::Path;

static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
fn open(p: &Path) -> std::sync::Arc<dyn VideoSource> {
    open_video(p, 0, OpenOptions::default()).unwrap()
}
/// Sync samples of a file, as frames shown.
fn syncs(p: &Path) -> Vec<i64> {
    let o = ffprobe(p, &["-select_streams", "v:0", "-show_entries", "packet=pts,flags", "-of", "csv=p=0"]);
    let mut v: Vec<(i64, bool)> = o.lines().filter_map(|l| l.split_once(',')).filter_map(|(a, b)| Some((a.parse().ok()?, b.starts_with('K')))).collect();
    v.sort_unstable();
    v.iter().enumerate().filter(|x| x.1.1).map(|x| x.0 as i64).collect()
}
struct Counts {
    way: u64,
    decoded: u64,
    bytes: u64,
}
/// Frames looked for one by one, with nothing kept; every picture is that of playing to it from the sync picture.
fn seeks(p: &Path, frames: &[i64]) -> Counts {
    let keys = syncs(p);
    let sync = |i: i64| *keys.iter().rev().find(|s| **s <= i).unwrap_or(&0);
    let mut c = Counts { way: 0, decoded: 0, bytes: 0 };
    let look = open(p);
    let found: Vec<u64> = frames
        .iter()
        .map(|i| {
            cache::clear();
            let w = Work::now();
            let f = look.get(*i).unwrap_or_else(|e| panic!("{}: frame {i}: {e:#}", p.display()));
            let w = Work::now() - w;
            assert!(!f.concealed, "{} {i}", p.display());
            c.way += (i - sync(*i) + 1) as u64;
            c.decoded += w.decoded;
            c.bytes += w.bytes;
            luma_hash(&f)
        })
        .collect();
    drop(look);
    for (i, found) in frames.iter().zip(found) {
        cache::clear();
        let plays = open(p);
        let mut last = None;
        for j in sync(*i)..=*i {
            last = Some(plays.get(j).unwrap());
        }
        assert_eq!(luma_hash(&last.unwrap()), found, "{}: frame {i} (sync {})", p.display(), sync(*i));
    }
    cache::clear();
    c
}
/// Every file of the kit that is HEVC, from every camera.
#[test]
fn the_pictures_of_the_cameras_are_the_same() {
    let _a = alone();
    home();
    let mut r = Rng(0x5eed);
    for name in [
        "NIKON Z f/DSC_2101.MOV",
        "NIKON Z f/DSC_2102.MOV",
        "SONY ILCE-7RM5/C0011.MP4",
        "SONY ILCE-7RM5/C0014.MP4",
        "DJI Osmo Pocket 4/DJI_20260903064512_0001_D.MP4",
        "DJI Osmo Pocket 4/DJI_20260903093000_0007_D.MP4",
        "DJI Mini 4 Pro/DJI_20260903070301_0004_D.MP4",
        "iPhone 17 Pro/IMG_4103.MOV",
        "Patterns/counter-59.94.mp4",
    ] {
        let Some(p) = kit(name) else { return };
        let n = open(&p).frame_count() as usize;
        // far from each other, so that none is a step from the one before
        let mut at: Vec<i64> = vec![];
        while at.len() < 4 {
            let i = r.below(n) as i64;
            if at.last().is_none_or(|l| (l - i).abs() > 60 || n < 120) {
                at.push(i)
            }
        }
        let c = seeks(&p, &at);
        println!("{name}: {} of {} pictures decoded, {} bytes", c.decoded, c.way, c.bytes);
        assert!(c.decoded <= c.way + 2 * 4, "{name}: {} of {}", c.decoded, c.way);
    }
}
/// Hardware encoders make P pictures four apart and B pictures that only those beside them refer to.
#[test]
fn a_seek_decodes_a_third_of_the_way() {
    let _a = alone();
    home();
    let Some(p) = kit("NIKON Z f/DSC_2101.MOV") else { return };
    let keys = syncs(&p);
    assert!(keys.len() > 2, "{keys:?}");
    let gop = keys[1] - keys[0];
    let at: Vec<i64> = [1, 0, 2].iter().map(|k| keys[*k] + gop - 3).collect();
    let c = seeks(&p, &at);
    println!("{} of {} pictures decoded", c.decoded, c.way);
    assert!(c.decoded * 5 <= c.way * 2, "{} of {} pictures were decoded", c.decoded, c.way);
}
/// All frames of a small file, as playing gives them.
fn played(p: &Path) -> Vec<u64> {
    let v = open(p);
    let all = (0..v.frame_count()).map(|i| luma_hash(&v.get(i).unwrap())).collect();
    drop(v);
    cache::clear();
    all
}
/// After a seek it goes on forwards without decoding anything twice; the step back is there after a moment, as it was when everything was decoded.
#[test]
fn going_on_from_a_seek() {
    let _a = alone();
    home();
    let Some(p) = kit("Patterns/counter-59.94.mp4") else { return };
    let want = played(&p);
    let keys = syncs(&p);
    let at = keys.windows(2).map(|k| (k[0] + k[1]) / 2 + 1).nth(1).unwrap();
    let v = open(&p);
    let w = Work::now();
    assert_eq!(luma_hash(&v.get(at).unwrap()), want[at as usize]);
    let seek = Work::now() - w;
    let w = Work::now();
    for i in at + 1..at + 24 {
        v.hint(7, i, 1, 8, 1);
        assert_eq!(luma_hash(&v.get(i).unwrap()), want[i as usize], "frame {i} after the seek to {at}");
    }
    v.hint(7, 0, 0, 0, 1);
    let on = Work::now() - w;
    // (the window is read ahead, and a little more that its pictures refer to)
    assert!(on.decoded <= 24 + 8 + 40, "{seek:?}, then {on:?}");
    drop(v);
    cache::clear();
    let v = open(&p);
    v.get(at).unwrap();
    let t = std::time::Instant::now();
    while (1..=6).any(|k| v.try_get(at - k).is_none()) {
        assert!(t.elapsed().as_secs() < 60, "the pictures in front of a frame that somebody looks at never came");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let w = Work::now();
    for k in 1..=6 {
        assert_eq!(luma_hash(&v.get(at - k).unwrap()), want[(at - k) as usize], "a step back to {}", at - k);
    }
    assert!((Work::now() - w).decoded <= 60, "steps back decoded again");
    cache::clear();
}
/// Somebody looks about in a group of pictures: all of it is made meanwhile, and every look after that is one into memory. A single look makes nothing
/// beside itself, nor does a group that the cache cannot hold, nor one that is looked at while something plays.
#[test]
fn looking_about_makes_the_group() {
    let _a = alone();
    home();
    if pn_media::strained() {
        println!("the Mac is hot or saves energy: no group is made, and nothing is tested");
        return;
    }
    let Some(p) = kit("Patterns/counter-59.94.mp4") else { return };
    let want = played(&p);
    let keys = syncs(&p);
    let (from, gop) = (keys[1], keys[2] - keys[1]);
    let there = |v: &dyn VideoSource| (from..from + gop).filter(|i| v.try_get(*i).is_some()).count() as i64;
    let looks = |v: &dyn VideoSource, n: usize| {
        for k in [gop - 5, 11, gop - 27, 24].into_iter().take(n) {
            assert_eq!(luma_hash(&v.get(from + k).unwrap()), want[(from + k) as usize], "{k}")
        }
    };
    // until nothing has been decoded for a while, however slow the machine is
    let rest = || {
        let (mut w, mut still) = (Work::now(), 0);
        while still < 5 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let now = Work::now();
            still = if now == w { still + 1 } else { 0 };
            w = now;
        }
    };
    // (what is decoded on the way within twelve frames of it is kept, and six frames in front of it are made)
    for (n, plays) in [(1, false), (2, false), (4, true)] {
        let v = open(&p);
        if plays {
            v.hint(5, 0, 1, 4, 1)
        }
        looks(&*v, n);
        rest();
        println!("{n} looks, {}: {} of {gop} there", if plays { "playing" } else { "still" }, there(&*v));
        assert!(there(&*v) < gop, "{n} looks made {} of {gop}", there(&*v));
        drop(v);
        cache::clear();
    }
    // what was made for a look is thrown away before the next one: nobody would find it again
    let (v, w) = (open(&p), Work::now());
    let at = [gop - 5, 11, gop - 27, 24];
    for (k, f) in at.into_iter().enumerate() {
        assert_eq!(luma_hash(&v.get(from + f).unwrap()), want[(from + f) as usize], "{f}");
        if k + 1 < at.len() {
            cache::clear()
        }
    }
    rest();
    let w = Work::now() - w;
    println!("a cache that is emptied: {w:?}, {} of {gop} there", there(&*v));
    // (a decoder for the looks and one for what lies in front of the last of them)
    assert!(w.decoders <= 2 && there(&*v) < gop / 2, "{w:?}, {} of {gop}", there(&*v));
    drop(v);
    cache::clear();
    // what is made does not stay there: it is not made again and again
    rest();
    let (v, budget) = (open(&p), cache::stats().budget);
    let one = v.get(0).unwrap().bytes();
    cache::set_budget(one * gop as u64 / 2);
    let w = Work::now();
    looks(&*v, 4);
    rest();
    let w = Work::now() - w;
    println!("a small cache: {w:?}, {} of {gop} there", there(&*v));
    assert!(there(&*v) <= gop / 2 && w.decoded as i64 <= 4 * gop, "{w:?}");
    cache::set_budget(budget);
    drop(v);
    cache::clear();
    // (what played is forgotten after a moment)
    rest();
    let v = open(&p);
    let w = Work::now();
    looks(&*v, 4);
    let t = std::time::Instant::now();
    while there(&*v) < gop {
        assert!(t.elapsed().as_secs() < 60, "{} of {gop} pictures were made", there(&*v));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let made = Work::now() - w;
    // once, beside the looks
    assert!(made.decoded as i64 <= 3 * gop, "{made:?}");
    let w = Work::now();
    // (not one after the other: that is a window, which is read ahead)
    for i in (from..from + gop).step_by(2).chain((from + 1..from + gop).step_by(2)) {
        assert_eq!(luma_hash(&v.get(i).unwrap()), want[i as usize], "{i}")
    }
    assert_eq!((Work::now() - w).decoded, 0);
    cache::clear();
}
/// Seeks, steps, windows forwards, backwards and over several frames, and requests that are overtaken, in any order: always the right picture.
#[test]
fn in_any_order() {
    let _a = alone();
    home();
    let Some(p) = kit("Patterns/counter-59.94.mp4") else { return };
    let want = played(&p);
    let n = want.len();
    let v = open(&p);
    let mut r = Rng(0xabcd1234);
    let mut at = 0i64;
    for k in 0..160 {
        let check = |i: i64| assert_eq!(luma_hash(&v.get(i).unwrap()), want[i as usize], "operation {k}, frame {i}");
        match r.below(8) {
            0 | 1 => at = r.below(n) as i64,
            2 => at = (at + 1 + r.below(20) as i64).min(n as i64 - 1),
            3 => at = (at - 1 - r.below(20) as i64).max(0),
            4 => {
                let (dir, step) = ([1, -1][r.below(2)], [1, 1, 2, 4, 8][r.below(5)]);
                v.hint(3, at, dir, 12, step);
                for j in 0..6 {
                    check((at + j * dir as i64 * step as i64).clamp(0, n as i64 - 1))
                }
                v.hint(3, 0, 0, 0, 1)
            }
            5 => {
                for _ in 0..6 {
                    v.request(r.below(n) as i64, Priority::Interactive, Box::new(|_| {}));
                    std::thread::sleep(std::time::Duration::from_micros(r.below(3000) as u64))
                }
            }
            6 => v.request(r.below(n) as i64, Priority::Background, Box::new(|_| {})),
            _ => cache::clear(),
        }
        check(at)
    }
    assert!(v.damage().is_empty());
    cache::clear();
}
/// A decoder that fails where pictures were left out: nothing is said against the file, and everything of it is decoded from then on.
#[cfg(debug_assertions)]
#[test]
fn a_decoder_that_does_not_like_it() {
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    let _a = alone();
    home();
    let Some(k) = kit("Patterns/counter-59.94.mp4") else { return };
    let want = played(&k);
    let keys = syncs(&k);
    // (rules go by the path)
    let p = dir().join("thin-refused.mp4");
    std::fs::copy(&k, &p).unwrap();
    let left = std::sync::Arc::new(AtomicU32::new(1));
    let (l, q) = (left.clone(), p.clone());
    let target = keys[1] as u32 + 20;
    let _rule = inject::rule(move |f, s| {
        let hit = f == q && s.is_some_and(|s| s > target) && l.try_update(SeqCst, SeqCst, |x| x.checked_sub(1)).is_ok();
        hit.then_some(-12909)
    });
    let v = open(&p);
    let at = keys[1] + 22;
    let f = v.get(at).unwrap();
    assert_eq!((left.load(SeqCst), f.concealed), (0, false));
    assert_eq!(luma_hash(&f), want[at as usize]);
    assert!(v.damage().is_empty(), "{:?}", v.damage());
    drop(f);
    cache::clear();
    let w = Work::now();
    let at = keys[2] + 22;
    assert_eq!(luma_hash(&v.get(at).unwrap()), want[at as usize]);
    let w = Work::now() - w;
    assert!(w.decoded >= 20, "{w:?}");
    cache::clear();
    std::fs::remove_file(&p).unwrap();
}
/// A file of groups of `GROUP` pictures. The second picture of a group (`KEPT`) is referred to by one in the middle (`LATE`) and nothing else; the even
/// ones refer to the even one before them, the odd ones to the one before them, and nothing refers to those. `LATE` is an odd one.
const GROUP: u32 = 60;
const KEPT: u32 = 1;
const LATE: u32 = 31;
fn referring(name: &str) -> Option<std::path::PathBuf> {
    let p = make(name, |out| {
        let of = |i: u32| {
            let k = i % GROUP;
            // the picture that this one copies, and those that are kept for others
            let used = match k {
                0 => return hevc::Picture { refs: vec![], own: true },
                LATE => k - KEPT,
                _ if k % 2 == 0 => 2,
                _ => 1,
            };
            let mut refs = vec![(used, true)];
            if k > KEPT && k < LATE {
                refs.push((k - KEPT, false))
            }
            // the even one that those behind it refer to
            if k % 2 == 1 || k == LATE {
                refs.push((1, false))
            }
            refs.sort_unstable_by_key(|r| (r.0, !r.1));
            refs.dedup_by_key(|r| r.0);
            hevc::Picture { refs, own: k == KEPT }
        };
        let raw = format!("{out}.hevc");
        std::fs::write(&raw, hevc::stream(&(0..4 * GROUP).map(of).collect::<Vec<_>>())).unwrap();
        run("ffmpeg", &["-y", "-v", "error", "-framerate", "30", "-f", "hevc", "-i", &raw, "-c", "copy", "-tag:v", "hvc1", "-f", "mp4", out]);
        std::fs::remove_file(&raw).unwrap()
    })?;
    // (the file is what it should be, as another decoder reads it)
    let o = run("ffmpeg", &["-v", "warning", "-i", p.to_str().unwrap(), "-fps_mode", "passthrough", "-f", "framemd5", "-"]);
    let o = String::from_utf8(o).unwrap();
    let v: Vec<&str> = o.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.rsplit(',').next()).collect();
    assert_eq!(v.len() as u32, 4 * GROUP, "{o}");
    (1..v.len()).for_each(|k| assert!(v[k] != v[k - 1], "{k}"));
    Some(p)
}
/// Pictures behind the one that was looked for refer to one that it does not refer to itself.
#[test]
fn what_is_kept_for_those_behind() {
    let _a = alone();
    home();
    let Some(p) = referring("thin-kept.mp4") else { return };
    let want = played(&p);
    assert_ne!(want[LATE as usize], want[LATE as usize - 2]);
    for g in 0..4i64 {
        let (first, late) = (g * GROUP as i64, g * GROUP as i64 + LATE as i64);
        for at in [late - 5, late - 4, late - 1, late, late + 1] {
            cache::clear();
            let v = open(&p);
            let w = Work::now();
            assert_eq!(luma_hash(&v.get(at).unwrap()), want[at as usize], "{at}");
            let w = Work::now() - w;
            // the even ones, and little else
            assert!(w.decoded as i64 <= (at - first) / 2 + 6, "{at}: {w:?}");
            for i in at + 1..late + 8 {
                v.hint(7, i, 1, 4, 1);
                assert_eq!(luma_hash(&v.get(i).unwrap()), want[i as usize], "{i} after {at}");
            }
            // and that was not found out by a decoder that failed: it goes on leaving out
            v.hint(7, 0, 0, 0, 1);
            cache::clear();
            let (w, far) = (Work::now(), (GROUP * ((g as u32 + 1) % 4) + 50) as i64);
            assert_eq!(luma_hash(&v.get(far).unwrap()), want[far as usize], "{far}");
            let w = Work::now() - w;
            assert!(w.decoded <= 31 + 8, "{far} after {at}: {w:?}");
        }
        cache::clear();
    }
}
/// On the way to a picture that does not need it something was left out, and then something is asked for that does.
#[cfg(debug_assertions)]
#[test]
fn a_gap_that_is_needed_after_all() {
    use std::sync::mpsc;
    let _a = alone();
    home();
    let Some(p) = referring("thin-gap.mp4") else { return };
    let want = played(&p);
    for (prio, g) in [(Priority::Interactive, 1u32), (Priority::Background, 2)] {
        cache::clear();
        let v = open(&p);
        let (late, far) = (g * GROUP + LATE, g * GROUP + 40);
        // the decoder stands still on the way
        let ((here, at), (go, on)) = (mpsc::channel(), mpsc::channel::<()>());
        let (q, on) = (p.clone(), std::sync::Mutex::new(Some(on)));
        let rule = inject::rule(move |f, s| {
            if f == q && s == Some(g * GROUP + 8) {
                if let Some(on) = on.lock().unwrap().take() {
                    here.send(()).unwrap();
                    on.recv_timeout(std::time::Duration::from_secs(60)).unwrap()
                }
            }
            None
        });
        let w = Work::now();
        let (tell, told) = mpsc::channel();
        let ask = |i: u32, prio| {
            let tell = tell.clone();
            v.request(i as i64, prio, Box::new(move |f| tell.send((i, luma_hash(&f.unwrap()))).unwrap()))
        };
        ask(far, Priority::Interactive);
        at.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
        ask(late, prio);
        go.send(()).unwrap();
        for _ in 0..2 {
            let (i, h) = told.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
            assert_eq!(h, want[i as usize], "{i} ({prio:?})");
        }
        drop(rule);
        // and it was not found out by a decoder that failed: it goes on leaving out
        assert!((Work::now() - w).decoded < 60);
        cache::clear();
        let w = Work::now();
        assert_eq!(luma_hash(&v.get(3 * GROUP as i64 + 50).unwrap()), want[3 * GROUP as usize + 50]);
        let w = Work::now() - w;
        assert!(w.decoded <= 31, "{w:?}");
    }
    cache::clear();
}
/// The HEVC files of the benchmarks (media/bench), up to 8K: long.
#[test]
#[ignore = "minutes"]
fn the_files_of_the_benchmarks() {
    let _a = alone();
    home();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/bench");
    let mut v: Vec<_> = std::fs::read_dir(root).unwrap().flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().contains("hevc")).collect();
    v.sort();
    let mut r = Rng(0x1234);
    for p in v {
        let n = open(&p).frame_count() as usize;
        let at: Vec<i64> = (0..3).map(|_| r.below(n) as i64).collect();
        let c = seeks(&p, &at);
        println!("{}: {:?}: {} of {} pictures decoded, {} bytes", p.file_name().unwrap().to_string_lossy(), at, c.decoded, c.way, c.bytes);
    }
}
/// What the first picture of a file takes.
#[test]
#[ignore = "prints"]
fn the_first_picture() {
    let _a = alone();
    home();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/bench");
    let mut v: Vec<_> = std::fs::read_dir(root).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e != "wav")).collect();
    v.sort();
    for p in v.iter().filter(|p| p.is_file()) {
        let w = Work::now();
        let v = open(p);
        v.get(0).unwrap();
        println!("{}: {:?}", p.file_name().unwrap().to_string_lossy(), Work::now() - w);
    }
}
/// A look that the decoder of the group comes to sooner than one of its own waits for it: what both would have decoded is decoded once, and a film that is one
/// group is there after little more than its own pictures.
#[test]
fn looks_wait_for_the_group_that_is_made() {
    let _a = alone();
    home();
    if pn_media::strained() {
        println!("the Mac is hot or saves energy: no group is made, and nothing is tested");
        return;
    }
    let film = |o: &str| {
        let from = "nullsrc=s=128x72:r=25,format=yuv420p,geq=lum='if(gt(bitand(N\\,pow(2\\,floor(X/16)))\\,0)\\,200\\,40)+6*random(1)':cb=128:cr=128,scale=3840:2160:flags=neighbor";
        let x265 = "log-level=error:keyint=250:scenecut=0:pools=4";
        drop(run("ffmpeg", &["-y", "-v", "error", "-f", "lavfi", "-i", from, "-frames:v", "250", "-threads", "4", "-pix_fmt", "yuv420p10le", "-c:v", "libx265", "-preset", "ultrafast", "-crf", "20", "-tag:v", "hvc1", "-x265-params", x265, o]))
    };
    let Some(p) = make("thin-one-group.mp4", film) else { return };
    let gop = open(&p).frame_count();
    let v = open(&p);
    let w = Work::now();
    // three looks, and the group is made; the others are asked for at once, wherever they lie
    for k in [20, 90, 50, 240, 10, 150, 200, 120, 245, 170, 220, 100, 249] {
        assert_eq!(v.get(k).unwrap().index, k);
    }
    let w = Work::now() - w;
    println!("group of {gop}: {w:?}");
    drop(v);
    cache::clear();
    assert!((w.decoded as i64) < 190 * gop / 100, "{w:?} of {gop}");
}
