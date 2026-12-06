//! Camera profiles of the DNG format (Adobe Digital Negative Specification 1.7, chapter 6): how the colours of a camera are to look. A file of its own (.dcp), or what a DNG
//! holds of itself. A profile is laid out as TIFF is; its tables turn hues, saturation and light in ProPhoto RGB, and a curve makes the picture.
//!
//! Pounce gets the light of a camera from the RAW engine, which has turned its colours into those of the world already. A profile is therefore made a table (`Lut`) from
//! that light to a finished picture. Of its matrices only the difference is used that its forward matrix makes to its plain colour matrix: the profile that a file holds of
//! itself has had its matrices in the engine.
use crate::drt::Tonescale;
use crate::matrix::{D65, Mat3, Xy, bradford, cct_xy, rgb_to_xyz, white_xyz};
use crate::space::space;
use crate::{Lut, Transfer};
use pn_base::*;

/// Space of the codes that its table is fed with, and of those that it makes.
pub const INPUT: &str = "davinci-intermediate";
pub const OUTPUT: &str = "display-p3";
const D50: Xy = (0.3457, 0.3585);
/// ProPhoto RGB (ISO 22028-2, ROMM RGB): primaries about the white of D50.
const PROPHOTO: [Xy; 3] = [(0.7347, 0.2653), (0.1596, 0.8404), (0.0366, 0.0001)];

/// Hue, saturation and value: what becomes of them by where they are.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Divisions of hue, saturation and value.
    pub n: [usize; 3],
    /// Degrees of hue, factors of saturation and value; saturation is the innermost, then hue, then value.
    pub v: Vec<[f32; 3]>,
}
/// What a profile has for one kind of light.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Light {
    pub kelvin: f64,
    /// Camera colours of XYZ.
    pub colour: Option<Mat3>,
    /// XYZ (D50) of camera colours in balance.
    pub forward: Option<Mat3>,
    pub table: Option<Table>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub name: String,
    pub copyright: String,
    /// The camera that it is for, as a DNG names it.
    pub camera: String,
    /// One or two, the warmer light first.
    pub lights: Vec<Light>,
    pub look: Option<Table>,
    /// Linear: what a level becomes.
    pub curve: Vec<[f64; 2]>,
    /// Stops.
    pub offset: f64,
    /// Values of the tables are those of sRGB, not linear: of `Light::table`, of `look`.
    pub coded: [bool; 2],
    /// Its tones are made for a picture whose places were lightened first, by a map that the file holds (ProfileGainTableMap): a telephone's. Without it they are too dark.
    pub local: bool,
}
/// Light of a photo that says none.
pub const KELVIN: f64 = 5500.0;
/// Whether a file is taken for a camera profile by its name.
pub fn is(path: &str) -> bool {
    matches!(file_ext(path).as_str(), "dcp" | "dng")
}
/// The table of a profile for photos of a light; of a DNG that of the profile that it has of itself.
pub fn table(path: &std::path::Path, kelvin: f64) -> Result<Lut> {
    Ok(Profile::open(path)?.lut(kelvin, file_ext(&path.to_string_lossy()) == "dng"))
}

/// Whether a DNG holds a tone curve (ProfileToneCurve): its first directory is looked at, nothing else.
pub fn holds_curve(path: &std::path::Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok((f, _)) = pn_base::bounded::open(path) else { return false };
    let read = |at: u64, n: usize| -> Option<Vec<u8>> {
        let (mut b, mut f) = (vec![0; n], &f);
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut b).ok()?;
        Some(b)
    };
    curve_in(&read)
}
fn curve_in(read: From) -> bool {
    let Some(head) = read(0, 8) else { return false };
    let o = match &head[..2] {
        b"II" => Order(false),
        b"MM" => Order(true),
        _ => return false,
    };
    let Some(at) = o.n32(&head[4..]).map(u64::from) else { return false };
    let Some(n) = read(at, 2).and_then(|b| o.n16(&b)) else { return false };
    // (a curve is two points at least)
    read(at + 2, n as usize * 12).is_some_and(|rows| rows.chunks_exact(12).any(|e| o.n16(e) == Some(50940) && o.n32(&e[4..]).is_some_and(|c| c >= 4)))
}

// ------------------------------------------------------------------ the file
/// Bytes of a file from a place, as many as were asked for.
type From<'a> = &'a dyn Fn(u64, usize) -> Option<Vec<u8>>;
/// Numbers as a file has them.
#[derive(Clone, Copy)]
struct Order(bool);
impl Order {
    fn n16(self, b: &[u8]) -> Option<u16> {
        let b = b.get(..2)?.try_into().ok()?;
        Some(if self.0 { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
    }
    fn n32(self, b: &[u8]) -> Option<u32> {
        let b = b.get(..4)?.try_into().ok()?;
        Some(if self.0 { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    }
    fn numbers(self, f: &Field) -> Vec<f64> {
        let step = |n: usize, one: &dyn Fn(&[u8]) -> Option<f64>| f.1.chunks_exact(n).filter_map(one).collect();
        match f.0 {
            1 | 7 => f.1.iter().map(|b| *b as f64).collect(),
            3 => step(2, &|b| self.n16(b).map(f64::from)),
            4 | 13 => step(4, &|b| self.n32(b).map(f64::from)),
            11 => step(4, &|b| self.n32(b).map(|b| f32::from_bits(b) as f64)),
            5 => step(8, &|b| Some(self.n32(b)? as f64 / self.n32(&b[4..])? as f64)),
            10 => step(8, &|b| Some(self.n32(b)? as i32 as f64 / self.n32(&b[4..])? as i32 as f64)),
            _ => vec![],
        }
    }
}
/// Type and bytes.
type Field = (u16, Vec<u8>);
/// Tags that are read.
fn ours(tag: u16) -> bool {
    matches!(tag, 330 | 50708 | 50721 | 50722 | 50778 | 50779 | 50936..=50940 | 50942 | 50964 | 50965 | 50981 | 50982 | 51107..=51109)
}
/// The longest field of a profile that is read.
const MOST: usize = 64 << 20;
fn directory(read: From, o: Order, at: u64) -> Option<Vec<(u16, Field)>> {
    let n = o.n16(&read(at, 2)?)? as usize;
    let rows = read(at + 2, n * 12)?;
    Some(rows.chunks_exact(12).filter_map(|e| {
        let (tag, kind, count) = (o.n16(e)?, o.n16(&e[2..])?, o.n32(&e[4..])? as usize);
        let size = match kind { 1 | 2 | 6 | 7 => 1, 3 | 8 => 2, 4 | 9 | 11 | 13 => 4, 5 | 10 | 12 => 8, _ => return None };
        if matches!(tag, 52525 | 52544) {
            return Some((tag, (kind, vec![])));
        }
        let len = count.checked_mul(size).filter(|l| ours(tag) && *l <= MOST)?;
        let data = if len <= 4 { e[8..8 + len].to_vec() } else { read(o.n32(&e[8..])? as u64, len)? };
        Some((tag, (kind, data)))
    }).collect())
}
fn text(f: &Field) -> String {
    String::from_utf8_lossy(&f.1).trim_end_matches('\0').trim().to_string()
}
/// Kelvin of a kind of light by the numbers of EXIF (LightSource).
fn kelvin(light: f64) -> f64 {
    match light as u32 {
        3 | 17 => 2856.0,
        24 => 3200.0,
        15 => 3450.0,
        2 | 14 => 4150.0,
        13 | 18 | 23 => 5000.0,
        1 | 4 | 9 | 20 => 5500.0,
        12 | 19 => 6500.0,
        11 | 22 => 7500.0,
        _ => 6500.0,
    }
}
impl Profile {
    /// A .dcp, or what a DNG has of a profile. The error says what it lacks.
    pub fn open(path: &std::path::Path) -> Result<Profile> {
        use std::io::{Read, Seek, SeekFrom};
        let (f, size) = pn_base::bounded::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        let read = |at: u64, n: usize| -> Option<Vec<u8>> {
            let mut b = vec![0; Some(n).filter(|n| at.checked_add(*n as u64).is_some_and(|e| e <= size))?];
            let mut f = &f;
            f.seek(SeekFrom::Start(at)).ok()?;
            f.read_exact(&mut b).ok()?;
            Some(b)
        };
        let mut p = Profile::of(&read)?;
        if p.name.is_empty() {
            p.name = file_stem(&path.to_string_lossy()).to_string()
        }
        Ok(p)
    }
    pub fn read(raw: &[u8]) -> Result<Profile> {
        Profile::of(&|at, n| Some(raw.get(at as usize..(at as usize).checked_add(n)?)?.to_vec()))
    }
    fn of(read: From) -> Result<Profile> {
        let head = read(0, 8).context("this is no camera profile")?;
        let t = match &head[..2] {
            b"II" => Order(false),
            b"MM" => Order(true),
            _ => bail!("this is no camera profile"),
        };
        // (a profile by itself is told from a picture by this number)
        ensure!(matches!(t.n16(&head[2..]), Some(0x4352 | 42)), "this is no camera profile");
        let d = t.n32(&head[4..]).and_then(|at| directory(read, t, at as u64)).context("the camera profile is damaged")?;
        let of = |tag: u16| d.iter().find(|e| e.0 == tag).map(|e| &e.1);
        let num = |tag: u16| of(tag).map(|f| t.numbers(f)).unwrap_or_default();
        let says = |tag: u16| of(tag).map(text).unwrap_or_default();
        let matrix = |tag: u16| -> Option<Mat3> {
            let m: [f64; 9] = num(tag).try_into().ok()?;
            let m = Mat3(m);
            (m.0.iter().all(|v| v.is_finite()) && m.inverse().0.iter().all(|v| v.is_finite())).then_some(m)
        };
        let table = |dims: u16, data: u16| -> Result<Option<Table>> {
            let (n, v) = (num(dims), num(data));
            if n.is_empty() || v.is_empty() {
                return Ok(None);
            }
            let n = [n[0] as usize, n.get(1).map_or(0, |x| *x as usize), n.get(2).map_or(1, |x| *x as usize)];
            ensure!(n[0] >= 1 && n[1] >= 2 && n[2] >= 1 && n.iter().all(|x| *x <= 4096) && v.len() == n[0] * n[1] * n[2] * 3 && v.iter().all(|x| x.is_finite()), "a table of the camera profile is damaged");
            Ok(Some(Table { n, v: v.chunks(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect() }))
        };
        let one = |light: u16, colour: u16, forward: u16, data: u16| -> Result<Light> {
            Ok(Light { kelvin: kelvin(num(light).first().copied().unwrap_or(21.0)), colour: matrix(colour), forward: matrix(forward), table: table(50937, data)? })
        };
        let mut lights = vec![one(50778, 50721, 50964, 50938)?];
        if of(50722).is_some() || of(50939).is_some() || of(50965).is_some() {
            let second = one(50779, 50722, 50965, 50939)?;
            if (second.kelvin - lights[0].kelvin).abs() > 1.0 {
                lights.push(second)
            }
        }
        lights.sort_by(|a, b| a.kelvin.total_cmp(&b.kelvin));
        let curve: Vec<[f64; 2]> = num(50940).chunks_exact(2).map(|p| [p[0], p[1]]).collect();
        ensure!(curve.iter().flatten().all(|v| v.is_finite()) && curve.windows(2).all(|w| w[0][0] < w[1][0]), "the tone curve of the camera profile is damaged");
        let coded = [51107, 51108].map(|k| num(k).first().is_some_and(|v| *v == 1.0));
        // (the map lies with the picture that it is for; its own bytes are not read)
        let has_map = |d: &[(u16, Field)]| d.iter().any(|e| matches!(e.0, 52525 | 52544));
        let local = has_map(&d) || num(330).iter().take(8).any(|at| directory(read, t, *at as u64).is_some_and(|d| has_map(&d)));
        let p = Profile { local, name: says(50936), copyright: says(50942), camera: says(50708), lights, look: table(50981, 50982)?, curve, offset: num(51109).first().copied().filter(|v| v.is_finite()).unwrap_or(0.0).clamp(-8.0, 8.0), coded };
        ensure!(p.look.is_some() || !p.curve.is_empty() || p.lights.iter().any(|l| l.table.is_some() || l.colour.is_some()), "the file holds no camera profile");
        Ok(p)
    }
    /// It does something to the picture that its matrices do not.
    pub fn looks(&self) -> bool {
        !self.local && (self.look.is_some() || !self.curve.is_empty() || self.lights.iter().any(|l| l.table.is_some()))
    }
    /// How much of the cooler light counts (evenly in mired, as the specification has it).
    fn cool(&self, kelvin: f64) -> f64 {
        match &self.lights[..] {
            [a, b] => ((1.0 / a.kelvin - 1.0 / kelvin.max(1.0)) / (1.0 / a.kelvin - 1.0 / b.kelvin)).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }
    fn mixed(&self, k: f64, f: impl Fn(&Light) -> Option<Mat3>) -> Option<Mat3> {
        match &self.lights[..] {
            [a, b] => match (f(a), f(b)) {
                (Some(x), Some(y)) => Some(Mat3(std::array::from_fn(|i| x.0[i] + (y.0[i] - x.0[i]) * k))),
                (x, y) => x.or(y),
            },
            l => f(l.first()?),
        }
    }
    /// What the forward matrix makes of colours (XYZ, D50) that the plain matrix of the camera made.
    fn forward(&self, kelvin: f64) -> Mat3 {
        let k = self.cool(kelvin);
        let (Some(c), Some(f)) = (self.mixed(k, |l| l.colour), self.mixed(k, |l| l.forward)) else { return Mat3::ID };
        let white = cct_xy(kelvin);
        let n = c.apply(white_xyz(white));
        if n.iter().any(|v| *v < 1e-3) {
            return Mat3::ID;
        }
        f.mul(&Mat3::diag(1.0 / n[0], 1.0 / n[1], 1.0 / n[2])).mul(&c).mul(&bradford(D50, white))
    }
    /// The table from light (`INPUT`) to a picture (`OUTPUT`) for a photo of this light.
    pub fn lut(&self, kelvin: f64, own: bool) -> Lut {
        let to = space(INPUT);
        let pro = rgb_to_xyz(PROPHOTO[0], PROPHOTO[1], PROPHOTO[2], D50);
        let matrix = if own { Mat3::ID } else { self.forward(kelvin) };
        // light of the engine -> XYZ about D65 -> about D50 -> as the profile has it -> ProPhoto
        let enter = pro.inverse().mul(&matrix).mul(&bradford(D65, D50)).mul(&to.gamut.to_xyz());
        let leave = space(OUTPUT).gamut.to_xyz().inverse().mul(&bradford(D50, D65)).mul(&pro);
        let k = self.cool(kelvin);
        let tables: Vec<(&Table, f64)> = match &self.lights[..] {
            [a, b] => match (&a.table, &b.table) {
                (Some(x), Some(y)) if x.n == y.n => vec![(x, 1.0 - k), (y, k)],
                (Some(x), _) | (_, Some(x)) => vec![(x, 1.0)],
                _ => vec![],
            },
            l => l.iter().filter_map(|l| Some((l.table.as_ref()?, 1.0))).collect(),
        };
        let curve = Curve::of(&self.curve);
        let gain = self.offset.exp2();
        let out = space(OUTPUT);
        let luma = out.gamut.luma();
        // white of a photo is 1, and a sensor holds two stops above it at most
        let (white, top) = (to.tf.encode(1.0) as f32, to.tf.encode(4.0 / gain.min(1.0)) as f32);
        // most of the table is below white: what is above it is only a little of a picture
        let place = |c: f32| if c < white { c / white * BELOW } else { BELOW + (c - white) / (top - white) * (1.0 - BELOW) };
        let code = |p: f32| if p < BELOW { p / BELOW * white } else { white + (p - BELOW) / (1.0 - BELOW) * (top - white) };
        let one = |v: [f32; 3]| -> [f32; 3] {
            let l = v.map(|x| to.tf.decode(code(x) as f64));
            let mut c = enter.apply(l).map(|x| x.max(0.0));
            if !tables.is_empty() {
                c = turned(c, &tables, self.coded[0])
            }
            c = c.map(|x| x * gain);
            if let Some(t) = &self.look {
                c = turned(c, &[(t, 1.0)], self.coded[1])
            }
            let c = leave.apply(curve.apply(below_white(c)));
            inside(c, luma).map(|x| out.tf.encode(x) as f32)
        };
        let mut l = Lut { title: self.name.clone(), n: SIDE, table: cube(SIDE, &one), ..Default::default() };
        const ROWS: usize = 1024;
        l.shaper = (0..ROWS).map(|i| [place(i as f32 / (ROWS - 1) as f32 * top); 3]).collect();
        l.shaper_max = [top; 3];
        l
    }
}
/// Points on a side of the table.
const SIDE: usize = 97;
const BELOW: f32 = 0.9;
/// A cube by slices on several threads.
fn cube(n: usize, f: &(dyn Fn([f32; 3]) -> [f32; 3] + Sync)) -> Vec<[f32; 3]> {
    let s = (n - 1) as f32;
    let rows = n.div_ceil(std::thread::available_parallelism().map_or(4, |t| t.get()).clamp(1, 8));
    let mut out = vec![[0f32; 3]; n * n * n];
    std::thread::scope(|t| {
        for (i, part) in out.chunks_mut(n * n * rows).enumerate() {
            t.spawn(move || {
                for (j, v) in part.iter_mut().enumerate() {
                    *v = f([(j % n) as f32 / s, (j / n % n) as f32 / s, (i * rows + j / (n * n)) as f32 / s])
                }
            });
        }
    });
    out
}
fn hsv(c: [f64; 3]) -> [f64; 3] {
    let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = hi - lo;
    if d <= 1e-12 {
        return [0.0, 0.0, hi];
    }
    let h = if hi == c[0] { (c[1] - c[2]) / d } else if hi == c[1] { 2.0 + (c[2] - c[0]) / d } else { 4.0 + (c[0] - c[1]) / d };
    [(h / 6.0).rem_euclid(1.0), d / hi, hi]
}
fn rgb([h, s, v]: [f64; 3]) -> [f64; 3] {
    let k = |n: f64| { let x = (n + h * 6.0).rem_euclid(6.0); v - v * s * x.min(4.0 - x).clamp(0.0, 1.0) };
    [k(5.0), k(3.0), k(1.0)]
}
impl Table {
    /// Between its places: hue goes round, saturation and value end.
    fn at(&self, h: f64, s: f64, v: f64) -> [f64; 3] {
        let [nh, ns, nv] = self.n;
        let place = |x: f64, n: usize| { let p = x.clamp(0.0, 1.0) * (n - 1) as f64; let i = (p as usize).min(n.saturating_sub(2)); (i, (i + 1).min(n - 1), p - i as f64) };
        let p = h.rem_euclid(1.0) * nh as f64;
        let (h0, hf) = (p as usize % nh, p.fract());
        let h1 = (h0 + 1) % nh;
        let ((s0, s1, sf), (v0, v1, vf)) = (place(s, ns), place(v, nv));
        let at = |v: usize, h: usize, s: usize| self.v[(v * nh + h) * ns + s];
        let mut o = [0.0; 3];
        for (vi, vw) in [(v0, 1.0 - vf), (v1, vf)] {
            for (hi, hw) in [(h0, 1.0 - hf), (h1, hf)] {
                for (si, sw) in [(s0, 1.0 - sf), (s1, sf)] {
                    let (x, w) = (at(vi, hi, si), vw * hw * sw);
                    (0..3).for_each(|i| o[i] += x[i] as f64 * w)
                }
            }
        }
        o
    }
}
/// A colour by a table, or by two that are mixed. `coded`: its values are those of sRGB.
fn turned(c: [f64; 3], tables: &[(&Table, f64)], coded: bool) -> [f64; 3] {
    let [h, s, v] = hsv(c);
    let srgb = Transfer::Srgb;
    let seen = if coded { srgb.encode(v.min(1.0)) } else { v };
    let mut m = [0.0; 3];
    for (t, w) in tables {
        let x = t.at(h, s, seen);
        (0..3).for_each(|i| m[i] += x[i] * w)
    }
    // (above white a value goes on as it was)
    let v = if coded && v <= 1.0 { srgb.decode((seen * m[2]).clamp(0.0, 1.0)) } else { v * m[2] };
    rgb([h + m[0] / 360.0, (s * m[1]).clamp(0.0, 1.0), v.max(0.0)])
}
/// What is brighter than white comes up to it, with its colour: a curve of a profile ends there.
fn below_white(c: [f64; 3]) -> [f64; 3] {
    const FROM: f64 = 0.85;
    let m = c[0].max(c[1]).max(c[2]);
    if m <= FROM {
        return c;
    }
    let k = (1.0 - (1.0 - FROM) * (-(m - FROM) / (1.0 - FROM)).exp()) / m;
    c.map(|v| v * k)
}
/// The tone curve, by which the brightest and the darkest of three values go; the third keeps its place between them, so that no hue turns.
struct Curve(Vec<f64>);
impl Curve {
    const N: usize = 4096;
    fn of(p: &[[f64; 2]]) -> Curve {
        // a profile without one leaves the tones to who reads it: Pounce's own rendering, of grey
        let own = Tonescale::new(100.0).clip(1.0);
        let white = own.fwd(1.0);
        let spline = Spline::of(p);
        Curve((0..=Curve::N).map(|i| {
            // (even in the root: there is much between the shadows)
            let x = (i as f64 / Curve::N as f64).powi(2);
            if p.len() < 2 { (own.fwd(x) / white).clamp(0.0, 1.0) } else { spline.at(x).clamp(0.0, 1.0) }
        }).collect())
    }
    fn at(&self, x: f64) -> f64 {
        let p = x.clamp(0.0, 1.0).sqrt() * Curve::N as f64;
        let i = (p as usize).min(Curve::N - 1);
        self.0[i] + (self.0[i + 1] - self.0[i]) * (p - i as f64)
    }
    fn apply(&self, c: [f64; 3]) -> [f64; 3] {
        let c = c.map(|v| v.min(1.0));
        let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let (a, b) = (self.at(hi), self.at(lo));
        let k = if hi - lo > 1e-12 { (a - b) / (hi - lo) } else { 0.0 };
        c.map(|v| b + (v - lo) * k)
    }
}
/// A cubic spline without bend at its ends.
struct Spline<'a>(&'a [[f64; 2]], Vec<f64>);
impl Spline<'_> {
    fn of(p: &[[f64; 2]]) -> Spline<'_> {
        let n = p.len();
        let (mut m, mut u) = (vec![0.0; n], vec![0.0; n]);
        for i in 1..n.saturating_sub(1) {
            let (a, b) = (p[i][0] - p[i - 1][0], p[i + 1][0] - p[i][0]);
            let s = a / (a + b);
            let q = s * m[i - 1] + 2.0;
            m[i] = (s - 1.0) / q;
            u[i] = (6.0 * ((p[i + 1][1] - p[i][1]) / b - (p[i][1] - p[i - 1][1]) / a) / (a + b) - s * u[i - 1]) / q
        }
        for i in (0..n.saturating_sub(1)).rev() {
            m[i] = m[i] * m[i + 1] + u[i]
        }
        Spline(p, m)
    }
    fn at(&self, x: f64) -> f64 {
        let p = self.0;
        let Some(i) = p.windows(2).position(|w| x <= w[1][0]) else { return p.last().map_or(x, |l| l[1]) };
        if x <= p[0][0] {
            return p[0][1];
        }
        let h = p[i + 1][0] - p[i][0];
        let (a, b) = ((p[i + 1][0] - x) / h, (x - p[i][0]) / h);
        a * p[i][1] + b * p[i + 1][1] + ((a * a * a - a) * self.1[i] + (b * b * b - b) * self.1[i + 1]) * h * h / 6.0
    }
}
/// What a display cannot show comes towards grey until it can, with its light and hue.
fn inside(c: [f64; 3], luma: [f64; 3]) -> [f64; 3] {
    let y = (0..3).map(|i| c[i] * luma[i]).sum::<f64>().clamp(0.0, 1.0);
    let k = c.iter().fold(1.0f64, |k, v| if *v < 0.0 { k.min(y / (y - v)) } else if *v > 1.0 { k.min((1.0 - y) / (v - y)) } else { k });
    c.map(|v| (y + (v - y) * k).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::Gamut;
    /// What says that a DNG holds a tone curve is found without reading it.
    #[test]
    fn a_curve_is_found() {
        let has = |b: Vec<u8>| curve_in(&|at, n| Some(b.get(at as usize..(at as usize).checked_add(n)?)?.to_vec()));
        assert_eq!((has(file(&[(50721, 10, vec![0; 72]), (50940, 11, floats(&LINE))])), has(file(&[(50721, 10, vec![0; 72])])), has(b"II*".to_vec())), (true, false, false));
    }
    /// A profile as a file: (tag, type, count, bytes).
    fn file(fields: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
        let mut dir = fields.to_vec();
        dir.sort_by_key(|f| f.0);
        let size = |k: u16| match k { 2 => 1, 3 => 2, 4 | 11 => 4, _ => 8 };
        let mut out = b"IIRC\x08\0\0\0".to_vec();
        out.extend((dir.len() as u16).to_le_bytes());
        let mut at = 8 + 2 + dir.len() * 12 + 4;
        let mut blob: Vec<u8> = vec![];
        for (tag, kind, data) in &dir {
            out.extend(tag.to_le_bytes());
            out.extend(kind.to_le_bytes());
            out.extend(((data.len() / size(*kind)) as u32).to_le_bytes());
            if data.len() <= 4 {
                out.extend(data);
                out.resize(out.len() + 4 - data.len(), 0)
            } else {
                out.extend((at as u32).to_le_bytes());
                at += data.len();
                blob.extend(data)
            }
        }
        out.extend([0; 4]);
        out.extend(blob);
        out
    }
    fn floats(v: &[f32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }
    fn ratios(v: &[f64]) -> Vec<u8> {
        v.iter().flat_map(|x| [(x * 1e4).round() as i32, 10_000]).flat_map(i32::to_le_bytes).collect()
    }
    fn longs(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }
    const LINE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
    /// Light of Rec.709 through a profile, as a display shows it: linear again.
    fn seen(p: &Profile, kelvin: f64, c: [f64; 3]) -> [f64; 3] {
        let (i, o) = (space(INPUT), space(OUTPUT));
        let v = Gamut::Rec709.to(i.gamut).apply(c).map(|x| i.tf.encode(x) as f32);
        let l = p.lut(kelvin, false).sample(v).map(|x| o.tf.decode(x as f64));
        o.gamut.to(Gamut::Rec709).apply(l)
    }
    fn near(a: [f64; 3], b: [f64; 3], by: f64) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < by)
    }
    #[test]
    fn a_profile_that_does_nothing_shows_the_light() {
        let p = Profile::read(&file(&[(50936, 2, b"Plain\0".to_vec()), (50940, 11, floats(&LINE))])).unwrap();
        assert_eq!((p.name.as_str(), p.looks()), ("Plain", true));
        for c in [[0.18; 3], [0.5, 0.2, 0.1], [0.05, 0.3, 0.6], [0.8; 3], [0.01, 0.012, 0.02]] {
            let s = seen(&p, 5500.0, c);
            assert!(near(s, c, 0.004), "{c:?}: {s:?}");
        }
        // what is brighter than white is told apart, and keeps its colour
        let [a, b] = [1.0, 1.4].map(|v| seen(&p, 5500.0, [v * 0.8, v * 0.9, v]));
        assert!(a[2] > 0.9 && b[2] > a[2] + 0.02 && b[2] <= 1.02 && b[0] < b[2] - 0.12, "{a:?} {b:?}");
        // a map of places that the file holds: the profile says nothing without it
        let p = Profile::read(&file(&[(52525, 7, vec![0; 40]), (50940, 11, floats(&LINE))])).unwrap();
        assert!(p.local && !p.looks());
    }
    #[test]
    fn tables_turn_hues_and_a_curve_makes_tones() {
        // every hue by 30 degrees at full saturation, half of it at none; values stay
        let mut t = vec![];
        for _ in 0..6 {
            t.extend([0.0f32, 1.0, 1.0, 30.0, 1.0, 1.0])
        }
        let dims = longs(&[6, 2, 1]);
        let with = |tag: (u16, u16)| Profile::read(&file(&[(50721, 10, ratios(&[1., 0., 0., 0., 1., 0., 0., 0., 1.])), (tag.0, 4, dims.clone()), (tag.1, 11, floats(&t)), (50940, 11, floats(&LINE))])).unwrap();
        for p in [with((50937, 50938)), with((50981, 50982))] {
            // red of ProPhoto half way to yellow: it loses no light of its brightest part
            let pro = rgb_to_xyz(PROPHOTO[0], PROPHOTO[1], PROPHOTO[2], D50);
            let to = |c: [f64; 3]| Gamut::Rec709.to_xyz().inverse().mul(&bradford(D50, D65)).mul(&pro).apply(c);
            let (from, into) = (to([0.5, 0.35, 0.35]), to([0.5, 0.35 + 0.15 * 0.15, 0.35]));
            let s = seen(&p, 5500.0, from);
            assert!(near(s, into, 0.006), "{s:?} {into:?}");
            assert!(near(seen(&p, 5500.0, [0.3; 3]), [0.3; 3], 0.003), "a grey has no hue");
        }
        // twice as light in the middle
        let p = Profile::read(&file(&[(50940, 11, floats(&[0.0, 0.0, 0.2, 0.4, 1.0, 1.0]))])).unwrap();
        let s = seen(&p, 5500.0, [0.2; 3]);
        assert!(near(s, [0.4; 3], 0.01), "{s:?}");
    }
    #[test]
    fn two_lights_are_mixed_by_the_temperature() {
        let table = |sat: f32| (0..6).flat_map(|_| [0.0f32, sat, 1.0, 0.0, sat, 1.0]).collect::<Vec<_>>();
        let p = Profile::read(&file(&[(50778, 3, vec![21, 0]), (50779, 3, vec![17, 0]), (50721, 10, ratios(&[1., 0., 0., 0., 1., 0., 0., 0., 1.])), (50722, 10, ratios(&[1., 0., 0., 0., 1., 0., 0., 0., 1.])), (50937, 4, longs(&[6, 2, 1])), (50938, 11, floats(&table(1.0))), (50939, 11, floats(&table(0.0))), (50940, 11, floats(&LINE))])).unwrap();
        let c = [0.5, 0.2, 0.2];
        let chroma = |k: f64| { let s = seen(&p, k, c); s[0] - s[2] };
        assert!(chroma(2856.0) < 0.06 && chroma(6500.0) > 0.28, "{} {}", chroma(2856.0), chroma(6500.0));
        let mid = chroma(2.0 / (1.0 / 2856.0 + 1.0 / 6500.0));
        assert!(mid > 0.13 && mid < 0.22, "{mid}");
    }
    /// The forward matrix says what becomes of balanced camera colours; white stays white.
    #[test]
    fn a_forward_matrix_is_heard() {
        let xyz = Gamut::Rec709.to_xyz();
        let cam = xyz.inverse();
        // as the plain matrix says it, about D50
        let plain = bradford(D65, D50).mul(&xyz);
        let p = |f: &Mat3| Profile::read(&file(&[(50778, 3, vec![21, 0]), (50721, 10, ratios(&cam.0)), (50964, 10, ratios(&f.0)), (50940, 11, floats(&LINE))])).unwrap();
        let c = [0.4, 0.15, 0.1];
        let s = seen(&p(&plain), 6500.0, c);
        assert!(near(s, c, 0.006), "{s:?}");
        // less colour: each part a little of the others
        let dull = plain.mul(&Mat3([0.8, 0.1, 0.1, 0.1, 0.8, 0.1, 0.1, 0.1, 0.8]));
        let s = seen(&p(&dull), 6500.0, c);
        assert!(near(s, [0.345, 0.17, 0.135], 0.008), "{s:?}");
        assert!(near(seen(&p(&dull), 6500.0, [0.5; 3]), [0.5; 3], 0.004));
    }
    #[test]
    fn what_is_damaged_says_so() {
        let whole = file(&[(50981, 4, longs(&[6, 2, 1])), (50982, 11, floats(&[1.0; 36])), (50940, 11, floats(&LINE))]);
        assert!(Profile::read(&whole).is_ok());
        for n in [0, 3, 9, 20, 60, whole.len() - 8] {
            assert!(Profile::read(&whole[..n]).is_err() || n > 60, "{n}");
        }
        assert!(Profile::read(&file(&[(50981, 4, longs(&[6, 2, 1])), (50982, 11, floats(&[1.0; 12]))])).is_err(), "too short a table");
        assert!(Profile::read(&file(&[(50940, 11, floats(&[0.5, 0.0, 0.2, 1.0]))])).is_err(), "a curve that goes back");
        assert!(Profile::read(b"not a profile").is_err());
    }
}
