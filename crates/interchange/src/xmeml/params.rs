//! Clip parameters ↔ motion, opacity, crop, level and pan filters with keyframes.
use super::Frame;
use crate::notes::Notes;
use crate::xml::{Element, parse_f64};
use pn_base::*;
use pn_model::*;

/// Where keyframes are counted: frame `zero` of the filter is local time `origin` of the clip.
#[derive(Copy, Clone)]
pub(super) struct KeyClock {
    pub rate: FrameRate,
    pub zero: i64,
    pub origin: Time,
}
impl KeyClock {
    fn frame(&self, t: Time) -> i64 {
        self.zero + self.rate.to_frame_round(t - self.origin)
    }
    fn time(&self, when: i64) -> Time {
        self.origin + self.rate.from_frame(when - self.zero)
    }
}
/// One value of a parameter: a number or a point.
type Value = [f64; 2];
struct Spec {
    /// Ours, and how many of its components are used from which one on.
    id: &'static str,
    comp: usize,
    point: bool,
    param: &'static str,
    name: &'static str,
    min: f64,
    max: f64,
}
const fn spec(id: &'static str, comp: usize, point: bool, param: &'static str, name: &'static str, min: f64, max: f64) -> Spec {
    Spec { id, comp, point, param, name, min, max }
}
struct Effect {
    name: &'static str,
    id: &'static str,
    category: &'static str,
    kind: &'static str,
    audio: bool,
    params: &'static [Spec],
}
const MOTION: Effect = Effect {
    name: "Basic Motion",
    id: "basic",
    category: "motion",
    kind: "motion",
    audio: false,
    params: &[
        spec("zoom", 0, false, "scale", "Scale", 0.0, 1000.0),
        spec("rotation", 0, false, "rotation", "Rotation", -8640.0, 8640.0),
        spec("position", 0, true, "center", "Center", 0.0, 0.0),
        spec("anchor", 0, true, "centerOffset", "Anchor Point", 0.0, 0.0),
    ],
};
const CROP: Effect = Effect {
    name: "Crop",
    id: "crop",
    category: "motion",
    kind: "motion",
    audio: false,
    params: &[
        spec("crop", 0, false, "left", "left", 0.0, 100.0),
        spec("crop", 1, false, "right", "right", 0.0, 100.0),
        spec("crop", 2, false, "top", "top", 0.0, 100.0),
        spec("crop", 3, false, "bottom", "bottom", 0.0, 100.0),
        spec("crop_soft", 0, false, "edgefeather", "edgefeather", 0.0, 100.0),
    ],
};
const OPACITY: Effect = Effect {
    name: "Opacity",
    id: "opacity",
    category: "motion",
    kind: "motion",
    audio: false,
    params: &[spec("opacity", 0, false, "opacity", "opacity", 0.0, 100.0)],
};
const LEVELS: Effect = Effect {
    name: "Audio Levels",
    id: "audiolevels",
    category: "audiolevels",
    kind: "audiolevels",
    audio: true,
    params: &[spec("volume", 0, false, "level", "Level", 0.0, 3.98109)],
};
const PAN: Effect = Effect {
    name: "Audio Pan",
    id: "audiopan",
    category: "audiopan",
    kind: "audiopan",
    audio: true,
    params: &[spec("pan", 0, false, "pan", "Pan", -1.0, 1.0)],
};
const EFFECTS: [&Effect; 5] = [&MOTION, &CROP, &OPACITY, &LEVELS, &PAN];

/// Factor from our units to the filter's.
fn factor(s: &Spec, f: &Frame) -> Value {
    let (fw, fh) = f.layer();
    match s.param {
        "scale" => [f.scale * 100.0, 0.0],
        "center" => [1.0 / f.media.0, 1.0 / f.media.1],
        "centerOffset" => [1.0 / fw, 1.0 / fh],
        "left" | "right" => [100.0 / fw, 0.0],
        "top" | "bottom" => [100.0 / fh, 0.0],
        "pan" => [0.01, 0.0],
        _ => [1.0, 1.0],
    }
}
const SILENT_DB: f64 = -100.0;
fn out_value(s: &Spec, f: &Frame, v: &[f32; 4]) -> Value {
    if s.param == "level" {
        return [10f64.powf(v[0] as f64 / 20.0), 0.0];
    }
    let k = factor(s, f);
    [v[s.comp] as f64 * k[0], if s.point { v[s.comp + 1] as f64 * k[1] } else { 0.0 }]
}
fn in_value(s: &Spec, f: &Frame, v: Value) -> Value {
    if s.param == "level" {
        return [if v[0] > 0.0 { (20.0 * v[0].log10()).max(SILENT_DB) } else { SILENT_DB }, 0.0];
    }
    let k = factor(s, f);
    [v[0] / k[0], if s.point { v[1] / k[1] } else { 0.0 }]
}

// ---- writing
pub(super) fn filters(c: &Clip, audio: bool, f: &Frame, clock: KeyClock, at: &str, notes: &mut Notes) -> Vec<Element> {
    let mut out = vec![];
    for e in EFFECTS.into_iter().filter(|e| e.audio == audio) {
        let set = if audio { &c.audio } else { &c.video };
        let mut params = vec![];
        for s in e.params {
            match set.find(s.id) {
                Some(p) => params.extend(parameter(s, p, f, clock, at, notes)),
                // the format starts from the media's own pixels, so a scaled clip has to say so
                None if s.id == "zoom" && f.scale != 1.0 => {
                    let one = ParamValue { id: "zoom".into(), comps: 2, v: [1.0, 1.0, 0.0, 0.0], keys: None, around: Around::STAY, text: None, axes: None };
                    params.extend(parameter(s, &one, f, clock, at, notes));
                }
                None => {}
            }
        }
        if !params.is_empty() {
            out.push(filter(e, params));
        }
    }
    if !audio {
        out.extend(folded_fades(c, f, clock, at, notes).map(|p| filter(&OPACITY, vec![p])));
    }
    out
}
fn filter(e: &Effect, params: Vec<Element>) -> Element {
    let effect = Element::new("effect")
        .with(Element::leaf("name", e.name))
        .with(Element::leaf("effectid", e.id))
        .with(Element::leaf("effectcategory", e.category))
        .with(Element::leaf("effecttype", e.kind))
        .with(Element::leaf("mediatype", if e.audio { "audio" } else { "video" }))
        .with(Element::leaf("pproBypass", "false"))
        .with_all(params);
    Element::new("filter").with(effect)
}
fn value_element(s: &Spec, v: Value) -> Element {
    if s.point {
        Element::new("value").with(Element::leaf("horiz", v[0])).with(Element::leaf("vert", v[1]))
    } else {
        Element::leaf("value", v[0])
    }
}
fn parameter(s: &Spec, p: &ParamValue, f: &Frame, clock: KeyClock, at: &str, notes: &mut Notes) -> Option<Element> {
    let keys = p.keys.as_deref().filter(|k| !k.is_empty());
    let pairs = |v: &[f32; 4]| s.id == "zoom" && v[0] != v[1];
    if pairs(&p.v) || keys.is_some_and(|k| k.iter().any(|k| pairs(&k.v))) {
        notes.approximated("different horizontal and vertical zoom: the horizontal one is written", at);
    }
    if s.param == "level" && (p.v[0] > 12.0 || keys.is_some_and(|k| k.iter().any(|k| k.v[0] > 12.0))) {
        notes.approximated("volume above +12 dB: other applications limit it", at);
    }
    let mut e = Element::new("parameter")
        .attr("authoringApp", "PremierePro")
        .with(Element::leaf("parameterid", s.param))
        .with(Element::leaf("name", s.name));
    if !s.point {
        e.extend([Element::leaf("valuemin", s.min), Element::leaf("valuemax", s.max)]);
    }
    let Some(keys) = keys else {
        let v = out_value(s, f, &p.v);
        // one side of a crop that is not cropped
        return (s.id != "crop" || v[0] != 0.0).then(|| e.with(value_element(s, v)));
    };
    if s.id == "crop" && keys.iter().all(|k| k.v[s.comp] == 0.0) {
        return None;
    }
    e.push(Element::new("interpolation").with(Element::leaf("name", "FCPCurve")));
    let rows = expand(keys, clock, at, notes);
    for (i, (when, k)) in rows.iter().enumerate() {
        let mut row = Element::new("keyframe").with(Element::leaf("when", when)).with(value_element(s, out_value(s, f, &k.v)));
        let previous = i.checked_sub(1).map(|j| &rows[j]);
        if let Some((w0, a)) = previous.filter(|r| r.1.interp == Interp::Bezier) {
            let (dt, dv) = ((when - w0) as f64, out_value(s, f, &k.v)[0] - out_value(s, f, &a.v)[0]);
            row.extend(handle("in", -(1.0 - a.ease[2] as f64) * dt, -(1.0 - a.ease[3] as f64) * dv));
        }
        if let Some((w1, b)) = rows.get(i + 1).filter(|_| k.interp == Interp::Bezier) {
            let (dt, dv) = ((w1 - when) as f64, out_value(s, f, &b.v)[0] - out_value(s, f, &k.v)[0]);
            row.extend(handle("out", k.ease[0] as f64 * dt, k.ease[1] as f64 * dv));
            if k.ease[1] != 0.0 || k.ease[3] != 1.0 {
                notes.approximated("eased keyframes with sloped handles", at);
            }
        }
        e.push(row);
    }
    if keys.len() > 1 && s.param == "level" {
        notes.approximated("volume keyframes: the format interpolates gain, not decibels", at);
    }
    Some(e)
}
/// Frames of the keys; a held value needs a second key right before the next one.
fn expand(keys: &[Keyframe], clock: KeyClock, at: &str, notes: &mut Notes) -> Vec<(i64, Keyframe)> {
    let mut out: Vec<(i64, Keyframe)> = vec![];
    for (i, k) in keys.iter().enumerate() {
        let when = clock.frame(k.t);
        if (clock.time(when) - k.t).abs().0 > 2 {
            notes.approximated("keyframes between frames: moved to the nearest frame", at);
        }
        out.retain(|r| r.0 < when);
        out.push((when, *k));
        if let Some(next) = keys.get(i + 1).filter(|_| k.interp == Interp::Hold) {
            notes.approximated("hold keyframes: the value is held by a second key", at);
            let end = clock.frame(next.t) - 1;
            if end > when {
                out.push((end, Keyframe { interp: Interp::Linear, ..*k }));
            }
        }
    }
    out
}
/// Bezier handles are polar: length and angle of an offset in frames and value.
fn handle(side: &str, dx: f64, dy: f64) -> [Element; 2] {
    let bez = Element::new(&format!("{side}bez")).with(Element::leaf("horiz", dx.hypot(dy))).with(Element::leaf("vert", dy.atan2(dx)));
    [Element::leaf(&format!("{side}scale"), 0), bez]
}
/// Fades have no field of their own; they become opacity keyframes when the opacity itself is not animated.
fn folded_fades(c: &Clip, f: &Frame, clock: KeyClock, at: &str, notes: &mut Notes) -> Option<Element> {
    if c.fade_in.0 <= 0 && c.fade_out.0 <= 0 {
        return None;
    }
    if c.video.animated("opacity") {
        notes.dropped("fades on clips with animated opacity", at);
        return None;
    }
    notes.approximated("fades: written as opacity keyframes", at);
    let level = c.video.float(schemas::clip_video(), "opacity", c.key_origin);
    let (a, b) = (c.key_origin, c.key_origin + c.dur);
    let mut keys = vec![];
    if c.fade_in.0 > 0 {
        // (the part of a fade that a cut fell into begins or ends on the way)
        let (x, all) = (c.fade_in_part, c.fade_in_run().1.0 as f32);
        keys.extend([Keyframe::new(a, level * (x.before.0 as f32 / all)), Keyframe::new(a + c.fade_in, level * ((x.before + c.fade_in).0 as f32 / all))]);
    }
    if c.fade_out.0 > 0 {
        let (x, all) = (c.fade_out_part, c.fade_out_run().1.0 as f32);
        keys.extend([Keyframe::new(b - c.fade_out, level * ((x.after + c.fade_out).0 as f32 / all)), Keyframe::new(b, level * (x.after.0 as f32 / all))]);
    }
    keys.dedup_by_key(|k| k.t);
    let p = ParamValue { id: "opacity".into(), comps: 1, v: [level, 0.0, 0.0, 0.0], keys: Some(keys.into()), around: Around::STAY, text: None, axes: None };
    parameter(&OPACITY.params[0], &p, f, clock, at, notes)
}

// ---- reading
/// Applies one filter. False = not one of ours.
pub(super) fn apply(
    effect: &Element,
    c: &mut Clip,
    audio: bool,
    f: &Frame,
    clock: KeyClock,
    nested_by_premiere: bool,
    at: &str,
    notes: &mut Notes,
) -> bool {
    let id = effect.value("effectid").or(effect.value("name")).unwrap_or("").to_ascii_lowercase();
    let Some(e) = EFFECTS.into_iter().find(|e| e.id == id || e.name.eq_ignore_ascii_case(&id)) else { return false };
    if e.audio != audio {
        return false;
    }
    for p in effect.all("parameter") {
        let pid = p.value("parameterid").or(p.value("name")).unwrap_or("");
        let Some(s) = e.params.iter().find(|s| s.param.eq_ignore_ascii_case(pid)) else {
            // anti-flicker and the like at rest say nothing
            if p.number("value").is_some_and(|v| v != 0.0) && !IDLE.contains(&pid) {
                notes.dropped(&format!("{} setting '{pid}'", e.name), at);
            }
            continue;
        };
        let shift = if nested_by_premiere && s.param == "center" { 0.5 } else { 0.0 };
        store(p, s, c, audio, f, clock, shift, at, notes);
    }
    true
}
const IDLE: [&str; 2] = ["antiflicker", "uniformscale"];
fn store(p: &Element, s: &Spec, c: &mut Clip, audio: bool, f: &Frame, clock: KeyClock, shift: f64, at: &str, notes: &mut Notes) {
    let read = |v: &Element| -> Option<Value> {
        let raw = if s.point { [v.number("horiz")?, v.number("vert")?] } else { [parse_f64(v.text())?, 0.0] };
        Some(in_value(s, f, [raw[0] + shift, raw[1] + shift]))
    };
    let (schema, set) = if audio { (schemas::clip_audio(), &mut c.audio) } else { (schemas::clip_video(), &mut c.video) };
    let Some(def) = schema.def(s.id) else { return };
    let put = |x: &mut [f32; 4], v: Value| {
        x[s.comp] = v[0] as f32;
        if s.point {
            x[s.comp + 1] = v[1] as f32;
        }
        if s.id == "zoom" {
            x[1] = x[0];
        }
    };
    let mut rows: Vec<(i64, Value, &Element)> = p
        .all("keyframe")
        .filter_map(|k| Some((k.integer("when").filter(|w| w.abs() < 1_000_000_000)?, read(k.child("value")?)?, k)))
        .collect();
    rows.sort_by_key(|r| r.0);
    rows.dedup_by_key(|r| r.0);
    let mut axes = s.comp..=s.comp + (s.point || s.id == "zoom") as usize;
    let result = if rows.is_empty() {
        let Some(v) = p.child("value").and_then(read) else { return };
        let mut x = set.value(schema, s.id, clock.origin);
        put(&mut x, v);
        // (the other sides have keyframes already: those stay)
        if def.ty.comps() > 1 && set.animated(s.id) { axes.try_for_each(|c| set.put_axis_still(schema, s.id, c, x[c])) } else { set.set(schema, s.id, x, None) }
    } else {
        // components of one parameter come as separate parameters (crop sides): the others keep what they have
        let still = set.find(s.id).map_or(def.def, |p| p.v);
        let mut keys: Vec<Keyframe> = vec![];
        for (i, (when, v, k)) in rows.iter().enumerate() {
            let t = clock.time(*when);
            let mut key = Keyframe::vec(t, still);
            put(&mut key.v, *v);
            if let Some((next, w, n)) = rows.get(i + 1) {
                if let Some(ease) = ease((next - when) as f64, raw_delta(s, f, *v, *w), k, n) {
                    (key.interp, key.ease) = (Interp::Bezier, ease);
                }
            }
            keys.push(key);
        }
        if !set.animated(s.id) {
            set.set_keys(schema, s.id, keys)
        } else {
            axes.try_for_each(|c| set.put_axis_list(schema, s.id, c, keys.iter().map(|k| pn_model::params::of_axis(k, c)).collect()))
        }
    };
    if let Err(e) = result {
        notes.dropped(&format!("setting '{}' that is not a number", s.param), format!("{at}: {e}"));
    }
}
/// Change of the filter's own value, which handles are measured in.
fn raw_delta(s: &Spec, f: &Frame, a: Value, b: Value) -> f64 {
    let pack = |v: Value| {
        let mut x = [0.0f32; 4];
        x[s.comp] = v[0] as f32;
        x
    };
    out_value(s, f, &pack(b))[0] - out_value(s, f, &pack(a))[0]
}
fn ease(dt: f64, dv: f64, a: &Element, b: &Element) -> Option<[f32; 4]> {
    let polar = |e: &Element, name: &str| -> Option<(f64, f64)> {
        let h = e.child(name)?;
        let (r, w) = (h.number("horiz")?, h.number("vert")?);
        Some((r * w.cos(), r * w.sin()))
    };
    let (o, i) = (polar(a, "outbez"), polar(b, "inbez"));
    if dt <= 0.0 || (o.is_none() && i.is_none()) {
        return None;
    }
    let rise = |dy: f64, idle: f64| if dy.abs() < 1e-9 || dv == 0.0 { idle } else { dy / dv };
    let (o, i) = (o.unwrap_or((0.0, 0.0)), i.unwrap_or((0.0, 0.0)));
    let e = [o.0 / dt, rise(o.1, 0.0), 1.0 + i.0 / dt, 1.0 + rise(i.1, 0.0)];
    // handles without length are straight lines
    let flat = e[0].abs() < 1e-9 && (e[2] - 1.0).abs() < 1e-9;
    (!flat && e.iter().all(|x| x.is_finite() && x.abs() < 100.0)).then(|| e.map(|x| x as f32))
}

// ---- titles
/// Default weight, which the format calls bold.
const BOLD: f32 = 600.0;
/// The text generator of Final Cut Pro 7.
pub(super) fn title(c: &Clip, s: &Sequence, at: &str, notes: &mut Notes) -> Element {
    let schema = schemas::title();
    let t = c.key_origin;
    let get = |id: &str| c.gen_params.value(schema, id, t);
    let param = |id: &str, name: &str, value: Element| {
        Element::new("parameter").with(Element::leaf("parameterid", id)).with(Element::leaf("name", name)).with(value)
    };
    let number = |v: f64| Element::leaf("value", v);
    let (weight, italic) = (get("weight")[0], get("italic")[0] > 0.5);
    if weight != BOLD && weight != 400.0 {
        notes.approximated("title weights other than 400 and 600: written as plain or bold", at);
    }
    let style = 1 + (weight >= BOLD) as i32 + 2 * italic as i32;
    let color = get("color").map(|x| (x as f64 * 255.0).round());
    if get("color").iter().any(|x| (*x as f64 * 255.0 - (*x as f64 * 255.0).round()).abs() > 1e-3) {
        notes.approximated("title colors finer than 8 bits", at);
    }
    let pos = get("position");
    let point = |x: f64, y: f64| Element::new("value").with(Element::leaf("horiz", x)).with(Element::leaf("vert", y));
    let argb = Element::new("value")
        .with(Element::leaf("alpha", color[3]))
        .with(Element::leaf("red", color[0]))
        .with(Element::leaf("green", color[1]))
        .with(Element::leaf("blue", color[2]));
    let mut e = Element::new("effect")
        .with(Element::leaf("name", "Text"))
        .with(Element::leaf("effectid", "Text"))
        .with(Element::leaf("effectcategory", "Text"))
        .with(Element::leaf("effecttype", "generator"))
        .with(Element::leaf("mediatype", "video"))
        .with(param("str", "Text", Element::leaf("value", c.gen_params.text("text").replace('\n', "\r"))))
        .with(param("fontsize", "Size", number(get("size")[0] as f64 * s.height as f64 / 1080.0)))
        .with(param("fontstyle", "Style", number(style as f64)))
        .with(param("fontalign", "Alignment", number(get("align")[0] as f64 + 1.0)))
        .with(param("fontcolor", "Font Color", argb))
        .with(param("origin", "Origin", point(pos[0] as f64 - 0.5, pos[1] as f64 - 0.5)))
        .with(param("fonttrack", "Tracking", number(get("tracking")[0] as f64)));
    if !c.gen_params.text("font").is_empty() {
        e.push(param("fontname", "Font", Element::leaf("value", c.gen_params.text("font"))));
    }
    const WRITTEN: [&str; 9] = ["text", "font", "size", "weight", "italic", "align", "color", "position", "tracking"];
    for p in c.gen_params.iter() {
        let animated = p.keys.as_ref().is_some_and(|k| !k.is_empty());
        if !WRITTEN.contains(&&*p.id) || animated {
            // what has a line of its own in the list of losses is not said twice
            let said = animated || schemas::title().def(&p.id).is_some_and(|d| ["box", "line", "animation", "stroke", "shadow"].contains(&d.group));
            if !said {
                notes.dropped(&format!("title setting '{}'", p.id), at);
            }
        }
    }
    e
}
/// Title parameters of a text generator; false = another generator.
pub(super) fn read_title(effect: &Element, c: &mut Clip, height: u32, at: &str, notes: &mut Notes) -> bool {
    let id = effect.value("effectid").or(effect.value("name")).unwrap_or("").to_ascii_lowercase();
    if !["text", "outline text", "lower 3rd", "lower third", "title", "crawl", "scrolling text", "typewriter"].contains(&id.as_str()) {
        return false;
    }
    if id != "text" {
        notes.approximated(&format!("generator '{id}': read as a title"), at);
    }
    let schema = schemas::title();
    let find = |id: &str| effect.all("parameter").find(|p| p.value("parameterid").is_some_and(|x| x.eq_ignore_ascii_case(id)));
    let number = |id: &str| find(id).and_then(|p| p.number("value"));
    let mut lines: Vec<String> = ["str", "text1", "text2"]
        .into_iter()
        .filter_map(|k| Some(find(k)?.child("value")?.deep_text()))
        .filter(|t| !t.trim().is_empty())
        .collect();
    if lines.is_empty() {
        lines.push(c.name.clone());
    }
    c.gen_params.set_text("text", &lines.join("\n").replace("\r\n", "\n").replace('\r', "\n"));
    c.gen_params.set_text("font", find("fontname").and_then(|p| p.value("value")).unwrap_or(""));
    let mut set = |id: &str, v: Option<[f64; 4]>| {
        if let Some(v) = v {
            if c.gen_params.set(schema, id, v.map(|x| x as f32), None).is_err() {
                notes.dropped(&format!("title setting '{id}' that is not a number"), at);
            }
        }
    };
    let one = |v: Option<f64>| v.map(|v| [v, 0.0, 0.0, 0.0]);
    set("size", one(number("fontsize").map(|v| v * 1080.0 / height.max(1) as f64)));
    let style = number("fontstyle").map(|v| v as i32).filter(|v| (1..=4).contains(v)).map(|v| v - 1);
    set("weight", one(style.map(|v| if v & 1 != 0 { BOLD as f64 } else { 400.0 })));
    set("italic", one(style.map(|v| (v >> 1) as f64)));
    set("align", one(number("fontalign").map(|v| (v - 1.0).clamp(0.0, 2.0))));
    set("tracking", one(number("fonttrack")));
    let color = find("fontcolor")
        .and_then(|p| p.child("value"))
        .map(|v| ["red", "green", "blue", "alpha"].map(|k| v.number(k).unwrap_or(255.0) / 255.0));
    set("color", color);
    let origin =
        find("origin").and_then(|p| p.child("value")).and_then(|v| Some([v.number("horiz")? + 0.5, v.number("vert")? + 0.5, 0.0, 0.0]));
    set("position", origin);
    true
}
