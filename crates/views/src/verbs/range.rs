//! A range of time across tracks (edit-range-tool): `⇧X` held, a drag over the tracks chooses it; the verbs of objects act on what lies in it, as one step.
//! Verbs that need clips of their own cut it out first.
use super::{acts, cut};
use crate::objects::*;
use crate::session::Session;
use pn_base::*;
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{CmdPhase, Selection, Ui, tr};
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("range.none", "Choose a range first: hold ⇧X and drag over the tracks, or mark in and out", "请先选择范围：按住 ⇧X 在轨道上拖动，或标记入点和出点"),
    ("range.hint", "Drag over the tracks: a range of time on them", "在轨道上拖动：选择这些轨道上的时间范围"),
    ("range.focus_hint", "Sound: the upper half of a track chooses a range, the lower half moves clips", "声音：轨道上半部选择范围，下半部移动片段"),
];
/// A stretch of time on some tracks of a timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Range {
    pub seq: Id,
    pub from: Time,
    pub to: Time,
    pub tracks: Vec<Id>,
}
/// Verbs of objects that take a range, and the operation of `edit`.
const VERBS: [(&str, &str); 5] = [("object.copy", "copy"), ("object.cut", "cut"), ("object.remove", "delete"), ("object.removeClose", "ripple_delete"), ("object.enable", "enable")];
/// Verbs of clips: the range is cut out, then they act on its clips.
const CUT_FIRST: [&str; 10] = ["object.duplicate", "object.label", "clip.speed", "clip.reverse", "clip.flipH", "clip.flipV", "clip.compound", "fx.add", "fade.in", "fade.out"];
/// The range that is chosen: of this timeline, with nothing else chosen by hand.
pub fn current(s: &Session) -> Option<(SequenceRef, Range)> {
    let mut r = s.tl.range.clone()?;
    let q = s.seq().filter(|q| q.id == r.seq)?.clone();
    if !s.sub.is_empty() || !(s.sel.is_empty() || s.clip_follows()) {
        return None;
    }
    r.tracks.retain(|t| q.track(*t).is_some_and(|t| !t.locked));
    (!r.tracks.is_empty() && r.to > r.from).then_some((q, r))
}
/// In to out on the target tracks.
fn marked(s: &Session) -> Option<Range> {
    let q = s.seq()?;
    let tracks: Vec<Id> = q.tracks().filter(|t| t.target && !t.locked).map(|t| t.id).collect();
    Some(Range { seq: q.id, from: q.mark_in?, to: q.mark_out?, tracks }).filter(|r| !r.tracks.is_empty())
}
fn args(q: &Sequence, r: &Range, op: &str) -> Value {
    let f = |t: Time| format!("{}f", q.rate.to_frame_round(t));
    json!({"op": op, "from": f(r.from), "to": f(r.to), "tracks": r.tracks.iter().map(|t| format!("track:{}", q.track_label(*t))).collect::<Vec<_>>()})
}
pub fn choose(s: &mut Session, r: Option<Range>) {
    if r.is_some() {
        s.sel.clear();
        s.sub.clear();
        s.held = false;
    }
    s.tl.range = r
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let chosen = current(s);
    let none = tr("range.none").text;
    ui.cmds.enable("range.split", if chosen.is_some() || marked(s).is_some() { Ok(()) } else { Err(none) });
    ui.cmds.enable("range.focus", if s.seq().is_some() { Ok(()) } else { Err(tr("reason.no_timeline").text) });
    ui.cmds.enable("range.pick", if s.seq().is_some() { Ok(()) } else { Err(tr("reason.no_timeline").text) });
    if chosen.is_some() {
        for id in VERBS.iter().map(|v| v.0).chain(CUT_FIRST).chain(["range.remove", "range.removeClose"]) {
            ui.cmds.enable(id, Ok(()));
        }
    }
}
/// The clips of a range, cut out and chosen.
fn cut_out(s: &mut Session, ui: &mut Ui, q: &Sequence, r: &Range, label: String) -> bool {
    let mut a = args(q, r, "split");
    a["label"] = json!(label);
    let Some(o) = s.run(ui, "edit", a) else { return false };
    let v: Vec<Obj> = o.json["clips"].as_array().into_iter().flatten().filter_map(|c| c.as_str()?.strip_prefix("clip:")?.parse().ok().map(Obj::Clip)).collect();
    s.tl.range = None;
    s.sel = Selection::of(v);
    s.hold();
    true
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if id == "range.focus" {
        if acts(phase) || phase == CmdPhase::Begin {
            ui.set_hint(tr("range.focus_hint").text);
        }
        return true;
    }
    if id == "range.pick" {
        if acts(phase) {
            match marked(s) {
                Some(r) => choose(s, Some(r)),
                None => ui.set_hint(tr("range.hint").text),
            }
            ui.repaint();
        } else if phase == CmdPhase::Begin {
            ui.set_hint(tr("range.hint").text);
        }
        return true;
    }
    let takes = id == "range.split" || id.starts_with("range.remove") || VERBS.iter().any(|v| v.0 == id) || CUT_FIRST.contains(&id);
    if !takes || !acts(phase) {
        return false;
    }
    let Some((q, r)) = current(s).or_else(|| marked(s).filter(|_| id == "range.split").and_then(|r| Some((s.seq()?.clone(), r)))) else { return false };
    let label = cut::named(ui, id, &q.name);
    if id == "range.split" {
        cut_out(s, ui, &q, &r, label);
        return true;
    }
    if CUT_FIRST.contains(&id) {
        // the verb goes on with the clips
        return !cut_out(s, ui, &q, &r, cut::named(ui, "range.split", &q.name));
    }
    let op = match id {
        "range.remove" => "lift",
        "range.removeClose" => "extract",
        "object.enable" if inside(&q, &r).iter().any(|c| c.enabled) => "disable",
        _ => VERBS.iter().find(|v| v.0 == id).map_or("", |v| v.1),
    };
    let mut a = args(&q, &r, op);
    if op != "copy" {
        a["label"] = json!(label);
    }
    let close = matches!(op, "ripple_delete" | "extract");
    let name = ui.cmds.label(id);
    let done = if close { cut::rippling(s, ui, &name, &[], |s, ui| s.run(ui, "edit", a).map(|o| o.json)) } else { s.run(ui, "edit", a).map(|o| o.json) };
    if done.is_some() && !matches!(op, "copy" | "enable" | "disable") {
        s.tl.range = None;
    }
    if done.is_some() && close {
        s.playback().seek(r.from, false);
        s.f.t = s.playback().position();
    }
    true
}
fn inside(q: &Sequence, r: &Range) -> Vec<Arc<Clip>> {
    r.tracks.iter().filter_map(|t| q.track(*t)).flat_map(|t| &t.clips).filter(|c| c.start < r.to && c.end() > r.from).cloned().collect()
}
