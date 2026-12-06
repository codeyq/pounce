//! How fast films become packages: pictures as the renderer hands them over (`sv44`), coded and written as a DCP or an interoperable master. A
//! measurement; what it says is in 
use pn_base::FrameRate;
use pn_media::*;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn load() -> String {
    let o = std::process::Command::new("sysctl").args(["-n", "vm.loadavg"]).output();
    o.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}
/// Processor seconds of this process.
fn cpu() -> f64 {
    let o = std::process::Command::new("ps").args(["-o", "cputime=", "-p", &std::process::id().to_string()]).output();
    let t = o.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    t.split(':').fold(0.0, |a, x| a * 60.0 + x.parse::<f64>().unwrap_or(0.0))
}
/// Pictures of a clip at a size, as 16-bit Y'CbCr 4:4:4 of full range.
fn pictures(clip: &Path, w: u32, h: u32, n: usize) -> Vec<PixelBuffer> {
    let o = std::process::Command::new("ffmpeg").args(["-timelimit", "600"])
        .args(["-v", "error", "-i"])
        .arg(clip)
        .args([
            "-frames:v",
            &n.to_string(),
            "-vf",
            &format!("scale={w}:{h}:out_range=pc"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "yuv444p16le",
            "-",
        ])
        .output()
        .expect("ffmpeg");
    let plane = (w * h * 2) as usize;
    o.stdout
        .chunks_exact(3 * plane)
        .map(|d| {
            let mut pb = PixelBuffer::new(w, h, u32::from_be_bytes(*b"sv44")).unwrap();
            pb.map_write_all(|p| {
                let [y, c] = p else { panic!("two planes") };
                for r in 0..h as usize {
                    let row = r * w as usize * 2;
                    y.0[r * y.1..][..w as usize * 2].copy_from_slice(&d[row..][..w as usize * 2]);
                    let (cb, cr) = (&d[plane + row..], &d[2 * plane + row..]);
                    for x in 0..w as usize {
                        let o = &mut c.0[r * c.1 + 4 * x..][..4];
                        o[..2].copy_from_slice(&cb[2 * x..2 * x + 2]);
                        o[2..].copy_from_slice(&cr[2 * x..2 * x + 2]);
                    }
                }
            })
            .unwrap();
            pb.freeze()
        })
        .collect()
}
/// `JFAST=2k|4k|imf|lossless JFAST_SECONDS=20 cargo test --release -p pn-media --test b_jfast -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn speed_of_a_package() {
    let what = std::env::var("JFAST").unwrap_or_else(|_| "2k".into());
    let secs: i64 = std::env::var("JFAST_SECONDS").ok().and_then(|x| x.parse().ok()).unwrap_or(10);
    let clip = std::env::var_os("JFAST_CLIP")
        .map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/SONY ILCE-7RM5/C0011.MP4"), PathBuf::from);
    let (w, h) = if what == "2k" { (1998, 1080) } else { (3996, 2160) };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/jfast").join(std::process::id().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let frames = secs * 24;
    let package = matches!(&what[..], "2k" | "4k");
    let path = dir.join(format!("{what}.{}", if package { "dcp" } else { "imf" }));
    let dcp = DcpPackage { title: "Speed".into(), kind: "test".into(), frames, ..Default::default() };
    let imf = ImfPackage { title: "Speed".into(), kind: "test".into(), frames, ..Default::default() };
    let s = WriterSettings {
        replace: true,
        codec: VideoCodec::Jpeg2000,
        width: w,
        height: h,
        rate: FrameRate::new(24, 1),
        bitrate: if what == "imf" { 250_000_000 } else { 0 },
        audio: AudioCodec::Pcm24,
        audio_rate: 48000,
        audio_channels: 2,
        full_range: true,
        primaries: 1,
        transfer: 1,
        matrix: 1,
        dcp: package.then_some(dcp),
        imf: (!package).then_some(imf),
        ..Default::default()
    };
    let pics = pictures(&clip, w, h, 8);
    assert!(!pics.is_empty(), "no pictures of {}", clip.display());
    let before = load();
    let (t, c) = (Instant::now(), cpu());
    let mut wr = create_writer(&path, &s).unwrap();
    let silence = vec![0f32; 4000];
    for n in 0..frames {
        wr.append_video(n, pics[n as usize % pics.len()].clone()).unwrap();
        wr.append_audio(&silence).unwrap();
    }
    let (size, _) = wr.finish_named().unwrap();
    let (wall, cpu) = (t.elapsed().as_secs_f64(), cpu() - c);
    println!(
        "{what}: {frames} frames in {wall:.1} s, {:.1} frames/s, {:.0} ms of processor a frame, {:.0} MB; load {before} before, {} after",
        frames as f64 / wall,
        cpu * 1e3 / frames as f64,
        size as f64 / 1e6,
        load()
    );
    // (the folder that this test made)
    std::fs::remove_dir_all(&dir).unwrap();
}
