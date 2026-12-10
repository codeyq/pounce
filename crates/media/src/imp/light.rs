//! What a photograph saw, in linear light, and a photograph made of such light: a DNG of half floats (LinearRaw), which other programs for photographs open and
//! develop, and which this one develops like any camera RAW.
//! After: Digital Negative Specification 1.7.1.0 (Adobe, 9/2023): tags of chapter 4, chapter 6 (camera colours to XYZ); TIFF Revision 6.0 (sections 2, 15);
//! TIFF Technical Note 3 (Adobe, 4/2005), floating point and its predictor; Exif 2.32, 4.6; Planck's line in u, v: Krystek, Color Research & Application 10 (1985).
use crate::*;
use half::f16;
use pn_model::{Develop, RawSpace};
use rayon::prelude::*;

/// Linear light in Rec.2020; 1.0 is what a sensor that is exposed as its maker means it calls white.
#[derive(Clone, Debug, Default)]
pub struct Light {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f16; 3]>,
    /// From here on a channel of the sensor holds no more.
    pub full: f32,
    /// White balance that it has.
    pub kelvin: f32,
    pub tint: f32,
}
impl Light {
    pub fn at(&self, x: usize, y: usize) -> [f32; 3] {
        self.px[y * self.w + x].map(f16::to_f32)
    }
}
/// The light of a photograph, upright. Of camera RAW as `d` says it, of others by the curve of their colour space (a camera has bent those by a curve of its own).
pub fn light(path: &Path, d: &Develop) -> Result<Light> {
    if !super::raw::is_raw(path) {
        let i = super::image::Picture::open(path).with_context(|| format!("loading {}", path.display()))?.into_image();
        let s = pn_color::space(&i.color_space);
        let m = s.gamut.to(pn_color::Gamut::Rec2020).0.map(|v| v as f32);
        let px = i.px.par_iter().map(|p| {
            let [r, g, b] = [0, 1, 2].map(|k| s.tf.decode(p[k] as f64) as f32 * p[3]);
            [m[0] * r + m[1] * g + m[2] * b, m[3] * r + m[4] * g + m[5] * b, m[6] * r + m[7] * g + m[8] * b].map(|v| f16::from_f32(v.max(0.0)))
        });
        return Ok(Light { w: i.w as usize, h: i.h as usize, px: px.collect(), full: 1.0, kelvin: 6504.0, tint: 0.0 });
    }
    super::raw::Raw::to_develop(path)?.light(&Develop { space: RawSpace::Linear, gamut: Default::default(), ..*d })
}

/// The program that a photograph names which was merged of others.
pub const MERGED: &str = "Pounce merge";
/// What is said of a photograph that is written.
#[derive(Clone, Debug, Default)]
pub struct Dng {
    /// Camera, exposure, lens and date, as `says` has them.
    pub says: std::collections::BTreeMap<String, String>,
    /// What it is ("HDR of 3 photos").
    pub what: String,
    /// What other programs show before they develop it: sRGB.
    pub preview: Option<Image>,
}
/// Rows that are stored together.
const ROWS: usize = 128;
struct Entry {
    tag: u16,
    kind: u16,
    n: u32,
    data: Vec<u8>,
}
fn short(tag: u16, v: &[u16]) -> Entry {
    Entry { tag, kind: 3, n: v.len() as u32, data: v.iter().flat_map(|x| x.to_le_bytes()).collect() }
}
fn long(tag: u16, v: &[u32]) -> Entry {
    Entry { tag, kind: 4, n: v.len() as u32, data: v.iter().flat_map(|x| x.to_le_bytes()).collect() }
}
fn byte(tag: u16, v: &[u8]) -> Entry {
    Entry { tag, kind: 1, n: v.len() as u32, data: v.to_vec() }
}
fn text(tag: u16, v: &str) -> Entry {
    let data: Vec<u8> = v.bytes().filter(|b| *b != 0).chain([0]).collect();
    Entry { tag, kind: 2, n: data.len() as u32, data }
}
/// Fractions with a sign (kind 10) or without one (5).
fn ratio(tag: u16, kind: u16, v: &[f64]) -> Entry {
    let data = v.iter().flat_map(|x| {
        let below = if x.abs() < 1000.0 { 1_000_000.0 } else { 1.0 };
        let above = (x * below).round();
        let above = if kind == 5 { (above as u32).to_le_bytes() } else { (above as i32).to_le_bytes() };
        above.into_iter().chain((below as u32).to_le_bytes())
    });
    Entry { tag, kind, n: v.len() as u32, data: data.collect() }
}
/// A directory that begins at `at`, and what it keeps behind itself.
fn dir(mut e: Vec<Entry>, at: usize) -> Vec<u8> {
    e.sort_by_key(|e| e.tag);
    let mut out = (e.len() as u16).to_le_bytes().to_vec();
    let mut behind: Vec<u8> = vec![];
    let start = at + 2 + e.len() * 12 + 4;
    for e in &e {
        out.extend(e.tag.to_le_bytes());
        out.extend(e.kind.to_le_bytes());
        out.extend(e.n.to_le_bytes());
        if e.data.len() <= 4 {
            let mut d = e.data.clone();
            d.resize(4, 0);
            out.extend(d)
        } else {
            out.extend(((start + behind.len()) as u32).to_le_bytes());
            behind.extend(&e.data);
            behind.resize(behind.len().next_multiple_of(4), 0)
        }
    }
    out.extend([0; 4]);
    out.extend(behind);
    out.resize(out.len().next_multiple_of(4), 0);
    out
}
/// Place of a white in x, y by its temperature and how far it is beside Planck's line, in the units of DNG (a 3000th in u, v of 1960, towards green negative).
fn white(kelvin: f64, tint: f64) -> pn_color::Xy {
    let uv = |t: f64| {
        (
            (0.860117757 + 1.54118254e-4 * t + 1.28641212e-7 * t * t) / (1.0 + 8.42420235e-4 * t + 7.08145163e-7 * t * t),
            (0.317398726 + 4.22806245e-5 * t + 4.20481691e-8 * t * t) / (1.0 - 2.89741816e-5 * t + 1.61456053e-7 * t * t),
        )
    };
    let t = kelvin.clamp(1700.0, 25_000.0);
    let ((u, v), (a, b)) = (uv(t), uv(t * 1.001));
    let (dx, dy) = (a - u, b - v);
    let far = dx.hypot(dy).max(1e-12);
    // (hotter is to the left: across the line, downwards is magenta)
    let (u, v) = (u + dy / far * tint / 3000.0, v - dx / far * tint / 3000.0);
    let s = 2.0 * u - 8.0 * v + 4.0;
    (3.0 * u / s, 2.0 * v / s)
}
fn sensor(m: &[f32; 9], p: &[f16; 3]) -> [f32; 3] {
    let p = p.map(f16::to_f32);
    [0, 3, 6].map(|r| m[r] * p[0] + m[r + 1] * p[1] + m[r + 2] * p[2])
}
/// Rows of the picture as they are stored. (They are not packed: the system's RAW engine reads half floats only so.)
fn strip(l: &Light, rows: std::ops::Range<usize>, m: &[f32; 9]) -> Vec<u8> {
    let one = |v: f32| f16::from_f32(if v > 0.0 { v.min(1.0) } else { 0.0 }).to_le_bytes();
    l.px[rows.start * l.w..rows.end * l.w].iter().flat_map(|p| sensor(m, p).map(one)).flatten().collect()
}
/// What light looks like at a glance, no side longer than 2048. `like`: light of another photograph and the picture that its camera made of it, which says how
/// the camera shows light.
pub fn at_a_glance(l: &Light, like: Option<(&Light, &Image)>) -> Image {
    let k = l.w.max(l.h).div_ceil(2048).max(1);
    let (w, h) = ((l.w / k).max(1), (l.h / k).max(1));
    let curve = like.and_then(|(l, i)| curve(l, i));
    let px = (0..w * h).into_par_iter().map(|i| {
        let c = mean(l, [(i % w * k) as f64, (i / w * k) as f64], k as f64).map(|v| match &curve {
            Some(c) => {
                let at = ((v.max(1e-9).log2() + FROM) * BY).clamp(0.0, (BINS - 1) as f32);
                let i = (at as usize).min(BINS - 2);
                c[i] + (c[i + 1] - c[i]) * (at - i as f32)
            }
            // what is brighter than white comes up to it
            None => pn_color::Transfer::Srgb.encode(if v > 0.6 { 0.6 + 0.4 * (1.0 - (-(v - 0.6) / 0.4).exp()) } else { v } as f64) as f32,
        });
        [c[0], c[1], c[2], 1.0]
    });
    Image { w: w as u32, h: h as u32, px: px.collect(), color_space: "srgb".into() }
}
/// Light of a square of a picture, with the primaries of sRGB.
fn mean(l: &Light, at: [f64; 2], side: f64) -> [f32; 3] {
    static M: std::sync::LazyLock<[f32; 9]> = std::sync::LazyLock::new(|| pn_color::Gamut::Rec2020.to(pn_color::Gamut::Rec709).0.map(|v| v as f32));
    let (x0, y0) = ((at[0] as usize).min(l.w - 1), (at[1] as usize).min(l.h - 1));
    let (x1, y1) = (((at[0] + side).ceil() as usize).clamp(x0 + 1, l.w), ((at[1] + side).ceil() as usize).clamp(y0 + 1, l.h));
    let mut s = [0f32; 3];
    for y in y0..y1 {
        for p in &l.px[y * l.w + x0..y * l.w + x1] {
            (0..3).for_each(|c| s[c] += p[c].to_f32().min(256.0))
        }
    }
    let s = s.map(|v| v / ((x1 - x0) * (y1 - y0)) as f32);
    [0, 3, 6].map(|r| (M[r] * s[0] + M[r + 1] * s[1] + M[r + 2] * s[2]).max(0.0))
}
/// Codes of a camera for light: from 2^-12, four to a stop.
const BINS: usize = 64;
const FROM: f32 = 12.0;
const BY: f32 = 4.0;
fn curve(l: &Light, i: &Image) -> Option<[f32; BINS]> {
    let k = l.w as f64 / i.w.max(1) as f64;
    if i.px.is_empty() || (l.h as f64 / i.h as f64 / k - 1.0).abs() > 0.03 {
        return None;
    }
    let mut of: Vec<Vec<f32>> = vec![vec![]; BINS];
    for y in (0..i.h as usize).step_by(3) {
        for x in (0..i.w as usize).step_by(3) {
            let (v, c) = (mean(l, [x as f64 * k, y as f64 * k], k), i.px[y * i.w as usize + x]);
            for n in 0..3 {
                let at = (v[n].max(1e-9).log2() + FROM) * BY + 0.5;
                if at >= 0.0 && (at as usize) < BINS {
                    of[at as usize].push(c[n])
                }
            }
        }
    }
    let known: Vec<(usize, f32)> = of.iter_mut().enumerate().filter(|b| b.1.len() > 40).map(|(i, b)| { let n = b.len() / 2; (i, *b.select_nth_unstable_by(n, f32::total_cmp).1) }).collect();
    if known.len() < 12 {
        return None;
    }
    let (first, last) = (known[0], known[known.len() - 1]);
    let mut out = [0f32; BINS];
    let mut top = 0f32;
    for (i, o) in out.iter_mut().enumerate() {
        let b = known.iter().find(|k| k.0 >= i);
        let a = known.iter().rev().find(|k| k.0 <= i);
        let v = match (a, b) {
            (Some(a), Some(b)) if a.0 == b.0 => a.1,
            (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (i - a.0) as f32 / (b.0 - a.0) as f32,
            // darker than anything: down to nothing; brighter: up to white within a stop
            (None, _) => first.1 * 2f32.powf((i as f32 - first.0 as f32) / BY),
            (_, None) => last.1 + (1.0 - last.1) * ((i - last.0) as f32 / BY).min(1.0),
        };
        top = top.max(v);
        *o = top
    }
    Some(out)
}
/// Light as a photograph. What is brighter than white is kept.
pub fn dng(l: &Light, d: &Dng) -> Result<Vec<u8>> {
    let mut out = vec![];
    dng_to(l, d, &mut |b| { out.extend_from_slice(b); Ok(()) })?;
    Ok(out)
}
/// The same in pieces, one behind the other: a large one takes no second place in memory.
pub fn dng_to(l: &Light, d: &Dng, write: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let _p = perf::scope("media.encode_dng");
    ensure!(l.w > 0 && l.h > 0 && l.px.len() == l.w * l.h, "the picture is empty");
    ensure!(l.w <= 65_000 && l.h <= 65_000, "{}x{} is larger than a DNG may be", l.w, l.h);
    // what is grey in the picture had the colour of its light for the sensor: so the white balance of the photo is still to be chosen. The colours are of a sensor
    // that tells all of them apart (ACES AP0), and come back as chapter 6 of the specification says it, by Bradford's way from one white to another
    let (rec, ap0) = (pn_color::Gamut::Rec2020, pn_color::Gamut::Ap0);
    let of_sensor = ap0.to_xyz().inverse();
    let w = if l.kelvin > 0.0 { white(l.kelvin as f64, l.tint as f64) } else { rec.white() };
    let n = of_sensor.apply([w.0 / w.1, 1.0, (1.0 - w.0 - w.1) / w.1]);
    let most = n.iter().fold(0f64, |a, b| a.max(*b));
    let n = n.map(|v| v / most);
    let m = of_sensor.mul(&pn_color::bradford(rec.white(), w)).mul(&rec.to_xyz()).0.map(|v| (v / most) as f32);
    let top = l.px.par_chunks(1 << 16).map(|c| c.iter().fold(0f32, |t, p| sensor(&m, p).into_iter().fold(t, |t, v| if v.is_finite() { t.max(v) } else { t }))).reduce(|| 0.0, f32::max);
    let stops = top.max(1e-3).log2().ceil().clamp(0.0, 20.0) as f64;
    let m = m.map(|v| v * 2f32.powf(-stops as f32));
    let strips: Vec<std::ops::Range<usize>> = (0..l.h).step_by(ROWS).map(|y| y..(y + ROWS).min(l.h)).collect();
    let bytes = |r: &std::ops::Range<usize>| r.len() * l.w * 6;
    let said = |k: &str| d.says.get(k).map(String::as_str).unwrap_or("").trim();
    let number = |k: &str| said(k).trim_start_matches("f/").trim_end_matches("mm").trim_end_matches('s').trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0);
    let seconds = match said("shutter").trim_end_matches('s').trim().split_once('/') {
        Some((a, b)) => a.parse::<f64>().ok().zip(b.parse::<f64>().ok()).filter(|x| x.1 > 0.0).map(|x| x.0 / x.1),
        None => number("shutter"),
    };
    let taken = || {
        let mut e = vec![Entry { tag: 36864, kind: 7, n: 4, data: b"0232".to_vec() }];
        e.extend(seconds.map(|t| ratio(33434, 5, &[t])));
        e.extend(number("aperture").map(|v| ratio(33437, 5, &[v])));
        e.extend(number("iso").map(|v| short(34855, &[v.min(65535.0) as u16])));
        e.extend(number("focal_length").map(|v| ratio(37386, 5, &[v])));
        e.extend(Some(said("date")).filter(|v| !v.is_empty()).map(|v| text(36867, v)));
        e.extend(Some(said("lens")).filter(|v| !v.is_empty()).map(|v| text(42036, v)));
        e
    };
    let made;
    let shown = match &d.preview {
        Some(i) => i,
        None => {
            made = at_a_glance(l, None);
            &made
        }
    };
    let jpeg = super::image::encode(shown, ImageFormat::Jpeg, 0.9)?;
    // in this order: what it is (a preview), the light, how it was taken, then the pictures
    let main = |places: &[u32]| {
        vec![
            long(254, &[0]),
            long(256, &[l.w as u32]),
            long(257, &[l.h as u32]),
            short(258, &[16; 3]),
            short(259, &[1]),
            short(262, &[34892]),
            long(273, places),
            short(277, &[3]),
            long(278, &[ROWS as u32]),
            long(279, &strips.iter().map(|s| bytes(s) as u32).collect::<Vec<_>>()),
            short(284, &[1]),
            short(339, &[3; 3]),
            long(50714, &[0; 3]),
            long(50717, &[1; 3]),
        ]
    };
    let model = Some(said("camera.model")).filter(|m| !m.is_empty()).unwrap_or("photograph");
    let head = |sub: u32, exif: u32, at: u32| {
        vec![
            text(271, Some(said("camera.make")).filter(|m| !m.is_empty()).unwrap_or("Pounce")),
            text(272, model),
            short(274, &[1]),
            text(305, if d.what.is_empty() { "Pounce" } else { MERGED }),
            text(270, &d.what),
            long(330, &[sub]),
            long(34665, &[exif]),
            byte(50706, &[1, 4, 0, 0]),
            byte(50707, &[1, 4, 0, 0]),
            // (no camera has these colours: no profile of one is for them)
            text(50708, "Pounce linear light"),
            ratio(50721, 10, &of_sensor.0),
            ratio(50728, 5, &n),
            ratio(50730, 10, &[stops]),
            short(50778, &[21]),
            // the preview
            long(254, &[1]),
            long(256, &[shown.w]),
            long(257, &[shown.h]),
            short(258, &[8; 3]),
            short(259, &[7]),
            short(262, &[6]),
            long(273, &[at]),
            short(277, &[3]),
            long(278, &[shown.h]),
            long(279, &[jpeg.len() as u32]),
            short(284, &[1]),
            long(50970, &[2]),
        ]
    };
    let mut places = vec![0u32; strips.len()];
    let sub = 8 + dir(head(0, 0, 0), 0).len();
    let about = sub + dir(main(&places), 0).len();
    let exif = dir(taken(), about);
    let mut at = about + exif.len();
    let preview = at;
    at += jpeg.len().next_multiple_of(4);
    for (p, s) in places.iter_mut().zip(&strips) {
        *p = u32::try_from(at).map_err(|_| anyhow!("{}x{} is more than 4 GB, which a DNG cannot hold", l.w, l.h))?;
        at += bytes(s).next_multiple_of(4)
    }
    let mut out = b"II\x2a\0\x08\0\0\0".to_vec();
    out.extend(dir(head(sub as u32, about as u32, preview as u32), 8));
    out.extend(dir(main(&places), sub));
    out.extend(exif);
    out.extend(&jpeg);
    out.resize(out.len().next_multiple_of(4), 0);
    write(&out)?;
    for many in strips.chunks(8) {
        for mut s in many.par_iter().map(|s| strip(l, s.clone(), &m)).collect::<Vec<_>>() {
            s.resize(s.len().next_multiple_of(4), 0);
            write(&s)?
        }
    }
    Ok(())
}
