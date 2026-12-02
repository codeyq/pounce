//! Clip parameters ↔ `adjust-*` elements with keyframes. Positions are percent of the frame height with y up, rotation is counter-clockwise.
use super::{blend_id, blend_number};
use crate::exact::{parse_secs, secs};
use crate::notes::Notes;
use crate::xml::{Element, parse_bool, parse_f64};
use pn_base::*;
use pn_model::*;

/// Local element time of a clip: `start` is the element time at local time `origin`.
#[derive(Copy, Clone)]
pub(super) struct Local {
    pub start: Time,
    pub origin: Time,
    pub frame: Time,
}
impl Local {
    pub fn out(&self, t: Time) -> Time {
        self.start + (t - self.origin)
    }
    pub fn back(&self, t: Time) -> Time {
        self.origin + (t - self.start)
    }
}
/// Sizes in timeline pixels.
#[derive(Copy, Clone)]
pub(super) struct Sizes {
    /// Height of the timeline frame.
    pub frame: f64,
    /// Height of the picture as scaled into it.
    pub layer: f64,
}
impl Sizes {
    pub fn new(seq: (u32, u32), media: Option<(u32, u32)>, mode: i32) -> Sizes {
        let (w, h) = (seq.0.max(1) as f64, seq.1.max(1) as f64);
        let layer = match media.filter(|m| m.0 > 0 && m.1 > 0) {
            Some((mw, mh)) => {
                let (kx, ky) = (w / mw as f64, h / mh as f64);
                mh as f64
                    * match mode {
                        1 => kx.max(ky),
                        3 => 1.0,
                        _ => kx.min(ky),
                    }
            }
            None => h,
        };
        Sizes { frame: h, layer }
    }
}
/// Shape names of a fade. One-sided shapes swap between fade in and fade out; the default ones are slow at the transparent end of a picture
/// and equal power for sound. (The logarithmic one of sound has no name there: equal power is the nearest, and it is said.)
fn fade_name(curve: &str, fade_in: bool, audio: bool) -> &'static str {
    let usual = match (curve, audio) {
        ("linear", _) => return "linear",
        ("s_curve", _) => return "easeInOut",
        ("equal_power" | "logarithmic", true) | ("exponential", false) => true,
        _ => false,
    };
    if usual == fade_in { "easeIn" } else { "easeOut" }
}

// ---- values
#[derive(Copy, Clone, PartialEq)]
enum Unit {
    Plain,
    Position,
    Scale,
    Rotation,
    Anchor,
    /// Pixels of the scaled picture, as percent of its height.
    Crop,
    Percent,
    Decibel,
}
fn out_value(u: Unit, s: &Sizes, v: &[f32; 4]) -> String {
    let (x, y) = (v[0] as f64, v[1] as f64);
    match u {
        Unit::Plain => x.to_string(),
        Unit::Position => format!("{} {}", x * 100.0 / s.frame, plus(-y * 100.0 / s.frame)),
        Unit::Scale => format!("{x} {y}"),
        Unit::Rotation => plus(-x).to_string(),
        Unit::Anchor => format!("{} {}", x * 100.0 / s.layer, plus(-y * 100.0 / s.layer)),
        Unit::Crop => (x * 100.0 / s.layer).to_string(),
        Unit::Percent => (x / 100.0).to_string(),
        Unit::Decibel => format!("{x}dB"),
    }
}
/// −0 is written 0.
fn plus(v: f64) -> f64 {
    v + 0.0
}
fn in_value(u: Unit, s: &Sizes, text: &str) -> Option<[f64; 2]> {
    let mut w = text.split_whitespace().map(|t| parse_f64(t.trim_end_matches("dB").trim_end_matches('%')));
    let x = w.next()?;
    let y = w.next().flatten();
    if u == Unit::Decibel && text.trim().to_ascii_lowercase().starts_with("-inf") {
        return Some([-100.0, 0.0]);
    }
    let x = x?;
    Some(match u {
        Unit::Plain | Unit::Decibel => [x, 0.0],
        Unit::Position => [x * s.frame / 100.0, plus(-y? * s.frame / 100.0)],
        Unit::Scale => [x, y.unwrap_or(x)],
        Unit::Rotation => [plus(-x), 0.0],
        Unit::Anchor => [x * s.layer / 100.0, plus(-y? * s.layer / 100.0)],
        Unit::Crop => [x * s.layer / 100.0, 0.0],
        Unit::Percent => [x * 100.0, 0.0],
    })
}

// ---- writing
/// Picture adjustments in the order the DTD demands: crop, conform, transform, blend.
pub(super) fn video(c: &Clip, s: &Sizes, l: Local, at: &str, notes: &mut Notes) -> Vec<Element> {
    let schema = schemas::clip_video();
    let v = &c.video;
    let mut out = vec![];
    out.extend(crop(v, s, l, at, notes));
    match v.float(schema, "fit", c.key_origin) as i32 {
        0 => {}
        1 => out.push(Element::new("adjust-conform").attr("type", "fill")),
        3 => out.push(Element::new("adjust-conform").attr("type", "none")),
        _ => notes.approximated("stretched scaling: written as fitted", at),
    }
    let flips = [v.float(schema, "flip_h", c.key_origin) > 0.5, v.float(schema, "flip_v", c.key_origin) > 0.5];
    let mut e = Element::new("adjust-transform");
    let mut any = false;
    let mut params = vec![];
    for (id, unit, name) in [
        ("position", Unit::Position, "position"),
        ("zoom", Unit::Scale, "scale"),
        ("rotation", Unit::Rotation, "rotation"),
        ("anchor", Unit::Anchor, "anchor"),
    ] {
        let mut p = v.find(id).cloned();
        if id == "zoom" && flips != [false, false] {
            // a mirrored picture is one with negative scale
            let m = flips.map(|f| if f { -1.0f32 } else { 1.0 });
            let mut z = p.unwrap_or(ParamValue { id: "zoom".into(), comps: 2, v: [1.0, 1.0, 0.0, 0.0], keys: None, around: Around::STAY, text: None, axes: None });
            let flip = |v: [f32; 4]| [v[0] * m[0], v[1] * m[1], 0.0, 0.0];
            z.v = flip(z.v);
            z.keys = z.keys.map(|k| std::sync::Arc::new(k.iter().map(|k| Keyframe { v: flip(k.v), ..*k }).collect()));
            p = Some(z);
        }
        let Some(p) = p else { continue };
        any = true;
        let first = p.keys.as_deref().and_then(|k| k.first()).map_or(p.v, |k| k.v);
        e.set(name, out_value(unit, s, &first));
        params.extend(animation(name, &p, unit, s, l, at, notes));
    }
    e.extend(params);
    if any {
        out.push(e);
    }
    out.extend(blend(c, s, l, at, notes));
    out
}
/// `<param name><keyframeAnimation>` of an animated parameter.
fn animation(name: &str, p: &ParamValue, unit: Unit, s: &Sizes, l: Local, at: &str, notes: &mut Notes) -> Option<Element> {
    let keys = p.keys.as_deref().filter(|k| !k.is_empty())?;
    Some(Element::new("param").attr("name", name).with(key_list(keys, unit, s, l, at, notes)))
}
/// Easing of the segment after a key as (start eased, end eased).
fn eased(k: &Keyframe) -> (bool, bool) {
    if k.interp != Interp::Bezier {
        return (false, false);
    }
    let [x1, y1, x2, y2] = k.ease;
    (x1 > 0.0 && y1 < x1, x2 < 1.0 && y2 > x2)
}
fn key_list(keys: &[Keyframe], unit: Unit, s: &Sizes, l: Local, at: &str, notes: &mut Notes) -> Element {
    let mut rows: Vec<(Time, [f32; 4], bool, bool)> = vec![];
    let mut into = false;
    for (i, k) in keys.iter().enumerate() {
        let (out_of, next_into) = eased(k);
        rows.push((k.t, k.v, into, out_of));
        into = next_into;
        if k.interp == Interp::Bezier
            && i + 1 < keys.len()
            && ![[0.42, 0.0, 0.58, 1.0], [0.42, 0.0, 1.0, 1.0], [0.0, 0.0, 0.58, 1.0]].contains(&k.ease)
        {
            notes.approximated("eased keyframes with their own curve: written as standard ease", at);
        }
        if let Some(next) = keys.get(i + 1).filter(|_| k.interp == Interp::Hold) {
            notes.approximated("hold keyframes: the value is held by a second key", at);
            if next.t - l.frame > k.t {
                rows.push((next.t - l.frame, k.v, false, false));
            }
        }
    }
    let mut e = Element::new("keyframeAnimation");
    for (t, v, into, out_of) in rows {
        let interp = match (into, out_of) {
            (true, true) => "ease",
            (true, false) => "easeIn",
            (false, true) => "easeOut",
            _ => "linear",
        };
        e.push(
            Element::new("keyframe")
                .attr("time", secs(l.out(t)))
                .attr("value", out_value(unit, s, &v))
                .attr("interp", interp)
                .attr("curve", "linear"),
        );
    }
    e
}
const SIDES: [&str; 4] = ["left", "right", "top", "bottom"];
fn crop(v: &ParamSet, s: &Sizes, l: Local, at: &str, notes: &mut Notes) -> Option<Element> {
    let p = v.find("crop")?;
    let keys = p.keys.as_deref().map_or(&[][..], |k| k);
    let still = keys.first().map_or(p.v, |k| k.v);
    let mut rect = Element::new("trim-rect");
    for (i, side) in SIDES.iter().enumerate() {
        rect.set(side, out_value(Unit::Crop, s, &[still[i], 0.0, 0.0, 0.0]));
    }
    for (i, side) in SIDES.iter().enumerate() {
        let mine: Vec<Keyframe> = keys.iter().map(|k| Keyframe { v: [k.v[i], 0.0, 0.0, 0.0], ..*k }).collect();
        if mine.iter().any(|k| k.v[0] != 0.0) {
            rect.push(Element::new("param").attr("name", side).with(key_list(&mine, Unit::Crop, s, l, at, notes)));
        }
    }
    Some(Element::new("adjust-crop").attr("mode", "trim").with(rect))
}
fn fades(c: &Clip, curves: [&str; 2], audio: bool) -> Vec<Element> {
    let mut out = vec![];
    if c.fade_in.0 > 0 {
        out.push(Element::new("fadeIn").attr("type", fade_name(curves[0], true, audio)).attr("duration", secs(c.fade_in)));
    }
    if c.fade_out.0 > 0 {
        out.push(Element::new("fadeOut").attr("type", fade_name(curves[1], false, audio)).attr("duration", secs(c.fade_out)));
    }
    out
}
fn choice(set: &ParamSet, s: &'static ParamSchema, id: &str) -> &'static str {
    s.def(id).and_then(|d| d.choices.get(set.float(s, id, Time::ZERO) as usize).copied()).unwrap_or("")
}
fn blend(c: &Clip, s: &Sizes, l: Local, at: &str, notes: &mut Notes) -> Option<Element> {
    let schema = schemas::clip_video();
    let mode = choice(&c.video, schema, "blend");
    let number = blend_number(mode).unwrap_or_else(|| {
        notes.dropped(&format!("blend mode '{mode}'"), at);
        0
    });
    let p = c.video.find("opacity");
    let curve = choice(&c.video, schema, "fade_curve");
    let fades = fades(c, [curve, curve], false);
    if p.is_none() && number == 0 && fades.is_empty() {
        return None;
    }
    let keys = p.and_then(|p| p.keys.as_deref()).filter(|k| !k.is_empty());
    let still = keys.and_then(|k| k.first().map(|k| k.v)).or(p.map(|p| p.v)).unwrap_or([100.0, 0.0, 0.0, 0.0]);
    let mut e = Element::new("adjust-blend").attr("amount", out_value(Unit::Percent, s, &still));
    if number != 0 {
        e.set("mode", number);
    }
    if keys.is_some() || !fades.is_empty() {
        let mut param = Element::new("param").attr("name", "amount").with_all(fades);
        param.extend(keys.map(|k| key_list(k, Unit::Percent, s, l, at, notes)));
        e.push(param);
    }
    Some(e)
}
/// Sound adjustments: volume, pan.
pub(super) fn audio(c: &Clip, l: Local, at: &str, notes: &mut Notes) -> Vec<Element> {
    let s = Sizes { frame: 1.0, layer: 1.0 };
    let schema = schemas::clip_audio();
    let mut out = vec![];
    let p = c.audio.find("volume");
    let keys = p.and_then(|p| p.keys.as_deref()).filter(|k| !k.is_empty());
    let curves = [choice(&c.audio, schema, "fade_in_curve"), choice(&c.audio, schema, "fade_out_curve")];
    if [c.fade_in, c.fade_out].iter().zip(curves).any(|(d, k)| d.0 > 0 && k == "logarithmic") {
        notes.approximated("logarithmic fade", at);
    }
    let fades = fades(c, curves, true);
    if p.is_some() || !fades.is_empty() {
        let still = keys.and_then(|k| k.first().map(|k| k.v)).or(p.map(|p| p.v)).unwrap_or_default();
        let mut e = Element::new("adjust-volume").attr("amount", out_value(Unit::Decibel, &s, &still));
        if keys.is_some() || !fades.is_empty() {
            let mut param = Element::new("param").attr("name", "amount").with_all(fades);
            param.extend(keys.map(|k| key_list(k, Unit::Decibel, &s, l, at, notes)));
            e.push(param);
        }
        out.push(e);
    }
    if let Some(p) = c.audio.find("pan") {
        let still = p.keys.as_deref().and_then(|k| k.first()).map_or(p.v, |k| k.v);
        let mut e = Element::new("adjust-panner").attr("mode", "1 (Stereo Left/Right)").attr("amount", out_value(Unit::Plain, &s, &still));
        e.extend(animation("amount", p, Unit::Plain, &s, l, at, notes));
        out.push(e);
    }
    out
}

// ---- reading
fn store(
    set: &mut ParamSet,
    schema: &'static ParamSchema,
    id: &str,
    comp: usize,
    still: Option<[f64; 2]>,
    keys: Vec<(Time, [f64; 2], Ease)>,
    at: &str,
    notes: &mut Notes,
) {
    let Some(def) = schema.def(id) else { return };
    let wide = def.ty.comps() == 2;
    let put = |mut x: [f32; 4], v: [f64; 2]| {
        x[comp] = v[0] as f32;
        if wide {
            x[1] = v[1] as f32;
        }
        x
    };
    let result = if keys.is_empty() {
        let Some(v) = still else { return };
        let x = put(set.find(id).map_or(def.def, |p| p.v), v);
        // (the other axes have keyframes already: those stay)
        if def.ty.comps() > 1 && set.animated(id) { (comp..=comp + wide as usize).try_for_each(|c| set.put_axis_still(schema, id, c, x[c])) } else { set.set(schema, id, x, None) }
    } else {
        let base = set.find(id).map_or(def.def, |p| p.v);
        let mut mine: Vec<Keyframe> = keys.iter().map(|(t, v, _)| Keyframe::vec(*t, put(base, *v))).collect();
        for i in 0..mine.len().saturating_sub(1) {
            if let Some(ease) = Ease::between(keys[i].2, keys[i + 1].2) {
                (mine[i].interp, mine[i].ease) = (Interp::Bezier, ease);
            }
        }
        // (the axes come one after the other, each in its own way)
        if !set.animated(id) {
            set.set_keys(schema, id, mine)
        } else {
            (comp..=comp + wide as usize).try_for_each(|c| set.put_axis_list(schema, id, c, mine.iter().map(|k| pn_model::params::of_axis(k, c)).collect()))
        }
    };
    if let Err(e) = result {
        notes.dropped("a setting that is not a number", format!("{at}: {e}"));
    }
}
/// Speed change over a key.
#[derive(Copy, Clone, Default)]
struct Ease {
    into: bool,
    out_of: bool,
}
impl Ease {
    fn of(k: &Element) -> Ease {
        match k.get("interp").unwrap_or("linear") {
            "ease" => Ease { into: true, out_of: true },
            "easeIn" => Ease { into: true, out_of: false },
            "easeOut" => Ease { into: false, out_of: true },
            _ => Ease::default(),
        }
    }
    fn between(a: Ease, b: Ease) -> Option<[f32; 4]> {
        match (a.out_of, b.into) {
            (true, true) => Some(EASE_DEFAULT),
            (true, false) => Some([0.42, 0.0, 1.0, 1.0]),
            (false, true) => Some([0.0, 0.0, 0.58, 1.0]),
            _ => None,
        }
    }
}
fn param<'a>(e: &'a Element, name: &'a str) -> Option<&'a Element> {
    e.all("param").find(|p| p.get("name") == Some(name))
}
fn keys(p: Option<&Element>, u: Unit, s: &Sizes, l: Local) -> Vec<(Time, [f64; 2], Ease)> {
    let mut out: Vec<(Time, [f64; 2], Ease)> = p
        .and_then(|p| p.child("keyframeAnimation"))
        .into_iter()
        .flat_map(|a| a.all("keyframe"))
        .filter_map(|k| Some((l.back(parse_secs(k.get("time")?)?), in_value(u, s, k.get("value")?)?, Ease::of(k))))
        .collect();
    out.sort_by_key(|k| k.0);
    out.dedup_by_key(|k| k.0);
    out
}
fn off(e: &Element) -> bool {
    e.get("enabled").and_then(parse_bool) == Some(false)
}
/// Applies a picture adjustment; false = not one of ours.
pub(super) fn read_video(e: &Element, c: &mut Clip, s: &Sizes, l: Local, at: &str, notes: &mut Notes) -> bool {
    let schema = schemas::clip_video();
    match e.name.as_str() {
        "adjust-transform" if !off(e) => {
            let mut flips = [false; 2];
            for (id, unit, name) in [
                ("position", Unit::Position, "position"),
                ("zoom", Unit::Scale, "scale"),
                ("rotation", Unit::Rotation, "rotation"),
                ("anchor", Unit::Anchor, "anchor"),
            ] {
                let p = param(e, name);
                let text = p.and_then(|p| p.get("value")).or(e.get(name));
                let mut still = text.and_then(|t| in_value(unit, s, t));
                let mut k = keys(p, unit, s, l);
                if id == "zoom" {
                    let first = k.first().map(|k| k.1).or(still).unwrap_or([1.0, 1.0]);
                    flips = [first[0] < 0.0, first[1] < 0.0];
                    let m = flips.map(|f| if f { -1.0 } else { 1.0 });
                    still = still.map(|v| [v[0] * m[0], v[1] * m[1]]);
                    k.iter_mut().for_each(|k| k.1 = [k.1[0] * m[0], k.1[1] * m[1]]);
                }
                store(&mut c.video, schema, id, 0, still, k, at, notes);
            }
            for (id, f) in [("flip_h", flips[0]), ("flip_v", flips[1])] {
                let _ = c.video.set_f(schema, id, f as u8 as f32);
            }
            if e.get("tracking").is_some() {
                notes.dropped("object tracking", at);
            }
        }
        "adjust-blend" => {
            let p = param(e, "amount");
            let still = p.and_then(|p| p.get("value")).or(e.get("amount")).and_then(|t| in_value(Unit::Percent, s, t));
            store(&mut c.video, schema, "opacity", 0, still, keys(p, Unit::Percent, s, l), at, notes);
            if let Some(f) = p {
                let (a, b) = read_fades(f, c, schema, "fade_curve", false);
                if a.is_some() && b.is_some() && a != b {
                    notes.approximated("different shapes of fade in and fade out: the first is used for both", at);
                }
                let _ = c.video.set_f(schema, "fade_curve", a.or(b).unwrap_or(0) as f32);
            }
            let number = e.get("mode").and_then(|m| m.split_whitespace().next()).and_then(|m| m.parse::<i64>().ok()).unwrap_or(0);
            match blend_id(number).and_then(|id| schemas::BLEND_MODES.iter().position(|b| *b == id)) {
                Some(i) => drop(c.video.set_f(schema, "blend", i as f32)),
                // linear dodge is the same sum as add
                None if number == 12 => drop(c.video.set_f(schema, "blend", 1.0)),
                None => notes.dropped(&format!("blend mode {number}"), at),
            }
        }
        "adjust-conform" => {
            let mode = match e.get("type") {
                Some("fill") => 1.0,
                Some("none") => 3.0,
                _ => 0.0,
            };
            let _ = c.video.set_f(schema, "fit", mode);
        }
        "adjust-crop" if !off(e) => read_crop(e, c, s, l, at, notes),
        "adjust-crop" | "adjust-transform" => {}
        _ => return false,
    }
    true
}
fn sides(r: &Element, s: &Sizes) -> [f64; 4] {
    SIDES.map(|n| r.get(n).and_then(parse_f64).unwrap_or(0.0) * s.layer / 100.0)
}
fn read_crop(e: &Element, c: &mut Clip, s: &Sizes, l: Local, at: &str, notes: &mut Notes) {
    let schema = schemas::clip_video();
    match e.get("mode") {
        Some("trim") | None => {
            let Some(r) = e.child("trim-rect") else { return };
            for (i, side) in SIDES.iter().enumerate() {
                let p = param(r, side);
                let still = p.and_then(|p| p.get("value")).or(r.get(side)).and_then(|t| in_value(Unit::Crop, s, t));
                store(&mut c.video, schema, "crop", i, still, keys(p, Unit::Crop, s, l), at, notes);
            }
        }
        // the cropped part fills the frame: crop, then scale about its center
        Some("crop") => {
            let Some(r) = e.child("crop-rect") else { return };
            fill(c, &[(None, sides(r, s))], s, at, notes);
        }
        Some("pan") => {
            let rects: Vec<[f64; 4]> = e.all("pan-rect").map(|r| sides(r, s)).collect();
            if let [a, b] = rects[..] {
                let end = c.dur;
                fill(c, &[(Some(Time::ZERO), a), (Some(end), b)], s, at, notes);
            }
        }
        Some(m) => notes.dropped(&format!("crop mode '{m}'"), at),
    }
}
/// Zoom and anchor that bring a part of the picture to the full frame, keyed when there are two.
fn fill(c: &mut Clip, rects: &[(Option<Time>, [f64; 4])], s: &Sizes, at: &str, notes: &mut Notes) {
    let schema = schemas::clip_video();
    let mut set = |id: &str, f: &dyn Fn(&[f64; 4]) -> [f32; 4]| {
        let keys: Vec<Keyframe> =
            rects.iter().filter_map(|(t, r)| t.map(|t| Keyframe { interp: Interp::Bezier, ..Keyframe::vec(t, f(r)) })).collect();
        let r = if keys.is_empty() { c.video.set(schema, id, f(&rects[0].1), None) } else { c.video.set_keys(schema, id, keys) };
        if r.is_err() {
            notes.dropped("a crop that leaves nothing", at);
        }
    };
    let height = s.layer;
    set("zoom", &|r| {
        let z = (height / (height - r[2] - r[3]).max(1.0)) as f32;
        [z, z, 0.0, 0.0]
    });
    set("anchor", &|r| [((r[0] - r[1]) / 2.0) as f32, ((r[2] - r[3]) / 2.0) as f32, 0.0, 0.0]);
}
/// Fade lengths into the clip; returns the choices of `curve` that have the shapes.
fn read_fades(p: &Element, c: &mut Clip, schema: &'static ParamSchema, curve: &str, audio: bool) -> (Option<usize>, Option<usize>) {
    let choices = schema.def(curve).map_or(&[][..], |d| d.choices);
    let read = |name: &str, fade_in: bool| {
        let f = p.child(name)?;
        let kind = f.get("type").unwrap_or(if fade_in { "easeIn" } else { "easeOut" });
        let index = choices.iter().position(|c| fade_name(c, fade_in, audio) == kind).unwrap_or(0);
        Some((parse_secs(f.get("duration")?)?.max(Time::ZERO), index))
    };
    let (a, b) = (read("fadeIn", true), read("fadeOut", false));
    c.fade_in = a.map_or(Time::ZERO, |a| a.0);
    c.fade_out = b.map_or(Time::ZERO, |b| b.0);
    (a.map(|a| a.1), b.map(|b| b.1))
}
pub(super) fn read_audio(e: &Element, c: &mut Clip, l: Local, at: &str, notes: &mut Notes) -> bool {
    let s = Sizes { frame: 1.0, layer: 1.0 };
    let schema = schemas::clip_audio();
    let p = param(e, "amount");
    match e.name.as_str() {
        "adjust-volume" => {
            let still = p.and_then(|p| p.get("value")).or(e.get("amount")).and_then(|t| in_value(Unit::Decibel, &s, t));
            store(&mut c.audio, schema, "volume", 0, still, keys(p, Unit::Decibel, &s, l), at, notes);
            if let Some(f) = p {
                let (a, b) = read_fades(f, c, schema, "fade_in_curve", true);
                for (id, i) in [("fade_in_curve", a), ("fade_out_curve", b)] {
                    if let Some(i) = i {
                        let _ = c.audio.set_f(schema, id, i as f32);
                    }
                }
            }
        }
        "adjust-panner" => {
            let mode = e.get("mode").and_then(|m| m.split_whitespace().next()).unwrap_or("0");
            if !["0", "1"].contains(&mode) {
                notes.dropped("surround panning", at);
                return true;
            }
            let still = e.get("amount").and_then(|t| in_value(Unit::Plain, &s, t));
            store(&mut c.audio, schema, "pan", 0, still, keys(p, Unit::Plain, &s, l), at, notes);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fade_names_invert() {
        for (schema, curve, audio) in [(schemas::clip_video(), "fade_curve", false), (schemas::clip_audio(), "fade_in_curve", true)] {
            for fade_in in [true, false] {
                let names: std::collections::HashSet<&str> =
                    schema.def(curve).unwrap().choices.iter().map(|c| fade_name(c, fade_in, audio)).collect();
                assert_eq!(names.len(), 4, "{curve}: every curve has its own name, but the logarithmic one of sound");
            }
        }
        assert_eq!((fade_name("equal_power", true, true), fade_name("equal_power", false, true)), ("easeIn", "easeOut"));
        assert_eq!((fade_name("logarithmic", true, true), fade_name("logarithmic", false, true)), ("easeIn", "easeOut"), "the nearest");
    }
    #[test]
    fn blend_numbers_invert() {
        for m in schemas::BLEND_MODES {
            if let Some(n) = blend_number(m) {
                assert_eq!(blend_id(n), Some(*m));
            }
        }
    }
}
