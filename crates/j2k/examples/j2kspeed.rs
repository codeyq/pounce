//! Frames a second of the encoder: `j2kspeed PROFILE PICTURE FRAMES [AT_ONCE]`; PROFILE: 2k, 4k (cinema), imf (4K at 250 Mbit/s), ht, lossless;
//! PICTURE: "made", or a file whose first frame ffmpeg decodes. Wall time, processor time of the process, load.
#[path = "../tests/common/mod.rs"]
mod common;
#[path = "../tests/common/picture.rs"]
mod picture;
use pn_j2k::*;
use std::time::Instant;

fn cpu() -> f64 {
    let o = std::process::Command::new("ps").args(["-o", "cputime=", "-p", &std::process::id().to_string()]).output().ok();
    let t = o.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    t.split(':').fold(0.0, |a, x| a * 60.0 + x.parse::<f64>().unwrap_or(0.0))
}
fn frame(file: &str, w: u32, h: u32) -> picture::Made {
    let o = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i", file, "-frames:v", "1", "-vf", &format!("scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "rgb48le", "-"])
        .output()
        .unwrap();
    let mut planes: Vec<Vec<i32>> = vec![vec![]; 3];
    for (i, c) in o.stdout.as_chunks::<2>().0.iter().enumerate() {
        planes[i % 3].push((u16::from_le_bytes(*c) >> 4) as i32);
    }
    picture::Made { width: w, height: h, planes: planes.into_iter().map(|p| (p, 1, 1, 12, false)).collect() }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (what, pic) = (a[1].as_str(), a[2].as_str());
    let n: usize = a[3].parse().unwrap();
    let at_once: usize = a.get(4).and_then(|x| x.parse().ok()).unwrap_or(1);
    let (w, h) = if what == "2k" { (1998, 1080) } else { (3996, 2160) };
    let m = if pic == "made" { picture::make(w, h, 3, 12, false, (1, 1), 7) } else { frame(pic, w, h) };
    let mut s = match what {
        "2k" => profile::Profile::Cinema2k.settings(w, h, 24.0, None),
        "4k" => profile::Profile::Cinema4k.settings(w, h, 24.0, None),
        "lossless" => profile::imf((w, h), 24.0, None).settings(w, h, 24.0, None),
        _ => profile::imf((w, h), 24.0, Some(250e6)).settings(w, h, 24.0, Some(250e6)),
    }
    .unwrap();
    if what == "ht" {
        s.ht = true;
        s.rsiz |= 0x4000;
    }
    let (t, c) = (Instant::now(), cpu());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let bytes = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..at_once {
            sc.spawn(|| {
                while next.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < n {
                    bytes.store(encode(&m.picture(), &s).unwrap().len(), std::sync::atomic::Ordering::Relaxed);
                }
            });
        }
    });
    if std::env::var_os("PSNR").is_some() {
        let d = encode(&m.picture(), &s).unwrap();
        let back: Vec<Vec<i32>> = decode(&d, &Options::default()).unwrap().components.into_iter().map(|c| c.data).collect();
        println!("{:.3} dB", picture::psnr(&back, &m.components(), 12));
    }
    let (wall, cpu) = (t.elapsed().as_secs_f64(), cpu() - c);
    let load = std::process::Command::new("sysctl").args(["-n", "vm.loadavg"]).output().unwrap();
    println!(
        "{what} {n} frames, {at_once} at once: {:.1} frames/s, {:.0} ms of processor a frame, {} bytes; load {}",
        n as f64 / wall,
        cpu * 1e3 / n as f64,
        bytes.into_inner(),
        String::from_utf8_lossy(&load.stdout).trim()
    );
}
