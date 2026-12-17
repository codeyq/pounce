//! What changed, in words with values: "exposure 0→0.5". Every field of the model is told; the tests below change them one by one.
use pn_base::*;
use pn_model::params::value_json;
use pn_model::*;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// Words of one thing: the rest is counted.
const MAX: usize = 10;
type Schema = Option<&'static ParamSchema>;

pub fn short(mut w: Vec<String>) -> String {
    if w.len() > MAX {
        let n = w.len() - MAX;
        w.truncate(MAX);
        w.push(format!("… {n} more"))
    }
    w.join(", ")
}
fn plain<T: Serialize>(v: &T) -> String {
    match json!(v) {
        Value::String(s) if s.is_empty() => "none".into(),
        Value::String(s) if s.chars().count() > 40 => format!("'{}…'", s.chars().take(40).collect::<String>()),
        Value::String(s) if s.contains([' ', ',']) => format!("'{s}'"),
        Value::String(s) => s,
        Value::Null => "none".into(),
        v => v.to_string(),
    }
}
fn field<T: Serialize + PartialEq>(w: &mut Vec<String>, name: &str, a: &T, b: &T) {
    if a != b {
        w.push(format!("{name} {}→{}", plain(a), plain(b)))
    }
}
fn flag(w: &mut Vec<String>, a: bool, b: bool, on: &str, off: &str) {
    if a != b {
        w.push(if b { on } else { off }.into())
    }
}
fn num(f: f32) -> Value {
    // what a person would write: five digits carry every slider
    let r = format!("{f:.5}").parse::<f64>().unwrap_or(0.0);
    if r.fract() == 0.0 && r.abs() < 1e9 { json!(r as i64) } else { json!(r) }
}
fn numbers(v: Value) -> Value {
    match v {
        Value::Number(n) if n.is_f64() => num(n.as_f64().unwrap_or(0.0) as f32),
        Value::Array(l) => Value::Array(l.into_iter().map(numbers).collect()),
        v => v,
    }
}
fn value(d: Option<&ParamDef>, s: &ParamSet, id: &str) -> String {
    if s.is_off(id) {
        return "off".into();
    }
    match (s.find(id), d) {
        (Some(v), _) if v.text.is_some() => plain(&v.text.as_deref().unwrap_or("")),
        (Some(v), _) if v.keys.as_ref().is_some_and(|k| !k.is_empty()) => {
            let n = v.keys.as_ref().map_or(0, |k| k.len());
            format!("{n} key{}", if n == 1 { "" } else { "s" })
        }
        (Some(v), Some(d)) => plain(&numbers(pn_model::spoken::show_json(pn_model::spoken::of_def(d), &value_json(d, &v.v)))),
        (Some(v), None) => plain(&v.v[..(v.comps as usize).min(4)].iter().map(|x| num(*x)).collect::<Vec<_>>()),
        (None, Some(d)) if d.ty == ParamType::Str => "none".into(),
        // an automatic one that is not set: no number, what is found is said by param_get
        (None, Some(d)) if d.auto => "auto".into(),
        (None, Some(d)) => plain(&numbers(pn_model::spoken::show_json(pn_model::spoken::of_def(d), &value_json(d, &d.def)))),
        (None, None) => "default".into(),
    }
}
/// `who` stands before the first name ("glow", "node 2"), "" for the object itself.
pub fn params(w: &mut Vec<String>, who: &str, s: Schema, a: &ParamSet, b: &ParamSet) {
    if a == b {
        return;
    }
    let mut ids: Vec<&str> = a.iter().chain(b.iter()).map(|v| &*v.id).collect();
    ids.sort_unstable();
    ids.dedup();
    let before = w.len();
    let who = if who.is_empty() { String::new() } else { format!("{who} ") };
    for id in ids {
        if a.find(id) == b.find(id) && a.is_off(id) == b.is_off(id) {
            continue;
        }
        let d = s.and_then(|s| s.def(id));
        let (x, y) = (value(d, a, id), value(d, b, id));
        // the unit as it may be written, without its reference ("px@1080")
        let unit = d.map_or("", |d| d.unit.split('@').next().unwrap_or(""));
        let unit = if unit.is_empty() || y.ends_with("key") || y.ends_with("keys") || y == "off" { String::new() } else { format!(" {unit}") };
        w.push(if x == y { format!("{who}{id} {y} changed") } else { format!("{who}{id} {x}→{y}{unit}") })
    }
    let mut linked: Vec<_> = a.links().chain(b.links()).map(|l| l.0.clone()).collect();
    linked.sort_unstable();
    linked.dedup();
    for id in linked.iter().filter(|id| a.link(id) != b.link(id)) {
        w.push(match b.link(id) {
            Some(l) => format!("{who}{id} linked: {}", l.text),
            None => format!("{who}{id} not linked any more"),
        })
    }
    // only what is switched off without a value
    if w.len() == before {
        w.push(format!("{who}parameters"))
    }
}
fn effects(w: &mut Vec<String>, a: &[Effect], b: &[Effect], schema: impl Fn(&str) -> Schema) {
    if a == b {
        return;
    }
    let before = w.len();
    for e in a.iter().filter(|e| !b.iter().any(|x| x.id == e.id)) {
        w.push(format!("removed fx:{} {}", e.id, e.kind))
    }
    for e in b {
        let Some(x) = a.iter().find(|x| x.id == e.id) else {
            w.push(format!("added fx:{} {}", e.id, e.kind));
            continue;
        };
        let who = format!("fx:{}", e.id);
        if x.kind != e.kind {
            w.push(format!("{who} type {}→{}", x.kind, e.kind))
        }
        flag(w, x.enabled, e.enabled, &format!("{who} {} on", e.kind), &format!("{who} {} off", e.kind));
        params(w, &who, schema(&e.kind), &x.params, &e.params);
        if x.comp != e.comp {
            w.push(format!("{who} composition comp:{}", e.comp))
        }
        if (&x.masks, &x.mask_params) != (&e.masks, &e.mask_params) {
            w.push(match (x.masks.len(), e.masks.len()) {
                (a, b) if a == b => format!("{who} masks changed"),
                (a, b) => format!("{who} masks {a}→{b}"),
            })
        }
    }
    if w.len() == before {
        w.push("order of the effects".into())
    }
}
fn transition(w: &mut Vec<String>, edge: &str, r: FrameRate, a: &Option<Transition>, b: &Option<Transition>) {
    if a == b {
        return;
    }
    match (a, b) {
        (_, None) => w.push(format!("no {edge} transition")),
        (None, Some(t)) => w.push(format!("{edge} transition {} {}f", t.kind, r.to_frame_round(t.dur))),
        (Some(x), Some(t)) => {
            if x.kind != t.kind || x.dur != t.dur {
                w.push(format!("{edge} transition {} {}f→{} {}f", x.kind, r.to_frame_round(x.dur), t.kind, r.to_frame_round(t.dur)))
            }
            field(w, &format!("{edge} transition align"), &num(x.align), &num(t.align));
            flag(w, x.off, t.off, &format!("{edge} transition off"), &format!("{edge} transition on"));
            params(w, &format!("{edge} transition"), schemas::transition(&t.kind), &x.params, &t.params)
        }
    }
}
fn pipeline(w: &mut Vec<String>, who: &str, a: &ColorPipeline, b: &ColorPipeline) {
    if a == b {
        return;
    }
    let n = |s: &str| format!("{who}{s}");
    field(w, &n("transform"), &a.mode, &b.mode);
    field(w, &n("lut"), &a.lut, &b.lut);
    field(w, &n("lut_input"), &a.lut_input, &b.lut_input);
    field(w, &n("lut_output"), &a.lut_output, &b.lut_output);
    field(w, &n("lut_mix"), &num(a.lut_mix), &num(b.lut_mix));
    field(w, &n("look"), &a.look, &b.look);
    field(w, &n("look_mix"), &num(a.look_mix), &num(b.look_mix));
    let hdr = |p: &ColorPipeline| p.hdr.map_or(json!("auto"), num);
    field(w, &n("hdr"), &hdr(a), &hdr(b))
}
fn node_schema(n: &Node) -> Schema {
    match n.kind {
        NodeType::Corrector => Some(schemas::node()),
        NodeType::Parallel | NodeType::Layer => Some(schemas::layer()),
        NodeType::Transform => Some(schemas::transform_node()),
        NodeType::Fx => schemas::video_fx(&n.fx),
        _ => None,
    }
}
const CURVES: [(CurveKind, &str); 10] = [
    (CurveKind::Y, "y"), (CurveKind::R, "r"), (CurveKind::G, "g"), (CurveKind::B, "b"), (CurveKind::HueHue, "hue_hue"),
    (CurveKind::HueSat, "hue_sat"), (CurveKind::HueLum, "hue_lum"), (CurveKind::LumSat, "lum_sat"), (CurveKind::SatSat, "sat_sat"),
    (CurveKind::SatLum, "sat_lum"),
];
fn node(w: &mut Vec<String>, a: &Node, b: &Node) {
    let who = format!("node {}", b.id);
    if a.kind != b.kind {
        field(w, &format!("{who} kind"), &a.kind, &b.kind)
    }
    field(w, &format!("{who} label"), &a.label, &b.label);
    field(w, &format!("{who} label color"), &a.color, &b.color);
    flag(w, a.enabled, b.enabled, &format!("{who} on"), &format!("{who} off"));
    if a.enabled == b.enabled {
        flag(w, a.held, b.held, &format!("{who} comes back with the grade"), &format!("{who} stays off when the grade comes back"))
    }
    params(w, &who, node_schema(b), &a.params, &b.params);
    for (k, n) in CURVES {
        if a.curves.get(k) != b.curves.get(k) {
            w.push(format!("{who} curve {n} {}→{} points", a.curves.get(k).len(), b.curves.get(k).len()))
        }
    }
    field(w, &format!("{who} lut"), &a.lut, &b.lut);
    if a.shapes != b.shapes {
        w.push(format!("{who} keyed curves {}→{}", a.shapes.len(), b.shapes.len()))
    }
    if a.warp != b.warp {
        w.push(format!("{who} warp {}→{} points", a.warp.len(), b.warp.len()))
    }
    field(w, &format!("{who} lut_mix"), &num(a.lut_mix), &num(b.lut_mix));
    field(w, &format!("{who} effect"), &a.fx, &b.fx);
    field(w, &format!("{who} covers"), &a.hides, &b.hides);
    field(w, &format!("{who} inputs"), &a.inputs, &b.inputs);
    field(w, &format!("{who} key"), &a.key_in, &b.key_in);
    field(w, &format!("{who} inside"), &a.inside, &b.inside);
    field(w, &format!("{who} output"), &a.output, &b.output);
    field(w, &format!("{who} late_blue"), &a.late_blue, &b.late_blue);
    if a.strokes != b.strokes {
        w.push(format!("{who} key strokes {}→{}", a.strokes.len(), b.strokes.len()))
    }
    flag(w, !a.shared.is_empty(), !b.shared.is_empty(), &format!("{who} shared"), &format!("{who} is its clip's own"));
    if !b.shared.is_empty() && !a.shared.is_empty() && a.shared != b.shared {
        w.push(format!("{who} is another shared node"))
    }
    flag(w, a.locked, b.locked, &format!("{who} locked"), &format!("{who} unlocked"));
    for x in a.windows.iter().filter(|x| !b.windows.iter().any(|y| y.id == x.id)) {
        w.push(format!("{who} removed window {}", x.id))
    }
    for y in &b.windows {
        let Some(x) = a.windows.iter().find(|x| x.id == y.id) else {
            w.push(format!("{who} added window {} {}", y.id, plain(&y.kind)));
            continue;
        };
        if x == y {
            continue;
        }
        let who = format!("window {}", y.id);
        let before = w.len();
        field(w, &format!("{who} shape"), &x.kind, &y.kind);
        field(w, &format!("{who} name"), &x.name, &y.name);
        flag(w, x.disabled, y.disabled, &format!("{who} off"), &format!("{who} on"));
        flag(w, x.invert, y.invert, &format!("{who} inverted"), &format!("{who} not inverted"));
        field(w, &format!("{who} combine"), &x.op, &y.op);
        params(w, &who, Some(schemas::window()), &x.params, &y.params);
        if x.points != y.points {
            w.push(format!("{who} {}→{} points", x.points.len(), y.points.len()))
        }
        if x.paint != y.paint {
            w.push(format!("{who} mask strokes {}→{}", x.paint.len(), y.paint.len()))
        }
        if x.outline != y.outline || w.len() == before {
            w.push(format!("{who} outline"))
        }
    }
    if a.windows.len() == b.windows.len() && a.windows.iter().zip(&b.windows).any(|(x, y)| x.id != y.id) {
        w.push(format!("{who} order of the windows"))
    }
}
/// What the nodes of a graph do, with their values: "exposure -0.5, lut Film.cube 50 %".
pub fn set_in(g: &Grade) -> Vec<String> {
    let mut w = vec![];
    for n in pn_model::edit::compound::on(g).filter(|_| !g.off) {
        let s = node_schema(n);
        if n.kind == NodeType::Fx {
            w.push(format!("effect {}", n.fx))
        }
        for v in n.params.iter().filter(|v| !n.params.is_off(&v.id) && (v.keys.is_some() || !n.params.is_default(&v.id))) {
            let d = s.and_then(|s| s.def(&v.id));
            let unit = d.map_or("", |d| d.unit.split('@').next().unwrap_or(""));
            let x = value(d, &n.params, &v.id);
            w.push(if unit.is_empty() || x.ends_with("key") || x.ends_with("keys") { format!("{} {x}", v.id) } else { format!("{} {x} {unit}", v.id) })
        }
        for (k, name) in CURVES.iter().filter(|(k, _)| n.curves.get(*k) != Curves::default().get(*k)) {
            w.push(format!("curve {name} {} points", n.curves.get(*k).len()))
        }
        if !n.lut.is_empty() {
            let mix = if n.lut_mix == 1.0 { String::new() } else { format!(" {} %", num(n.lut_mix * 100.0)) };
            w.push(format!("lut {}{mix}", file_name(&n.lut)))
        }
        if !n.windows.is_empty() {
            w.push(format!("{} window{}", n.windows.len(), if n.windows.len() == 1 { "" } else { "s" }))
        }
    }
    w
}
pub fn grade(w: &mut Vec<String>, a: Option<&Grade>, b: Option<&Grade>) {
    let (a, b) = match (a, b) {
        (None, None) => return,
        (Some(_), None) => return w.push("grade removed".into()),
        (None, Some(b)) => {
            // a new grade counts as changes to an untouched one
            w.push("grade added".into());
            (None, b)
        }
        (Some(a), Some(b)) if a == b => return,
        (Some(a), Some(b)) => (Some(a), b),
    };
    let none = Grade { nodes: vec![], output: 0, ..Default::default() };
    let old = a.unwrap_or(&none);
    let before = w.len();
    if a.is_some() {
        field(w, "grade name", &old.name, &b.name);
        flag(w, !old.off, !b.off, "grade on", "grade off")
    }
    pipeline(w, "", &old.pipeline, &b.pipeline);
    for n in old.nodes.iter().filter(|n| !b.nodes.iter().any(|x| x.id == n.id)) {
        w.push(format!("removed node {}", n.id))
    }
    for n in &b.nodes {
        match old.nodes.iter().find(|x| x.id == n.id) {
            Some(x) => node(w, x, n),
            None => {
                if a.is_some() {
                    w.push(format!("added node {} {}", n.id, plain(&n.kind)))
                }
                node(w, &Node { params: Default::default(), curves: Default::default(), windows: vec![], lut: String::new(), lut_mix: 1.0, ..n.clone() }, n)
            }
        }
    }
    if a.is_some() {
        field(w, "grade output", &old.output, &b.output);
        field(w, "grade layers", &old.layers, &b.layers);
        // positions in the graph and the like
        if w.len() == before {
            w.push("node layout".into())
        }
    }
}
fn markers(w: &mut Vec<String>, r: FrameRate, a: &[Marker], b: &[Marker]) {
    // (a timeline has hundreds, and hardly any edit is about them)
    if a == b {
        return;
    }
    for m in a.iter().filter(|m| !b.iter().any(|x| x.id == m.id)) {
        w.push(format!("removed marker:{} {}f", m.id, r.to_frame_round(m.t)))
    }
    for m in b {
        let Some(x) = a.iter().find(|x| x.id == m.id) else {
            w.push(format!("added marker:{} {}f {}", m.id, r.to_frame_round(m.t), m.name).trim_end().to_string());
            continue;
        };
        let who = |n: &str| format!("marker:{} {n}", m.id);
        frames(w, &who("at"), r, x.t, m.t);
        frames(w, &who("dur"), r, x.dur, m.dur);
        field(w, &who("name"), &x.name, &m.name);
        field(w, &who("note"), &x.note, &m.note);
        field(w, &who("color"), &x.color, &m.color);
        field(w, &who("keywords"), &x.keywords, &m.keywords);
        if x.shapes != m.shapes {
            w.push(format!("marker:{} shapes {}→{}", m.id, x.shapes.len(), m.shapes.len()))
        }
        if let (Some(a), Some(b)) = (&x.chapter, &m.chapter) {
            field(w, &who("title"), &a.title, &b.title);
            frames(w, &who("thumbnail"), r, x.thumb(), m.thumb());
        }
        flag(w, x.chapter.is_none(), m.chapter.is_none(), &who("is no chapter"), &who("is a chapter"));
        if let (Some(a), Some(b)) = (&x.cue, &m.cue) {
            field(w, &who("character"), &a.character, &b.character);
        }
        flag(w, x.cue.is_none(), m.cue.is_none(), &who("is no cue"), &who("is a cue"));
        flag(w, x.off, m.off, &who("disabled"), &who("enabled"))
    }
    if w.is_empty() {
        w.push("markers".into())
    }
}
fn frames(w: &mut Vec<String>, name: &str, r: FrameRate, a: Time, b: Time) {
    if a != b {
        let (x, y) = (r.to_frame_round(a), r.to_frame_round(b));
        // less than a frame: in seconds
        w.push(if x == y { format!("{name} {:.4} s→{:.4} s", a.secs(), b.secs()) } else { format!("{name} {x}f→{y}f") })
    }
}
fn speed(c: &Clip) -> String {
    match c {
        c if c.freeze => "freeze".into(),
        c if c.remap.len() > 1 => format!("ramp of {} points", c.remap.len()),
        c => {
            let s = num(c.speed as f32);
            format!("{s}{}", if c.reverse { " reversed" } else { "" })
        }
    }
}
/// Two states of one clip; where it is and which track it is on is told by the caller.
pub fn clip(a: &Clip, b: &Clip, r: FrameRate) -> Vec<String> {
    let w = &mut vec![];
    frames(w, "source in", r, a.src_in, b.src_in);
    if (a.speed, a.reverse, a.freeze, &a.remap) != (b.speed, b.reverse, b.freeze, &b.remap) {
        let (x, y) = (speed(a), speed(b));
        w.push(if x == y { format!("speed {y} changed") } else { format!("speed {x}→{y}") })
    }
    field(w, "name", &a.name, &b.name);
    flag(w, a.enabled, b.enabled, "enabled", "disabled");
    field(w, "label", &a.label, &b.label);
    field(w, "flags", &a.flags, &b.flags);
    field(w, "note", &a.note, &b.note);
    field(w, "role", &a.role, &b.role);
    field(w, "keys_go", &a.keys_go, &b.keys_go);
    field(w, "kind", &a.kind, &b.kind);
    field(w, "media", &a.media, &b.media);
    field(w, "nested timeline", &a.sequence, &b.sequence);
    field(w, "composition", &a.comp, &b.comp);
    if a.runs != b.runs {
        w.push(format!("{} styled runs of characters", b.runs.len()))
    }
    if pn_model::ALL_STREAMS == b.stream && a.stream != b.stream {
        w.push("all recorded channels as one sound".into())
    } else {
        field(w, "stream", &a.stream, &b.stream);
    }
    field(w, "read as", &a.input.space, &b.input.space);
    field(w, "read as full range", &a.input.full, &b.input.full);
    field(w, "read with alpha", &a.input.alpha, &b.input.alpha);
    burns(w, &a.burn, &b.burn);
    if a.input.over != b.input.over {
        let keys: std::collections::BTreeSet<&String> = a.input.over.keys().chain(b.input.over.keys()).collect();
        for k in keys.into_iter().filter(|k| a.input.over.get(*k) != b.input.over.get(*k)).take(8) {
            let of = |c: &Clip| c.input.over.get(k).map_or("its own".to_string(), |v| format!("\"{v}\""));
            w.push(format!("{k} {}→{}", of(a), of(b)))
        }
    }
    if a.data != b.data {
        w.push(match &b.data {
            None => "filled by hand".into(),
            Some(d) if d.path.is_empty() => "filled from clips".into(),
            Some(d) => format!("filled from row {} of {}", d.row, file_name(&d.path)),
        })
    }
    if a.input.raw != b.input.raw {
        w.push(match b.input.raw {
            Some(_) => "RAW developed in a way of its own".into(),
            None => "RAW developed as its medium is".into(),
        })
    }
    field(w, "angle", &a.angle, &b.angle);
    if a.connected != b.connected {
        w.push(if b.connected.to == 0 { "not connected".to_string() } else { format!("connected to clip:{}", b.connected.to) })
    }
    field(w, "grade on its angle", &a.angle_grade, &b.angle_grade);
    flag(w, a.grade_off, b.grade_off, "own grade set aside", "own grade seen");
    flag(w, a.conform_lock, b.conform_lock, "conform locked", "conform unlocked");
    flag(w, a.by_frame, b.by_frame, "sizes by the frame of its album, as in 0.4", "sizes by the photo");
    if a.way != b.way {
        w.push("what its effects go by was found again".into())
    }
    trimmed(w, &a.trims, &b.trims);
    if a.takes.len() != b.takes.len() {
        w.push(format!("takes {}→{}", a.takes.len().max(1), b.takes.len().max(1)))
    } else if a.takes != b.takes {
        w.push("takes changed".into())
    }
    field(w, "take", &a.take, &b.take);
    field(w, "generator", &a.generator, &b.generator);
    match (a.link, b.link) {
        (x, y) if x == y => {}
        (_, 0) => w.push("unlinked".into()),
        (_, y) => w.push(format!("linked ({y})")),
    }
    match (a.group, b.group) {
        (x, y) if x == y => {}
        (x, 0) => w.push(format!("left group:{x}")),
        (_, y) => w.push(format!("in group:{y}")),
    }
    flag(w, a.preserve_pitch, b.preserve_pitch, "preserve_pitch on", "preserve_pitch off");
    field(w, "quality", &a.retime, &b.retime);
    field(w, "motion range", &a.flow.range, &b.flow.range);
    field(w, "flow quality", &a.flow.quality, &b.flow.quality);
    frames(w, "fade_in", r, a.fade_in, b.fade_in);
    frames(w, "fade_out", r, a.fade_out, b.fade_out);
    // what a cut left of something that goes on in another clip
    for (n, x, y) in [("fade_in", a.fade_in_part, b.fade_in_part), ("fade_out", a.fade_out_part, b.fade_out_part), ("the whole", a.life, b.life)] {
        frames(w, &format!("rest of {n} before it"), r, x.before, y.before);
        frames(w, &format!("rest of {n} behind it"), r, x.after, y.after);
    }
    transition(w, "head", r, &a.head, &b.head);
    transition(w, "tail", r, &a.tail, &b.tail);
    params(w, "", Some(schemas::clip_video()), &a.video, &b.video);
    params(w, "", Some(schemas::clip_audio()), &a.audio, &b.audio);
    field(w, "channels", &a.channel_mode, &b.channel_mode);
    field(w, "channel_order", &channel_text(&a.channel_order), &channel_text(&b.channel_order));
    let g = if b.kind == ClipKind::Generator { schemas::generator(&b.generator) } else { Some(schemas::title()) };
    params(w, "", g, &a.gen_params, &b.gen_params);
    grade(w, a.grade.as_deref(), b.grade.as_deref());
    if a.shared != b.shared {
        let of = |s: &str| if s.is_empty() { "its own".to_string() } else { format!("shared '{s}'") };
        w.push(format!("grade version {}→{}", of(&a.shared), of(&b.shared)))
    }
    if a.versions != b.versions {
        let n = |c: &Clip| c.versions.len().max(1);
        w.push(if n(a) == n(b) { "grade versions changed".into() } else { format!("grade versions {}→{}", n(a), n(b)) })
    }
    match (&a.stabilization, &b.stabilization) {
        (None, None) => {}
        (x, y) if x == y => {}
        (None, Some(s)) => w.push(format!("stabilisation on ({})", plain(&s.model))),
        (Some(_), None) => w.push("stabilisation off".into()),
        (Some(x), Some(y)) => {
            let before = w.len();
            field(w, "stabilisation model", &x.model, &y.model);
            field(w, "stabilisation smooth", &x.smooth, &y.smooth);
            field(w, "stabilisation max_zoom", &x.max_zoom, &y.max_zoom);
            flag(w, x.lock, y.lock, "stabilisation locked", "stabilisation not locked");
            flag(w, x.adaptive, y.adaptive, "stabilisation adaptive", "stabilisation not adaptive");
            if w.len() == before {
                w.push("stabilisation measured anew".into())
            }
        }
    }
    effects(w, &a.fx, &b.fx, schemas::video_fx);
    effects(w, &a.afx, &b.afx, schemas::audio_fx);
    if a.markers != b.markers {
        let m = &mut vec![];
        markers(m, r, &a.markers, &b.markers);
        w.append(m)
    }
    if a.runs != b.runs {
        w.push(match b.runs.len() {
            0 => "no styled characters".into(),
            n => format!("{n} styled runs of characters"),
        })
    }
    if a.words != b.words {
        w.push(if b.words.is_empty() { "no word times" } else { "word times" }.into())
    }
    // follows a trim of the head; alone it moves the keyframes
    if w.is_empty() && a.key_origin != b.key_origin && (a.start, a.dur) == (b.start, b.dur) {
        frames(w, "key times", r, a.key_origin, b.key_origin)
    }
    std::mem::take(w)
}
/// Everything of a track but its clips.
/// The same, with tracks that parameters name by their ids under their labels.
pub fn track_in(x: &Sequence, y: &Sequence, a: &Track, b: &Track) -> Vec<String> {
    let label = |s: &Sequence, n: &str| match pn_model::duck::id(n.trim().trim_matches('"')) {
        Some(t) if s.track(t).is_some() => s.track_label(t),
        Some(t) => format!("track:{t} (gone)"),
        None => n.to_string(),
    };
    track(a, b)
        .into_iter()
        .map(|w| {
            let hit = pn_model::duck::LISTENS.iter().find_map(|(k, _)| Some((*k, w.strip_prefix(k)?.strip_prefix(' ')?.split_once('→')?)));
            hit.map(|(k, (m, n))| format!("{k} {}→{}", label(x, m), label(y, n))).unwrap_or(w)
        })
        .collect()
}
pub fn track(a: &Track, b: &Track) -> Vec<String> {
    let w = &mut vec![];
    field(w, "name", &a.name, &b.name);
    field(w, "kind", &a.kind, &b.kind);
    field(w, "label", &a.label, &b.label);
    flag(w, a.locked, b.locked, "locked", "unlocked");
    flag(w, a.position_lock, b.position_lock, "position_lock on", "position_lock off");
    let (m, u) = if b.kind == TrackKind::Audio { ("muted", "not muted") } else { ("hidden", "shown") };
    flag(w, a.muted, b.muted, m, u);
    flag(w, a.solo, b.solo, "solo", "not solo");
    flag(w, a.sync_lock, b.sync_lock, "sync_lock on", "sync_lock off");
    flag(w, a.target, b.target, "target", "not target");
    flag(w, a.auto_select, b.auto_select, "auto-select on", "auto-select off");
    field(w, "source", &a.source, &b.source);
    field(w, "height", &num(a.height), &num(b.height));
    params(w, "", Some(schemas::track_audio()), &a.audio, &b.audio);
    params(w, "", Some(schemas::title()), &a.style, &b.style);
    field(w, "language", &a.language, &b.language);
    effects(w, &a.fx, &b.fx, schemas::video_fx);
    effects(w, &a.afx, &b.afx, schemas::audio_fx);
    feed(w, "", &a.feed, &b.feed);
    field(w, "folder", &a.folder, &b.folder);
    std::mem::take(w)
}
/// What belongs to the timeline itself.
pub fn timeline(a: &Sequence, b: &Sequence) -> Vec<String> {
    let w = &mut vec![];
    if a.rate != b.rate {
        w.push(format!("rate {}→{}", num(a.rate.fps() as f32), num(b.rate.fps() as f32)))
    }
    let (x, y) = (a.stored(), b.stored());
    if x != y {
        w.push(format!("size {}x{}→{}x{}", x.0, x.1, y.0, y.1))
    }
    let aspect = |s: &Sequence| pn_model::pixels::said(s.pixel_aspect());
    field(w, "pixel_aspect", &aspect(a), &aspect(b));
    field(w, "sample_rate", &a.sample_rate, &b.sample_rate);
    let scaling = |s: &Sequence| schemas::FIT.get(s.scaling as usize).copied().unwrap_or("fit");
    field(w, "scaling", &scaling(a), &scaling(b));
    field(w, "notes", &a.notes, &b.notes);
    // what is not its own is the project's
    let own = |x: Option<f32>| x.map_or(json!("project"), num);
    let space = |s: &Sequence| if s.output.is_empty() { "project".to_string() } else { s.output.clone() };
    field(w, "output", &space(a), &space(b));
    field(w, "peak_nits", &own(a.peak_nits), &own(b.peak_nits));
    field(w, "target", &a.target, &b.target);
    trimmed(w, &a.trims, &b.trims);
    field(w, "loudness_lufs", &own(a.loudness), &own(b.loudness));
    field(w, "true_peak", &own(a.true_peak), &own(b.true_peak));
    frames(w, "start_timecode", b.rate, a.start_tc, b.start_tc);
    flag(w, a.drop_frame, b.drop_frame, "drop_frame on", "drop_frame off");
    field(w, "bin", &a.bin, &b.bin);
    flag(w, a.multicam, b.multicam, "multicam", "not multicam");
    flag(w, a.gapless, b.gapless, "gapless", "tracks");
    field(w, "angle_sound", &a.angle_sound, &b.angle_sound);
    field(w, "sound_angle", &a.sound_angle, &b.sound_angle);
    flag(w, a.off, b.off, "disabled", "enabled");
    flag(w, a.decompose, b.decompose, "placed as its clips", "placed as one clip");
    flag(w, a.album, b.album, "an album", "no album");
    flag(w, a.sphere, b.sphere, "360", "not 360");
    flag(w, a.stereo, b.stereo, "both eyes", "one picture");
    if a.guides != b.guides {
        w.push(format!("guides {}→{}", a.guides.len(), b.guides.len()))
    }
    flag(w, a.markers_stay, b.markers_stay, "markers stay when time ripples", "markers go with ripples");
    let from = |s: &Sequence| s.came.as_ref().map(|c| c.project.clone()).unwrap_or_default();
    field(w, "exported from", &from(a), &from(b));
    let carried = |s: &Sequence| s.dolby.as_ref().map(|c| c.name.clone()).unwrap_or_default();
    match a.dolby != b.dolby && carried(a) == carried(b) {
        true => w.push(format!("other Dolby Vision metadata {}", carried(b))),
        false => field(w, "Dolby Vision metadata", &carried(a), &carried(b)),
    }
    flag(w, a.position_lock, b.position_lock, "position_lock on", "position_lock off");
    for (n, x, y) in [("in", a.mark_in, b.mark_in), ("out", a.mark_out, b.mark_out), ("sound in", a.sound_in, b.sound_in), ("sound out", a.sound_out, b.sound_out)] {
        match (x, y) {
            (x, y) if x == y => {}
            (_, None) => w.push(format!("no {n} mark")),
            (None, Some(y)) => w.push(format!("{n} mark {}f", b.rate.to_frame_round(y))),
            (Some(x), Some(y)) => frames(w, &format!("{n} mark"), b.rate, x, y),
        }
    }
    comments(w, b.rate, &a.comments, &b.comments);
    grade(w, a.grade.as_deref(), b.grade.as_deref());
    flag(w, a.master_muted, b.master_muted, "master muted", "master not muted");
    field(w, "main format", &a.main_format.id(), &b.main_format.id());
    flag(w, a.automation_follows, b.automation_follows, "automation follows edits", "automation stays where it is when clips are edited");
    params(w, "master", Some(schemas::track_audio()), &a.master, &b.master);
    params(w, "output sizing", Some(schemas::output_sizing()), &a.sizing, &b.sizing);
    let before = w.len();
    effects(w, &a.master_fx, &b.master_fx, schemas::audio_fx);
    w[before..].iter_mut().for_each(|x| *x = format!("master {x}"));
    let before = w.len();
    effects(w, &a.fx, &b.fx, schemas::video_fx);
    w[before..].iter_mut().for_each(|x| *x = format!("timeline {x}"));
    mixer(w, a, b);
    for x in a.folders.iter().filter(|x| b.folder(x.id).is_none()) {
        w.push(format!("removed folder:{} {}", x.id, x.name))
    }
    for x in &b.folders {
        match a.folder(x.id) {
            None => w.push(format!("added folder:{} {}", x.id, x.name)),
            Some(o) => {
                field(w, &format!("folder:{} name", x.id), &o.name, &x.name);
                field(w, &format!("folder:{} label", x.id), &o.label, &x.label);
                flag(w, o.closed, x.closed, &format!("folder:{} closed", x.id), &format!("folder:{} open", x.id));
            }
        }
    }
    field(w, "prompter script", &a.script.len(), &b.script.len());
    if a.script != b.script && a.script.len() == b.script.len() {
        w.push("prompter script".into())
    }
    std::mem::take(w)
}
fn comments(w: &mut Vec<String>, r: FrameRate, a: &[Comment], b: &[Comment]) {
    if a == b {
        return;
    }
    let before = w.len();
    for x in a.iter().filter(|x| !b.iter().any(|y| y.uid == x.uid)) {
        w.push(format!("removed comment:{}", x.uid))
    }
    for y in b {
        match a.iter().find(|x| x.uid == y.uid) {
            None => w.push(format!("comment:{} at {}f {}", y.uid, r.to_frame(y.t), plain(&y.text))),
            Some(x) if x != y => {
                let mut v = vec![];
                flag(&mut v, x.resolved, y.resolved, "resolved", "open again");
                if y.replies.len() > x.replies.len() {
                    v.push("answered".into())
                }
                if x.t != y.t {
                    frames(&mut v, "at", r, x.t, y.t)
                }
                w.push(format!("comment:{} {}", y.uid, if v.is_empty() { "changed".into() } else { v.join(", ") }))
            }
            _ => {}
        }
    }
    if w.len() == before {
        w.push("order of comments".into())
    }
}
fn words_of(w: &mut Vec<String>, a: &std::collections::BTreeMap<String, String>, b: &std::collections::BTreeMap<String, String>) {
    for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
        let (x, y) = (a.get(k).map_or("", |s| s), b.get(k).map_or("", |s| s));
        if x != y || a.contains_key(k) != b.contains_key(k) {
            w.push(format!("{k} {}→{}", plain(&x), plain(&y)))
        }
    }
}
/// Where a track or bus goes.
fn feed(w: &mut Vec<String>, who: &str, a: &Feed, b: &Feed) {
    let out = |f: &Feed| if f.sends_only { "nowhere".to_string() } else if f.out == 0 { "main".into() } else { format!("bus:{}", f.out) };
    if out(a) != out(b) {
        w.push(format!("{who}output {}→{}", out(a), out(b)))
    }
    for s in a.sends.iter().filter(|s| !b.sends.iter().any(|x| x.id == s.id)) {
        w.push(format!("{who}removed send to bus:{}", s.bus))
    }
    for s in &b.sends {
        match a.sends.iter().find(|x| x.id == s.id) {
            None => w.push(format!("{who}added send:{} to bus:{}", s.id, s.bus)),
            Some(x) => {
                field(w, &format!("{who}send:{} bus", s.id), &x.bus, &s.bus);
                params(w, &format!("{who}send:{}", s.id), Some(schemas::send()), &x.params, &s.params)
            }
        }
    }
    field(w, &format!("{who}group"), &a.vca, &b.vca);
    let of = |f: &Feed| if f.layer_of == 0 { "none".to_string() } else { format!("track:{}", f.layer_of) };
    if a.layer_of != b.layer_of {
        w.push(format!("{who}layer of {}→{}", of(a), of(b)))
    }
    field(w, &format!("{who}format"), &a.format, &b.format);
    field(w, &format!("{who}automation"), &a.auto, &b.auto);
}
fn mixer(w: &mut Vec<String>, a: &Sequence, b: &Sequence) {
    for x in a.buses.iter().filter(|x| b.bus(x.id).is_none()) {
        w.push(format!("removed bus:{} {}", x.id, x.name))
    }
    let new = Bus::default();
    for x in &b.buses {
        let old = a.bus(x.id).map_or(&new, |o| &**o);
        if a.bus(x.id).is_none() {
            w.push(format!("added bus:{} {}", x.id, x.name))
        } else if Arc::ptr_eq(x, a.bus(x.id).unwrap_or(x)) {
            continue;
        } else {
            field(w, &format!("bus:{} name", x.id), &old.name, &x.name);
        }
        let who = format!("bus:{} ", x.id);
        field(w, &format!("{who}label"), &old.label, &x.label);
        flag(w, old.muted, x.muted, &format!("{who}muted"), &format!("{who}not muted"));
        flag(w, old.solo, x.solo, &format!("{who}solo"), &format!("{who}not solo"));
        params(w, who.trim_end(), Some(schemas::track_audio()), &old.audio, &x.audio);
        let before = w.len();
        effects(w, &old.afx, &x.afx, schemas::audio_fx);
        w[before..].iter_mut().for_each(|x| *x = format!("{who}{x}"));
        feed(w, &who, &old.feed, &x.feed);
    }
    if a.buses.len() == b.buses.len() && a.buses.iter().zip(&b.buses).any(|(x, y)| x.id != y.id) {
        w.push("order of the buses".into())
    }
    for x in a.vcas.iter().filter(|x| b.vca(x.id).is_none()) {
        w.push(format!("removed group:{} {}", x.id, x.name))
    }
    let new = Vca::default();
    for x in &b.vcas {
        let old = a.vca(x.id);
        if old.is_none() {
            w.push(format!("added group:{} {}", x.id, x.name))
        }
        let (who, old) = (format!("group:{} ", x.id), old.unwrap_or(&new));
        if old.id != 0 {
            field(w, &format!("{who}name"), &old.name, &x.name);
        }
        field(w, &format!("{who}label"), &old.label, &x.label);
        flag(w, old.muted, x.muted, &format!("{who}muted"), &format!("{who}not muted"));
        flag(w, old.solo, x.solo, &format!("{who}solo"), &format!("{who}not solo"));
        params(w, who.trim_end(), Some(schemas::vca()), &old.params, &x.params);
        field(w, &format!("{who}group"), &old.vca, &x.vca);
    }
    for x in a.linked.iter().filter(|x| !b.linked.iter().any(|y| y.id == x.id)) {
        w.push(format!("removed link:{} {}", x.id, x.name))
    }
    let new = Linked::default();
    for x in &b.linked {
        let old = a.linked.iter().find(|y| y.id == x.id);
        if old.is_none() {
            w.push(format!("added link:{} {}", x.id, x.name))
        }
        let (who, old) = (format!("link:{} ", x.id), old.unwrap_or(&new));
        if old.id != 0 {
            field(w, &format!("{who}name"), &old.name, &x.name);
        }
        flag(w, old.off, x.off, &format!("{who}off"), &format!("{who}on"));
        if old.members != x.members {
            w.push(format!("{who}members"))
        }
        if old.params != x.params {
            w.push(format!("{who}controls {}", x.params.join(", ")))
        }
        if old.id != 0 && old.still != x.still {
            w.push(format!("{who}one moved by itself"))
        }
    }
}
pub fn marker_words(a: &Sequence, b: &Sequence) -> Vec<String> {
    let w = &mut vec![];
    markers(w, b.rate, &a.markers, &b.markers);
    std::mem::take(w)
}
pub fn media(a: &MediaItem, b: &MediaItem) -> Vec<String> {
    let w = &mut vec![];
    field(w, "name", &a.name, &b.name);
    if a.path != b.path {
        w.push("file".into())
    }
    field(w, "bin", &a.bin, &b.bin);
    field(w, "label", &a.label, &b.label);
    field(w, "flags", &a.flags, &b.flags);
    field(w, "rating", &a.rating, &b.rating);
    field(w, "notes", &a.notes, &b.notes);
    field(w, "keywords", &a.keywords, &b.keywords);
    words_of(w, &a.fields, &b.fields);
    flag(w, a.good, b.good, "good take", "not a good take");
    for g in &b.grades {
        match a.grades.iter().find(|x| x.name == g.name) {
            None => w.push(format!("shared grade version '{}' added", g.name)),
            Some(x) if x != g => w.push(format!("shared grade version '{}' changed", g.name)),
            _ => {}
        }
    }
    a.grades.iter().filter(|g| !b.grades.iter().any(|x| x.name == g.name)).for_each(|g| w.push(format!("shared grade version '{}' removed", g.name)));
    field(w, "default grade version", &a.default_grade, &b.default_grade);
    if a.limit != b.limit {
        match b.limit {
            Some([x, y]) => w.push(format!("subclip {}–{}", x.clock(), y.clock())),
            None => w.push("whole file".into()),
        }
    }
    let r = b.info.video.first().map_or(FrameRate::new(25, 1), |v| v.rate);
    for (n, x, y) in [("in", a.mark_in, b.mark_in), ("out", a.mark_out, b.mark_out), ("sound in", a.sound_in, b.sound_in), ("sound out", a.sound_out, b.sound_out)] {
        match (x, y) {
            (x, y) if x == y => {}
            (_, None) => w.push(format!("no {n} mark")),
            (x, Some(y)) => frames(w, &format!("{n} mark"), r, x.unwrap_or(Time(-1)), y),
        }
    }
    field(w, "color_space", &a.color_space(), &b.color_space());
    field(w, "full_range", &a.range_override, &b.range_override);
    field(w, "exposure", &num(a.exposure), &num(b.exposure));
    pipeline(w, "", &a.pipeline, &b.pipeline);
    field(w, "channels", &a.channel_mode, &b.channel_mode);
    field(w, "channel_order", &channel_text(&a.channel_order), &channel_text(&b.channel_order));
    if a.decode != b.decode {
        for id in crate::tools::decode::ids() {
            if let Some(v) = crate::tools::decode::get(b, id).filter(|v| crate::tools::decode::get(a, id).as_ref() != Some(v)) {
                w.push(format!("{id} {}", v.as_str().map_or_else(|| v.to_string(), str::to_string)))
            }
        }
    }
    if a.synced != b.synced {
        w.push(match b.synced.len() {
            0 => "no external sound".into(),
            n if n != a.synced.len() => format!("external sound ({n})"),
            _ => "external sound changed".into(),
        })
    }
    if a.mattes != b.mattes {
        w.push(match b.mattes.len() {
            0 => "no mattes".into(),
            n if n != a.mattes.len() => format!("mattes ({n})"),
            _ => "mattes changed".into(),
        })
    }
    if a.proxy_path != b.proxy_path {
        w.push(if b.proxy_path.is_empty() { "no proxy" } else { "proxy" }.into())
    }
    if a.order != b.order {
        w.push("order".into())
    }
    if (&a.original, a.original_in) != (&b.original, b.original_in) {
        w.push(if b.original.is_some() { "what it was rendered from".into() } else { "nothing it was rendered from".into() })
    }
    if a.photo != b.photo {
        w.push(if b.photo.is_some() { "in no album: how it was developed is kept".into() } else { "in an album again".into() })
    }
    if a.measured != b.measured {
        w.push(if b.measured.is_empty() { "what was measured of its sound is gone".into() } else { "its sound measured".to_string() })
    }
    if a.seen != b.seen {
        let n = b.seen.iter().map(|s| s.sights.len()).sum::<usize>();
        w.push(if b.seen.is_empty() { "what is seen in its pictures is gone".into() } else { format!("text and things in its pictures ({n})") })
    }
    if a.transcripts != b.transcripts {
        w.push(match (a.transcripts.is_empty(), b.transcripts.is_empty()) {
            (true, _) => format!("transcript added ({} words)", b.transcripts.iter().map(|t| t.words.len()).sum::<usize>()),
            (_, true) => "transcript removed".into(),
            _ => "transcript changed".into(),
        })
    }
    if a.offline != b.offline {
        w.push(if b.offline { "offline" } else { "online" }.into())
    }
    if a.imported() != b.imported() {
        w.push("stream data".into())
    }
    if w.is_empty() {
        w.push("changed".into())
    }
    std::mem::take(w)
}
/// Things of a list known by their ids: added, removed, changed, moved.
fn list<T: PartialEq>(w: &mut Vec<String>, what: &str, a: &[T], b: &[T], id: impl Fn(&T) -> (Id, String), say: impl Fn(&T, &T) -> Vec<String>) {
    if a == b {
        return;
    }
    let before = w.len();
    // by id: looking for each in the whole other list took seconds in a project of some thousand bins
    let ids: std::collections::HashSet<Id> = b.iter().map(|y| id(y).0).collect();
    let mut old: std::collections::HashMap<Id, &T> = Default::default();
    a.iter().for_each(|x| {
        old.entry(id(x).0).or_insert(x);
    });
    for x in a.iter().filter(|x| !ids.contains(&id(x).0)) {
        w.push(format!("removed {what}:{} {}", id(x).0, id(x).1).trim_end().to_string())
    }
    for y in b {
        match old.get(&id(y).0).copied() {
            None => w.push(format!("added {what}:{} {}", id(y).0, id(y).1).trim_end().to_string()),
            Some(x) if x != y => {
                let s = short(say(x, y));
                w.push(format!("{what}:{} {}", id(y).0, if s.is_empty() { "changed" } else { &s }))
            }
            _ => {}
        }
    }
    if w.len() == before {
        w.push(format!("order of {what}"))
    }
}
/// Workflows and variants.
fn story(w: &mut Vec<String>, a: &Story, b: &Story) {
    let keys = |x: &Story, y: &Story| y.recipes.keys().filter(|k| !x.recipes.contains_key(*k)).cloned().collect::<Vec<_>>();
    let (new, gone) = (keys(a, b), keys(b, a));
    w.extend(new.iter().map(|k| format!("recipe {k} added")));
    w.extend(gone.iter().map(|k| format!("recipe {k} removed")));
    w.extend(b.recipes.iter().filter(|(k, v)| a.recipes.get(*k).is_some_and(|o| o != *v)).map(|(k, _)| format!("recipe {k} changed")));
    for (k, v) in &b.variants {
        match a.variants.get(k) {
            None => w.push(format!("timeline:{k} follows timeline:{}", v.master)),
            Some(o) if o != v => w.push(format!("timeline:{k} follows timeline:{} as it is now", v.master)),
            _ => {}
        }
    }
    w.extend(a.variants.keys().filter(|k| !b.variants.contains_key(*k)).map(|k| format!("timeline:{k} follows nothing")));
}
/// What belongs to the project itself and is neither media nor timeline.
pub fn project(a: &Project, b: &Project) -> Vec<String> {
    let w = &mut vec![];
    if a.story != b.story {
        story(w, &a.story, &b.story)
    }
    field(w, "name", &a.name, &b.name);
    if a.default_rate != b.default_rate {
        w.push(format!("rate {}→{}", num(a.default_rate.fps() as f32), num(b.default_rate.fps() as f32)))
    }
    let columns = |p: &Project| p.default_pixels.map_or(p.default_w, |x| x.columns);
    if (columns(a), a.default_h) != (columns(b), b.default_h) {
        w.push(format!("size {}x{}→{}x{}", columns(a), a.default_h, columns(b), b.default_h))
    }
    let aspect = |p: &Project| p.default_pixels.map_or("1:1".to_string(), |x| x.name());
    field(w, "pixel_aspect", &aspect(a), &aspect(b));
    flag(w, a.default_chosen, b.default_chosen, "rate and size are chosen", "rate and size as the first footage");
    field(w, "sample_rate", &a.default_sample_rate, &b.default_sample_rate);
    let scaling = |p: &Project| schemas::FIT.get(p.default_scaling as usize).copied().unwrap_or("fit");
    field(w, "scaling", &scaling(a), &scaling(b));
    if a.lut_dirs != b.lut_dirs {
        w.push(format!("lut_dirs {}→{}", a.lut_dirs.len(), b.lut_dirs.len()))
    }
    field(w, "notes", &a.notes, &b.notes);
    words_of(w, &a.vars, &b.vars);
    if a.media_fields != b.media_fields {
        let names = |p: &Project| p.media_fields.iter().map(|f| format!("{} ({})", f.name, f.kind.id())).collect::<Vec<_>>().join(", ");
        w.push(format!("fields of one's own [{}]→[{}]", names(a), names(b)))
    }
    if a.scores != b.scores {
        let names = |p: &Project| p.scores.iter().map(|s| s.name.clone()).collect::<Vec<_>>().join(", ");
        w.push(format!("notes [{}]→[{}]", names(a), names(b)))
    }
    for f in a.networks.keys().chain(b.networks.keys()).collect::<std::collections::BTreeSet<_>>() {
        let of = |p: &Project| p.networks.get(f).map_or("Pounce's own".to_string(), |n| n.name.clone());
        if a.networks.get(f) != b.networks.get(f) {
            w.push(format!("network for {f} {}→{}", of(a), of(b)))
        }
    }
    if a.consents != b.consents {
        let names = |p: &Project| p.consents.iter().map(|c| format!("{} {}", c.who, if c.agreed { "agreed" } else { "did not agree" })).collect::<Vec<_>>().join(", ");
        w.push(format!("consents of voices [{}]→[{}]", names(a), names(b)))
    }
    if a.writing.fonts != b.writing.fonts {
        w.push(format!("fonts that may be used [{}]→[{}]", a.writing.fonts.join(", "), b.writing.fonts.join(", ")))
    }
    if a.writing.words != b.writing.words {
        let new = b.writing.words.iter().filter(|x| !a.writing.knows(x)).map(|x| format!("+{x}"));
        let gone = a.writing.words.iter().filter(|x| !b.writing.knows(x)).map(|x| format!("-{x}"));
        w.push(format!("words that are right {}", new.chain(gone).take(20).collect::<Vec<_>>().join(" ")))
    }
    burns(w, &a.burn, &b.burn);
    if a.raw != b.raw {
        w.push("how camera RAW is developed".into())
    }
    for (n, x, y) in [
        ("media folder", &a.folders.media, &b.folders.media),
        ("proxies folder", &a.folders.proxies, &b.folders.proxies),
        ("stills folder", &a.folders.stills, &b.folders.stills),
        ("renders folder", &a.folders.renders, &b.folders.renders),
        ("cache folder", &a.folders.cache, &b.folders.cache),
    ] {
        field(w, n, x, y);
    }
    field(w, "shot folders", &a.folders.shots, &b.folders.shots);
    if a.snapshots != b.snapshots {
        let before = w.len();
        for x in a.snapshots.iter().filter(|x| !b.snapshots.iter().any(|y| y.uid == x.uid)) {
            w.push(format!("removed snapshot {}", plain(&x.name)))
        }
        for y in &b.snapshots {
            match a.snapshots.iter().find(|x| x.uid == y.uid) {
                None => w.push(format!("snapshot {}", plain(&y.name))),
                Some(x) => field(w, "snapshot", &x.name, &y.name),
            }
        }
        if w.len() == before {
            w.push("snapshots".into())
        }
    }
    for (x, y, word) in [(&a.handoffs, &b.handoffs, "hand-off"), (&b.handoffs, &a.handoffs, "removed hand-off")] {
        for h in y.iter().filter(|h| !x.contains(h)) {
            w.push(format!("{word} {}", plain(&h.name)))
        }
    }
    // (that one is used, or not any more, is told of what uses it)
    for l in b.luts.iter().filter(|l| a.luts.iter().any(|x| x.path == l.path && x.content != l.content)) {
        w.push(format!("LUT {} as it is now", l.path))
    }
    list(w, "bin", &a.bins, &b.bins, |x| (x.id, x.name.clone()), |x, y| {
        let w = &mut vec![];
        field(w, "name", &x.name, &y.name);
        field(w, "parent", &x.parent, &y.parent);
        field(w, "label", &x.label, &y.label);
        field(w, "query", &x.query, &y.query);
        flag(w, x.off, y.off, "disabled", "enabled");
        field(w, "order", &x.order, &y.order);
        std::mem::take(w)
    });
    list(w, "still", &a.stills, &b.stills, |x| (x.id, x.name.clone()), |x, y| {
        let w = &mut vec![];
        field(w, "name", &x.name, &y.name);
        field(w, "album", &x.album, &y.album);
        params(w, "reference sizing", Some(schemas::reference_sizing()), &x.sizing, &y.sizing);
        grade(w, Some(&x.grade), Some(&y.grade));
        std::mem::take(w)
    });
    list(w, "group", &a.groups, &b.groups, |x| (x.id, x.name.clone()), |x, y| {
        let w = &mut vec![];
        field(w, "name", &x.name, &y.name);
        let names = |g: &GradeGroup| g.versions.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(", ");
        field(w, "versions", &names(x), &names(y));
        field(w, "version", &x.version, &y.version);
        for (side, p, q) in [("before", &x.pre, &y.pre), ("after", &x.post, &y.post)] {
            let before = w.len();
            grade(w, p.as_deref(), q.as_deref());
            w[before..].iter_mut().for_each(|s| *s = format!("{side}: {s}"))
        }
        effects(w, &x.fx, &y.fx, schemas::video_fx);
        std::mem::take(w)
    });
    let range = |p: &Project, j: &RenderJob| {
        let s = if j.sequence == 0 { p.active() } else { p.seq(j.sequence) };
        let at = |t: Option<Time>| match (t, s) {
            (None, _) => "as marked".into(),
            (Some(t), Some(s)) => crate::args::tc(s, t),
            (Some(t), None) => format!("{} s", plain(&t.secs())),
        };
        format!("{} to {}", at(j.mark_in), at(j.mark_out))
    };
    let job = |x: &RenderJob, y: &RenderJob| {
        let w = &mut vec![];
        field(w, "name", &x.name, &y.name);
        field(w, "timeline", &x.sequence, &y.sequence);
        field(w, "preset", &x.preset, &y.preset);
        flag(w, x.held, y.held, "disabled", "enabled");
        params(w, "", Some(schemas::job()), &x.params, &y.params);
        if (x.mark_in, x.mark_out) != (y.mark_in, y.mark_out) {
            w.push(format!("range {}→{}", range(a, x), range(b, y)))
        }
        std::mem::take(w)
    };
    list(w, "job", &a.queue, &b.queue, |x| (x.id, x.name.clone()), job);
    if a.draft != b.draft {
        let s = short(job(&a.draft, &b.draft));
        w.push(format!("next render: {}", if s.is_empty() { "changed" } else { &s }))
    }
    std::mem::take(w)
}

/// What is written over pictures, in words.
fn burns(w: &mut Vec<String>, a: &pn_model::burns::Burn, b: &pn_model::burns::Burn) {
    for n in pn_model::burns::NAMES {
        let of = |x: &pn_model::burns::Burn| x.get(n).map_or(String::new(), |v| plain(v));
        if a.get(n) != b.get(n) {
            w.push(format!("{n} {}→{}", of(a), of(b)))
        }
    }
}
/// How a clip reads its recording, in words.
pub fn reading(r: &pn_model::camera_rules::Reading) -> String {
    let mut v = vec![];
    if !r.space.is_empty() {
        v.push(r.space.clone())
    }
    v.extend(r.full.map(|f| if f { "full range" } else { "video range" }.to_string()));
    v.extend(match r.alpha {
        AlphaMode::Auto => None,
        AlphaMode::Ignore => Some("no alpha".to_string()),
        AlphaMode::Straight => Some("straight alpha".into()),
        AlphaMode::Premultiplied => Some("premultiplied alpha".into()),
    });
    v.extend(r.raw.map(|_| "RAW developed in a way of its own".to_string()));
    v.join(", ")
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    const R: FrameRate = FrameRate::new(25, 1);
    /// Every field of a thing, changed one at a time through its file form, is told.
    fn every_field<T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(full: &T, skip: &[&str], say: impl Fn(&T, &T) -> Vec<String>) -> usize {
        let v = serde_json::to_value(full).unwrap();
        let mut n = 0;
        for k in v.as_object().unwrap().keys().filter(|k| !skip.contains(&k.as_str())) {
            let mut x = v.clone();
            x.as_object_mut().unwrap().remove(k);
            // what cannot be left out keeps its value
            let Ok(other) = serde_json::from_value::<T>(x) else { continue };
            if other == *full {
                continue;
            }
            assert!(!say(&other, full).is_empty(), "{k} is not told when it appears");
            assert!(!say(full, &other).is_empty(), "{k} is not told when it goes");
            n += 1
        }
        n
    }
    fn set(s: &'static ParamSchema, v: &[(&str, f32)]) -> ParamSet {
        let mut p = ParamSet::default();
        v.iter().for_each(|(k, x)| p.set(s, k, [*x; 4], None).unwrap());
        p
    }
    fn full_clip() -> Clip {
        let t = |f| R.from_frame(f);
        let tr = Transition { kind: "wipe".into(), dur: t(4), align: 0.2, off: true, ..Default::default() };
        Clip {
            id: 7, link: 3, kind: ClipKind::Generator, media: 4, sequence: 5, comp: 12, runs: vec![TextRun { to: 3, ..Default::default() }], stream: 1, input: pn_model::camera_rules::Reading { space: "nlog".into(), full: Some(true), alpha: AlphaMode::Ignore, raw: Some(Develop { exposure: 100, ..Default::default() }), over: [("text:Title".to_string(), "Hello".to_string())].into() }, burn: [("burn_top".to_string(), "x".to_string())].into(), connected: Connection { to: 9, at: t(1) }, angle: 2, angle_grade: AngleGrade::Replace, grade_off: true, conform_lock: true, takes: vec![Take::default(), Take { name: "t".into(), ..Default::default() }], take: 1, name: "n".into(), enabled: false, off_with: 12, label: LabelColor::Blue, flags: vec![LabelColor::Pink],
            note: "x".into(), role: "music".into(), data: Some(Arc::new(pn_model::data_of::DataOf { path: "/a.csv".into(), row: "1".into(), ..Default::default() })), keys_go: KeysGo::Stretch, keys_from: Default::default(), start: t(10), dur: t(20), src_in: t(3), speed: 2.0, reverse: true, freeze: true, preserve_pitch: false,
            retime: RetimeMode::Blend, flow: Flow { range: FlowRange::Large, quality: FlowQuality::Best }, remap: vec![RemapPoint { t: t(0), src: t(0), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: t(9), src: t(4), interp: Interp::Linear, ..Default::default() }],
            key_origin: t(2), video: set(schemas::clip_video(), &[("opacity", 50.0)]), fx: vec![Effect::new(9, "glow")],
            grade: Some(Arc::new(Grade::default())), versions: vec![Arc::new(Grade::default())], shared: "Day".into(), by_frame: true, way: 1, trims: vec![std::sync::Arc::new(pn_model::trims::Trim { target: "SDR".into(), ..Default::default() })], group: 6,
            gen_params: set(schemas::title(), &[("tracking", 5.0)]), generator: "noise".into(), stabilization: Some(Box::new(Stabilize::default())),
            audio: set(schemas::clip_audio(), &[("volume", -6.0)]), afx: vec![Effect::new(10, "eq")], channel_mode: 2, channel_order: vec![2, 1], fade_in: t(2), fade_out: t(3),
            fade_in_part: Beyond { before: t(1), after: t(2) }, fade_out_part: Beyond { before: t(3), after: t(4) }, life: Beyond { before: t(5), after: t(6) },
            head: Some(tr.clone()), tail: Some(tr), markers: vec![Marker { id: 11, ..Default::default() }], words: vec![CaptionWord::default()],
            // (what other programs keep there, and what an AI did: nobody edits it)
            others: None, by_ai: Default::default(),
            // (only beside the grades in a file: never held)
            hdrs_beside: None, shares_beside: None,
            // (it goes with covering)
            looked: None,
        }
    }
    #[test]
    fn clips() {
        // where a clip is, and who it is, is told by the diff; what it was disabled with belongs to `enabled`
        let n = every_field(&full_clip(), &["id", "start", "dur", "off_with"], |a, b| clip(a, b, R));
        assert!(n >= 30, "{n}");
        let (a, mut b) = (full_clip(), full_clip());
        b.video = set(schemas::clip_video(), &[("opacity", 80.0)]);
        b.audio = set(schemas::clip_audio(), &[("volume", 0.0)]);
        (b.speed, b.freeze, b.remap) = (4.0, false, vec![]);
        let w = clip(&a, &b, R).join(", ");
        assert_eq!(w, "speed freeze→4 reversed, opacity 50→80 %, volume -6→0 dB");
    }
    #[test]
    fn tracks_and_timelines() {
        let t = Track {
            id: 1, kind: TrackKind::Audio, name: "n".into(), label: LabelColor::Blue, locked: true, position_lock: true, muted: true, solo: true, sync_lock: false, target: false, auto_select: false, source: 2,
            height: 80.0, audio: set(schemas::track_audio(), &[("volume", -3.0)]), afx: vec![Effect::new(2, "eq")], fx: vec![Effect::new(3, "vignette")],
            style: set(schemas::title(), &[("tracking", 5.0)]), language: "en".into(),
            feed: Feed { out: 3, sends: vec![SendTo { id: 5, bus: 3, ..Default::default() }], ..Default::default() }, folder: 9, clips: vec![], others: None,
            // (what an AI did: nobody edits it)
            by_ai: Default::default(),
        };
        assert!(every_field(&t, &["id", "clips"], track) >= 10);
        let q = Sequence {
            id: 1, name: "n".into(), rate: FrameRate::new(60, 1), width: 640, height: 480, sample_rate: 96000, start_tc: Time::SECOND, drop_frame: true, bin: 3,
            multicam: true, angle_sound: AngleSound::Follow, sound_angle: 1, off: true, mark_in: Some(Time::SECOND), mark_out: Some(Time::SECOND * 2), grade: Some(Arc::new(Grade::default())),
            comments: vec![Comment { uid: "c".into(), text: "x".into(), ..Default::default() }],
            master: set(schemas::track_audio(), &[("volume", -3.0)]), master_fx: vec![Effect::new(2, "eq")], fx: vec![Effect::new(3, "vignette")], master_muted: true,
            buses: vec![Arc::new(Bus { id: 7, ..Default::default() })], vcas: vec![Vca { id: 8, ..Default::default() }], linked: vec![Linked { id: 9, ..Default::default() }], folders: vec![Folder { id: 10, ..Default::default() }], script: "s".into(), sound_in: Some(Time::SECOND), sound_out: Some(Time::SECOND * 2),
            came: Some(Arc::new(pn_model::came::Came { project: "a".into(), ..Default::default() })), dolby: Some(Arc::new(pn_model::came::Carried { name: "x".into(), ..Default::default() })),
            position_lock: true, markers_stay: true, gapless: true, guides: vec![pn_model::drawn::Guide::default()],
            notes: "cut two".into(), scaling: 2, output: "pq".into(), peak_nits: Some(600.0), target: "HDR".into(), trims: vec![std::sync::Arc::new(pn_model::trims::Trim { target: "HDR".into(), ..Default::default() })], loudness: Some(-16.0), true_peak: Some(-2.0), ..Default::default()
        };
        let n = every_field(&q, &["id", "name", "video", "audio", "subs", "markers"], timeline);
        assert!(n >= 23, "{n}");
    }
    #[test]
    fn grades() {
        let id = 4;
        let plain = Grade { nodes: vec![Node { id, ..Default::default() }], output: id, ..Default::default() };
        let mut g = plain.clone();
        g.nodes[0].params = set(schemas::node(), &[("exposure", 0.5)]);
        let w = &mut vec![];
        grade(w, Some(&plain), Some(&g));
        assert_eq!(w.join(", "), format!("node {id} exposure 0→0.5 stops"));
        let w = &mut vec![];
        grade(w, None, Some(&g));
        assert_eq!(w.join(", "), format!("grade added, node {id} exposure 0→0.5 stops"));
        // the whole grade off and on
        let (mut off, w) = (g.clone(), &mut vec![]);
        off.switch_off();
        grade(w, Some(&g), Some(&off));
        grade(w, Some(&off), Some(&g));
        assert_eq!(w.join(", "), format!("grade off, node {id} off, grade on, node {id} on"));
        let full = Node {
            id, kind: NodeType::Corrector, label: "l".into(), hides: "person:1".into(), color: LabelColor::Teal, enabled: false, held: true, pos: [5.0, 6.0], inputs: vec![0, 3], key_in: 4,
            params: set(schemas::node(), &[("exposure", 0.5)]), curves: Curves { y: vec![[0.0, 0.1], [1.0, 1.0]], ..Default::default() },
            windows: vec![Window { id: 9, ..Default::default() }], lut: "/a".into(), lut_mix: 0.5, fx: "glow".into(), strokes: vec![KeyStroke { sub: false, colors: vec![[0.5; 3]] }], shared: "s".into(), shared_at: Time::SECOND, locked: true, inside: 7, output: 8, late_blue: true,
            shapes: vec![Curves { y: vec![[0.0, 0.2], [1.0, 1.0]], ..Default::default() }], warp: vec![WarpPoint { from: [0.1, 0.5], to: [0.2, 0.5], ..Default::default() }],
        };
        assert!(every_field(&full, &["id", "pos", "shared_at"], |a, b| { let mut w = vec![]; node(&mut w, a, b); w }) >= 8);
    }
    #[test]
    fn media_and_project() {
        let m = MediaItem {
            id: 1, name: "n".into(), path: "/p".into(), bin: 2, label: LabelColor::Blue, flags: vec![LabelColor::Pink], rating: 3, notes: "x".into(), keywords: vec!["k".into()],
            mark_in: Some(Time::SECOND), mark_out: Some(Time::SECOND * 2), color_space_override: "slog3".into(), range_override: Some(true), exposure: 1.0,
            pipeline: ColorPipeline { look: "a".into(), ..Default::default() }, channel_mode: 2, channel_order: vec![2, 1], synced: vec![SyncedSound::default()], proxy_path: "/q".into(), order: 3.0, transcripts: vec![Arc::new(Transcript::default())], measured: vec![Arc::new(pn_model::heard::Heard::default())], seen: vec![Arc::new(pn_model::seen::Seen::default())],
            fields: [("scene".to_string(), "1".to_string())].into(), good: true, limit: Some([Time::ZERO, Time::SECOND]), original: Some(Arc::new(Clip::default())), photo: Some(Arc::new(Clip::default())), original_in: Some(Time::SECOND), grades: vec![Arc::new(Grade::default())], default_grade: "Day".into(), ..Default::default()
        };
        assert!(every_field(&m, &["id"], media) >= 20);
        let p = Project {
            name: "n".into(), default_rate: FrameRate::new(60, 1), default_w: 640, default_h: 480, default_chosen: true, default_sample_rate: 96000, default_scaling: 1, notes: "x".into(), bins: vec![Bin { id: 1, ..Default::default() }],
            stills: vec![Still { id: 2, name: "s".into(), album: String::new(), grade: Arc::new(Grade::default()), image_path: String::new(), frame: (0, 0), source_clip: 0, time: Time::ZERO, sizing: Default::default() }],
            groups: vec![GradeGroup { id: 3, name: "g".into(), fx: vec![Effect::new(3, "vignette")], ..Default::default() }], queue: vec![RenderJob { id: 4, ..Default::default() }],
            draft: RenderJob { name: "d".into(), ..Default::default() }, lut_dirs: vec!["/l".into()], vars: [("client".to_string(), "x".to_string())].into(),
            burn: [("burn_top".to_string(), "x".to_string())].into(), raw: Develop { exposure: 100, ..Default::default() },
            folders: Folders { media: "Media".into(), ..Default::default() }, snapshots: vec![Snapshot { uid: "u".into(), name: "s".into(), ..Default::default() }],
            handoffs: vec![Handoff { uid: "u".into(), name: "h".into(), at: 1 }], media_fields: vec![pn_model::drawn::FieldDef { name: "unit".into(), ..Default::default() }],
            scores: Arc::new(vec![pn_model::score::Score { id: 9, name: "s".into(), ..Default::default() }]), writing: pn_model::writing::Writing { fonts: vec!["Menlo".into()], words: vec!["Pounce".into()] }, networks: [("detail".to_string(), Network { id: "n".into(), name: "n".into(), sha256: "00".into() })].into(), consents: vec![pn_model::Consent { id: 3, who: "A".into(), agreed: true, when: "2026-12-06".into(), purpose: "x".into(), ..Default::default() }],
            story: Arc::new(Story { recipes: [("r".to_string(), serde_json::json!({}))].into(), ..Default::default() }), ..Default::default()
        };
        // ids and timelines are told elsewhere, the state of the interface is not an edit
        let skip = ["format", "version", "uuid", "next_id", "color", "camera_rules", "media", "sequences", "active_sequence", "ui", "luts"];
        let lut = |content| Project { luts: vec![LutFile { path: "/l.cube".into(), content }], ..Default::default() };
        assert!(project(&lut(1), &lut(2)) == ["LUT /l.cube as it is now"] && project(&lut(1), &lut(1)).is_empty());
        assert!(every_field(&p, &skip, project) >= 16);
    }
    /// The same words as looking for each in the whole other list, at a cost that grows with the lists and not with their product.
    #[test]
    fn lists_are_compared_by_their_ids() {
        fn slow(w: &mut Vec<String>, a: &[(Id, u8)], b: &[(Id, u8)]) {
            for x in a.iter().filter(|x| !b.iter().any(|y| y.0 == x.0)) {
                w.push(format!("removed thing:{} n{}", x.0, x.1))
            }
            for y in b {
                match a.iter().find(|x| x.0 == y.0) {
                    None => w.push(format!("added thing:{} n{}", y.0, y.1)),
                    Some(x) if x != y => w.push(format!("thing:{} {}→{}", y.0, x.1, y.1)),
                    _ => {}
                }
            }
        }
        let asked = std::cell::Cell::new(0usize);
        let fast = |a: &[(Id, u8)], b: &[(Id, u8)]| {
            let mut w = vec![];
            let id = |x: &(Id, u8)| {
                asked.set(asked.get() + 1);
                (x.0, format!("n{}", x.1))
            };
            list(&mut w, "thing", a, b, id, |x, y| vec![format!("{}→{}", x.1, y.1)]);
            w
        };
        let mut seed = 7u64;
        let mut rnd = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..500 {
            // ids that come twice, too
            let mut some = || (0..rnd(8)).map(|_| (rnd(9) + 1, rnd(3) as u8)).collect::<Vec<_>>();
            let (a, b) = (some(), some());
            let mut want = vec![];
            slow(&mut want, &a, &b);
            if want.is_empty() && a != b {
                want.push("order of thing".into())
            }
            assert_eq!(fast(&a, &b), want, "{a:?} {b:?}");
        }
        let n = 5_000usize;
        let a: Vec<(Id, u8)> = (1..=n as u64).map(|i| (i, 0)).collect();
        let mut b = a.clone();
        b[n - 1].1 = 1;
        asked.set(0);
        assert_eq!(fast(&a, &b), [format!("thing:{n} 0→1")]);
        assert!(asked.get() <= 6 * n, "{} ids were asked for in lists of {n}", asked.get());
    }
}
/// What one has for targets, where it changed.
fn trimmed(w: &mut Vec<String>, a: &[std::sync::Arc<pn_model::trims::Trim>], b: &[std::sync::Arc<pn_model::trims::Trim>]) {
    let names: std::collections::BTreeSet<&str> = a.iter().chain(b).map(|t| &*t.target).collect();
    for n in names {
        let (x, y) = (pn_model::trims::of(a, n), pn_model::trims::of(b, n));
        match (x, y) {
            (None, Some(_)) => w.push(format!("trimmed for {n}")),
            (Some(_), None) => w.push(format!("no longer trimmed for {n}")),
            (Some(x), Some(y)) if x != y => w.push(format!("trim for {n} changed")),
            _ => {}
        }
    }
}
