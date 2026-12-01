//! Decode performance report: `cargo run -p pn-media --release --example bench_decode -- [--check] [--cold] <files>`
//! `--check` fails when a UHD file misses the budget of its codec; `--cold` skips the warm-up that the application does at launch.
use pn_base::Time;
use pn_media::*;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}
fn pct(v: &mut [f64], q: f64) -> f64 {
    if v.is_empty() {
        return 0.;
    }
    v.sort_by(f64::total_cmp);
    v[((q * v.len() as f64) as usize).min(v.len() - 1)]
}
/// xorshift, so that runs are repeatable.
struct Rng(u64);
impl Rng {
    fn next(&mut self, n: i64) -> i64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as i64
    }
}
fn sequential(s: &Arc<dyn VideoSource>, hint: bool, secs: f64) -> f64 {
    cache::clear();
    let n = s.frame_count();
    let t = Instant::now();
    let mut k = 0i64;
    while k < n || t.elapsed().as_secs_f64() < secs {
        let i = k % n;
        if i == 0 && k > 0 {
            cache::clear()
        }
        if hint {
            s.hint(1, i, 1, 24, 1)
        }
        s.get(i).unwrap();
        k += 1;
        if t.elapsed().as_secs_f64() > secs * 4. {
            break;
        }
    }
    let r = k as f64 / t.elapsed().as_secs_f64();
    s.hint(1, 0, 0, 0, 1);
    r
}
fn reverse(s: &Arc<dyn VideoSource>) -> f64 {
    cache::clear();
    let n = s.frame_count();
    let t = Instant::now();
    for i in (0..n).rev() {
        s.hint(2, i, -1, 24, 1);
        s.get(i).unwrap();
    }
    let r = n as f64 / t.elapsed().as_secs_f64();
    s.hint(2, 0, 0, 0, 1);
    r
}
fn seeks(s: &Arc<dyn VideoSource>, count: usize) -> (f64, f64) {
    let n = s.frame_count();
    let mut r = Rng(0x9e3779b97f4a7c15);
    let mut v: Vec<f64> = (0..count)
        .map(|_| {
            cache::clear();
            let i = r.next(n);
            let t = Instant::now();
            s.get(i).unwrap();
            ms(t)
        })
        .collect();
    (pct(&mut v, 0.5), pct(&mut v, 0.95))
}
/// Median of key-frame thumbnails at random places.
fn thumbnails(p: &Path, secs: f64) -> f64 {
    let mut r = Rng(77);
    let _ = thumbnail(p, 0, Time::ZERO, 320, 180, false);
    let mut v: Vec<f64> = (0..40)
        .map(|_| {
            cache::clear();
            let t = Instant::now();
            thumbnail(p, 0, Time::from_secs(secs * r.next(1000) as f64 / 1000.), 320, 180, false).unwrap();
            ms(t)
        })
        .collect();
    pct(&mut v, 0.5)
}
/// Frames of two files played at 60 fps that were not ready in time.
fn two_streams(files: [&str; 2]) -> i64 {
    cache::clear();
    std::thread::scope(|sc| {
        let th: Vec<_> = files
            .into_iter()
            .enumerate()
            .map(|(k, f)| {
                sc.spawn(move || {
                    let s = open_video(Path::new(f), 0, OpenOptions::default()).unwrap();
                    let n = s.frame_count();
                    let (t, mut late) = (Instant::now(), 0);
                    for j in 0..600i64 {
                        let i = j % n;
                        s.hint(10 + k as u64, i, 1, 24, 1);
                        let due = j as f64 / 60.0 + 0.1;
                        while t.elapsed().as_secs_f64() < due {
                            std::thread::sleep(Duration::from_micros(500))
                        }
                        if s.try_get(i).is_none() {
                            late += 1;
                            let _ = s.get(i);
                        }
                    }
                    late
                })
            })
            .collect();
        th.into_iter().map(|t| t.join().unwrap()).sum()
    })
}
/// (sequential fps, seek p95 ms) required of UHD files on the reference Mac.
fn budget(s: &dyn VideoSource) -> Option<(f64, f64)> {
    let i = s.info();
    match (i.codec.as_str(), i.bit_depth, i.chroma, i.intra_only) {
        _ if !(3840..4200).contains(&i.coded_w) => None,
        ("hevc", 10, 420, false) => Some((200., 60.)),
        ("hevc", 10, 422, _) => Some((120., 120.)),
        ("h264", 10, 422, true) => Some((60., 60.)),
        ("prores_422_hq", ..) => Some((240., 20.)),
        _ => None,
    }
}
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let files: Vec<&str> = args.iter().filter(|a| !a.starts_with("--")).map(String::as_str).collect();
    if files.is_empty() {
        eprintln!("usage: bench_decode [--check] [--cold] <files>");
        std::process::exit(2)
    }
    let _ = pn_gpu::gpu().name();
    if !flag("--cold") {
        warm_up();
        std::thread::sleep(Duration::from_millis(800));
    }
    println!(
        "{:<30} {:>4} {:>6} {:>8} {:>8} {:>8} {:>8} {:>9} {:>8} {:>7} {:>8}",
        "file", "", "format", "first ms", "seq fps", "auto fps", "rev fps", "seek p50", "p95 ms", "cached", "thumb ms"
    );
    let mut failed = false;
    for f in &files {
        let p = Path::new(f);
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        cache::clear();
        let t = Instant::now();
        let s = match open_video(p, 0, OpenOptions::default()).and_then(|s| s.get(0).map(|f| (s, f))) {
            Ok((s, f)) => (s, pn_gpu::fourcc_str(f.pb.format())),
            Err(e) => {
                println!("{name:<30} {e:#}");
                failed = true;
                continue;
            }
        };
        let first = ms(t);
        let (s, format) = s;
        let seq = sequential(&s, true, 1.5);
        let auto = sequential(&s, false, 1.5);
        let rev = reverse(&s);
        let (p50, p95) = seeks(&s, 200);
        s.get(0).unwrap();
        let t = Instant::now();
        for _ in 0..100_000 {
            std::hint::black_box(s.try_get(0));
        }
        let cached = ms(t) * 10.;
        let thumb = thumbnails(p, s.info().duration.secs());
        let bad = budget(&*s).is_some_and(|b| seq < b.0 || p95 > b.1 || (!flag("--cold") && first > 40.) || thumb > 15.) || cached > 5000.;
        failed |= bad;
        println!(
            "{name:<30} {:>4} {format:>6} {first:>8.1} {seq:>8.0} {auto:>8.0} {rev:>8.0} {p50:>9.1} {p95:>8.1} {cached:>5.0}ns {thumb:>8.1}{}",
            if s.is_hardware() { "HW" } else { "SW" },
            if bad { "  OVER BUDGET" } else { "" }
        );
    }
    if files.len() >= 2 {
        let late = two_streams([files[0], files[1]]);
        println!("two streams at 60 fps: {late} of 1200 frames late");
        failed |= late > 0;
    }
    let st = cache::stats();
    println!("cache: {} MB of {} MB, {} decoded, {} evicted", st.bytes >> 20, st.budget >> 20, st.decoded, st.evicted);
    if flag("--check") && failed {
        std::process::exit(1)
    }
}
