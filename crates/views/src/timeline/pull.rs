//! Lines of values that are pulled by the line (G-20): keyframes out of a line, the curve of a fade, boundaries of the speed lane.
use super::drag::{Drag, dur_text, mods, timecode};
use super::geom::{Geom, Lane};
use super::hit::Hit;
use super::lines::{self, Law, Line};
use super::prelude::*;
use serde_json::{Map, Value, json};

/// Both ends of a stretch of a line are selected keyframes.
pub fn stretch_chosen(s: &Session, k: &Line, seg: usize) -> bool {
    let addr = k.addr();
    [seg, seg + 1].iter().all(|j| k.keys().get(*j).is_some_and(|q| s.sub.contains(&Obj::Key(addr.as_str().into(), q.t))))
}
/// A value as it lands: on steps (⌘), on unity for a moment, within the limits and the digits that are shown.
pub fn landed(ui: &Ui, k: &Line, v: f32, dy: f32) -> f32 {
    let m = mods(ui);
    let v = if grammar::stepped(m) {
        match k.law {
            Law::Fader => grammar::Steps::Decibel.land(v),
            Law::Range(a, b) => grammar::Steps::Round(b - a).land(v),
        }
    } else {
        v
    };
    let d = 10f32.powi(if k.def.unit == "dB" { 1 } else { pn_ui::core::value::decimals_for(k.def.smin, k.def.smax) as i32 });
    let v = (v * d).round() / d;
    // unity holds for a moment
    let v = if k.law == Law::Fader && !grammar::careful(m) && (k.y(v) - k.y(0.0)).abs() <= 2.5 && dy != 0.0 { 0.0 } else { v };
    if k.law == Law::Fader && v <= -70.0 { k.def.min } else { v.clamp(k.def.min, k.def.max) }
}
/// A fade is pulled by its curve: where on it the press was. A fade has no bend of its own but a choice of curves; upright the one under the hand is
/// taken.
#[derive(Clone, Copy, Debug)]
pub struct Bend {
    /// Share of the fade, 0 at silence or black.
    u: f32,
    /// Height of the body and clip rect at the press.
    body: Rect,
}
pub fn bend(g: &Geom, l: &Lane, c: &Clip, h: &Hit, out: bool, press: Vec2) -> Option<Bend> {
    // its ear is its length alone
    if matches!(h.part, super::hit::Part::Fade { .. }) {
        return None;
    }
    let (u, _) = lines::fade_at(g, l, c, h.r, out, press.x)?;
    let u = lines::fade_place(c, out, u);
    Some(Bend { u, body: h.parts.body })
}
impl Drag {
    /// What the hand asks of two things at once: the first movement keeps one of them (G-20), ⇧ stays on one.
    fn asked_of(&mut self, ui: &Ui, g: &Geom) -> Vec2 {
        let hand = vec2((self.carry.frames * g.ax.ppf) as f32, self.carry.dy);
        if grammar::careful(mods(ui)) {
            self.keep = grammar::Keep::default();
            if self.carry.lock == Some(false) { vec2(0.0, hand.y) } else { vec2(hand.x, 0.0) }
        } else {
            self.keep.step(hand)
        }
    }
    /// Why a diagonal does not move the other way: the axis that is kept is drawn through the place.
    fn kept(&self, ui: &mut Ui, area: Rect) {
        let Some(level) = self.keep.axis else { return };
        let hair = ui.draw.hair();
        let line = if level { rect(area.x, ui.draw.snap(self.press.y), area.w, hair) } else { rect(ui.draw.snap(self.press.x), area.y, hair, area.h) };
        let c = ui.theme.accent;
        ui.overlay(|ui| ui.draw.rect(line, c));
        ui.node(pn_ui::prelude::Id::NONE, "line.kept", line, Role::Image, tr(if level { "ui.keep_time" } else { "ui.keep_value" }).text, |n| {
            n.value(if level { "level" } else { "upright" }.to_string());
        });
    }
    /// A keyframe that comes out of a line and is carried: the first movement decides between time and value.
    /// `from`: the value it begins with, where it was not pressed on the line.
    pub(super) fn pull(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, k: &Line, at: Time, from: Option<f32>) {
        let rate = g.ax.rate;
        (self.act, self.named) = (Some("keys.pull"), crate::params::param_name(k.def));
        let d = self.asked_of(ui, g);
        let last = (k.to - rate.frame_dur()).max(k.from);
        let t0 = rate.from_frame(rate.to_frame_round(at)).clamp(k.from, last);
        let t = (t0 + rate.from_frame((d.x as f64 / g.ax.ppf).round() as i64)).clamp(k.from, last);
        let v0 = from.map_or_else(|| k.value(t0), |v| landed(ui, k, v, 1.0));
        let v = if d.y == 0.0 { v0 } else { landed(ui, k, k.moved(from.unwrap_or(v0), d.y), d.y) };
        if !self.began && d.x == 0.0 && d.y == 0.0 {
            self.rest(s);
        } else {
            let v = pn_model::spoken::show_json(pn_model::spoken::of_def(k.def), &pn_model::params::num(v));
            self.send(s, "keyframe", json!({"op": "add", "target": k.target, "param": k.def.id, "at": t.secs(), "value": v}));
            if self.err.is_none() {
                self.pulled = true;
                let key = Obj::Key(k.addr().as_str().into(), k.local(t));
                s.sub.set(vec![key.clone()]);
                s.sub.lead = Some(key);
                s.remember_path();
            }
        }
        let x = (g.ax.x(k.from), g.ax.x(k.to));
        self.kept(ui, rect(x.0, k.body.y, x.1 - x.0, k.body.h));
        self.plate = format!("{}  {}  {}", crate::params::param_name(k.def), timecode(&self.base, t), k.text(v));
        self.warn = false;
    }
    /// A fade: the ear sets its length; its curve is pulled along (length) and upright (which curve).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn fade(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, clip: Id, all: &[Id], out: bool, start: i64, bend: Option<&Bend>) {
        let Some((track, kind, c)) = self.base.find(clip).map(|f| (f.0.id, f.0.kind, f.2.clone())) else { return };
        let rate = g.ax.rate;
        let d = if bend.is_some() { self.asked_of(ui, g) } else { vec2(1.0, 0.0) };
        let at = if out { c.end() - rate.from_frame(start) } else { c.start + rate.from_frame(start) };
        let df = if d.x == 0.0 { 0 } else { self.travel(ui, s, g, &[(at, track)], &|_| false) };
        if d.x == 0.0 {
            self.snap = None;
        }
        let n = rate.to_frame_round(c.dur);
        let want = start + if out { -df } else { df };
        let other = rate.to_frame_round(if out { c.fade_in } else { c.fade_out });
        let v = want.clamp(0, n - other.min(n));
        (self.asked, self.applied) = (want, v);
        self.warn = want > v && want > n - other;
        let id = if out { "fade_out" } else { "fade_in" };
        let mut values = Map::new();
        if v != start {
            values.insert(id.into(), json!(format!("{v}f")));
        }
        let audio = kind == TrackKind::Audio;
        let (def, now) = lines::fade_choice(&c, audio, out);
        let mut curve = now;
        if let Some(b) = bend.filter(|_| d.y != 0.0) {
            curve = lines::fade_bend(audio, now, b.u, lines::fade_gain_of(audio, now, b.u) - d.y / b.body.h.max(1.0));
            if let Some(name) = def.choices.get(curve as usize).filter(|_| curve != now) {
                values.insert(def.id.into(), json!(name));
            }
        }
        let length = format!("{}  {}", tr(if out { "tl.fade_out" } else { "tl.fade_in" }), dur_text(&self.base, rate.from_frame(v)));
        let bent = || format!("{}  {}", crate::params::param_name(def), def.choices.get(curve as usize).map_or("", |x| crate::params::choice_of(def, x)));
        self.plate = match (d.x != 0.0, d.y != 0.0) {
            (_, false) => length,
            (false, true) => bent(),
            (true, true) => format!("{length}  {}", bent()),
        };
        if values.is_empty() {
            self.rest(s);
        } else {
            self.send(s, "param_set", json!({"targets": all.iter().map(|i| format!("clip:{i}")).collect::<Vec<_>>(), "values": Value::Object(values)}));
        }
        if let Some(b) = bend {
            let x = (g.ax.x(c.start), g.ax.x(c.end()));
            self.kept(ui, rect(x.0, b.body.y, x.1 - x.0, b.body.h));
        }
    }
    /// A boundary of the speed lane: the stretch before it becomes shorter or longer and keeps what it shows; the stretches behind it keep their speed.
    /// What follows the clip stays, so there has to be room; with T it moves.
    pub(super) fn speed(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, clip: Id, seg: usize) {
        let Some((track, c)) = self.base.find(clip).map(|f| (f.0.id, f.2.clone())) else { return };
        let rate = g.ax.rate;
        let ripple = ui.quasimode("trim.ripple");
        let w = c.remap.get(seg..seg + 2).filter(|_| c.remap.len() > 1).map(|w| (w[0], w[1]));
        // the stretch as it is seen: one that begins before the head of the clip begins there, one that goes on behind its end ends there
        let (from, to) = match w {
            Some((a, b)) => ((c.start + (a.t - c.key_origin)).max(c.start), (c.start + (b.t - c.key_origin)).min(c.end())),
            None => (c.start, c.end()),
        };
        let asked = self.travel(ui, s, g, &[(to, track)], &|i| i == clip);
        // linked sound becomes longer with its picture
        let room = pn_model::edit::expand_linked(&self.base, &[clip])
            .into_iter()
            .filter_map(|i| self.base.find(i))
            .filter_map(|(t, at, x)| Some(rate.to_frame_round(t.clips.get(at + 1)?.start) - rate.to_frame_round(x.end().max(c.end()))))
            .min()
            .unwrap_or(i64::MAX);
        let len = rate.to_frame_round(to - from).max(1);
        let mut df = asked.max(1 - len);
        if !ripple {
            df = df.min(room.max(0));
        }
        let (args, percent) = match w {
            None => {
                let m = len + df;
                let speed = (c.speed * len as f64 / m as f64).clamp(pn_model::edit::SPEED_MIN, pn_model::edit::SPEED_MAX);
                (json!({"op": "set", "clips": [format!("clip:{clip}")], "speed": speed, "reverse": c.reverse, "ripple": ripple}), speed)
            }
            Some((a, b)) => {
                // what is seen of it becomes longer by the frames that were pulled, and stays what it is
                let seen = (to - from).max(Time(1));
                let k = (seen + rate.from_frame(df)).max(Time(1)).0 as f64 / seen.0 as f64;
                let (points, _) = pn_model::edit::ramps::stretched(&c.remap, seg, k, (c.key_origin, c.key_origin + c.dur));
                let pts: Vec<Value> = points.iter().map(crate::keyframes::point).collect();
                let n = rate.to_frame_round(c.dur) + df;
                (json!({"op": "points", "clips": [format!("clip:{clip}")], "points": pts, "dur": format!("{n}f"), "ripple": ripple}), (b.src - a.src).0 as f64 / ((b.t - a.t).0.max(1) as f64 * k))
            }
        };
        if df == 0 { self.rest(s) } else { self.send(s, "speed", args) }
        self.plate = num!("{:.1} %", percent * 100.0);
        if ripple && self.err.is_none() && df != 0 {
            // what moves, and what stays (G-97 f)
            let of: Vec<Id> = pn_model::edit::expand_linked(&self.base, &[clip]);
            let m = s.seq().map(|q| super::ripple::moves(&self.base, q, &|i| of.contains(&i), Some(g)).stayed(&self.out));
            if let Some(x) = m.map(|m| m.text()).filter(|x| !x.is_empty()) {
                self.plate = format!("{}  {x}", self.plate);
            }
        }
        if df < asked && !ripple {
            self.plate = format!("{}  {}", self.plate, trf("tl.no_room", &[("n", &(asked - df).to_string())]));
            self.warn = true;
        }
    }
}
