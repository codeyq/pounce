//! What a recording says of how its camera turned: gyroscope readings or orientations, the time its rows take, its focal length, its lens.
//!
//! Sony `rtmd`, DJI `djmd`, GoPro `gpmd`, Insta360 trailers, `camm` tracks of telephones (Google's Camera Motion Metadata specification) and `.gcsv` logs
//! beside the file. Numbers of tags, messages and records, and how they are scaled, are those of telemetry-parser (MIT or Apache 2.0,
//! github.com/AdrianEddy/telemetry-parser) and of the GPMF documentation of GoPro (MIT or Apache 2.0, github.com/gopro/gpmf-parser); both are in
//! THIRD-PARTY-LICENSES.
//!
//! Nothing is guessed: what a file does not say is `None`. How exactly the clock of the sensor and that of the pictures agree, and which way the sensor
//! lies in the camera, is for the one who uses this to see in the pictures (`pn_vision::gyro`).
use crate::bytes::*;
use crate::vendor::{Pb, pb, pb_fields};
use crate::*;

/// Turning of a camera over time. Times are seconds on the clock of the media (`Track::start` and edit lists applied).
#[derive(Clone, Debug, Default)]
pub struct Turning {
    /// "Sony", "DJI", "GoPro", "Insta360", "CAMM", "gcsv".
    pub from: &'static str,
    /// Readings of the gyroscope, radians a second around the axes of the sensor (counter-clockwise, seen from where they point to).
    pub gyro: Vec<(f64, [f64; 3])>,
    /// Orientations as unit quaternions (w, x, y, z), where the camera has worked them out itself. Then there are no readings.
    pub turned: Vec<(f64, [f64; 4])>,
    /// How the sensor lies in the camera, as far as the file says: camera = axes * sensor (x right, y down, z forward).
    pub axes: Option<[[f64; 3]; 3]>,
    /// Seconds from the presentation time of a frame to the middle of its exposure.
    pub middle: f64,
    /// Seconds from the first to the last row; negative: from the last to the first.
    pub readout: Option<f64>,
    /// Focal length in heights of the picture over time.
    pub focal: Vec<(f64, f64)>,
    /// The angle `a` from the axis lies `f * (a + k0 a^3 + k1 a^5 + k2 a^7 + k3 a^9)` from the middle of the picture. None: a pinhole, as far as is known.
    pub lens: Option<[f64; 4]>,
    /// The readings have times of the same clock as the frames; otherwise only their distance from each other is known.
    pub same_clock: bool,
    /// The camera says that it has steadied the pictures itself.
    pub steadied: bool,
}
impl Turning {
    pub fn is_empty(&self) -> bool {
        self.gyro.len() < 2 && self.turned.len() < 2
    }
    /// First and last time there is a reading for.
    pub fn span(&self) -> Option<(f64, f64)> {
        let (a, b) = match self.turned.is_empty() {
            true => (self.gyro.first()?.0, self.gyro.last()?.0),
            false => (self.turned.first()?.0, self.turned.last()?.0),
        };
        Some((a, b))
    }
}

/// Whether a file seems to have something that `turning` reads, and whose it is. Reads nothing but what opening has read.
pub fn says_turning(c: &Container) -> Option<&'static str> {
    c.tracks.iter().find_map(|t| match &t.fourcc {
        b"rtmd" => Some("Sony"),
        b"djmd" => Some("DJI"),
        b"gpmd" => Some("GoPro"),
        b"camm" => Some("CAMM"),
        _ => None,
    })
    .or_else(|| c.meta.get("camera.make").is_some_and(|m| m == "Insta360").then_some("Insta360"))
}
/// How the camera turned between two times, with what lies a second around them. None: the file has no such data.
pub fn turning(c: &Container, path: &Path, from: f64, to: f64) -> Result<Option<Turning>> {
    let (from, to) = (from - 1.0, to + 1.0);
    let of = |cc: &[u8; 4]| c.tracks.iter().find(|t| t.fourcc == *cc);
    let mut found = if let Some(t) = of(b"rtmd") {
        sony(c, t, from, to)?
    } else if let Some(t) = of(b"djmd") {
        dji(c, t, from, to)?
    } else if let Some(t) = of(b"gpmd") {
        gopro(c, t, from, to)?
    } else if let Some(t) = of(b"camm") {
        camm(c, t, from, to)?
    } else if c.meta.get("camera.make").is_some_and(|m| m == "Insta360") {
        insta360(c)?
    } else {
        None
    };
    if found.as_ref().is_none_or(Turning::is_empty) {
        found = beside(path)?
    }
    let Some(mut t) = found.filter(|t| !t.is_empty()) else { return Ok(None) };
    let near = |x: &f64| (from..=to).contains(x);
    if t.same_clock {
        t.gyro.retain(|g| near(&g.0));
        t.turned.retain(|g| near(&g.0))
    }
    t.gyro.retain(|g| g.0.is_finite() && g.1.iter().all(|v| v.is_finite()));
    t.turned.retain(|g| g.0.is_finite() && g.1.iter().all(|v| v.is_finite()));
    t.gyro.sort_by(|a, b| a.0.total_cmp(&b.0));
    t.turned.sort_by(|a, b| a.0.total_cmp(&b.0));
    t.gyro.dedup_by(|b, a| b.0 - a.0 < 1e-7);
    t.turned.dedup_by(|b, a| b.0 - a.0 < 1e-7);
    Ok(Some(t).filter(|t| !t.is_empty()))
}
/// Samples of a track that reach into a stretch of time: (begin, duration, bytes), in order.
fn samples<'a>(c: &'a Container, t: &'a Track, from: f64, to: f64) -> impl Iterator<Item = Result<(f64, f64, Vec<u8>)>> + 'a {
    let scale = t.timescale.max(1) as f64;
    let start = t.start.secs();
    t.samples.iter().filter_map(move |s| {
        let (at, dur) = (start + s.pts as f64 / scale, s.dur as f64 / scale);
        (at + dur >= from && at <= to && s.size > 0 && s.size < 1 << 24).then(|| Ok((at, dur, c.read_sample(t, s)?)))
    })
}
/// The axes of a sensor, as three letters name them: for X, Y and Z of the common frame of telemetry-parser the axis of the sensor, small letters turned
/// round. That frame, measured in the pictures of real recordings (samples of github.com/gopro/gpmf-parser; `COMMON`): its x is up, its y left, its z backward.
fn axes(letters: &str) -> Option<[[f64; 3]; 3]> {
    let l = letters.as_bytes().first_chunk::<3>()?;
    let row = |c: u8| -> Option<[f64; 3]> {
        let i = (c.to_ascii_uppercase()).checked_sub(b'X').filter(|i| *i < 3)? as usize;
        let mut r = [0.0; 3];
        r[i] = if c.is_ascii_lowercase() { -1.0 } else { 1.0 };
        Some(r)
    };
    let common = [row(l[0])?, row(l[1])?, row(l[2])?];
    Some(COMMON.map(|c| std::array::from_fn(|k| (0..3).map(|j| c[j] * common[j][k]).sum())))
}
/// camera = COMMON * common frame.
const COMMON: [[f64; 3]; 3] = [[0.0, -1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]];
const DEG: f64 = std::f64::consts::PI / 180.0;

// ------------------------------------------------------------------ Sony
/// Local tags of SMPTE RDD 18 sets, nested sets in line.
fn items(d: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    let mut c = Cur::new(d);
    let mut left = 4096;
    std::iter::from_fn(move || {
        loop {
            left -= 1;
            if c.left() < 4 || !c.ok || left == 0 {
                return None;
            }
            if c.b.get(c.p..c.p + 4) == Some(&[6, 14, 0x2b, 0x34]) {
                c.skip(16);
                let n = c.u8();
                c.skip(if n & 0x80 != 0 { (n & 0x7f) as usize } else { 0 });
                continue;
            }
            let (tag, len) = (c.u16(), c.u16() as usize);
            if tag == 0 && len == 0 {
                continue;
            }
            let v = c.take(len);
            return c.ok.then_some((tag, v));
        }
    })
}
/// Values of an array with its count and the size of one before it.
fn table(v: &[u8], size: usize) -> &[u8] {
    let n = be32(v, 0) as usize;
    if be32(v, 4) as usize != size { return &[] }
    v.get(8..8usize.saturating_add(n.saturating_mul(size))).unwrap_or(&[])
}
fn sony(c: &Container, t: &Track, from: f64, to: f64) -> Result<Option<Turning>> {
    let mut o = Turning { from: "Sony", same_clock: true, ..Default::default() };
    for s in samples(c, t, from, to) {
        let (at, dur, d) = s?;
        let head = be16(&d, 0) as usize;
        let d = d.get(if (12..=256).contains(&head) { head } else { 0 }..).unwrap_or(&[]);
        let (mut data, mut scale, mut per_second, mut rad, mut unit, mut late) = (&[][..], 0.0, 0.0, false, 1e6, 0i32);
        let (mut offset, mut offset_valid) = ([0.0; 3], false);
        let (mut mm, mut imager, mut pitch, mut pitch_unit, mut crop, mut crop_unit) = (0.0, [0.0; 2], [0.0; 2], 1e9, [0.0; 2], 1.0);
        let (mut begin, mut readout) = (None, None);
        for (tag, v) in items(d) {
            let i32at = |o: usize| be32(v, o) as i32;
            match tag {
                0x8005 => mm = crate::vendor::f16dec(be16(v, 0)) * 1000.0,
                0x8104 => imager[0] = be16(v, 0) as f64 / 1000.0,
                0x8105 => imager[1] = be16(v, 0) as f64 / 1000.0,
                0xe406 if i32at(0) > 0 => pitch_unit = i32at(0) as f64,
                0xe407 => pitch = [be16(v, 0) as f64, be16(v, 2) as f64],
                0xe408 if i32at(0) > 0 => crop_unit = i32at(0) as f64,
                0xe40a => crop = [be32(v, 0) as f64, be32(v, 4) as f64],
                0xe40c => begin = Some(i32at(0) as f64 * 1e-6),
                0xe40e if i32at(0) > 0 => readout = Some(i32at(0) as f64 * 1e-6),
                0xe435 => per_second = i32at(0) as f64,
                0xe436 if i32at(0) > 0 => unit = i32at(0) as f64,
                0xe437 => late = i32at(0),
                0xe438 => rad = v.first().is_some_and(|b| *b != 0),
                0xe439 => scale = f32::from_bits(be32(v, 0)) as f64,
                0xe43a => {
                    let n = be16(v, 0);
                    let letter = |k: u32| ['X', 'x', 'Y', 'y', 'Z', 'z'].get((n >> k & 15) as usize).copied();
                    if let (Some(x), Some(y), Some(z)) = (letter(0), letter(4), letter(8)) {
                        // x and y change places and z turns round on the way into the common frame
                        let z = if z.is_ascii_lowercase() { z.to_ascii_uppercase() } else { z.to_ascii_lowercase() };
                        o.axes = axes(&[y, x, z].iter().collect::<String>())
                    }
                }
                0xe43b => data = table(v, 6),
                0xe43d => offset = [0, 2, 4].map(|k| be16(v, k) as i16 as f64),
                0xe43e => offset_valid = be16(v, 0) & 0x8000 != 0,
                _ => {}
            }
        }
        let n = data.len() / 6;
        if n > 0 && scale > 0.0 {
            let k = if rad { 1.0 } else { DEG } / scale;
            let step = if per_second > 0.0 { 1.0 / per_second } else { dur / n as f64 };
            let first = at + late as f64 / unit;
            for (i, r) in data.as_chunks::<6>().0.iter().enumerate() {
                let w = [0usize, 2, 4].map(|b| be16(r, b) as i16 as f64);
                o.gyro.push((first + i as f64 * step, std::array::from_fn(|a| (w[a] - if offset_valid { offset[a] } else { 0.0 }) * k)))
            }
        }
        if let Some(r) = readout { o.readout = Some(r) }
        if let Some(b) = begin { o.middle = b + readout.unwrap_or(0.0) * 0.5 }
        // heights of the picture: from the part of the sensor that was read, else from the whole of it (its width is that of the picture)
        let aspect = c.nth(Kind::Video, 0).and_then(|t| t.video.as_ref()).map_or(16.0 / 9.0, |v| v.coded_w.max(1) as f64 / v.coded_h.max(1) as f64);
        let width = match (crop[0] > 0.0 && pitch[0] > 0.0, imager[0] > 0.0) {
            (true, _) => Some(crop[0] / crop_unit * pitch[0] / pitch_unit * 1000.0),
            (false, true) => Some(imager[0]),
            _ => None,
        };
        if let Some(w) = width.filter(|w| *w > 0.5 && mm > 1.0) {
            o.focal.push((at, mm / w * aspect))
        }
    }
    Ok(Some(o))
}

// ------------------------------------------------------------------ DJI
/// Messages of `dvtm_library.proto`: `ProductMeta { clip 1, stream 2, frame 3 }`.
fn dji(c: &Container, t: &Track, from: f64, to: f64) -> Result<Option<Turning>> {
    let mut o = Turning { from: "DJI", same_clock: true, ..Default::default() };
    // the first sample alone describes the clip
    if let Some(s) = t.samples.first().filter(|s| s.size < 1 << 24) {
        let d = c.read_sample(t, s)?;
        let d = d.as_slice();
        let float = |p: &[u32]| pb(d, p).and_then(Pb::f64);
        o.readout = float(&[1, 4, 1]).filter(|ns| (1e5..1e8).contains(ns)).map(|ns| ns * 1e-9);
        let height = c.nth(Kind::Video, 0).and_then(|t| t.video.as_ref()).map(|v| v.coded_h as f64).filter(|h| *h > 0.0);
        let height = height.or_else(|| pb(d, &[2, 3, 2]).and_then(Pb::f64)).unwrap_or(0.0);
        if let Some(f) = float(&[1, 8, 1]).filter(|f| *f > 1.0 && height > 1.0) {
            o.focal.push((0.0, f / height))
        }
        if let Some(k) = pb(d, &[1, 3, 1]).and_then(|_| pb(d, &[1, 3])).and_then(floats).filter(|k| k.len() >= 4 && k.iter().any(|v| *v != 0.0)) {
            o.lens = Some([k[0], k[1], k[2], k[3]])
        }
        // steadied by the camera: its orientations say how it was held, not how the picture moves
        o.steadied = pb(d, &[1, 9, 1]).and_then(Pb::f64).is_some_and(|e| e != 0.0 && e != 7.0);
    }
    for s in samples(c, t, from, to) {
        let (at, dur, d) = s?;
        let Some(Pb::Bytes(imu)) = pb(&d, &[3, 3]) else { continue };
        // one attitude, or those of this frame and its neighbours, of which the first is its own
        let own = [2u32, 4].iter().find_map(|f| match pb(imu, &[*f])? {
            Pb::Bytes(m) => match pb(m, &[1]) {
                Some(Pb::Bytes(x)) => Some(x),
                _ => Some(m),
            },
            _ => None,
        });
        if let Some(m) = own {
            let q: Vec<[f64; 4]> = pb_fields(m).filter(|x| x.0 == 3).filter_map(|x| match x.1 { Pb::Bytes(b) => Some([1, 2, 3, 4].map(|f| pb(b, &[f]).and_then(Pb::f64).unwrap_or(0.0))), _ => None }).collect();
            let first = pb(m, &[4]).and_then(Pb::f64).filter(|o| o.is_finite() && o.abs() < 1e4).unwrap_or(0.0);
            let step = dur / q.len().max(1) as f64;
            for (i, q) in q.iter().enumerate() {
                let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
                if (0.9..1.1).contains(&n) {
                    o.turned.push((at + (i as f64 - first) * step, q.map(|v| v / n)))
                }
            }
        }
    }
    o.middle = o.readout.unwrap_or(0.0) * 0.5;
    Ok(Some(o))
}
/// Numbers of a repeated float, packed or not.
fn floats(v: Pb) -> Option<Vec<f64>> {
    let Pb::Bytes(b) = v else { return None };
    let mut o = vec![];
    for (f, v) in pb_fields(b) {
        match v {
            Pb::F32(x) if f == 1 => o.push(x as f64),
            Pb::Bytes(p) if f == 1 => o.extend(p.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c) as f64)),
            _ => {}
        }
    }
    Some(o)
}

// ------------------------------------------------------------------ GoPro
/// Key, type, size of one and all the bytes of the values of a GPMF list, one level deep.
fn klv(d: &[u8]) -> impl Iterator<Item = ([u8; 4], u8, usize, &[u8])> {
    let mut c = Cur::new(d);
    std::iter::from_fn(move || {
        if c.left() < 8 {
            return None;
        }
        let (k, ty, sz, n) = (c.tag(), c.u8(), c.u8() as usize, c.u16() as usize);
        let len = sz * n;
        let v = c.take(len.min(c.left()));
        c.skip((4 - len % 4) % 4);
        Some((k, ty, sz, v))
    })
}
fn numbers(ty: u8, v: &[u8]) -> Vec<f64> {
    match ty {
        b'l' => v.as_chunks::<4>().0.iter().map(|b| i32::from_be_bytes(*b) as f64).collect(),
        b'L' => v.as_chunks::<4>().0.iter().map(|b| u32::from_be_bytes(*b) as f64).collect(),
        b's' => v.as_chunks::<2>().0.iter().map(|b| i16::from_be_bytes(*b) as f64).collect(),
        b'S' => v.as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes(*b) as f64).collect(),
        b'f' => v.as_chunks::<4>().0.iter().map(|b| f32::from_be_bytes(*b) as f64).collect(),
        b'd' => v.as_chunks::<8>().0.iter().map(|b| f64::from_be_bytes(*b)).collect(),
        _ => vec![],
    }
}
/// What GPMF says of a lens: the angle from the axis is a polynomial of the distance from the middle of the picture.
#[derive(Default)]
struct Glass { poly: Vec<f64>, zoom: f64, size: [f64; 2], warped: bool }
impl Glass {
    /// Focal length in heights and the coefficients of the angle.
    fn lens(&self) -> Option<(f64, [f64; 4])> {
        if self.poly.len() < 2 || self.poly[1] <= 0.0 || self.zoom <= 0.0 || self.size[1] < 1.0 || self.warped {
            return None;
        }
        let half = self.size[0].hypot(self.size[1]) * 0.5;
        let f = half / (self.poly[1] * self.zoom);
        // least squares of r / f = a + k0 a^3 + ..., over what the picture shows
        let angle = |p: f64| self.poly.iter().rev().fold(0.0, |s, k| s * p + k) - self.poly[0];
        let (mut m, mut b) = ([[0.0f64; 4]; 4], [0.0f64; 4]);
        for i in 1..=200 {
            let p = self.zoom * i as f64 / 200.0;
            let (a, r) = (angle(p), p * self.poly[1]);
            if !(a > 0.0 && a < 3.0) {
                break;
            }
            let t: [f64; 4] = std::array::from_fn(|k| a.powi(3 + 2 * k as i32));
            for x in 0..4 {
                b[x] += t[x] * (r - a);
                for y in 0..4 { m[x][y] += t[x] * t[y] }
            }
        }
        Some((f / self.size[1], solve4(m, b)?))
    }
}
fn solve4(mut m: [[f64; 4]; 4], mut b: [f64; 4]) -> Option<[f64; 4]> {
    for i in 0..4 {
        let p = (i..4).max_by(|x, y| m[*x][i].abs().total_cmp(&m[*y][i].abs()))?;
        m.swap(i, p);
        b.swap(i, p);
        if m[i][i].abs() < 1e-18 {
            return None;
        }
        for r in i + 1..4 {
            let k = m[r][i] / m[i][i];
            for c in i..4 { m[r][c] -= k * m[i][c] }
            b[r] -= k * b[i];
        }
    }
    for i in (0..4).rev() {
        let s: f64 = (i + 1..4).map(|c| m[i][c] * b[c]).sum();
        b[i] = (b[i] - s) / m[i][i];
    }
    Some(b)
}
fn gopro(c: &Container, t: &Track, from: f64, to: f64) -> Result<Option<Turning>> {
    let mut o = Turning { from: "GoPro", same_clock: true, ..Default::default() };
    let (mut glass, mut model) = (Glass::default(), String::new());
    let mut packets: Vec<(f64, f64, Vec<[f64; 3]>)> = vec![];
    let global = c.blobs.iter().filter(|b| b.0 == "gpmf").map(|b| (f64::NAN, 0.0, b.1.clone())).map(Ok);
    for s in global.chain(samples(c, t, from, to)) {
        let (at, dur, d) = s?;
        let mut walk = vec![(&d[..], 0)];
        let mut left = 512;
        while let Some((d, depth)) = walk.pop() {
            let (mut scale, mut orin, mut orio, mut mtrx) = (vec![], String::new(), String::new(), vec![]);
            for (k, ty, sz, v) in klv(d) {
                left -= 1;
                if left < 0 {
                    break;
                }
                match &k {
                    _ if ty == 0 && depth < 6 => walk.push((v, depth + 1)),
                    b"SCAL" => scale = numbers(ty, v),
                    b"ORIN" => orin = text(v),
                    b"ORIO" => orio = text(v),
                    b"MTRX" => mtrx = numbers(ty, v),
                    b"DVNM" | b"MINF" => model = text(v),
                    b"POLY" => glass.poly = numbers(if ty == b'?' { b'f' } else { ty }, v),
                    b"ZMPL" => glass.zoom = numbers(ty, v).first().copied().unwrap_or(0.0),
                    b"VRES" => if let [w, h, ..] = numbers(ty, v)[..] { glass.size = [w, h] },
                    // the picture was bent after the lens (SuperView, HyperView)
                    b"MAPX" | b"MAPY" => glass.warped |= numbers(if ty == b'?' { b'f' } else { ty }, v).len() > 1,
                    b"EISA" | b"EISE" => o.steadied |= matches!(text(v).as_str(), "Y" | "EIS LB" | "HS EIS" | "HS Boost") ,
                    b"GYRO" if at.is_finite() && sz >= 6 => {
                        let x = numbers(ty, v);
                        let k = |i: usize| scale.get(i).or(scale.first()).copied().filter(|s| *s != 0.0).unwrap_or(1.0);
                        let r: Vec<[f64; 3]> = x.as_chunks::<3>().0.iter().map(|r| std::array::from_fn(|i| r[i] / k(i))).collect();
                        if !r.is_empty() { packets.push((at, dur, r)) }
                    }
                    _ => {}
                }
            }
            if o.axes.is_none() {
                o.axes = gopro_axes(&orin, &orio, &mtrx)
            }
        }
    }
    if o.axes.is_none() {
        o.axes = if model.to_ascii_uppercase().contains("HERO6") { axes("ZyX") } else { None }
    }
    // the readings of a packet are spread evenly over the time that it covers
    for (at, dur, r) in &packets {
        let step = dur / r.len() as f64;
        o.gyro.extend(r.iter().enumerate().map(|(i, w)| (at + i as f64 * step, *w)))
    }
    if let Some((f, k)) = glass.lens() {
        o.focal.push((0.0, f));
        o.lens = Some(k)
    }
    Ok(Some(o))
}
/// ORIN names the axes as they are recorded, ORIO as they should be; MTRX is the matrix of both.
fn gopro_axes(orin: &str, orio: &str, mtrx: &[f64]) -> Option<[[f64; 3]; 3]> {
    let m: [f64; 9] = if let Some(m) = mtrx.first_chunk::<9>() { *m } else if orin.len() == 3 && orio.len() == 3 {
        let mut m = [0.0; 9];
        for (i, o) in orio.bytes().enumerate() {
            let (j, n) = orin.bytes().enumerate().find(|(_, n)| n.eq_ignore_ascii_case(&o))?;
            m[i * 3 + j] = if n == o { 1.0 } else { -1.0 }
        }
        m
    } else {
        return None;
    };
    // what comes out is Z, X, Y of the camera
    let l: String = (0..3).map(|r| (0..3).find_map(|k| { let v = m[r * 3 + k]; (v.abs() > 0.5).then(|| { let c = ['X', 'Y', 'Z'][k]; if v < 0.0 { c.to_ascii_lowercase() } else { c } }) }).unwrap_or('?')).collect();
    axes(&l)
}

// ------------------------------------------------------------------ Camera Motion Metadata
/// Google's "Camera Motion Metadata Spec": two bytes, the kind, little-endian values. Kind 1: exposure and the skew of the rolling shutter in
/// nanoseconds; kind 2: the gyroscope, radians a second around the axes of the camera.
fn camm(c: &Container, t: &Track, from: f64, to: f64) -> Result<Option<Turning>> {
    let mut o = Turning { from: "CAMM", same_clock: true, axes: axes("yxz"), ..Default::default() };
    for s in samples(c, t, from, to) {
        let (at, _, d) = s?;
        let f = |k: usize| f32::from_bits(le32(&d, 4 + k * 4)) as f64;
        match le16(&d, 2) {
            1 if d.len() >= 12 => if let ns @ 100_000..=100_000_000 = le32(&d, 8) { o.readout = Some(ns as f64 * 1e-9) },
            2 if d.len() >= 16 => o.gyro.push((at, [f(0), f(1), f(2)])),
            _ => {}
        }
    }
    Ok(Some(o))
}

// ------------------------------------------------------------------ Insta360
/// Records behind the movie, each followed by what it is: format, number, length.
fn insta360(c: &Container) -> Result<Option<Turning>> {
    const FOOT: u64 = 32 + 4 + 4 + 32;
    let r = &c.reader;
    if r.len < FOOT {
        return Ok(None);
    }
    let foot = r.read_vec(r.len - FOOT, FOOT as usize)?;
    if &foot[40..] != b"8db42d694ccc418790edff439fe026bf" {
        return Ok(None);
    }
    let size = (le32(&foot, 32) as u64).min(r.len);
    let begin = r.len - size;
    let (mut found, mut end) = (vec![], r.len - FOOT);
    for _ in 0..256 {
        if end < begin + 6 {
            break;
        }
        let d = r.read_vec(end - 6, 6)?;
        let (id, n) = (d[1], le32(&d, 2) as u64);
        if n > end - 6 - begin {
            break;
        }
        found.push((id, end - 6 - n, n));
        end -= 6 + n;
    }
    let get = |id: u8| -> Result<Vec<u8>> {
        match found.iter().find(|x| x.0 == id && x.2 < 1 << 28) {
            Some(x) => r.read_vec(x.1, x.2 as usize),
            None => Ok(vec![]),
        }
    };
    let about = get(1)?;
    let num = |p: &[u32]| pb(&about, p).and_then(Pb::f64);
    let raw = num(&[62]).is_some_and(|v| v != 0.0);
    let mut o = Turning { from: "Insta360", same_clock: true, ..Default::default() };
    o.readout = num(&[25]).filter(|ms| *ms > 0.1 && *ms < 100.0).map(|ms| ms * 1e-3);
    let range = num(&[65, 2]).filter(|r| *r > 0.0).unwrap_or(2000.0);
    let first = num(&[24]).unwrap_or(0.0);
    let late = num(&[29]).filter(|h| *h != 0.0).and_then(|_| num(&[28])).unwrap_or(0.0);
    let d = get(3)?;
    if raw {
        for e in d.as_chunks::<20>().0 {
            let w = [14usize, 16, 18].map(|k| (le16(e, k) as f64 - 32768.0) * range / 32768.0 * DEG);
            o.gyro.push(((le64(e, 0) as f64 - first) * 1e-6 - late * 1e-3, w))
        }
    } else {
        for e in d.as_chunks::<56>().0 {
            o.gyro.push(((le64(e, 0) as f64 - first) * 1e-3 - late * 1e-3, [32usize, 40, 48].map(|k| f64::from_bits(le64(e, k)))))
        }
    }
    let model = c.meta.get("camera.model").map_or("", String::as_str).trim_start_matches("Insta360 ").to_ascii_lowercase();
    o.axes = match model.as_str() {
        "go 2" => axes("XYZ"),
        "go 3" => axes("XYZ"),
        "go 3s" => axes("yXZ"),
        "oner" => axes("Xyz"),
        "onex2" | "x2" | "x3" | "x4" | "x5" => axes("yzX"),
        _ => None,
    };
    Ok(Some(o))
}

// ------------------------------------------------------------------ a log beside the file
/// `.gcsv`: lines of "name,value", a line that begins with "t", lines of time, three readings (degrees a second, scaled) and more.
fn beside(path: &Path) -> Result<Option<Turning>> {
    let p = path.with_extension("gcsv");
    let Ok(m) = std::fs::metadata(&p) else { return Ok(None) };
    if !m.is_file() || m.len() > 1 << 29 {
        return Ok(None);
    }
    let s = pn_base::bounded::text(&p, 1 << 29).with_context(|| format!("cannot read {}", p.display()))?;
    let mut head = BTreeMap::new();
    let mut o = Turning { from: "gcsv", ..Default::default() };
    let (mut data, mut time, mut scale) = (false, 1e-3, 1.0);
    for l in s.lines() {
        let f: Vec<&str> = l.split(',').map(str::trim).collect();
        if !data {
            match f[..] {
                ["t" | "time", ..] => {
                    data = true;
                    let v = |k: &str| head.get(k).and_then(|v: &&str| v.parse::<f64>().ok());
                    time = v("tscale").unwrap_or(1e-3);
                    scale = v("gscale").unwrap_or(1.0);
                    o.axes = axes(head.get("orientation").copied().unwrap_or("xzY"));
                    let dir = head.get("frame_readout_direction").copied().unwrap_or("0");
                    o.readout = v("frame_readout_time").filter(|ms| *ms > 0.0).map(|ms| ms * 1e-3 * if matches!(dir, "1" | "180" | "BottomToTop") { -1.0 } else { 1.0 }).filter(|_| matches!(dir, "0" | "TopToBottom" | "1" | "180" | "BottomToTop"));
                }
                [k, v] => {
                    head.insert(k, v);
                }
                _ => {}
            }
            continue;
        }
        if let [t, x, y, z, ..] = f[..] {
            let n = |v: &str| v.parse::<f64>().ok();
            if let (Some(t), Some(x), Some(y), Some(z)) = (n(t), n(x), n(y), n(z)) {
                o.gyro.push((t * time, [x, y, z].map(|v| v * scale * DEG)))
            }
        }
    }
    Ok(Some(o))
}
