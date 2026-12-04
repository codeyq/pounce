//! Lottie animations: read (untrusted), and what is drawn at a frame as a list of outlines, colours and groups. The format: "Lottie Animation Format" 1.0 of the Lottie
//! Animation Community and its JSON schema (lottie-1.0.schema.json: composition, layers, shapes, properties, helpers, constants); what that does not have (text
//! layers, repeaters, merged paths, blend modes) by the field names of the Lottie documentation (lottiefiles.github.io/lottie-docs: text, layers, shapes).
//! Nothing of a file is run: expressions are left out, and said.
mod paths;
mod props;
mod ramp;
mod scene;
#[cfg(test)]
mod tests;

pub use paths::{Mat, Path, Seg};
pub use ramp::ramp;
pub use scene::{Blend, Draw, Frame, Group, MaskMode, MatteMode, Paint, Pen, Stop, TextDraw};

use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};

pub const MAX_BYTES: usize = 64 << 20;
/// Pixels of a side, frames of an animation.
pub const MAX_SIDE: f64 = 16_384.0;
pub const MAX_FRAMES: f64 = 1_000_000.0;
pub const MAX_LAYERS: usize = 20_000;
/// Precompositions in each other.
pub const MAX_DEEP: usize = 16;

pub type Res<T> = Result<T, String>;
/// What a person or an agent puts in the place of what a file says: the text of a layer, a colour.
pub type Overrides = BTreeMap<String, String>;

/// Something that can be overridden.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    /// "text:Layer", "color:Layer/Group/Fill", "slot:name".
    pub id: String,
    pub name: String,
    pub kind: SlotKind,
    /// What the file says: the text; "#rrggbb".
    pub value: String,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SlotKind {
    Text,
    Color,
}
pub struct Animation {
    pub w: f64,
    pub h: f64,
    /// Frames a second.
    pub rate: f64,
    pub from: f64,
    pub to: f64,
    pub(crate) layers: Vec<Layer>,
    pub(crate) comps: HashMap<String, Vec<Layer>>,
    pub(crate) images: HashMap<String, ImageAsset>,
    pub(crate) fonts: HashMap<String, Font>,
    pub(crate) chars: HashMap<(String, String), Glyph>,
    slots: Vec<Slot>,
    /// What is in the file and is not drawn, each once.
    pub left_out: Vec<String>,
}
#[derive(Clone, Debug, Default)]
pub struct ImageAsset {
    pub w: f64,
    pub h: f64,
    /// The picture itself where the file holds it, else its name.
    pub data: Option<Vec<u8>>,
    pub file: String,
}
#[derive(Clone, Debug, Default)]
pub struct Font {
    pub family: String,
    pub style: String,
}
pub(crate) struct Glyph {
    pub width: f64,
    pub shapes: Vec<Item>,
}
pub(crate) struct Layer {
    pub name: String,
    pub ind: i64,
    pub parent: Option<i64>,
    pub from: f64,
    pub to: f64,
    pub start: f64,
    pub stretch: f64,
    pub hidden: bool,
    pub turn: bool,
    pub t: Transform,
    pub blend: Blend,
    /// It is the matte of the next one; how this one is matted; by which layer.
    pub is_matte: bool,
    pub matte: Option<MatteMode>,
    pub matte_by: Option<i64>,
    pub masks: Vec<Mask>,
    pub kind: LayerKind,
}
pub(crate) enum LayerKind {
    Comp { id: String, w: f64, h: f64, remap: Option<props::Prop> },
    Solid { w: f64, h: f64, color: [f64; 4] },
    Image { id: String },
    Shapes(Vec<Item>),
    Text(Vec<(f64, TextDoc)>),
    Nothing,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextDoc {
    pub text: String,
    pub font: String,
    pub size: f64,
    /// 0 left, 1 right, 2 centre.
    pub justify: i64,
    /// Thousandths of an em; between lines, px.
    pub tracking: f64,
    pub line: f64,
    pub shift: f64,
    pub fill: Option<[f64; 4]>,
    pub stroke: Option<([f64; 4], f64)>,
    pub stroke_over: bool,
    /// Paragraph text: a box.
    pub place: [f64; 2],
    pub size_box: Option<[f64; 2]>,
}
pub(crate) struct Mask {
    pub mode: MaskMode,
    pub inverted: bool,
    pub opacity: props::Prop,
    pub path: props::PathProp,
}
#[derive(Clone)]
pub(crate) struct Transform {
    pub anchor: props::Prop,
    pub pos: Pos,
    pub scale: props::Prop,
    pub turn: props::Prop,
    pub skew: props::Prop,
    pub skew_axis: props::Prop,
    pub opacity: props::Prop,
    /// Of repeaters.
    pub opacity_from: props::Prop,
    pub opacity_to: props::Prop,
}
#[derive(Clone)]
pub(crate) enum Pos {
    One(props::Prop),
    Split(props::Prop, props::Prop),
}
#[derive(Clone)]
pub(crate) enum Item {
    Group(Vec<Item>, Option<Box<Transform>>),
    Ellipse { p: props::Prop, s: props::Prop, back: bool },
    Rect { p: props::Prop, s: props::Prop, r: props::Prop, back: bool },
    Path { p: props::PathProp, back: bool },
    Star { p: props::Prop, or: props::Prop, os: props::Prop, r: props::Prop, pt: props::Prop, ir: props::Prop, is: props::Prop, star: bool, back: bool },
    Fill { paint: PaintProp, opacity: props::Prop, even_odd: bool, blend: Blend },
    Stroke { paint: PaintProp, opacity: props::Prop, width: props::Prop, cap: u8, join: u8, miter: f64, dash: Vec<(u8, props::Prop)>, blend: Blend },
    Trim { s: props::Prop, e: props::Prop, o: props::Prop, one_after_other: bool },
    Round(props::Prop),
    Pucker(props::Prop),
    Repeat { n: props::Prop, offset: props::Prop, below: bool, t: Box<Transform> },
}
#[derive(Clone)]
pub(crate) enum PaintProp {
    Color(props::Prop, Unit, Option<String>),
    Gradient { radial: bool, stops: props::Prop, n: usize, s: props::Prop, e: props::Prop, h: props::Prop, a: props::Prop },
}

// ------------------------------------------------------------------ reading
pub(crate) type Obj = Map<String, Value>;
pub(crate) fn num(o: &Obj, k: &str) -> Option<f64> {
    number(o.get(k)?)
}
pub(crate) fn number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite() && x.abs() <= 1e9).or_else(|| v.as_bool().map(|b| b as u8 as f64))
}
fn flag(o: &Obj, k: &str) -> bool {
    num(o, k).is_some_and(|x| x != 0.0)
}
fn text<'a>(o: &'a Obj, k: &str) -> &'a str {
    o.get(k).and_then(Value::as_str).unwrap_or("")
}
fn list<'a>(o: &'a Obj, k: &str) -> impl Iterator<Item = &'a Obj> {
    o.get(k).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object)
}
/// "#rrggbb" and "#rgb", "#aarrggbb" of hex text.
pub fn hex(s: &str) -> Option<[f64; 4]> {
    let h = s.trim().strip_prefix('#')?;
    if !h.is_ascii() {
        return None;
    }
    let at = |i: usize, n: usize| u8::from_str_radix(h.get(i..i + n)?, 16).ok().map(|x| if n == 1 { x as f64 / 15.0 } else { x as f64 / 255.0 });
    Some(match h.len() {
        3 => [at(0, 1)?, at(1, 1)?, at(2, 1)?, 1.0],
        6 => [at(0, 2)?, at(2, 2)?, at(4, 2)?, 1.0],
        8 => [at(0, 2)?, at(2, 2)?, at(4, 2)?, at(6, 2)?],
        _ => return None,
    })
}
pub(crate) fn hex_of(c: [f64; 4]) -> String {
    let b = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}
/// What the numbers of a colour are counted in: 0..1, or 0..255. It is a fact of what the file says, never of what they are at a moment: an easing that goes beyond
/// its end makes numbers beyond 1 of a colour of 0..1.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Unit {
    rgb: f64,
    alpha: f64,
}
impl Unit {
    /// Files before 4.1.9 have 0..255 (lottie-web says so, MIT); later ones that do all the same are known by what they say, which is far beyond 1 then (a little
    /// beyond it is a spring that was written down). The fourth number is told by itself: old files have 0..255 and 1 in one colour.
    fn of<'a>(written: impl Iterator<Item = &'a [f64]>, old: bool) -> Unit {
        let mut u = Unit { rgb: if old { 255.0 } else { 1.0 }, alpha: 1.0 };
        for v in written {
            if v.iter().take(3).any(|x| *x > 2.0) {
                u.rgb = 255.0
            }
            if v.get(3).is_some_and(|a| *a > 2.0) {
                u.alpha = 255.0
            }
        }
        u
    }
    pub(crate) fn read(&self, v: &[f64]) -> [f64; 4] {
        let at = |i: usize| v.get(i).copied().unwrap_or(0.0) / self.rgb;
        [at(0), at(1), at(2), v.get(3).map_or(1.0, |a| a / self.alpha)].map(|x| x.clamp(0.0, 1.0))
    }
}
/// Whether a file was written before that version (one that says none was not).
fn before(o: &Obj, than: [u64; 3]) -> bool {
    let v = text(o, "v");
    let mut n = v.split('.').map(|x| x.trim().parse::<u64>());
    let mut at = || n.next().unwrap_or(Ok(0)).ok();
    !v.is_empty() && matches!((at(), at(), at()), (Some(a), Some(b), Some(c)) if [a, b, c] < than)
}
/// A picture that a file holds: "data:image/png;base64,…".
fn embedded(p: &str) -> Option<Vec<u8>> {
    let d = p.strip_prefix("data:")?.split_once(";base64,")?.1;
    let (mut out, mut acc, mut bits) = (Vec::with_capacity(d.len() * 3 / 4), 0u32, 0u32);
    for c in d.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8)
        }
    }
    Some(out)
}
struct Read {
    left: Vec<String>,
    slots: Vec<Slot>,
    /// Properties of the file by their slot.
    values: HashMap<String, Value>,
    layers: usize,
    /// Its colours are of 0..255.
    old: bool,
}
impl Read {
    fn no(&mut self, what: &str) {
        if !self.left.iter().any(|x| x == what) && self.left.len() < 64 {
            self.left.push(what.into())
        }
    }
    fn slot(&mut self, id: String, name: &str, kind: SlotKind, value: String) {
        if !self.slots.iter().any(|s| s.id == id) && self.slots.len() < 1000 {
            self.slots.push(Slot { id, name: name.into(), kind, value })
        }
    }
    /// A property, or the one that stands in its slot.
    fn of<'a>(&'a self, o: &'a Obj, k: &str) -> Option<&'a Value> {
        let v = o.get(k)?;
        match v.get("sid").and_then(Value::as_str).and_then(|s| self.values.get(s)) {
            Some(s) => Some(s),
            None => Some(v),
        }
    }
    fn prop(&mut self, o: &Obj, k: &str, def: &[f64]) -> props::Prop {
        if o.get(k).is_some_and(|v| v.get("x").is_some_and(Value::is_string)) {
            self.no("expressions")
        }
        match self.of(o, k) {
            Some(v) => props::Prop::read(v, def),
            None => props::Prop::still(def),
        }
    }
    fn transform(&mut self, o: &Obj) -> Transform {
        let pos = match o.get("p").and_then(Value::as_object).filter(|p| p.get("s").is_some_and(|s| s.as_bool() == Some(true))) {
            Some(p) => {
                let p = p.clone();
                Pos::Split(self.prop(&p, "x", &[0.0]), self.prop(&p, "y", &[0.0]))
            }
            None => Pos::One(self.prop(o, "p", &[0.0, 0.0])),
        };
        // (a layer in space is seen from the front)
        let turn = if o.contains_key("r") { "r" } else { "rz" };
        if ["rx", "ry"].iter().any(|k| o.get(*k).and_then(Value::as_object).is_some_and(|p| p.get("k").and_then(number).is_none_or(|x| x != 0.0))) {
            self.no("rotation in space")
        }
        Transform {
            anchor: self.prop(o, "a", &[0.0, 0.0]),
            pos,
            scale: self.prop(o, "s", &[100.0, 100.0]),
            turn: self.prop(o, turn, &[0.0]),
            skew: self.prop(o, "sk", &[0.0]),
            skew_axis: self.prop(o, "sa", &[0.0]),
            opacity: self.prop(o, "o", &[100.0]),
            opacity_from: self.prop(o, "so", &[100.0]),
            opacity_to: self.prop(o, "eo", &[100.0]),
        }
    }
    fn paint(&mut self, o: &Obj, at: &str) -> PaintProp {
        if text(o, "ty").starts_with('g') {
            let g = o.get("g").and_then(Value::as_object).cloned().unwrap_or_default();
            return PaintProp::Gradient {
                radial: num(o, "t") == Some(2.0),
                n: num(&g, "p").map_or(0, |n| n.clamp(0.0, 256.0) as usize),
                stops: self.prop(&g, "k", &[]),
                s: self.prop(o, "s", &[0.0, 0.0]),
                e: self.prop(o, "e", &[0.0, 0.0]),
                h: self.prop(o, "h", &[0.0]),
                a: self.prop(o, "a", &[0.0]),
            };
        }
        let sid = o.get("c").and_then(|c| c.get("sid")).and_then(Value::as_str).map(|s| format!("slot:{s}"));
        let c = self.prop(o, "c", &[0.0, 0.0, 0.0, 1.0]);
        let id = sid.unwrap_or_else(|| format!("color:{at}"));
        let name = id.split_once(':').map_or("", |x| x.1).to_string();
        let unit = Unit::of(c.written(), self.old);
        self.slot(id.clone(), &name, SlotKind::Color, hex_of(unit.read(&c.at(0.0))));
        PaintProp::Color(c, unit, Some(id))
    }
    fn items(&mut self, v: &Value, at: &str, deep: usize) -> Res<Vec<Item>> {
        let mut out = vec![];
        let mut seen: HashMap<String, usize> = HashMap::new();
        for o in v.as_array().into_iter().flatten().filter_map(Value::as_object) {
            self.layers += 1;
            if self.layers > MAX_LAYERS * 10 {
                return Err("it has too many shapes".into());
            }
            if flag(o, "hd") || o.get("hd").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let ty = text(o, "ty");
            // several of one name are told apart by their place
            let name = match text(o, "nm") {
                "" => ty.to_string(),
                n => n.to_string(),
            };
            let n = seen.entry(name.clone()).or_default();
            *n += 1;
            let here = if *n > 1 { format!("{at}/{name} {n}") } else { format!("{at}/{name}") };
            let back = num(o, "d") == Some(3.0);
            let blend = Blend::of(num(o, "bm").unwrap_or(0.0) as i64);
            out.push(match ty {
                "gr" => {
                    if deep > 64 {
                        return Err("its groups lie too deep in each other".into());
                    }
                    let it = o.get("it").cloned().unwrap_or(Value::Null);
                    let tr = it.as_array().into_iter().flatten().filter_map(Value::as_object).find(|x| text(x, "ty") == "tr").cloned();
                    let t = tr.map(|t| Box::new(self.transform(&t)));
                    Item::Group(self.items(&it, &here, deep + 1)?, t)
                }
                "el" => Item::Ellipse { p: self.prop(o, "p", &[0.0, 0.0]), s: self.prop(o, "s", &[0.0, 0.0]), back },
                "rc" => Item::Rect { p: self.prop(o, "p", &[0.0, 0.0]), s: self.prop(o, "s", &[0.0, 0.0]), r: self.prop(o, "r", &[0.0]), back },
                "sh" => Item::Path { p: self.of(o, "ks").map(props::PathProp::read).unwrap_or_default(), back },
                "sr" => Item::Star {
                    p: self.prop(o, "p", &[0.0, 0.0]),
                    or: self.prop(o, "or", &[0.0]),
                    os: self.prop(o, "os", &[0.0]),
                    r: self.prop(o, "r", &[0.0]),
                    pt: self.prop(o, "pt", &[5.0]),
                    ir: self.prop(o, "ir", &[0.0]),
                    is: self.prop(o, "is", &[0.0]),
                    star: num(o, "sy").unwrap_or(1.0) == 1.0,
                    back,
                },
                "fl" | "gf" => Item::Fill { paint: self.paint(o, &here), opacity: self.prop(o, "o", &[100.0]), even_odd: num(o, "r") == Some(2.0), blend },
                "st" | "gs" => {
                    let mut dash = vec![];
                    for d in list(o, "d").take(64).cloned().collect::<Vec<_>>() {
                        let kind = match text(&d, "n") {
                            "g" => 1,
                            "o" => 2,
                            _ => 0,
                        };
                        dash.push((kind, self.prop(&d, "v", &[0.0])))
                    }
                    let one = |k: &str, d: f64| num(o, k).unwrap_or(d) as u8;
                    Item::Stroke {
                        paint: self.paint(o, &here),
                        opacity: self.prop(o, "o", &[100.0]),
                        width: self.prop(o, "w", &[1.0]),
                        cap: one("lc", 2.0),
                        join: one("lj", 2.0),
                        miter: num(o, "ml").filter(|m| *m > 0.0).unwrap_or(4.0),
                        dash,
                        blend,
                    }
                }
                "tm" => Item::Trim { s: self.prop(o, "s", &[0.0]), e: self.prop(o, "e", &[100.0]), o: self.prop(o, "o", &[0.0]), one_after_other: num(o, "m") == Some(2.0) },
                "rd" => Item::Round(self.prop(o, "r", &[0.0])),
                "pb" => Item::Pucker(self.prop(o, "a", &[0.0])),
                "rp" => {
                    let t = o.get("tr").and_then(Value::as_object).cloned().unwrap_or_default();
                    Item::Repeat { n: self.prop(o, "c", &[0.0]), offset: self.prop(o, "o", &[0.0]), below: num(o, "m") != Some(2.0), t: Box::new(self.transform(&t)) }
                }
                "tr" => continue,
                // (merged without more: outlines of one fill are)
                "mm" => {
                    if num(o, "mm").is_some_and(|m| m > 1.0) {
                        self.no("outlines that are cut out of each other")
                    }
                    continue;
                }
                "zz" => {
                    self.no("zig-zag");
                    continue;
                }
                "op" => {
                    self.no("offset paths");
                    continue;
                }
                "tw" => {
                    self.no("twist");
                    continue;
                }
                "no" => continue,
                _ => {
                    self.no("shapes of an unknown kind");
                    continue;
                }
            })
        }
        Ok(out)
    }
    fn text(&mut self, o: &Obj, name: &str) -> LayerKind {
        let Some(t) = o.get("t").and_then(Value::as_object) else { return LayerKind::Nothing };
        if t.get("a").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
            self.no("animations of letters")
        }
        if t.get("p").and_then(Value::as_object).is_some_and(|p| !p.is_empty()) {
            self.no("text on a path")
        }
        let mut docs = vec![];
        let keys = t.get("d").and_then(|d| d.get("k")).and_then(Value::as_array).cloned().unwrap_or_default();
        for k in keys.iter().filter_map(Value::as_object).take(10_000) {
            let Some(d) = k.get("s").and_then(Value::as_object) else { continue };
            let nums = |k: &str| d.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(number).collect::<Vec<f64>>()).filter(|v| v.len() >= 2);
            let color = |k: &str| nums(k).filter(|v| v.len() >= 3).map(|v| Unit::of([v.as_slice()].into_iter(), false).read(&v));
            let size = num(d, "s").unwrap_or(10.0).clamp(0.0, 10_000.0);
            docs.push((
                num(k, "t").unwrap_or(0.0),
                TextDoc {
                    text: text(d, "t").chars().take(20_000).collect::<String>().replace("\r\n", "\n").replace(['\r', '\u{3}'], "\n"),
                    font: text(d, "f").into(),
                    size,
                    justify: num(d, "j").unwrap_or(0.0) as i64,
                    tracking: num(d, "tr").unwrap_or(0.0),
                    line: num(d, "lh").filter(|x| *x > 0.0).unwrap_or(size * 1.2),
                    shift: num(d, "ls").unwrap_or(0.0),
                    fill: color("fc"),
                    stroke: color("sc").zip(num(d, "sw").filter(|w| *w > 0.0)),
                    stroke_over: d.get("of").and_then(Value::as_bool).unwrap_or(false),
                    place: nums("ps").map_or([0.0; 2], |v| [v[0], v[1]]),
                    size_box: nums("sz").map(|v| [v[0], v[1]]),
                },
            ))
        }
        docs.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, d)) = docs.first() {
            let (text, fill) = (d.text.clone(), d.fill);
            self.slot(format!("text:{name}"), name, SlotKind::Text, text);
            if let Some(c) = fill {
                self.slot(format!("color:{name}"), name, SlotKind::Color, hex_of(c))
            }
        }
        LayerKind::Text(docs)
    }
    fn layers(&mut self, v: &Value, prefix: &str) -> Res<Vec<Layer>> {
        let mut out = vec![];
        let mut seen: HashMap<String, usize> = HashMap::new();
        for o in v.as_array().into_iter().flatten().filter_map(Value::as_object) {
            self.layers += 1;
            if self.layers > MAX_LAYERS * 10 || out.len() >= MAX_LAYERS {
                return Err("it has too many layers".into());
            }
            let ty = num(o, "ty").unwrap_or(-1.0) as i64;
            let given = match text(o, "nm") {
                "" => format!("Layer {}", out.len() + 1),
                n => n.to_string(),
            };
            let n = seen.entry(given.clone()).or_default();
            *n += 1;
            let name = if *n > 1 { format!("{prefix}{given} {n}") } else { format!("{prefix}{given}") };
            if o.get("ef").and_then(Value::as_array).is_some_and(|e| !e.is_empty()) {
                self.no("effects")
            }
            if o.get("sy").and_then(Value::as_array).is_some_and(|e| !e.is_empty()) {
                self.no("layer styles")
            }
            let kind = match ty {
                0 => {
                    let remap = o.get("tm").filter(|v| v.is_object()).map(|v| props::Prop::read(v, &[0.0]));
                    LayerKind::Comp { id: text(o, "refId").into(), w: num(o, "w").unwrap_or(0.0), h: num(o, "h").unwrap_or(0.0), remap }
                }
                1 => {
                    let color = hex(text(o, "sc")).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                    self.slot(format!("color:{name}"), &name, SlotKind::Color, hex_of(color));
                    LayerKind::Solid { w: num(o, "sw").unwrap_or(0.0), h: num(o, "sh").unwrap_or(0.0), color }
                }
                2 => LayerKind::Image { id: text(o, "refId").into() },
                3 => LayerKind::Nothing,
                4 => {
                    let v = o.get("shapes").cloned().unwrap_or(Value::Null);
                    LayerKind::Shapes(self.items(&v, &name, 0)?)
                }
                5 => self.text(o, &name),
                6 => {
                    self.no("sound");
                    continue;
                }
                13 => {
                    self.no("cameras");
                    continue;
                }
                _ => {
                    self.no("layers of an unknown kind");
                    LayerKind::Nothing
                }
            };
            let mut masks = vec![];
            for m in list(o, "masksProperties").take(256).cloned().collect::<Vec<_>>() {
                let mode = match text(&m, "mode") {
                    "n" => continue,
                    "s" => MaskMode::Subtract,
                    "i" => MaskMode::Intersect,
                    "l" => MaskMode::Lighten,
                    "d" => MaskMode::Darken,
                    "f" => MaskMode::Difference,
                    _ => MaskMode::Add,
                };
                if m.get("x").and_then(Value::as_object).is_some_and(|x| x.get("k").and_then(number).is_none_or(|x| x != 0.0)) {
                    self.no("expansion of masks")
                }
                let path = self.of(&m, "pt").map(props::PathProp::read).unwrap_or_default();
                masks.push(Mask { mode, inverted: m.get("inv").and_then(Value::as_bool).unwrap_or(false), opacity: self.prop(&m, "o", &[100.0]), path })
            }
            let ks = o.get("ks").and_then(Value::as_object).cloned().unwrap_or_default();
            out.push(Layer {
                ind: num(o, "ind").map_or(-1, |x| x as i64),
                parent: num(o, "parent").map(|x| x as i64),
                from: num(o, "ip").unwrap_or(f64::MIN),
                to: num(o, "op").unwrap_or(f64::MAX),
                start: num(o, "st").unwrap_or(0.0),
                stretch: num(o, "sr").filter(|x| x.abs() > 1e-6).unwrap_or(1.0),
                hidden: o.get("hd").is_some_and(|v| v.as_bool() == Some(true) || number(v).is_some_and(|x| x != 0.0)),
                turn: flag(o, "ao"),
                t: self.transform(&ks),
                blend: Blend::of(num(o, "bm").unwrap_or(0.0) as i64),
                is_matte: flag(o, "td"),
                matte: match num(o, "tt").unwrap_or(0.0) as i64 {
                    1 => Some(MatteMode::Alpha),
                    2 => Some(MatteMode::AlphaInverted),
                    3 => Some(MatteMode::Luma),
                    4 => Some(MatteMode::LumaInverted),
                    _ => None,
                },
                matte_by: num(o, "tp").map(|x| x as i64),
                masks,
                kind,
                name,
            })
        }
        Ok(out)
    }
}
impl Animation {
    /// Whether these bytes look like one (a JSON object with layers and a frame rate), without reading all of them.
    pub fn may_be(head: &[u8]) -> bool {
        let t = head.iter().position(|b| !b.is_ascii_whitespace() && ![0xef, 0xbb, 0xbf].contains(b));
        t.is_some_and(|i| head[i] == b'{') && ["\"layers\"", "\"fr\"", "\"op\"", "\"assets\"", "\"v\""].iter().filter(|k| head.windows(k.len()).any(|w| w == k.as_bytes())).count() >= 2
    }
    pub fn read(json: &[u8]) -> Res<Animation> {
        if json.len() > MAX_BYTES {
            return Err(format!("it is larger than {} MB", MAX_BYTES >> 20));
        }
        let json = json.strip_prefix(b"\xef\xbb\xbf").unwrap_or(json);
        // (serde_json stops at 128 levels)
        let v: Value = serde_json::from_slice(json).map_err(|e| format!("it is no JSON: {e}"))?;
        let o = v.as_object().ok_or("it is no Lottie animation")?;
        if !o.get("layers").is_some_and(Value::is_array) {
            return Err("it is no Lottie animation: it has no layers".into());
        }
        let need = |k: &str| num(o, k).ok_or_else(|| format!("it is no Lottie animation: it has no '{k}'"));
        let (w, h, rate, from, to) = (need("w")?, need("h")?, need("fr")?, num(o, "ip").unwrap_or(0.0), need("op")?);
        if !(w >= 1.0 && h >= 1.0 && w <= MAX_SIDE && h <= MAX_SIDE) {
            return Err(format!("its size is {w} x {h}"));
        }
        if !(0.1..=1000.0).contains(&rate) {
            return Err(format!("it has {rate} frames a second"));
        }
        if !(to > from && to - from <= MAX_FRAMES) {
            return Err(format!("it lasts {} frames", to - from));
        }
        let mut r = Read { left: vec![], slots: vec![], values: HashMap::new(), layers: 0, old: before(o, [4, 1, 9]) };
        for (k, s) in o.get("slots").and_then(Value::as_object).into_iter().flatten() {
            if let Some(p) = s.get("p") {
                r.values.insert(k.clone(), p.clone());
            }
        }
        let mut fonts = HashMap::new();
        for f in o.get("fonts").and_then(Value::as_object).into_iter().flat_map(|f| list(f, "list")).take(1000) {
            fonts.insert(text(f, "fName").to_string(), Font { family: text(f, "fFamily").into(), style: text(f, "fStyle").into() });
        }
        let mut chars = HashMap::new();
        for c in list(o, "chars").take(20_000) {
            let Some(d) = c.get("data").and_then(Value::as_object) else { continue };
            let shapes = d.get("shapes").cloned().unwrap_or(Value::Null);
            let (slots, left) = (r.slots.len(), r.left.len());
            let shapes = r.items(&shapes, "", 0)?;
            // (letters are no colours to choose)
            r.slots.truncate(slots);
            r.left.truncate(left);
            let size = num(c, "size").unwrap_or(100.0).max(0.001);
            let _ = size;
            chars.insert((text(c, "fFamily").to_string(), text(c, "ch").to_string()), Glyph { width: num(c, "w").unwrap_or(0.0), shapes });
        }
        let layers = r.layers(&v["layers"], "")?;
        let (mut comps, mut images) = (HashMap::new(), HashMap::new());
        for a in list(o, "assets").take(MAX_LAYERS) {
            let id = text(a, "id").to_string();
            if let Some(l) = a.get("layers") {
                let name = match text(a, "nm") {
                    "" => id.clone(),
                    n => n.to_string(),
                };
                comps.insert(id, r.layers(l, &format!("{name}/"))?);
            } else if a.contains_key("p") {
                let (p, u) = (text(a, "p"), text(a, "u"));
                images.insert(id, ImageAsset { w: num(a, "w").unwrap_or(0.0), h: num(a, "h").unwrap_or(0.0), data: embedded(p), file: if p.starts_with("data:") { String::new() } else { format!("{u}{p}") } });
            }
        }
        Ok(Animation { w, h, rate, from, to, layers, comps, images, fonts, chars, slots: r.slots, left_out: r.left })
    }
    pub fn frames(&self) -> i64 {
        ((self.to - self.from).round() as i64).max(1)
    }
    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }
    /// Pictures beside it that it shows.
    pub fn files(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.images.values().map(|i| i.file.as_str()).filter(|f| !f.is_empty()).collect();
        v.sort();
        v.dedup();
        v
    }
    pub fn image(&self, id: &str) -> Option<&ImageAsset> {
        self.images.get(id)
    }
    pub fn font(&self, name: &str) -> Option<&Font> {
        self.fonts.get(name)
    }
    /// Overrides that mean nothing in it, or cannot be read.
    pub fn check(&self, over: &Overrides) -> Res<()> {
        for (k, v) in over {
            let s = self.slots.iter().find(|s| s.id == *k).ok_or_else(|| format!("it has no '{k}'"))?;
            if s.kind == SlotKind::Color && hex(v).is_none() {
                return Err(format!("{k}: '{v}' is no colour: #rrggbb"));
            }
        }
        Ok(())
    }
}
/// The name of a picture beside an animation, or None where it would lead elsewhere.
pub fn beside(file: &str) -> Option<String> {
    let f = file.trim_start_matches("./").replace('\\', "/");
    let ok = !f.is_empty() && f.len() < 1024 && !f.starts_with('/') && !f.contains(':') && !f.contains('\0') && f.split('/').all(|p| !p.is_empty() && p != ".." && p != ".");
    ok.then_some(f)
}
