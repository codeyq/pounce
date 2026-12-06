// SPDX-License-Identifier: LGPL-2.1-or-later. After files of FFmpeg, see NOTICE.md.
//! Frames made by ffmpeg's software encoder, decoded by ffmpeg and by this crate.
#![allow(dead_code)]
use pn_dnx::*;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn scratch() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/dnx");
    std::fs::create_dir_all(&d).expect("scratch directory");
    d
}
pub fn have_ffmpeg() -> bool {
    let ok = Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success());
    if !ok {
        println!("skipped: no ffmpeg");
    }
    ok
}
pub fn ffmpeg(args: &[&str]) -> Result<(), String> {
    let o =
        Command::new("ffmpeg").args(["-hide_banner", "-nostdin", "-v", "error", "-y"]).args(args).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).into_owned()) }
}
pub struct Spec {
    pub name: &'static str,
    /// lavfi source and filters.
    pub source: &'static str,
    pub size: (u32, u32),
    pub pix_fmt: &'static str,
    /// Encoder arguments, separated by spaces.
    pub args: &'static str,
    pub cid: u32,
}
/// The packets of the encoded test clip.
pub fn encode(s: &Spec, frames: usize) -> Vec<Vec<u8>> {
    let path = scratch().join(format!("{}.{}.dnxhd", s.name, std::process::id()));
    let (generator, filters) = s.source.split_once('|').unwrap_or((s.source, ""));
    let source = format!("{generator}=s={}x{}", s.size.0, s.size.1);
    let n = frames.to_string();
    let mut a = vec!["-threads", "4", "-f", "lavfi", "-i", &source, "-frames:v", &n];
    if !filters.is_empty() {
        a.extend(["-vf", filters]);
    }
    a.extend(["-pix_fmt", s.pix_fmt, "-c:v", "dnxhd", "-threads", "4"]);
    a.extend(s.args.split_whitespace());
    let p = path.to_string_lossy().into_owned();
    a.extend(["-f", "dnxhd", &p]);
    ffmpeg(&a).unwrap_or_else(|e| panic!("{}: {e}", s.name));
    let data = std::fs::read(&path).expect("encoded file");
    let _ = std::fs::remove_file(&path);
    assert_eq!(data.len() % frames, 0, "{}: {} bytes", s.name, data.len());
    data.chunks(data.len() / frames).map(<[u8]>::to_vec).collect()
}
pub fn native_format(i: &Info) -> &'static str {
    match (i.chroma, i.bits) {
        (Chroma::C420, 8) => "yuv420p",
        (Chroma::C420, 10) => "yuv420p10le",
        (Chroma::C420, _) => "yuv420p12le",
        (Chroma::C422, 8) => "yuv422p",
        (Chroma::C422, 10) => "yuv422p10le",
        (Chroma::C422, _) => "yuv422p12le",
        (Chroma::C444, 10) => "yuv444p10le",
        (Chroma::C444, _) => "yuv444p12le",
        (Chroma::Rgb444, 10) => "gbrp10le",
        (Chroma::Rgb444, _) => "gbrp12le",
    }
}
/// ffmpeg's planes of every frame, one after another.
pub fn reference(name: &str, packets: &[Vec<u8>], decoder_args: &[&str]) -> Result<Vec<u8>, String> {
    let id = format!("{name}.{}.{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], "");
    let (input, output) = (scratch().join(format!("{id}.dnxhd")), scratch().join(format!("{id}.yuv")));
    std::fs::write(&input, packets.concat()).expect("packets");
    let i = info(&packets[0]).expect("header");
    let (ip, op) = (input.to_string_lossy().into_owned(), output.to_string_lossy().into_owned());
    let mut a = vec!["-threads", "4", "-err_detect", "explode"];
    a.extend(decoder_args);
    a.extend(["-f", "dnxhd", "-i", &ip, "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", native_format(&i), &op]);
    let r = ffmpeg(&a);
    let out = std::fs::read(&output);
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);
    r.and_then(|()| out.map_err(|e| e.to_string()))
}
pub struct Picture {
    pub info: Info,
    pub luma: Vec<u8>,
    pub chroma: Vec<u8>,
    pub luma_stride: usize,
    pub chroma_stride: usize,
}
/// What is written between the lines' ends and the stride must survive.
const GUARD: u8 = 0xa7;
const PAD: usize = 10;
impl Picture {
    pub fn new(info: Info) -> Self {
        let bytes = if info.bits == 8 { 1 } else { 2 };
        let cw = if matches!(info.chroma, Chroma::C422 | Chroma::C420) { info.width.div_ceil(2) } else { info.width } as usize;
        let (luma_stride, chroma_stride) = (info.width as usize * bytes + PAD, cw * 2 * bytes + PAD);
        let h = info.height as usize;
        Picture { info, luma: vec![GUARD; luma_stride * h], chroma: vec![GUARD; chroma_stride * if info.chroma == Chroma::C420 { h.div_ceil(2) } else { h }], luma_stride, chroma_stride }
    }
    pub fn planes(&mut self) -> Planes<'_> {
        Planes { luma: &mut self.luma, luma_stride: self.luma_stride, chroma: &mut self.chroma, chroma_stride: self.chroma_stride }
    }
    /// Planar, right-aligned, as ffmpeg writes it; checks the padding.
    pub fn planar(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let shift = 16 - self.info.bits as u32;
        let wide = self.info.bits > 8;
        let sample = |out: &mut Vec<u8>, s: &[u8]| {
            if wide {
                let v = u16::from_le_bytes([s[0], s[1]]);
                assert_eq!(v & ((1 << shift) - 1), 0);
                out.extend((v >> shift).to_le_bytes());
            } else {
                out.push(s[0]);
            }
        };
        let bytes = if wide { 2 } else { 1 };
        for l in self.luma.chunks(self.luma_stride) {
            let (px, pad) = l.split_at(self.luma_stride - PAD);
            assert!(pad.iter().all(|&b| b == GUARD));
            px.chunks(bytes).for_each(|s| sample(&mut out, s));
        }
        for k in 0..2 {
            for l in self.chroma.chunks(self.chroma_stride) {
                let (px, pad) = l.split_at(self.chroma_stride - PAD);
                assert!(pad.iter().all(|&b| b == GUARD));
                px.chunks(bytes * 2).for_each(|s| sample(&mut out, &s[k * bytes..]));
            }
        }
        out
    }
}
pub fn decode_planar(frame: &[u8], threads: usize) -> Result<(Vec<u8>, Report), Error> {
    let mut p = Picture::new(info(frame)?);
    let r = decode(frame, &mut p.planes(), threads)?;
    Ok((p.planar(), r))
}
/// Where two planar pictures differ first, for the message.
pub fn first_difference(i: &Info, a: &[u8], b: &[u8]) -> Option<String> {
    if a.len() != b.len() {
        return Some(format!("{} bytes against {}", a.len(), b.len()));
    }
    let bytes = if i.bits == 8 { 1 } else { 2 };
    let at = a.chunks(bytes).zip(b.chunks(bytes)).position(|(x, y)| x != y)?;
    let count = a.chunks(bytes).zip(b.chunks(bytes)).filter(|(x, y)| x != y).count();
    let (w, h) = (i.width as usize, i.height as usize);
    let cw = if i.chroma == Chroma::C422 { w.div_ceil(2) } else { w };
    let (plane, rest, pw) = if at < w * h { (0, at, w) } else { (1 + (at - w * h) / (cw * h), (at - w * h) % (cw * h), cw) };
    let v = |d: &[u8]| if bytes == 1 { d[at] as u16 } else { u16::from_le_bytes([d[at * 2], d[at * 2 + 1]]) };
    Some(format!("{count} samples differ, first in plane {plane} at {},{}: {} against {}", rest % pw, rest / pw, v(a), v(b)))
}
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() >> 11) as usize % n }
    }
}
