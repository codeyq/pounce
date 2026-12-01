//! Audio conform speed: `cargo run -p pn-media --release --example bench_audio -- [--check] <files>`
//! Budget: at least 300 times real time, decoding and resampling to 48 kHz.
use pn_media::*;
use std::path::Path;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let check = args.iter().any(|a| a == "--check");
    // conform again every time: a private cache directory that nobody else reads
    let cache = std::env::temp_dir().join(format!("pn-bench-audio-{}", std::process::id()));
    pn_base::set_cache_dir(Some(cache.clone()));
    println!("{:<28} {:>8} {:>3} {:>9} {:>9} {:>10} {:>12}", "file", "rate", "ch", "seconds", "wall ms", "x realtime", "first read ms");
    let mut failed = false;
    for f in args.iter().filter(|a| !a.starts_with("--")) {
        let p = Path::new(f);
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let t = Instant::now();
        let a = match open_audio(p, 0, 48_000) {
            Ok(a) => a,
            Err(e) => {
                println!("{name:<28} {e:#}");
                failed = true;
                continue;
            }
        };
        let n = a.frames();
        a.wait_ready(4800.min(n)).unwrap();
        let first = t.elapsed().as_secs_f64() * 1e3;
        a.wait_ready(n).unwrap();
        let wall = t.elapsed().as_secs_f64();
        let secs = n as f64 / 48_000.;
        let x = secs / wall;
        // very short files measure opening, not decoding
        let bad = secs > 30. && x < 300.;
        failed |= bad;
        println!(
            "{name:<28} {:>8} {:>3} {secs:>9.1} {:>9.1} {x:>10.0} {first:>12.1}{}",
            a.sample_rate(),
            a.channels(),
            wall * 1e3,
            if bad { "  OVER BUDGET" } else { "" }
        );
    }
    let _ = std::fs::remove_dir_all(&cache);
    if check && failed {
        std::process::exit(1)
    }
}
