//! Camera-vendor metadata: Sony NRTM/rtmd, Nikon NCTG, DJI djmd/keys/SRT, Canon CNOP, Panasonic XML, Fujifilm/EXIF, GoPro GPMF, sidecar files.
//! Everything ends up in `Container::meta` under normalized keys; picture-profile evidence additionally in "x.*" keys read by `detect`.
use crate::bytes::*;
use crate::isobmff::{Boxes, child};
use crate::meta::put;
use crate::*;

// ------------------------------------------------------------------ helpers
/// "1/50" from a rational exposure time.
pub fn exposure(n: f64, d: f64) -> String {
    if n <= 0. || d <= 0. || !n.is_finite() || !d.is_finite() {
        return String::new();
    }
    let t = n / d;
    if t >= 0.4 { format!("{:.1} s", t) } else { format!("1/{}", trim_num(1. / t, 1)) }
}
pub fn trim_num(v: f64, digits: usize) -> String {
    let s = format!("{v:.digits$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}
pub fn iso6709(lat: f64, lon: f64, alt: Option<f64>) -> String {
    if !(lat.abs() <= 90. && lon.abs() <= 180.) || (lat == 0. && lon == 0.) {
        return String::new();
    }
    format!("{lat:+010.6}{lon:+011.6}{}/", alt.filter(|a| a.is_finite()).map(|a| format!("{a:+.1}")).unwrap_or_default())
}
fn num(s: &str) -> Option<f64> {
    let s = s.trim();
    let e = s.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(s.len());
    s[..e].parse().ok()
}
/// Start tags of an XML document: (name without prefix, attributes, offset just after the tag). Tolerant, linear, no entity processing beyond the basics.
pub struct XmlTags<'a> { s: &'a str, at: usize }
pub fn xml_tags(s: &str) -> XmlTags<'_> { XmlTags { s, at: 0 } }
impl<'a> Iterator for XmlTags<'a> {
    type Item = (&'a str, Vec<(&'a str, String)>, usize);
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let i = self.at + self.s.get(self.at..)?.find('<')?;
            let e = i + self.s[i..].find('>')?;
            self.at = e + 1;
            let t = &self.s[i + 1..e];
            if t.starts_with(['/', '?', '!']) {
                continue;
            }
            let t = t.trim_end_matches('/');
            let n = t.find(|c: char| c.is_whitespace()).unwrap_or(t.len());
            let name = t[..n].rsplit(':').next().unwrap_or("");
            let mut attrs = vec![];
            let mut r = &t[n..];
            while let Some(q) = r.find('=') {
                let k = r[..q].trim().rsplit(':').next().unwrap_or("");
                let v = r[q + 1..].trim_start();
                let Some(c) = v.chars().next().filter(|c| matches!(c, '"' | '\'')) else { break };
                let Some(z) = v[1..].find(c) else { break };
                attrs.push((k, v[1..1 + z].replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&apos;", "'").replace("&amp;", "&")));
                r = &v[z + 2..];
                if attrs.len() > 64 {
                    break;
                }
            }
            return Some((name, attrs, e + 1));
        }
    }
}
/// Text of the first element with this local name.
pub fn xml_text<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let (_, _, at) = xml_tags(s).find(|t| t.0 == name)?;
    let r = &s[at..];
    Some(r[..r.find('<')?].trim())
}
fn attr<'a>(a: &'a [(&str, String)], k: &str) -> &'a str { a.iter().find(|x| x.0 == k).map_or("", |x| x.1.as_str()) }

// ------------------------------------------------------------------ user data and uuid boxes
pub fn user_box(t: &[u8; 4], d: &[u8], c: &mut Container) {
    match t {
        b"NCDT" => {
            if let Some(g) = child(d, b"NCTG") {
                nikon_nctg(g, &mut c.meta);
                c.blobs.push(("nctg".into(), g[..g.len().min(1 << 18)].to_vec()));
            }
        }
        b"NCTG" => nikon_nctg(d, &mut c.meta),
        // Canon thumbnail: a JPEG with EXIF
        b"CNTH" => {
            let head = &d[..d.len().min(1 << 16)];
            if let Some(i) = find(head, b"Exif\0\0") {
                exif(&d[i + 6..], &mut c.meta);
            }
        }
        // Canon: FullBox, language, text
        b"manu" => put(&mut c.meta, "camera.make", text(d.get(6..).unwrap_or(&[]))),
        b"modl" => put(&mut c.meta, "camera.model", text(d.get(6..).unwrap_or(&[]))),
        b"GPMF" => {
            gopro(d, &mut c.meta);
            c.blobs.push(("gpmf".into(), d[..d.len().min(1 << 18)].to_vec()));
        }
        b"FIRM" => {
            put(&mut c.meta, "camera.make", "GoPro");
            put(&mut c.meta, "firmware", text(d));
        }
        b"MVTG" => {
            put(&mut c.meta, "camera.make", "FUJIFILM");
            exif(d.get(16..).unwrap_or(&[]), &mut c.meta);
        }
        b"dbcm" => put(&mut c.meta, "x.dji.dbcm", be32(d, 0).to_string()),
        b"Xtra" => xtra(d, &mut c.meta),
        b"PANA" => panasonic_pana(d, &mut c.meta),
        b"smta" | b"SDLN" => {
            if let Some(m) = child(d.get(4..).unwrap_or(&[]), b"mdln") {
                put(&mut c.meta, "camera.make", "Samsung");
                put(&mut c.meta, "camera.model", text(m));
            }
        }
        b"LEIC" => put(&mut c.meta, "camera.make", "Leica"),
        _ => {}
    }
}
const CANON_UUID: [u8; 16] = [0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48];
pub fn uuid_box(d: &[u8], c: &mut Container) {
    let Some((id, d)) = d.split_first_chunk::<16>() else { return };
    if *id == CANON_UUID {
        put(&mut c.meta, "camera.make", "Canon");
        let mut walk = vec![(d, 0)];
        while let Some((d, depth)) = walk.pop() {
            for b in Boxes(d).take(256) {
                match &b.t {
                    b"CNOP" if depth < 3 => walk.push((b.d, depth + 1)),
                    b"CNLG" => put(&mut c.meta, "x.canon.log", format!("{} {}", be32(b.d, 0), be32(b.d, 4))),
                    b"CNLC" => put(&mut c.meta, "x.canon.gamut", format!("{} {}", be32(b.d, 0), be32(b.d, 4))),
                    b"CNCM" => {
                        put(&mut c.meta, "scene", text(b.d.get(0..16).unwrap_or(&[])));
                        put(&mut c.meta, "take", text(b.d.get(16..24).unwrap_or(&[])));
                        put(&mut c.meta, "shot", text(b.d.get(24..40).unwrap_or(&[])));
                        let squeeze = match b.d.get(42) { Some(1) => "1.33", Some(2) => "2", Some(3) => "1.8", Some(4) => "1.5", _ => "" };
                        put(&mut c.meta, "anamorphic", squeeze);
                    }
                    b"CMT1" | b"CMT2" | b"CMT4" => exif(b.d, &mut c.meta),
                    b"CNCV" => put(&mut c.meta, "format", text(b.d)),
                    _ => {}
                }
            }
        }
    } else if id.starts_with(b"PROF") {
        put(&mut c.meta, "x.sony.prof", "1");
    }
}
/// Windows `Xtra`: DJI stores "pb_file:dvtm_Mini4_Pro.proto;model_name:FC8482;..." as UTF-16LE.
fn xtra(d: &[u8], m: &mut BTreeMap<String, String>) {
    for at in 0..2 {
        let s = utf16le(d.get(at..d.len().min(8192)).unwrap_or(&[]));
        for (k, key) in [("model_name:", "x.dji.model_code"), ("pb_file:", "x.dji.proto")] {
            if let Some(v) = s.split(k).nth(1) {
                put(m, key, v.split([';', '\0']).next().unwrap_or(""));
            }
        }
    }
}
fn panasonic_pana(d: &[u8], m: &mut BTreeMap<String, String>) {
    // "Panasonic\0..." and the model follow as fixed-size strings; a JPEG with EXIF may be embedded
    let head = &d[..d.len().min(4096)];
    if let Some(i) = find(head, b"Panasonic") {
        put(m, "camera.make", "Panasonic");
        let model = head.get(i + 16..i + 48).map(text).unwrap_or_default();
        if model.len() >= 4 && model.chars().all(|c| c.is_ascii_alphanumeric() || "- ".contains(c)) {
            put(m, "camera.model", model);
        }
    }
    if let Some(i) = find(&d[..d.len().min(1 << 16)], b"Exif\0\0") {
        exif(&d[i + 6..], m);
    }
}

// ------------------------------------------------------------------ EXIF / TIFF
struct Tiff<'a> { b: &'a [u8], le: bool }
impl Tiff<'_> {
    fn u16(&self, o: usize) -> u16 { if self.le { le16(self.b, o) } else { be16(self.b, o) } }
    fn u32(&self, o: usize) -> u32 { if self.le { le32(self.b, o) } else { be32(self.b, o) } }
    /// (tag, type, count, value offset)
    fn ifd(&self, at: usize) -> Vec<(u16, u16, usize, usize)> {
        let n = self.u16(at).min(512) as usize;
        (0..n)
            .map(|i| at + 2 + i * 12)
            .take_while(|e| e + 12 <= self.b.len())
            .map(|e| {
                let (t, c) = (self.u16(e + 2), self.u32(e + 4) as usize);
                let sz = [0, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8, 4, 8].get(t as usize).copied().unwrap_or(0) * c;
                (self.u16(e), t, c, if sz <= 4 { e + 8 } else { self.u32(e + 8) as usize })
            })
            .collect()
    }
    fn str(&self, e: &(u16, u16, usize, usize)) -> String { self.b.get(e.3..e.3.saturating_add(e.2.min(256))).map(text).unwrap_or_default() }
    fn num(&self, e: &(u16, u16, usize, usize), i: usize) -> f64 {
        match e.1 {
            1 | 7 => self.b.get(e.3 + i).copied().unwrap_or(0) as f64,
            3 => self.u16(e.3 + i * 2) as f64,
            4 => self.u32(e.3 + i * 4) as f64,
            5 => self.u32(e.3 + i * 8) as f64 / (self.u32(e.3 + i * 8 + 4) as f64).max(1.),
            8 => self.u16(e.3 + i * 2) as i16 as f64,
            9 => self.u32(e.3 + i * 4) as i32 as f64,
            10 => self.u32(e.3 + i * 8) as i32 as f64 / (self.u32(e.3 + i * 8 + 4) as i32 as f64).abs().max(1.),
            _ => 0.,
        }
    }
}
/// Reads the interesting tags of a TIFF block.
pub fn exif(b: &[u8], m: &mut BTreeMap<String, String>) {
    let le = match b.get(..4) {
        Some([b'I', b'I', 42, 0]) => true,
        Some([b'M', b'M', 0, 42]) => false,
        _ => return,
    };
    let t = Tiff { b, le };
    let (mut lat, mut lon) = (0., 0.);
    let mut todo = vec![t.u32(4) as usize];
    let mut seen = 0;
    while let Some(at) = todo.pop() {
        seen += 1;
        if seen > 8 {
            break;
        }
        for e in t.ifd(at) {
            let s = || t.str(&e);
            match e.0 {
                0x10f => put(m, "camera.make", s()),
                0x110 => put(m, "camera.model", s()),
                0x131 => put(m, "firmware", s()),
                0x8769 | 0x8825 => todo.push(t.u32(e.3) as usize),
                0x829a => put(m, "shutter", exposure(t.num(&e, 0), 1.)),
                0x829d => put(m, "aperture", format!("f/{}", trim_num(t.num(&e, 0), 1))),
                0x8827 => put(m, "iso", trim_num(t.num(&e, 0), 0)),
                0x9003 => put(m, "date", exif_date(&s())),
                0x920a => put(m, "focal_length", format!("{} mm", trim_num(t.num(&e, 0), 1))),
                0xa431 => put(m, "camera.serial", s()),
                0xa434 => put(m, "lens", s()),
                1 | 3 if e.1 == 2 => {
                    let neg = matches!(b.get(e.3), Some(b'S' | b'W'));
                    let v = if e.0 == 1 { &mut lat } else { &mut lon };
                    *v = if neg { -1. } else { 1. };
                }
                2 | 4 if e.1 == 5 => {
                    let d = t.num(&e, 0) + t.num(&e, 1) / 60. + t.num(&e, 2) / 3600.;
                    let v = if e.0 == 2 { &mut lat } else { &mut lon };
                    *v = d * if *v < 0. { -1. } else { 1. };
                }
                0x927c => {
                    // Fujifilm maker note: own little-endian TIFF-like block
                    if let Some(k) = b.get(e.3..).filter(|k| k.starts_with(b"FUJIFILM")) {
                        let f = Tiff { b: k, le: true };
                        for x in f.ifd(le32(k, 8) as usize) {
                            match x.0 {
                                0x3803 => put(m, "x.fuji.mode", (f.num(&x, 0) as u32).to_string()),
                                0x1401 => put(m, "x.fuji.film", (f.num(&x, 0) as u32).to_string()),
                                0x1002 => put(m, "x.fuji.wb", (f.num(&x, 0) as u32).to_string()),
                                0x1005 if f.num(&x, 0) >= 1500. => put(m, "x.fuji.kelvin", trim_num(f.num(&x, 0), 0)),
                                _ => {}
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    put(m, "gps", iso6709(lat, lon, None));
    // the temperature is that of the choice "kelvin"
    if let Some(code) = m.get("x.fuji.wb").and_then(|c| c.parse().ok()) {
        let kelvin = m.get("x.fuji.kelvin").filter(|_| code == 0xff0).map(|k| format!("{k}K"));
        put(m, "white_balance", kelvin.unwrap_or_else(|| fuji_white(code).into()));
    }
}
/// White balance of a Fujifilm maker note.
fn fuji_white(code: u32) -> &'static str {
    match code {
        0 | 1 | 2 => "Auto",
        0x100 => "Daylight",
        0x200 => "Cloudy",
        0x300 => "Daylight Fluorescent",
        0x301 => "Day White Fluorescent",
        0x302 => "White Fluorescent",
        0x303 => "Warm White Fluorescent",
        0x304 => "Living Room Warm White Fluorescent",
        0x400 => "Incandescent",
        0x500 => "Flash",
        0x600 => "Underwater",
        0xf00..=0xf04 => "Custom",
        _ => "",
    }
}
/// "2024:01:02 03:04:05" -> "2024-01-02T03:04:05"
fn exif_date(s: &str) -> String {
    let b = s.as_bytes();
    if b.len() >= 19 && b[4] == b':' && b[7] == b':' && s.is_ascii() { format!("{}-{}-{}T{}", &s[..4], &s[5..7], &s[8..10], &s[11..19]) } else { s.into() }
}

// ------------------------------------------------------------------ Nikon
fn nikon_nctg(d: &[u8], m: &mut BTreeMap<String, String>) {
    let mut c = Cur::new(d);
    let mut tz = String::new();
    let mut date = String::new();
    while c.left() >= 8 {
        let (tag, ty, n) = (c.u32(), c.u16(), c.u16() as usize);
        let sz = match ty {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => break,
        } * n;
        let v = c.take(sz);
        if !c.ok {
            break;
        }
        let s = || text(v);
        let r = |i: usize| be32(v, i * 8) as f64 / (be32(v, i * 8 + 4) as f64).max(1.);
        let int = || match ty { 3 | 8 => be16(v, 0) as u32, 4 | 9 => be32(v, 0), _ => v.first().copied().unwrap_or(0) as u32 };
        match tag {
            1 => put(m, "camera.make", s()),
            2 => put(m, "camera.model", s()),
            3 => put(m, "firmware", s()),
            0x11 | 0x12 if date.is_empty() => date = exif_date(&s()),
            0x16 if ty == 5 => put(m, "x.nikon.fps", trim_num(r(0), 3)),
            0x19 => tz = s(),
            0x0110_829a if ty == 5 => put(m, "shutter", exposure(be32(v, 0) as f64, be32(v, 4) as f64)),
            0x0110_829d if ty == 5 => put(m, "aperture", format!("f/{}", trim_num(r(0), 1))),
            0x0110_8827 => put(m, "iso", int().to_string()),
            0x0110_8831 | 0x0110_8832 if int() > 0 => put(m, "iso", int().to_string()),
            0x0110_920a if ty == 5 => put(m, "focal_length", format!("{} mm", trim_num(r(0), 1))),
            0x0110_a431 => put(m, "camera.serial", s()),
            0x0110_a434 => put(m, "lens", s()),
            0x0200_0002 if ty == 3 && n >= 2 => put(m, "iso", be16(v, 2).to_string()),
            0x0200_0005 => put(m, "white_balance", s().trim()),
            0x0200_001d => put(m, "camera.serial", s()),
            0x0200_001e => put(m, "x.nikon.colorspace", int().to_string()),
            0x0200_0023 => {
                let name = v.get(8..28).map(text).unwrap_or_default();
                put(m, "x.nikon.picture_control", name.clone());
                put(m, "x.nikon.picture_control_base", v.get(28..48).map(text).unwrap_or_default());
                put(m, "picture_profile", name);
            }
            0x0200_0084 if ty == 5 && n >= 4 => {
                // min/max focal length and aperture
                let (f0, f1, a0, a1) = (r(0), r(1), r(2), r(3));
                let f = if f0 == f1 { trim_num(f0, 1) } else { format!("{}-{}", trim_num(f0, 1), trim_num(f1, 1)) };
                let a = if a0 == a1 { trim_num(a0, 1) } else { format!("{}-{}", trim_num(a0, 1), trim_num(a1, 1)) };
                put(m, "x.nikon.lens", format!("{f} mm f/{a}"));
            }
            0x0120_0001 | 0x0120_0003 => put(m, if tag & 2 == 0 { "x.gps.latref" } else { "x.gps.lonref" }, s()),
            0x0120_0002 | 0x0120_0004 if ty == 5 && n >= 3 => put(m, if tag == 0x0120_0002 { "x.gps.lat" } else { "x.gps.lon" }, (r(0) + r(1) / 60. + r(2) / 3600.).to_string()),
            _ => {}
        }
    }
    if !date.is_empty() {
        put(m, "date", format!("{date}{tz}"));
    }
    if let Some(l) = m.get("x.nikon.lens").cloned() {
        put(m, "lens", l);
    }
    gps_from_parts(m);
}
fn gps_from_parts(m: &mut BTreeMap<String, String>) {
    let g = |k: &str| m.get(k).and_then(|v| v.parse::<f64>().ok());
    if let (Some(a), Some(b)) = (g("x.gps.lat"), g("x.gps.lon")) {
        let neg = |k: &str, c: &str| if m.get(k).is_some_and(|v| v.eq_ignore_ascii_case(c)) { -1. } else { 1. };
        let s = iso6709(a * neg("x.gps.latref", "S"), b * neg("x.gps.lonref", "W"), None);
        put(m, "gps", s);
    }
}

// ------------------------------------------------------------------ GoPro
/// GPMF KLV: 4cc, type, size, repeat, data padded to 4 bytes. Containers have type 0.
fn gopro(d: &[u8], m: &mut BTreeMap<String, String>) {
    /// Numbers of a value.
    fn numbers(ty: u8, v: &[u8]) -> Vec<f64> {
        match ty {
            b'l' => v.as_chunks::<4>().0.iter().map(|b| i32::from_be_bytes(*b) as f64).collect(),
            b'L' => v.as_chunks::<4>().0.iter().map(|b| u32::from_be_bytes(*b) as f64).collect(),
            b's' => v.as_chunks::<2>().0.iter().map(|b| i16::from_be_bytes(*b) as f64).collect(),
            b'S' => v.as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes(*b) as f64).collect(),
            b'f' => v.as_chunks::<4>().0.iter().map(|b| f32::from_be_bytes(*b) as f64).collect(),
            _ => vec![],
        }
    }
    let place = |v: &[f64], s: &[f64]| -> String {
        let at = |i: usize| v.get(i).zip(s.get(i).or(s.first())).filter(|(_, s)| **s != 0.).map(|(v, s)| v / s);
        match (at(0), at(1)) {
            (Some(a), Some(o)) => iso6709(a, o, at(2)),
            _ => String::new(),
        }
    };
    let mut walk = vec![(d, 0)];
    let mut left = 4096;
    while let Some((d, depth)) = walk.pop() {
        let mut c = Cur::new(d);
        // of the stream that this is: what its numbers are divided by, and whether satellites were seen
        let (mut scale, mut lock): (Vec<f64>, Option<f64>) = (vec![], None);
        while c.left() >= 8 && left > 0 {
            left -= 1;
            let (k, ty, sz, n) = (c.tag(), c.u8(), c.u8() as usize, c.u16() as usize);
            let len = sz * n;
            let v = c.take(len.min(c.left()));
            c.skip((4 - len % 4) % 4);
            match &k {
                _ if ty == 0 && depth < 6 => walk.push((v, depth + 1)),
                b"SCAL" => scale = numbers(ty, v),
                b"GPSF" => lock = numbers(ty, v).first().copied(),
                b"ISOE" => {
                    if let Some(i) = numbers(ty, v).first().filter(|i| **i > 0.) {
                        put(m, "iso", trim_num(*i, 0))
                    }
                }
                b"SHUT" => {
                    if let Some(s) = numbers(ty, v).first() {
                        put(m, "shutter", exposure(s / scale.first().copied().filter(|s| *s > 0.).unwrap_or(1.), 1.))
                    }
                }
                b"GPS5" if lock.is_none_or(|l| l >= 2.) => put(m, "gps", place(&numbers(ty, &v[..v.len().min(20)]), &scale)),
                // latitude, longitude, height, speeds, days, seconds, precision, lock
                b"GPS9" if sz == 32 && v.len() >= 32 && be16(v, 30) >= 2 => put(m, "gps", place(&numbers(b'l', &v[..12]), &scale)),
                b"VFOV" => {
                    let t = text(v);
                    put(m, "lens", match t.as_str() { "W" => "Wide", "L" => "Linear", "S" => "SuperView", "N" => "Narrow", "M" => "Medium", "H" => "HyperView", t => t })
                }
                b"MINF" | b"DVNM" => {
                    put(m, "camera.make", "GoPro");
                    put(m, "camera.model", text(v));
                }
                b"FMWR" => put(m, "firmware", text(v)),
                b"CASN" => put(m, "camera.serial", text(v)),
                b"PTCL" => put(m, "x.gopro.color", text(v)),
                b"PRTN" => put(m, "x.gopro.protune", text(v)),
                b"PTWB" => put(m, "white_balance", text(v)),
                b"VRES" if v.len() >= 8 => put(m, "x.gopro.res", format!("{}x{}", be32(v, 0), be32(v, 4))),
                _ => {}
            }
        }
    }
}

// ------------------------------------------------------------------ Sony
/// Non-real-time metadata XML (embedded or sidecar).
pub fn sony_nrtm(s: &str, m: &mut BTreeMap<String, String>) {
    let (mut lat, mut lon, mut gps) = ([String::new(), String::new()], [String::new(), String::new()], false);
    for (name, a, _) in xml_tags(s).take(4096) {
        match name {
            "Device" => {
                put(m, "camera.make", attr(&a, "manufacturer"));
                put(m, "camera.model", attr(&a, "modelName"));
                let sn = attr(&a, "serialNo");
                // 0xFFFFFFFF = not recorded
                if sn != "4294967295" {
                    put(m, "camera.serial", sn);
                }
            }
            "Lens" => put(m, "lens", attr(&a, "modelName")),
            "CreationDate" => put(m, "date", attr(&a, "value")),
            "VideoFrame" => {
                put(m, "x.sony.codec", attr(&a, "videoCodec"));
                let (cf, ff) = (attr(&a, "captureFps"), attr(&a, "formatFps"));
                if let (Some(c), Some(f)) = (num(cf), num(ff)) {
                    if c > 0. && f > 0. && (c / f - 1.).abs() > 0.01 {
                        put(m, "capture_fps", trim_num(c, 3));
                    }
                }
            }
            "LtcChangeTable" => put(m, "x.sony.ltc_table", format!("{} {}", attr(&a, "tcFps"), attr(&a, "halfStep"))),
            "LtcChange" if matches!(attr(&a, "status"), "increment" | "") && attr(&a, "frameCount") == "0" => put(m, "x.sony.ltc", attr(&a, "value")),
            "Item" => {
                let v = attr(&a, "value");
                match attr(&a, "name") {
                    "CaptureGammaEquation" => put(m, "x.sony.gamma", v),
                    "CaptureColorPrimaries" => put(m, "x.sony.primaries", v),
                    "CodingEquations" => put(m, "x.sony.coding", v),
                    "LatitudeRef" => lat[0] = v.into(),
                    "Latitude" => {
                        lat[1] = v.into();
                        gps = true;
                    }
                    "LongitudeRef" => lon[0] = v.into(),
                    "Longitude" => lon[1] = v.into(),
                    _ => {}
                }
            }
            "RecordingMode" => put(m, "x.sony.rec_mode", attr(&a, "type")),
            _ => {}
        }
    }
    if gps {
        // "35:37:41.123"
        let deg = |p: &[String; 2]| p[1].split(':').enumerate().map(|(i, v)| num(v).unwrap_or(0.) / 60f64.powi(i.min(2) as i32)).sum::<f64>() * if matches!(p[0].as_str(), "S" | "W") { -1. } else { 1. };
        put(m, "gps", iso6709(deg(&lat), deg(&lon), None));
    }
}
/// SMPTE BCD time code of `LtcChange` (frames, seconds, minutes, hours) -> (frame count, drop).
pub fn sony_ltc(value: &str, rate: FrameRate) -> Option<(i64, bool)> {
    let v = u32::from_str_radix(value.trim(), 16).ok()?;
    let bcd = |b: u32| (b >> 4 & 7) as i64 * 10 + (b & 15) as i64;
    let drop = v >> 24 & 0x40 != 0;
    let ff = (v >> 28 & 3) as i64 * 10 + (v >> 24 & 15) as i64;
    let (ss, mm, hh) = (bcd(v >> 16 & 0xff), bcd(v >> 8 & 0xff), (v >> 4 & 3) as i64 * 10 + (v & 15) as i64);
    if ss > 59 || mm > 59 || hh > 23 || ff >= rate.nominal() {
        return None;
    }
    let tc = format!("{hh:02}:{mm:02}:{ss:02}{}{ff:02}", if drop { ';' } else { ':' });
    rate.parse_timecode(&tc)
}
/// Real-time metadata sample (also MXF acquisition metadata): SMPTE RDD 18 local sets.
pub fn sony_rtmd(d: &[u8], m: &mut BTreeMap<String, String>) {
    let head = be16(d, 0) as usize;
    rdd18(d.get(if (12..=256).contains(&head) { head } else { 0 }..).unwrap_or(&[]), m)
}
/// SMPTE 16-bit decimal float: 4-bit exponent of ten, 12-bit mantissa.
pub fn f16dec(v: u16) -> f64 {
    let e = (v >> 12) as i32;
    (v & 0xfff) as f64 * 10f64.powi(if e >= 8 { e - 16 } else { e })
}
/// SMPTE RDD 18 acquisition metadata: universal sets of local tags.
pub fn rdd18(d: &[u8], m: &mut BTreeMap<String, String>) {
    let mut c = Cur::new(d);
    let hex = |v: &[u8]| v.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let (mut latr, mut lonr, mut lat, mut lon) = (1., 1., None, None);
    for _ in 0..4096 {
        if c.left() < 4 || !c.ok {
            break;
        }
        if c.b.get(c.p..c.p + 4) == Some(&[6, 14, 0x2b, 0x34]) {
            // set header: UL + BER length; the items follow inline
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
        if !c.ok {
            break;
        }
        match tag {
            0x3210 if len == 16 => put(m, "x.rdd18.gamma", hex(v)),
            0x3219 if len == 16 => put(m, "x.rdd18.primaries", hex(v)),
            0x8120 => put(m, "x.rdd18.range", v.last().copied().unwrap_or(0).to_string()),
            0x8000 | 0x8008 => put(m, "aperture", format!("{}{}", if tag == 0x8000 { "f/" } else { "T" }, trim_num(2f64.powf(8. * (1. - be16(v, 0) as f64 / 65536.)), 1))),
            0x8005 => put(m, "focal_length", format!("{} mm", trim_num(f16dec(be16(v, 0)) * 1000., 1))),
            0x8007 => put(m, "lens", text(v)),
            0x8108 => put(m, "shutter_angle", format!("{}°", trim_num(be32(v, 0) as f64 / 60., 1))),
            0x8109 if len >= 8 => put(m, "shutter", exposure(be32(v, 0) as f64, be32(v, 4) as f64)),
            0x810b | 0x8115 if be16(v, 0) > 0 => put(m, "iso", be16(v, 0).to_string()),
            0x8119 | 0x811e | 0xe301 if len >= 4 && be32(v, 0) > 0 => put(m, "iso", be32(v, 0).to_string()),
            0x810e if be16(v, 0) > 0 => put(m, "white_balance", format!("{}K", be16(v, 0))),
            0x8114 => put(m, "x.rdd18.camera", text(v)),
            0x8106 if len >= 8 => put(m, "x.rdd18.capture_fps", trim_num(be32(v, 0) as f64 / (be32(v, 4) as f64).max(1.), 3)),
            0xe304 if len >= 8 => {
                // time zone, then BCD century, year, month, day, hour, minute, second
                let b = |i: usize| (v[i] >> 4) * 10 + (v[i] & 15);
                if b(1) == 19 || b(1) == 20 {
                    put(m, "date", format!("{:02}{:02}-{:02}-{:02}T{:02}:{:02}:{:02}", b(1), b(2), b(3), b(4), b(5), b(6), b(7)));
                }
            }
            0x8501 => latr = if v.first() == Some(&b'S') { -1. } else { 1. },
            0x8503 => lonr = if v.first() == Some(&b'W') { -1. } else { 1. },
            0x8502 | 0x8504 if len >= 24 => {
                let r = |i: usize| be32(v, i * 8) as f64 / (be32(v, i * 8 + 4) as f64).max(1.);
                *(if tag == 0x8502 { &mut lat } else { &mut lon }) = Some(r(0) + r(1) / 60. + r(2) / 3600.);
            }
            // Canon acquisition metadata
            0xe211 if len == 16 => put(m, "x.canon.gamma_ul", hex(v)),
            0xe212 if len == 16 => put(m, "x.canon.primaries_ul", hex(v)),
            _ => {}
        }
    }
    if let (Some(a), Some(b)) = (lat, lon) {
        put(m, "gps", iso6709(a * latr, b * lonr, None));
    }
}

// ------------------------------------------------------------------ DJI
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Pb<'a> { Int(u64), F32(f32), F64(f64), Bytes(&'a [u8]) }
impl Pb<'_> {
    fn int(self) -> Option<u64> { if let Pb::Int(v) = self { Some(v) } else { None } }
    pub fn f64(self) -> Option<f64> { match self { Pb::Int(v) => Some(v as f64), Pb::F32(v) => Some(v as f64), Pb::F64(v) => Some(v), Pb::Bytes(_) => None } }
    fn text(self) -> Option<String> { if let Pb::Bytes(b) = self { Some(text(b)).filter(|s| !s.is_empty() && s.chars().all(|c| !c.is_control())) } else { None } }
}
fn varint(b: &[u8], p: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let c = *b.get(*p)?;
        *p += 1;
        v |= ((c & 127) as u64) << (i * 7).min(63);
        if c & 128 == 0 {
            return Some(v);
        }
    }
    None
}
pub fn pb_fields(b: &[u8]) -> impl Iterator<Item = (u32, Pb<'_>)> {
    let mut p = 0;
    std::iter::from_fn(move || {
        let k = varint(b, &mut p)?;
        let v = match k & 7 {
            0 => Pb::Int(varint(b, &mut p)?),
            1 => {
                p += 8;
                Pb::F64(f64::from_bits(le64(b.get(..p)?, p - 8)))
            }
            5 => {
                p += 4;
                Pb::F32(f32::from_bits(le32(b.get(..p)?, p - 4)))
            }
            2 => {
                let n = varint(b, &mut p)? as usize;
                let e = p.checked_add(n)?;
                let s = b.get(p..e)?;
                p = e;
                Pb::Bytes(s)
            }
            _ => return None,
        };
        Some(((k >> 3) as u32, v))
    })
}
/// First value at a field path.
pub fn pb<'a>(b: &'a [u8], path: &[u32]) -> Option<Pb<'a>> {
    let (f, rest) = path.split_first()?;
    let v = pb_fields(b).find(|x| x.0 == *f)?.1;
    match (rest.is_empty(), v) {
        (true, v) => Some(v),
        (false, Pb::Bytes(s)) => pb(s, rest),
        _ => None,
    }
}
/// Rational stored as a packed pair of varints.
fn pb_ratio(v: Pb) -> Option<(f64, f64)> {
    let Pb::Bytes(b) = v else { return None };
    let mut p = 0;
    let (a, c) = (varint(b, &mut p)? as f64, varint(b, &mut p)? as f64);
    (c > 0.).then_some((a, c))
}
/// Field paths of per-frame exposure data by product family: ISO, shutter, aperture, white balance, GPS message, focal length, colour mode.
/// `sure`: the colour-mode path is verified, so an absent message really means the default mode.
#[derive(Default)]
struct DjiPaths { iso: &'static [u32], shutter: &'static [u32], fnum: &'static [u32], wb: &'static [u32], gps: &'static [u32], focal: &'static [u32], mode: &'static [u32], sure: bool }
fn dji_paths(proto: &str) -> DjiPaths {
    let p = proto.to_ascii_lowercase();
    let has = |l: &[&str]| l.iter().any(|x| p.contains(x));
    if has(&["ac203", "ac204", "ac205", "ac206", "oq101"]) {
        DjiPaths { iso: &[3, 2, 3, 1], shutter: &[3, 2, 4, 1], fnum: if p.contains("oq101") { &[1, 14, 1] } else { &[] }, wb: &[3, 2, 6, 1], gps: &[3, 4, 2, 1], mode: &[2, 4, 1], sure: true, ..Default::default() }
    } else if has(&["mini4", "air3", "mini5", "mavic4", "mini_5", "mini_4", "mavic_4"]) {
        DjiPaths { iso: &[3, 2, 7, 1], shutter: &[3, 2, 10, 1], fnum: &[3, 2, 11, 1], wb: &[3, 2, 32, 1], gps: &[3, 3, 4, 1], mode: &[2, 2, 4, 1], ..Default::default() }
    } else if has(&["wm261"]) {
        DjiPaths { iso: &[3, 2, 9, 1], shutter: &[3, 2, 10, 1], fnum: &[3, 2, 11, 1], wb: &[3, 2, 32, 1], gps: &[3, 3, 4, 1], focal: &[3, 2, 37, 1], mode: &[2, 2, 3, 1], ..Default::default() }
    } else if has(&["pp-101"]) {
        DjiPaths { iso: &[3, 2, 9, 1], shutter: &[3, 2, 10, 1], wb: &[3, 2, 24, 1], mode: &[2, 2, 4, 1], ..Default::default() }
    } else if has(&["pocket_4", "pp-04"]) {
        DjiPaths { iso: &[3, 2, 9, 1], shutter: &[3, 2, 10, 1], wb: &[3, 2, 24, 1], mode: &[2, 2, 3, 1], ..Default::default() }
    } else if has(&["wm265", "pm320", "wm260", "wa345"]) {
        DjiPaths { iso: &[3, 2, 2, 1], shutter: &[3, 2, 3, 1], fnum: if p.contains("pm320") { &[3, 2, 4, 1] } else { &[] }, gps: &[3, 3, 4, 1], mode: &[2, 2, 4, 1], ..Default::default() }
    } else if has(&["neo2"]) {
        DjiPaths { iso: &[3, 2, 3, 1], shutter: &[3, 2, 4, 1], fnum: &[3, 2, 14, 1], wb: &[3, 2, 6, 1], gps: &[3, 4, 4, 1], mode: &[2, 2, 4, 1], sure: true, ..Default::default() }
    } else if has(&["avata", "neo", "flip"]) {
        DjiPaths { iso: &[3, 2, 2, 1], shutter: &[3, 2, 4, 1], fnum: &[3, 2, 10, 1], wb: &[3, 2, 6, 1], gps: &[3, 4, 4, 1], mode: &[2, 2, 4, 1], sure: p.contains("360"), ..Default::default() }
    } else if has(&["fc4280", "eagle"]) {
        DjiPaths { mode: &[2, 2, 5, 1], ..Default::default() }
    } else {
        DjiPaths::default()
    }
}
/// First `djmd` sample: clip header plus first frame.
pub fn dji_djmd(b: &[u8], m: &mut BTreeMap<String, String>) {
    let s = |p: &[u32]| pb(b, p).and_then(Pb::text).unwrap_or_default();
    let proto = s(&[1, 1, 1]);
    if !proto.ends_with(".proto") && !proto.starts_with("dvtm") {
        return;
    }
    put(m, "camera.make", "DJI");
    put(m, "x.dji.proto", proto.clone());
    let name = s(&[1, 1, 10]);
    put(m, "camera.model", name.strip_prefix("DJI ").unwrap_or(&name));
    put(m, "camera.serial", s(&[1, 1, 5]));
    put(m, "firmware", s(&[1, 1, 6]));
    put(m, "camera.name", s(&[2, 2, 1, 4]));
    if let Some(n) = pb(b, &[2, 3, 5]).and_then(Pb::int) {
        put(m, "x.dji.bits", n.to_string());
    }
    if let Some(n) = pb(b, &[2, 3, 7]).and_then(Pb::int).filter(|n| (1..=9).contains(n)) {
        put(m, "record_mode", ["", "delay", "slow_motion", "quick_movie", "timelapse", "motionlapse", "hyperlapse", "hdr", "loop", "low_light"][n as usize]);
    }
    let p = dji_paths(&proto);
    let get = |path: &[u32]| if path.is_empty() { None } else { pb(b, path) };
    if !p.mode.is_empty() {
        // an absent message is the proto3 default 0, but only where the path is known for certain
        let v = get(p.mode).map_or(Some(0), Pb::int);
        if let Some(v) = v.filter(|v| *v <= 22 && (*v > 0 || p.sure)) {
            put(m, "x.dji.mode", v.to_string());
        }
    }
    if let Some(v) = get(p.iso).and_then(Pb::f64).filter(|v| (25. ..4e6).contains(v)) {
        put(m, "iso", trim_num(v, 0));
    }
    if let Some((a, c)) = get(p.shutter).and_then(pb_ratio) {
        put(m, "shutter", exposure(a, c));
    }
    if let Some((a, c)) = get(p.fnum).and_then(pb_ratio).filter(|r| (0.7..64.).contains(&(r.0 / r.1))) {
        put(m, "aperture", format!("f/{}", trim_num(a / c, 1)));
    }
    if let Some(v) = get(p.focal).and_then(Pb::f64).filter(|v| (5. ..1000.).contains(v)) {
        put(m, "focal_length", format!("{} mm", trim_num(v, 1)));
    }
    if let Some(v) = get(p.wb).and_then(Pb::int).filter(|v| (1500..=15000).contains(v)) {
        put(m, "white_balance", format!("{v}K"));
    }
    if let Some(Pb::Bytes(g)) = get(p.gps) {
        let unit = pb(g, &[1]).and_then(Pb::int).unwrap_or(1);
        if let (Some(a), Some(o)) = (pb(g, &[2]).and_then(Pb::f64), pb(g, &[3]).and_then(Pb::f64)) {
            let k = if unit == 0 || (unit == 1 && a.abs() <= std::f64::consts::FRAC_PI_2 && o.abs() <= std::f64::consts::PI && pb(g, &[1]).is_none()) { 180. / std::f64::consts::PI } else { 1. };
            // DJI omits the unit for radians
            put(m, "gps", iso6709(a * k, o * k, None));
        }
    }
}
/// First cues of a DJI .SRT: "[iso: 100] [shutter: 1/1250.0] [fnum: 2.8] [color_md: dlog_m] [latitude: ..]".
pub fn dji_srt(s: &str, m: &mut BTreeMap<String, String>) {
    let cue = s.split("\n\n").find(|c| c.contains('[') || c.contains("GPS")).unwrap_or(s);
    let cue = if cue.contains("[") { cue } else { s };
    let mut kv = BTreeMap::new();
    for part in cue.split('[').skip(1).take(64) {
        let body = part.split(']').next().unwrap_or("");
        // "rel_alt: 1.0 abs_alt: 100.0" packs two pairs
        let mut key = String::new();
        for w in body.split_whitespace() {
            if let Some(k) = w.strip_suffix(':') {
                if !k.is_empty() {
                    key = k.to_string();
                }
            } else if let Some((k, v)) = w.split_once(':').filter(|(k, v)| !k.is_empty() && !v.is_empty() && k.chars().all(|c| c.is_ascii_alphabetic() || c == '_')) {
                kv.entry(k.to_string()).or_insert(v.trim_end_matches(',').to_string());
            } else if w == ":" {
            } else if !key.is_empty() {
                kv.entry(std::mem::take(&mut key)).or_insert(w.trim_end_matches(',').to_string());
            } else {
                key = w.to_string();
            }
        }
    }
    let g = |k: &str| kv.get(k).map(String::as_str);
    let f = |k: &str| g(k).and_then(num);
    // any film may have subtitles with something in brackets
    let known = ["SrtCnt", "color_md", "rel_alt", "dzoom_ratio"].iter().any(|k| kv.contains_key(*k)) || kv.contains_key("iso") && kv.contains_key("shutter");
    if !known && !cue.contains("SrtCnt") {
        return;
    }
    put(m, "camera.make", "DJI");
    put(m, "x.dji.srt", "1");
    put(m, "x.dji.color_md", g("color_md").unwrap_or(""));
    put(m, "iso", g("iso").unwrap_or(""));
    if let Some(sh) = g("shutter") {
        let (a, b) = sh.split_once('/').unwrap_or(("1", sh));
        put(m, "shutter", exposure(num(a).unwrap_or(1.), num(b).unwrap_or(0.)));
    }
    if let Some(v) = f("fnum") {
        put(m, "aperture", format!("f/{}", trim_num(if v >= 100. { v / 100. } else { v }, 1)));
    }
    if let Some(v) = f("focal_len") {
        let v = if v >= 1000. { v / 10. } else { v };
        put(m, "focal_length", format!("{} mm", trim_num(v, 1)));
    }
    if let Some(v) = f("ct").filter(|v| (1500. ..=15000.).contains(v)) {
        put(m, "white_balance", format!("{}K", trim_num(v, 0)));
    }
    if let (Some(a), Some(o)) = (f("latitude"), f("longitude").or_else(|| f("longtitude"))) {
        put(m, "gps", iso6709(a, o, f("abs_alt").or_else(|| f("altitude"))));
    }
    // "2026-04-20 09:58:00.902"
    if let Some(l) = cue.lines().map(|l| l.trim()).find(|l| l.len() >= 19 && l.is_ascii() && l.as_bytes()[4] == b'-' && l.as_bytes()[7] == b'-' && l.as_bytes()[10] == b' ' && l.as_bytes()[13] == b':') {
        put(m, "date", format!("{}T{}", &l[..10], &l[11..19]));
    }
}

// ------------------------------------------------------------------ after the container is parsed
/// Metadata tracks, XML blobs, sidecar files and cross-vendor normalization.
pub fn finish(c: &mut Container, path: &Path) {
    sidecars(c, path);
    let mut m = std::mem::take(&mut c.meta);
    // Insta360 appends its own trailer, closed by a magic string
    if matches!(c.format.as_str(), "mp4" | "mov") && c.reader.read_some(c.reader.len.saturating_sub(32), 32) == b"8db42d694ccc418790edff439fe026bf" {
        put(&mut m, "camera.make", "Insta360");
        let tail = c.reader.read_some(c.reader.len.saturating_sub(1 << 16), 1 << 16);
        if let Some(i) = find(&tail, b"Insta360 ") {
            put(&mut m, "camera.model", tail[i..].iter().take(32).take_while(|b| (32..127).contains(*b)).map(|b| *b as char).collect::<String>());
        }
    }
    for (n, b) in &c.blobs {
        match n.as_str() {
            "nrtm.xml" => sony_nrtm(&String::from_utf8_lossy(b), &mut m),
            "sidecar.xml" => {
                let s = String::from_utf8_lossy(b);
                if s.contains("NonRealTimeMeta") {
                    put(&mut m, "x.sony.sidecar", "1");
                    sony_nrtm(&s, &mut m);
                } else {
                    generic_xml(&s, &mut m);
                }
            }
            "panasonic.xml" | "xml" => generic_xml(&String::from_utf8_lossy(b), &mut m),
            _ => {}
        }
    }
    let mut blobs = vec![];
    for t in &c.tracks {
        let h = &t.meta_head;
        match &t.fourcc {
            _ if h.is_empty() => {}
            b"rtmd" => {
                sony_rtmd(h, &mut m);
                blobs.push(("rtmd".to_string(), h.clone()));
            }
            b"djmd" => {
                dji_djmd(h, &mut m);
                blobs.push(("djmd".to_string(), h.clone()));
            }
            b"CNDM" | b"CTMD" => {
                canon_timed(h, &mut m);
                blobs.push(("cndm".to_string(), h.clone()));
            }
            b"gpmd" => gopro(h, &mut m),
            b"mebx" => timed_keys(t.atom("keys").unwrap_or(&[]), h, &mut m),
            _ => {}
        }
    }
    c.blobs.extend(blobs);
    if let Some((_, b)) = c.blobs.iter().find(|b| b.0 == "sidecar.srt") {
        dji_srt(&String::from_utf8_lossy(b), &mut m);
    }
    normalize(&mut m);
    c.meta = m;
    if let Some(r) = recording(c) {
        put(&mut c.meta, "recording", r);
    }
    timecode_fallback(c);
}
/// What the maker of a camera calls this kind of file, where its own words are known: what it is made of, and what it says of itself, says which of them it is.
/// A maker has had more kinds of files than those of today (AVCHD, MOV with plain sound, MP4 of telephones): they have no such name.
fn recording(c: &Container) -> Option<String> {
    let t = c.nth(Kind::Video, 0)?;
    let v = t.video.as_ref()?;
    let make = c.meta.get("camera.make")?.to_ascii_lowercase();
    let (mxf, mp4) = (c.format == "mxf", c.format == "mp4");
    let movie = mp4 || c.format == "mov";
    // (Sony's MP4 of these kinds has a brand of its own)
    let xavc = mp4 && c.meta.get("ftyp").is_some_and(|f| f.split(',').any(|b| b == "XAVC"));
    let intra = || t.samples.iter().all(|s| s.sync);
    let deep = v.bit_depth >= 10 && v.chroma == 422;
    let plain = || c.nth(Kind::Audio, 0).is_some_and(|a| a.codec.starts_with("pcm"));
    let way = |i: &str, l: &str| if intra() { i.to_string() } else { l.to_string() };
    Some(match (make.split(' ').next()?, t.codec.as_str()) {
        ("sony", "h264") if xavc => way("XAVC S-I", "XAVC S"),
        ("sony", "hevc") if xavc => "XAVC HS".into(),
        ("sony", "h264") if mxf => way("XAVC Intra", "XAVC Long"),
        // (discs of standard definition are of another kind: MPEG IMX)
        ("sony", "mpeg2") if mxf && v.coded_h > 608 => if v.chroma == 422 { "XDCAM HD422" } else { "XDCAM" }.into(),
        // (the other movies of these cameras have 8 bits of 4:2:0 and AAC, or are MOV)
        ("canon", "h264") if mp4 && (deep || plain()) => way("XF-AVC S Intra", "XF-AVC S"),
        ("canon", "hevc") if mp4 && plain() => way("XF-HEVC S Intra", "XF-HEVC S"),
        ("canon", "h264") if mxf => way("XF-AVC Intra", "XF-AVC"),
        ("panasonic", "h264") if mxf => way("AVC-Intra", "AVC-LongG"),
        ("panasonic", "h264" | "hevc") if movie && deep => way("All-Intra", "LongGOP"),
        _ => return None,
    })
}
/// Timed metadata of QuickTime: the keys of the sample entry (boxes by number, in each the name and the kind of value), and the first sample (boxes of
/// values by the same numbers). Only what cameras say of the exposure and the lens; faces, depth and the like stay where they are.
fn timed_keys(keys: &[u8], head: &[u8], m: &mut BTreeMap<String, String>) {
    for k in Boxes(keys).take(256) {
        let Some(name) = child(k.d, b"keyd").and_then(|d| d.strip_prefix(b"mdta")).map(text) else { continue };
        if !["org.smpte.rdd18.", "com.apple.quicktime.camera."].iter().any(|p| name.starts_with(p)) {
            continue;
        }
        // (kinds of others than QuickTime's own are not known)
        let kind = child(k.d, b"dtyp").filter(|d| d.len() == 8 && be32(d, 0) == 0).map_or(0, |d| be32(d, 4));
        let Some(v) = Boxes(head).take(256).find(|v| v.t == k.t) else { continue };
        if let Some(v) = crate::meta::data_text(&cat8(kind, v.d)) {
            crate::meta::put_key(m, &name, &v);
        }
    }
}
/// A value as the item of a list has it: its kind, a language, the value.
fn cat8(kind: u32, v: &[u8]) -> Vec<u8> {
    [&kind.to_be_bytes()[..], &[0; 4], &v[..v.len().min(4096)]].concat()
}
/// What RDD 18 means by an angle of the shutter: whole numbers are sixtieths of a degree ("21600"), others degrees ("360.00deg").
fn angle(v: &str) -> Option<String> {
    let n = num(v)?;
    let v = v.trim();
    let d = if v.bytes().all(|b| b.is_ascii_digit()) { n / 60. } else { n };
    (d > 0. && d <= 360.).then(|| trim_num(d, 2))
}
/// "0.0208", "0.02 s", "1/48".
fn seconds(v: &str) -> Option<String> {
    let v = v.trim().trim_end_matches("sec").trim_end_matches('s').trim();
    let (a, b) = v.split_once('/').unwrap_or((v, "1"));
    Some(exposure(num(a)?, num(b)?)).filter(|s| !s.is_empty())
}
fn kelvin(v: &str) -> Option<String> {
    num(v).filter(|k| (500. ..=50_000.).contains(k)).map(|k| format!("{}K", trim_num(k, 0)))
}
/// Canon timed metadata: little-endian groups {id, length, payload}; group 2 holds acquisition metadata.
fn canon_timed(d: &[u8], m: &mut BTreeMap<String, String>) {
    let mut c = Cur::new(d);
    for _ in 0..64 {
        if c.left() < 8 {
            break;
        }
        let (id, n) = (c.lu32(), c.lu32() as usize);
        let v = c.take(n.min(c.left()));
        if id == 2 {
            rdd18(v, m);
        }
    }
}
/// Panasonic semi-pro XML, P2 clip XML and similar: element text.
fn generic_xml(s: &str, m: &mut BTreeMap<String, String>) {
    for (tag, key) in [("CaptureGamma", "x.xml.gamma"), ("CaptureGamut", "x.xml.gamut"), ("Manufacturer", "camera.make"), ("ModelName", "camera.model"), ("SerialNo.", "camera.serial"), ("SerialNo", "camera.serial"), ("ISOSensitivity", "iso"), ("ShutterSpeed", "x.xml.shutter"), ("WhiteBalanceColorTemperature", "white_balance"), ("CreationDate", "date"), ("LensName", "lens")] {
        if let Some(v) = xml_text(s, tag) {
            put(m, key, v);
        }
    }
    if let Some(v) = m.get("x.xml.shutter").cloned() {
        put(m, "shutter", v.trim_end_matches("sec").trim().to_string());
    }
}
/// Documents that cameras write, and not the edit list, subtitle or project that happens to have the name of the movie.
fn camera_xml(b: &[u8]) -> bool {
    let s = String::from_utf8_lossy(b);
    ["<NonRealTimeMeta", "<P2Main", "<CaptureGamma", "<Manufacturer", "<ModelName"].iter().any(|k| s.contains(k)) && !["<xmeml", "<fcpxml", "<plist", "<tt "].iter().any(|k| s.contains(k))
}
fn sidecars(c: &mut Container, path: &Path) {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem().and_then(|s| s.to_str())) else { return };
    let read = |name: String, max: u64| -> Option<Vec<u8>> {
        let r = Reader::open(&dir.join(name)).ok()?;
        Some(r.read_some(0, r.len.min(max) as usize))
    };
    // Sony: C0001.MP4 + C0001M01.XML; others: same stem
    if let Some(b) = ["M01.XML", "M01.xml", ".XML", ".xml"].iter().find_map(|e| read(format!("{stem}{e}"), 1 << 20)).filter(|b| camera_xml(b)) {
        c.blobs.push(("sidecar.xml".into(), b));
    }
    // P2: CONTENTS/VIDEO/0001AB.MXF and CONTENTS/CLIP/0001AB.XML
    else if dir.file_name().is_some_and(|d| d.eq_ignore_ascii_case("VIDEO"))
        && let Some(b) = read(format!("../CLIP/{stem}.XML"), 1 << 20).filter(|b| camera_xml(b))
    {
        c.blobs.push(("sidecar.xml".into(), b));
    }
    if let Some(b) = [".SRT", ".srt"].iter().find_map(|e| read(format!("{stem}{e}"), 16 << 10)).filter(|b| find(b, b"-->").is_some()) {
        c.blobs.push(("sidecar.srt".into(), b));
    }
}
fn normalize(m: &mut BTreeMap<String, String>) {
    let get = |m: &BTreeMap<String, String>, k: &str| m.get(k).cloned().unwrap_or_default();
    // DJI handhelds: QuickTime keys
    for (k, to) in [("com.dji.camera.CameraModel", "camera.model"), ("com.dji.camera.ExposureIndexAsa", "iso"), ("com.dji.camera.SerialNumber", "camera.serial"), ("com.dji.camera.WhiteBalanceKelvin", "white_balance")] {
        let v = get(m, k);
        put(m, to, v);
    }
    if m.keys().any(|k| k.starts_with("com.dji.")) {
        put(m, "camera.make", "DJI");
    }
    // DJI aircraft only state "DJI Mini4 Pro" as encoder
    for k in ["encoder", "software", "udta.mdl", "title"] {
        let v = get(m, k);
        if let Some(r) = v.strip_prefix("DJI ").or_else(|| v.strip_prefix("DJI")) {
            put(m, "camera.make", "DJI");
            put(m, "camera.model", r.trim());
        }
    }
    let code = get(m, "x.dji.model_code");
    if !code.is_empty() {
        put(m, "camera.make", "DJI");
        put(m, "camera.model", code);
    }
    // Blackmagic Camera app and cameras
    for (k, to) in [("iso", "iso"), ("shutterAngle", "shutter_angle"), ("aperture", "aperture"), ("lensType", "lens"), ("whiteBalanceKelvin", "white_balance"), ("cameraType", "camera.model"), ("manufacturer", "camera.make")] {
        let v = get(m, &format!("com.blackmagic-design.camera.{k}"));
        put(m, to, v);
    }
    // keys of RDD 18 and of Apple (AVMetadataFormat.h of macOS 26), of the movie, of a track or of its timed metadata; Inspire 3 has some, too
    let iso = |v: &str| num(v).filter(|n| *n > 0.).map(|n| trim_num(n, 0));
    let stop = |v: &str| num(v.trim().trim_start_matches(['f', 'F', '/'])).filter(|n| *n > 0.).map(|n| format!("f/{}", trim_num(n, 2)));
    let length = |v: &str| num(v).filter(|n| *n > 0.).map(|n| format!("{} mm", trim_num(n, 2)));
    let asks: [(&str, &str, &dyn Fn(&str) -> Option<String>); 9] = [
        ("org.smpte.rdd18.camera.isosensitivity", "iso", &iso),
        ("org.smpte.rdd18.camera.shutterspeed_time", "shutter", &seconds),
        ("org.smpte.rdd18.camera.shutterspeed_angle", "shutter_angle", &angle),
        ("org.smpte.rdd18.camera.whitebalance", "white_balance", &kelvin),
        ("org.smpte.rdd18.lens.irisfnumber", "aperture", &stop),
        ("com.apple.quicktime.camera.lens_irisfnumber", "aperture", &stop),
        ("com.apple.quicktime.camera.iso", "iso", &iso),
        ("com.apple.quicktime.camera.focal_length.35mm_equivalent", "focal_length", &length),
        ("com.apple.proapps.exposureIndex", "iso", &iso),
    ];
    for (k, to, as_it_is) in asks {
        if let Some(v) = as_it_is(&get(m, k)) {
            put(m, to, v);
        }
    }
    let iso = get(m, "com.arri.camera.ExposureIndexAsa");
    put(m, "iso", iso);
    for (k, to) in [("com.arri.camera.CameraModel", "camera.model"), ("com.arri.camera.CameraSerialNumber", "camera.serial"), ("com.arri.camera.LensType", "lens"), ("com.arri.camera.ReelName", "reel")] {
        let v = get(m, k);
        put(m, to, v);
    }
    if m.keys().any(|k| k.starts_with("com.arri.")) {
        put(m, "camera.make", "ARRI");
    }
    // Android
    let make = get(m, "com.android.manufacturer");
    put(m, "camera.make", make);
    let model = get(m, "com.android.model");
    put(m, "camera.model", model);
    // Sony rtmd camera attributes: "ILCE-7SM3 5072108"
    let cam = get(m, "x.rdd18.camera");
    if let Some((model, serial)) = cam.split_once(' ') {
        put(m, "camera.model", model);
        put(m, "camera.serial", serial.trim());
    }
    if m.contains_key("x.rdd18.gamma") && get(m, "camera.model").starts_with("ILC") {
        put(m, "camera.make", "Sony");
    }
    // the lenses of DJI's cameras are built in, and have no name: what is said of them is how long and how fast they are
    let (focal, stop) = (get(m, "focal_length"), get(m, "aperture"));
    if get(m, "camera.make") == "DJI" && !focal.is_empty() {
        put(m, "lens", format!("{focal} {stop}"));
    }
    let t = get(m, "creation_time");
    put(m, "date", t);
}
/// Sony MP4 has no timecode track: LTC from the XML becomes a synthetic one.
fn timecode_fallback(c: &mut Container) {
    if c.tracks.iter().any(|t| t.timecode.is_some()) {
        return;
    }
    let (Some(tab), Some(ltc)) = (c.meta.get("x.sony.ltc_table").cloned(), c.meta.get("x.sony.ltc").cloned()) else { return };
    let Some(fps) = tab.split(' ').next().and_then(|s| s.parse::<i32>().ok()).filter(|f| (1..=240).contains(f)) else { return };
    // tcFps is nominal: follow the video's 1000/1001 flavour
    let ntsc = c.nth(Kind::Video, 0).is_some_and(|t| frame_index(t).rate.den == 1001);
    let rate = if ntsc && matches!(fps, 24 | 30 | 60) { FrameRate::new(fps * 1000, 1001) } else { FrameRate::new(fps, 1) };
    if let Some((n, drop)) = sony_ltc(&ltc, rate) {
        c.tracks.push(synthetic_tc(*b"nrtm", n, rate, drop, c.duration));
    }
}
/// Timecode that does not come from a media track.
pub fn synthetic_tc(fourcc: [u8; 4], n: i64, rate: FrameRate, drop: bool, dur: Time) -> Track {
    Track { id: 0, kind: Kind::Timecode, fourcc, codec: "timecode".into(), timescale: rate.num as i64, samples: Arc::new(vec![]), atoms: vec![], framing: Framing::Raw, video: None, audio: None, language: String::new(), start: Time::ZERO, duration: dur, timecode: Some((n, rate, drop)), meta_head: vec![], open_gop: None, desc_runs: vec![], joins: vec![], nominal_rate: None, ts: None }
}
