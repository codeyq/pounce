//! Pictures made by ffmpeg's software encoder, decoded by ffmpeg and by this crate.
#![allow(dead_code)]
#[path = "../../src/tables.rs"]
pub mod tables;
pub mod write;
use pn_avc::*;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn scratch() -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/avc");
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
    let o = Command::new("ffmpeg").args(["-hide_banner", "-nostdin", "-v", "error", "-y"]).args(args).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).into_owned()) }
}
pub struct Spec {
    pub name: &'static str,
    /// lavfi source and filters.
    pub source: &'static str,
    pub size: (u32, u32),
    pub pix: &'static str,
    /// Encoder arguments, separated by spaces.
    pub args: &'static str,
}
/// The stream with start codes.
pub fn encode(s: &Spec, frames: usize) -> Vec<u8> {
    let path = scratch().join(format!("{}.{}.{:?}.h264", s.name, std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    let (generator, filters) = s.source.split_once('|').unwrap_or((s.source, ""));
    let source = format!("{generator}=s={}x{}", s.size.0, s.size.1);
    let n = frames.to_string();
    let mut a = vec!["-f", "lavfi", "-i", &source, "-frames:v", &n];
    if !filters.is_empty() {
        a.extend(["-vf", filters]);
    }
    a.extend(["-pix_fmt", s.pix, "-c:v", "libx264", "-threads", "4"]);
    if !s.args.contains("-g ") {
        a.extend(["-g", "1"]);
    }
    a.extend(s.args.split_whitespace());
    let p = path.to_string_lossy().into_owned();
    a.extend(["-f", "h264", &p]);
    ffmpeg(&a).unwrap_or_else(|e| panic!("{}: {e}", s.name));
    let d = std::fs::read(&path).expect("encoded file");
    let _ = std::fs::remove_file(&path);
    d
}
/// The units of a stream with start codes.
pub fn units(d: &[u8]) -> Vec<&[u8]> {
    let mut at = vec![];
    let mut i = 0;
    while i + 3 <= d.len() {
        if d[i..i + 3] == [0, 0, 1] {
            at.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    at.iter()
        .enumerate()
        .map(|(k, &a)| {
            let mut e = at.get(k + 1).map_or(d.len(), |n| n - 3);
            while e > a && d[e - 1] == 0 {
                e -= 1;
            }
            &d[a..e]
        })
        .collect()
}
/// The pictures: each begins with a delimiter, or with the first slice of a frame.
pub fn pictures(d: &[u8]) -> Vec<Vec<&[u8]>> {
    let mut o: Vec<Vec<&[u8]>> = vec![];
    for n in units(d) {
        if n[0] & 31 == 9 || o.is_empty() {
            o.push(vec![]);
        }
        o.last_mut().expect("there is one").push(n);
    }
    o
}
/// ffmpeg's planes of every picture, one after another.
pub fn reference(name: &str, d: &[u8], pix: &str) -> Vec<u8> {
    let id = format!("{name}.{}.{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], "");
    let (input, output) = (scratch().join(format!("{id}.in")), scratch().join(format!("{id}.yuv")));
    std::fs::write(&input, d).expect("stream");
    let (i, o) = (input.to_string_lossy().into_owned(), output.to_string_lossy().into_owned());
    let r = ffmpeg(&["-threads", "4", "-f", "h264", "-i", &i, "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", pix, &o]);
    let v = std::fs::read(&output);
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);
    r.unwrap_or_else(|e| panic!("{name}: {e}"));
    v.expect("decoded")
}
/// Pictures of a stream one after the other, in the order in which they are shown; planar.
pub fn stream(d: &[u8], threads: usize) -> (Info, Vec<Vec<u8>>, Vec<Report>) {
    let pictures = pictures(d);
    let mut sets = Sets::default();
    sets.take(&pictures[0]).expect("parameters");
    let i = sets.info(&pictures[0]).expect("a picture");
    let mut s = Stream::new(sets);
    let mut o: Vec<((usize, i32), Vec<u8>)> = vec![];
    let (mut part, mut reports) = (0, vec![]);
    for p in &pictures {
        let x = s.decode(p, (i.width, i.height), threads).unwrap_or_else(|e| panic!("picture {}: {e}", o.len()));
        part += usize::from(x.begins);
        let v = laid_out(&i, |out| x.write(out)).expect("fits");
        reports.push(x.report.clone());
        o.push(((part, x.order), v));
    }
    o.sort_by_key(|x| x.0);
    (i, o.into_iter().map(|x| x.1).collect(), reports)
}
const GUARD: u8 = 0xa7;
const PAD: usize = 6;
/// Decodes a picture; planar, right-aligned, as ffmpeg writes it. What lies beside the picture must survive.
pub fn planar(sets: &Sets, nals: &[&[u8]], i: &Info, threads: usize) -> Result<(Vec<u8>, Report), Error> {
    let mut r = Report::default();
    let v = laid_out(i, |out| {
        r = sets.decode(nals, out, threads)?;
        Ok(())
    })?;
    Ok((v, r))
}
/// What is written into planes, planar.
pub fn laid_out(i: &Info, write: impl FnOnce(&mut Planes) -> Result<(), Error>) -> Result<Vec<u8>, Error> {
    let bytes = if i.bits == 8 { 1 } else { 2 };
    let (w, h) = (i.width as usize, i.height as usize);
    let ch = if i.chroma == 420 { h.div_ceil(2) } else { h };
    let (ls, cs) = (w * bytes + PAD, w.div_ceil(2) * 2 * bytes + PAD);
    let (mut l, mut c) = (vec![GUARD; ls * h], vec![GUARD; cs * ch]);
    write(&mut Planes { width: i.width, height: i.height, luma: &mut l, luma_stride: ls, chroma: &mut c, chroma_stride: cs })?;
    let mut o = vec![];
    let shift = 16 - i.bits as u32;
    let mut take = |d: &[u8], stride: usize, step: usize, first: usize| {
        for line in d.chunks(stride) {
            let (px, pad) = line.split_at(stride - PAD);
            assert!(pad.iter().all(|b| *b == GUARD));
            for s in px.chunks_exact(bytes * step) {
                let s = &s[first * bytes..];
                if bytes == 1 {
                    o.push(s[0]);
                } else {
                    let v = u16::from_le_bytes([s[0], s[1]]);
                    assert_eq!(v & ((1 << shift) - 1), 0);
                    o.extend((v >> shift).to_le_bytes());
                }
            }
        }
    };
    take(&l, ls, 1, 0);
    take(&c, cs, 2, 0);
    take(&c, cs, 2, 1);
    Ok(o)
}
/// Where two planar pictures differ first, for the message.
pub fn difference(i: &Info, a: &[u8], b: &[u8]) -> Option<String> {
    if a.len() != b.len() {
        return Some(format!("{} bytes against {}", a.len(), b.len()));
    }
    let bytes = if i.bits == 8 { 1 } else { 2 };
    let diff = || a.chunks(bytes).zip(b.chunks(bytes)).enumerate().filter(|(_, (x, y))| x != y).map(|(k, _)| k);
    let at = diff().next()?;
    let (w, h) = (i.width as usize, i.height as usize);
    let cw = w.div_ceil(2);
    let ch = if i.chroma == 420 { h.div_ceil(2) } else { h };
    let (plane, rest, pw) = if at < w * h { (0, at, w) } else { (1 + (at - w * h) / (cw * ch), (at - w * h) % (cw * ch), cw) };
    let v = |d: &[u8]| if bytes == 1 { d[at] as u16 } else { u16::from_le_bytes([d[at * 2], d[at * 2 + 1]]) };
    let (x, y) = (rest % pw, rest / pw);
    let rows = if plane == 0 { 16 } else if i.chroma == 420 { 8 } else { 16 };
    Some(format!("{} samples differ, first in plane {plane} at {x},{y} (macroblock {},{}): {} against {}", diff().count(), x / if plane == 0 { 16 } else { 8 }, y / rows, v(a), v(b)))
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
