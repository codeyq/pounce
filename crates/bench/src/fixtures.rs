//! Generated media, one clip per row of docs/FORMATS.md, cached under media/bench (git-ignored, at most 6 GB).
//!
//! Pictures are a panned detailed background plus independent noise per frame, so that encoders reach the data rates of the cameras and
//! decoders see realistic entropy, motion and residuals. Frames are made here and piped into ffmpeg, which encodes with VideoToolbox where
//! it can. Everything is deterministic; a clip is remade when its description changes.
use crate::telemetry::workspace_root;
use pn_base::*;
use rayon::prelude::*;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const LIMIT: u64 = 6 << 30;

/// How frames are handed to ffmpeg: semi-planar, like camera sensors and VideoToolbox.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Pix {
    Nv12,
    P010,
    P210,
    P410,
}
impl Pix {
    fn name(self) -> &'static str {
        match self {
            Pix::Nv12 => "nv12",
            Pix::P010 => "p010le",
            Pix::P210 => "p210le",
            Pix::P410 => "p410le",
        }
    }
    /// (chroma width divisor, chroma height divisor, bytes per sample)
    fn layout(self) -> (usize, usize, usize) {
        match self {
            Pix::Nv12 => (2, 2, 1),
            Pix::P010 => (2, 2, 2),
            Pix::P210 => (2, 1, 2),
            Pix::P410 => (1, 1, 2),
        }
    }
}
#[derive(Clone, Debug)]
pub struct Spec {
    pub id: &'static str,
    /// What it stands for.
    pub about: &'static str,
    pub w: u32,
    pub h: u32,
    pub rate: FrameRate,
    pub frames: u32,
    pub pix: Pix,
    /// Noise amplitude in 10-bit code values.
    pub noise: i32,
    pub ext: &'static str,
    /// Encoder arguments.
    pub enc: String,
    /// Color space the timeline should assume.
    pub space: &'static str,
    /// Part of the key tier.
    pub key: bool,
}
impl Spec {
    fn hash(&self) -> String {
        format!("{:08x}", hash64(format!("{self:?} v3").as_bytes(), 1) >> 32)
    }
    pub fn path(&self) -> PathBuf {
        dir().join(format!("{}-{}.{}", self.id, self.hash(), self.ext))
    }
    pub fn fps(&self) -> f64 {
        self.rate.fps()
    }
}
pub fn dir() -> PathBuf {
    workspace_root().join("media/bench")
}
fn rate(s: &str) -> FrameRate {
    FrameRate::parse(s).expect("frame rate")
}
/// Seconds of material per clip: short for high data rates, never fewer than 60 frames.
fn spec(
    id: &'static str,
    about: &'static str,
    (w, h): (u32, u32),
    r: &str,
    frames: u32,
    pix: Pix,
    ext: &'static str,
    space: &'static str,
    enc: String,
) -> Spec {
    Spec { id, about, w, h, rate: rate(r), frames, pix, noise: 40, ext, enc, space, key: false }
}
fn hevc(mbps: u32, profile: &str, gop: u32) -> String {
    format!(
        "-c:v hevc_videotoolbox -profile:v {profile} -b:v {mbps}M -maxrate {mbps}M -bufsize {mbps}M -g {gop} -bf 2 -tag:v hvc1 -allow_sw 0"
    )
}
fn h264(mbps: u32, gop: u32) -> String {
    format!("-c:v h264_videotoolbox -profile:v high -b:v {mbps}M -maxrate {mbps}M -bufsize {mbps}M -g {gop} -bf 2")
}
fn x264(mbps: u32, pix: &str, profile: &str, extra: &str) -> String {
    format!("-c:v libx264 -preset ultrafast -pix_fmt {pix} -profile:v {profile} -b:v {mbps}M -maxrate {mbps}M -bufsize {mbps}M {extra}")
}
fn prores(profile: &str) -> String {
    format!("-c:v prores_videotoolbox -profile:v {profile} -allow_sw 0")
}
/// All rows. Ids are camera.size+rate.codec so that reports read like the contract.
pub fn specs() -> Vec<Spec> {
    use Pix::*;
    const HD: (u32, u32) = (1920, 1080);
    const UHD: (u32, u32) = (3840, 2160);
    let mut v = vec![
        // Nikon Zf
        spec("zf-uhd24-hevc10", "Nikon Zf 4K23.976 N-Log, HEVC 10-bit 190 Mb/s", UHD, "23.976", 96, P010, "mov", "nlog", hevc(190, "main10", 24)),
        spec("zf-uhd60-hevc10", "Nikon Zf 4K59.94 N-Log, HEVC 10-bit 340 Mb/s", UHD, "59.94", 180, P010, "mov", "nlog", hevc(340, "main10", 60)),
        spec("zf-hd120-hevc10", "Nikon Zf FHD119.88, HEVC 10-bit 190 Mb/s", HD, "119.88", 240, P010, "mov", "nlog", hevc(190, "main10", 120)),
        spec("zf-hd60-h264", "Nikon Zf FHD59.94, H.264 8-bit 50 Mb/s", HD, "59.94", 240, Nv12, "mp4", "rec709", h264(50, 60)),
        // Sony A7R V
        spec("a7rv-8k24-hevc10", "Sony A7R V 8K23.976 XAVC HS, HEVC 10-bit 400 Mb/s", (7680, 4320), "23.976", 72, P010, "mp4", "slog3-sgamut3cine", hevc(400, "main10", 24)),
        spec("a7rv-uhd60-hevc422", "Sony A7R V 4K59.94 XAVC HS, HEVC 4:2:2 10-bit 200 Mb/s", UHD, "59.94", 180, P210, "mp4", "slog3-sgamut3cine", hevc(200, "main42210", 60)),
        spec("a7rv-uhd60-h264422", "Sony A7R V 4K59.94 XAVC S, H.264 4:2:2 10-bit long GOP 200 Mb/s", UHD, "59.94", 120, P210, "mp4", "slog3-sgamut3cine", x264(200, "yuv422p10le", "high422", "-g 60 -bf 2")),
        spec("a7rv-uhd60-h264i", "Sony A7R V 4K59.94 XAVC S-I, H.264 4:2:2 10-bit all-intra 600 Mb/s", UHD, "59.94", 120, P210, "mp4", "slog3-sgamut3cine", x264(600, "yuv422p10le", "high422", "-g 1 -x264-params slices=8")),
        spec("a7rv-uhd24-h264i", "Sony A7R V 4K23.976 XAVC S-I, H.264 4:2:2 10-bit all-intra 240 Mb/s", UHD, "23.976", 72, P210, "mp4", "slog3-sgamut3cine", x264(240, "yuv422p10le", "high422", "-g 1 -x264-params slices=8")),
        spec("a7rv-hd120-h264", "Sony A7R V FHD119.88 XAVC S HD, H.264 8-bit 100 Mb/s", HD, "119.88", 240, Nv12, "mp4", "slog3-sgamut3cine", h264(100, 120)),
        // DJI Pocket 4
        spec("pocket4-uhd60-hevc10", "DJI Pocket 4 4K59.94 D-Log, HEVC 10-bit 150 Mb/s", UHD, "59.94", 180, P010, "mp4", "dlog-dgamut", hevc(150, "main10", 60)),
        spec("pocket4-uhd120-hevc10", "DJI Pocket 4 4K119.88, HEVC 10-bit 180 Mb/s", UHD, "119.88", 240, P010, "mp4", "dlog-dgamut", hevc(180, "main10", 120)),
        spec("pocket4-uhd240-hevc10", "DJI Pocket 4 4K239.76 slow motion as recorded, HEVC 10-bit 200 Mb/s", UHD, "239.76", 240, P010, "mp4", "dlog-dgamut", hevc(200, "main10", 240)),
        spec("pocket4-vertical60-hevc10", "DJI Pocket 4 vertical 2160×3840 59.94, HEVC 10-bit 150 Mb/s", (2160, 3840), "59.94", 180, P010, "mp4", "dlog-dgamut", hevc(150, "main10", 60)),
        // DJI Mini 4 Pro
        spec("mini4-uhd60-h264", "DJI Mini 4 Pro 4K59.94, H.264 8-bit 150 Mb/s", UHD, "59.94", 180, Nv12, "mp4", "rec709", h264(150, 60)),
        spec("mini4-uhd100-hevc10", "DJI Mini 4 Pro 4K100 D-Log M, HEVC 10-bit 150 Mb/s", UHD, "100", 200, P010, "mp4", "dlogm", hevc(150, "main10", 100)),
        spec("mini4-hd200-hevc10", "DJI Mini 4 Pro FHD200, HEVC 10-bit 120 Mb/s", HD, "200", 400, P010, "mp4", "dlogm", hevc(120, "main10", 200)),
        spec("mini4-27kvertical60-hevc10", "DJI Mini 4 Pro vertical 1512×2688 59.94, HEVC 10-bit 100 Mb/s", (1512, 2688), "59.94", 180, P010, "mp4", "dlogm", hevc(100, "main10", 60)),
        // iPhone and ProRes
        spec("iphone-uhd60-prores422hq", "iPhone 4K59.94 Apple Log, ProRes 422 HQ", UHD, "59.94", 60, P210, "mov", "applelog", prores("hq")),
        spec("iphone-uhd120-prores422hq", "iPhone 4K119.88 Apple Log, ProRes 422 HQ", UHD, "119.88", 72, P210, "mov", "applelog", prores("hq")),
        spec("iphone-uhd60-vfr-hevc10", "iPhone 4K variable frame rate around 60, HEVC 10-bit HLG 100 Mb/s", UHD, "60", 180, P010, "mov", "hlg", format!("-vf select='not(eq(mod(n\\,11)\\,5)+eq(mod(n\\,17)\\,9))' -fps_mode vfr {}", hevc(100, "main10", 60))),
        spec("prores-uhd60-proxy", "ProRes 422 Proxy 4K59.94 (what proxies are made of)", UHD, "59.94", 90, P210, "mov", "rec709", prores("proxy")),
        spec("prores-uhd60-4444", "ProRes 4444 4K59.94", UHD, "59.94", 48, P410, "mov", "applelog", prores("4444")),
        spec("prores-8k24-422hq", "ProRes 422 HQ 8K24", (7680, 4320), "24", 24, P210, "mov", "applelog", prores("hq")),
        // sizes
        spec("hd24-h264", "FHD 23.976 H.264 8-bit 24 Mb/s", HD, "23.976", 120, Nv12, "mp4", "rec709", h264(24, 48)),
        spec("hd240-h264", "FHD 239.76 H.264 8-bit 150 Mb/s", HD, "239.76", 480, Nv12, "mp4", "rec709", h264(150, 240)),
        spec("27k60-hevc10", "2.7K 2688×1512 59.94 HEVC 10-bit 100 Mb/s", (2688, 1512), "59.94", 180, P010, "mp4", "dlogm", hevc(100, "main10", 60)),
        spec("dci24-hevc10", "DCI 4K 4096×2160 24 HEVC 10-bit 200 Mb/s", (4096, 2160), "24", 96, P010, "mov", "clog3-cgamut", hevc(200, "main10", 24)),
        spec("dci60-hevc422", "DCI 4K 4096×2160 59.94 HEVC 4:2:2 10-bit 225 Mb/s", (4096, 2160), "59.94", 120, P210, "mov", "clog3-cgamut", hevc(225, "main42210", 60)),
        spec("opengate30-hevc10", "4:3 open gate 3840×2880 29.97 HEVC 10-bit 200 Mb/s", (3840, 2880), "29.97", 96, P010, "mp4", "vlog", hevc(200, "main10", 30)),
        spec("5k60-hevc10", "5.3K 5312×2988 59.94 HEVC 10-bit 180 Mb/s (action camera)", (5312, 2988), "59.94", 120, P010, "mp4", "rec709", hevc(180, "main10", 60)),
        spec("6k30-hevc10", "6K 6144×3456 29.97 HEVC 10-bit 300 Mb/s", (6144, 3456), "29.97", 90, P010, "mov", "vlog", hevc(300, "main10", 30)),
        spec("8k30-hevc10", "8K 7680×4320 29.97 HEVC 10-bit 400 Mb/s", (7680, 4320), "29.97", 60, P010, "mp4", "clog3-cgamut", hevc(400, "main10", 30)),
        spec("8k60-hevc10", "8K 7680×4320 59.94 HEVC 10-bit 600 Mb/s", (7680, 4320), "59.94", 72, P010, "mp4", "clog3-cgamut", hevc(600, "main10", 60)),
        // codecs
        spec("uhd60-hevc8", "4K59.94 HEVC 8-bit 150 Mb/s", UHD, "59.94", 180, Nv12, "mp4", "rec709", hevc(150, "main", 60)),
        spec("uhd60-h26410", "4K59.94 H.264 10-bit 4:2:0 150 Mb/s", UHD, "59.94", 120, P010, "mp4", "hlg", x264(150, "yuv420p10le", "high10", "-g 60 -bf 2")),
        spec("uhd60-av110", "4K59.94 AV1 10-bit 60 Mb/s", UHD, "59.94", 90, P010, "mp4", "rec709", "-c:v libsvtav1 -preset 12 -pix_fmt yuv420p10le -b:v 60M -g 60".into()),
        spec("hd60-vp9", "FHD59.94 VP9 8-bit 20 Mb/s", HD, "59.94", 120, Nv12, "webm", "rec709", "-c:v libvpx-vp9 -pix_fmt yuv420p -deadline realtime -cpu-used 8 -row-mt 1 -tile-columns 2 -b:v 20M -g 60".into()),
        spec("hd60i-h264", "1080i59.94 H.264 8-bit 25 Mb/s, field coded", HD, "29.97", 120, Nv12, "mp4", "rec709", x264(25, "yuv420p", "high", "-flags +ilme+ildct -x264-params tff=1 -g 15 -bf 2")),
        spec("hd60i-mpeg2", "1080i59.94 MPEG-2 4:2:2 50 Mb/s (XDCAM)", HD, "29.97", 120, Nv12, "mov", "rec709", "-c:v mpeg2video -pix_fmt yuv422p -profile:v 0 -level:v 2 -flags +ilme+ildct -top 1 -b:v 50M -maxrate 50M -bufsize 8M -g 15 -bf 2".into()),
        spec("uhd30-hevc444", "4K29.97 HEVC 4:4:4 10-bit", UHD, "29.97", 60, P410, "mov", "applelog", "-c:v libx265 -preset ultrafast -pix_fmt yuv444p10le -b:v 200M -x265-params log-level=error -tag:v hvc1".into()),
        spec("hd30-mjpeg", "FHD29.97 Motion JPEG 80 Mb/s", HD, "29.97", 60, Nv12, "mov", "rec709", "-c:v mjpeg -pix_fmt yuvj420p -b:v 80M".into()),
    ];
    for s in &mut v {
        s.key = matches!(s.id, "zf-uhd60-hevc10" | "a7rv-uhd60-h264i" | "iphone-uhd60-prores422hq");
        if s.ext == "mov" && s.enc.contains("prores") {
            s.noise = 24
        }
    }
    v
}
pub fn find(id: &str) -> Option<Spec> {
    specs().into_iter().find(|s| s.id == id)
}

// ------------------------------------------------------------------ pictures
/// Panned background plus noise. Rows are independent, so frames are made in parallel.
struct Pictures {
    w: usize,
    h: usize,
    pix: Pix,
    amp: i32,
    /// Background luma, larger than the frame by the panning range, in 10-bit code values.
    back: Vec<u16>,
    bw: usize,
    noise: Vec<i16>,
}
const PAN: usize = 256;
const NOISE: usize = 1 << 16;
impl Pictures {
    fn new(s: &Spec) -> Pictures {
        let (w, h) = (s.w as usize, s.h as usize);
        let (bw, bh) = (w + PAN, h + PAN);
        let mut back = vec![0u16; bw * bh];
        back.par_chunks_mut(bw).enumerate().for_each(|(y, row)| {
            let fy = y as f32 / bh as f32;
            for (x, p) in row.iter_mut().enumerate() {
                let fx = x as f32 / bw as f32;
                // sky gradient, hills, bricks, fine stripes: low and high frequencies in different places
                let mut v = 200.0 + 500.0 * fy + 90.0 * (fx * 9.0).sin() * (fy * 7.0).cos();
                if fy > 0.55 {
                    v += if (x / 37 + y / 23).is_multiple_of(2) { 60.0 } else { -40.0 };
                }
                if fx > 0.7 && fy < 0.5 {
                    v += 70.0 * ((x as f32 * 0.9).sin() + (y as f32 * 1.3).sin());
                }
                let (dx, dy) = (fx - 0.35, (fy - 0.45) * h as f32 / w as f32);
                if dx * dx + dy * dy < 0.012 {
                    v = 820.0 - 2500.0 * (dx * dx + dy * dy).sqrt();
                }
                *p = v.clamp(70.0, 930.0) as u16;
            }
        });
        let mut r = crate::stats::Rng::new(99);
        let noise =
            (0..NOISE).map(|_| ((0..4).map(|_| r.below(2 * s.noise as u64 + 1) as i32 - s.noise).sum::<i32>() / 2) as i16).collect();
        Pictures { w, h, pix: s.pix, amp: s.noise, back, bw, noise }
    }
    fn len(&self) -> usize {
        let (cw, ch, b) = self.pix.layout();
        (self.w * self.h + 2 * (self.w / cw) * (self.h / ch)) * b
    }
    fn render(&self, k: usize, out: &mut [u8]) {
        let (cw, ch, bytes) = self.pix.layout();
        let (ox, oy) = ((k * 5) % PAN, (k * 3) % PAN);
        let (luma, chroma) = out.split_at_mut(self.w * self.h * bytes);
        let seed = k.wrapping_mul(7919);
        luma.par_chunks_mut(self.w * bytes).enumerate().for_each(|(y, row)| {
            let b = &self.back[(y + oy) * self.bw + ox..][..self.w];
            let n0 = (y.wrapping_mul(40_503) ^ seed.wrapping_mul(31)) % (NOISE - self.w.min(NOISE / 2));
            let n = &self.noise[n0..];
            let span = n.len();
            for (x, d) in row.chunks_exact_mut(bytes).enumerate() {
                let v = (b[x] as i32 + n[x % span] as i32).clamp(4, 1019);
                if bytes == 2 { d.copy_from_slice(&((v as u16) << 6).to_le_bytes()) } else { d[0] = (v >> 2) as u8 }
            }
        });
        let cw_px = self.w / cw;
        chroma.par_chunks_mut(cw_px * 2 * bytes).enumerate().for_each(|(y, row)| {
            let n0 = (y.wrapping_mul(27_644_437) ^ seed) % (NOISE / 2);
            for (x, d) in row.chunks_exact_mut(bytes).enumerate() {
                let side = x & 1;
                let px = (x / 2 * cw + ox) as i32;
                let py = (y * ch + oy) as i32;
                let base = 512 + ((px / 16 + py / 16 + side as i32 * 40) % 120 - 60);
                let v = (base + self.noise[(n0 + x * 3) % NOISE] as i32 * self.amp.min(20) / 40).clamp(4, 1019);
                if bytes == 2 { d.copy_from_slice(&((v as u16) << 6).to_le_bytes()) } else { d[0] = (v >> 2) as u8 }
            }
        });
    }
}
/// Makes a clip when it is not there yet.
pub fn ensure_clip(s: &Spec) -> Result<PathBuf> {
    let path = s.path();
    if path.exists() {
        return Ok(path);
    }
    let used = used_bytes();
    ensure!(used < LIMIT, "media/bench holds {} MB, the limit is {} MB (bench fixtures remove)", used >> 20, LIMIT >> 20);
    std::fs::create_dir_all(dir())?;
    // clips made from an older description of the same row
    for old in std::fs::read_dir(dir())?.flatten().filter(|e| {
        e.file_name().to_string_lossy().starts_with(&format!("{}-", s.id)) && e.file_name().len() == path.file_name().map_or(0, |n| n.len())
    }) {
        let _ = std::fs::remove_file(old.path());
    }
    let tmp = path.with_extension(format!("part.{}", s.ext));
    let r = encode(s, &tmp);
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}
fn encode(s: &Spec, out: &std::path::Path) -> Result<()> {
    let rate = format!("{}/{}", s.rate.num, s.rate.den);
    // the hardware encoder is used by one process at a time (docs/WORKING.md)
    let hardware = s.enc.contains("_videotoolbox");
    let _turn = hardware.then(crate::encoder::turn).transpose()?;
    let mut c = Command::new("nice");
    c.args(["-n", "10", "ffmpeg"]);
    // a second guard inside a guard would wait for the slot of the first
    if hardware && std::env::var("POUNCE_GUARD").as_deref() != Ok("run") {
        c = Command::new(workspace_root().join("tools/perf/guard"));
        c.args(["run", "--", "ffmpeg"]);
    }
    c.args(["-y", "-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", s.pix.name()]);
    c.args(["-s", &format!("{}x{}", s.w, s.h), "-framerate", &rate, "-i", "-", "-an"]);
    c.args(shell_words(&s.enc));
    if !hardware {
        c.args(["-threads", "4"]);
    }
    c.arg(out).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut p = c.spawn().context("ffmpeg is needed to make benchmark clips")?;
    let pics = Pictures::new(s);
    let mut buf = vec![0u8; pics.len()];
    let fed = (|| -> Result<()> {
        let mut i = p.stdin.take().context("ffmpeg stdin")?;
        for k in 0..s.frames as usize {
            pics.render(k, &mut buf);
            i.write_all(&buf)?;
        }
        Ok(())
    })();
    let o = p.wait_with_output()?;
    ensure!(
        o.status.success(),
        "{}: ffmpeg: {}",
        s.id,
        String::from_utf8_lossy(&o.stderr).lines().rev().take(3).collect::<Vec<_>>().join(" | ")
    );
    fed.with_context(|| format!("feeding ffmpeg for {}", s.id))
}
/// Splits at spaces outside single quotes.
fn shell_words(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted) = (vec![], String::new(), false);
    for c in s.chars() {
        match c {
            '\'' => quoted = !quoted,
            ' ' if !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur))
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur)
    }
    out
}
pub fn used_bytes() -> u64 {
    fn walk(d: &std::path::Path) -> u64 {
        std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| if e.path().is_dir() { walk(&e.path()) } else { e.metadata().map_or(0, |m| m.len()) })
            .sum()
    }
    walk(&dir())
}
/// A folder with `n` small movies of different content fingerprints, for import tests.
#[cfg(feature = "engine")]
pub fn small_files(n: usize) -> Result<PathBuf> {
    let d = dir().join(format!("import{n}"));
    if std::fs::read_dir(&d).is_ok_and(|r| r.count() == n) {
        return Ok(d);
    }
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d)?;
    let seed = d.join("seed.mp4");
    let o = Command::new("ffmpeg")
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=640x360:r=30:d=1",
            "-f",
            "lavfi",
            "-i",
            "sine=r=48000:d=1",
        ])
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "35",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "64k",
            "-movflags",
            "+faststart",
        ])
        .arg(&seed)
        .output()
        .context("ffmpeg")?;
    ensure!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let data = std::fs::read(&seed)?;
    std::fs::remove_file(&seed)?;
    for k in 0..n {
        // a trailing `free` box makes every file unique without touching its media
        let mut v = data.clone();
        v.extend_from_slice(&24u32.to_be_bytes());
        v.extend_from_slice(b"free");
        v.extend_from_slice(&hash64(&(k as u64).to_le_bytes(), 1).to_le_bytes());
        v.extend_from_slice(&(k as u64).to_le_bytes());
        std::fs::write(d.join(format!("C{k:04}.MP4")), v)?;
    }
    Ok(d)
}
pub fn command(op: &str, filter: &str) -> Result<()> {
    let v: Vec<Spec> = specs().into_iter().filter(|s| filter.is_empty() || s.id.contains(filter)).collect();
    match op {
        "list" => {
            for s in &v {
                let size = std::fs::metadata(s.path()).map_or(0, |m| m.len());
                println!(
                    "{:<28} {:>9} {:>4} frames  {}",
                    s.id,
                    if size > 0 { format!("{} MB", size >> 20) } else { "–".into() },
                    s.frames,
                    s.about
                );
            }
            println!("{} MB of {} MB", used_bytes() >> 20, LIMIT >> 20);
        }
        "make" => {
            let mut bad = 0;
            for s in &v {
                let t = std::time::Instant::now();
                match ensure_clip(s) {
                    Ok(p) => println!("{:<28} {:>6} MB  {:.1} s", s.id, std::fs::metadata(&p)?.len() >> 20, t.elapsed().as_secs_f64()),
                    Err(e) => {
                        bad += 1;
                        println!("{:<28} {e:#}", s.id)
                    }
                }
            }
            ensure!(bad == 0, "{bad} clips could not be made");
        }
        "remove" => {
            for s in &v {
                let _ = std::fs::remove_file(s.path());
            }
            if filter.is_empty() {
                let _ = std::fs::remove_dir_all(dir());
            }
        }
        x => bail!("fixtures list, make or remove, not '{x}'"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_are_unique_and_complete() {
        let v = specs();
        for (i, s) in v.iter().enumerate() {
            assert!(v[..i].iter().all(|o| o.id != s.id), "{}", s.id);
            assert!(s.w % 2 == 0 && s.h % 2 == 0 && s.frames >= 24, "{}", s.id);
            assert!(!s.id.contains('.'), "ids are one component of a benchmark id: {}", s.id);
        }
        assert!(v.iter().any(|s| s.key) && v.len() > 35);
    }
    #[test]
    fn pictures_fill_the_frame_and_move() {
        let s = Spec { w: 64, h: 36, ..find("a7rv-uhd60-hevc422").unwrap() };
        let p = Pictures::new(&s);
        let (mut a, mut b) = (vec![0u8; p.len()], vec![0u8; p.len()]);
        p.render(0, &mut a);
        p.render(1, &mut b);
        assert_eq!(p.len(), (64 * 36 + 2 * 32 * 36) * 2);
        assert_ne!(a, b);
        // 10-bit values sit in the high bits
        assert!(a.chunks(2).all(|c| c[0] & 0x3f == 0));
    }
    #[test]
    fn quoting() {
        assert_eq!(shell_words("-a 'b c' d"), ["-a", "b c", "d"]);
    }
}
