//! aud-waveform: the peaks of a sound are made in the background, level by level as far as it has come, while whoever opened it goes on; they are made
//! again on demand. Nothing depends on how busy the Mac is: the turns are held (`inject`).
#![cfg(debug_assertions)]
use pn_media::inject::{Turn, hold_sound, standing};
use pn_media::{AudioAsset, forget_sound, open_audio};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
const CH: usize = 2;
fn signal(n: usize) -> Vec<f32> {
    let mut s = 9u32;
    (0..n * CH)
        .map(|i| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((s >> 8) as f32 / (1 << 23) as f32 - 1.0) * (0.1 + 0.8 * ((i / 20_000) as f32 * 0.37).sin().abs())
        })
        .collect()
}
fn file(name: &str, n: usize) -> (Dir, PathBuf, Vec<f32>) {
    let d = std::env::temp_dir().join(format!("pn-waveform-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let d = d.canonicalize().unwrap();
    let f = d.join("a.wav");
    let x = signal(n);
    pn_media::write_wav(&f, 48000, CH as u32, 32, &x).unwrap();
    (Dir(d), f, x)
}
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(120), "{what} did not happen");
        std::thread::sleep(Duration::from_millis(1));
    }
}
/// Every bin of a level against a scan of its samples; bins that end behind `ready` are not made yet.
fn check(a: &Arc<dyn AudioAsset>, x: &[f32], level: u32, ready: i64, what: &str) -> usize {
    let per = 256usize * 4usize.pow(level);
    let n = x.len() / CH;
    let mut made = 0;
    for c in 0..CH {
        let (mut v, mut rms) = (vec![], vec![]);
        a.peaks(level, c as u32, 0, n.div_ceil(per) as i64, &mut v);
        a.rms(level, c as u32, 0, n.div_ceil(per) as i64, &mut rms);
        assert_eq!(v.len(), rms.len());
        for (i, (w, r)) in v.iter().zip(&rms).enumerate() {
            let (from, to) = (i * per, ((i + 1) * per).min(n));
            if to as i64 > ready {
                continue;
            }
            let part = x[from * CH..to * CH].iter().skip(c).step_by(CH);
            let (lo, hi) = part.fold((f32::MAX, f32::MIN), |m, v| (m.0.min(*v), m.1.max(*v)));
            assert_eq!(*w, [lo, hi], "{what}: level {level}, channel {c}, bin {i}");
            let sq: f64 = x[from * CH..to * CH].iter().skip(c).step_by(CH).map(|v| (*v as f64).powi(2)).sum();
            let want = (sq / (to - from) as f64).sqrt();
            assert!((*r as f64 - want).abs() <= want * 1e-6 + 1e-9, "{what}: level {level}, channel {c}, bin {i}: RMS {r}, not {want}");
            made += 1;
        }
    }
    made
}
/// Entries of the cache whose samples have this many frames (other tests keep theirs at the same place).
fn cached(frames: &[i64]) -> Vec<PathBuf> {
    let d = pn_base::cache_dir().join("audio");
    let all: Vec<PathBuf> = std::fs::read_dir(d).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    let mut v = vec![];
    for p in all.iter().filter(|p| p.extension().is_some_and(|e| e == "f32")) {
        let len = std::fs::metadata(p).map_or(0, |m| m.len() as i64);
        if frames.iter().any(|n| n * CH as i64 * 4 == len) {
            v.push(p.clone());
            v.extend(Some(p.with_extension("peaks")).filter(|p| all.contains(p)));
        }
    }
    v
}
/// Opening answers at once, with the shape of the sound and nothing of it; then the peaks come, each when its samples are there, from the beginning;
/// at the end all levels are those of a scan.
#[test]
fn it_is_made_in_the_background() {
    let _one = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let n = 48000 * 40 + 777;
    let (_d, f, x) = file("background", n);
    let held = hold_sound(Turn::Queue);
    let a = open_audio(&f, 0, 48000).unwrap();
    // nobody has begun: the shape is known, the peaks are flat, and it is listed as work
    assert_eq!((a.frames(), a.channels(), a.ready()), (n as i64, 2, 0));
    let mut v = vec![];
    a.peaks(0, 0, 0, 100, &mut v);
    assert_eq!(v, vec![[0.0; 2]; 100]);
    assert!(pn_media::conforming().iter().any(|(p, k)| *p == f && *k == 0.0), "{:?}", pn_media::conforming());
    drop(held);
    // as far as it has come, bin by bin
    let (mut seen, mut last) = (0, 0);
    loop {
        let ready = a.ready();
        assert!(ready >= last, "it goes forward");
        if ready > last {
            for level in [0, 2] {
                check(&a, &x, level, ready, "on the way");
            }
            seen += (ready < n as i64) as usize;
            last = ready;
        }
        if ready == n as i64 {
            break;
        }
    }
    assert!(seen > 0, "it was seen on its way");
    a.wait_ready(n as i64).unwrap();
    for level in 0..a.peak_levels() {
        assert!(check(&a, &x, level, n as i64, "done") > 0);
    }
    assert!(!pn_media::conforming().iter().any(|(p, _)| *p == f), "the work is done");
    // who asks for what is not at hand yet waits for no one: several files go on side by side
    let (_d2, g, y) = file("beside", 48000 * 3);
    let held = hold_sound(Turn::Start);
    let (b, c) = (open_audio(&g, 0, 48000).unwrap(), open_audio(&g, 0, 44100).unwrap());
    until("both have their turn", || standing() >= 2);
    assert_eq!((b.ready(), c.ready()), (0, 0));
    drop(held);
    b.wait_ready(b.frames()).unwrap();
    c.wait_ready(c.frames()).unwrap();
    check(&b, &y, 0, b.frames(), "beside");
}
/// Made again on demand: what was kept is thrown away, also when it is wrong, and is made from the file; who has it open goes on reading what there was;
/// the next time it is at hand at once.
#[test]
fn it_is_made_again_on_demand() {
    let _one = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    // (a length that is nobody else's)
    let n = 48000 * 6 + 1000 + std::process::id() as usize % 40_000;
    let (_d, f, x) = file("again", n);
    let a = open_audio(&f, 0, 48000).unwrap();
    a.wait_ready(n as i64).unwrap();
    let new = || cached(&[n as i64]);
    until("it is kept", || new().len() == 2);
    // the next one that opens it finds it ready
    drop(a);
    let a = open_audio(&f, 0, 48000).unwrap();
    assert_eq!(a.ready(), n as i64);
    // what is kept is wrong (a disk that lied): what is shown is wrong
    drop(a);
    for p in new() {
        let len = std::fs::metadata(&p).unwrap().len() as usize;
        std::fs::write(&p, vec![0u8; len]).unwrap();
    }
    let wrong = open_audio(&f, 0, 48000).unwrap();
    let mut v = vec![];
    wrong.peaks(0, 0, 0, 50, &mut v);
    assert_eq!(v, vec![[0.0; 2]; 50]);
    // again
    let entry = new();
    assert_eq!(forget_sound(&f).unwrap(), 1, "one entry was kept");
    assert!(new().is_empty() && entry.iter().all(|p| !p.exists()), "{entry:?}");
    let held = hold_sound(Turn::Queue);
    let a = open_audio(&f, 0, 48000).unwrap();
    assert!(!Arc::ptr_eq(&a, &wrong) && a.ready() == 0, "it is made anew, in the background");
    drop(held);
    a.wait_ready(n as i64).unwrap();
    for level in 0..a.peak_levels() {
        check(&a, &x, level, n as i64, "again");
    }
    let mut y = vec![0f32; 2000];
    a.read(1000, &mut y);
    assert_eq!(y, x[2000..4000]);
    // the old one still answers, with what it had
    let mut v = vec![];
    wrong.peaks(0, 0, 0, 50, &mut v);
    assert_eq!(v.len(), 50);
    until("it is kept again", || new().len() == 2);
    drop((a, wrong));
    assert_eq!(open_audio(&f, 0, 48000).unwrap().ready(), n as i64, "at hand");
    // what an earlier version kept, peaks alone, is no entry any more: it is made anew, and the entry is whole afterwards
    let peaks = new().into_iter().find(|p| p.extension().is_some_and(|e| e == "peaks")).unwrap();
    let len = std::fs::metadata(&peaks).unwrap().len();
    std::fs::OpenOptions::new().write(true).open(&peaks).unwrap().set_len(len / 3 * 2).unwrap();
    let held = hold_sound(Turn::Queue);
    let a = open_audio(&f, 0, 48000).unwrap();
    assert_eq!(a.ready(), 0, "half an entry is none");
    drop(held);
    a.wait_ready(n as i64).unwrap();
    until("it is whole again", || std::fs::metadata(&peaks).is_ok_and(|m| m.len() == len));
    drop(a);
    let a = open_audio(&f, 0, 48000).unwrap();
    assert_eq!(a.ready(), n as i64);
    for level in 0..a.peak_levels() {
        check(&a, &x, level, n as i64, "from the disk");
    }
    drop(a);
    // every rate that was kept goes; of a file that has none there is nothing to forget
    let b = open_audio(&f, 0, 44100).unwrap();
    b.wait_ready(b.frames()).unwrap();
    let both = [n as i64, b.frames()];
    until("both are kept", || cached(&both).len() == 4);
    drop(b);
    assert_eq!((forget_sound(&f).unwrap(), forget_sound(&f).unwrap()), (2, 0));
    assert!(cached(&both).is_empty());
    assert!(forget_sound(Path::new("/nowhere/a.wav")).is_err());
    // again while it is being made: what comes of the first is heard by those who have it and is not kept; the second is a sound of its own
    let held = hold_sound(Turn::Queue);
    let first = open_audio(&f, 0, 48000).unwrap();
    assert_eq!(forget_sound(&f).unwrap(), 0);
    drop(held);
    first.wait_ready(n as i64).unwrap();
    check(&first, &x, 0, n as i64, "the first");
    assert!(new().is_empty(), "{:?}", new());
    let second = open_audio(&f, 0, 48000).unwrap();
    assert!(!Arc::ptr_eq(&first, &second));
    second.wait_ready(n as i64).unwrap();
    check(&second, &x, 0, n as i64, "the second");
    until("the second is kept", || new().len() == 2);
    // an odd rate that is open is thrown away as well
    let odd = open_audio(&f, 0, 47952).unwrap();
    odd.wait_ready(odd.frames()).unwrap();
    until("it is kept", || cached(&[odd.frames()]).len() == 2);
    assert_eq!(forget_sound(&f).unwrap(), 2);
    assert!(cached(&[odd.frames()]).is_empty());
}
