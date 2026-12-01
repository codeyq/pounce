//! Encode performance report: `cargo run -p pn-media --release --example bench_encode [-- --check] [WxH]`
//! Frames are rendered once and reused, so that only the encoder and the muxer are measured. Run it alone: `tools/perf/guard bench -- …`.
use pn_base::*;
use pn_media::*;
use std::time::Instant;

fn fill(pb: &mut NewPixelBuffer, k: usize) {
    let wide = !matches!(&pb.format().to_be_bytes(), b"420v" | b"420f");
    for p in 0..pb.planes() {
        pb.map_write(p, |d, bpr| {
            // detailed, moving content: flat pictures would flatter the encoder
            let mut r = 0x9e37_79b9u32 ^ (k as u32 * 7919);
            for (y, row) in d.chunks_mut(bpr).enumerate() {
                for (x, b) in row.chunks_mut(if wide { 2 } else { 1 }).enumerate() {
                    r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let v = 64 + ((x / 3 + y / 2 + k * 6) % 128) as u32 + (r >> 29);
                    if wide { b.copy_from_slice(&(((v * 4) as u16) << 6).to_le_bytes()) } else { b[0] = v as u8 }
                }
            }
        })
        .unwrap();
    }
}
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let check = args.iter().any(|a| a == "--check");
    let (w, h) = args
        .iter()
        .find_map(|a| a.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((3840u32, 2160u32));
    let dir = std::env::temp_dir().join(format!("pn-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    println!("{:<18} {:>6} {:>8} {:>10} {:>8}", "codec", "format", "fps", "Mbit/s", "budget");
    let mut failed = false;
    use VideoCodec::*;
    let only = std::env::var("ONLY").unwrap_or_default();
    for (codec, bitrate, budget) in [
        (H264, 100_000_000u64, 0.),
        (Hevc, 80_000_000, 0.),
        (Hevc10, 80_000_000, 100.),
        (Hevc42210, 120_000_000, 0.),
        (Prores422Proxy, 0, 0.),
        (Prores422, 0, 0.),
        (Prores422Hq, 0, 150.),
        (Prores4444, 0, 0.),
    ] {
        if !only.is_empty() && format!("{codec:?}") != only {
            continue;
        }
        let s = WriterSettings {
            codec,
            width: w,
            height: h,
            rate: FrameRate::new(60, 1),
            bitrate,
            audio: AudioCodec::None,
            ..Default::default()
        };
        let p = dir.join("bench.mov");
        let mut wr = match create_writer(&p, &s) {
            Ok(w) => w,
            Err(e) => {
                println!("{codec:?}: {e:#}");
                continue;
            }
        };
        let frames: Vec<PixelBuffer> = (0..28)
            .map(|k| {
                let mut f = wr.pixel_buffer().unwrap();
                fill(&mut f, k);
                f.freeze()
            })
            .collect();
        let n = 360i64;
        let t = Instant::now();
        for i in 0..n {
            wr.append_video(i, frames[i as usize % frames.len()].clone()).unwrap()
        }
        let size = wr.finish().unwrap();
        let fps = n as f64 / t.elapsed().as_secs_f64();
        let scale = (3840. * 2160.) / (w as f64 * h as f64);
        let bad = budget > 0. && fps < budget * scale.min(1.);
        failed |= bad;
        println!(
            "{:<18} {:>6} {fps:>8.0} {:>10.0} {:>8}",
            format!("{codec:?}"),
            pn_gpu::fourcc_str(codec.pixel_format()),
            size as f64 * 8. / (n as f64 / 60.) / 1e6,
            if budget > 0. { format!("{budget:.0}{}", if bad { " FAIL" } else { "" }) } else { String::new() }
        );
        let _ = std::fs::remove_file(&p);
    }
    let _ = std::fs::remove_dir_all(&dir);
    if check && failed {
        std::process::exit(1)
    }
}
