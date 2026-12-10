//! CinemaDNG: films of a sensor, one DNG a frame. The mosaic is read here, uncompressed or of lossless JPEG; the renderer develops it, as it does the mosaic of
//! ProRes RAW. Safe code: every access is checked.
//! After: CinemaDNG Image Data Format Specification 1.1.0.0 (Adobe, 9/2011): tags of 5.7; Digital Negative Specification 1.7.1.0 (Adobe, 9/2023): tags of chapter
//! 4, chapter 5 (raw values to linear ones), chapter 6 (camera colours to XYZ); TIFF Revision 6.0 (sections 2, 14, 15); lossless JPEG: Rec. ITU-T T.81 (09/92),
//! annex H, with the Huffman tables of annexes C and F.
use crate::*;
use pn_color::{Mat3, Xy};

/// What a film of a sensor is called: its codec, and the kind of its files.
pub const CODEC: &str = "cinemadng";
pub const KIND: &str = "CinemaDNG";
pub mod sony;

// ------------------------------------------------------------------ TIFF
const MOST_DIRS: usize = 32;
const MOST_ENTRIES: usize = 1024;
/// Numbers of one tag that are looked at.
const MOST_NUMBERS: usize = 1 << 16;
/// Pieces of one picture.
const MOST_PIECES: usize = 1 << 14;
#[derive(Clone, Copy)]
struct Entry {
    tag: u16,
    kind: u16,
    count: usize,
    at: usize,
}
struct Tiff<'a> {
    d: &'a [u8],
    big: bool,
}
type Dir = Vec<Entry>;
impl Tiff<'_> {
    fn open(d: &[u8]) -> Option<Tiff<'_>> {
        let big = match d.get(..4)? {
            b"II\x2a\0" => false,
            b"MM\0\x2a" => true,
            _ => return None,
        };
        Some(Tiff { d, big })
    }
    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.d.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
    }
    fn u32(&self, at: usize) -> Option<u32> {
        let b = self.d.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    }
    fn dir(&self, at: usize) -> Option<(Dir, usize)> {
        let n = self.u16(at)? as usize;
        if n == 0 || n > MOST_ENTRIES {
            return None;
        }
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let e = at + 2 + i * 12;
            let (tag, kind, count) = (self.u16(e)?, self.u16(e + 2)?, self.u32(e + 4)? as usize);
            let size = match kind {
                1 | 2 | 6 | 7 => 1,
                3 | 8 => 2,
                4 | 9 | 11 | 13 => 4,
                5 | 10 | 12 => 8,
                _ => continue,
            };
            let place = if count.checked_mul(size)? <= 4 { e + 8 } else { self.u32(e + 8)? as usize };
            out.push(Entry { tag, kind, count, at: place });
        }
        Some((out, self.u32(at + 2 + n * 12).unwrap_or(0) as usize))
    }
    /// The first directory and those that it names.
    fn dirs(&self) -> Vec<Dir> {
        let mut out: Vec<Dir> = vec![];
        let mut todo = vec![self.u32(4).unwrap_or(0) as usize];
        let mut seen = vec![];
        while let Some(at) = todo.pop() {
            if at == 0 || out.len() >= MOST_DIRS || seen.contains(&at) {
                continue;
            }
            seen.push(at);
            let Some((d, next)) = self.dir(at) else { continue };
            todo.push(next);
            todo.extend(self.numbers(&d, 330).iter().take(MOST_DIRS).map(|v| *v as usize));
            out.push(d);
        }
        out
    }
    fn entry<'d>(&self, d: &'d Dir, tag: u16) -> Option<&'d Entry> {
        d.iter().find(|e| e.tag == tag)
    }
    /// All the numbers of a tag; none when it is not there, or not whole.
    fn numbers(&self, d: &Dir, tag: u16) -> Vec<f64> {
        let Some(e) = self.entry(d, tag) else { return vec![] };
        let one = |i: usize| -> Option<f64> {
            Some(match e.kind {
                1 | 7 => *self.d.get(e.at.checked_add(i)?)? as f64,
                3 => self.u16(e.at.checked_add(i * 2)?)? as f64,
                4 | 13 => self.u32(e.at.checked_add(i * 4)?)? as f64,
                8 => self.u16(e.at.checked_add(i * 2)?)? as i16 as f64,
                9 => self.u32(e.at.checked_add(i * 4)?)? as i32 as f64,
                5 | 10 => {
                    let (a, b) = (self.u32(e.at.checked_add(i * 8)?)?, self.u32(e.at.checked_add(i * 8 + 4)?)?);
                    let (a, b) = if e.kind == 5 { (a as f64, b as f64) } else { (a as i32 as f64, b as i32 as f64) };
                    if b == 0.0 { return None } else { a / b }
                }
                _ => return None,
            })
        };
        (0..e.count.min(MOST_NUMBERS)).map(one).collect::<Option<Vec<f64>>>().unwrap_or_default()
    }
    fn number(&self, d: &Dir, tag: u16) -> Option<f64> {
        self.numbers(d, tag).first().copied()
    }
    fn text(&self, d: &Dir, tag: u16) -> Option<String> {
        let e = self.entry(d, tag).filter(|e| e.kind == 2)?;
        let t = self.d.get(e.at..e.at.checked_add(e.count.min(256))?)?;
        let t = &t[..t.iter().position(|b| *b == 0).unwrap_or(t.len())];
        let t = String::from_utf8_lossy(t).trim().to_string();
        (!t.is_empty() && !t.chars().any(char::is_control)).then_some(t)
    }
}

/// By the beginning of a file of `len` bytes: it holds more sensor data than it counts, and where which bytes say how many they are. (DJI's Mavic 3 stores rows of 5376 sensels and counts 5280
/// of each; the engine of the system goes by the count and leaves the last rows black.)
pub fn miscounted(d: &[u8], len: u64) -> Option<(usize, [u8; 4])> {
    let t = Tiff::open(d)?;
    t.dirs().iter().find_map(|dir| {
        let n = |tag: u16| t.number(dir, tag);
        // a mosaic (32803) without compression, 16 bits a sensel, in one piece
        let plain = [(262, 32803.0), (259, 1.0), (258, 16.0), (277, 1.0)].iter().all(|(tag, v)| n(*tag) == Some(*v));
        let (from, count) = (t.entry(dir, 273)?, t.entry(dir, 279)?);
        if !plain || from.count != 1 || count.count != 1 || count.kind != 4 {
            return None;
        }
        let (w, h, at, says) = (n(256)? as u64, n(257)? as u64, n(273)? as u64, n(279)? as u64);
        let all = w.checked_mul(h)?.checked_mul(2)?;
        // (most of them are counted: else it is another kind of file)
        let more = says < all && says > all / 10 * 9 && at.checked_add(all)? <= len;
        let all = u32::try_from(all).ok().filter(|_| more)?;
        Some((count.at, if t.big { all.to_be_bytes() } else { all.to_le_bytes() }))
    })
}

// ------------------------------------------------------------------ what a frame says
/// A frame of a film of a sensor.
#[derive(Clone, Debug)]
pub struct Frame {
    /// The sensels that are exposed: in the picture that is stored, and how many.
    active: [usize; 4],
    /// The stored picture.
    stored: (usize, usize),
    /// What is shown, in the exposed sensels.
    pub crop: [f32; 4],
    pub bits: u8,
    pub lossless: bool,
    big: bool,
    /// How wide and high a piece is, and where each of them lies.
    piece: (usize, usize),
    tiled: bool,
    places: Vec<(usize, usize)>,
    /// 0 RGGB, 1 GRBG, 2 GBRG, 3 BGGR
    pub pattern: u8,
    table: Vec<u16>,
    /// Rows and columns of the pattern, and the levels.
    black: (usize, usize, Vec<f64>),
    black_h: Vec<f64>,
    black_v: Vec<f64>,
    white: f64,
    pub rate: Option<FrameRate>,
    pub timecode: Option<[u8; 4]>,
    pub meta: Vec<(&'static str, String)>,
    /// Gains of red, green, blue and of all; balanced sensor to linear Rec.2020; kelvin that it was shot in.
    pub gain: [f32; 4],
    pub matrix: [f32; 9],
    pub kelvin: f32,
}
/// Does a DNG say that it is a frame of a film? (One that does not is a photograph.)
pub fn is_film(p: &std::path::Path) -> bool {
    if file_ext(&p.to_string_lossy()) != "dng" {
        return false;
    }
    // (its directories are read; the picture need not be)
    let Ok(head) = pn_base::bounded::head(p, 1 << 16) else { return false };
    let Some(t) = Tiff::open(&head) else { return false };
    let said = |d: &Dir| t.entry(d, 51043).is_some() || t.entry(d, 51044).is_some();
    if t.u32(4).is_some_and(|at| (at as usize) < head.len()) {
        return t.dir(t.u32(4).unwrap_or(0) as usize).is_some_and(|(d, _)| said(&d));
    }
    // (a directory that lies behind the picture)
    pn_base::bounded::read(p, pn_base::bounded::PICTURE).is_ok_and(|b| Tiff::open(&b).and_then(|t| t.dir(t.u32(4)? as usize).map(|(d, _)| t.entry(&d, 51043).is_some() || t.entry(&d, 51044).is_some())).unwrap_or(false))
}
/// How large what is shown of a frame of a film is; None: it is none.
pub fn size(p: &std::path::Path) -> Option<(u32, u32)> {
    if !is_film(p) {
        return None;
    }
    let head = pn_base::bounded::head(p, 1 << 18).ok()?;
    let of = |d: &[u8]| frame(d).ok().flatten().map(|f| (f.crop[2] as u32, f.crop[3] as u32));
    of(&head).or_else(|| of(&pn_base::bounded::read(p, pn_base::bounded::PICTURE).ok()?))
}
/// What a file says of itself. None: it is a DNG, and one that the system has to develop (of another mosaic, of three samples a place, of lossy JPEG).
pub fn frame(d: &[u8]) -> Result<Option<Frame>> {
    let t = Tiff::open(d).context("it is no DNG")?;
    let dirs = t.dirs();
    let main = dirs.first().context("it has no directory")?;
    let whole = |d: &&Dir| t.number(d, 254).unwrap_or(0.0) == 0.0;
    let Some(raw) = dirs.iter().filter(whole).find(|d| t.number(d, 262) == Some(32803.0)) else { return Ok(None) };
    let int = |tag: u16| t.number(raw, tag).filter(|v| *v >= 0.0 && *v <= 1e9).map(|v| v as usize);
    let (w, h) = (int(256).context("it does not say its width")?, int(257).context("it does not say its height")?);
    ensure!(w > 0 && h > 0 && w <= 16384 && h <= 16384, "{w}x{h} is larger than the 16384 pixels per side the GPU supports");
    let bits = int(258).unwrap_or(16);
    let compression = int(259).unwrap_or(1);
    let square = || {
        let s = t.numbers(raw, 50718);
        s.len() < 2 || (s[0] - s[1]).abs() < 1e-6
    };
    if !(8..=16).contains(&bits) || !matches!(compression, 1 | 7) || int(277).unwrap_or(1) != 1 || int(339).unwrap_or(1) != 1 || int(266).unwrap_or(1) != 1 {
        return Ok(None);
    }
    if int(50711).unwrap_or(1) != 1 || !square() || t.number(main, 274).or(t.number(raw, 274)).unwrap_or(1.0) != 1.0 {
        return Ok(None);
    }
    let Some(pattern) = (t.numbers(raw, 33421) == [2.0, 2.0] || t.entry(raw, 33421).is_none()).then(|| {
        let p = t.numbers(raw, 33422);
        // (which colours the numbers stand for: red, green and blue unless it says other ones)
        let planes = t.numbers(raw, 50710);
        (planes.is_empty() || planes == [0.0, 1.0, 2.0]).then_some(())?;
        [[0., 1., 1., 2.], [1., 0., 2., 1.], [1., 2., 0., 1.], [2., 1., 1., 0.]].iter().position(|q| p == q)
    }).flatten() else {
        return Ok(None);
    };
    // strips (TIFF 6.0, section 3) or tiles (section 15)
    let tiles = t.entry(raw, 324).is_some();
    let (at, len) = if tiles { (324, 325) } else { (273, 279) };
    let piece = if tiles { (int(322).unwrap_or(0), int(323).unwrap_or(0)) } else { (w, int(278).unwrap_or(h).min(h)) };
    ensure!(piece.0 > 0 && piece.1 > 0 && piece.0 <= 1 << 15 && piece.1 <= 1 << 15, "its pieces make no sense");
    let (at, len) = (t.numbers(raw, at), t.numbers(raw, len));
    let many = w.div_ceil(piece.0) * h.div_ceil(piece.1);
    ensure!(many <= MOST_PIECES && at.len() >= many && len.len() >= many, "some of its pieces are missing");
    let places = (0..many).map(|i| (at[i] as usize, len[i] as usize)).collect();
    let active: Vec<usize> = t.numbers(raw, 50829).iter().map(|v| v.max(0.0) as usize).collect();
    let active = match active[..] {
        [top, left, bottom, right] if top < bottom && left < right && bottom <= h && right <= w => [left, top, right - left, bottom - top],
        _ => [0, 0, w, h],
    };
    let (aw, ah) = (active[2] as f64, active[3] as f64);
    let two = |tag: u16| t.numbers(raw, tag).try_into().ok().map(|v: [f64; 2]| v);
    let o = two(50719).filter(|o| o[0] >= 0.0 && o[1] >= 0.0 && o[0] < aw && o[1] < ah).unwrap_or([0.0; 2]);
    let s = two(50720).filter(|s| s[0] >= 1.0 && s[1] >= 1.0).unwrap_or([aw, ah]);
    let crop = [o[0], o[1], s[0].min(aw - o[0]).floor(), s[1].min(ah - o[1]).floor()].map(|v| v as f32);
    let rep = t.numbers(raw, 50713);
    let rep = if rep.len() == 2 && (1.0..=64.0).contains(&rep[0]) && (1.0..=64.0).contains(&rep[1]) { (rep[0] as usize, rep[1] as usize) } else { (1, 1) };
    let mut black = t.numbers(raw, 50714);
    if black.len() < rep.0 * rep.1 {
        black = vec![black.first().copied().unwrap_or(0.0); rep.0 * rep.1];
    }
    let table: Vec<u16> = t.numbers(raw, 50712).iter().map(|v| v.clamp(0.0, 65535.0) as u16).collect();
    let white = t.number(raw, 50717).filter(|v| *v > 0.0).unwrap_or(((1u32 << bits) - 1) as f64);
    let most = black.iter().fold(0.0f64, |m, v| m.max(*v));
    ensure!(white > most, "its white ({white}) is not above its black ({most})");
    let delta = |tag: u16, n: usize| Some(t.numbers(raw, tag)).filter(|v| v.len() == n && v.iter().any(|x| *x != 0.0)).unwrap_or_default();
    let rate = t.number(main, 51044).filter(|v| *v > 0.5 && *v < 1000.0).and_then(FrameRate::from_f64);
    let timecode = t.entry(main, 51043).filter(|e| e.kind == 1 && e.count >= 8).and_then(|e| d.get(e.at..e.at.checked_add(4)?)).and_then(|b| b.try_into().ok());
    let mut meta: Vec<(&'static str, String)> = vec![];
    for (key, tag) in [("camera.make", 271), ("camera.model", 272), ("encoder", 305), ("date", 306), ("reel", 51081), ("camera.label", 51105)] {
        if let Some(v) = t.text(main, tag) {
            meta.push((key, v))
        }
    }
    let exif = t.number(main, 34665).and_then(|at| t.dir(at as usize)).map(|x| x.0).unwrap_or_default();
    let said = |tag: u16| t.number(&exif, tag).or(t.number(main, tag)).filter(|v| *v > 0.0 && v.is_finite());
    if let Some(v) = said(34855) {
        meta.push(("iso", format!("{v}")))
    }
    if let Some(v) = said(33434) {
        meta.push(("shutter", super::image::exposed(v)))
    }
    if let Some(v) = said(33437) {
        meta.push(("aperture", format!("f/{}", super::image::plain(v, 2))))
    }
    if let Some(v) = said(51058) {
        meta.push(("t_stop", format!("T{}", super::image::plain(v, 2))))
    }
    if let Some(v) = said(37386) {
        meta.push(("focal_length", format!("{} mm", super::image::plain(v, 2))))
    }
    let c = colour(&t, main);
    let exposure = t.number(main, 50730).filter(|v| v.abs() <= 8.0).unwrap_or(0.0);
    let green = 1.0 / c.neutral[1];
    Ok(Some(Frame {
        active,
        stored: (w, h),
        crop,
        bits: bits as u8,
        lossless: compression == 7,
        big: t.big,
        piece,
        tiled: tiles,
        places,
        pattern: pattern as u8,
        table,
        black: (rep.0, rep.1, black),
        black_h: delta(50715, active[2]),
        black_v: delta(50716, active[3]),
        white,
        rate,
        timecode,
        meta,
        // (the renderer balances red and blue against green)
        gain: [(c.neutral[1] / c.neutral[0]) as f32, 1.0, (c.neutral[1] / c.neutral[2]) as f32, (green * exposure.exp2()) as f32],
        matrix: c.matrix.0.map(|v| v as f32),
        kelvin: c.kelvin as f32,
    }))
}

// ------------------------------------------------------------------ colour (DNG, chapter 6)
struct Colour {
    /// The neutral of the recording, its largest channel 1.
    neutral: [f64; 3],
    /// Balanced sensor to linear Rec.2020.
    matrix: Mat3,
    kelvin: f64,
}
/// Colour temperature of an illuminant of a calibration, by the numbers of EXIF's LightSource (CIPA DC-008, 4.6.5): daylight, tungsten, flash, the D series
/// (their temperatures: CIE 15) and illuminant A.
fn illuminant(n: f64) -> Option<f64> {
    Some(match n as u32 {
        1 | 4 | 9 | 20 => 5503.0,
        2 | 14 => 4150.0,
        3 | 17 => 2856.0,
        10 | 21 => 6504.0,
        11 | 22 => 7504.0,
        12 => 6430.0,
        13 | 23 => 5003.0,
        15 => 3450.0,
        24 => 3200.0,
        _ => return None,
    })
}
/// McCamy (1992): the temperature of a chromaticity near the line of the colours of light.
fn cct((x, y): Xy) -> f64 {
    let n = (x - 0.3320) / (0.1858 - y);
    (449.0 * n * n * n + 3525.0 * n * n + 6823.3 * n + 5520.33).clamp(1500.0, 30000.0)
}
const D50: Xy = (0.3457, 0.3585);
fn diag(v: [f64; 3]) -> Mat3 {
    Mat3([v[0], 0., 0., 0., v[1], 0., 0., 0., v[2]])
}
fn sound(m: &Mat3) -> bool {
    let a = &m.0;
    let det = a[0] * (a[4] * a[8] - a[5] * a[7]) - a[1] * (a[3] * a[8] - a[5] * a[6]) + a[2] * (a[3] * a[7] - a[4] * a[6]);
    a.iter().all(|v| v.is_finite()) && det.abs() > 1e-9
}
fn colour(t: &Tiff, main: &Dir) -> Colour {
    let mat = |tag: u16| -> Option<Mat3> { t.numbers(main, tag).try_into().ok().map(Mat3).filter(sound) };
    let rec = pn_color::Gamut::Rec2020.to_xyz().inverse();
    let neutral: Option<[f64; 3]> = t.numbers(main, 50728).try_into().ok().filter(|n: &[f64; 3]| n.iter().all(|v| *v > 1e-4 && *v < 1e4));
    let one = [1.0; 3];
    let Some(cm1) = mat(50721) else {
        // nothing is said of its colours: they are taken for those of the screen, balanced
        let n = neutral.unwrap_or(one);
        let m = n.iter().fold(0.0f64, |m, v| m.max(*v));
        return Colour { neutral: n.map(|v| v / m), matrix: pn_color::Gamut::Rec709.to(pn_color::Gamut::Rec2020), kelvin: 0.0 };
    };
    let ab = diag(t.numbers(main, 50727).try_into().ok().filter(|v: &[f64; 3]| v.iter().all(|x| *x > 0.0)).unwrap_or(one));
    let id = diag(one);
    let sets = [(cm1, mat(50723).unwrap_or(id), mat(50964), t.number(main, 50778).and_then(illuminant))];
    let second = mat(50722).map(|m| (m, mat(50724).unwrap_or(id), mat(50965), t.number(main, 50779).and_then(illuminant)));
    // how much of the second set a temperature has: by the inverse of the temperatures
    let share = |k: f64| match (&second, sets[0].3, second.as_ref().and_then(|s| s.3)) {
        (Some(_), Some(a), Some(b)) if (a - b).abs() > 1.0 => ((1.0 / k - 1.0 / a) / (1.0 / b - 1.0 / a)).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let mix = |a: &Mat3, b: Option<&Mat3>, f: f64| match b {
        Some(b) => Mat3(std::array::from_fn(|i| a.0[i] * (1.0 - f) + b.0[i] * f)),
        None => *a,
    };
    let at = |white: Xy| {
        let f = share(cct(white));
        let cm = mix(&sets[0].0, second.as_ref().map(|s| &s.0), f);
        let abcc = ab.mul(&mix(&sets[0].1, second.as_ref().map(|s| &s.1), f));
        let fm = match (&sets[0].2, second.as_ref().map(|s| &s.2)) {
            (Some(a), Some(Some(b))) => Some(mix(a, Some(b), f)),
            (Some(a), _) => Some(*a),
            _ => None,
        };
        (abcc, abcc.mul(&cm), fm)
    };
    let xyz = |w: Xy| [w.0 / w.1, 1.0, (1.0 - w.0 - w.1) / w.1];
    let (white, neutral) = match (neutral, &t.numbers(main, 50729)[..]) {
        (Some(n), _) => {
            let mut w = D50;
            for _ in 0..30 {
                let m = at(w).1;
                if !sound(&m) {
                    break;
                }
                let v = m.inverse().apply(n);
                let s = v[0] + v[1] + v[2];
                let new = if s > 1e-9 && v[1] > 0.0 { (v[0] / s, v[1] / s) } else { break };
                let moved = (new.0 - w.0).abs() + (new.1 - w.1).abs();
                w = new;
                if moved < 1e-8 {
                    break;
                }
            }
            (w, n)
        }
        (None, [x, y]) if *x > 0.05 && *y > 0.05 && x + y < 1.0 => ((*x, *y), at((*x, *y)).1.apply(xyz((*x, *y)))),
        _ => (D50, at(D50).1.apply(xyz(D50))),
    };
    let n = neutral.map(|v| v.max(1e-4));
    let most = n.iter().fold(0.0f64, |m, v| m.max(*v));
    let n = n.map(|v| v / most);
    let (abcc, to_camera, fm) = at(white);
    let d50 = match fm.filter(|_| sound(&abcc)) {
        Some(fm) => {
            let inv = abcc.inverse();
            let reference = inv.apply(n).map(|v| if v.abs() > 1e-9 { 1.0 / v } else { 1.0 });
            fm.mul(&diag(reference)).mul(&inv)
        }
        None if sound(&to_camera) => pn_color::bradford(white, D50).mul(&to_camera.inverse()),
        None => return Colour { neutral: n, matrix: pn_color::Gamut::Rec709.to(pn_color::Gamut::Rec2020), kelvin: 0.0 },
    };
    let m = rec.mul(&pn_color::bradford(D50, (0.3127, 0.3290))).mul(&d50).mul(&diag(n));
    // what is neutral is as bright as it is (without a forward matrix nothing else says how bright that is)
    let y = pn_color::Gamut::Rec2020.to_xyz().apply(m.apply(one))[1];
    let m = if y > 1e-6 { Mat3(m.0.map(|v| v / y)) } else { m };
    Colour { neutral: n, matrix: m, kelvin: cct(white) }
}

// ------------------------------------------------------------------ the mosaic
/// Code that stands for black where there is one: what noise takes below it is kept (DNG, chapter 5, Clipping).
const FOOT: f64 = 4096.0;
impl Frame {
    /// Black and white in the codes of the mosaic, of 65535.
    pub fn levels(&self) -> [f32; 2] {
        [(self.foot() / 65535.0) as f32, 1.0]
    }
    fn foot(&self) -> f64 {
        if self.black.2.iter().any(|v| *v > 0.0) || !self.black_h.is_empty() || !self.black_v.is_empty() { FOOT } else { 0.0 }
    }
    pub fn size(&self) -> (u32, u32) {
        (self.active[2] as u32, self.active[3] as u32)
    }
    /// What codes become: black is where `levels` says, white 65535. One table for every place of the pattern of blacks.
    fn codes(&self) -> Vec<Vec<u16>> {
        let most = self.black.2.iter().fold(0.0f64, |m, v| m.max(*v));
        let extra = |v: &[f64]| v.iter().fold(0.0f64, |m, x| m.max(*x));
        let foot = self.foot();
        let scale = (65535.0 - foot) / (self.white - most - extra(&self.black_h) - extra(&self.black_v)).max(1.0);
        let n = if self.table.is_empty() { 1usize << self.bits } else { 1 << 16 };
        self.black.2.iter().map(|b| (0..n).map(|c| {
            let v = if self.table.is_empty() { c as f64 } else { self.table[c.min(self.table.len() - 1)] as f64 };
            ((v - b) * scale + foot).round().clamp(0.0, 65535.0) as u16
        }).collect()).collect()
    }
    /// The exposed sensels, in 16 bits, row by row: `to` is so many bytes a row.
    pub fn mosaic(&self, d: &[u8], to: &mut [u8], row: usize) -> Result<()> {
        let (w, h) = self.stored;
        let [_, top, aw, ah] = self.active;
        ensure!(row >= aw * 2 && to.len() >= row * ah, "no room");
        let codes = self.codes();
        let across = w.div_ceil(self.piece.0);
        // rows of pieces beside each other, each with its rows of the mosaic
        let mut jobs: Vec<(usize, &mut [u8])> = vec![];
        let mut rest = to;
        for r in 0..h.div_ceil(self.piece.1) {
            let (a, b) = ((r * self.piece.1).max(top), ((r + 1) * self.piece.1).min(top + ah));
            if a < b {
                let (mine, more) = rest.split_at_mut((b - a) * row);
                rest = more;
                jobs.push((r, mine));
            }
        }
        let many = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
        let work = parking_lot::Mutex::new((jobs, Ok(())));
        let one = || loop {
            let Some((r, mine)) = ({
                let mut g = work.lock();
                if g.1.is_err() { None } else { g.0.pop() }
            }) else { return };
            for c in 0..across {
                if let Err(e) = self.piece(d, r * across + c, (r, c), &codes, mine, row) {
                    work.lock().1 = Err(e);
                    return;
                }
            }
        };
        if h.div_ceil(self.piece.1) == 1 || w * h < 1 << 18 {
            one()
        } else {
            std::thread::scope(|s| (0..many).for_each(|_| drop(s.spawn(one))));
        }
        work.into_inner().1
    }
    /// One piece, as far as it is exposed.
    fn piece(&self, d: &[u8], i: usize, (r, c): (usize, usize), codes: &[Vec<u16>], to: &mut [u8], row: usize) -> Result<()> {
        let (w, h) = self.stored;
        let [left, top, aw, ah] = self.active;
        let (pw, ph) = self.piece;
        let (at, len) = self.places[i];
        let bytes = d.get(at..at.saturating_add(len)).context("it ends before its picture does")?;
        // (a strip is as high as there are rows; a tile is always whole)
        let rows = if self.tiled { ph } else { ph.min(h - r * ph) };
        let (x0, y0) = (c * pw, r * ph);
        let (xa, xb) = (x0.max(left), (x0 + pw).min(left + aw).min(w));
        let (ya, yb) = (y0.max(top), (y0 + rows).min(top + ah).min(h));
        if xa >= xb || ya >= yb {
            return Ok(());
        }
        let samples;
        let stride;
        match (self.lossless, self.bits) {
            (true, _) => {
                samples = lossless(bytes, pw * rows)?;
                stride = pw;
            }
            (false, bits) => {
                // rows begin on a byte (TIFF 6.0, section 8: FillOrder 1, the first sample in the high bits); 16 bits in the order of the file
                let long = (pw * bits as usize).div_ceil(8);
                ensure!(bytes.len() >= long * rows, "it ends before its picture does");
                let mut v = vec![0u16; pw * rows];
                for y in 0..rows {
                    let (from, out) = (&bytes[y * long..][..long], &mut v[y * pw..][..pw]);
                    match bits {
                        8 => out.iter_mut().zip(from).for_each(|(o, b)| *o = *b as u16),
                        16 => {
                            let big = self.big;
                            out.iter_mut().zip(from.as_chunks::<2>().0).for_each(|(o, b)| *o = if big { u16::from_be_bytes(*b) } else { u16::from_le_bytes(*b) })
                        }
                        12 => {
                            for (o, b) in out.chunks_mut(2).zip(from.chunks(3)) {
                                o[0] = (b[0] as u16) << 4 | (b[1] as u16) >> 4;
                                if let (Some(o), Some(c)) = (o.get_mut(1), b.get(2)) {
                                    *o = (b[1] as u16 & 15) << 8 | *c as u16
                                }
                            }
                        }
                        _ => {
                            let (mut acc, mut have, mut at) = (0u32, 0u32, 0usize);
                            for o in out {
                                while have < bits as u32 {
                                    acc = acc << 8 | from[at] as u32;
                                    (have, at) = (have + 8, at + 1);
                                }
                                have -= bits as u32;
                                *o = (acc >> have) as u16;
                                acc &= (1 << have) - 1;
                            }
                        }
                    }
                }
                samples = v;
                stride = pw;
            }
        }
        // the first row of this slice is the first exposed row of the piece
        let first = y0.max(top);
        let (rr, rc) = (self.black.0, self.black.1);
        let slow = !self.black_h.is_empty() || !self.black_v.is_empty();
        let most = self.black.2.iter().fold(0.0f64, |m, v| m.max(*v));
        let extra = |v: &[f64]| v.iter().fold(0.0f64, |m, x| m.max(*x));
        let scale = (65535.0 - self.foot()) / (self.white - most - extra(&self.black_h) - extra(&self.black_v)).max(1.0);
        for y in ya..yb {
            let from = &samples[(y - y0) * stride + (xa - x0)..][..xb - xa];
            let out = &mut to[(y - first) * row + (xa - left) * 2..][..(xb - xa) * 2];
            let line = &codes[(y - top) % rr * rc..][..rc];
            let last = line[0].len() - 1;
            if rc == 1 && !slow {
                let t = &line[0];
                out.as_chunks_mut::<2>().0.iter_mut().zip(from).for_each(|(o, v)| *o = t[(*v as usize).min(last)].to_ne_bytes());
                continue;
            }
            for (k, (o, v)) in out.as_chunks_mut::<2>().0.iter_mut().zip(from).enumerate() {
                let x = xa - left + k;
                let mut c = line[x % rc][(*v as usize).min(last)];
                if slow {
                    let more = self.black_h.get(x).copied().unwrap_or(0.0) + self.black_v.get(y - top).copied().unwrap_or(0.0);
                    c = (c as f64 - more * scale).round().clamp(0.0, 65535.0) as u16
                }
                *o = c.to_ne_bytes()
            }
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ lossless JPEG (T.81, annex H)
/// Lengths of codes and what they stand for, by the next 16 bits: `(length << 8) | category`; 0: no code begins so.
type Codes = Vec<u16>;
fn huffman(d: &[u8]) -> Option<(usize, Codes, usize)> {
    let class = *d.first()?;
    let counts = d.get(1..17)?;
    let n: usize = counts.iter().map(|c| *c as usize).sum();
    let values = d.get(17..17 + n)?;
    let mut t = vec![0u16; 1 << 16];
    // (annex C: codes of a length follow each other, those of the next begin at twice that)
    let (mut code, mut k) = (0u32, 0usize);
    for (l, c) in counts.iter().enumerate() {
        let l = l as u32 + 1;
        for _ in 0..*c {
            let from = code << (16 - l);
            let to = (code + 1) << (16 - l);
            if to > 1 << 16 || values[k] > 16 {
                return None;
            }
            t[from as usize..to as usize].fill((l as u16) << 8 | values[k] as u16);
            (code, k) = (code + 1, k + 1);
        }
        code <<= 1;
    }
    Some((class as usize, t, 17 + n))
}
struct Bits<'a> {
    d: &'a [u8],
    at: usize,
    acc: u64,
    have: u32,
    /// Bits that are not there: beyond a marker, or the end.
    past: u32,
}
impl Bits<'_> {
    #[inline]
    fn fill(&mut self) {
        while self.have <= 48 {
            let b = match self.d.get(self.at) {
                // a zero after 255 is none of the data; anything else is a marker (T.81, B.1.1.5)
                Some(255) => match self.d.get(self.at + 1) {
                    Some(0) => {
                        self.at += 2;
                        255
                    }
                    _ => {
                        self.past += 8;
                        0
                    }
                },
                Some(b) => {
                    self.at += 1;
                    *b
                }
                None => {
                    self.past += 8;
                    0
                }
            };
            self.acc = self.acc << 8 | b as u64;
            self.have += 8;
        }
    }
    #[inline]
    fn diff(&mut self, t: &Codes) -> Option<i32> {
        if self.have < 32 {
            self.fill();
        }
        let c = t[(self.acc >> (self.have - 16)) as u16 as usize];
        let (len, cat) = ((c >> 8) as u32, (c & 255) as u32);
        if len == 0 {
            return None;
        }
        self.have -= len;
        // (H.1.2.2: category 16 is 32768, and no bits follow)
        Some(match cat {
            0 => 0,
            16 => 32768,
            n => {
                let v = (self.acc >> (self.have - n)) as u32 & ((1 << n) - 1);
                self.have -= n;
                if v < 1 << (n - 1) { v as i32 - (1 << n) + 1 } else { v as i32 }
            }
        })
    }
    fn whole(&self) -> bool {
        self.have >= self.past
    }
}
/// The samples of a piece, one after the other; their number is what matters, not the shape that the JPEG has (DNG, chapter 2, Compression).
fn lossless(d: &[u8], want: usize) -> Result<Vec<u16>> {
    ensure!(d.starts_with(&[0xff, 0xd8]), "a piece of it is no JPEG");
    let mut at = 2;
    let mut tables: [Option<Codes>; 4] = Default::default();
    let mut shape: Option<(usize, usize, u32, Vec<u8>)> = None;
    let mut every = 0usize;
    let short = "a piece of it is cut short";
    loop {
        ensure!(d.get(at) == Some(&0xff), "a piece of it is damaged");
        let m = *d.get(at + 1).context(short)?;
        at += 2;
        if m == 0xff {
            at -= 1;
            continue;
        }
        let n = u16::from_be_bytes(d.get(at..at + 2).context(short)?.try_into()?) as usize;
        ensure!(n >= 2, "a piece of it is damaged");
        let body = d.get(at + 2..at + n).context(short)?;
        at += n;
        match m {
            0xc3 => {
                let [p, a, b, c, e, nf, rest @ ..] = body else { bail!(short) };
                let (h, w, nf) = (u16::from_be_bytes([*a, *b]) as usize, u16::from_be_bytes([*c, *e]) as usize, *nf as usize);
                ensure!((2..=16).contains(p) && (1..=4).contains(&nf) && rest.len() >= nf * 3 && w > 0 && h > 0, "a piece of it is damaged");
                // a component every place: none of them is sampled more seldom
                ensure!((0..nf).all(|i| rest[i * 3 + 1] == 0x11), "a JPEG of it has components of several sizes");
                shape = Some((w, h, *p as u32, (0..nf).map(|i| rest[i * 3]).collect()));
            }
            0xc4 => {
                let mut b = body;
                while !b.is_empty() {
                    let (class, t, n) = huffman(b).context("a code table of it is damaged")?;
                    ensure!(class < 4, "a code table of it is damaged");
                    tables[class] = Some(t);
                    b = &b[n..];
                }
            }
            0xdd => every = u16::from_be_bytes(body.get(..2).context(short)?.try_into()?) as usize,
            0xda => {
                let (w, h, bits, ids) = shape.context("a piece of it is damaged")?;
                let nf = ids.len();
                ensure!(body.first() == Some(&(nf as u8)) && body.len() >= 4 + nf * 2, "a piece of it is damaged");
                let of = |c: usize| body[2 + c * 2] as usize >> 4;
                let t: Vec<&Codes> = (0..nf).map(|c| tables.get(of(c)).and_then(Option::as_ref)).collect::<Option<_>>().context("a piece of it has no code table")?;
                let (predictor, shift) = (body[1 + nf * 2], (body[3 + nf * 2] & 15) as u32);
                ensure!((1..=7).contains(&predictor) && shift < bits, "a piece of it is damaged");
                // a sample is one bit at least
                let n = w * nf * h;
                ensure!(n >= want && n <= want.saturating_add(w * nf) && n / 8 <= d.len(), "a piece of it has another size than it says");
                return scan(&d[at..], (w, h), nf, &t, predictor, bits - shift, shift, every);
            }
            0xc0..=0xc2 | 0xc5..=0xcb | 0xcd..=0xcf => bail!("a piece of it is a JPEG that is not lossless"),
            0xd9 => bail!(short),
            _ => {}
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn scan(d: &[u8], (w, h): (usize, usize), nf: usize, t: &[&Codes], predictor: u8, bits: u32, shift: u32, every: usize) -> Result<Vec<u16>> {
    let long = w * nf;
    let mut out = vec![0u16; long * h];
    let mut b = Bits { d, at: 0, acc: 0, have: 0, past: 0 };
    let start = 1i32 << (bits - 1);
    let bad = || anyhow!("a piece of it is damaged");
    // (an interval begins with a row, where there are any: B.2.4.4 and H.1.1)
    ensure!(every == 0 || every.is_multiple_of(w), "a piece of it begins anew within a row");
    let rows = if every == 0 { h } else { every / w };
    for y in 0..h {
        let fresh = y % rows == 0;
        if fresh && y > 0 {
            // to the next marker
            ensure!(b.whole(), "a piece of it is cut short");
            let m = d.get(b.at..b.at + 2).filter(|m| m[0] == 255 && (0xd0..=0xd7).contains(&m[1]));
            ensure!(m.is_some(), "a piece of it is damaged");
            b = Bits { d, at: b.at + 2, acc: 0, have: 0, past: 0 };
        }
        let (before, line) = out.split_at_mut(y * long);
        let above = if y > 0 { &before[(y - 1) * long..] } else { &[][..] };
        let line = &mut line[..long];
        for c in 0..nf {
            let p = if fresh { start } else { above[c] as i32 };
            line[c] = (p + b.diff(t[c]).ok_or_else(bad)?) as u16;
        }
        if fresh || predictor == 1 {
            if nf == 2 {
                let (ta, tb) = (t[0], t[1]);
                let (mut x, mut z) = (line[0] as i32, line[1] as i32);
                for q in line[2..].as_chunks_mut::<2>().0 {
                    x = (x + b.diff(ta).ok_or_else(bad)?) as u16 as i32;
                    z = (z + b.diff(tb).ok_or_else(bad)?) as u16 as i32;
                    *q = [x as u16, z as u16];
                }
            } else {
                for k in nf..long {
                    line[k] = (line[k - nf] as i32 + b.diff(t[k % nf]).ok_or_else(bad)?) as u16
                }
            }
        } else {
            for k in nf..long {
                let (a, u, l) = (line[k - nf] as i32, above[k] as i32, above[k - nf] as i32);
                // (table H.1)
                let p = match predictor {
                    2 => u,
                    3 => l,
                    4 => a + u - l,
                    5 => a + ((u - l) >> 1),
                    6 => u + ((a - l) >> 1),
                    _ => (a + u) >> 1,
                };
                line[k] = (p + b.diff(t[k % nf]).ok_or_else(bad)?) as u16;
            }
        }
        ensure!(b.whole(), "a piece of it is cut short");
    }
    if shift > 0 {
        out.iter_mut().for_each(|v| *v <<= shift)
    }
    Ok(out)
}
#[cfg(test)]
mod tests;
