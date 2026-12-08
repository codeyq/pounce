//! Doing it oneself: a step waits until the copy is what the agent left. What counts is the state, however it came about.
use super::changes::{self, Change, What};
use super::lesson::{self, Act, Move};
use super::{Phase, Replay};
use crate::objects::Obj;
use crate::session::Session;
use pn_base::Time;
use pn_model::Project;
use pn_ui::i18n::{tr, trf};
use pn_ui::prelude::*;

#[derive(Default)]
pub struct Says {
    /// What differs, in a friendly word.
    pub text: Option<String>,
    /// The state that was looked at.
    rev: u64,
    pub right: bool,
    /// What a key of the card is for was chosen when it was said.
    meant: bool,
}
/// How what somebody did compares with what is asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Right,
    /// Nothing was done to it yet, or a part of it is right.
    NotYet,
    /// The value is another one.
    Value(Change),
    /// Something else was changed.
    Other(Change),
    /// Nearly.
    Almost,
}
/// It is as good as the same: a hand does not hit a number to the last digit, and a place in the picture less than that (`c`: a shape that is dragged there).
fn close(c: &Change, before: Option<[f32; 4]>, now: Option<[f32; 4]>, want: Option<[f32; 4]>) -> bool {
    let (Some(n), Some(w)) = (now, want) else { return now == want };
    let b = before.unwrap_or(w);
    let new = before.is_none();
    let shape = matches!((&c.obj, &c.what), (Obj::Window(..), What::Value(id)) if id == "center" || id == "size");
    // (the edges of a photo, in pixels)
    if matches!((&c.obj, &c.what), (Obj::Clip(_), What::Value(id)) if id == "crop") {
        let all = (0..4).map(|i| (w[i] - b[i]).abs()).fold(0f32, f32::max);
        return (0..4).all(|i| (n[i] - w[i]).abs() <= (all * 0.12).max(1.0));
    }
    let far = |i: usize| (w[i] - b[i]).abs();
    (0..4).all(|i| (n[i] - w[i]).abs() <= (far(i) * 0.08).max(w[i].abs() * 0.01).max(1e-4).max(if shape && new { 0.04 } else if shape { (far(i) * 0.25).min(0.025) } else { 0.0 }))
}
/// A clip is as good as where it is wanted: a hand does not hit a frame to the last one.
fn near_place(before: &Project, now: &Project, want: &Project, o: &Obj) -> bool {
    let Obj::Clip(i) = o else { return false };
    let of = |p: &Project| p.active().and_then(|q| q.clip(*i)).map(|c| [c.start.secs(), c.end().secs(), c.src_in.secs()]);
    let (b, Some(n), Some(w)) = (of(before), of(now), of(want)) else { return false };
    // (the track is hit, or it is another one; one that is new has another number than the agent's)
    let row = |p: &Project| p.active().and_then(|q| q.find(*i).and_then(|f| Some((f.0.kind, q.list(f.0.kind).iter().position(|t| t.id == f.0.id)?))));
    if row(now) != row(want) {
        return false;
    }
    // (a piece that was cut off by it was nowhere before)
    (0..3).all(|k| (n[k] - w[k]).abs() <= b.map_or(0.0, |b| (w[k] - b[k]).abs() * 0.12).max(0.09))
}
/// A curve that goes nearly where it should: nobody hits its points.
fn near_curve(now: &Project, want: &Project, c: &Change) -> bool {
    let (Obj::Node(owner, n), What::Value(id)) = (&c.obj, &c.what) else { return false };
    let key = id.trim_start_matches("curves.");
    let (tone, round) = (matches!(key, "y" | "r" | "g" | "b"), key.starts_with("hue"));
    let of = |p: &Project| -> Option<Vec<[f32; 2]>> {
        let v = serde_json::to_value(&lesson::grade_of(p, *owner)?.nodes.iter().find(|x| x.id == *n)?.curves).ok()?;
        Some(v[key].as_array().into_iter().flatten().filter_map(|p| Some([p[0].as_f64()? as f32, p[1].as_f64()? as f32])).collect())
    };
    let (Some(a), Some(b)) = (of(now), of(want)) else { return false };
    // (that of a photo is drawn over what is seen of its brightness: what is brighter than white is white)
    let shown = want.active().filter(|q| q.album).and_then(|q| pn_commands::tools::photo_shown(&std::sync::Arc::new(want.clone()), q, q.clip(*owner)?));
    let see = |v: f32| shown.as_ref().map_or(v, |s| s.tone(v).clamp(0.0, 1.0));
    (0..=40).map(|k| k as f32 / 40.0).all(|x| {
        let at = |v: &[[f32; 2]]| pn_color::curve::eval_curve(v, x, round, if tone { x } else { 0.5 });
        (see(at(&a)) - see(at(&b))).abs() <= 0.03
    })
}
/// Only what is marked differs, and by very little.
fn near_marks(now: &Project, want: &Project, o: &Obj) -> bool {
    let close = |a: Option<Time>, b: Option<Time>| match (a, b) {
        (Some(a), Some(b)) => (a - b).secs().abs() <= 0.15,
        (a, b) => a == b,
    };
    match o {
        Obj::Media(i) => now.media.get(i).zip(want.media.get(i)).is_some_and(|(a, b)| close(a.mark_in, b.mark_in) && close(a.mark_out, b.mark_out) && pn_model::MediaItem { mark_in: b.mark_in, mark_out: b.mark_out, ..(**a).clone() } == **b),
        Obj::Timeline(i) => now.seq(*i).zip(want.seq(*i)).is_some_and(|(a, b)| close(a.mark_in, b.mark_in) && close(a.mark_out, b.mark_out) && a.name == b.name && a.rate == b.rate),
        _ => false,
    }
}
pub fn judge(before: &Project, want: &Project, now: &Project, t: Time) -> Verdict {
    let asked = changes::between(before, want);
    let values = |c: &Change| (changes::value(before, c, t), changes::value(now, c, t), changes::value(want, c, t));
    let left: Vec<Change> = changes::between(now, want)
        .into_iter()
        .filter(|c| match c.what {
            What::Value(ref id) if id.starts_with("curves.") => !near_curve(now, want, c),
            What::Value(_) => {
                let (b, n, w) = values(c);
                n.is_none() || !close(c, b, n, w)
            }
            What::Moved => !near_place(before, now, want, &c.obj),
            What::Other => !near_marks(now, want, &c.obj),
            _ => true,
        })
        .collect();
    if left.is_empty() {
        return Verdict::Right;
    }
    // what is not asked for at all
    let about = |c: &Change| asked.iter().any(|a| a.obj == c.obj && (a.table, &a.what) == (c.table, &c.what));
    let near = |c: &Change| asked.iter().any(|a| a.obj == c.obj);
    if let Some(c) = left.iter().find(|c| !near(c)) {
        return Verdict::Other(c.clone());
    }
    if let Some(c) = left.iter().find(|c| matches!(c.what, What::Value(_)) && about(c)) {
        let (b, n, _) = values(c);
        return if b == n { Verdict::NotYet } else { Verdict::Value(c.clone()) };
    }
    if left.iter().all(about) { Verdict::NotYet } else { Verdict::Almost }
}
/// What is chosen is what a key of this card is for. None: it is for nothing that is chosen.
pub(super) fn as_meant(s: &Session, m: &Move) -> Option<bool> {
    let Act::Press(Some(_)) = m.act else { return None };
    if m.leads || m.scene.select.is_empty() && m.scene.range.is_none() {
        return None;
    }
    if let Some(r) = &m.scene.range {
        return Some(s.tl.range.as_ref().is_some_and(|x| (x.from, x.to, &x.tracks) == (r.from, r.to, &r.tracks)));
    }
    let now = s.subjects();
    let (parts, own): (Vec<&Obj>, Vec<&Obj>) = m.scene.select.iter().partition(|o| o.kind().is_part());
    if let Some(p) = parts.last() {
        return Some(matches!(&now[..], [o] if o == *p));
    }
    // (what is linked goes along)
    let link = |o: &Obj| if let Obj::Clip(i) = o { s.seq().and_then(|q| q.clip(*i)).map(|c| c.link).filter(|l| *l != 0) } else { None };
    Some(own.iter().all(|o| now.contains(o)) && now.iter().all(|o| own.contains(&o) || link(o).is_some_and(|l| own.iter().any(|x| link(x) == Some(l)))))
}
/// Something else is chosen than what the key of the card is for: the card that has it chosen comes again. Where there is none it is chosen.
fn astray(r: &mut Replay) {
    let Some(m) = r.now().cloned() else { return };
    let chooses = |j: &usize| r.moves[*j].step == m.step && r.moves[*j].leads && matches!(r.moves[*j].act, Act::Choose(_) | Act::Also(_) | Act::Range(_) | Act::Press(Some("selection.forward" | "selection.none")));
    match (0..r.m).rev().find(chooses) {
        Some(last) => {
            let first = (0..=last).rev().take_while(chooses).last().unwrap_or(last);
            r.turn(first)
        }
        None => {
            if let Some(i) = r.inner.as_mut() {
                crate::host::select(&mut i.s, m.scene.select.clone());
                super::stands(&mut i.s, &m.scene)
            }
        }
    }
}
pub(super) fn begin(r: &mut Replay) {
    let rev = r.copy().map_or(0, |a| a.engine.doc.revision());
    let meant = r.now().zip(r.inner.as_ref()).and_then(|(m, i)| as_meant(&i.s, m)) == Some(true);
    r.says = Says { rev, meant, ..Default::default() };
    r.hold = None;
}
/// Once per frame while it waits.
pub(super) fn look(r: &mut Replay, ui: &mut Ui) {
    // the control may have moved: a panel was scrolled, a page turned
    r.seek(ui);
    if led(r, ui) && !ui.input.any_down() {
        // (a hand does not hit a frame: what comes next happens at the very one)
        if let (Some(m), Some(i)) = (r.now().cloned(), r.inner.as_mut()) {
            match &m.act {
                Act::Playhead(t) => i.s.place_playhead(*t, false),
                Act::Source(t) => i.s.app.engine.source.seek(*t, false),
                Act::Range(x) => i.s.tl.range = Some(x.clone()),
                _ => {}
            }
        }
        r.to(Phase::Rest);
        return;
    }
    // what leads somewhere leads to what is done next
    let of = |r: &Replay| (r.m..r.moves.len()).take_while(|j| r.moves[*j].step == r.at).filter(|j| !r.moves[*j].leads).collect::<Vec<_>>();
    let ahead = of(r);
    let Some((before, want)) = ahead.first().and_then(|j| r.moves[*j].goal()) else { return };
    let Some(i) = r.inner.as_ref() else { return };
    let doc = &i.s.app.engine.doc;
    let rev = doc.revision();
    // (nobody is told a key that would be for something else)
    if rev == r.says.rev && r.says.meant && !i.s.dragging() && !ui.editing_text() && !ui.input.any_down() && !ui.any_popup() && r.now().is_some_and(|m| as_meant(&i.s, m) == Some(false)) {
        astray(r);
        return ui.relayout();
    }
    // (in the middle of a drag or a word nobody is told anything)
    if rev == r.says.rev || i.s.dragging() || ui.editing_text() || ui.input.any_down() {
        return;
    }
    r.says.rev = rev;
    let (now, t) = (doc.snapshot(), i.s.f.t);
    let q = now.active().cloned();
    // (whoever does more at once has done it all the same)
    let far = ahead.iter().rev().find(|j| r.moves[**j].goal().is_some_and(|s| judge(&before, &s.1, &now, t) == Verdict::Right || lesson::alike(&now, &s.1) && !lesson::alike(&before, &s.1))).copied();
    let verdict = if far.is_some() { Verdict::Right } else { judge(&before, &want, &now, t) };
    r.says.text = match &verdict {
        Verdict::Right | Verdict::NotYet => None,
        Verdict::Almost => Some(tr("replay.almost").text.into()),
        Verdict::Other(c) => Some(trf("replay.other", &[("what", &c.obj.name(&now, q.as_deref()))])),
        Verdict::Value(c) => {
            let addr = c.addr(q.as_deref());
            let name = crate::params::title_of(&addr, q.as_deref());
            match (&c.what, i.s.param(&addr)) {
                (What::Value(id), Some((p, n))) => {
                    let f = p.factor(n);
                    let shown = |s: &Project| changes::value(s, c, t).map(|v| v.map(|x| f.show(x)));
                    let l = match (p.desc_of(id), shown(&now), shown(&want)) {
                        (Some(d), Some(a), Some(b)) => super::differing(&d, a, b),
                        _ => vec![],
                    };
                    let say = |f: &dyn Fn(&(String, String, String)) -> String| l.iter().map(|x| format!("{} {}", x.0, f(x)).trim_start().to_string()).collect::<Vec<_>>().join(super::list_mark());
                    Some(if l.is_empty() { tr("replay.almost").text.into() } else { trf("replay.is_not", &[("what", &name), ("now", &say(&|x| x.1.clone())), ("want", &say(&|x| x.2.clone()))]) })
                }
                _ => Some(tr("replay.almost").text.into()),
            }
        }
    };
    if let Some(j) = far {
        r.m = j;
        r.says.right = true;
        r.finish(ui);
    }
    ui.repaint();
}
/// What Pounce finds in the picture (a person, the sky, a track) is not looked for on a copy: whoever presses what is asked for has done it, and what the agent got is there.
pub(super) fn pressed(r: &mut Replay, ui: &mut Ui) {
    let Some(m) = r.now().filter(|m| r.follow && r.phase == Phase::Wait && m.rough && !m.leads) else { return };
    let done = match &m.act {
        Act::Press(Some(id)) | Act::Item(id) if ui.peek_command().is_some_and(|c| c.0 == *id) => {
            ui.any_command();
            true
        }
        Act::Spot(_) if ui.input.pressed.is_some() && r.aim.is_some_and(|a| a.inset(-12.0).contains(ui.input.mouse)) => {
            ui.input.pressed = None;
            true
        }
        _ => false,
    };
    if done {
        r.says = Says { right: true, ..Default::default() };
        r.finish(ui)
    }
}
/// What only leads somewhere is done when one is there.
fn led(r: &Replay, ui: &mut Ui) -> bool {
    let (Some(m), Some(i)) = (r.now(), r.inner.as_ref()) else { return false };
    match &m.act {
        Act::Page(p) => i.s.page == *p,
        Act::Choose(o @ Obj::Clip(c)) => i.s.sel.iter().any(|x| x == o) || i.s.page != crate::session::Page::Edit && i.s.target_clip().is_some_and(|x| x.id == *c),
        Act::Choose(Obj::Node(c, n)) => i.s.target_node() == Some((*c, *n)),
        Act::Choose(o @ Obj::Window(..)) => i.s.sub.contains(o) || i.s.sel.contains(o),
        Act::Tab(_) | Act::PhotoTab(_) => m.to.first().and_then(|t| super::plan::find(ui.tree(), t, m.scene.panel)).is_some_and(|n| n.flags.has(Flags::SELECTED)),
        Act::Browse(_) => m.to.first().and_then(|t| super::plan::find(ui.tree(), t, m.scene.panel)).is_some_and(|n| n.flags.has(Flags::SELECTED)),
        Act::Choose(o @ (Obj::Media(_) | Obj::Track(_) | Obj::Transition(..))) => i.s.sel.iter().any(|x| x == o),
        Act::Choose(Obj::Fx(_, f)) => i.s.sel.iter().chain(i.s.sub.iter()).any(|x| matches!(x, Obj::Fx(_, y) if y == f)),
        Act::Also(v) => v.iter().all(|o| i.s.sel.iter().any(|x| x == o)),
        Act::Source(t) => (i.s.app.engine.source.position() - *t).secs().abs() < 0.15,
        Act::Range(r) => i.s.tl.range.as_ref().is_some_and(|x| (x.from - r.from).secs().abs() < 0.15 && (x.to - r.to).secs().abs() < 0.15 && x.tracks == r.tracks),
        Act::Open(_) => ui.any_popup(),
        Act::Playhead(t) => (i.s.f.t - *t).secs().abs() < 0.15,
        Act::Press(Some("selection.none")) if m.leads => i.s.sel.is_empty(),
        // (all that comes next is done to)
        Act::Press(Some("selection.forward")) if m.leads => r.moves.get(r.m + 1).is_some_and(|x| x.scene.select.iter().all(|o| i.s.sel.contains(o))),
        Act::Press(Some("object.copy")) if m.leads => i.s.app.clipboard_kind().is_some(),
        Act::Press(Some("timeline.settings")) if m.leads => i.s.sel.iter().any(|o| matches!(o, Obj::Timeline(_))),
        // (a tool that is in hand)
        Act::Item(_) if m.leads && m.scene.page == crate::session::Page::Photo => crate::photo_brush::armed(ui).is_some(),
        Act::Press(Some(id)) | Act::Item(id) if m.leads && (ui.cmds.is_on(id) || i.s.pick.aim.is_some()) => true,
        // (a lock that is open)
        Act::At("zoom/ratio") if m.leads => m.to.first().and_then(|t| super::plan::find(ui.tree(), t, m.scene.panel)).is_some_and(|n| !n.flags.has(Flags::CHECKED)),
        // (sides that are not set together any more)
        Act::At(p) if m.leads && p.ends_with("desk.link_soft") => m.to.first().and_then(|t| super::plan::find(ui.tree(), t, m.scene.panel)).is_some_and(|n| !n.flags.has(Flags::CHECKED)),
        Act::At(p) if m.leads && p.ends_with("crop.tool") => crate::photo_crop::cropping(&i.s).is_some(),
        // (a colour that is lit)
        Act::At(p) if m.leads && p.starts_with("photo/photo.") => m.to.first().and_then(|t| super::plan::find(ui.tree(), t, m.scene.panel)).is_some_and(|n| n.flags.has(Flags::SELECTED)),
        // (a wheel that is seen)
        Act::At(p) if m.leads && p.starts_with("photo.grading/") => m.to.first().and_then(|t| super::plan::find(ui.tree(), t, m.scene.panel)).is_some_and(|n| n.flags.has(Flags::SELECTED) || n.flags.has(Flags::CHECKED)),
        // (a tool that is in hand)
        Act::At(_) | Act::Press(_) | Act::Item(_) if m.leads => m.to.first().and_then(|t| super::plan::find(ui.tree(), t, m.scene.panel)).is_some_and(|n| n.flags.has(Flags::CHECKED)),
        _ => false,
    }
}
/// It is shown, as it would have been.
pub(super) fn show(r: &mut Replay, ui: &Ui) {
    if let Some((before, _)) = r.states() {
        r.shows(&before)
    }
    r.says.text = None;
    r.start = r.pointer;
    r.take_hold(ui);
    r.hold = Some(usize::MAX);
    r.phase = if r.aim.is_some() { Phase::Go } else { Phase::Run };
    r.t = 0.0;
}
/// It is done without them.
pub(super) fn skip(r: &mut Replay, ui: &mut Ui) {
    r.says.text = None;
    r.finish(ui);
    r.t = 10.0;
}
