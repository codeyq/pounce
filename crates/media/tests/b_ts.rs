//! Transport streams whose clock wraps, has holes or jumps: time goes on, sound stays with the pictures, every picture is found (fmt-avchd-ts).
mod common;
use common::*;
use pn_base::*;
use pn_demux::{Container, Kind, Track};
use pn_media::*;
use std::path::{Path, PathBuf};

const W: i64 = 1 << 33;
/// A PES time of five bytes.
fn time(b: &[u8]) -> i64 {
    (b[0] as i64 >> 1 & 7) << 30 | (b[1] as i64) << 22 | (b[2] as i64 >> 1) << 15 | (b[3] as i64) << 7 | b[4] as i64 >> 1
}
fn put(b: &mut [u8], t: i64) {
    let t = t.rem_euclid(W);
    b[0] = b[0] & 0xf1 | (t >> 29 & 14) as u8;
    b[1] = (t >> 22) as u8;
    b[2] = (t >> 14 & 254) as u8 | 1;
    b[3] = (t >> 7) as u8;
    b[4] = (t << 1 & 254) as u8 | 1;
}
/// Every PES header of 188 byte packets: (is picture, pts, dts) to new ones; None: the whole PES becomes empty packets.
fn rewrite(b: &[u8], f: impl Fn(bool, i64, i64) -> Option<(i64, i64)>) -> Vec<u8> {
    let mut o = b.to_vec();
    let mut gone = std::collections::HashSet::new();
    for p in o.chunks_exact_mut(188) {
        let pid = (p[1] as u16 & 31) << 8 | p[2] as u16;
        let at = if p[3] & 0x20 != 0 { 5 + p[4] as usize } else { 4 };
        if p[1] & 0x40 != 0 && p[3] & 0x10 != 0 && p.get(at..at + 3) == Some(&[0, 0, 1]) {
            let flags = p[at + 7] >> 6;
            assert!(flags >= 2, "every PES has a time");
            let pts = time(&p[at + 9..]);
            let dts = if flags == 3 { time(&p[at + 14..]) } else { pts };
            match f(p[at + 3] & 0xf0 == 0xe0, pts, dts) {
                Some((x, y)) => {
                    gone.remove(&pid);
                    put(&mut p[at + 9..], x);
                    if flags == 3 {
                        put(&mut p[at + 14..], y);
                    }
                }
                None => drop(gone.insert(pid)),
            }
        }
        if gone.contains(&pid) {
            // a null packet
            (p[1], p[2], p[3]) = (0x1f, 0xff, 0x10);
        }
    }
    o
}
fn film(name: &str, sound: &[&str]) -> Option<PathBuf> {
    make(name, |o| {
        let a = ["-v", "error", "-y", "-f", "lavfi", "-i"];
        let pic = source(640, 360, "25", 125);
        let b = ["-f", "lavfi", "-i", "aevalsrc=exprs=0.2*sin(2000*t)|0.2*sin(3000*t):s=48000:d=5", "-c:v", "libx264", "-preset", "veryfast", "-qp", "12", "-pix_fmt", "yuv420p", "-bf", "2", "-g", "25", "-x264-params", "scenecut=0:open-gop=0", "-threads", "4"];
        run("ffmpeg", &[&a[..], &[&pic], &b, sound, &["-f", "mpegts", "-muxdelay", "0.2", o]].concat());
    })
}
fn parts(c: &Container) -> (&Track, &Track) {
    (c.nth(Kind::Video, 0).unwrap(), c.nth(Kind::Audio, 0).unwrap())
}
/// Seconds of the media clock: when a packet of sound begins.
fn when(t: &Track, i: usize) -> f64 {
    t.start.secs() + t.samples[i].pts as f64 / t.timescale as f64
}
fn pictures(f: &Path, at: impl Fn(i64) -> f64) {
    let s = open_video(f, 0, OpenOptions::default()).unwrap();
    assert_eq!(s.frame_count(), 125, "{}", f.display());
    // in no order at all
    for k in 0..125i64 {
        let n = k * 47 % 125;
        assert_eq!(number(&s.get(n).unwrap()), Some(n), "{}: picture {n}", f.display());
        let t = at(n);
        assert_eq!(s.frame_at(Time::from_secs(t + 0.001)), n, "{}: at {t}", f.display());
    }
}
#[test]
fn the_clock_wraps_has_holes_and_jumps() {
    home();
    let out = dir().join("out").join(format!("{}-ts", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    for (name, args) in [("b_aac.ts", &["-c:a", "aac", "-b:a", "128k"][..]), ("b_ac3.ts", &["-c:a", "ac3", "-b:a", "192k"])] {
        let Some(src) = film(name, args) else { return };
        let b = std::fs::read(&src).unwrap();
        let c = pn_demux::open(&src).unwrap();
        let (v, a) = parts(&c);
        assert_eq!(v.samples.len(), 125);
        pictures(&src, |n| n as f64 / 25.0);
        // the first times of the file, and those of the key frame at two seconds
        let seen = std::cell::RefCell::new((i64::MAX, i64::MAX));
        rewrite(&b, |pic, p, d| {
            let mut s = seen.borrow_mut();
            if pic && d < s.1 {
                *s = (p, d);
            }
            Some((p, d))
        });
        let (p0, d0) = *seen.borrow();
        let (p2, d2) = (p0 + 180_000, d0 + 180_000);
        let after = |pic: bool, p: i64, d: i64| if pic { d >= d2 } else { p >= p2 };
        let write = |what: &str, f: &dyn Fn(bool, i64, i64) -> Option<(i64, i64)>| {
            let to = out.join(format!("{what}-{name}"));
            std::fs::write(&to, rewrite(&b, f)).unwrap();
            to
        };
        // 2^33 falls into the film
        let wrap = write("wrap", &|_, p, d| Some((p + W - 270_000 - p0, d + W - 270_000 - p0)));
        // the clock is set on, or back, at a cut: nothing is missing
        let jumps = [("hour", 324_000_000i64), ("back", -324_000_000 + W), ("half", -45_000), ("frame", -3600 * 3), ("minute", 5_400_000)];
        let mut same = vec![wrap];
        for (what, by) in jumps {
            same.push(write(what, &move |pic, p, d| Some(if after(pic, p, d) { (p + by, d + by) } else { (p, d) })));
        }
        // two of them
        let p4 = p0 + 360_000;
        let d4 = d0 + 360_000;
        same.push(write("twice", &move |pic, p, d| {
            let by = if if pic { d >= d4 } else { p >= p4 } { 90_000 } else if after(pic, p, d) { 9_000_000 } else { 0 };
            Some((p + by, d + by))
        }));
        for f in &same {
            let what = f.file_name().unwrap().to_string_lossy().into_owned();
            let x = pn_demux::open(f).unwrap();
            let (vx, ax) = parts(&x);
            for (i, (s, t)) in v.samples.iter().zip(vx.samples.iter()).enumerate() {
                assert_eq!((s.pts, s.dts, s.size, s.sync), (t.pts, t.dts, t.size, t.sync), "{what}: picture {i}");
            }
            assert_eq!((vx.samples.len(), ax.samples.len()), (125, a.samples.len()), "{what}");
            for i in 0..a.samples.len() {
                assert!((when(ax, i) - when(a, i)).abs() < 0.0005, "{what}: sound {i} at {} instead of {}", when(ax, i), when(a, i));
            }
            assert!((x.duration - c.duration).secs().abs() < 0.001, "{what}");
            pictures(f, |n| n as f64 / 25.0);
        }
        // a hole of four seconds is one, for both
        let hole = write("hole", &move |pic, p, d| Some(if after(pic, p, d) { (p + 360_000, d + 360_000) } else { (p, d) }));
        let x = pn_demux::open(&hole).unwrap();
        let (vx, ax) = parts(&x);
        assert!(vx.samples.windows(2).all(|w| w[0].dts < w[1].dts) && ax.samples.windows(2).all(|w| w[0].pts + w[0].dur as i64 <= w[1].pts), "time goes on");
        for i in 0..a.samples.len() {
            let by = if when(a, i) > 1.999 { 4.0 } else { 0.0 };
            assert!((when(ax, i) - when(a, i) - by).abs() < 0.0015, "hole: sound {i} at {} instead of {}", when(ax, i), when(a, i) + by);
        }
        pictures(&hole, |n| n as f64 / 25.0 + if n >= 50 { 4.0 } else { 0.0 });
        let s = open_video(&hole, 0, OpenOptions::default()).unwrap();
        assert_eq!((s.frame_at(Time::from_secs(1.99)), s.frame_at(Time::from_secs(4.0)), s.frame_at(Time::from_secs(6.01))), (49, 49, 50), "the last picture stands");
        // after a cut the sound begins later than the pictures, or goes on a little from before: it lies to them as it did
        for (what, from, to) in [("late", 0i64, 27_000i64), ("early", -27_000, 0)] {
            let f = write(what, &move |pic, p, d| {
                if !pic && (p2 + from..p2 + to).contains(&p) {
                    return None;
                }
                Some(if after(pic, p, d) { (p + 324_000_000, d + 324_000_000) } else { (p, d) })
            });
            let x = pn_demux::open(&f).unwrap();
            let (_, ax) = parts(&x);
            let gone = a.samples.len() - ax.samples.len();
            assert!((8..16).contains(&gone), "{what}: {gone} packets");
            let last = a.samples.len() - 1;
            for k in 0..60 {
                let (g, w) = (when(ax, ax.samples.len() - 1 - k), when(a, last - k));
                assert!((g - w).abs() < 0.0015, "{what}: sound at {g} instead of {w}");
            }
            assert!(ax.samples.windows(2).all(|w| w[0].pts + w[0].dur as i64 <= w[1].pts), "{what}");
            pictures(&f, |n| n as f64 / 25.0);
        }
        // sound that goes on for longer than the pictures before the cut is cut off there, not laid over what follows
        let over = write("over", &move |pic, p, d| {
            let x = if pic { d >= d2 } else { p >= p2 + 18_000 };
            Some(if x { (p + 324_000_000, d + 324_000_000) } else { (p, d) })
        });
        let x = pn_demux::open(&over).unwrap();
        let ax = parts(&x).1;
        assert!(ax.samples.windows(2).all(|w| w[0].pts + w[0].dur as i64 <= w[1].pts), "over");
        // the clock of the sound alone jumps, by more than a hole can be: it goes on
        for by in [9_000_000i64, -90_000 * 30 + W] {
            let f = write("alone", &move |pic, p, d| Some(if !pic && p >= p2 { (p + by, d + by) } else { (p, d) }));
            let x = pn_demux::open(&f).unwrap();
            let ax = parts(&x).1;
            assert_eq!(ax.samples.len(), a.samples.len(), "alone by {by}");
            assert!((0..a.samples.len()).all(|i| (when(ax, i) - when(a, i)).abs() < 0.0015), "alone by {by}");
        }
        // and where the sound behind the cut begins while that before it still goes on, time does not go back either
        let twice = write("overlap", &move |pic, p, d| {
            let x = if pic { d >= d2 } else { p >= p2 + 18_000 };
            Some(if x { (p + 324_000_000 - if pic { 0 } else { 18_000 }, d + 324_000_000 - if pic { 0 } else { 18_000 }) } else { (p, d) })
        });
        let x = pn_demux::open(&twice).unwrap();
        let ax = parts(&x).1;
        assert!(ax.samples.windows(2).all(|w| w[0].pts + w[0].dur as i64 <= w[1].pts), "overlap");
        assert!((4..16).contains(&(a.samples.len() - ax.samples.len())), "{} packets lie over others", a.samples.len() - ax.samples.len());
    }
    std::fs::remove_dir_all(&out).unwrap();
}
