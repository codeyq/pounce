//! Frames a second of 4K (4096 × 2160, 12 bit, three components): encode at 250 Mbit/s and 24 frames (IMF 4K lossy; Part 1 and HT block coder), decode at full
//! and at half size. `j2kbench [frames]`; the load stands beside the numbers.
#[path = "../tests/common/mod.rs"]
mod common;
#[path = "../tests/common/picture.rs"]
mod picture;
use pn_j2k::*;
use std::time::Instant;

fn load() -> String {
    std::process::Command::new("uptime").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}
fn main() {
    let n: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(5);
    let m = picture::make(4096, 2160, 3, 12, false, (1, 1), 7);
    println!("{}", load());
    for (name, ht) in [("Part 1", false), ("HTJ2K", true)] {
        // (IMF 4K lossy at 250 Mbit/s: CPRL without POC, which OpenJPH does not read; DCI 4K adds POC and the bytes of components)
        let mut s = profile::Profile::Imf { size: 4, reversible: false, main: 7, sub: 4 }.settings(4096, 2160, 24.0, Some(250e6)).unwrap();
        s.ht = ht;
        if ht {
            s.rsiz |= 0x4000;
        }
        let t = Instant::now();
        let mut d = vec![];
        for _ in 0..n {
            d = encode(&m.picture(), &s).unwrap();
        }
        let enc = n as f64 / t.elapsed().as_secs_f64();
        let t = Instant::now();
        let mut img = None;
        for _ in 0..n {
            img = Some(decode(&d, &Options::default()).unwrap());
        }
        let dec = n as f64 / t.elapsed().as_secs_f64();
        let t = Instant::now();
        for _ in 0..n {
            decode(&d, &Options { reduce: 1 }).unwrap();
        }
        let half = n as f64 / t.elapsed().as_secs_f64();
        if let Some(dir) = std::env::var_os("J2KBENCH_SAVE") {
            std::fs::write(std::path::Path::new(&dir).join(format!("{}.j2c", if ht { "ht" } else { "part1" })), &d).unwrap();
        }
        let ours: Vec<Vec<i32>> = img.unwrap().components.into_iter().map(|c| c.data).collect();
        println!(
            "{name}: {} bytes, {:.2} dB; encode {enc:.2} fps, decode {dec:.2} fps, decode at half size {half:.2} fps",
            d.len(),
            picture::psnr(&ours, &m.components(), 12)
        );
    }
    println!("{}", load());
}
