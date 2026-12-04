//! What a layer of Photoshop is besides its pixels, and how much of it a layer on a track of its own can keep: masks with their density and feather, vector
//! masks, fill opacity, layers that are a fill of colour or of a gradient, clipping to a base that is not opaque, adjustments inside of a clipping group, and
//! modes that a timeline has not or that lie over nothing in the document (their colours are mixed with what lies below them there). What cannot be kept is
//! said, layer by layer. And the document drawn from its layers, where it was saved without its flattened picture.
//!
//! Sources: Adobe, "Photoshop File Formats Specification" (Layer records, Additional Layer Information: iOpa, vmsk/vsms, SoCo, GdFl, lfx2, knko, levl, thrs,
//! post, nvrt; Descriptor structure; Path resource format; image resource 1057); ISO 32000-1, 11.3.5 (blend modes, separable and not).
use super::*;

/// What a layer record says besides its pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct More {
    /// Fill opacity, 0 to 255.
    pub fill: u8,
    /// Of the user mask and of the vector mask: density (0 to 255) and feather (pixels).
    pub density: u8,
    pub feather: f32,
    pub vector_density: u8,
    pub vector_feather: f32,
    /// The user mask where there is a vector mask as well: top, left, bottom, right, what is outside, off.
    pub real: Option<(i32, i32, i32, i32, u8, bool)>,
    pub vector: Option<Vector>,
    pub content: Option<Content>,
    /// Layer styles that are on, by name.
    pub styles: Vec<&'static str>,
    pub knockout: u8,
    /// An adjustment: its key and data.
    pub adjust: Option<([u8; 4], Vec<u8>)>,
    /// What else there is that cannot be kept (a pattern, advanced blending), in words.
    pub other: Vec<String>,
    /// It is drawn by a vector of its own (a shape, a fill): its pixels, where it has some, are what that makes of it.
    pub shape: bool,
    /// A group that is an artboard (artb, artd, abdd): a canvas of its own with a colour behind it and nothing beyond its edges.
    pub artboard: bool,
}
impl Default for More {
    fn default() -> Self {
        More { fill: 255, density: 255, feather: 0.0, vector_density: 255, vector_feather: 0.0, real: None, vector: None, content: None, styles: vec![], knockout: 0, adjust: None, other: vec![], shape: false, artboard: false }
    }
}
/// A vector mask: closed shapes of cubic curves, in shares of the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct Vector {
    pub shapes: Vec<Vec<[[f64; 2]; 3]>>,
    pub invert: bool,
    pub off: bool,
}
/// A layer that is a fill.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Colour([f32; 3]),
    Gradient(Gradient),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    /// lin, rad, ang, rfl, dmn
    pub kind: String,
    /// Degrees counter-clockwise.
    pub angle: f64,
    pub scale: f64,
    pub reverse: bool,
    /// In shares of the canvas, from its middle.
    pub offset: [f64; 2],
    /// Place 0..1, colour, mid point 0..1.
    pub colours: Vec<(f64, [f32; 3], f64)>,
    pub alphas: Vec<(f64, f32, f64)>,
}
impl More {
    pub(crate) fn read(&mut self, key: &[u8; 4], d: &[u8], le: bool) {
        let mut c = Cur { d, p: 0, le };
        self.shape |= matches!(key, b"vscg" | b"vogk" | b"vstk" | b"SoCo" | b"GdFl" | b"PtFl");
        match key {
            b"iOpa" => self.fill = d.first().copied().unwrap_or(255),
            b"vmsk" | b"vsms" => self.vector = vector(d, le),
            b"SoCo" => {
                let _ = c.u32();
                if let Ok(x) = descriptor(&mut c) {
                    if let Some(rgb) = get(&x, "Clr ").and_then(colour) {
                        self.content = Some(Content::Colour(rgb))
                    }
                }
            }
            b"GdFl" => {
                let _ = c.u32();
                match descriptor(&mut c).ok().and_then(|x| gradient(&x)) {
                    Some(g) => self.content = Some(Content::Gradient(g)),
                    None => self.other.push("a gradient fill of a kind that is not read".into()),
                }
            }
            b"PtFl" => self.other.push("a fill of a pattern".into()),
            b"knko" => self.knockout = d.first().copied().unwrap_or(0),
            b"artb" | b"artd" | b"abdd" => self.artboard = true,
            b"lfx2" | b"lmfx" => {
                let _ = (c.u32(), c.u32());
                let on = |v: &Val| match v {
                    Val::Obj(_, o) => !matches!(get(o, "enab"), Some(Val::Bool(false))),
                    _ => false,
                };
                if let Ok(x) = descriptor(&mut c) {
                    let master = !matches!(get(&x, "masterFXSwitch"), Some(Val::Bool(false)));
                    for (k, name) in STYLES {
                        let any = match get(&x, k) {
                            Some(v @ Val::Obj(..)) => on(v),
                            Some(Val::List(l)) => l.iter().any(on),
                            _ => false,
                        };
                        if master && any && !self.styles.contains(&name) {
                            self.styles.push(name)
                        }
                    }
                } else {
                    self.styles.push("a layer style")
                }
            }
            b"lrFX" if self.styles.is_empty() => self.styles.push("a layer style"),
            b"brst" if !d.is_empty() => self.other.push("channels that are left out of its blending".into()),
            b"infx" | b"clbl" => {
                // (blend interior elements as a group, or not the clipped ones)
                let v = d.first().copied().unwrap_or(0);
                if (key == b"infx" && v != 0) || (key == b"clbl" && v == 0) {
                    self.other.push("advanced blending of its group".into())
                }
            }
            _ => {}
        }
    }
}
/// Keys of effects in `lfx2`, by name (single ones and lists of them).
const STYLES: [(&str, &str); 18] = [
    ("DrSh", "drop shadow"),
    ("dropShadowMulti", "drop shadow"),
    ("IrSh", "inner shadow"),
    ("innerShadowMulti", "inner shadow"),
    ("OrGl", "outer glow"),
    ("IrGl", "inner glow"),
    ("ebbl", "bevel and emboss"),
    ("ChFX", "satin"),
    ("SoFi", "colour overlay"),
    ("solidFillMulti", "colour overlay"),
    ("GrFl", "gradient overlay"),
    ("gradientFillMulti", "gradient overlay"),
    ("patternFill", "pattern overlay"),
    ("FrFX", "stroke"),
    ("frameFXMulti", "stroke"),
    ("BrFX", "bevel and emboss"),
    ("ebblMulti", "bevel and emboss"),
    ("sofiMulti", "colour overlay"),
];
/// Resource 1057 (version info): whether the flattened picture is the document.
pub(crate) fn merged(res: &[u8]) -> bool {
    resource(res, 1057).filter(|d| d.len() >= 5).is_none_or(|d| d[4] != 0)
}
/// An image resource by its number (Photoshop File Formats Specification, "Image Resource Blocks").
pub(crate) fn resource(res: &[u8], want: u16) -> Option<&[u8]> {
    let mut c = Cur { d: res, p: 0, le: false };
    while c.p + 12 <= res.len() {
        let Ok(sig) = c.word() else { break };
        if &sig != b"8BIM" {
            break;
        }
        let (Ok(id), Ok(n)) = (c.u16(), c.u8()) else { break };
        // the name, padded to an even length with its length
        if c.take(n as usize + (n as usize + 1) % 2).is_err() {
            break;
        }
        let Ok(len) = c.u32() else { break };
        let Ok(data) = c.take(len as usize) else { break };
        let _ = c.take(len as usize % 2);
        if id == want {
            return Some(data);
        }
    }
    None
}
/// Places of `grey_curve`.
const GREY: usize = 4096;
/// The tone curve of an ICC profile of grey (its grayTRCTag, `kTRC`) from the code of a document to the light it means, as codes of sRGB (IEC 61966-2-1)
/// at 4096 places. None: no profile of grey, or one that is not read. ICC.1:2010 (profile version 4.3): 7.2 (header: data colour space at byte 16, the
/// connection space at byte 20, `XYZ ` or `Lab `), 7.3 (tag table at byte 128), 9.2.29 (grayTRCTag), 10.6 (curveType: none is the identity, one entry a gamma
/// as u8Fixed8Number, more a table of uInt16), 10.18 (parametricCurveType, functions 0 to 4 of s15Fixed16Number); Annex F (monochrome profiles: the curve
/// gives the achromatic channel of the connection space, Y of XYZ, L* of Lab, 0 to 1 for 0 to 100). L* to Y: the inverse of L* of CIE 15:2004, 8.2.1.1
/// (L* = 116 (Y/Yn)^(1/3) - 16 above Y/Yn = 0.008856, 903.3 Y/Yn below).
pub(crate) fn grey_curve(icc: &[u8]) -> Option<Vec<f32>> {
    let be32 = |at: usize| icc.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    if icc.get(16..20)? != b"GRAY" {
        return None;
    }
    let lab = icc.get(20..24)? == b"Lab ";
    let n = be32(128)? as usize;
    let (at, len) = (0..n.min(256)).find_map(|i| (icc.get(132 + 12 * i..136 + 12 * i)? == b"kTRC").then(|| Some((be32(136 + 12 * i)? as usize, be32(140 + 12 * i)? as usize))).flatten())?;
    let t = icc.get(at..at.checked_add(len)?)?;
    let u16_at = |k: usize| t.get(k..k + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as f64);
    let s15 = |k: usize| t.get(k..k + 4).map(|b| i32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f64 / 65536.0);
    let f: Box<dyn Fn(f64) -> f64> = match t.get(0..4)? {
        b"curv" => {
            let count = u32::from_be_bytes(t.get(8..12)?.try_into().ok()?) as usize;
            match count {
                0 => Box::new(|x| x),
                1 => {
                    let g = u16_at(12)? / 256.0;
                    Box::new(move |x: f64| x.powf(g))
                }
                _ => {
                    let v: Vec<f64> = (0..count.min(65536)).map(|k| u16_at(12 + 2 * k).map(|y| y / 65535.0)).collect::<Option<_>>()?;
                    Box::new(move |x: f64| {
                        let p = x.clamp(0.0, 1.0) * (v.len() - 1) as f64;
                        let k = (p.floor() as usize).min(v.len() - 2);
                        v[k] + (v[k + 1] - v[k]) * (p - k as f64)
                    })
                }
            }
        }
        b"para" => {
            let kind = u16_at(8)? as u32;
            let p: Vec<f64> = (0..[1, 3, 4, 5, 7].get(kind as usize).copied()?).map(|k| s15(12 + 4 * k)).collect::<Option<_>>()?;
            let (g, a, b, c, d, e, f) = (p[0], *p.get(1).unwrap_or(&1.0), *p.get(2).unwrap_or(&0.0), *p.get(3).unwrap_or(&0.0), *p.get(4).unwrap_or(&0.0), *p.get(5).unwrap_or(&0.0), *p.get(6).unwrap_or(&0.0));
            Box::new(move |x: f64| match kind {
                0 => x.powf(g),
                1 => if x >= -b / a { (a * x + b).max(0.0).powf(g) } else { 0.0 },
                2 => if x >= -b / a { (a * x + b).max(0.0).powf(g) + c } else { c },
                3 => if x >= d { (a * x + b).max(0.0).powf(g) } else { c * x },
                _ => if x >= d { (a * x + b).max(0.0).powf(g) + e } else { c * x + f },
            })
        }
        _ => return None,
    };
    let srgb = |y: f64| if y <= 0.003_130_8 { 12.92 * y } else { 1.055 * y.powf(1.0 / 2.4) - 0.055 };
    let light = |v: f64| match lab {
        true => lightness_to_y(100.0 * v),
        false => v,
    };
    Some((0..GREY).map(|k| srgb(light(f(k as f64 / (GREY - 1) as f64).clamp(0.0, 1.0))) as f32).collect())
}
/// Y (of white 1) of a lightness L* (0 to 100): CIE 15:2004, 8.2.1.1, turned round.
pub(crate) fn lightness_to_y(l: f64) -> f64 {
    if l > 903.3 * 0.008856 { ((l + 16.0) / 116.0).powi(3) } else { l / 903.3 }
}
/// A code of grey through `grey_curve`.
pub(crate) fn through(g: &[f32], v: f32) -> f32 {
    let p = v.clamp(0.0, 1.0) * (g.len() - 1) as f32;
    let k = (p.floor() as usize).min(g.len() - 2);
    g[k] + (g[k + 1] - g[k]) * (p - k as f32)
}

// ------------------------------------------------------------------ descriptors
#[derive(Clone, Debug, PartialEq)]
enum Val {
    Num(f64),
    Unit([u8; 4], f64),
    Text(String),
    Bool(bool),
    Enum(String),
    Obj(String, Vec<(String, Val)>),
    List(Vec<Val>),
    Other,
}
fn key(c: &mut Cur) -> Res<String> {
    let n = c.u32()? as usize;
    let b = c.take(if n == 0 { 4 } else { n.min(1 << 16) })?;
    Ok(latin(b))
}
fn unicode(c: &mut Cur) -> Res<String> {
    let n = (c.u32()? as usize).min(1 << 16);
    let t: Vec<u16> = (0..n).map(|_| c.u16()).collect::<Res<_>>()?;
    Ok(String::from_utf16_lossy(&t).trim_end_matches('\0').to_string())
}
fn descriptor(c: &mut Cur) -> Res<Vec<(String, Val)>> {
    descriptor_in(c, 0)
}
fn descriptor_in(c: &mut Cur, deep: u32) -> Res<Vec<(String, Val)>> {
    if deep > 16 {
        return bad("a descriptor is nested too deeply");
    }
    unicode(c)?;
    key(c)?;
    let n = c.u32()?.min(4096);
    let mut out = vec![];
    for _ in 0..n {
        let k = key(c)?;
        let v = value(c, deep)?;
        out.push((k, v));
    }
    Ok(out)
}
fn value(c: &mut Cur, deep: u32) -> Res<Val> {
    let ty = c.word()?;
    Ok(match &ty {
        b"Objc" | b"GlbO" => {
            let mut d = c.clone();
            unicode(&mut d)?;
            let class = key(&mut d)?;
            let o = descriptor_in(c, deep + 1)?;
            Val::Obj(class, o)
        }
        b"VlLs" => {
            let n = c.u32()?.min(4096);
            Val::List((0..n).map(|_| value(c, deep + 1)).collect::<Res<_>>()?)
        }
        b"doub" => Val::Num(f64::from_be_bytes(c.arr()?)),
        b"UntF" => Val::Unit(c.word()?, f64::from_be_bytes(c.arr()?)),
        b"UnFl" => {
            let u = c.word()?;
            let n = c.u32()?.min(4096);
            let v: Vec<f64> = (0..n).map(|_| c.arr().map(f64::from_be_bytes)).collect::<Res<_>>()?;
            Val::Unit(u, v.first().copied().unwrap_or(0.0))
        }
        b"TEXT" => Val::Text(unicode(c)?),
        b"enum" => {
            key(c)?;
            Val::Enum(key(c)?)
        }
        b"long" => Val::Num(c.i32()? as f64),
        b"comp" => Val::Num(i64::from_be_bytes(c.arr()?) as f64),
        b"bool" => Val::Bool(c.u8()? != 0),
        b"type" | b"GlbC" => {
            unicode(c)?;
            key(c)?;
            Val::Other
        }
        b"alis" | b"tdta" | b"Pth " => {
            let n = c.u32()? as usize;
            c.take(n)?;
            Val::Other
        }
        b"obj " => {
            let n = c.u32()?.min(64);
            for _ in 0..n {
                match &c.word()? {
                    b"prop" => {
                        unicode(c)?;
                        key(c)?;
                        key(c)?;
                    }
                    b"Clss" => {
                        unicode(c)?;
                        key(c)?;
                    }
                    b"Enmr" => {
                        unicode(c)?;
                        key(c)?;
                        key(c)?;
                        key(c)?;
                    }
                    b"rele" => {
                        unicode(c)?;
                        key(c)?;
                        c.u32()?;
                    }
                    b"Idnt" | b"indx" => {
                        c.u32()?;
                    }
                    b"name" => {
                        unicode(c)?;
                        key(c)?;
                        unicode(c)?;
                    }
                    _ => return bad("a reference is not known"),
                }
            }
            Val::Other
        }
        b"ObAr" => return bad("an object array is not read"),
        _ => return bad("a value of a descriptor is not known"),
    })
}
fn get<'a>(o: &'a [(String, Val)], k: &str) -> Option<&'a Val> {
    o.iter().find(|x| x.0 == k).map(|x| &x.1)
}
fn num(v: Option<&Val>) -> Option<f64> {
    match v? {
        Val::Num(x) | Val::Unit(_, x) => Some(*x),
        _ => None,
    }
}
/// An RGB colour of a descriptor ('RGBC': 0 to 255; 'HSBC'; 'Grsc'), 0 to 1.
fn colour(v: &Val) -> Option<[f32; 3]> {
    let Val::Obj(class, o) = v else { return None };
    match class.as_str() {
        "RGBC" => Some([num(get(o, "Rd  ").or(get(o, "redFloat")))?, num(get(o, "Grn ").or(get(o, "greenFloat")))?, num(get(o, "Bl  ").or(get(o, "blueFloat")))?].map(|x| if get(o, "redFloat").is_some() { x as f32 } else { x as f32 / 255.0 })),
        "Grsc" => {
            let g = 1.0 - num(get(o, "Gry "))? as f32 / 100.0;
            Some([g; 3])
        }
        "HSBC" => {
            let (h, s, b) = (num(get(o, "H   "))? / 360.0, num(get(o, "Strt"))? / 100.0, num(get(o, "Brgh"))? / 100.0);
            let f = |n: f64| {
                let k = (n + h * 6.0) % 6.0;
                (b - b * s * (k.min(4.0 - k).clamp(0.0, 1.0))) as f32
            };
            Some([f(5.0), f(3.0), f(1.0)])
        }
        _ => None,
    }
}
fn gradient(x: &[(String, Val)]) -> Option<Gradient> {
    let Some(Val::Obj(_, g)) = get(x, "Grad") else { return None };
    let kind = match get(x, "Type") {
        Some(Val::Enum(e)) => match e.as_str() {
            "Lnr" => "lin",
            "Rdl" => "rad",
            "Angl" => "ang",
            "Rflc" => "rfl",
            "Dmnd" => "dmn",
            _ => return None,
        },
        _ => "lin",
    };
    let list = |k: &str| match get(g, k) {
        Some(Val::List(l)) => l.clone(),
        _ => vec![],
    };
    let mut colours: Vec<(f64, [f32; 3], f64)> = list("Clrs").iter().filter_map(|s| match s {
        Val::Obj(_, o) => Some((num(get(o, "Lctn"))? / 4096.0, get(o, "Clr ").and_then(colour)?, num(get(o, "Mdpn")).unwrap_or(50.0) / 100.0)),
        _ => None,
    }).collect();
    let mut alphas: Vec<(f64, f32, f64)> = list("Trns").iter().filter_map(|s| match s {
        Val::Obj(_, o) => Some((num(get(o, "Lctn"))? / 4096.0, num(get(o, "Opct"))? as f32 / 100.0, num(get(o, "Mdpn")).unwrap_or(50.0) / 100.0)),
        _ => None,
    }).collect();
    if colours.is_empty() {
        return None;
    }
    if alphas.is_empty() {
        alphas = vec![(0.0, 1.0, 0.5), (1.0, 1.0, 0.5)]
    }
    colours.sort_by(|a, b| a.0.total_cmp(&b.0));
    alphas.sort_by(|a, b| a.0.total_cmp(&b.0));
    let off = match get(x, "Ofst") {
        Some(Val::Obj(_, o)) => [num(get(o, "Hrzn")).unwrap_or(0.0) / 100.0, num(get(o, "Vrtc")).unwrap_or(0.0) / 100.0],
        _ => [0.0; 2],
    };
    Some(Gradient {
        kind: kind.into(),
        angle: num(get(x, "Angl")).unwrap_or(90.0),
        scale: num(get(x, "Scl ")).unwrap_or(100.0) / 100.0,
        reverse: matches!(get(x, "Rvrs"), Some(Val::Bool(true))),
        offset: off,
        colours,
        alphas,
    })
}
impl Gradient {
    /// At a place 0..1 along it: straight colour and alpha.
    fn at(&self, t: f64) -> [f32; 4] {
        let t = if self.reverse { 1.0 - t } else { t }.clamp(0.0, 1.0);
        // between two stops by the mid point: where half of the way is
        fn between<T: Copy>(s: &[(f64, T, f64)], t: f64, mix: impl Fn(T, T, f32) -> T) -> T {
            if t <= s[0].0 {
                return s[0].1;
            }
            for w in s.windows(2) {
                if t <= w[1].0 {
                    let span = (w[1].0 - w[0].0).max(1e-9);
                    let u = ((t - w[0].0) / span).clamp(0.0, 1.0);
                    let m = w[0].2.clamp(0.01, 0.99);
                    let k = u.powf(0.5f64.ln() / m.ln());
                    return mix(w[0].1, w[1].1, k as f32);
                }
            }
            s[s.len() - 1].1
        }
        let c = between(&self.colours, t, |a: [f32; 3], b, k| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k));
        let a = between(&self.alphas, t, |a: f32, b, k| a + (b - a) * k);
        [c[0], c[1], c[2], a]
    }
}

// ------------------------------------------------------------------ vector masks
/// Path records of 26 bytes (Adobe, "Path resource format"): knots in 8.24 fixed shares of the canvas, vertical first.
fn vector(d: &[u8], le: bool) -> Option<Vector> {
    let mut c = Cur { d, p: 0, le };
    let _version = c.u32().ok()?;
    let flags = c.u32().ok()?;
    let mut shapes: Vec<Vec<[[f64; 2]; 3]>> = vec![];
    let fixed = |c: &mut Cur| -> Option<f64> { Some(c.i32().ok()? as f64 / 16_777_216.0) };
    while c.p + 26 <= d.len() {
        let sel = c.u16().ok()?;
        match sel {
            0 | 3 => {
                c.take(24).ok()?;
                shapes.push(vec![])
            }
            1 | 2 | 4 | 5 => {
                let mut k = [[0.0; 2]; 3];
                for p in &mut k {
                    let y = fixed(&mut c)?;
                    let x = fixed(&mut c)?;
                    *p = [x, y];
                }
                if let Some(s) = shapes.last_mut() {
                    s.push(k)
                }
            }
            _ => {
                c.take(24).ok()?;
            }
        }
    }
    Some(Vector { shapes, invert: flags & 1 != 0, off: flags & 4 != 0 })
}
impl Vector {
    /// Coverage of the canvas (w, h) over a rectangle of it, by the rule of non-zero winding; 4 rows in a pixel, the exact share along them.
    pub(crate) fn raster(&self, w: u32, h: u32, [x0, y0, rw, rh]: [i64; 4]) -> Vec<f32> {
        let mut edges: Vec<([f64; 2], [f64; 2])> = vec![];
        for s in self.shapes.iter().filter(|s| s.len() > 1) {
            for i in 0..s.len() {
                let (a, b) = (s[i], s[(i + 1) % s.len()]);
                // anchor, leaving control of a; preceding control, anchor of b
                let p = [a[1], a[2], b[0], b[1]].map(|q| [q[0] * w as f64, q[1] * h as f64]);
                let n = 16;
                let mut last = p[0];
                for k in 1..=n {
                    let t = k as f64 / n as f64;
                    let u = 1.0 - t;
                    let q = [0, 1].map(|j| u * u * u * p[0][j] + 3.0 * u * u * t * p[1][j] + 3.0 * u * t * t * p[2][j] + t * t * t * p[3][j]);
                    edges.push((last, q));
                    last = q;
                }
            }
        }
        let (rw, rh) = (rw.max(0) as usize, rh.max(0) as usize);
        let mut out = vec![0f32; rw * rh];
        const SUB: usize = 4;
        let mut cross: Vec<(f64, i32)> = vec![];
        for row in 0..rh {
            for s in 0..SUB {
                let y = (y0 + row as i64) as f64 + (s as f64 + 0.5) / SUB as f64;
                cross.clear();
                for (a, b) in &edges {
                    if (a[1] <= y) != (b[1] <= y) {
                        let x = a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                        cross.push((x, if b[1] > a[1] { 1 } else { -1 }));
                    }
                }
                cross.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut wind = 0;
                for i in 0..cross.len() {
                    wind += cross[i].1;
                    if wind != 0 && i + 1 < cross.len() {
                        // inside from here to the next crossing
                        let (a, b) = (cross[i].0 - x0 as f64, cross[i + 1].0 - x0 as f64);
                        let (a, b) = (a.max(0.0), b.min(rw as f64));
                        let mut x = a;
                        while x < b {
                            let px = x.floor();
                            let end = (px + 1.0).min(b);
                            if let Some(v) = out.get_mut(row * rw + px as usize) {
                                *v += ((end - x) / SUB as f64) as f32
                            }
                            x = end;
                        }
                    }
                }
            }
        }
        if self.invert {
            out.iter_mut().for_each(|v| *v = 1.0 - v.clamp(0.0, 1.0));
        }
        out.iter_mut().for_each(|v| *v = v.clamp(0.0, 1.0));
        out
    }
}
/// Photoshop's feather of a mask, in pixels, as the standard deviation of a Gaussian: as large, measured against what Photoshop drew of masks feathered by
/// 4, 21 and 48 pixels (0.5 and 1.3 of it are 4 to 20 times as far from that).
pub(crate) fn feather_sigma(f: f32) -> f32 {
    f
}
/// A Gaussian blur of a plane, in place; beyond its borders it goes on as it is there.
pub(crate) fn blur(v: &mut [f32], w: usize, h: usize, sigma: f32) {
    if sigma <= 0.0 || w == 0 || h == 0 {
        return;
    }
    let r = (3.0 * sigma).ceil() as i64;
    let k: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = k.iter().sum();
    let k: Vec<f32> = k.iter().map(|x| x / sum).collect();
    let mut tmp = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            tmp[y * w + x] = (-r..=r).map(|i| v[y * w + (x as i64 + i).clamp(0, w as i64 - 1) as usize] * k[(i + r) as usize]).sum();
        }
    }
    for y in 0..h {
        for x in 0..w {
            v[y * w + x] = (-r..=r).map(|i| tmp[(y as i64 + i).clamp(0, h as i64 - 1) as usize * w + x] * k[(i + r) as usize]).sum();
        }
    }
}

// ------------------------------------------------------------------ blending
/// Separable modes on code values (ISO 32000-1 11.3.5.2; Adobe's descriptions of those that the PDF has not); b below, s above.
fn separable(mode: &str, b: f32, s: f32) -> f32 {
    match mode {
        "mul" => b * s,
        "scrn" => b + s - b * s,
        "over" => separable("hLit", s, b),
        "dark" => b.min(s),
        "lite" => b.max(s),
        "div" => if b <= 0.0 { 0.0 } else if s >= 1.0 { 1.0 } else { (b / (1.0 - s)).min(1.0) },
        "idiv" => if b >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - b) / s).min(1.0) },
        "hLit" => if s <= 0.5 { b * 2.0 * s } else { separable("scrn", b, 2.0 * s - 1.0) },
        "sLit" => {
            if s <= 0.5 {
                b - (1.0 - 2.0 * s) * b * (1.0 - b)
            } else {
                let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
                b + (2.0 * s - 1.0) * (d - b)
            }
        }
        "diff" => (b - s).abs(),
        "smud" => b + s - 2.0 * b * s,
        "lbrn" => (b + s - 1.0).max(0.0),
        "lddg" => (b + s).min(1.0),
        "vLit" => if s <= 0.5 { separable("idiv", b, 2.0 * s) } else { separable("div", b, 2.0 * s - 1.0) },
        "lLit" => (b + 2.0 * s - 1.0).clamp(0.0, 1.0),
        "pLit" => if s <= 0.5 { b.min(2.0 * s) } else { b.max(2.0 * s - 1.0) },
        "hMix" => if b + s >= 1.0 { 1.0 } else { 0.0 },
        "fsub" => (b - s).max(0.0),
        "fdiv" => if s <= 0.0 { if b > 0.0 { 1.0 } else { 0.0 } } else { (b / s).min(1.0) },
        _ => s,
    }
}
fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
fn clip_colour(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    let mut o = c;
    if n < 0.0 {
        o = o.map(|v| l + (v - l) * l / (l - n).max(1e-9))
    }
    if x > 1.0 {
        o = o.map(|v| l + (v - l) * (1.0 - l) / (x - l).max(1e-9))
    }
    o
}
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_colour(c.map(|v| v + d))
}
fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}
fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    if x - n <= 1e-9 {
        return [0.0; 3];
    }
    c.map(|v| (v - n) * s / (x - n))
}
/// B(b, s) of a mode, of the colours as a whole.
pub fn blend(mode: &str, b: [f32; 3], s: [f32; 3]) -> [f32; 3] {
    match mode {
        "hue" => set_lum(set_sat(s, sat(b)), lum(b)),
        "sat" => set_lum(set_sat(b, sat(s)), lum(b)),
        "colr" => set_lum(s, lum(b)),
        "lum" => set_lum(b, lum(s)),
        "dkCl" => if lum(s) < lum(b) { s } else { b },
        "lgCl" => if lum(s) > lum(b) { s } else { b },
        m => [0, 1, 2].map(|i| separable(m.trim(), b[i], s[i])),
    }
}
/// `s` (straight) over the backdrop `b` (premultiplied) with a mode (ISO 32000-1 11.3.6).
fn over(b: [f32; 4], s: [f32; 4], mode: &str) -> [f32; 4] {
    let (ab, a) = (b[3], s[3]);
    if a <= 0.0 {
        return b;
    }
    let cb = if ab > 1e-6 { [b[0] / ab, b[1] / ab, b[2] / ab] } else { [0.0; 3] };
    let mixed = if matches!(mode, "norm" | "pass" | "diss") || ab <= 0.0 { [s[0], s[1], s[2]] } else { blend(mode, cb, [s[0], s[1], s[2]]) };
    let cs = [0, 1, 2].map(|i| (1.0 - ab) * s[i] + ab * mixed[i]);
    let ao = a + ab * (1.0 - a);
    let p = [0, 1, 2].map(|i| a * cs[i] + (1.0 - a) * b[i]);
    [p[0], p[1], p[2], ao]
}

// ------------------------------------------------------------------ a layer on the canvas
/// A layer's straight colour and alpha over the canvas, with its masks and its fill opacity, without its opacity. None: nothing of it is there.
pub(crate) struct Laid {
    pub px: Vec<[f32; 4]>,
}
impl Psd<'_> {
    fn colours(&self) -> usize {
        if matches!(self.mode, 1 | 8) { 1 } else { 3 }
    }
    /// Is it a layer that is drawn: pixels, or a fill of the canvas (a shape without pixels of its own is not drawn: its outline may be more than one).
    pub fn painted(&self, l: &Layer) -> bool {
        (l.width > 0 && l.height > 0 && !l.adjustment) || (l.more.content.is_some() && !l.adjustment && l.more.vector.as_ref().is_none_or(|v| v.off))
    }
    /// A vector mask that is drawn here: of one shape (several are put together by operations that are not read).
    fn drawn_vector(l: &Layer) -> Option<&Vector> {
        l.more.vector.as_ref().filter(|v| !v.off && v.shapes.iter().filter(|s| !s.is_empty()).count() == 1)
    }
    /// The vector mask over the whole canvas, with its density and feather.
    fn vector_mask(&self, l: &Layer) -> Option<Vec<f32>> {
        let v = Self::drawn_vector(l)?;
        let (w, h) = (self.width, self.height);
        let mut m = v.raster(w, h, [0, 0, w as i64, h as i64]);
        blur(&mut m, w as usize, h as usize, feather_sigma(l.more.vector_feather));
        let k = l.more.vector_density as f32 / 255.0;
        if k < 1.0 {
            m.iter_mut().for_each(|x| *x = 1.0 - k * (1.0 - *x));
        }
        Some(m)
    }
    /// Pixels of its own: a fill or a shape that has them is drawn by them (they are what it looks like, its vector mask among it).
    fn own_pixels(l: &Layer) -> bool {
        l.width > 0 && l.height > 0 && l.channels.iter().any(|c| c.id >= 0)
    }
    /// A layer laid on the canvas.
    pub(crate) fn laid(&self, l: &Layer, inflate: &Inflate) -> Res<Laid> {
        let (w, h) = (self.width as usize, self.height as usize);
        if (w * h) as u64 > MOST {
            return bad("the canvas is too large");
        }
        let mut px = vec![[0f32; 4]; w * h];
        let own = Self::own_pixels(l);
        match l.more.content.as_ref().filter(|_| !own) {
            Some(c) => {
                let m = self.user_mask(l, [0, 0, w as i64, h as i64], inflate)?;
                for (i, p) in px.iter_mut().enumerate() {
                    let (x, y) = ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
                    *p = match c {
                        Content::Colour(c) => [c[0], c[1], c[2], 1.0],
                        Content::Gradient(g) => g.at(g.place(x, y, w as f64, h as f64)),
                    };
                    p[3] *= m.as_ref().map_or(1.0, |m| m[i]);
                }
            }
            None => {
                let x = self.pixels(l, inflate)?;
                let lw = x.width as usize;
                for (j, c) in x.px.iter().enumerate() {
                    let (cx, cy) = (l.left as i64 + (j % lw.max(1)) as i64, l.top as i64 + (j / lw.max(1)) as i64);
                    if (0..w as i64).contains(&cx) && (0..h as i64).contains(&cy) {
                        px[cy as usize * w + cx as usize] = *c
                    }
                }
            }
        }
        // (of a shape its pixels are what its outline makes of it)
        if let Some(m) = self.vector_mask(l).filter(|_| !(own && l.more.shape)) {
            px.iter_mut().zip(&m).for_each(|(p, m)| p[3] *= m);
        }
        if self.colours() == 1 {
            px.iter_mut().for_each(|p| (p[1], p[2]) = (p[0], p[0]));
        }
        Ok(Laid { px })
    }
}
impl Gradient {
    /// Where a pixel of the canvas lies along it.
    fn place(&self, x: f64, y: f64, w: f64, h: f64) -> f64 {
        let (cx, cy) = (w * (0.5 + self.offset[0]), h * (0.5 + self.offset[1]));
        let a = self.angle.to_radians();
        let (dx, dy) = (a.cos(), -a.sin());
        // as long as the line through the middle at that angle within the canvas
        let half = ((w * dx).abs() + (h * dy).abs()) * 0.5 * self.scale.max(1e-3);
        let (u, v) = (x - cx, y - cy);
        match self.kind.as_str() {
            "rad" => (u.hypot(v) / half).min(1.0),
            "ang" => ((-(v.atan2(u)) - a).rem_euclid(std::f64::consts::TAU)) / std::f64::consts::TAU,
            "rfl" => ((u * dx + v * dy) / half).abs(),
            "dmn" => (((u * dx + v * dy).abs() + (-u * dy + v * dx).abs()) / half).min(1.0),
            _ => ((u * dx + v * dy) / half + 1.0) * 0.5,
        }
    }
}

// ------------------------------------------------------------------ adjustments
/// What an adjustment does to straight colour, where it is read here.
fn adjusted(key: &[u8; 4], d: &[u8], c: [f32; 3]) -> Option<[f32; 3]> {
    let mut r = Cur { d, p: 0, le: false };
    match key {
        b"nvrt" => Some(c.map(|v| 1.0 - v)),
        b"thrs" => {
            let level = r.u16().ok()? as f32 / 255.0;
            let l = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
            Some([if l >= level { 1.0 } else { 0.0 }; 3])
        }
        b"post" => {
            let n = r.u16().ok()?.max(2) as f32;
            Some(c.map(|v| ((v * n).floor().min(n - 1.0) / (n - 1.0)).clamp(0.0, 1.0)))
        }
        b"levl" => {
            r.u16().ok()?;
            let mut rec = [[0f32; 5]; 4];
            for x in &mut rec {
                for v in x.iter_mut() {
                    *v = r.u16().ok()? as f32;
                }
            }
            let one = |v: f32, x: [f32; 5]| {
                let (lo, hi, olo, ohi, g) = (x[0] / 255.0, x[1].max(x[0] + 1.0) / 255.0, x[2] / 255.0, x[3] / 255.0, (x[4] / 100.0).max(0.01));
                let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0).powf(1.0 / g);
                olo + t * (ohi - olo)
            };
            Some([0, 1, 2].map(|i| one(one(c[i], rec[0]), rec[i + 1])))
        }
        _ => None,
    }
}
fn adjust_name(k: &[u8; 4]) -> &'static str {
    match k {
        b"levl" => "levels",
        b"curv" => "curves",
        b"brit" => "brightness and contrast",
        b"blnc" => "colour balance",
        b"hue " | b"hue2" => "hue and saturation",
        b"selc" => "selective colour",
        b"thrs" => "threshold",
        b"nvrt" => "invert",
        b"post" => "posterize",
        b"grdm" => "gradient map",
        b"mixr" => "channel mixer",
        b"expA" => "exposure",
        b"vibA" => "vibrance",
        b"phfl" => "photo filter",
        b"clrL" => "colour lookup",
        b"blwh" => "black and white",
        _ => "an adjustment",
    }
}

// ------------------------------------------------------------------ the document from its layers
impl Psd<'_> {
    /// The whole document drawn from its layers (straight RGBA), and what of it is not drawn so. Groups mixed by themselves or passing through, their masks
    /// and opacity, clipping groups, masks, fills, modes; of adjustments invert, threshold, posterize and levels.
    pub fn compose(&self, inflate: &Inflate) -> Res<(Pixels, Vec<String>)> {
        let (w, h) = (self.width as usize, self.height as usize);
        if (w * h) as u64 > MOST {
            return bad(format!("a picture of {w} x {h} is too large"));
        }
        let mut said = vec![];
        let all: Vec<usize> = (0..self.layers.len()).collect();
        let out = self.group(&all, 0, vec![[0f32; 4]; w * h], inflate, &mut said)?;
        let px = out.into_iter().map(|p| if p[3] > 1e-6 { [p[0] / p[3], p[1] / p[3], p[2] / p[3], p[3].min(1.0)] } else { [0.0; 4] }).collect();
        said.sort();
        said.dedup();
        Ok((Pixels { width: self.width, height: self.height, px }, said))
    }
    /// The layers of one level (all in the same groups down to `deep`) over a backdrop.
    fn group(&self, ids: &[usize], deep: usize, mut back: Vec<[f32; 4]>, inflate: &Inflate, said: &mut Vec<String>) -> Res<Vec<[f32; 4]>> {
        let mut i = 0;
        while i < ids.len() {
            let l = &self.layers[ids[i]];
            if l.within.len() > deep {
                // a group of its own: all that are in it
                let g = l.within[deep];
                let n = ids[i..].iter().take_while(|k| self.layers[**k].within.get(deep) == Some(&g)).count();
                let inner: Vec<usize> = ids[i..i + n].to_vec();
                let rec = &self.groups[g];
                if rec.visible {
                    let mask = self.group_mask(rec, inflate)?;
                    let k = rec.opacity as f32 / 255.0;
                    if rec.blend == "pass" {
                        let after = self.group(&inner, deep + 1, back.clone(), inflate, said)?;
                        for (j, (b, a)) in back.iter_mut().zip(after).enumerate() {
                            let m = k * mask.as_ref().map_or(1.0, |m| m[j]);
                            *b = [0, 1, 2, 3].map(|c| b[c] + (a[c] - b[c]) * m)
                        }
                    } else {
                        let own = self.group(&inner, deep + 1, vec![[0f32; 4]; back.len()], inflate, said)?;
                        for (j, (b, a)) in back.iter_mut().zip(own).enumerate() {
                            let m = k * rec.more.fill as f32 / 255.0 * mask.as_ref().map_or(1.0, |m| m[j]);
                            let s = if a[3] > 1e-6 { [a[0] / a[3], a[1] / a[3], a[2] / a[3], a[3] * m] } else { [0.0; 4] };
                            *b = over(*b, s, &rec.blend)
                        }
                    }
                }
                i += n;
                continue;
            }
            // a clipping group: the base and what is clipped to it
            let n = 1 + ids[i + 1..].iter().take_while(|k| self.layers[**k].clipped && self.layers[**k].within.len() == deep).count();
            if l.visible {
                self.clipping(&ids[i..i + n], &mut back, inflate, said)?;
            }
            i += n;
        }
        Ok(back)
    }
    fn group_mask(&self, rec: &Layer, inflate: &Inflate) -> Res<Option<Vec<f32>>> {
        let (w, h) = (self.width as i64, self.height as i64);
        let user = self.user_mask(rec, [0, 0, w, h], inflate)?;
        Ok(match (user, self.vector_mask(rec)) {
            (Some(a), Some(b)) => Some(a.iter().zip(b).map(|(x, y)| x * y).collect()),
            (a, b) => a.or(b),
        })
    }
    fn clipping(&self, ids: &[usize], back: &mut [[f32; 4]], inflate: &Inflate, said: &mut Vec<String>) -> Res<()> {
        let base = &self.layers[ids[0]];
        if let Some((k, d)) = &base.more.adjust {
            // an adjustment of all that lies below
            let m = self.group_mask(base, inflate)?;
            let a = base.opacity as f32 / 255.0 * base.more.fill as f32 / 255.0;
            if adjusted(k, d, [0.5; 3]).is_none() {
                said.push(format!("{} ('{}')", adjust_name(k), base.name));
                return Ok(());
            }
            for (j, b) in back.iter_mut().enumerate() {
                if b[3] <= 1e-6 {
                    continue;
                }
                let c = [b[0] / b[3], b[1] / b[3], b[2] / b[3]];
                let x = adjusted(k, d, c).unwrap_or(c);
                let t = a * m.as_ref().map_or(1.0, |m| m[j]);
                for i in 0..3 {
                    b[i] = (c[i] + (x[i] - c[i]) * t) * b[3]
                }
            }
            return Ok(());
        }
        if !self.painted(base) {
            return Ok(());
        }
        let mut g = self.laid(base, inflate)?.px;
        for k in &ids[1..] {
            let c = &self.layers[*k];
            if !c.visible {
                continue;
            }
            if let Some((key, d)) = &c.more.adjust {
                let m = self.group_mask(c, inflate)?;
                let a = c.opacity as f32 / 255.0;
                if adjusted(key, d, [0.5; 3]).is_none() {
                    said.push(format!("{} ('{}')", adjust_name(key), c.name));
                    continue;
                }
                for (j, p) in g.iter_mut().enumerate() {
                    let x = adjusted(key, d, [p[0], p[1], p[2]]).unwrap_or([p[0], p[1], p[2]]);
                    let t = a * m.as_ref().map_or(1.0, |m| m[j]);
                    (0..3).for_each(|i| p[i] += (x[i] - p[i]) * t);
                }
                continue;
            }
            if !self.painted(c) {
                continue;
            }
            let s = self.laid(c, inflate)?.px;
            let a = c.opacity as f32 / 255.0 * c.more.fill as f32 / 255.0;
            for (p, s) in g.iter_mut().zip(&s) {
                let k = s[3] * a;
                if k > 0.0 {
                    let m = blend(c.blend.trim(), [p[0], p[1], p[2]], [s[0], s[1], s[2]]);
                    (0..3).for_each(|i| p[i] += (m[i] - p[i]) * k);
                }
            }
            for st in &c.more.styles {
                said.push(format!("{st} ('{}')", c.name))
            }
        }
        for st in &base.more.styles {
            said.push(format!("{st} ('{}')", base.name))
        }
        if base.more.knockout > 0 {
            said.push(format!("knockout ('{}')", base.name))
        }
        let a = base.opacity as f32 / 255.0 * base.more.fill as f32 / 255.0;
        for (b, s) in back.iter_mut().zip(g) {
            *b = over(*b, [s[0], s[1], s[2], s[3] * a], base.blend.trim());
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ split
/// What one layer on a track of its own is: its picture, its mode, its opacity, and what of the document it does not keep.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Said {
    /// Four letters of the mode it is mixed by in the timeline.
    pub blend: String,
    /// 0 to 1.
    pub opacity: f32,
    pub lost: Vec<String>,
    pub kept: Vec<String>,
}
/// The layers of a document as layers of a timeline.
pub struct Kept {
    /// By `painted` layers, from the lowest up.
    pub layers: Vec<(usize, Said)>,
}
/// Modes that a timeline has (pn-commands, `layers::blend`).
const MODES: [&str; 25] = ["norm", "pass", "dark", "mul", "idiv", "lbrn", "lite", "scrn", "div", "lddg", "over", "sLit", "hLit", "vLit", "lLit", "pLit", "diff", "smud", "fsub", "fdiv", "hue", "sat", "colr", "lum", "diss"];
impl Psd<'_> {
    /// Layers that become layers of a timeline: those that are drawn.
    pub fn parts(&self) -> Vec<usize> {
        (0..self.layers.len()).filter(|i| self.painted(&self.layers[*i])).collect()
    }
    /// What each of them keeps and loses.
    pub fn kept(&self) -> Kept {
        let mut out = vec![];
        for i in self.parts() {
            let l = &self.layers[i];
            let mut s = Said { blend: l.blend.trim().to_string(), opacity: l.opacity as f32 / 255.0 * l.group_opacity, ..Default::default() };
            for st in &l.more.styles {
                s.lost.push(format!("its layer style ({st})"))
            }
            s.lost.extend(l.more.other.iter().cloned());
            if l.more.knockout > 0 {
                s.lost.push("its knockout".into())
            }
            if l.more.fill < 255 {
                s.kept.push(format!("fill opacity {:.0} %", l.more.fill as f32 / 2.55))
            }
            let shape = Self::own_pixels(l) && l.more.shape;
            if l.more.vector.as_ref().is_some_and(|v| !v.off) && !shape {
                if Self::drawn_vector(l).is_some() { s.kept.push("its vector mask".into()) } else { s.lost.push("its vector mask of several shapes".into()) }
            }
            if l.more.feather > 0.0 || l.more.density < 255 {
                s.kept.push("the feather and density of its mask".into())
            }
            if l.more.content.is_some() && !Self::own_pixels(l) {
                s.kept.push("its fill".into())
            }
            if !MODES.contains(&s.blend.as_str()) {
                s.kept.push(format!("its mode '{}', mixed into its colours", s.blend));
                s.blend = "norm".into();
            }
            // what lies over it in its clipping group, and adjustments of all below
            let above = self.layers[i + 1..].iter().take_while(|x| x.clipped && x.within == l.within);
            for a in above.clone().filter(|x| x.more.adjust.is_some() && x.visible) {
                let (k, d) = a.more.adjust.as_ref().map(|x| (&x.0, &x.1)).unwrap();
                if adjusted(k, d, [0.5; 3]).is_some() {
                    s.kept.push(format!("{} '{}', in its colours", adjust_name(k), a.name))
                } else {
                    s.lost.push(format!("{} '{}' over it", adjust_name(k), a.name))
                }
            }
            for a in self.layers[i + 1..].iter().filter(|x| x.visible && x.more.adjust.is_some() && !x.clipped) {
                let (k, _) = a.more.adjust.as_ref().unwrap();
                s.lost.push(format!("{} '{}' over it", adjust_name(k), a.name));
            }
            if l.group_blends.iter().any(|g| g != "norm") {
                s.lost.push(format!("a group that is mixed by itself ('{}'): it is mixed with all that is below now", l.group_blends.join(", ")))
            }
            s.lost.extend(self.of_groups(l));
            if self.grey.is_some() {
                s.kept.push("its grey by the tone curve of the profile of the document".into())
            }
            if l.blend.trim() == "diss" {
                s.lost.push("its mode 'diss' (dissolve), which leaves out pixels by chance".into())
            }
            for g in l.within.iter().map(|g| &self.groups[*g]).filter(|g| g.visible && (g.mask.is_some_and(|m| !m.off) || Self::drawn_vector(g).is_some())) {
                s.kept.push(format!("the mask of its group '{}'", g.name))
            }
            out.push((i, s));
        }
        Kept { layers: out }
    }
    /// A layer as a layer of a timeline: on the whole canvas, straight, its masks and fill applied, its clipping group and the adjustments in it kept as
    /// far as they can be (`Said::blend` and `opacity` are its own then). `part`: from 1, of `parts`.
    pub fn kept_picture(&self, part: u16, inflate: &Inflate) -> Res<(Pixels, Said)> {
        let parts = self.parts();
        let Some(&i) = parts.get(part as usize - 1) else { return bad(format!("there are {} layers, not {part}", parts.len())) };
        let mut said = self.kept().layers.into_iter().find(|x| x.0 == i).map(|x| x.1).unwrap_or_default();
        let l = &self.layers[i];
        let mut px = self.laid(l, inflate)?.px;
        // adjustments clipped to the same base, above it: in its colours
        for a in self.layers[i + 1..].iter().take_while(|x| x.clipped && x.within == l.within).filter(|x| x.visible) {
            if let Some((k, d)) = &a.more.adjust {
                let m = self.group_mask(a, inflate)?;
                let t = a.opacity as f32 / 255.0;
                for (j, p) in px.iter_mut().enumerate() {
                    if let Some(x) = adjusted(k, d, [p[0], p[1], p[2]]) {
                        let t = t * m.as_ref().map_or(1.0, |m| m[j]);
                        (0..3).for_each(|c| p[c] += (x[c] - p[c]) * t)
                    }
                }
            }
        }
        let f = l.more.fill as f32 / 255.0;
        // the masks of the groups it is in (where they are wholly on or off as the groups would have them; between, nearly)
        for g in &l.within {
            if let Some(m) = self.group_mask(&self.groups[*g], inflate)? {
                px.iter_mut().zip(&m).for_each(|(p, m)| p[3] *= m)
            }
        }
        // a clipping group: the base and its clipped layers share what the base covers, top down
        let base = if l.clipped { self.layers[..i].iter().rposition(|b| !b.clipped && b.within == l.within) } else { Some(i) };
        let clipped: Vec<usize> = base.map_or(vec![], |b| (b + 1..self.layers.len()).take_while(|k| self.layers[*k].clipped && self.layers[*k].within == l.within).filter(|k| self.layers[*k].visible && self.painted(&self.layers[*k]) && self.layers[*k].more.adjust.is_none()).collect());
        match base {
            // clipped to what is not drawn: nothing of it is seen either
            Some(b) if !self.painted(&self.layers[b]) => {
                px.iter_mut().for_each(|p| p[3] = 0.0);
                said.lost.push(format!("its clipping to '{}', which is not drawn here", self.layers[b].name))
            }
            Some(b) if !clipped.is_empty() => {
                let bl = &self.layers[b];
                let beta: Vec<f32> = if b == i { px.iter().map(|p| p[3]).collect() } else { self.laid(bl, inflate)?.px.iter().map(|p| p[3]).collect() };
                let (bf, ob) = (bl.more.fill as f32 / 255.0, bl.opacity as f32 / 255.0);
                // what each clipped layer covers, with its own opacity and fill
                let mut gam: Vec<Vec<f32>> = vec![];
                for k in &clipped {
                    let c = &self.layers[*k];
                    let a = c.opacity as f32 / 255.0 * c.more.fill as f32 / 255.0;
                    gam.push(if *k == i { px.iter().map(|p| p[3] * a).collect() } else { self.laid(c, inflate)?.px.iter().map(|p| p[3] * a).collect() });
                }
                let normal = clipped.iter().all(|k| matches!(self.layers[*k].blend.trim(), "norm" | "pass"));
                let own = if b == i { ob } else { l.opacity as f32 / 255.0 };
                for (j, p) in px.iter_mut().enumerate() {
                    if !normal {
                        p[3] *= if b == i { bf } else { f * beta[j] };
                        continue;
                    }
                    // the group covers what its base covers; from the top down each takes its share of that, of what those above leave through
                    let whole = beta[j] * bf * ob;
                    let (mut through, mut rest, mut mine) = (1.0f32, 1.0f32, 0.0f32);
                    for (n, k) in clipped.iter().enumerate().rev() {
                        let a = if through > 1e-6 { (whole * gam[n][j] * rest / through).min(1.0) } else { 0.0 };
                        if *k == i {
                            mine = a
                        }
                        through *= 1.0 - a;
                        rest *= 1.0 - gam[n][j];
                    }
                    if b == i {
                        mine = if through > 1e-6 { (whole * rest / through).min(1.0) } else { 0.0 };
                    }
                    p[3] = (mine / own.max(1e-6)).clamp(0.0, 1.0);
                }
                said.kept.push(if b == i { "what is clipped to it, by sharing what it covers".into() } else { "its clipping to the layer below".into() });
            }
            _ => px.iter_mut().for_each(|p| p[3] *= f),
        }
        // of a document in grey whose profile is not sRGB: Photoshop mixes the edges of a normal layer in the codes of the document, a timeline in those of sRGB;
        // its alpha there is what gives the document's mix over what lies below it in the document
        if let Some(g) = self.grey.as_ref().filter(|_| matches!(l.blend.trim(), "norm" | "pass")) {
            let below = self.below(i, inflate)?;
            let back = |v: f32| -> f32 {
                // (the code of the document whose sRGB is v)
                let k = g.partition_point(|x| *x < v).clamp(1, g.len() - 1);
                let (a, b) = (g[k - 1], g[k]);
                ((k - 1) as f32 + if b > a { ((v - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 }) / (g.len() - 1) as f32
            };
            let (mut mixed, op) = (false, said.opacity.max(1e-6));
            for (p, b) in px.iter_mut().zip(&below) {
                // (with its opacity, as the timeline takes it)
                let a = p[3] * op;
                if a <= 1e-4 || a >= 0.9999 || b[3] < 0.999 {
                    continue;
                }
                let (c, under) = (p[0], b[0] / b[3]);
                if (c - under).abs() < 1e-4 {
                    continue;
                }
                let want = through(g, a * back(c) + (1.0 - a) * back(under));
                p[3] = ((want - under) / (c - under) / op).clamp(0.0, 1.0);
                mixed = true
            }
            if mixed {
                said.kept.push("its edges, mixed in the grey of the document over what lies below it there".into())
            }
        }
        // a mode that the timeline has not, or that lies over nothing in the document: its colours mixed with what lies below it here
        let backdrop_open = said.blend != "norm" && {
            let below = self.below(i, inflate)?;
            let open = px.iter().zip(&below).any(|(p, b)| p[3] > 1e-3 && b[3] < 0.999);
            if open || said.kept.iter().any(|k| k.starts_with("its mode")) {
                let mode = l.blend.trim().to_string();
                for (p, b) in px.iter_mut().zip(&below) {
                    if p[3] <= 0.0 {
                        continue;
                    }
                    let cb = if b[3] > 1e-6 { [b[0] / b[3], b[1] / b[3], b[2] / b[3]] } else { [0.0; 3] };
                    let m = blend(&mode, cb, [p[0], p[1], p[2]]);
                    (0..3).for_each(|c| p[c] = (1.0 - b[3]) * p[c] + b[3] * m[c]);
                }
                true
            } else {
                false
            }
        };
        if backdrop_open {
            if !said.kept.iter().any(|k| k.starts_with("its mode")) {
                said.kept.push(format!("its mode '{}', mixed into its colours where it lies over nothing", said.blend));
            }
            said.blend = "norm".into();
        }
        Ok((Pixels { width: self.width, height: self.height, px }, said))
    }
    /// What the groups that a layer is in do to it that a layer of a timeline does not keep.
    fn of_groups(&self, l: &Layer) -> Vec<String> {
        let mut out = vec![];
        for g in l.within.iter().map(|g| &self.groups[*g]) {
            let n = &g.name;
            if g.more.artboard {
                out.push(format!("the artboard '{n}' (its colour behind it, nothing beyond its edges)"))
            }
            if g.more.knockout > 0 {
                out.push(format!("the knockout of its group '{n}'"))
            }
            for st in &g.more.styles {
                out.push(format!("the layer style ({st}) of its group '{n}'"))
            }
            if g.more.vector.as_ref().is_some_and(|v| !v.off) && Self::drawn_vector(g).is_none() {
                out.push(format!("the vector mask of several shapes of its group '{n}'"))
            }
            out.extend(g.more.other.iter().map(|x| format!("{x} of its group '{n}'")));
        }
        out
    }
    /// Of a picture of `w` x `h` of the document (each pixel that of the document nearest to it), with the layers of `parts` over each other as a timeline has
    /// them (`kept_picture`, by their opacity, those that are not shown left out): for each of them the pixels marked by `d` > `far` in which it shows (a
    /// twentieth of the pixel or more), the largest `d` there, and the pixels in which it shows at all; and the marked pixels in which none shows.
    pub fn blame(&self, w: u32, h: u32, d: &[f32], far: f32, inflate: &Inflate) -> Res<(Vec<(u32, f32, u32)>, u32)> {
        let (dw, dh) = (self.width as usize, self.height as usize);
        let (w, h) = (w as usize, h as usize);
        if d.len() != w * h || w == 0 || h == 0 {
            return bad("the picture has another size");
        }
        let at: Vec<usize> = (0..w * h).map(|j| (((j / w) * dh / h).min(dh - 1)) * dw + ((j % w) * dw / w).min(dw - 1)).collect();
        let parts = self.parts();
        let mut through = vec![1f32; w * h];
        let mut out = vec![(0u32, 0f32, 0u32); parts.len()];
        for n in (0..parts.len()).rev() {
            if !self.layers[parts[n]].visible {
                continue;
            }
            let (x, said) = self.kept_picture(n as u16 + 1, inflate)?;
            for j in 0..w * h {
                let a = (x.px[at[j]][3] * said.opacity).clamp(0.0, 1.0);
                if through[j] * a >= 0.05 {
                    out[n].2 += 1;
                    if d[j] > far {
                        out[n].0 += 1;
                        out[n].1 = out[n].1.max(d[j]);
                    }
                }
                through[j] *= 1.0 - a;
            }
        }
        let none = (0..w * h).filter(|j| d[*j] > far && through[*j] > 0.95).count() as u32;
        Ok((out, none))
    }
    /// What lies below a layer in the document, premultiplied.
    fn below(&self, i: usize, inflate: &Inflate) -> Res<Vec<[f32; 4]>> {
        let (w, h) = (self.width as usize, self.height as usize);
        let ids: Vec<usize> = (0..i).filter(|k| self.layers[*k].within.is_empty() || self.layers[*k].within == self.layers[i].within).collect();
        let mut said = vec![];
        self.group(&ids, 0, vec![[0f32; 4]; w * h], inflate, &mut said)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A profile of grey whose tone curve is a gamma of 1 (ICC.1:2010 7.2, 7.3, 10.6), with this connection space.
    fn profile(pcs: &[u8; 4]) -> Vec<u8> {
        let mut p = vec![0u8; 128];
        p[16..20].copy_from_slice(b"GRAY");
        p[20..24].copy_from_slice(pcs);
        p.extend(1u32.to_be_bytes());
        p.extend(b"kTRC");
        p.extend(144u32.to_be_bytes());
        p.extend(14u32.to_be_bytes());
        p.extend(b"curv");
        p.extend([0; 4]);
        p.extend(1u32.to_be_bytes());
        p.extend(256u16.to_be_bytes());
        p
    }
    /// With Lab as its connection space the curve gives L*, not Y (ICC.1:2010, Annex F): a code of 0.5 is L* 50, Y 0.1842, sRGB 0.4663; with XYZ it is Y 0.5,
    /// sRGB 0.7354. Below L* 8 lightness is straight (CIE 15:2004, 8.2.1.1).
    #[test]
    fn grey_of_a_lab_profile_is_lightness() {
        let (xyz, lab) = (grey_curve(&profile(b"XYZ ")).unwrap(), grey_curve(&profile(b"Lab ")).unwrap());
        let srgb = |y: f64| if y <= 0.003_130_8 { 12.92 * y } else { 1.055 * y.powf(1.0 / 2.4) - 0.055 };
        assert!((through(&xyz, 0.5) - 0.7354).abs() < 1e-3, "{}", through(&xyz, 0.5));
        assert!((through(&lab, 0.5) - 0.4663).abs() < 1e-3, "{}", through(&lab, 0.5));
        assert!((through(&lab, 0.04) as f64 - srgb(4.0 / 903.3)).abs() < 1e-3, "{}", through(&lab, 0.04));
        assert!(through(&lab, 0.0).abs() < 1e-6 && (through(&lab, 1.0) - 1.0).abs() < 1e-4);
        assert!((lightness_to_y(50.0) - 0.184_19).abs() < 1e-4 && (lightness_to_y(100.0) - 1.0).abs() < 1e-9);
        // (another space than these two is read as XYZ, as before)
        assert_eq!(grey_curve(&profile(b"XYZ ")), grey_curve(&profile(b"    ")));
    }
}
