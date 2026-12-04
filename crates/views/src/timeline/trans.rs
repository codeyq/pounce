//! Transitions on their cuts (6.6).
use super::clip::Cx;
use super::geom::{Geom, Lane, Parts};
use super::gfx::Batch;
use super::prelude::*;
use pn_audio::{FadeCurve, transition_curve};
use pn_model::edit::{handle_head, handle_tail};
use pn_model::transition::{Ease, own_ease};

/// A transition where it plays.
#[derive(Clone, Debug)]
pub struct Trans {
    pub clip: Id,
    pub edge: Edge,
    pub from: Time,
    pub to: Time,
    pub cut: Time,
    pub dur: Time,
    /// Fraction before the cut.
    pub align: f32,
    pub kind: String,
    /// What it is called.
    pub name: String,
    /// How it runs: the share of what comes over the share of time; of sound its gain.
    pub course: Course,
    /// It stands between two touching clips.
    pub joined: bool,
    /// Media that is missing after the cut (left clip) and before it (right clip).
    pub missing: (Time, Time),
}
/// The lines of a transition: pictures by their easing, sound by its gain.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Course {
    Picture(Ease),
    Sound(FadeCurve),
}
impl Course {
    fn of(t: &Transition) -> Course {
        match schemas::transition(&t.kind).is_some_and(|s| s.category == "audio") {
            true => Course::Sound(transition_curve(t)),
            false => Course::Picture(Ease::of(t).or(own_ease(&t.kind))),
        }
    }
    pub fn at(self, x: f32) -> f32 {
        match self {
            Course::Picture(e) => e.at(x),
            Course::Sound(c) => c.gain(x as f64),
        }
    }
    fn straight(self) -> bool {
        matches!(self, Course::Picture(Ease::Linear | Ease::Auto) | Course::Sound(FadeCurve::Linear))
    }
}
impl Trans {
    /// The transition at the head or tail of clips[i].
    pub fn of(p: &Project, t: &Track, i: usize, edge: Edge) -> Option<Trans> {
        let c = &t.clips[i];
        Some(match edge {
            Edge::Head => {
                let h = c.head.as_ref()?;
                let prev = t.adjacent_prev(i);
                let before = if prev.is_some() { h.dur.mul_f64(h.align as f64) } else { Time::ZERO };
                let after = h.dur - before;
                let missing = match prev {
                    Some(l) => ((after - handle_tail(p, l)).max(Time::ZERO), (before - handle_head(p, c)).max(Time::ZERO)),
                    None => (Time::ZERO, Time::ZERO),
                };
                Trans { clip: c.id, edge, from: c.start - before, to: c.start + after, cut: c.start, dur: h.dur, align: h.align, kind: h.kind.clone(), name: crate::objects::transition_name(p, h), course: Course::of(h), joined: prev.is_some(), missing }
            }
            Edge::Tail => {
                let h = c.tail.as_ref()?;
                if t.adjacent_next(i).is_some() {
                    return None;
                }
                Trans { clip: c.id, edge, from: c.end() - h.dur, to: c.end(), cut: c.end(), dur: h.dur, align: 1.0, kind: h.kind.clone(), name: crate::objects::transition_name(p, h), course: Course::of(h), joined: false, missing: (Time::ZERO, Time::ZERO) }
            }
        })
    }
    pub fn obj(&self) -> Obj {
        Obj::Transition(self.clip, self.edge)
    }
    /// From the bottom of the name strip to the bottom of the clips.
    pub fn rect(&self, g: &Geom, l: &Lane) -> Rect {
        let b = Parts::of(l.r, false).body;
        let (x0, x1) = (g.ax.x(self.from), g.ax.x(self.to));
        rect(x0, b.y, (x1 - x0).max(g.ax.hair()), b.h)
    }
}
/// Transitions of a lane that overlap the view.
pub fn visible(p: &Project, g: &Geom, l: &Lane, out: &mut Vec<Trans>) {
    let (t0, t1) = g.ax.visible();
    // (one that a cut fell into reaches over more than its clip)
    let i0 = l.track.lower_bound(t0 - Time::SECOND * 10).saturating_sub(1);
    for (i, c) in l.track.clips.iter().enumerate().skip(i0) {
        if c.start > t1 + Time::SECOND * 10 {
            break;
        }
        for e in [Edge::Head, Edge::Tail] {
            let has = if e == Edge::Head { c.head.is_some() } else { c.tail.is_some() };
            if has {
                out.extend(Trans::of(p, &l.track, i, e).filter(|x| x.from < t1 && x.to > t0));
            }
        }
    }
}
/// What lies under a transition is darker, and its course is drawn: what comes rises, what goes falls.
pub fn bow(ui: &mut Ui, r: Rect, x: &Trans, audio: bool) {
    let t = ui.theme;
    ui.draw.rect(r, Color::black(0.45));
    let ink = t.text_2;
    if x.course.straight() && !audio {
        ui.draw.line_butt(vec2(r.x, r.y), vec2(r.r(), r.b()), 1.0, ink);
        ui.draw.line_butt(vec2(r.x, r.b()), vec2(r.r(), r.y), 1.0, ink);
    } else {
        // what comes rises, what goes falls
        let n = (r.w / 3.0).clamp(12.0, 48.0) as usize;
        let line = |up: bool| -> Vec<Vec2> { (0..=n).map(|i| i as f32 / n as f32).map(|u| vec2(r.x + u * r.w, r.b() - r.h * x.course.at(if up { u } else { 1.0 - u }))).collect() };
        // the course of pictures is one line and its counterpart
        let down = |v: Vec<Vec2>| -> Vec<Vec2> { v.into_iter().map(|p| vec2(p.x, r.y + r.b() - p.y)).collect() };
        for up in [true, false] {
            if !audio || x.joined || up == (x.edge == Edge::Head) {
                let v = if audio { line(up) } else if up { line(true) } else { down(line(true)) };
                ui.draw.polyline(&v, 1.0, if audio { t.text_1 } else { ink }, false);
            }
        }
    }
}
pub fn paint(ui: &mut Ui, cx: &Cx, l: &Lane, x: &Trans, hover: bool, live: bool, b: &mut Batch) {
    let t = ui.theme;
    let r = x.rect(cx.g, l);
    let hair = ui.draw.hair();
    let selected = cx.s.sel.contains(&x.obj());
    if r.w < 8.0 {
        ui.draw.rect(rect(r.cx() - 1.5, r.y, 3.0, r.h), if selected { t.sel_edge } else { t.text_2 });
        return;
    }
    bow(ui, r, x, l.kind == TrackKind::Audio);
    // media that does not exist
    let w = |d: Time| (cx.g.ax.frames(d) * cx.g.ax.ppf) as f32;
    let cut = cx.g.ax.x(x.cut);
    if x.missing.0 > Time::ZERO {
        let mw = w(x.missing.0).min(r.r() - cut);
        b.hatch(&ui.draw, rect(r.r() - mw, r.y, mw, r.h), r.x, t.warn, 4.0, 1.0);
    }
    if x.missing.1 > Time::ZERO {
        let mw = w(x.missing.1).min(cut - r.x);
        b.hatch(&ui.draw, rect(r.x, r.y, mw, r.h), r.x, t.warn, 4.0, 1.0);
    }
    if x.joined && cut > r.x && cut < r.r() {
        ui.draw.rect(rect(cut - hair, r.y, hair, r.h), t.bg_app);
    }
    if r.w >= 64.0 && r.h >= 30.0 {
        let name = x.name.as_str();
        let f = T10;
        let base = ui.draw.snap(r.y + 2.0 + f.bl);
        super::text::name(ui, r.x + 4.0, base, name, f, t.text_1, r.w - 8.0);
    }
    let (w, c) = if live {
        (1.5, t.accent)
    } else if selected {
        (1.5, t.sel_edge)
    } else if hover {
        (hair, t.text_1)
    } else {
        (hair, t.text_2)
    };
    ui.draw.stroke(r, 0.0, w, c);
    if hover || selected {
        for hx in [r.x, r.r() - 5.0] {
            ui.draw.rect(rect(hx, r.y + (r.h * 0.5 - 9.0).max(0.0), 5.0, r.h.min(18.0)), if live { t.accent } else { t.text_1 });
        }
    }
}
