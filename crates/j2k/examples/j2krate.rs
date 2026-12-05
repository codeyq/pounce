//! PSNR per rate of a frame of a camera (a file that ffmpeg decodes, its first frame as RGB of 12 bits): Part 1 and HT at the rates of
//! cinema and IMF, and what reversible coding takes. `j2krate FILE`
#[path = "../tests/common/mod.rs"]
mod common;
#[path = "../tests/common/picture.rs"]
mod picture;
use pn_j2k::*;

fn main() {
    let file = std::env::args().nth(1).expect("a file");
    let o = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i", &file, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb48le", "-"])
        .output()
        .unwrap();
    let probe = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0", &file])
        .output()
        .unwrap();
    let wh: Vec<u32> = String::from_utf8_lossy(&probe.stdout).trim().split(',').map(|v| v.parse().unwrap()).collect();
    let (w, h) = (wh[0], wh[1]);
    let n = (w * h) as usize;
    let mut planes: Vec<Vec<i32>> = (0..3).map(|_| Vec::with_capacity(n)).collect();
    for (i, c) in o.stdout.as_chunks::<2>().0.iter().take(n * 3).enumerate() {
        planes[i % 3].push((u16::from_le_bytes(*c) >> 4) as i32);
    }
    let m = picture::Made { width: w, height: h, planes: planes.into_iter().map(|p| (p, 1, 1, 12, false)).collect() };
    println!("{file}: {w} x {h}, first frame, RGB 12 bit");
    let lossless = encode(&m.picture(), &Settings { levels: 5, block: (5, 5), ..Settings::default() }).unwrap();
    println!("reversible: {} bytes ({:.1} Mbit/s at 24)", lossless.len(), lossless.len() as f64 * 8.0 * 24.0 / 1e6);
    let p = if w > 2048 {
        profile::Profile::Imf { size: 4, reversible: false, main: 7, sub: 4 }
    } else {
        profile::Profile::Imf { size: 2, reversible: false, main: 6, sub: 4 }
    };
    for mbps in [50.0, 100.0, 250.0, 400.0, 800.0] {
        for ht in [false, true] {
            let mut s = p.settings(w, h, 24.0, Some(mbps * 1e6)).unwrap();
            if ht {
                s.ht = true;
                s.rsiz |= 0x4000;
            }
            let t = std::time::Instant::now();
            let d = encode(&m.picture(), &s).unwrap();
            let ms = t.elapsed().as_secs_f64() * 1e3;
            let back: Vec<Vec<i32>> = decode(&d, &Options::default()).unwrap().components.into_iter().map(|c| c.data).collect();
            println!(
                "{mbps:>5} Mbit/s {}: {:>8} bytes, PSNR {:.2} dB, encoded in {ms:.0} ms",
                if ht { "HT    " } else { "Part 1" },
                d.len(),
                picture::psnr(&back, &m.components(), 12)
            );
        }
    }
}
