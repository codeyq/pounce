//! Masks of Adobe's programs: gradients, ellipses, strokes of a brush, the sky and the subject. Their places are shares of the picture as it is stored, without its crop.
//! (Names of the fields: the pages "Correction" and "CorrectionMask" of the documentation of ExifTool, "XMP Tags". What they mean: docs/xmp-interop.md of LightCraft, where
//! it describes the fields, and what users measured;  says what is a guess.)
use super::said::Said;
use super::*;
use pn_interchange::crs::{self, Settings};
use pn_vision::mask as vm;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Shape {
    /// Whole, and gone.
    Linear([[f64; 2]; 2]),
    /// Middle, half its width and height, degrees clockwise, how much of it is soft.
    Radial([f64; 2], [f64; 2], f64, f64),
    /// Strokes: half their width in lengths of the longer side, how soft, whether they take away, their points.
    Brush(Vec<(f64, f64, bool, Vec<[f64; 2]>)>),
    Sky,
    Subject,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Part {
    pub shape: Shape,
    pub op: MaskOp,
    pub invert: bool,
    pub off: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mask {
    pub name: String,
    pub on: bool,
    /// How much of what it does, 1 is all.
    pub amount: f64,
    pub parts: Vec<Part>,
    /// Tones that it is of: darkest, brightest, how soft.
    pub tones: Option<[f64; 3]>,
    /// Parameters of its node.
    pub values: Vec<(&'static str, f64)>,
    pub tint: Option<[f64; 2]>,
}
/// Where the lists of masks are, and whether an ellipse of it is outside unless it says otherwise.
const LISTS: [(&str, bool); 4] = [("MaskGroupBasedCorrections", false), ("GradientBasedCorrections", false), ("CircularGradientBasedCorrections", true), ("PaintBasedCorrections", false)];
/// Theirs go from -1 to 1 (stops: 1 is four), ours by the parameters of a node.
const LOCAL: [(&str, &str, f64); 16] = [
    ("LocalExposure2012", "exposure", 4.0),
    ("LocalContrast2012", "contrast", 50.0),
    ("LocalHighlights2012", "highlights", 100.0),
    ("LocalShadows2012", "shadows", 100.0),
    ("LocalWhites2012", "whites", 100.0),
    ("LocalBlacks2012", "blacks", 100.0),
    ("LocalClarity2012", "clarity", 100.0),
    ("LocalTexture", "texture", 100.0),
    ("LocalDehaze", "dehaze", 100.0),
    ("LocalGrain", "grain", 100.0),
    ("LocalTemperature", "temp", 100.0),
    ("LocalTint", "tint", 100.0),
    ("LocalSaturation", "saturation", 100.0),
    ("LocalSharpness", "sharpen", 100.0),
    ("LocalLuminanceNoise", "nr_luma", 100.0),
    ("LocalExposure", "exposure", 4.0),
];
/// What else is told of a mask and has no place in a node.
const OTHERS: [&str; 4] = ["LocalHue", "LocalMoire", "LocalDefringe", "LocalBrightness"];

fn list<'a>(v: Option<&'a Value>) -> impl Iterator<Item = &'a Settings> {
    v.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object)
}
pub(super) fn read(s: &Settings, o: &mut Said) {
    for (k, outside) in LISTS {
        for c in list(s.get(k)) {
            let n = |k: &str| c.get(k).and_then(crs::number).unwrap_or(0.0);
            let mut m = Mask { name: c.get("CorrectionName").and_then(Value::as_str).unwrap_or("").into(), on: c.get("CorrectionActive").and_then(crs::truth) != Some(false), amount: c.get("CorrectionAmount").and_then(crs::number).unwrap_or(1.0).clamp(0.0, 2.0), parts: vec![], tones: None, values: vec![], tint: None };
            let mut whole = true;
            parts(c.get("CorrectionMasks"), outside, &mut m, &mut whole, 0);
            if let Some(r) = c.get("CorrectionRangeMask").or(c.get("CorrRangeMask")).and_then(Value::as_object) {
                range(r, &mut m, &mut whole)
            }
            for (k, to, f) in LOCAL.iter().filter(|l| n(l.0) != 0.0) {
                let v = n(k) * f;
                if v < 0.0 && matches!(*to, "sharpen" | "nr_luma" | "grain") { drop(o.not.insert("in_masks")) } else { m.values.push((to, v)) }
            }
            m.tint = Some([n("LocalToningHue"), n("LocalToningSaturation") * 100.0]).filter(|t| t[1] != 0.0);
            if OTHERS.iter().any(|k| n(k) != 0.0) || ["MainCurve", "RedCurve", "GreenCurve", "BlueCurve"].iter().any(|k| c.get(*k).map(crs::numbers).is_some_and(|v| v.chunks_exact(2).any(|p| p[0] != p[1]))) {
                o.not.insert("in_masks");
            }
            // (half of a mask would lie where none was)
            if !whole || m.parts.is_empty() && m.tones.is_none() {
                o.not.insert("masks");
                continue;
            }
            if !m.values.is_empty() || m.tint.is_some() {
                o.masks.push(m)
            }
        }
    }
}
fn parts(v: Option<&Value>, outside: bool, m: &mut Mask, whole: &mut bool, deep: u32) {
    for p in list(v) {
        let n = |k: &str| p.get(k).and_then(crs::number);
        let at = |x: &str, y: &str| n(x).zip(n(y)).map(|p| [p.0, p.1]);
        let yes = |k: &str| p.get(k).and_then(crs::truth) == Some(true);
        let op = match n("MaskBlendMode") {
            Some(1.0) => MaskOp::Subtract,
            Some(2.0) => MaskOp::Intersect,
            _ => MaskOp::Add,
        };
        let mut invert = yes("MaskInverted");
        let shape = match p.get("What").and_then(Value::as_str).unwrap_or("") {
            "Mask/Gradient" => at("FullX", "FullY").zip(at("ZeroX", "ZeroY")).map(|(f, z)| Shape::Linear([f, z])),
            "Mask/CircularGradient" => at("Left", "Top").zip(at("Right", "Bottom")).map(|(a, b)| {
                // one that is flipped works inside, as everybody expects it; of the masks of today one that has no version does so anyway
                let inside = yes("Flipped") || !outside && n("Version").is_none_or(|v| v < 2.0);
                invert ^= !inside;
                Shape::Radial([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5], [(b[0] - a[0]).abs() * 0.5, (b[1] - a[1]).abs() * 0.5], n("Angle").unwrap_or(0.0), (n("Feather").unwrap_or(50.0) / 100.0).clamp(0.0, 1.0))
            }),
            "Mask/Paint" => strokes(p).map(|s| {
                // (several strokes are one after the other)
                if let (Some(Part { shape: Shape::Brush(b), .. }), MaskOp::Add, false) = (m.parts.last_mut(), op, invert) {
                    b.extend(s.iter().cloned());
                    return Shape::Brush(vec![]);
                }
                Shape::Brush(s)
            }),
            "Mask/Image" => match n("MaskSubType").map(|v| v as i32) {
                Some(1) => Some(Shape::Subject),
                Some(2) => Some(Shape::Sky),
                _ => None,
            },
            "Mask/RangeMask" => {
                match p.get("CorrectionRangeMask").or(p.get("CorrRangeMask")).and_then(Value::as_object) {
                    Some(r) => range(r, m, whole),
                    None => *whole = false,
                }
                continue;
            }
            _ if p.contains_key("Masks") && deep < 4 => {
                parts(p.get("Masks"), outside, m, whole, deep + 1);
                continue;
            }
            _ => None,
        };
        match shape {
            Some(Shape::Brush(s)) if s.is_empty() => {}
            Some(shape) => m.parts.push(Part { shape, op, invert, off: p.get("MaskActive").and_then(crs::truth) == Some(false) }),
            None => *whole = false,
        }
    }
}
/// A range of light; others are not read.
fn range(r: &Settings, m: &mut Mask, whole: &mut bool) {
    let n = |k: &str| r.get(k).and_then(crs::number);
    let v = r.get("LumRange").map(crs::numbers).unwrap_or_default();
    let kind = n("Type").unwrap_or(0.0) as i32;
    m.tones = match (v[..].len(), n("LumMin").zip(n("LumMax"))) {
        (4, _) if matches!(kind, 0 | 2) => Some([v[1], v[2], ((v[1] - v[0]).abs().max((v[3] - v[2]).abs())).min(1.0)]),
        (_, Some((a, b))) if matches!(kind, 0..=2) && (a, b) != (0.0, 1.0) => Some([a, b, n("LumFeather").unwrap_or(0.5)]),
        // one that takes everything
        (0, Some((0.0, 1.0))) | (0, None) if kind == 0 => None,
        _ => {
            *whole = false;
            None
        }
    }
    .filter(|t| t[0] < t[1] && t[0] >= 0.0 && t[1] <= 1.0)
}
/// Points of a brush ("d x y"), as strokes: where it was lifted the next point lies far from the last one.
fn strokes(p: &Settings) -> Option<Vec<(f64, f64, bool, Vec<[f64; 2]>)>> {
    let n = |k: &str| p.get(k).and_then(crs::number);
    let mut radius = n("Radius")?;
    let (soft, erase) = (1.0 - n("CenterWeight").unwrap_or(0.5).clamp(0.0, 1.0), n("MaskValue").is_some_and(|v| v <= 0.0));
    let mut out: Vec<(f64, f64, bool, Vec<[f64; 2]>)> = vec![];
    for d in p.get("Dabs")?.as_array()? {
        let mut w = d.as_str()?.split_whitespace();
        let (kind, v) = (w.next()?, w.filter_map(|t| t.parse::<f64>().ok()).collect::<Vec<_>>());
        match (kind, &v[..]) {
            ("r", [r]) => radius = *r,
            ("d", [x, y]) => {
                let on = out.last().is_some_and(|l| l.0 == radius && l.3.len() < MaskStroke::POINTS && l.3.last().is_some_and(|q| (q[0] - x).hypot(q[1] - y) < radius * 1.5));
                if !on {
                    out.push((radius, soft, erase, vec![]))
                }
                out.last_mut()?.3.push([*x, *y])
            }
            _ => {}
        }
    }
    (!out.is_empty() && out.len() <= MaskStroke::MOST).then_some(out)
}
/// The masks of a photo as nodes. `lies`: from places of the stored picture to those of the photo.
pub(super) fn nodes(all: &[Mask], m: &MediaItem, lies: Lie) -> Result<Vec<Node>> {
    let s = schemas::node();
    let (w, h) = m.info.video.first().map_or((1.0, 1.0), |v| (v.width.max(1) as f64, v.height.max(1) as f64));
    let mut out = vec![];
    for (i, k) in all.iter().enumerate() {
        let mut n = Node { id: i as Id + 1, label: k.name.clone(), enabled: k.on, ..Default::default() };
        for (id, v) in &k.values {
            let d = s.def(id).context("parameter")?;
            let v = if values::FACTORS.contains(id) { v.clamp(-100.0, 100.0) } else { v.clamp(d.min as f64, d.max as f64) };
            values::set(&mut n, id, &json!(v))?
        }
        if let Some([hue, sat]) = k.tint {
            n.params.set(s, "offset", said::wheel(hue, sat, 0.0), None)?
        }
        if k.amount != 1.0 {
            n.params.set_f(s, "mix", k.amount as f32)?
        }
        if let Some([a, b, soft]) = k.tones {
            n.params.set_json(s, "qual_on", &json!(true), None)?;
            n.params.set_json(s, "qual_mode", &json!(2), None)?;
            n.params.set_json(s, "qual_lum", &json!([a, b, soft * 0.5, soft * 0.5]), None)?
        }
        for p in &k.parts {
            let mut x = Window { op: p.op, invert: p.invert, disabled: p.off, ..Default::default() };
            match &p.shape {
                Shape::Linear(l) => parts::linear(&mut x, l.map(|q| lies.at(q)), w / h)?,
                Shape::Radial(c, half, angle, soft) => {
                    parts::radial(&mut x, lies.at(*c), if lies.on_its_side() { [half[1], half[0]] } else { *half }, *soft as f32, w / h)?;
                    x.params.set_f(schemas::window(), "rotation", *angle as f32)?
                }
                Shape::Brush(b) => {
                    x.kind = WindowType::Matte;
                    x.params.set(schemas::window(), "softness", [0.0; 4], None)?;
                    x.paint = b.iter().map(|(r, soft, erase, q)| Arc::new(MaskStroke { erase: *erase, radius: (r * w.max(h) / h).clamp(0.0005, 1.0) as f32, soft: *soft as f32, frame: 0, first: 0, last: i64::from(i32::MAX), media: m.id, points: q.iter().map(|q| lies.at(*q).map(|v| v as f32)).collect(), press: vec![], kept: String::new(), flow: 1.0 })).collect()
                }
                Shape::Sky | Shape::Subject => {
                    x.kind = WindowType::Matte;
                    x.params.set(schemas::window(), "softness", [0.0; 4], None)?;
                    x.outline = Some(vm::open(if p.shape == Shape::Sky { OutlineOf::Sky } else { OutlineOf::Objects }, vm::PHOTO))
                }
            }
            n.windows.push(x)
        }
        out.push(n)
    }
    Ok(out)
}
