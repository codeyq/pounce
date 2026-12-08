//! The simulated video card of the tests (driver.c), built with clang into target/scratch/video-out-tests, once per version of its source; and what it wrote down.
#![allow(dead_code)]
use std::path::{Path, PathBuf};

/// The plug-in, as a file.
pub fn driver() -> PathBuf {
    let of = Path::new(env!("CARGO_MANIFEST_DIR")).join("../media");
    let (src, head) = (of.join("tests/video_out/driver.c"), of.join("include"));
    let text = [std::fs::read(&src).unwrap(), std::fs::read(head.join("pounce_video_out.h")).unwrap()].concat();
    let h = text.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/video-out-tests");
    std::fs::create_dir_all(&root).unwrap();
    let made = root.join(format!("{h:016x}.dylib"));
    if !made.is_file() {
        let tmp = root.join(format!("{h:016x}.{}.tmp", std::process::id()));
        let o = std::process::Command::new("clang").args(["-dynamiclib", "-O1", "-Wall", "-Werror", "-fvisibility=hidden", "-I"]).arg(&head).arg("-o").arg(&tmp).arg(&src).output().expect("clang");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        std::fs::rename(&tmp, &made).unwrap();
    }
    made
}
/// A frame as the device got it.
#[derive(Clone, Debug)]
pub struct Frame {
    pub number: u64,
    pub w: usize,
    pub h: usize,
    pub primaries: u32,
    pub transfer: u32,
    pub matrix: u32,
    pub full_range: bool,
    pub light: [f32; 12],
    pub timecode: [i32; 4],
    pub drop: bool,
    /// Codes of Y', Cb, Cr.
    pub y: Vec<u16>,
    pub cb: Vec<u16>,
    pub cr: Vec<u16>,
    pub channels: usize,
    pub sound: Vec<i32>,
}
impl Frame {
    pub fn luma(&self, x: usize, y: usize) -> i32 {
        self.y[y * self.w + x] as i32
    }
    pub fn ycc(&self, x: usize, y: usize) -> [i32; 3] {
        let c = y * (self.w / 2) + x / 2;
        [self.luma(x, y), self.cb[c] as i32, self.cr[c] as i32]
    }
}
/// The frames that are whole in the file of the device.
pub fn frames(dir: &Path) -> Vec<Frame> {
    let b = std::fs::read(dir.join("frames.bin")).unwrap_or_default();
    let mut out = vec![];
    let mut at = 0;
    const HEAD: usize = 120;
    while at + HEAD <= b.len() {
        let u = |i: usize| u32::from_le_bytes(b[at + i..at + i + 4].try_into().unwrap());
        let f = |i: usize| f32::from_bits(u(i));
        let (row, w, h, n, ch) = (u(8) as usize, u(12) as usize, u(16) as usize, u(20) as usize, u(24) as usize);
        let (px, snd) = (at + HEAD, at + HEAD + row * h);
        if snd + n * ch * 4 > b.len() {
            break;
        }
        let (mut y, mut cb, mut cr) = (vec![], vec![], vec![]);
        for r in 0..h {
            // SMPTE words: Cb Y Cr, Y Cb Y, Cr Y Cb, Y Cr Y
            let codes: Vec<u16> = b[px + r * row..px + (r + 1) * row].chunks(4).flat_map(|c| { let v = u32::from_le_bytes(c.try_into().unwrap()); [v & 1023, v >> 10 & 1023, v >> 20 & 1023].map(|x| x as u16) }).take(w * 2).collect();
            for p in codes.chunks(4) {
                cb.push(p[0]);
                y.push(p[1]);
                cr.push(p[2]);
                y.push(p[3])
            }
        }
        let sound = b[snd..snd + n * ch * 4].chunks(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect();
        out.push(Frame { number: u64::from_le_bytes(b[at..at + 8].try_into().unwrap()), w, h, primaries: u(28), transfer: u(32), matrix: u(36), full_range: u(40) != 0, light: std::array::from_fn(|i| f(44 + 4 * i)), timecode: std::array::from_fn(|i| u(92 + 4 * i) as i32), drop: u(108) != 0, y, cb, cr, channels: ch, sound });
        at = snd + n * ch * 4
    }
    out
}
