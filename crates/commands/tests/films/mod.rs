//! Films that are made here picture by picture (encoded in software by ffmpeg; without it what needs them is skipped).
#![allow(dead_code)]
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const W: usize = 320;
pub const H: usize = 180;
pub const FPS: usize = 25;
pub const SR: usize = 48000;

pub struct Dir(pub PathBuf);
impl Dir {
    pub fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("pn-films-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d.canonicalize().unwrap())
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
pub struct Rng(pub u64);
impl Rng {
    pub fn f(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}
/// I420, video range.
pub type Frame = Vec<u8>;
/// A textured picture that pans, with the grain of a camera; every seed is another scene.
pub fn scene(seed: u64, n: usize) -> Vec<Frame> {
    let mut r = Rng(seed * 977 + 5);
    let w: Vec<[f32; 5]> = (0..9).map(|_| [0.01 + 0.12 * r.f(), 0.01 + 0.12 * r.f(), 6.3 * r.f(), 0.2 + r.f(), (r.f() - 0.5) * 3.0]).collect();
    let (base, cb, cr) = (80.0 + 70.0 * r.f(), 110.0 + 36.0 * r.f(), 110.0 + 36.0 * r.f());
    (0..n)
        .map(|t| {
            let mut f = Vec::with_capacity(W * H * 3 / 2);
            for y in 0..H {
                for x in 0..W {
                    let v: f32 = w.iter().map(|k| ((x as f32 + t as f32 * k[4]) * k[0] + y as f32 * k[1] + k[2]).sin() * k[3]).sum();
                    f.push((base + v * 7.0 + (r.f() - 0.5) * 8.0).clamp(20.0, 230.0) as u8)
                }
            }
            for c in [cb, cr] {
                f.extend((0..W * H / 4).map(|i| (c + ((i / (W / 2)) as f32 * 0.1).sin() * 6.0) as u8))
            }
            f
        })
        .collect()
}
pub fn flat(y: u8) -> Frame {
    let mut f = vec![y; W * H];
    f.extend(vec![128u8; W * H / 2]);
    f
}
pub fn mixed(a: &Frame, b: &Frame, k: f32) -> Frame {
    a.iter().zip(b).map(|(x, y)| (*x as f32 * (1.0 - k) + *y as f32 * k).round() as u8).collect()
}
/// Something like a programme: notes that come and go, wide but in phase.
pub fn music(seed: u64, secs: f64) -> Vec<f32> {
    let mut r = Rng(seed * 31 + 1);
    let n = (secs * SR as f64) as usize;
    let notes: Vec<(f32, f32, f32)> = (0..(secs * 3.0) as usize + 1).map(|k| (k as f32 / 3.0, 110.0 * 2f32.powf((r.f() * 30.0).floor() / 12.0), r.f())).collect();
    let mut x = vec![0f32; n * 2];
    for (at, hz, pan) in notes {
        for i in (at * SR as f32) as usize..n.min(((at + 1.2) * SR as f32) as usize) {
            let t = i as f32 / SR as f32 - at;
            let v = ((std::f32::consts::TAU * hz * t).sin() + 0.3 * (std::f32::consts::TAU * hz * 2.0 * t).sin()) * 0.12 * (1.0 - t / 1.2) * (t * 200.0).min(1.0);
            x[i * 2] += v * (1.2 - 0.4 * pan);
            x[i * 2 + 1] += v * (0.8 + 0.4 * pan);
        }
    }
    x
}
/// A movie: H.264 and whole numbers of sound, or what `extra` says. False without ffmpeg.
pub fn write(path: &Path, frames: &[Frame], sound: Option<&[f32]>, extra: &[&str]) -> bool {
    let mut c = Command::new("ffmpeg");
    c.args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-s", &format!("{W}x{H}"), "-r", &FPS.to_string(), "-color_range", "tv", "-colorspace", "bt709", "-i", "-"]);
    let wav = path.with_extension("tmp.wav");
    if let Some(x) = sound {
        pn_audio::offline::write_wav(&wav, SR as u32, 2, 32, x).unwrap();
        c.arg("-i").arg(&wav);
    }
    // (what a stream says of its colours is what its frames say)
    let own = extra.iter().position(|x| *x == "-vf").map(|i| extra[i + 1]);
    let says = own.filter(|v| v.contains("setparams")).map_or("setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709", |_| "");
    let vf: Vec<&str> = [own.unwrap_or(""), says].into_iter().filter(|x| !x.is_empty()).collect();
    let extra: Vec<&str> = extra.iter().enumerate().filter(|(i, x)| **x != "-vf" && (*i == 0 || extra[i - 1] != "-vf")).map(|x| *x.1).collect();
    c.args(["-vf", &vf.join(",")]);
    c.args(["-c:v", "libx264", "-threads", "2", "-preset", "ultrafast", "-qp", "8", "-g", "25", "-pix_fmt", "yuv420p", "-c:a", "pcm_f32le"]).args(&extra).arg(path);
    let Ok(mut p) = c.stdin(Stdio::piped()).spawn() else { return false };
    if let Some(mut i) = p.stdin.take() {
        for f in frames {
            if i.write_all(f).is_err() {
                break;
            }
        }
    }
    let ok = p.wait().is_ok_and(|s| s.success());
    let _ = std::fs::remove_file(&wav);
    assert!(ok, "ffmpeg could not write {}", path.display());
    ok
}
pub fn ffmpeg(args: &[&str]) -> bool {
    Command::new("ffmpeg").args(["-y", "-v", "error"]).args(args).status().is_ok_and(|s| s.success())
}
pub fn there() -> bool {
    Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success())
}
