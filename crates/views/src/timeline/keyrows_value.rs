//! Rows of 40 points and more draw values and edit them (6.14, G-12): keyframes move in value too, the line between them is pulled. The same rules
//! as in the graph of the Keyframes panel: the first movement decides between time and value (G-20), ⇧ is careful, ⌥ copies.
use super::drag::{Carry, mods, timecode};
use super::geom::{Geom, Lane};
use super::keyrows::{KeyRows, Row, Seg, TALL, comps_of, segs_in};
use super::keyrows_input::{range_of, row_rect, value_y};
use super::prelude::*;
use serde_json::{Value, json};

/// A component of several, drawn as one line.
pub const ALL: usize = usize::MAX;
/// How near the pointer has to be to a line.
const NEAR: f32 = 6.0;

/// All components of a row go together: one line, one mark.
pub fn one_line(s: &Seg, d: &ParamDef) -> bool {
    let n = comps_of(d);
    n == 1 || s.anim().keys.iter().all(|k| (1..n).all(|c| k.v[c] == k.v[0]))
}
/// Range that a row is drawn in. While a value is dragged it stays what it was when the drag began (the line does not run away under the hand).
/// Flat rows of 40 points have room for the value above and below.
pub fn range(keys: &KeyRows, s: &Seg, d: &ParamDef, r: Rect) -> (f32, f32) {
    if let Some(r) = keys.input.frozen.get(&s.anim().addr) {
        return *r;
    }
    let (lo, hi) = range_of(s, d.ty.comps());
    if r.h >= TALL && hi - lo <= f32::EPSILON * hi.abs().max(1.0) {
        let spread = if d.smax.is_finite() && d.smin.is_finite() && d.smax > d.smin { (d.smax - d.smin) * 0.25 } else { 1.0 };
        return (lo - spread, hi + spread);
    }
    (lo, hi)
}
/// Where a keyframe is drawn: components and heights. A low row: in the middle.
pub fn marks(r: Rect, s: &Seg, d: &ParamDef, range: (f32, f32), k: &Keyframe) -> Vec<(usize, f32)> {
    if r.h < TALL {
        return vec![(ALL, r.cy())];
    }
    if one_line(s, d) {
        return vec![(ALL, value_y(r, range, k.v[0]))];
    }
    (0..comps_of(d)).map(|c| (c, value_y(r, range, k.v[c]))).collect()
}
/// Values of a drag: which component, how much a point is worth.
#[derive(Clone, Copy)]
pub struct ValueDrag {
    pub comp: usize,
    pub per_pt: f32,
    pub limits: (f32, f32),
    /// Where the pressed mark stands and what the kept axis is drawn in.
    pub from: Vec2,
    pub area: Rect,
    pub keep: grammar::Keep,
}
impl ValueDrag {
    /// What a distance of the hand upwards is worth.
    pub fn of(dy: f32, per_pt: f32) -> f32 {
        -dy * per_pt
    }
    /// The kept axis, drawn thin while it is kept.
    pub fn show(&self, ui: &mut Ui) {
        if let Some(level) = self.keep.axis {
            let hair = ui.draw.hair();
            let line = if level { rect(self.area.x, ui.draw.snap(self.from.y), self.area.w, hair) } else { rect(ui.draw.snap(self.from.x), self.area.y, hair, self.area.h) };
            let t = ui.theme;
            ui.overlay(|ui| ui.draw.rect(line, t.accent));
            ui.node(pn_ui::prelude::Id::NONE, "keyrows.kept", line, Role::Image, tr(if level { "ui.keep_time" } else { "ui.keep_value" }).text, |n| {
                n.value(if level { "level" } else { "upright" }.to_string());
            });
        }
    }
}
/// The values that go with a value drag: one entry of `keyframe edit`.
pub fn value_of(d: &ParamDef, v0: [f32; 4], comp: usize, dv: f32, limits: (f32, f32)) -> Value {
    let x = |c: usize| (v0[c] + dv).clamp(limits.0, limits.1);
    match (d.ty.comps(), comp) {
        (1, _) => pn_model::params::num(x(0)),
        (n, ALL) => Value::Array((0..n).map(|c| if c < comps_of(d) { pn_model::params::num(x(c)) } else { Value::Null }).collect()),
        (n, comp) => Value::Array((0..n).map(|c| if c == comp { pn_model::params::num(x(c)) } else { Value::Null }).collect()),
    }
}
/// The line under a point of a tall row: the segment and the component whose line is there, and the value under the pointer's time.
pub struct LineHit {
    pub seg: Seg,
    pub id: usize,
    pub comp: usize,
    pub area: Rect,
    pub locked: bool,
}
pub fn line_at(keys: &KeyRows, g: &Geom, l: &Lane, p: Vec2) -> Option<LineHit> {
    let tr = keys.rows(l.id)?;
    let at = tr.rows.iter().position(|x| p.y - l.drawer.y + l.shift >= x.0 && p.y - l.drawer.y + l.shift < x.0 + x.1)?;
    let r = row_rect(l, &tr.rows[at]);
    let Row::Param { id, segs, .. } = &tr.rows[at].2 else { return None };
    if r.h < TALL {
        return None;
    }
    let d = keys.info(*id).def();
    let time = |x: f32| Time((g.ax.frame_at(x) * g.ax.fd) as i64);
    let (a, b) = (time(p.x - NEAR), time(p.x + NEAR));
    let mut best: Option<(f32, usize, &Seg)> = None;
    for s in segs_in(segs, a, b) {
        if !(time(p.x) >= s.clip.start && time(p.x) < s.clip.end()) {
            continue;
        }
        let rg = range(keys, s, d, r);
        let one = one_line(s, d);
        for c in 0..if one { 1 } else { comps_of(d) } {
            // the nearest of some points round the pointer: steep parts are as easy to take as flat ones
            let dist = (-8..=8)
                .map(|i| p.x + i as f32 * 0.75)
                .filter(|x| *x >= g.ax.x(s.clip.start) && *x <= g.ax.x(s.clip.end()))
                .map(|x| vec2(x, value_y(r, rg, s.value(d, time(x))[c])))
                .map(|q| (q - p).len())
                .fold(f32::MAX, f32::min);
            if dist <= NEAR && best.as_ref().is_none_or(|o| dist <= o.0 + 1e-3) {
                best = Some((dist, if one { ALL } else { c }, s));
            }
        }
    }
    let (_, comp, seg) = best?;
    Some(LineHit { seg: seg.clone(), id: *id, comp, area: r, locked: l.track.locked })
}
/// The line between two keyframes that are both chosen: it moves as one, in value alone (6.7). Their times.
pub fn stretch(s: &Session, g: &Geom, h: &LineHit, x: f32) -> Option<(Time, Time)> {
    let keys = &h.seg.anim().keys;
    let t = Time((g.ax.frame_at(x) * g.ax.fd) as i64) - h.seg.zero();
    let i = keys.partition_point(|k| k.t <= t);
    let (a, b) = (keys.get(i.checked_sub(1)?)?, keys.get(i)?);
    [a, b].iter().all(|k| s.sub.contains(&h.seg.obj(k.t))).then_some((a.t, b.t))
}
/// How a value moves with the hand in a tall row.
pub fn value_drag(keys: &KeyRows, h: &LineHit, press: Vec2) -> ValueDrag {
    let def = keys.info(h.id).def();
    let rg = range(keys, &h.seg, def, h.area);
    ValueDrag { comp: h.comp, per_pt: (rg.1 - rg.0).max(1e-9) / (h.area.h - 16.0).max(1.0), limits: (def.min, def.max), from: press, area: h.area, keep: grammar::Keep::default() }
}
/// The time of a keyframe that is set at x: the frame whose edge is nearest, within the clip.
pub fn key_time(g: &Geom, s: &Seg, x: f32) -> Time {
    let rate = g.ax.rate;
    rate.snap_down(g.ax.edge_at(x)).max(s.clip.start).min(s.clip.end() - rate.frame_dur())
}
/// What ⌥ makes a keyframe of beside a line (G-20): in a tall row the value under the pointer, of the component whose line is nearest; in a low one the
/// value of the line.
pub fn beside(keys: &KeyRows, g: &Geom, l: &Lane, p: Vec2) -> Option<(LineHit, Option<f32>)> {
    let tr = keys.rows(l.id)?;
    let y = p.y - l.drawer.y + l.shift;
    let row = tr.at(y)?;
    let r = row_rect(l, row);
    let Row::Param { id, segs, .. } = &row.2 else { return None };
    let d = keys.info(*id).def();
    let t = Time((g.ax.frame_at(p.x) * g.ax.fd) as i64);
    let seg = segs_in(segs, t, t + Time(1)).first()?;
    let hit = |comp: usize| LineHit { seg: seg.clone(), id: *id, comp, area: r, locked: l.track.locked };
    if r.h < TALL || d.ty.discrete() {
        return Some((hit(ALL), None));
    }
    let rg = range(keys, seg, d, r);
    let v = seg.value(d, t);
    let comp = match one_line(seg, d) {
        true => ALL,
        false => (0..comps_of(d)).min_by(|a, b| (value_y(r, rg, v[*a]) - p.y).abs().total_cmp(&(value_y(r, rg, v[*b]) - p.y).abs()))?,
    };
    Some((hit(comp), Some(rg.0 + (r.b() - 8.0 - p.y) / (r.h - 16.0).max(1.0) * (rg.1 - rg.0))))
}
/// Values of a keyframe whose component (or all of one line) takes a value.
pub fn with_value(d: &ParamDef, mut v: [f32; 4], comp: usize, x: f32) -> [f32; 4] {
    let x = x.clamp(d.min, d.max);
    let x = if d.ty == ParamType::Int { x.round() } else { x };
    for c in 0..comps_of(d) {
        if comp == ALL || comp == c {
            v[c] = x;
        }
    }
    v
}
/// A keyframe that is pulled out of the line of a row.
pub struct LinePull {
    target: String,
    param: &'static str,
    def: &'static ParamDef,
    addr: Arc<str>,
    zero: Time,
    comp: usize,
    clip: Id,
    at: Time,
    v0: [f32; 4],
    room: (Time, Time),
    /// A low row: in time only.
    low: bool,
    base: SequenceRef,
    carry: Carry,
    drag: ValueDrag,
    name: String,
    began: bool,
    sent: Option<Value>,
    pub err: Option<String>,
}
impl LinePull {
    /// `from`: the value it begins with, where it was not pressed on the line.
    pub fn new(s: &Session, keys: &mut KeyRows, g: &Geom, h: &LineHit, press: Vec2, from: Option<f32>) -> Option<LinePull> {
        let base = s.seq()?.clone();
        let def = keys.info(h.id).def();
        let rate = base.rate;
        let t = key_time(g, &h.seg, press.x);
        let rg = range(keys, &h.seg, def, h.area);
        let v0 = h.seg.value(def, t);
        let v0 = from.map_or(v0, |x| with_value(def, v0, h.comp, x));
        keys.input.frozen.insert(h.seg.anim().addr.clone(), rg);
        Some(LinePull {
            target: h.seg.anim().target.clone(),
            param: def.id,
            def,
            addr: h.seg.anim().addr.clone(),
            zero: h.seg.zero(),
            comp: h.comp,
            clip: h.seg.clip.id,
            at: t,
            v0,
            room: (h.seg.clip.start, h.seg.clip.end() - rate.frame_dur()),
            low: h.area.h < TALL,
            base,
            carry: Carry::new(&g.ax, press),
            drag: value_drag(keys, h, press),
            name: crate::params::title_of(&h.seg.anim().addr, s.seq().map(|q| &**q)),
            began: false,
            sent: None,
            err: None,
        })
    }
    pub fn update(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom) {
        let m = mods(ui);
        self.carry.step(ui, &g.ax);
        let careful = grammar::careful(m);
        let hand = vec2((self.carry.frames * g.ax.ppf) as f32, self.carry.dy);
        let d = if careful {
            if self.carry.lock == Some(false) { vec2(0.0, self.carry.dy) } else { vec2((self.carry.frames * g.ax.ppf) as f32, 0.0) }
        } else {
            self.drag.keep.step(hand)
        };
        let d = if self.low { vec2(d.x, 0.0) } else { d };
        let rate = g.ax.rate;
        let frames = (d.x as f64 / g.ax.ppf).round() as i64;
        let t = (self.at + (rate.from_frame(frames))).clamp(self.room.0, self.room.1.max(self.room.0));
        let dv = ValueDrag::of(d.y, self.drag.per_pt);
        if self.began || d.x != 0.0 || d.y != 0.0 {
            let v = value_of(self.def, self.v0, self.comp, dv, self.drag.limits);
            // components that are not pulled keep their value
            let v = match v {
                Value::Array(list) => Value::Array(list.into_iter().enumerate().map(|(c, x)| if x.is_null() { pn_model::params::num(self.v0[c]) } else { x }).collect()),
                x => x,
            };
            // (in the number that commands speak, G-52a)
            let v = pn_model::spoken::show_json(pn_model::spoken::of_def(self.def), &v);
            let args = json!({"op": "add", "target": self.target, "param": self.param, "at": t.secs(), "value": v});
            if self.sent.as_ref() != Some(&args) {
                let label = format!("{} · {}", tr("keys.pull"), self.name);
                let phase = if self.began { EditPhase::Change } else { EditPhase::Begin };
                self.began = true;
                self.err = s.drag(phase, &label, "keyframe", args.clone()).err();
                self.sent = Some(args);
            }
            if self.err.is_none() {
                let key = Obj::Key(self.addr.clone(), t - self.zero);
                s.sub.set(vec![key.clone()]);
                s.sub.lead = Some(key);
                s.sel.lead = Some(Obj::Clip(self.clip));
                s.remember_path();
            }
        }
        if !careful {
            self.drag.show(ui);
        }
        let shown = (self.v0[if self.comp == ALL { 0 } else { self.comp }] + dv).clamp(self.drag.limits.0, self.drag.limits.1);
        let plate = num!("{}  {shown:.3}", timecode(&self.base, t)).replace('-', "\u{2212}");
        match &self.err {
            Some(e) => ui.drag_plate(e, true),
            None => ui.drag_plate(&plate, false),
        }
        ui.cursor(Cursor::Grabbing);
    }
    /// The gesture ends: kept, or taken back.
    pub fn end(&mut self, s: &mut Session, cancel: bool) {
        if self.began {
            let phase = if cancel || self.err.is_some() { EditPhase::Cancel } else { EditPhase::End };
            let _ = s.drag(phase, "", "keyframe", self.sent.clone().unwrap_or(Value::Null));
        }
    }
    pub fn addr(&self) -> Arc<str> {
        self.addr.clone()
    }
}
