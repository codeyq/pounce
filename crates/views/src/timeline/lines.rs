//! Lines on clips: fades, the gain or opacity line, keyframes of the subject, automation lanes (6.5, 6.8, G-20, G-44).
use super::clip::{Cx, Vis};
use super::geom::{Geom, Lane, TimeAxis};
use super::prelude::*;
use crate::params::ParamRef;
use pn_audio::FadeCurve;
use pn_model::schemas::{ca, cv, ta};
use pn_ui::core::value::{fader_db, fader_pos};

/// How a value becomes a height.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Law {
    /// Fader law: +12 dB at the top, 0 dB a quarter below, silence at the bottom.
    Fader,
    Range(f32, f32),
}
/// A parameter drawn over time.
pub struct Line<'a> {
    /// Address of the object ("clip:12", "track:A1").
    pub target: String,
    pub def: &'static ParamDef,
    pub schema: &'static ParamSchema,
    pub index: usize,
    pub set: &'a ParamSet,
    pub law: Law,
    /// Timeline time of the object's time 0.
    pub zero: Time,
    pub from: Time,
    pub to: Time,
    pub body: Rect,
}
impl Line<'_> {
    pub fn addr(&self) -> String {
        format!("{}.{}", self.target, self.def.id)
    }
    pub fn y(&self, v: f32) -> f32 {
        let b = self.body;
        match self.law {
            Law::Fader => b.y + (1.0 - fader_pos(v)) * b.h,
            Law::Range(lo, hi) => b.b() - 2.0 - ((v - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0) * (b.h - 4.0),
        }
    }
    /// The time of a keyframe that is set at x: the frame whose edge is nearest, as in rows and the graph.
    pub fn key_time(&self, ax: &TimeAxis, x: f32) -> Time {
        let last = (self.to - ax.rate.frame_dur()).max(self.from);
        ax.edge_at(x).clamp(self.from, last)
    }
    /// The value at a height.
    pub fn at_y(&self, y: f32) -> f32 {
        let b = self.body;
        match self.law {
            Law::Fader => fader_db((1.0 - (y - b.y) / b.h.max(1.0)).clamp(0.0, 1.0)),
            Law::Range(lo, hi) => (lo + (b.b() - 2.0 - y) / (b.h - 4.0).max(1.0) * (hi - lo)).clamp(lo.min(hi), hi.max(lo)),
        }
    }
    /// Value after moving the line by `dy` points.
    pub fn moved(&self, v: f32, dy: f32) -> f32 {
        let b = self.body;
        match self.law {
            Law::Fader => fader_db((fader_pos(v) - dy / b.h.max(1.0)).clamp(0.0, 1.0)),
            Law::Range(lo, hi) => (v - dy / (b.h - 4.0).max(1.0) * (hi - lo)).clamp(lo, hi),
        }
    }
    pub fn keys(&self) -> &[Keyframe] {
        self.set.keys(self.def.id).map(|k| k.as_slice()).unwrap_or_default()
    }
    /// Vectors have keyframes but no height.
    pub fn scalar(&self) -> bool {
        self.def.ty.comps() == 1 && !self.def.ty.discrete()
    }
    /// Object time of a timeline time.
    pub fn local(&self, t: Time) -> Time {
        t - self.zero
    }
    pub fn value(&self, t: Time) -> f32 {
        self.set.f(self.schema, self.index, self.local(t))
    }
    pub fn key_pos(&self, ax: &TimeAxis, k: &Keyframe) -> Vec2 {
        let y = if self.scalar() { self.y(k.v[0]) } else { self.body.cy() };
        vec2(ax.xf(ax.frames(self.zero + k.t)), y)
    }
    /// In the number that commands speak (G-52a).
    pub fn said(&self) -> pn_model::spoken::Spoken {
        pn_model::spoken::of(self.schema.id, self.def.id)
    }
    pub fn text(&self, v: f32) -> String {
        let (said, r) = (self.said(), pn_model::spoken::def(self.schema.id, self.def));
        let d = NumFmt { decimals: if self.def.unit == "dB" { 1 } else { pn_ui::core::value::decimals_for(r.smin, r.smax) }, unit: self.def.unit, signed: self.def.unit == "dB" };
        if self.law == Law::Fader && v <= -70.0 { "−∞ dB".into() } else { d.full(said.show32(v)) }
    }
}
fn law(d: &ParamDef) -> Law {
    if d.unit == "dB" && d.smax >= 6.0 { Law::Fader } else { Law::Range(d.smin, d.smax) }
}
/// The line of a clip: the subject's parameter when it belongs to the clip, else volume (sound) or opacity (picture, when the lanes of the
/// track are shown).
pub fn of<'a>(s: &Session, seq: &'a Sequence, l: &Lane, c: &'a Clip, body: Rect) -> Option<Line<'a>> {
    let mk = |target: String, r: ParamRef<'a>, id: &str, zero: Time| {
        let index = r.schema.find(id)?;
        let def = &r.schema.defs[index];
        Some(Line { target, def, schema: r.schema, index, set: r.set, law: law(def), zero, from: c.start, to: c.end(), body })
    };
    let zero = c.start - c.key_origin;
    let at = s.f.t;
    if let Some(a) = s.sub.lead.as_ref().and_then(|o| match o {
        Obj::Param(a) | Obj::Key(a, _) => Some(a),
        _ => None,
    }) {
        if let (Some((target, id)), Some(o)) = (a.rsplit_once('.'), owner_of(a)) {
            let mine = match &o {
                Obj::Clip(i) | Obj::Node(i, _) => *i == c.id,
                Obj::Fx(_, f) => c.fx.iter().chain(&c.afx).any(|e| e.id == *f),
                _ => false,
            };
            if mine {
                let r = match &o {
                    Obj::Clip(_) if target.starts_with("title:") || target.starts_with("generator:") => crate::params::lookup_content(c, at),
                    Obj::Clip(_) => [l.kind == TrackKind::Audio, l.kind != TrackKind::Audio].into_iter().filter_map(|a| crate::params::lookup(seq, &o, at, a)).find(|r| r.schema.find(id).is_some()),
                    _ => crate::params::lookup(seq, &o, at, false),
                };
                if let Some(x) = r.filter(|r| r.schema.def(id).is_some_and(|d| d.ty != ParamType::Str)).and_then(|r| mk(target.to_string(), r, id, zero)) {
                    return Some(x);
                }
            }
        }
    }
    let t = format!("clip:{}", c.id);
    match l.kind {
        TrackKind::Audio => mk(t, ParamRef { schema: schemas::clip_audio(), set: &c.audio, t: Time::ZERO }, schemas::clip_audio().defs[ca::VOLUME].id, zero),
        TrackKind::Video if l.display.lanes => mk(t, ParamRef { schema: schemas::clip_video(), set: &c.video, t: Time::ZERO }, schemas::clip_video().defs[cv::OPACITY].id, zero),
        _ => None,
    }
}
/// Automation lane of a track.
pub fn of_track<'a>(l: &Lane, track: &'a Track, param: usize, r: Rect, end: Time) -> Line<'a> {
    let schema = schemas::track_audio();
    let def = &schema.defs[param];
    let law = if param == ta::VOLUME { Law::Fader } else { law(def) };
    Line { target: format!("track:{}", l.label()), def, schema, index: param, set: &track.audio, law, zero: Time::ZERO, from: Time::ZERO, to: end, body: r.inset2(0.0, 2.0) }
}
/// Positions of the line across the view.
pub fn path(g: &Geom, k: &Line, view: Rect) -> Vec<Vec2> {
    let ax = &g.ax;
    let (x0, x1) = (ax.xf(ax.frames(k.from)).max(view.x - 2.0), ax.xf(ax.frames(k.to)).min(view.r() + 2.0));
    if x1 <= x0 || !k.scalar() {
        return vec![];
    }
    let y = |x: f32| k.y(k.value(Time((ax.frame_at(x) * ax.fd) as i64)));
    if k.keys().is_empty() {
        let v = k.set.f(k.schema, k.index, Time::ZERO);
        return vec![vec2(x0, k.y(v)), vec2(x1, k.y(v))];
    }
    let n = ((x1 - x0) / 5.0).ceil().clamp(1.0, 600.0) as usize;
    let mut xs: Vec<f32> = (0..=n).map(|i| x0 + (x1 - x0) * i as f32 / n as f32).collect();
    // corners stay sharp
    for q in k.keys() {
        let x = ax.xf(ax.frames(k.zero + q.t));
        if x > x0 && x < x1 {
            xs.push(x);
            if q.interp == Interp::Hold {
                xs.push(x - 0.01);
            }
        }
    }
    xs.sort_by(f32::total_cmp);
    xs.into_iter().map(|x| vec2(x, y(x))).collect()
}
/// Is the parameter (or one of its keyframes) the subject?
fn is_subject(s: &Session, addr: &str) -> bool {
    s.sub.iter().any(|o| matches!(o, Obj::Param(a) | Obj::Key(a, _) if **a == *addr))
}
/// Look of one line while it is drawn.
#[derive(Copy, Clone, Default)]
pub struct LineLook {
    pub hover: bool,
    /// Its clip or track is selected.
    pub selected: bool,
    /// Being dragged: whole line, or the segment that starts at this key.
    pub live: bool,
    pub live_key: Option<usize>,
}
pub fn paint_line(ui: &mut Ui, cx: &Cx, k: &Line, view: Rect, look: LineLook) {
    let t = ui.theme;
    let addr = k.addr();
    let subject = is_subject(cx.s, &addr);
    let pts = path(cx.g, k, view);
    if pts.len() > 1 {
        let c = if look.live {
            t.accent
        } else if subject {
            t.sel_edge
        } else if look.hover || look.selected {
            t.text_1
        } else {
            t.text_3
        };
        let w = if look.hover || look.live { 2.0 } else { 1.0 };
        match pts[..] {
            // level: on the device grid, never two grey rows
            [a, b] if a.y == b.y => {
                let y = ui.draw.snap(a.y - w * 0.5);
                ui.draw.rect(rect(a.x, y, b.x - a.x, w), c);
            }
            _ => ui.draw.polyline(&pts, w, c, false),
        }
    }
    for (i, q) in k.keys().iter().enumerate() {
        let p = k.key_pos(&cx.g.ax, q);
        if p.x < view.x - 6.0 || p.x > view.r() + 6.0 || k.zero + q.t < k.from || k.zero + q.t > k.to {
            continue;
        }
        let o = Obj::Key(addr.as_str().into(), q.t);
        let sel = cx.s.sub.contains(&o);
        key(ui, p, q.interp, sel, look.live_key == Some(i));
    }
}
/// Keyframe on a clip: diamond 7, hold square 6.
pub fn key(ui: &mut Ui, p: Vec2, i: Interp, selected: bool, live: bool) {
    let t = ui.theme;
    let c = if live {
        t.accent
    } else if selected {
        t.sel_edge
    } else {
        t.text_1
    };
    let h = ui.draw.hair();
    if i == Interp::Hold {
        ui.draw.boxed_free(rect(p.x - 3.0, p.y - 3.0, 6.0, 6.0), &BoxStyle::new(c).border(h, t.bg_app));
    } else {
        let d = 3.5 * std::f32::consts::FRAC_1_SQRT_2 * 1.414;
        ui.draw.poly(&[vec2(p.x, p.y - d), vec2(p.x + d, p.y), vec2(p.x, p.y + d), vec2(p.x - d, p.y)], c, Some((h, t.bg_app)));
    }
    if selected {
        ui.draw.ring(p, 5.5, h, t.sel_edge);
    }
}
/// Automation lane under a track (G-20, G-44).
pub fn paint_lane(ui: &mut Ui, cx: &Cx, l: &Lane, param: usize, r: Rect, hover: &super::hit::Place, drag: Option<&super::drag::Drag>) {
    use super::drag::What;
    if !ui.draw.enabled {
        return;
    }
    let t = ui.theme;
    let hair = ui.draw.hair();
    ui.draw.rect(r, t.bg_lane);
    ui.draw.rect(rect(r.x, r.b(), r.w, super::geom::GAP), t.bg_app);
    let k = of_track(l, &l.track, param, r, cx.seq.duration().max(Time(cx.g.ax.visible().1.0)));
    // the neutral value
    let zero = k.def.def[0];
    let y = ui.draw.snap(k.y(zero));
    ui.draw.dashed(vec2(r.x, y), vec2(r.r(), y), hair, t.line_firm, 3.0, 3.0, 0.0);
    let mut look = LineLook::default();
    if let super::hit::Place::Auto { lane, row, on_line, .. } = hover {
        look.hover = *on_line && cx.g.lanes.get(*lane).is_some_and(|x| x.id == l.id && x.auto.get(*row).is_some_and(|a| a.0 == param));
    }
    match drag.map(|d| &d.what) {
        Some(What::AutoLine { track, param: p, .. }) if *track == l.id && *p == param => look.live = true,
        Some(What::AutoKey { track, param: p, grabbed, .. }) if *track == l.id && *p == param => look.live_key = Some(*grabbed),
        _ => {}
    }
    ui.draw.push_clip(r);
    paint_line(ui, cx, &k, r, look);
    ui.draw.pop_clip();
}
/// The header side of an automation lane: the parameter and its value at the playhead.
pub fn lane_heads(ui: &mut Ui, s: &Session, g: &Geom, seq: &Sequence) {
    if !ui.draw.enabled {
        return;
    }
    let t = ui.theme;
    for l in g.lanes.iter().filter(|l| !l.auto.is_empty()) {
        let part = if l.kind == TrackKind::Audio { g.audio_head } else { g.video_head };
        ui.draw.push_clip(part);
        for (param, r) in &l.auto {
            let k = of_track(l, &l.track, *param, *r, seq.duration());
            let head = rect(l.head.x, r.y, l.head.w, r.h);
            ui.draw.rect(head, t.bg_panel);
            ui.draw.rect(rect(head.x, head.b(), head.w, super::geom::GAP), t.bg_app);
            ui.draw.text_elided(rect(head.x + 10.0, head.y + 6.0, head.w - 16.0, 16.0), crate::params::param_name(k.def), T11, t.text_2, Align::Left, pn_ui::text::Elide::End);
            ui.draw.text_in(rect(head.x + 10.0, head.y + 24.0, head.w - 16.0, 16.0), &k.text(k.value(s.f.t)), N11, t.text_1, Align::Left);
        }
        ui.draw.pop_clip();
    }
}
// ------------------------------------------------------------------ fades
/// Rising gain of a fade, 0..1, at a place of what the clip shows of it.
pub fn fade_gain(c: &Clip, audio: bool, out: bool, x: f32) -> f32 {
    fade_gain_of(audio, fade_choice(c, audio, out).1, fade_place(c, out, x))
}
/// A place of what a clip shows of a fade (0 at silence or black) as one of the whole of it: a cut may have fallen into it.
pub fn fade_place(c: &Clip, out: bool, x: f32) -> f32 {
    let (first, shown, all) = if out { (c.fade_out_part.after, c.fade_out, c.fade_out_run().1) } else { (c.fade_in_part.before, c.fade_in, c.fade_in_run().1) };
    (first.0 as f32 + x * shown.0 as f32) / (all.0 as f32).max(1.0)
}
/// The parameter that says which curve a fade has, and its value.
pub fn fade_choice(c: &Clip, audio: bool, out: bool) -> (&'static ParamDef, i32) {
    let (s, set, i) = match (audio, out) {
        (true, false) => (schemas::clip_audio(), &c.audio, ca::FADE_IN_CURVE),
        (true, true) => (schemas::clip_audio(), &c.audio, ca::FADE_OUT_CURVE),
        (false, _) => (schemas::clip_video(), &c.video, cv::FADE_CURVE),
    };
    (&s.defs[i], set.i(s, i, Time::ZERO))
}
pub fn fade_gain_of(audio: bool, curve: i32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if audio {
        return FadeCurve::from_index(curve).gain(x as f64);
    }
    match curve {
        1 => x * x * (3.0 - 2.0 * x),
        2 => x * x,
        3 => x.sqrt(),
        _ => x,
    }
}
/// The curve that passes nearest to a gain at a place of the fade; where several do, the one it has.
pub fn fade_bend(audio: bool, now: i32, u: f32, gain: f32) -> i32 {
    let off = |i: i32| (fade_gain_of(audio, i, u) - gain).abs();
    let all = if audio { &schemas::clip_audio().defs[ca::FADE_IN_CURVE] } else { &schemas::clip_video().defs[cv::FADE_CURVE] };
    (0..all.choices.len() as i32).fold(now, |best, i| if off(i) + 1e-3 < off(best) { i } else { best })
}
/// Where the end of a fade is, and its ear. The ear stays 10 pt inside the edge.
pub fn ear(g: &Geom, c: &Clip, body: Rect, out: bool) -> Rect {
    let d = if out { c.fade_out } else { c.fade_in };
    let w = (g.ax.frames(d) * g.ax.ppf) as f32;
    let x0 = g.ax.x(c.start);
    let x1 = g.ax.x(c.end());
    if out { rect(x1 - w.max(10.0) - 8.0, body.y, 8.0, 8.0) } else { rect(x0 + w.max(10.0), body.y, 8.0, 8.0) }
}
/// A clip is large enough for the ears of fades and for pulling their curves.
pub(super) fn pulls(r: Rect, body: Rect) -> bool {
    r.w >= 48.0 && body.h >= 14.0
}
/// Where on a fade an x is (0 at silence or black), and the width of the fade.
pub fn fade_at(g: &Geom, l: &Lane, c: &Clip, r: Rect, out: bool, x: f32) -> Option<(f32, f32)> {
    let w = (g.ax.frames(if out { c.fade_out } else { c.fade_in }) * g.ax.ppf) as f32;
    (l.kind != TrackKind::Subtitle && w >= 6.0).then(|| (if out { r.r() - x } else { x - r.x } / w, w))
}
/// The fade whose drawn curve is under a point, and how far that is: it is pulled by it (G-20). On clips too narrow for an ear it is not.
pub fn fade_near(g: &Geom, l: &Lane, c: &Clip, r: Rect, body: Rect, p: Vec2) -> Option<(bool, f32)> {
    if !pulls(r, body) || !body.contains(p) {
        return None;
    }
    let audio = l.kind == TrackKind::Audio;
    let mut best: Option<(bool, f32)> = None;
    for out in [false, true] {
        // places of the curve round the pointer, so that steep ones are as easy as flat ones
        for i in -6..=6 {
            let x = p.x + i as f32;
            let Some((u, _)) = fade_at(g, l, c, r, out, x).filter(|u| (0.0..=1.0).contains(&u.0)) else { continue };
            let d = (p - vec2(x, body.b() - fade_gain(c, audio, out, u) * body.h)).len();
            if d <= 5.0 && best.is_none_or(|b| d < b.1) {
                best = Some((out, d));
            }
        }
    }
    best
}
/// `live`: in the hand, `over`: the curve under the pointer.
pub fn fades(ui: &mut Ui, cx: &Cx, vis: &[Vis], live: Option<(Id, bool)>, over: Option<(Id, bool)>) {
    if !ui.draw.enabled {
        return;
    }
    let t = ui.theme;
    for v in vis {
        let l = &cx.g.lanes[v.lane];
        let body = v.parts.body;
        if v.r.w < 10.0 || body.h < 10.0 || l.kind == TrackKind::Subtitle {
            continue;
        }
        let audio = l.kind == TrackKind::Audio;
        let invites = super::ghost::invites(cx, v);
        for out in [false, true] {
            let d = if out { v.c.fade_out } else { v.c.fade_in };
            let w = (cx.g.ax.frames(d) * cx.g.ax.ppf) as f32;
            if d.0 > 0 && w >= 1.0 {
                let n = (w * ui.draw.scale / 1.5).clamp(8.0, 512.0) as usize;
                let x0 = if out { v.r.r() + ui.draw.hair() - w } else { v.r.x };
                let curve: Vec<(f32, f32)> = (0..=n).map(|i| i as f32 / n as f32).map(|u| (body.y, body.b() - fade_gain(&v.c, audio, out, if out { 1.0 - u } else { u }) * body.h)).collect();
                ui.draw.push_clip(body);
                ui.draw.area(x0, w / n as f32, &curve, veil(0.45));
                let pts: Vec<Vec2> = curve.iter().enumerate().map(|(i, p)| vec2(x0 + w * i as f32 / n as f32, p.1)).collect();
                // as the line of a value: 2 pt under the pointer, in the hand in accent
                let (held, over) = (live == Some((v.c.id, out)), over == Some((v.c.id, out)));
                // where it is too small to be pulled it is a shade without a line
                if pulls(v.r, body) {
                    ui.draw.polyline(&pts, if held || over { 2.0 } else { 1.0 }, if held { t.accent } else { t.text_1 }, false);
                }
                ui.draw.pop_clip();
            }
            if (invites || live == Some((v.c.id, out)) || d.0 > 0) && pulls(v.r, body) {
                let e = ear(cx.g, &v.c, body, out);
                let c = if live == Some((v.c.id, out)) { t.accent } else { t.text_1 };
                let h = ui.draw.hair();
                let pts = if out { [vec2(e.r(), e.y), vec2(e.r(), e.b()), vec2(e.x, e.y)] } else { [vec2(e.x, e.y), vec2(e.x, e.b()), vec2(e.r(), e.y)] };
                ui.draw.poly(&pts, c, Some((h, t.bg_app)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every curve that a fade can have is reached by pulling, of pictures and of sound.
    #[test]
    fn every_curve_of_a_fade_can_be_pulled() {
        for (audio, n) in [(true, schemas::clip_audio().defs[ca::FADE_IN_CURVE].choices.len() as i32), (false, schemas::clip_video().defs[cv::FADE_CURVE].choices.len() as i32)] {
            assert_eq!(n, if audio { 5 } else { 4 });
            for i in 0..n {
                assert_eq!(fade_bend(audio, (i + 1) % n, 0.15, fade_gain_of(audio, i, 0.15)), i, "{audio}");
            }
        }
    }
    /// The curve over a part of a fade is that piece of the whole curve: the two parts meet where they were cut.
    #[test]
    fn a_part_of_a_fade_is_drawn_as_the_piece_it_is() {
        let f = |n: i64| FrameRate::new(25, 1).from_frame(n);
        let whole = Clip { dur: f(100), fade_in: f(40), fade_out: f(20), ..Default::default() };
        let l = Clip { dur: f(10), fade_in: f(10), fade_in_part: Beyond { before: Time::ZERO, after: f(30) }, ..Default::default() };
        let r = Clip { start: f(10), dur: f(80), fade_in: f(30), fade_in_part: Beyond { before: f(10), after: Time::ZERO }, fade_out: f(10), fade_out_part: Beyond { before: Time::ZERO, after: f(10) }, ..Default::default() };
        for audio in [false, true] {
            let g = |c: &Clip, out: bool, frames: f32, of: f32| fade_gain(c, audio, out, frames / of);
            for n in 0..=10 {
                let n = n as f32;
                assert!((g(&l, false, n, 10.0) - g(&whole, false, n, 40.0)).abs() < 1e-5);
                assert!((g(&r, false, n * 3.0, 30.0) - g(&whole, false, 10.0 + n * 3.0, 40.0)).abs() < 1e-5);
                assert!((g(&r, true, n, 10.0) - g(&whole, true, 10.0 + n, 20.0)).abs() < 1e-5);
            }
        }
    }
}
