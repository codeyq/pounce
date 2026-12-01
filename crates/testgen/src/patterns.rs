//! Deterministic test patterns in exact code values: machine-readable frame counters, A/V sync, colour bars, resolution, gradients, code ramps.
use crate::audio::dsp::{Buf, SR, TAU, db};
use crate::profile::*;
use crate::sink::*;
use pn_base::*;
use rayon::prelude::*;
use serde_json::{Value, json};
use std::path::Path;

/// Counter strip: 34 square cells along the top edge: sync (white, black), 24 bits of the frame number MSB first, 8-bit checksum.
pub const CELLS: usize = 34;
pub fn cell_size(w: usize) -> usize { w / CELLS }
fn checksum(n: u32) -> u32 { let h = n.wrapping_mul(0x9E37_79B1); (h >> 24) ^ (h >> 11 & 0xff) ^ (n & 0xff) & 0xff }
fn strip_bits(n: u32) -> [bool; CELLS] {
    let mut b = [false; CELLS];
    b[0] = true;
    for i in 0..24 { b[2 + i] = n >> (23 - i) & 1 == 1 }
    let c = checksum(n) & 0xff;
    for i in 0..8 { b[26 + i] = c >> (7 - i) & 1 == 1 }
    b
}
/// Read the frame number back from luma (any scale); `luma(x, y)` returns a value that grows with brightness.
pub fn read_counter(w: usize, luma: impl Fn(usize, usize) -> f32) -> Option<u32> {
    let c = cell_size(w);
    let at = |i: usize| { let mut s = 0.0; for dy in [2, 3, 4] { for dx in [2, 3, 4] { s += luma(i * c + c * dx / 6, c * dy / 6) } } s / 9.0 };
    let (hi, lo) = (at(0), at(1));
    if hi <= lo { return None }
    let mid = 0.5 * (hi + lo);
    let mut n = 0u32;
    for i in 0..24 { n = n << 1 | (at(2 + i) > mid) as u32 }
    let mut k = 0u32;
    for i in 0..8 { k = k << 1 | (at(26 + i) > mid) as u32 }
    (k == checksum(n) & 0xff).then_some(n)
}
const DIGITS: [u16; 12] = [0b111_101_101_101_111, 0b010_110_010_010_111, 0b111_001_111_100_111, 0b111_001_111_001_111, 0b101_101_111_001_001, 0b111_100_111_001_111, 0b111_100_111_101_111, 0b111_001_010_010_010, 0b111_101_111_101_111, 0b111_101_111_001_111, 0b000_010_000_010_000, 0b000_000_000_010_100];
fn text(img: &mut [[f32; 3]], w: usize, h: usize, s: &str, x: usize, y: usize, px: usize, c: [f32; 3]) {
    for (k, ch) in s.chars().enumerate() {
        let g = match ch { '0'..='9' => DIGITS[ch as usize - 48], ':' => DIGITS[10], ';' => DIGITS[11], _ => 0 };
        for r in 0..5 { for q in 0..3 { if g >> (14 - (r * 3 + q)) & 1 == 1 { for j in 0..px { for i in 0..px { let (a, b) = (x + (k * 4 + q) * px + i, y + r * px + j); if a < w && b < h { img[b * w + a] = c } } } } } }
    }
}
/// R'G'B' frame (0..1 = nominal black..white of the encoding) of a pattern at frame n.
pub fn frame(kind: &str, n: i64, w: usize, h: usize, rate: FrameRate) -> Vec<[f32; 3]> {
    let mut img = vec![[0f32; 3]; w * h];
    let t = n as f64 / rate.fps();
    match kind {
        "counter" => {
            let cx = (t * 0.25).fract() as f32 * w as f32;
            let a = (t * std::f64::consts::TAU * 0.5) as f32;
            img.par_chunks_mut(w).enumerate().for_each(|(y, r)| for (x, p) in r.iter_mut().enumerate() {
                let g = 0.16 + 0.10 * ((x / 60 + y / 60) % 2) as f32;
                *p = [g, g, g + 0.02];
                let d = (x as f32 - cx).abs();
                if d < w as f32 / 240.0 { *p = [0.9, 0.75, 0.1] }
                let (dx, dy) = (x as f32 - w as f32 * 0.82, y as f32 - h as f32 * 0.62);
                let l = dx.hypot(dy) / h as f32;
                if l < 0.2 { *p = [0.08; 3]; let k = (dx * a.cos() + dy * a.sin()) / h as f32; let s = (-dx * a.sin() + dy * a.cos()).abs() / h as f32; if k > 0.0 && s < 0.006 { *p = [0.95, 0.2, 0.15] }
                    if (0.19..0.2).contains(&l) { *p = [0.8; 3] }
                }
            });
            let c = cell_size(w);
            let bits = strip_bits(n as u32);
            for y in 0..c { for x in 0..w { let i = (x / c).min(CELLS); img[y * w + x] = if i < CELLS && bits[i] { [1.0; 3] } else { [0.0; 3] } } }
            let px = h / 60;
            text(&mut img, w, h, &format!("{n:06}"), w / 12, h / 3, px * 3, [0.95; 3]);
            text(&mut img, w, h, &rate.timecode(n, rate.is_ntsc() && rate.nominal() % 30 == 0), w / 12, h * 2 / 3, px * 2, [0.2, 0.85, 0.95]);
        }
        "avsync" => {
            // one full-white frame at every whole second (from 1 s), and a pendulum that passes the centre at the same instant
            let on = n > 0 && rate.to_frame_round(Time::from_secs(t.round())) == n && t > 0.5;
            let bg = if on { 1.0 } else { 0.03 };
            img.fill([bg; 3]);
            let ph = (t * std::f64::consts::PI).sin() as f32;
            let cx = w as f32 * (0.5 + 0.4 * ph);
            for y in h * 2 / 3..h * 5 / 6 { for x in 0..w { if (x as f32 - cx).abs() < w as f32 / 100.0 { img[y * w + x] = [0.9, 0.5, 0.1] } else if (x as f32 - w as f32 * 0.5).abs() < 2.0 { img[y * w + x] = [0.5; 3] } } }
            text(&mut img, w, h, &format!("{:03}", t as i64), w / 2 - h / 8, h / 4, h / 24, if on { [0.0; 3] } else { [0.8; 3] });
        }
        "bars" => {
            // RP 219 layout: 75 % bars, castellations, ramp, PLUGE
            let c75 = [[0.75, 0.75, 0.75], [0.75, 0.75, 0.0], [0.0, 0.75, 0.75], [0.0, 0.75, 0.0], [0.75, 0.0, 0.75], [0.75, 0.0, 0.0], [0.0, 0.0, 0.75]];
            let (a, b) = (w as f32 / 8.0, w as f32 * 0.75 / 7.0);
            img.par_chunks_mut(w).enumerate().for_each(|(y, r)| for (x, p) in r.iter_mut().enumerate() {
                let (fx, fy) = (x as f32, y as f32 / h as f32);
                let k = ((fx - a) / b).floor();
                let side = k < 0.0 || k >= 7.0;
                *p = if fy < 7.0 / 12.0 { if side { [0.4; 3] } else { c75[k as usize] } }
                else if fy < 8.0 / 12.0 { if k < 0.0 { [0.0, 1.0, 1.0] } else if k >= 7.0 { [0.0, 0.0, 1.0] } else if k < 1.0 { [1.0; 3] } else { [0.75; 3] } }
                else if fy < 9.0 / 12.0 { if k < 0.0 { [1.0, 1.0, 0.0] } else if k >= 7.0 { [1.0, 0.0, 0.0] } else { [((fx - a) / (b * 7.0)).clamp(0.0, 1.0); 3] } }
                else { let q = (fx - a) / b; if side { [0.15; 3] } else if q < 1.5 { [0.0; 3] } else if q < 3.5 { [1.0; 3] } else if q < 4.333 { [0.0; 3] } else if q < 4.667 { [-0.02; 3] } else if q < 5.0 { [0.0; 3] } else if q < 5.333 { [0.02; 3] } else if q < 5.667 { [0.0; 3] } else if q < 6.0 { [0.04; 3] } else { [0.0; 3] } };
            });
        }
        "resolution" => {
            img.par_chunks_mut(w).enumerate().for_each(|(y, r)| for (x, p) in r.iter_mut().enumerate() {
                let (u, v) = (x as f32 - w as f32 * 0.5, y as f32 - h as f32 * 0.5);
                let rr = u * u + v * v;
                // zone plate reaching Nyquist at the top and bottom edges
                let z = 0.5 + 0.5 * (std::f32::consts::PI * rr / h as f32).cos();
                let mut c = [0.15 + 0.7 * z; 3];
                if u.abs() > w as f32 * 0.31 { let k = ((v + h as f32 * 0.5) / (h as f32 / 8.0)) as u32; let per = [12, 8, 6, 5, 4, 3, 2, 1][k.min(7) as usize]; let on = if u > 0.0 { (x as u32 / per).is_multiple_of(2) } else { (y as u32 / per).is_multiple_of(2) }; c = [if on { 0.85 } else { 0.15 }; 3] }
                if x < 2 || y < 2 || x >= w - 2 || y >= h - 2 { c = [1.0, 0.0, 0.0] }
                *p = c;
            });
        }
        "gradient" => {
            let s = (t * 0.05).fract() as f32;
            img.par_chunks_mut(w).enumerate().for_each(|(y, r)| for (x, p) in r.iter_mut().enumerate() {
                let u = (x as f32 / w as f32 + s).fract();
                let tri = 1.0 - (2.0 * u - 1.0).abs();
                let b = y * 6 / h;
                *p = match b { 0 => [tri; 3], 1 => [tri * 0.12; 3], 2 => [0.10 + 0.05 * tri; 3], 3 => [tri, 0.05, 0.05], 4 => [0.05, 0.10 + 0.3 * tri, 0.35 + 0.6 * tri], _ => { let d = ((x as f32 / w as f32 - 0.5).powi(2) + ((y as f32 / h as f32 - 0.92) * 0.56).powi(2)).sqrt(); [(0.9 - 1.3 * d).max(0.0), (0.55 - 0.8 * d).max(0.0), (0.35 - 0.4 * d).max(0.0)] } };
            });
        }
        _ => {
            // every code value as a vertical band, bottom half reversed
            img.par_chunks_mut(w).enumerate().for_each(|(y, r)| for (x, p) in r.iter_mut().enumerate() { let v = x as f32 / (w - 1) as f32; *p = [if y < h / 2 { v } else { 1.0 - v }; 3] });
        }
    }
    img
}
/// R'G'B' -> semi-planar Y'CbCr code values (Rec.709 matrix, left-sited chroma).
pub fn to_codes(img: &[[f32; 3]], w: usize, h: usize, p: &Profile) -> Vec<u8> {
    let bits = p.codec.bits();
    let (cw, ch) = p.codec.sub();
    let (cw, ch) = (cw as usize, ch as usize);
    let max = ((1u32 << bits) - 1) as f32;
    let s = (1u32 << (bits - 8)) as f32;
    let (yo, ys, co, cs) = if p.full { (0.0, max, (1u32 << (bits - 1)) as f32, max) } else { (16.0 * s, 219.0 * s, 128.0 * s, 224.0 * s) };
    let (kr, kb) = (0.2126f32, 0.0722f32);
    let luma = |c: &[f32; 3]| kr * c[0] + (1.0 - kr - kb) * c[1] + kb * c[2];
    let q = |v: f32| (v.round().clamp(0.0, max) as u16) << if bits > 8 { 16 - bits } else { 0 };
    let y: Vec<u16> = img.par_iter().map(|c| q(luma(c) * ys + yo)).collect();
    let c: Vec<u16> = (0..h / ch).into_par_iter().flat_map_iter(|j| (0..w / cw).flat_map(move |i| {
        let mut a = [0f32; 3];
        let mut n = 0.0;
        for dj in 0..ch { for (di, k) in [(-1i64, 1.0f32), (0, 2.0), (1, 1.0)] { let x = ((i * cw) as i64 + di).clamp(0, w as i64 - 1) as usize; let p = img[(j * ch + dj) * w + x]; for e in 0..3 { a[e] += p[e] * k } n += k } }
        let a = a.map(|v| v / n);
        let l = luma(&a);
        [q((a[2] - l) / (2.0 * (1.0 - kb)) * cs + co), q((a[0] - l) / (2.0 * (1.0 - kr)) * cs + co)]
    })).collect();
    if bits > 8 { y.iter().chain(&c).flat_map(|v| v.to_le_bytes()).collect() } else { y.iter().chain(&c).map(|v| *v as u8).collect() }
}
/// SMPTE 12M linear timecode, mono.
pub fn ltc(rate: FrameRate, start: i64, secs: f64, drop: bool) -> Vec<f32> {
    let n = (secs * SR as f64) as usize;
    let mut o = vec![0f32; n];
    let spb = SR as f64 / rate.fps() / 80.0;
    let mut level = 1.0f32;
    let mut pos = 0f64;
    let mut f = start;
    let bcd = |b: &mut [bool; 80], at: usize, len: usize, v: u32| for i in 0..len { b[at + i] = v >> i & 1 == 1 };
    while (pos as usize) < n {
        let tc = rate.timecode(f, drop);
        let d: Vec<u32> = tc.split([':', ';']).map(|s| s.parse().unwrap_or(0)).collect();
        let mut b = [false; 80];
        for (at, v, hi) in [(0usize, d[3], 2usize), (16, d[2], 3), (32, d[1], 3), (48, d[0], 2)] { bcd(&mut b, at, 4, v % 10); bcd(&mut b, at + 8, hi, v / 10) }
        b[10] = drop;
        for (i, c) in "0011111111111101".chars().enumerate() { b[64 + i] = c == '1' }
        for bit in b { let (a, e) = (pos, pos + spb); level = -level; for i in a as usize..(e as usize).min(n) { if bit && i as f64 >= a + spb * 0.5 { o[i] = -level } else { o[i] = level } } if bit { level = -level } pos = e }
        f += 1;
    }
    // band-limit the edges a little
    let mut y = 0f32;
    for v in o.iter_mut() { y += (*v * 0.5 - y) * 0.55; *v = y }
    o
}
fn audio(kind: &str, rate: FrameRate, secs: f64) -> Buf {
    let mut b = Buf::secs(secs);
    match kind {
        "avsync" => for s in 1..secs.ceil() as i64 { let at = rate.from_frame(rate.to_frame_round(Time::from_secs(s as f64))).secs(); let i0 = (at * SR as f64).round() as usize; for i in 0..(0.04 * SR) as usize { let v = (TAU * 1000.0 * i as f32 / SR).sin() * 0.5; b.add(i0 + i, v, v) } },
        "bars" => b.map(|i, _, _| { let v = (TAU * 1000.0 * i as f32 / SR).sin() * db(-20.0); (v, v) }),
        "counter" => {
            let l = if rate.nominal() <= 30 { ltc(rate, 0, secs, rate.is_ntsc() && rate.nominal() == 30) } else { vec![0.0; b.len()] };
            b.map(|i, _, _| { let t = i as f32 / SR; let f = t.fract(); let tick = if f < 0.01 { (TAU * 1500.0 * f).sin() * 0.4 } else { 0.0 }; (l.get(i).copied().unwrap_or(0.0) * 0.5, tick) });
        }
        _ => {}
    }
    b
}
pub struct Spec { pub id: &'static str, pub kind: &'static str, pub rate: &'static str, pub size: (u32, u32), pub secs: f64, pub camera: &'static str }
const fn sp(id: &'static str, kind: &'static str, rate: &'static str, size: (u32, u32), secs: f64, camera: &'static str) -> Spec { Spec { id, kind, rate, size, secs, camera } }
const HD: (u32, u32) = (1920, 1080);
/// The standard set.
pub const SET: &[Spec] = &[
    sp("counter-23.976", "counter", "23.976", HD, 10.0, "rec709_h264"), sp("counter-24", "counter", "24", HD, 10.0, "rec709_h264"), sp("counter-25", "counter", "25", HD, 10.0, "rec709_h264"), sp("counter-29.97", "counter", "29.97", HD, 10.0, "rec709_h264"),
    sp("counter-30", "counter", "30", HD, 10.0, "rec709_h264"), sp("counter-50", "counter", "50", HD, 10.0, "pattern_hevc10"), sp("counter-59.94", "counter", "59.94", HD, 10.0, "pattern_hevc10"), sp("counter-60", "counter", "60", HD, 10.0, "pattern_hevc10"), sp("counter-119.88", "counter", "119.88", HD, 6.0, "pattern_hevc10"), sp("counter-120", "counter", "120", HD, 6.0, "pattern_hevc10"),
    sp("counter-59.94-uhd", "counter", "59.94", (3840, 2160), 5.0, "pattern_hevc10"), sp("counter-24-prores", "counter", "24", HD, 5.0, "pattern_prores"),
    sp("avsync-23.976", "avsync", "23.976", HD, 12.0, "rec709_h264"), sp("avsync-25", "avsync", "25", HD, 12.0, "rec709_h264"), sp("avsync-59.94", "avsync", "59.94", HD, 12.0, "pattern_hevc10"),
    sp("bars-25", "bars", "25", HD, 5.0, "pattern_prores"), sp("resolution-25", "resolution", "25", (3840, 2160), 2.0, "pattern_prores"), sp("gradient-25", "gradient", "25", HD, 6.0, "pattern_prores"), sp("gradient-25-h264", "gradient", "25", HD, 6.0, "rec709_h264"), sp("ramp-25", "ramp", "25", (2048, 1080), 2.0, "pattern_prores"),
];
pub fn write(spec: &Spec, dir: &Path) -> Result<Value> {
    let rate = FrameRate::parse(spec.rate).context("rate")?;
    let p = profile(spec.camera)?;
    let (w, h) = (spec.size.0 as usize, spec.size.1 as usize);
    let frames = (spec.secs * rate.fps()).round() as i64;
    let secs = frames as f64 / rate.fps();
    let path = dir.join(format!("{}.{}", spec.id, p.ext));
    let wav = dir.join(format!("{}.gen.wav", spec.id));
    let a = audio(spec.kind, rate, secs);
    crate::audio::write_wav(&wav, 48000, 2, &a.interleaved())?;
    let pix = match (p.codec.bits(), p.codec.sub()) { (8, _) => "nv12", (_, (2, 2)) => "p010le", _ => "p210le" };
    let v = VideoSpec { w: spec.size.0, h: spec.size.1, rate, bitrate: (p.mbps as f64 * 1e6 * (w * h) as f64 / 2_073_600.0) as u64, timecode: Some(rate.timecode(0, rate.is_ntsc() && rate.nominal() % 30 == 0)), audio: Some(wav.clone()), interlaced: false, no_b: false };
    let mut pipe = Pipe::open(&path, &p, &v, pix)?;
    let still = matches!(spec.kind, "bars" | "resolution" | "ramp").then(|| to_codes(&frame(spec.kind, 0, w, h, rate), w, h, &p));
    for n in 0..frames { pipe.frame(match &still { Some(s) => s.clone(), None => to_codes(&frame(spec.kind, n, w, h, rate), w, h, &p) })? }
    pipe.finish()?;
    let _ = std::fs::remove_file(&wav);
    Ok(json!({ "id": spec.id, "kind": "pattern", "pattern": spec.kind, "file": format!("Patterns/{}", path.file_name().unwrap_or_default().to_string_lossy()), "fps": format!("{}/{}", rate.num, rate.den), "frames": frames, "width": w, "height": h, "codec": p.codec, "bytes": std::fs::metadata(&path)?.len() }))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counter_round_trip() {
        let r = FrameRate::new(30000, 1001);
        for n in [0i64, 1, 123_456] {
            let f = frame("counter", n, 1920, 1080, r);
            assert_eq!(read_counter(1920, |x, y| f[y * 1920 + x][1]), Some(n as u32));
            // survives heavy scaling
            let g = |x: usize, y: usize| f[(y * 4).min(1079) * 1920 + (x * 4).min(1919)][1];
            assert_eq!(read_counter(480, g), Some(n as u32));
        }
        assert_eq!(read_counter(1920, |_, _| 0.5), None);
    }
    #[test]
    fn ltc_has_sync_word_rate() {
        let v = ltc(FrameRate::new(25, 1), 0, 1.0, false);
        let z = v.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
        assert!((2000..4100).contains(&z), "{z}");
    }
}
