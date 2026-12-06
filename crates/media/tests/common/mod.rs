//! Shared test support: fixtures are generated with ffmpeg and carry a machine-readable frame number.
#![allow(dead_code)]
use pn_media::*;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn dir() -> PathBuf {
    // inside the repository: temporary directories do not survive a crash of the machine
    let d = std::env::var_os("PN_MEDIA_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures"));
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Tests that encode run one at a time: the hardware encoder is shared by the whole machine (docs/WORKING.md).
pub fn encoder() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}
/// Clips of the test kit (hardware-encoded by a virtual camera), when it has been generated.
pub fn kit(name: &str) -> Option<PathBuf> {
    let mut p = Path::new(env!("CARGO_MANIFEST_DIR"));
    while let Some(d) = p.parent() {
        let f = d.join("media/kit").join(name);
        if f.is_file() {
            return Some(f);
        }
        p = d
    }
    pn_base::skips::missing(&format!("{name} of media/kit"));
    None
}
/// Keep caches of test runs away from the user's.
pub fn home() {
    static O: std::sync::Once = std::sync::Once::new();
    O.call_once(|| {
        let h = dir().join("home");
        std::fs::create_dir_all(&h).unwrap();
        // SAFETY: called before any other thread reads the environment in these tests.
        if std::env::var_os("POUNCE_HOME").is_none() {
            unsafe { std::env::set_var("POUNCE_HOME", &h) }
        }
    });
}
pub fn have_ffmpeg() -> bool {
    Command::new("ffmpeg").args(["-timelimit", "600"]).arg("-version").output().is_ok_and(|o| o.status.success())
}
pub fn run(cmd: &str, args: &[&str]) -> Vec<u8> {
    let mut args = args.to_vec();
    if cmd == "ffmpeg" {
        assert!(!args.iter().any(|a| a.contains("videotoolbox")), "fixtures use software encoders (docs/WORKING.md)");
        args.splice(args.len() - 1..args.len() - 1, ["-threads", "4", "-timelimit", "600"]);
    }
    let o = Command::new(cmd).args(&args).output().unwrap_or_else(|e| panic!("{cmd}: {e}"));
    assert!(o.status.success(), "{cmd} {args:?}\n{}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}
pub fn ffprobe(p: &Path, args: &[&str]) -> String {
    let mut a = vec!["-v", "error"];
    a.extend_from_slice(args);
    a.push(p.to_str().unwrap());
    String::from_utf8_lossy(&run("ffprobe", &a)).trim().to_string()
}
/// Generate once (atomically); returns None when ffmpeg is missing.
pub fn make(name: &str, build: impl FnOnce(&str)) -> Option<PathBuf> {
    home();
    let p = dir().join(name);
    if p.exists() {
        return Some(p);
    }
    if !have_ffmpeg() {
        eprintln!("ffmpeg not found: skipping {name}");
        return None;
    }
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = L.lock().unwrap_or_else(|e| e.into_inner());
    if p.exists() {
        return Some(p);
    }
    let tmp = dir().join(format!("tmp{}-{name}", std::process::id()));
    build(tmp.to_str().unwrap());
    std::fs::rename(&tmp, &p).unwrap();
    Some(p)
}
pub const BITS: usize = 16;
/// lavfi source of `frames` moving frames with the frame number burned in: 16 bits, MSB right, each as a (bit, !bit) pair of blocks.
pub fn source(w: u32, h: u32, rate: &str, frames: u32) -> String {
    let mut s = format!("testsrc2=size={w}x{h}:rate={rate},trim=end_frame={frames},drawbox=x=0:y=0:w=iw:h={}:color=black:t=fill", h / 4);
    let (bw, bh) = (w as usize / (BITS + 2), h / 8);
    for k in 0..BITS {
        let x = bw + k * bw;
        let e = format!("gt(mod(floor(n/{})\\,2)\\,0)", 1 << k);
        s += &format!(
            ",drawbox=x={x}:y=0:w={bw}:h={bh}:color=white:t=fill:enable='{e}',drawbox=x={x}:y={bh}:w={bw}:h={bh}:color=white:t=fill:enable='not({e})'"
        );
    }
    s
}
/// Number in a luma-like plane given by a sampler over normalized values.
pub fn decode_number(w: f64, h: f64, at: impl Fn(f64, f64) -> f64) -> Option<i64> {
    let (bw, bh) = ((w / (BITS as f64 + 2.)).floor(), (h / 8.).floor());
    let mut n = 0;
    for k in 0..BITS {
        let x = bw * (k as f64 + 1.5);
        let (a, b) = (at(x, bh * 0.5), at(x, bh * 1.5));
        if (a - b).abs() < 0.35 {
            return None;
        }
        if a > b {
            n |= 1 << k
        }
    }
    Some(n)
}
pub fn number(f: &VideoFrame) -> Option<i64> {
    let fmt = f.pb.format().to_be_bytes();
    let c = f.crop;
    f.pb.map_read(0, |d, bpr| {
        decode_number(c[2] as f64, c[3] as f64, |x, y| {
            let (x, y) = ((x + c[0] as f64) as usize, (y + c[1] as f64) as usize);
            let r = &d[y * bpr..];
            let le = |i: usize| u16::from_le_bytes([r[i], r[i + 1]]) as f64 / 65535.;
            match &fmt {
                b"420v" | b"420f" | b"422v" | b"422f" | b"444v" | b"444f" | b"v0a8" => r[x] as f64 / 255.,
                b"BGRA" => r[x * 4 + 1] as f64 / 255.,
                b"l64r" => le(x * 8 + 2),
                b"RGhA" => half::f16::from_le_bytes([r[x * 8 + 2], r[x * 8 + 3]]).to_f64(),
                _ => le(x * 2),
            }
        })
    })
    .unwrap()
}
/// Numbers of the frames ffmpeg shows, the reference for what frame i is (edit lists included).
pub fn reference(p: &Path) -> Vec<i64> {
    let out = run(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-noautorotate",
            "-i",
            p.to_str().unwrap(),
            "-map",
            "0:v:0",
            "-fps_mode",
            "passthrough",
            "-vf",
            "scale=360:180:flags=area,format=gray",
            "-f",
            "rawvideo",
            "-",
        ],
    );
    out.as_chunks::<{ 360 * 180 }>()
        .0
        .iter()
        .map(|f| decode_number(360., 180., |x, y| f[y as usize * 360 + x as usize] as f64 / 255.).unwrap_or(-1))
        .collect()
}
/// Hash of every reference luma plane as decoded by ffmpeg (bit-exact codecs only): the strongest proof that references were right.
pub fn reference_luma(p: &Path, w: usize, h: usize, bits: u32) -> Vec<u64> {
    let fmt = match bits {
        8 => "gray",
        10 => "gray10le",
        _ => "gray12le",
    };
    let out = run(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-noautorotate",
            "-i",
            p.to_str().unwrap(),
            "-map",
            "0:v:0",
            "-fps_mode",
            "passthrough",
            "-vf",
            "extractplanes=y",
            "-pix_fmt",
            fmt,
            "-f",
            "rawvideo",
            "-",
        ],
    );
    out.chunks_exact(w * h * if bits > 8 { 2 } else { 1 }).map(|f| pn_base::hash64(f, 1)).collect()
}
pub fn luma_hash(f: &VideoFrame) -> u64 {
    let bits = match f.layout {
        Layout::BiPlanar { bits, .. } | Layout::BiPlanarAlpha { bits, .. } => bits,
        _ => 8,
    };
    let (x, y, w, h) = (f.crop[0] as usize, f.crop[1] as usize, f.crop[2] as usize, f.crop[3] as usize);
    f.pb.map_read(0, |d, bpr| {
        let mut o = Vec::with_capacity(w * h * 2);
        for r in 0..h {
            let row = &d[(y + r) * bpr..];
            if bits == 8 {
                o.extend_from_slice(&row[x..x + w])
            } else {
                for c in row[x * 2..(x + w) * 2].as_chunks::<2>().0 {
                    o.extend_from_slice(&(u16::from_le_bytes(*c) >> (16 - bits as u32)).to_le_bytes())
                }
            }
        }
        pn_base::hash64(&o, 1)
    })
    .unwrap()
}
pub struct Rng(pub u64);
impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
}
/// Physical footprint of this process (what Activity Monitor shows), in bytes.
pub fn footprint() -> u64 {
    let mut ri: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    // SAFETY: buffer of the requested flavor.
    let r = unsafe { libc::proc_pid_rusage(std::process::id() as i32, libc::RUSAGE_INFO_V4, (&raw mut ri).cast()) };
    assert_eq!(r, 0);
    ri.ri_phys_footprint
}
