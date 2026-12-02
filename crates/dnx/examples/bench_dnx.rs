// SPDX-License-Identifier: LGPL-2.1-or-later. After files of FFmpeg, see NOTICE.md.
//! Frames per second by profile and number of threads: `cargo run --release -p pn-dnx --example bench_dnx [seconds per measurement]`.
#[path = "../tests/common/mod.rs"]
mod common;
use common::*;
use pn_dnx::*;
use std::time::Instant;

fn main() {
    let seconds: f64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    if !have_ffmpeg() {
        return;
    }
    // noise makes the encoder use the whole bit rate of the profile, as camera footage does
    let source = "testsrc2|noise=alls=16:allf=t";
    let spec = |name, w, h, pix_fmt, args| Spec { name, source, size: (w, h), pix_fmt, args, cid: 0 };
    println!("{:<20} {:>9} {:>9} {:>8} {:>8} {:>8} {:>8}", "", "MB/frame", "best ms", "fps 1", "4", "8", "10 threads");
    for s in [
        spec("DNxHD 145 1080p", 1920, 1080, "yuv422p", "-b:v 145M"),
        spec("DNxHD 220x 1080p", 1920, 1080, "yuv422p10le", "-b:v 220M -b:v 440M"),
        spec("DNxHD 145 1080i", 1920, 1080, "yuv422p", "-b:v 145M -flags +ildct"),
        spec("DNxHR LB 1080p", 1920, 1080, "yuv422p", "-profile:v dnxhr_lb"),
        spec("DNxHR SQ 1080p", 1920, 1080, "yuv422p", "-profile:v dnxhr_sq"),
        spec("DNxHR HQ 1080p", 1920, 1080, "yuv422p", "-profile:v dnxhr_hq"),
        spec("DNxHR HQX 1080p", 1920, 1080, "yuv422p10le", "-profile:v dnxhr_hqx"),
        spec("DNxHR 444 1080p", 1920, 1080, "yuv444p10le", "-profile:v dnxhr_444"),
        spec("DNxHR SQ UHD", 3840, 2160, "yuv422p", "-profile:v dnxhr_sq"),
        spec("DNxHR HQ UHD", 3840, 2160, "yuv422p", "-profile:v dnxhr_hq"),
        spec("DNxHR HQX UHD", 3840, 2160, "yuv422p10le", "-profile:v dnxhr_hqx"),
        spec("DNxHR 444 UHD", 3840, 2160, "gbrp10le", "-profile:v dnxhr_444"),
    ] {
        let packets = encode(&s, 4);
        let mut p = Picture::new(info(&packets[0]).expect("header"));
        // the fastest frame on one thread: the cost of the code itself, whatever else runs on the machine
        let mut best = f64::MAX;
        let fps = [1, 4, 8, 10].map(|threads| {
            let (mut n, t) = (0, Instant::now());
            while t.elapsed().as_secs_f64() < seconds {
                let one = Instant::now();
                let r = decode(&packets[n % packets.len()], &mut p.planes(), threads).expect("decodes");
                if threads == 1 {
                    best = best.min(one.elapsed().as_secs_f64());
                }
                assert_eq!(r, Report::default());
                n += 1;
            }
            n as f64 / t.elapsed().as_secs_f64()
        });
        println!(
            "{:<20} {:>9.2} {:>9.2} {:>8.0} {:>8.0} {:>8.0} {:>8.0}",
            s.name,
            packets[0].len() as f64 / 1e6,
            best * 1e3,
            fps[0],
            fps[1],
            fps[2],
            fps[3]
        );
    }
}
