//! Media that fails while it is used: what cannot be read is an error and leaves no trace, what cannot be decoded is marked, needs are answered.
mod common;
use common::*;
use pn_media::*;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
use std::time::{Duration, Instant, SystemTime};

/// The tests clear the cache and release the folder they share.
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}
fn movie(name: &str, gop: &str) -> Option<PathBuf> {
    make(name, |o| {
        let src = source(640, 360, "25", 250);
        run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                &src,
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-g",
                gop,
                "-bf",
                "2",
                "-x264-params",
                "scenecut=0",
                "-movflags",
                "faststart",
                o,
            ],
        );
    })
}
fn long() -> Option<PathBuf> {
    movie("fault_long.mp4", "125")
}
fn private(p: &Path, name: &str) -> PathBuf {
    home();
    let d = dir().join("out");
    std::fs::create_dir_all(&d).unwrap();
    let q = d.join(format!("{}-{name}", std::process::id()));
    std::fs::copy(p, &q).unwrap();
    q
}
fn open(p: &Path) -> Arc<dyn VideoSource> {
    open_video(p, 0, OpenOptions::default()).unwrap_or_else(|e| panic!("{e:#}"))
}
fn fault<T>(r: pn_base::Result<T>) -> Option<Fault> {
    MediaError::of(&r.err().expect("an error"))
}
/// A file whose data goes away and comes back, as with a disk that is pulled and connected again.
struct Flaky {
    p: PathBuf,
    data: Vec<u8>,
    mtime: SystemTime,
}
impl Flaky {
    fn new(p: PathBuf) -> Flaky {
        Flaky { data: std::fs::read(&p).unwrap(), mtime: std::fs::metadata(&p).unwrap().modified().unwrap(), p }
    }
    fn cut(&self, at: usize) {
        std::fs::File::options().write(true).open(&self.p).unwrap().set_len(at as u64).unwrap()
    }
    fn back(&self) {
        let h = std::fs::File::options().write(true).open(&self.p).unwrap();
        h.write_all_at(&self.data, 0).unwrap();
        h.set_modified(self.mtime).unwrap()
    }
}
impl Drop for Flaky {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.p);
    }
}
fn until(what: &str, secs: u64, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(secs), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5))
    }
}
/// Descriptors of this process that are open on a file.
fn handles(p: &Path) -> usize {
    let want = p.canonicalize().unwrap();
    (0..4096)
        .filter(|fd| {
            let mut b = [0u8; 1024];
            // SAFETY: F_GETPATH writes at most MAXPATHLEN bytes into the buffer.
            let r = unsafe { libc::fcntl(*fd, libc::F_GETPATH, b.as_mut_ptr()) };
            r == 0 && std::ffi::CStr::from_bytes_until_nul(&b).is_ok_and(|c| c.to_bytes() == want.as_os_str().as_encoded_bytes())
        })
        .count()
}
/// B-2: a disk that fails gives errors, not old pictures; nothing of it stays in the cache; the picture is right when the disk is back.
#[test]
fn unreadable_pictures_are_errors() {
    let _alone = alone();
    let Some(p) = long() else { return };
    let f = Flaky::new(private(&p, "pulled.mp4"));
    let s = open(&f.p);
    assert_eq!(number(&s.get(10).unwrap()), Some(10));
    f.cut(f.data.len() * 2 / 5);
    // the GOP that contains the cut, one after it, and both again while the failure is fresh
    for i in [124i64, 200, 200, 249] {
        assert_eq!(fault(s.get(i)), Some(Fault::Unreadable), "frame {i}");
        assert!(s.try_get(i).is_none());
    }
    assert!(s.damage().iter().any(|d| d.fault == Fault::Unreadable));
    // a window over the gap neither invents pictures nor spins
    s.hint(3, 190, 1, 20, 1);
    std::thread::sleep(Duration::from_millis(300));
    assert!((190..210).all(|i| s.try_get(i).is_none()));
    s.hint(3, 0, 0, 0, 1);
    // what was read before is still right
    assert_eq!(number(&s.get(10).unwrap()), Some(10));
    f.back();
    until("the disk is back", 5, || s.get(200).is_ok());
    for i in [124i64, 200, 249, 60] {
        let g = s.get(i).unwrap();
        assert!(!g.concealed && number(&g) == Some(i), "frame {i}: {:?}", number(&g));
    }
    drop(s);
    assert_eq!(number(&open(&f.p).get(200).unwrap()), Some(200));
}
/// Bit errors: a picture is right or says that it is not; the places are listed and nothing invented survives the source.
#[test]
fn undecodable_pictures_are_marked() {
    let _alone = alone();
    let Some(p) = movie("fault_gop25.mp4", "25") else { return };
    let q = private(&p, "bits.mp4");
    let mut d = std::fs::read(&q).unwrap();
    let mdat = d.windows(4).position(|w| w == b"mdat").unwrap();
    // wipe out the middle of the data: several pictures of one or two GOPs
    let (a, n) = (mdat + (d.len() - mdat) / 2, 6000);
    d[a..a + n].iter_mut().enumerate().for_each(|(k, b)| *b = (k * 73 % 251) as u8);
    std::fs::write(&q, &d).unwrap();
    let s = open(&q);
    let mut marked = vec![];
    for i in (0..s.frame_count()).chain((0..s.frame_count()).rev()) {
        let f = s.get(i).unwrap_or_else(|e| panic!("frame {i}: {e:#}"));
        assert_eq!(f.index, i);
        if f.concealed {
            marked.push(i)
        } else {
            assert_eq!(number(&f), Some(i), "a wrong picture without a mark");
        }
    }
    marked.sort_unstable();
    marked.dedup();
    let list = s.damage();
    eprintln!("{} marked, damage {list:?}", marked.len());
    assert!(!marked.is_empty() && marked.len() < 80);
    assert!(list.iter().all(|d| d.fault == Fault::Damaged));
    assert!(marked.iter().all(|i| list.iter().any(|d| (d.from..d.to).contains(i))), "{marked:?} not in {list:?}");
    drop(s);
    // a source opened again starts from the file, not from what was shown instead
    let s = open(&q);
    assert!(s.try_get(marked[0]).is_none());
    std::fs::remove_file(&q).unwrap();
}
/// What stands in for a picture that is lost is a neighbour, also when the viewer comes to it from somewhere else.
#[test]
fn a_neighbour_stands_in() {
    let _alone = alone();
    let Some(p) = long() else { return };
    let q = private(&p, "far.mp4");
    let mut d = std::fs::read(&q).unwrap();
    let (first, lost) = {
        let c = pn_demux::open(&q).unwrap();
        let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
        for s in &t.samples[44..66] {
            d[s.offset as usize..][..s.size as usize].iter_mut().enumerate().for_each(|(k, b)| *b = (k * 73 % 251) as u8);
        }
        // presentation order
        let mut pts: Vec<i64> = t.samples.iter().map(|s| s.pts).collect();
        pts.sort_unstable();
        let frame = |k: usize| pts.binary_search(&t.samples[k].pts).unwrap() as i64;
        ((0..44).map(frame).max().unwrap(), frame(62))
    };
    std::fs::write(&q, &d).unwrap();
    for from in [0i64, 240] {
        pn_media::cache::clear();
        let s = open(&q);
        assert_eq!(number(&s.get(from).unwrap()), Some(from));
        let f = s.get(lost).unwrap();
        let n = number(&f);
        assert!(
            f.concealed && n.is_some_and(|n| (first - 8..=first).contains(&n)),
            "frame {lost} shows {n:?}, the last sound one is {first}"
        );
        drop(s);
    }
    std::fs::remove_file(&q).unwrap();
}
/// B-8: needs are never dropped, however many there are and whatever else is asked for.
#[test]
fn needs_are_never_dropped() {
    let _alone = alone();
    let Some(p) = long() else { return };
    let q = private(&p, "needs.mp4");
    let s = open(&q);
    let stop = Arc::new(AtomicBool::new(false));
    let flood = {
        let (s, stop) = (s.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut r = Rng(5);
            while !stop.load(Relaxed) {
                s.request(r.below(250) as i64, Priority::Interactive, Box::new(|_| {}));
                std::thread::sleep(Duration::from_millis(1))
            }
        })
    };
    for prio in [Priority::Interactive, Priority::Background] {
        cache::clear();
        let list: Vec<(Arc<dyn VideoSource>, i64)> = (0..60).map(|k| (s.clone(), (k * 37) % 250)).collect();
        let r = need(&list, &Ask { prio, ..Ask::default() });
        for (k, r) in r.iter().enumerate() {
            assert_eq!(r.as_ref().unwrap_or_else(|e| panic!("{prio:?}: {e:#}")).index, list[k].1);
        }
    }
    stop.store(true, Relaxed);
    flood.join().unwrap();
    // a source that nobody else holds stays open until its frames are there (B-9)
    cache::clear();
    let list = vec![(s, 240i64)];
    let r = need(&list, &Ask::default());
    assert_eq!(r[0].as_ref().unwrap().index, 240);
    std::fs::remove_file(&q).unwrap();
}
/// B-22: what a person waits for goes before a render; a render goes on while somebody plays the same file.
#[test]
fn people_first_renders_too() {
    let _alone = alone();
    let Some(p) = long() else { return };
    let q = private(&p, "prio.mp4");
    let s = open(&q);
    s.get(0).unwrap();
    cache::clear();
    let done = Arc::new(AtomicUsize::new(0));
    let render = {
        let (s, done) = (s.clone(), done.clone());
        std::thread::spawn(move || {
            std::thread::scope(|t| {
                for k in 0..40 {
                    let (s, done) = (&s, &done);
                    t.spawn(move || {
                        need(&[(s.clone(), 249 - k * 6)], &Ask { prio: Priority::Background, ..Ask::default() }).pop().unwrap().unwrap();
                        done.fetch_add(1, SeqCst)
                    });
                }
            })
        })
    };
    std::thread::sleep(Duration::from_millis(10));
    assert_eq!(s.get(3).unwrap().index, 3);
    let before = done.load(SeqCst);
    render.join().unwrap();
    eprintln!("{before} of 40 background frames before the interactive one");
    assert!(before < 35);
    // playback all the time: the render still gets its frames
    cache::clear();
    let playing = Arc::new(AtomicBool::new(true));
    let player = {
        let (s, playing) = (s.clone(), playing.clone());
        std::thread::spawn(move || {
            let mut i = 0;
            while playing.load(Relaxed) {
                s.hint(1, i % 120, 1, 24, 1);
                let _ = s.get(i % 120);
                i += 1;
                if i % 120 == 0 {
                    cache::clear()
                }
            }
        })
    };
    let t = Instant::now();
    for i in [249i64, 130, 200, 180, 240] {
        assert_eq!(need(&[(s.clone(), i)], &Ask { prio: Priority::Background, ..Ask::default() }).pop().unwrap().unwrap().index, i);
    }
    eprintln!("five frames for a render during playback: {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    playing.store(false, Relaxed);
    player.join().unwrap();
    std::fs::remove_file(&q).unwrap();
}
/// Handles do not keep a card from being ejected: none while nothing is read, none after `release`.
#[test]
fn files_are_let_go() {
    let _alone = alone();
    let Some(p) = long() else { return };
    for name in ["eject.mp4", "eject.ts"] {
        let q = private(&p, name);
        if name.ends_with("ts") {
            run("ffmpeg", &["-v", "error", "-y", "-i", p.to_str().unwrap(), "-c", "copy", "-f", "mpegts", q.to_str().unwrap()]);
        }
        let s = open(&q);
        assert_eq!(handles(&q), 0, "{name}: open");
        s.get(30).unwrap();
        until("idle", 8, || handles(&q) == 0);
        // and comes back by itself
        s.get(200).unwrap();
        thumbnail(&q, 0, pn_base::Time::from_secs(1.), 100, 100, false).unwrap();
        until("nothing in the decoder", 5, || release(q.parent().unwrap()).iter().all(|x| *x != q));
        assert_eq!(handles(&q), 0, "{name}: released");
        cache::clear();
        assert_eq!(number(&s.get(77).unwrap()), Some(77));
        release(&q);
        // another file in its place is not the one that was opened
        std::fs::copy(movie("fault_gop25.mp4", "25").unwrap(), &q).unwrap();
        cache::clear();
        assert_eq!(fault(s.get(100)), Some(Fault::Unreadable), "{name}");
        std::fs::remove_file(&q).unwrap();
    }
    // sound: the file is not held once it is conformed
    let a = make("fault_tone.m4a", |o| {
        run("ffmpeg", &["-v", "error", "-y", "-f", "lavfi", "-i", "sine=1000:d=60:r=48000", "-c:a", "aac", "-movflags", "faststart", o]);
    })
    .unwrap();
    let q = private(&a, "eject.m4a");
    let s = open_audio(&q, 0, 48000).unwrap();
    s.wait_ready(s.frames()).unwrap();
    until("sound conformed", 5, || handles(&q) == 0);
    std::fs::remove_file(&q).unwrap();
}
fn rms(a: &dyn AudioAsset, at: f64) -> f32 {
    let n = 4800 * a.channels() as usize;
    let mut x = vec![0f32; n];
    a.read((at * a.sample_rate() as f64) as i64, &mut x);
    (x.iter().map(|v| v * v).sum::<f32>() / n as f32).sqrt()
}
/// B-3: a disk that fails while sound is conformed: an error, no cache entry, right when it is tried again.
#[test]
fn unreadable_sound_is_an_error() {
    let _alone = alone();
    for (name, args) in [
        ("flaky_aac.m4a", &["-c:a", "aac", "-movflags", "faststart"][..]),
        ("flaky_pcm.mov", &["-c:a", "pcm_s16le", "-movflags", "faststart"]),
        ("flaky_mp3.mp3", &["-c:a", "libmp3lame"]),
        ("flaky_wav.wav", &["-c:a", "pcm_s16le"]),
    ] {
        let Some(p) = make(name, |o| {
            let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", "sine=1000:d=240:r=44100"];
            a.extend_from_slice(args);
            a.push(o);
            run("ffmpeg", &a);
        }) else {
            return;
        };
        let f = Flaky::new(private(&p, name));
        let a = open_audio(&f.p, 0, 48000).unwrap();
        f.cut(8192);
        assert_eq!(fault(a.wait_ready(a.frames())), Some(Fault::Unreadable), "{name}");
        assert!(a.damage().is_empty());
        f.back();
        // it is tried again by itself; whoever waits later gets it at once
        until("another try", 10, || a.wait_ready(a.frames()).is_ok());
        let b = open_audio(&f.p, 0, 48000).unwrap();
        for t in [1.0, 100.0, 235.0] {
            assert!(rms(&*b, t) > 0.05, "{name}: silent at {t}");
        }
        assert!(b.damage().is_empty(), "{name}");
        drop((a, b));
        // and so does the next session
        let c = open_audio(&f.p, 0, 48000).unwrap();
        assert_eq!(c.ready(), c.frames(), "{name}: not kept");
        assert!(rms(&*c, 100.0) > 0.05);
    }
}
/// Packets that make no sense are silent, and the places are known, also in the next session.
#[test]
fn undecodable_sound_is_listed() {
    let _alone = alone();
    let Some(p) = make("fault_noise.m4a", |o| {
        run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=d=60:c=pink:r=48000:a=0.5",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
                "-movflags",
                "faststart",
                o,
            ],
        );
    }) else {
        return;
    };
    let q = private(&p, "packets.m4a");
    let mut d = std::fs::read(&q).unwrap();
    let mdat = d.windows(4).position(|w| w == b"mdat").unwrap();
    let a = mdat + (d.len() - mdat) / 2;
    d[a..a + 4000].iter_mut().enumerate().for_each(|(k, b)| *b = if k % 3 == 0 { 0xff } else { (k * 91 % 253) as u8 });
    std::fs::write(&q, &d).unwrap();
    let list = |a: &Arc<dyn AudioAsset>| {
        a.wait_ready(a.frames()).unwrap();
        a.damage()
    };
    let x = open_audio(&q, 0, 48000).unwrap();
    let first = list(&x);
    eprintln!("{first:?}");
    assert!(!first.is_empty() && first.iter().all(|d| d.fault == Fault::Damaged && d.from > 24 * 48000 && d.to < 36 * 48000), "{first:?}");
    drop(x);
    let y = open_audio(&q, 0, 48000).unwrap();
    assert_eq!((y.ready(), list(&y)), (y.frames(), first));
    std::fs::remove_file(&q).unwrap();
}
/// Members of an image sequence that are missing or damaged: a neighbour with a mark. One that cannot be read is an error.
#[test]
fn gaps_of_sequences_are_marked() {
    let _alone = alone();
    home();
    let d = dir().join("out").join(format!("{}-gaps", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    for n in [1, 2, 3, 5, 6] {
        let i = Image { w: 64, h: 32, px: vec![[n as f32 / 8., 0.5, 0.5, 1.]; 64 * 32], color_space: "srgb".into() };
        save_image(&d.join(format!("f{n:03}.png")), &i, ImageFormat::Png8, 1.0).unwrap();
    }
    std::fs::write(d.join("f006.png"), b"nothing").unwrap();
    let locked = d.join("f002.png");
    std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o000)).unwrap();
    assert_eq!(fault(open(&d.join("f%03d.png")).get(1)), Some(Fault::Forbidden));
    std::fs::set_permissions(&locked, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    let s = open(&d.join("f%03d.png"));
    let marks: Vec<Option<bool>> = (0..6).map(|i| s.get(i).ok().map(|f| f.concealed)).collect();
    assert_eq!(marks, [Some(false), Some(false), Some(false), Some(true), Some(false), Some(true)]);
    assert_eq!(s.damage().iter().map(|d| (d.from, d.fault)).collect::<Vec<_>>(), [(3, Fault::Unreadable), (5, Fault::Damaged)]);
    std::fs::remove_dir_all(&d).unwrap();
}
/// Float files may hold what is no number: silence there, and nothing else is touched.
#[test]
fn samples_that_are_no_numbers() {
    let _alone = alone();
    home();
    let d = dir().join("out");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join(format!("nan-{}.wav", std::process::id()));
    let mut x: Vec<f32> = (0..44100 * 4).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
    let plain = x.clone();
    for i in [44100, 44101, 100_000] {
        x[i] = f32::NAN;
    }
    x[60_000] = f32::INFINITY;
    x[60_001] = 1e38;
    let wav = |x: &[f32]| {
        let n = x.len() as u32 * 4;
        let mut v = [&b"RIFF"[..], &(n + 36).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes()].concat();
        v.extend([3u16, 1].iter().flat_map(|v| v.to_le_bytes()));
        v.extend([44100u32, 44100 * 4].iter().flat_map(|v| v.to_le_bytes()));
        v.extend([4u16, 32].iter().flat_map(|v| v.to_le_bytes()));
        v.extend([&b"data"[..], &n.to_le_bytes()].concat());
        v.extend(x.iter().flat_map(|v| v.to_le_bytes()));
        v
    };
    for (rate, scale) in [(44100u32, 1.0), (48000, 48000.0 / 44100.0)] {
        std::fs::write(&f, wav(&x)).unwrap();
        let a = open_audio(&f, 0, rate).unwrap();
        a.wait_ready(a.frames()).unwrap();
        let mut y = vec![0f32; a.frames() as usize];
        a.read(0, &mut y);
        std::fs::write(&f, wav(&plain)).unwrap();
        let b = open_audio(&f, 0, rate).unwrap();
        b.wait_ready(b.frames()).unwrap();
        let mut z = vec![0f32; b.frames() as usize];
        b.read(0, &mut z);
        assert!(y.iter().all(|v| v.abs() < 2.0), "{rate}");
        // a few milliseconds around each of them at most
        let bad: Vec<f64> =
            y.iter().zip(&z).enumerate().filter(|(_, (a, b))| (*a - *b).abs() > 1e-4).map(|(i, _)| i as f64 / scale).collect();
        assert!(
            !bad.is_empty() && bad.iter().all(|i| [44100., 60_000., 100_000.].iter().any(|k| (i - k).abs() < 400.)),
            "{rate}: {} {:?}",
            bad.len(),
            bad.first()
        );
        let at: Vec<(i64, i64)> =
            a.damage().iter().map(|d| ((d.from as f64 / scale).round() as i64, (d.to as f64 / scale).round() as i64)).collect();
        assert!(
            at.len() == 3
                && at
                    .iter()
                    .zip([(44100, 44102), (60_000, 60_002), (100_000, 100_001)])
                    .all(|(a, b)| (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1),
            "{rate}: {at:?}"
        );
        assert!(b.damage().is_empty());
        let mut v = vec![];
        a.peaks(0, 0, 0, 100, &mut v);
        assert!(v.iter().all(|p| p[0].abs() <= 1.0 && p[1].abs() <= 1.0));
    }
    std::fs::remove_file(f).unwrap();
}
