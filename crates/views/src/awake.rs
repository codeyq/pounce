//! An edit of something that is switched off switches it on (P8, G-86, G-98): the same step takes both back, one toast says it. The one place
//! is in front of every command of the person (`Session::run`, `Session::drag_out`), as for the bypass; editors know nothing of it.
//!
//! What an edit does with what is off is said once, in `RULE`, for each kind of thing that can be off: it is switched on, or what is in it is
//! not changed and the reason is given, or its switch is none of this. `found` finds what is off on the way from what is edited up to the clip.
//! Commands of agents turn nothing on by themselves: they do not come through here.
use crate::params::{Table, group_name, is_group_switch};
use crate::session::Session;
use pn_commands::Out;
use pn_ui::i18n::{Entry, pick};
use serde_json::{Value, json};

mod grade;
pub mod way;
pub use way::Way;

pub const STRINGS: &[Entry] = &[
    ("awake.seen", "{n} is on now, so that you can see the change", "已打开 {n}，才能看到改动"),
    ("awake.heard", "{n} is on now, so that you can hear the change", "已打开 {n}，才能听到改动"),
    ("awake.later", "{n} is off: the result is seen when it is on", "{n} 已关闭：打开后才能看到结果"),
    ("awake.no_solo", "Nothing is soloed", "没有独奏中的对象"),
    ("awake.solo", "{n} is soloed: this change is not seen", "{n} 正在独奏，看不到这个改动"),
    ("awake.first", "{n} is off: switch it on first", "{n} 已关闭：请先打开"),
];
/// What turns something on, and its name for people.
#[derive(Clone, Debug, PartialEq)]
pub struct Switch {
    pub tool: &'static str,
    pub args: Value,
    pub name: String,
}
/// Everything that can be off.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    /// A parameter disabled with `D`.
    Parameter,
    /// A group with a switch of its own: qualifier, equaliser, compressor, gate, limiter, ducking, a title's shadow, box, line.
    Group,
    /// A band of an equaliser without a type.
    Band,
    /// A keyframe disabled with `D`.
    Keyframe,
    Node,
    Window,
    /// An effect on a picture, on a sound.
    Effect,
    Transition,
    Clip,
    /// A track or an output that is muted, a track of pictures that is hidden.
    Track,
    /// A marker, a bin, a timeline, a job: off, it is left out of lists and of Render all.
    Listed,
}
/// What an edit does with something that is off.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It is switched on in the same step, and one message names it.
    On,
    /// Nothing is changed; one message names it and says what to do.
    Refused,
    /// It is changed as it is.
    AsItIs,
}
use Answer::*;
/// The rule of G-98: for each thing that can be off what an edit of itself does, and one of something in it.
pub const RULE: [(What, Answer, Answer); 11] = [
    (What::Parameter, On, On),
    (What::Group, On, On),
    (What::Band, On, On),
    (What::Keyframe, On, On),
    (What::Node, On, Refused),
    (What::Window, On, Refused),
    (What::Effect, On, Refused),
    (What::Transition, On, Refused),
    // values of the clip, its grade, its effects; not its name, its place and its speed
    (What::Clip, Refused, Refused),
    // muted is not off
    (What::Track, AsItIs, AsItIs),
    (What::Listed, AsItIs, AsItIs),
];
fn answer(what: What, inside: bool) -> Answer {
    RULE.iter().find(|r| r.0 == what).map_or(AsItIs, |r| if inside { r.2 } else { r.1 })
}
/// Something that is off.
pub(crate) struct Off {
    what: What,
    /// What is edited is in it; otherwise it is what is edited.
    inside: bool,
    /// Its name for people.
    name: String,
    /// How it is switched on.
    on: Option<Switch>,
}
impl Off {
    pub(crate) fn itself(what: What, on: Switch) -> Off {
        Off { what, inside: false, name: on.name.clone(), on: Some(on) }
    }
    /// `on` is what the notice of the refusal offers.
    pub(crate) fn around(what: What, name: String, on: Option<Switch>) -> Off {
        Off { what, inside: true, name, on }
    }
}
/// A clip that is off takes everything in it with it.
pub(crate) fn clip(c: Option<&pn_model::ClipRef>) -> Option<Off> {
    c.filter(|c| !c.enabled).map(|c| {
        let on = Switch { tool: "param_set", args: json!({"target": format!("clip:{}", c.id), "values": {"enabled": true}}), name: crate::objects::clip_name(c).to_string() };
        Off::around(What::Clip, crate::objects::clip_name(c).to_string(), Some(on))
    })
}
/// What an edit touches that is off, by the rule: what is switched on with it; Err: why it is refused.
pub fn switches(s: &Session, tool: &str, args: &Value) -> Result<Vec<Switch>, Way> {
    decide(own(s, tool, args).into_iter().chain(crate::audio::switch::off(s, tool, args)).chain(grade::off(s, tool, args)))
}
fn decide(found: impl Iterator<Item = Off>) -> Result<Vec<Switch>, Way> {
    let mut v: Vec<Switch> = vec![];
    let mut refused = None;
    for o in found {
        match answer(o.what, o.inside) {
            Refused => refused = refused.or(Some(Way { why: above(&o.name), on: o.on })),
            On => v.extend(o.on.filter(|x| !v.iter().any(|y| (y.tool, &y.args) == (x.tool, &x.args)))),
            AsItIs => {}
        }
    }
    refused.map_or(Ok(v), Err)
}
/// What an edit changes while others are soloed instead of it, and what is said about that.
pub fn soloed(s: &Session, tool: &str, args: &Value) -> Option<(crate::objects::Obj, String)> {
    grade::soloed(s, tool, args).map(|(o, by)| (o, pn_ui::i18n::trf("awake.solo", &[("n", &by)])))
}
/// A value that a command changes: the address of the object, the parameter, what it becomes, when.
pub struct Edit<'a> {
    pub target: &'a str,
    pub param: &'a str,
    pub value: &'a Value,
    when: Option<&'a Value>,
}
impl Edit<'_> {
    /// The time on the timeline where a keyframe is edited.
    fn at(&self, playhead: pn_base::Time) -> Option<pn_base::Time> {
        match self.when? {
            Value::String(s) if s == "playhead" => Some(playhead),
            Value::String(s) => s.parse::<f64>().ok().map(pn_base::Time::from_secs),
            v => v.as_f64().map(pn_base::Time::from_secs),
        }
    }
}
/// Changes of values in a command, inside batches too. Not among them: resets, switching on and off, removing.
pub fn edits<'a>(tool: &str, args: &'a Value) -> Vec<Edit<'a>> {
    fn list<'a>(args: &'a Value, one: &str, many: &str) -> Vec<&'a str> {
        args[one].as_str().into_iter().chain(args[many].as_array().into_iter().flatten().filter_map(Value::as_str)).collect()
    }
    match tool {
        "batch" => args["ops"].as_array().into_iter().flatten().flat_map(|o| edits(o["tool"].as_str().unwrap_or(""), &o["args"])).collect(),
        "param_set" | "grade_node" => {
            let t = match (tool, args["op"].as_str()) {
                ("param_set", _) => list(args, "target", "targets"),
                (_, Some("set")) => list(args, "node", "nodes"),
                (_, Some("window_set")) => list(args, "window", "windows"),
                _ => vec![],
            };
            let vals: Vec<(&String, &Value)> = args["values"].as_object().into_iter().flatten().filter(|(_, v)| !v.is_null() && v.get("enabled").is_none()).collect();
            let when = Some(&args["at"]).filter(|v| !v.is_null());
            t.iter().flat_map(|t| vals.iter().map(move |(k, v)| Edit { target: t, param: k, value: v, when })).collect()
        }
        // the eyedropper of the qualifier sets its switch and its ranges
        "grade" if args["op"] == "pick" => {
            let when = Some(&args["at"]).filter(|v| !v.is_null());
            let sets = ["qual_on", "qual_hue", "qual_sat", "qual_lum", "qual_r", "qual_g", "qual_b"];
            list(args, "node", "targets").into_iter().flat_map(|t| sets.into_iter().map(move |k| Edit { target: t, param: k, value: &args["op"], when })).collect()
        }
        "keyframe" => {
            let one = |a: &'a Value| Some(Edit { target: a["target"].as_str()?, param: a["param"].as_str()?, value: &a["v"], when: Some(&a["at"]) });
            match args["op"].as_str().unwrap_or("") {
                "add" | "ease" | "loop" => one(args).into_iter().collect(),
                // (a place alone switches nothing on)
                "move" => one(args).map(|e| Edit { when: None, ..e }).into_iter().collect(),
                "edit" => args["edits"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|e| e["remove"] != true && e["enabled"].is_null() && e["copy"] != true)
                    .filter_map(|e| one(e).map(|x| Edit { when: x.when.filter(|_| ["v", "interp", "ease"].iter().any(|k| !e[*k].is_null())), ..x }))
                    .collect(),
                _ => vec![],
            }
        }
        _ => vec![],
    }
}
/// "Equaliser · A1"
pub fn called(s: &Session, what: &str, o: &crate::objects::Obj) -> String {
    format!("{what} · {}", s.name(o))
}
/// Own properties of objects that stand where they are changed, whatever is off: names and marks, what is when, what shows itself on the timeline.
pub const SEEN: &[&str] = &["name", "label", "note", "enabled", "speed", "reverse", "freeze", "angle", "duration", "align"];
/// Values of clips and transitions that are off, groups with a switch, parameters and keyframes that were disabled.
fn own(s: &Session, tool: &str, args: &Value) -> Vec<Off> {
    use crate::objects::Obj;
    let edits = edits(tool, args);
    let mut out: Vec<Off> = vec![];
    for e in &edits {
        let Some((o, t, id)) = s.param_at(&format!("{}.{}", e.target, e.param)) else { continue };
        if t == Table::Own && SEEN.contains(&id.as_str()) {
            continue;
        }
        match &o {
            Obj::Clip(i) => out.extend(clip(s.clip_ref(*i)).map(|x| Off { inside: false, ..x })),
            Obj::Transition(c, edge) => {
                let c = s.clip_ref(*c);
                out.extend(clip(c));
                if c.and_then(|c| if *edge == crate::Edge::Head { c.head.as_ref() } else { c.tail.as_ref() }).is_some_and(|x| x.off) {
                    let x = Switch { tool: "param_set", args: json!({"target": e.target, "values": {"enabled": true}}), name: s.name(&o) };
                    out.push(Off::itself(What::Transition, x));
                }
            }
            _ => {}
        }
        // settings of renders and of the application have no effect that a switch takes away
        if t == Table::Own || matches!(o, Obj::Job(_) | Obj::App | Obj::Project) {
            continue;
        }
        let Some(r) = s.table_ref(&o, t) else { continue };
        let Some(d) = r.schema.def(&id) else { continue };
        if crate::audio::switch::takes_out(e) {
            continue;
        }
        let name = called(s, crate::params::param_name(d), &o);
        let on = |param: &str, value: Value, name: String| Switch { tool: "param_set", args: json!({"target": e.target, "values": {param: value}, "at": "playhead"}), name };
        if r.set.is_off(d.id) {
            out.push(Off::itself(What::Parameter, on(d.id, json!({"enabled": true}), name.clone())));
        }
        if let Some(at) = e.at(s.f.t) {
            let (local, near) = (s.clip_of(&o).map_or(at, |c| c.local_time(at)), pn_base::Time(s.rate().frame_dur().0 / 2));
            if r.set.keys(d.id).is_some_and(|k| k.iter().any(|k| k.off && (k.t - local).abs() <= near)) {
                let key = json!({"target": e.target, "param": d.id, "at": at.secs(), "enabled": true});
                let name = format!("{} · {name}", crate::objects::Kind::Key.name());
                out.push(Off::itself(What::Keyframe, Switch { tool: "keyframe", args: json!({"op": "edit", "edits": [key]}), name }));
            }
        }
        if is_group_switch(d) || d.group.is_empty() {
            continue;
        }
        // (the camera and the light of letters in space are there when those are)
        let group = if d.group.starts_with("d3_") { "d3" } else { d.group };
        if let Some(sw) = r.schema.defs.iter().find(|x| x.group == group && is_group_switch(x)) {
            // (unless the same step says what becomes of it)
            let said = edits.iter().any(|y| y.target == e.target && y.param == sw.id);
            if r.set.float(r.schema, sw.id, r.t) < 0.5 && !said {
                out.push(Off::itself(What::Group, on(sw.id, json!(true), called(s, group_name(d.group), &o))));
            }
        }
    }
    out
}
/// The command with the switches in front of it, as one.
pub fn with<'a>(on: &[Switch], tool: &'a str, mut args: Value) -> (&'a str, Value) {
    if on.is_empty() {
        return (tool, args);
    }
    let mut ops: Vec<Value> = on.iter().map(|x| json!({"tool": x.tool, "args": x.args})).collect();
    let label = args.as_object_mut().and_then(|a| a.remove("label")).unwrap_or_else(|| json!(on[0].name));
    if tool == "batch" {
        ops.extend(args["ops"].as_array_mut().map(std::mem::take).into_iter().flatten());
    } else {
        ops.push(json!({"tool": tool, "args": args}));
    }
    ("batch", json!({"ops": ops, "label": label}))
}
/// The result of the edit itself.
pub fn result(on: &[Switch], tool: &str, mut o: Out) -> Out {
    if on.is_empty() {
        return o;
    }
    if let Some(v) = o.json["results"].as_array_mut() {
        if tool == "batch" {
            v.drain(..on.len().min(v.len()));
        } else if let Some(x) = v.pop() {
            o.json = x;
        }
    }
    o
}
/// Tracking and outlines take their time and switch nothing on: that what they work on is off is said before they start. False: it is in
/// something that is off, and the reason is said instead.
pub fn may_start(s: &mut Session, ui: &mut pn_ui::prelude::Ui, addr: &str) -> bool {
    use pn_ui::prelude::{Toast, ToastKind};
    match decide(grade::state(s, addr).into_iter()).map(|v| v.into_iter().next()) {
        Ok(None) => true,
        Ok(Some(x)) => {
            s.toast(ui, Toast::new(ToastKind::Info, pn_ui::i18n::trf("awake.later", &[("n", &x.name)])));
            true
        }
        Err(w) => {
            s.in_way(ui, w);
            false
        }
    }
}
/// What was switched on, in words, and why.
pub fn said(s: &Session, on: &[Switch]) -> String {
    let mut v: Vec<&str> = vec![];
    for x in on {
        if !v.contains(&x.name.as_str()) {
            v.push(&x.name);
        }
    }
    let key = if on.first().is_some_and(|x| heard(s, x)) { "awake.heard" } else { "awake.seen" };
    pn_ui::i18n::trf(key, &[("n", &v.join(pick(", ", "、")))])
}
fn heard(s: &Session, x: &Switch) -> bool {
    use crate::objects::{Obj, find_fx};
    let audio = |i: pn_base::Id| s.seq().and_then(|q| q.track(i)).is_some_and(|t| t.kind == pn_model::TrackKind::Audio);
    match x.args["target"].as_str().or(x.args["fx"].as_str()).and_then(|a| s.object_at(a)) {
        Some(Obj::Bus(_)) => true,
        Some(Obj::Track(i)) => audio(i),
        Some(Obj::Clip(i)) => s.track_of(i).is_some_and(|f| audio(f.0.id)),
        Some(Obj::Fx(_, f)) => s.seq().and_then(|q| find_fx(q, f)).is_some_and(|e| pn_model::schemas::audio_fx(&e.kind).is_some()),
        _ => false,
    }
}
/// "A1 is off: switch it on first"
pub fn above(name: &str) -> String {
    pn_ui::i18n::trf("awake.first", &[("n", name)])
}
