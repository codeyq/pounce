//! What automatic grading would have done and nothing in the picture proves (G-60): it is said with the amount, and one press sets exactly that: in
//! the message, on the desk, in Why, as a command. Never by itself, and only while the clip is as it was judged.
use crate::objects::Obj;
use crate::session::Session;
use pn_base::*;
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{Toast, Ui, tr, trf};
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("suggest.apply", "Apply {n} stops", "应用 {n} 档"),
    ("suggest.apply_n", "Apply {n} stops · {k} clips", "应用 {n} 档 · {k} 个片段"),
    ("suggest.range", "{a} to {b}", "{a} 至 {b}"),
    ("suggest.why", "{n} stops would look usual, but nothing in the picture proves it", "按常见亮度应调 {n} 档，但画面里没有依据"),
    ("suggest.why_n", "{n} stops would look usual for {k} of {of} clips, but nothing in the pictures proves it", "{of} 个片段中有 {k} 个按常见亮度应调 {n} 档，但画面里没有依据"),
    ("suggest.left", "Exposure left alone: {why}", "曝光未动：{why}"),
    ("suggest.none", "Auto grade has suggested no exposure for it", "自动调色没有给出曝光建议"),
];
/// One clip: what was left and what is suggested, with the edit that sets it.
struct One {
    clip: Id,
    node: Id,
    left: f32,
    want: f32,
    op: Value,
    /// The step of the history in which it was judged, and what its picture was made of.
    step: u64,
    source: u64,
    /// As of the last look: the step is done, and nobody set anything else since.
    stands: bool,
}
#[derive(Default)]
pub struct Suggestions {
    all: Vec<One>,
    seen: Option<(ProjectRef, u64)>,
    /// The step that the last message is about.
    told: u64,
}
/// What the pictures of a clip are made of before its first corrector.
fn source(p: &Project, c: &Clip) -> u64 {
    let m = p.read_by(c);
    let m = m.as_ref().map(|m| (&m.path, &m.pipeline, m.color_space(), m.range_override, m.exposure));
    hash64(&serde_json::to_vec(&(&p.color, &p.camera_rules, c.media, c.grade.as_ref().map(|g| &g.pipeline), &c.generator, &c.gen_params, m)).unwrap_or_default(), 7)
}
fn exposure(c: &Clip, node: Id) -> Option<f32> {
    let n = c.grade.as_ref()?.node(node)?;
    (!n.params.animated("exposure")).then(|| n.params.float(schemas::node(), "exposure", Time::ZERO))
}
fn clip(p: &Project, id: Id) -> Option<&ClipRef> {
    p.active()?.clip(id)
}
/// The result of automatic grading, with the message it is told in. `step`: the history's after it.
pub fn told(s: &mut Session, ui: &mut Ui, t: Toast, v: &Value, step: u64) {
    let old = std::mem::replace(&mut s.suggested.told, step);
    ui.retain_toasts(|x| x != old);
    let p = s.app.engine.doc.snapshot();
    let list: Vec<(Id, &Value)> = v["clips"].as_array().into_iter().flatten().filter_map(|r| Some((r["clip"].as_str()?.strip_prefix("clip:")?.parse().ok()?, r))).collect();
    s.suggested.all.retain(|x| !list.iter().any(|(c, _)| *c == x.clip));
    for op in v["suggestion"]["args"]["ops"].as_array().into_iter().flatten() {
        let Some((id, node)) = op["args"]["target"].as_str().and_then(address) else { continue };
        let (Some((_, r)), Some(c)) = (list.iter().find(|x| x.0 == id), clip(&p, id)) else { continue };
        let num = |k: &str| r[k].as_f64().unwrap_or(0.0) as f32;
        s.suggested.all.push(One { clip: id, node, left: num("exposure"), want: num("suggested_exposure"), op: op.clone(), step, source: source(&p, c), stands: true });
    }
    s.suggested.seen = None;
    let t = match of_step(s) {
        Some(o) => t.step(step).action(o.label, "suggestion.take"),
        None => t,
    };
    s.toast(ui, t);
}
fn address(a: &str) -> Option<(Id, Id)> {
    let (c, n) = a.strip_prefix("node:")?.split_once('/')?;
    Some((c.parse().ok()?, n.parse().ok()?))
}
/// Once per pass: which of them still stand, and the command for those of the target.
pub fn update(s: &mut Session, ui: &mut Ui, lock: Result<(), &str>) {
    if !s.suggested.all.is_empty() {
        look(s, ui);
    }
    let o = of_target(s);
    ui.cmds.set_label("grade.suggested", o.as_ref().map(|o| o.label.as_str()));
    ui.cmds.enable("grade.suggested", lock.and(if o.is_some() { Ok(()) } else { Err(tr("suggest.none").text) }));
}
fn look(s: &mut Session, ui: &mut Ui) {
    let (doc, me) = (&s.app.engine.doc, &mut s.suggested);
    let ((pos, serial), p) = (doc.position(), doc.snapshot());
    if me.seen.as_ref().is_some_and(|(q, x)| *x == serial && Arc::ptr_eq(q, &p)) {
        return;
    }
    let done: Vec<u64> = doc.history().iter().take(pos + 1).map(|i| i.serial).collect();
    for x in &mut me.all {
        let as_left = |c: &Clip| exposure(c, x.node).is_some_and(|e| (e - x.left).abs() < 1e-4);
        x.stands = clip(&p, x.clip).is_some_and(|c| as_left(c) && source(&p, c) == x.source) && done.contains(&x.step);
    }
    me.seen = Some((p, serial));
    // a message with nothing left to take
    let told = me.told;
    if !me.all.iter().any(|x| x.stands && x.step == told) {
        ui.retain_toasts(|x| x != told);
    }
}
/// What can be taken with one press: the name of the press, and why it is offered.
pub struct Offer {
    pub label: String,
    pub why: String,
    ops: Vec<Value>,
    clips: Vec<Id>,
}
/// "+0.8", "+0.7 to +0.8"
fn amounts(v: &[(f32, f32)]) -> String {
    let say = |x: f32| pn_ui::num!("{x:+.1}").replace('-', "\u{2212}");
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |m, x| (m.0.min(x.0), m.1.max(x.0)));
    if say(lo) == say(hi) { say(lo) } else { trf("suggest.range", &[("a", &say(lo)), ("b", &say(hi))]) }
}
/// Why it was not set: (wanted, set) for those of `of` clips.
fn why(v: &[(f32, f32)], of: usize) -> String {
    let n = amounts(v);
    let why = match of {
        1 => trf("suggest.why", &[("n", &n)]),
        _ => trf("suggest.why_n", &[("n", &n), ("k", &v.len().to_string()), ("of", &of.to_string())]),
    };
    // a nudge is said by its number
    if v.iter().all(|x| x.1.abs() < 0.005) { trf("suggest.left", &[("why", &why)]) } else { why }
}
/// The same for the clips of a result; None: there is nothing to suggest.
pub fn why_of(clips: &[Value]) -> Option<String> {
    let num = |r: &Value, k: &str| r.get(k)?.as_f64().map(|x| x as f32);
    let v: Vec<(f32, f32)> = clips.iter().filter_map(|r| Some((num(r, "suggested_exposure")?, num(r, "exposure")?))).collect();
    (!v.is_empty()).then(|| why(&v, clips.len()))
}
fn offer<'a>(list: impl Iterator<Item = &'a One>, of: usize) -> Option<Offer> {
    let list: Vec<&One> = list.filter(|x| x.stands).collect();
    let v: Vec<(f32, f32)> = list.iter().map(|x| (x.want, x.left)).collect();
    let n = (!v.is_empty()).then(|| amounts(&v))?;
    let label = match v.len() {
        1 => trf("suggest.apply", &[("n", &n)]),
        k => trf("suggest.apply_n", &[("n", &n), ("k", &k.to_string())]),
    };
    Some(Offer { label, why: why(&v, of), ops: list.iter().map(|x| x.op.clone()).collect(), clips: list.iter().map(|x| x.clip).collect() })
}
/// For the clips of the target.
pub fn of_target(s: &Session) -> Option<Offer> {
    if s.suggested.all.is_empty() {
        return None;
    }
    let target: Vec<Id> = super::grade::clips(s).iter().map(|c| c.id).collect();
    offer(s.suggested.all.iter().filter(|x| target.contains(&x.clip)), target.len())
}
/// For the clips that the last message is about.
fn of_step(s: &Session) -> Option<Offer> {
    let m = &s.suggested;
    offer(m.all.iter().filter(|x| x.step == m.told), 1)
}
/// For the value at an address.
pub fn of_value(s: &Session, addr: &str) -> Option<Offer> {
    if s.suggested.all.is_empty() {
        return None;
    }
    let (k, n) = addr.strip_suffix(".exposure").and_then(address)?;
    let Obj::Node(k, n) = s.settle(Obj::Node(k, n)) else { return None };
    offer(s.suggested.all.iter().filter(|x| (x.clip, x.node) == (k, n)), 1)
}
/// Sets exactly that, in one step.
pub fn take(s: &mut Session, ui: &mut Ui, o: Offer) {
    let label = match &o.clips[..] {
        [one] => format!("{} · {}", o.label, s.name(&Obj::Clip(*one))),
        _ => o.label,
    };
    s.run(ui, "batch", json!({"ops": o.ops, "label": label}));
}
/// `grade.suggested` for the target, `suggestion.take` for what the last message is about.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) {
    match if id == "grade.suggested" { of_target(s) } else { of_step(s) } {
        Some(o) => take(s, ui, o),
        None => ui.set_hint(tr("suggest.none").text),
    }
}
