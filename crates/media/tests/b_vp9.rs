//! VP9 of every profile in WebM: the system's decoder or Pounce's makes the picture that another one makes.
mod common;
use common::*;
use pn_media::*;

fn made(name: &str, size: &str, fmt: &str, more: &[&str]) -> Option<std::path::PathBuf> {
    make(name, |o| {
        let src = format!("testsrc2=s={size}:r=25:d=1,format={fmt}");
        let mut a = vec!["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-c:v", "libvpx-vp9", "-threads", "4", "-deadline", "realtime", "-cpu-used", "8", "-b:v", "2M", "-pix_fmt", fmt];
        a.extend(more);
        a.push(o);
        drop(run("ffmpeg", &a));
    })
}
#[test]
fn every_profile_is_seen() {
    home();
    let mut seen = vec![];
    for (name, size, fmt, more) in [
        ("b_vp9_p0.webm", "320x180", "yuv420p", &[][..]),
        ("b_vp9_odd.webm", "322x182", "yuv420p", &[]),
        ("b_vp9_small.webm", "128x96", "yuv420p", &[]),
        ("b_vp9_hd.webm", "1920x1080", "yuv420p", &[]),
        ("b_vp9_tall.webm", "1080x1920", "yuv420p", &[]),
        ("b_vp9_p0.mkv", "320x180", "yuv420p", &[]),
        ("b_vp9_p0.mp4", "320x180", "yuv420p", &[]),
        ("b_vp9_full.webm", "320x180", "yuv420p", &["-color_range", "pc"]),
        ("b_vp9_p2.webm", "320x180", "yuv420p10le", &[]),
        ("b_vp9_p1_422.webm", "320x180", "yuv422p", &[]),
        ("b_vp9_p1_440.webm", "320x180", "yuv440p", &[]),
        ("b_vp9_p1_444.webm", "320x180", "yuv444p", &[]),
        ("b_vp9_p1_rgb.webm", "320x180", "gbrp", &[]),
        ("b_vp9_p3.webm", "320x180", "yuv444p10le", &[]),
        ("b_vp9_p2_12.webm", "320x180", "yuv420p12le", &[]),
        ("b_vp9_alpha.webm", "320x180", "yuva420p", &[]),
    ] {
        let Some(p) = made(name, size, fmt, more) else { return };
        let i = probe(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!((i.video[0].codec.as_str(), i.video[0].frames), ("vp9", 25), "{name}: {:?}", i.video[0]);
        // what a decoder of another program sees
        let (w, h) = (i.video[0].width as usize, i.video[0].height as usize);
        let all = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-vf", "select=eq(n\\,12)", "-frames:v", "1", "-f", "rawvideo", "-"]);
        // its luma, the upper eight bits
        let deep = if fmt.contains("12") { 4 } else { 2 };
        let want: Vec<u8> = if fmt.contains("le") { all[..w * h * 2].as_chunks::<2>().0.iter().map(|b| (u16::from_le_bytes(*b) >> deep) as u8).collect() } else { all[..w * h].to_vec() };
        match open_video(&p, 0, OpenOptions::default()).and_then(|s| s.get(12)) {
            Err(e) => panic!("{name}: {e:#}"),
            Ok(f) => {
                assert!(!f.concealed, "{name}: not decoded, and no error");
                let ten = matches!(f.layout, Layout::BiPlanar { bits, .. } | Layout::BiPlanarAlpha { bits, .. } if bits > 8);
                // (its luma, or its green)
                let rgb = f.layout == Layout::Rgba;
                let full = f.pb.format() == u32::from_be_bytes(*b"BGRA");
                assert!(!rgb || full == i.video[0].tags.full_range, "{name}");
                let half = |b: &[u8]| (half::f16::from_le_bytes([b[2], b[3]]).to_f32() * 219.0 + 16.0).round() as u8;
                let got: Vec<u8> = f
                    .pb
                    .map_read(0, |b, row| {
                        let of = |x: usize, y: usize| match (rgb, full, ten) {
                            (true, true, _) => b[y * row + x * 4 + 1],
                            (true, false, _) => half(&b[y * row + x * 8..]),
                            (_, _, true) => b[y * row + x * 2 + 1],
                            _ => b[y * row + x],
                        };
                        (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| of(x, y)).collect()
                    })
                    .unwrap();
                let far = got.iter().zip(&want).map(|(a, b)| (*a as f64 - *b as f64).abs()).sum::<f64>() / got.len() as f64;
                seen.push(format!("{name}: {:?}, {far:.2} from the judge", f.layout));
                assert!(far < 1.0, "{name}: {far} from what another program sees, {:?}", f.layout);
            }
        }
    }
    println!("{}", seen.join("\n"));
}
