//! Doing it oneself: a step waits until the copy is what the agent left. What counts is the state, however it came about.
use super::changes::{self, Change, What};
use super::lesson::{self, Act};
use super::{Phase, Replay};
use crate::objects::Obj;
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
/// It is as good as the same: a hand does not hit a number to the last digit.
fn close(before: Option<[f32; 4]>, now: Option<[f32; 4]>, want: Option<[f32; 4]>) -> bool {
    let (Some(n), Some(w)) = (now, want) else { return now == want };
    let b = before.unwrap_or(w);
    (0..4).all(|i| (n[i] - w[i]).abs() <= ((w[i] - b[i]).abs() * 0.08).max(w[i].abs() * 0.01).max(1e-4))
}
/// A clip is as good as where it is wanted: a hand does not hit a frame to the last one.
fn near_place(before: &Project, now: &Project, want: &Project, o: &Obj) -> bool {
    let Obj::Clip(i) = o else { return false };
    let of = |p: &Project| p.active().and_then(|q| q.clip(*i)).map(|c| [c.start.secs(), c.end().secs(), c.src_in.secs()]);
    let (Some(b), Some(n), Some(w)) = (of(before), of(now), of(want)) else { return false };
    (0..3).all(|k| (n[k] - w[k]).abs() <= ((w[k] - b[k]).abs() * 0.12).max(0.09))
}
pub fn judge(before: &Project, want: &Project, now: &Project, t: Time) -> Verdict {
    let asked = changes::between(before, want);
    let values = |c: &Change| (changes::value(before, c, t), changes::value(now, c, t), changes::value(want, c, t));
    let left: Vec<Change> = changes::between(now, want)
        .into_iter()
        .filter(|c| match c.what {
            What::Value(_) => {
                let (b, n, w) = values(c);
                n.is_none() || !close(b, n, w)
            }
            What::Moved => !near_place(before, now, want, &c.obj),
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
pub(super) fn begin(r: &mut Replay) {
    let rev = r.copy().map_or(0, |a| a.engine.doc.revision());
    r.says = Says { rev, ..Default::default() };
    r.hold = None;
}
/// Once per frame while it waits.
pub(super) fn look(r: &mut Replay, ui: &mut Ui) {
    // the control may have moved: a panel was scrolled, a page turned
    r.seek(ui);
    if led(r, ui) {
        r.to(Phase::Rest);
        return;
    }
    // what leads somewhere leads to what is done next
    let of = |r: &Replay| (r.m..r.moves.len()).take_while(|j| r.moves[*j].step == r.at).filter(|j| !r.moves[*j].leads).collect::<Vec<_>>();
    let ahead = of(r);
    let Some((before, want)) = ahead.first().and_then(|j| r.moves[*j].states.clone()) else { return };
    let Some(i) = r.inner.as_ref() else { return };
    let doc = &i.s.app.engine.doc;
    let rev = doc.revision();
    // (in the middle of a drag or a word nobody is told anything)
    if rev == r.says.rev || i.s.dragging() || ui.editing_text() || ui.input.any_down() {
        return;
    }
    r.says.rev = rev;
    let (now, t) = (doc.snapshot(), i.s.f.t);
    let q = now.active().cloned();
    // (whoever does more at once has done it all the same)
    let far = ahead.iter().rev().find(|j| r.moves[**j].states.as_ref().is_some_and(|s| judge(&before, &s.1, &now, t) == Verdict::Right || lesson::alike(&now, &s.1) && !lesson::alike(&before, &s.1))).copied();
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
/// What only leads somewhere is done when one is there.
fn led(r: &Replay, ui: &Ui) -> bool {
    let (Some(m), Some(i)) = (r.now(), r.inner.as_ref()) else { return false };
    match &m.act {
        Act::Page(p) => i.s.page == *p,
        Act::Choose(o @ Obj::Clip(c)) => i.s.sel.iter().any(|x| x == o) || i.s.page != crate::session::Page::Edit && i.s.target_clip().is_some_and(|x| x.id == *c),
        Act::Choose(Obj::Node(c, n)) => i.s.target_node() == Some((*c, *n)),
        Act::Tab(_) | Act::PhotoTab(_) => m.to.first().and_then(|t| super::plan::find(ui.tree(), t, m.scene.panel)).is_some_and(|n| n.flags.has(Flags::SELECTED)),
        Act::Open(_) => ui.any_popup(),
        Act::Playhead(t) => (i.s.f.t - *t).secs().abs() < 0.1,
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
