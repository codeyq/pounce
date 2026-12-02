//! The trim editor (6.8): the frames on both sides of an edit, under them the film on both sides of it, and buttons that move it by one and by five
//! frames or play around it again and again. While an edge is dragged it shows what the drag makes; slip and slide show four frames.
use crate::objects::{Edge, Obj, schema_name};
use crate::session::{Session, TrimEdit, TrimPicture};
use crate::timeline::{Trans, bow, delta_text, in_sync, linked, mods};
use crate::viewer::picture::{PAD, Painter, Side};
use crate::viewer::renders::{Renders, Want};
use pn_base::Id;
use pn_base::*;
use pn_engine::thumbs::Prio;
use pn_model::Track;
use pn_model::*;
use pn_render::viewer::ViewerParams;
use pn_ui::core::Id as Wid;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("trim.out", "Outgoing", "出"),
    ("trim.in", "Incoming", "入"),
    ("trim.both", "Both sides", "两侧"),
    ("trim.hint", "Drag to trim · hold T: what follows moves along · ⇧ careful", "拖动修剪 · 按住 T：后面跟随移动 · ⇧ 精细"),
    ("trim.hint_roll", "Drag to move the edit · ⇧ careful", "拖动移动剪辑点 · ⇧ 精细"),
];
/// Slots of the pictures.
const SLOT: u32 = 16;
/// The film, the row of buttons, and all of it with what lies between.
const STRIP: f32 = 44.0;
const BAR: f32 = 24.0;
const FOOT: f32 = 6.0 + STRIP + 6.0 + BAR;
/// How wide a frame is in the film; a drag on a picture is the same.
pub const FRAME: f32 = 8.0;
/// The area below which there are only the pictures.
const LEAST: Vec2 = Vec2 { x: 360.0, y: 260.0 };

/// What is pulled.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Part {
    Out,
    In,
    Both,
}
impl Part {
    fn key(self) -> &'static str {
        ["out", "in", "both"][self as usize]
    }
}
/// A drag in the editor: the command is run again from the state before it at every change.
struct Pull {
    part: Part,
    edit: TrimEdit,
    /// The cut before it.
    cut: Time,
    frames: f64,
    ripple: bool,
    began: bool,
    sent: Option<Value>,
    asked: i64,
    applied: i64,
    err: Option<String>,
    out: Value,
    label: String,
}
#[derive(Default)]
pub struct Trim {
    painters: Vec<Painter>,
    /// Projects that contain nothing but one frame of a clip: made from, clip, time, result.
    made: Vec<Option<(ProjectRef, TrimPicture, ProjectRef, Id)>>,
    used: usize,
    pull: Option<Pull>,
}
/// What the editor shows.
pub enum Shown {
    Nothing,
    Pictures,
    /// It plays: the programme has the rest of the area.
    Below(Rect),
}
/// A timeline of one frame: the clip with its grade, effects and transform, showing media time `src`.
pub fn one_frame(p: &ProjectRef, q: &Sequence, clip: Id, src: Time) -> Option<(ProjectRef, Id)> {
    let c = q.clip(clip)?;
    let mut k = (**c).clone();
    let fd = q.rate.frame_dur();
    let speed = if c.speed.abs() < 1e-6 { 1.0 } else { c.speed };
    // keyframes are where they would be when the edge came here
    let local = if c.has_source() { c.local_time(c.start) + (src - c.src_in).mul_f64(1.0 / speed) } else { src };
    (k.start, k.dur, k.src_in, k.freeze, k.reverse) = (Time::ZERO, fd, src.max(Time::ZERO), true, false);
    (k.speed, k.key_origin) = (1.0, local);
    k.set_fade_in(Time::ZERO);
    k.set_fade_out(Time::ZERO);
    (k.head, k.tail) = (None, None);
    k.remap.clear();
    let mut x = (**p).clone();
    let id = x.new_id();
    let t = Track { id: x.new_id(), clips: vec![Arc::new(k)], ..Default::default() };
    let s = Sequence {
        id,
        rate: q.rate,
        width: q.width,
        height: q.height,
        grade: q.grade.clone(),
        video: vec![Arc::new(t)],
        ..Default::default()
    };
    x.sequences.insert(id, Arc::new(s));
    Some((Arc::new(x), id))
}
/// Places of `n` pictures in an area.
pub fn cells(area: Rect, n: usize, aspect: f32) -> Vec<Rect> {
    let n = n.max(1);
    // as large as possible: one row, or two
    let best = [1usize, 2]
        .into_iter()
        .filter(|r| *r <= n)
        .max_by(|a, b| {
            let size = |rows: usize| {
                let cols = n.div_ceil(rows) as f32;
                let (w, h) = ((area.w - 8.0 * (cols - 1.0)) / cols, (area.h - 8.0 * (rows as f32 - 1.0)) / rows as f32);
                (w - 16.0).min((h - 36.0) * aspect)
            };
            size(*a).total_cmp(&size(*b))
        })
        .unwrap_or(1);
    let cols = n.div_ceil(best);
    let (w, h) = ((area.w - 8.0 * (cols as f32 - 1.0)) / cols as f32, (area.h - 8.0 * (best as f32 - 1.0)) / best as f32);
    (0..n).map(|i| rect(area.x + (i % cols) as f32 * (w + 8.0), area.y + (i / cols) as f32 * (h + 8.0), w, h)).collect()
}
impl Trim {
    /// The pictures of `s.trim` in `area`; `plays`: the film and the buttons alone.
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, r: &Renders, area: Rect, base: &ViewerParams, plays: bool) -> Shown {
        let (Some(v), Some(q)) = (s.trim.clone(), s.seq().cloned()) else {
            self.forget(r);
            self.lost(s);
            return Shown::Nothing;
        };
        let th = ui.theme;
        let k = ui.draw.scale;
        let size = vec2(q.width as f32, q.height as f32);
        let mut area = area;
        let edit = v.edit.clone().filter(|_| area.w >= LEAST.x && area.h >= LEAST.y);
        if let Some(e) = &edit {
            let foot = area.cut_b(FOOT);
            self.foot(ui, s, &q, e, foot);
        } else {
            self.lost(s);
        }
        if plays {
            self.forget(r);
            return if edit.is_some() { Shown::Below(area) } else { Shown::Nothing };
        }
        self.used = v.pictures.len().min(4);
        self.painters.resize_with(self.used.max(self.painters.len()), Painter::default);
        self.made.resize_with(self.used.max(self.made.len()), || None);
        let places = cells(area, self.used, size.x / size.y.max(1.0));
        let part = |i: usize| match &edit {
            Some(e) if e.left.is_some() && i == 0 => Some(Part::Out),
            Some(_) => Some(Part::In),
            None => None,
        };
        let trans = edit.as_ref().and_then(|e| transition(s, &q, e));
        for (i, (c, pic)) in places.iter().copied().zip(&v.pictures).enumerate() {
            let mut body = c;
            let cap = body.cut_t(20.0);
            let f = Side::fit_px(body, size, k, PAD);
            let pr = rect(f[0] / k, f[1] / k, f[2] / k, f[3] / k);
            ui.draw.rect(pr, th.bg_black);
            let fresh = self.made[i].as_ref().is_some_and(|m| Arc::ptr_eq(&m.0, &s.f.p) && m.1 == *pic);
            if !fresh {
                self.made[i] = one_frame(&s.f.p, &q, pic.clip, pic.src).map(|(p, id)| (s.f.p.clone(), pic.clone(), p, id));
            }
            if let Some((_, _, p, id)) = &self.made[i] {
                let want = Want::Frame { project: p.clone(), seq: *id, t: Time::ZERO, w: f[2] as u32, h: f[3] as u32, only: None, ungraded: s.toggles.bypass, key: None, draft: true };
                if let (Some(d), _) = r.get(SLOT + i as u32, want) {
                    if let Some(shot) = &d.shot {
                        self.painters[i].draw(ui, shot, None, base, pr, c);
                    }
                }
            }
            let name = s.seq().and_then(|q| q.clip(pic.clip)).map(|c| c.name.clone()).unwrap_or_default();
            let cr = cap.inset2(8.0, 0.0);
            let tw = ui.draw.text.width(&pic.caption, N11).ceil();
            ui.draw.text_in(rect(cr.r() - tw, cr.y, tw, cr.h), &pic.caption, N11, th.text_1, Align::Right);
            let on = part(i).zip(edit.as_ref()).is_some_and(|(p, e)| chosen(s, e, p));
            ui.draw.text_elided(rect(cr.x, cr.y, (cr.w - tw - 8.0).max(0.0), cr.h), &name, T10, if on { th.text_1 } else { th.text_2 }, Align::Left, Elide::Middle);
            // how far through the transition the picture is
            if let (Some(x), Some(p)) = (&trans, part(i)) {
                let at = if p == Part::Out { x.cut - q.rate.frame_dur() } else { x.cut };
                if at >= x.from && at < x.to {
                    let share = x.course.at(((at - x.from).secs() / x.dur.secs().max(1e-9)) as f32).clamp(0.0, 1.0);
                    let words = format!("{}  {:.0} %", trans_name(x), share * 100.0);
                    let plate = ui.plate(pr.x + 4.0, pr.b() - 22.0, &words, T10);
                    ui.node(Wid::NONE, ("trim_transition", i), plate, Role::Text, trans_name(x), |n| {
                        n.value(words.clone());
                    });
                }
            }
            if let (Some(p), Some(e)) = (part(i), &edit) {
                let id = ui.make_id(("trim_picture", p.key()));
                let o = ui.interact(body, id, Sense::PART | Sense::DRAG);
                self.handle(ui, s, &q, e, p, &o);
                if on || o.hovered {
                    ui.draw.stroke(pr.inset2(-1.0, -1.0), 0.0, 1.0, if on { th.sel_edge } else { th.line_strong });
                }
            }
            ui.node(Wid::NONE, ("trim", i), c, Role::Group, &name, |n| {
                n.value(pic.caption.clone());
            });
        }
        // between two pictures both sides are held
        if let (Some(e), [a, b, ..]) = (edit.as_ref().filter(|e| e.left.is_some() && e.right.is_some()), &places[..]) {
            if a.y == b.y {
                let seam = rect(a.r() - 4.0, a.y + 20.0, b.x - a.r() + 8.0, a.h - 20.0);
                let id = ui.make_id(("trim_picture", "both"));
                let o = ui.interact(seam, id, Sense::PART | Sense::DRAG);
                self.handle(ui, s, &q, e, Part::Both, &o);
                if o.hovered || chosen(s, e, Part::Both) {
                    ui.draw.rect(rect(seam.cx() - 0.5, seam.y, 1.0, seam.h), if o.dragging { th.accent } else { th.sel_edge });
                }
                ui.node(id, "both", seam, Role::Slider, tr("trim.both").text, |_| {});
            }
        }
        // how far, on a plate between the pictures
        let delta = self.pull.as_ref().map_or(v.delta, |p| p.applied);
        let d = format!("{}{}", if delta < 0 { "−" } else { "+" }, delta.abs());
        let w = ui.draw.text.width(&d, N11).ceil() + 12.0;
        let b = ui.draw.snap_rect(rect(area.cx() - w * 0.5, area.b() - 26.0, w, 18.0));
        ui.draw.rrect(b, R2, th.plate_drag);
        ui.draw.text_in(b, &d, N11, th.text_1, Align::Center);
        Shown::Pictures
    }
    /// The film of both sides and the buttons.
    fn foot(&mut self, ui: &mut Ui, s: &mut Session, q: &SequenceRef, e: &TrimEdit, area: Rect) {
        let mut a = area;
        a.cut_t(6.0);
        let strips = a.cut_t(STRIP);
        a.cut_t(6.0);
        let bar = a.cut_t(BAR);
        let parts: Vec<(Part, Id)> = [(Part::Out, e.left), (Part::In, e.right)].into_iter().filter_map(|(p, c)| Some((p, c?))).collect();
        let n = parts.len().max(1) as f32;
        let w = ((strips.w - 8.0 * (n - 1.0)) / n).floor();
        let trans = transition(s, q, e);
        for (i, (p, clip)) in parts.iter().enumerate() {
            let r = rect(strips.x + i as f32 * (w + 8.0), strips.y, w, strips.h);
            self.film(ui, s, q, e, *p, *clip, trans.as_ref(), r.inset2(8.0, 0.0));
        }
        // −5 −1 loop +1 +5 in the middle
        let (bw, gap) = (44.0, 6.0);
        let x0 = (bar.cx() - (bw * 5.0 + gap * 4.0) * 0.5).round();
        let at = |i: usize| rect(x0 + i as f32 * (bw + gap), bar.y + 2.0, bw, BAR - 4.0);
        for (i, id, words) in [(0, "trim.backFive", "−5"), (1, "object.nudgeBackFine", "−1"), (3, "object.nudgeForwardFine", "+1"), (4, "trim.forwardFive", "+5")] {
            Button::cmd(id).short(words).small().at(at(i)).show(ui);
        }
        IconButton::cmd("play.loopEdit").at(at(2)).show(ui);
    }
    /// The frames around the cut of one clip: what is used, what else there is of its media, and the transition over both.
    #[allow(clippy::too_many_arguments)]
    fn film(&mut self, ui: &mut Ui, s: &mut Session, q: &SequenceRef, e: &TrimEdit, p: Part, clip: Id, trans: Option<&Trans>, r: Rect) {
        let th = ui.theme;
        let Some(c) = q.clip(clip).cloned() else { return };
        let rate = q.rate;
        let now = if p == Part::Out { c.end() } else { c.start };
        // while it is pulled the film stays and the edge goes with the hand
        let zero = rate.to_frame_round(self.pull.as_ref().map_or(now, |x| x.cut));
        let mid = r.cx().round();
        let x = |f: i64| mid + (f - zero) as f32 * FRAME;
        ui.draw.rrect(r, R2, th.bg_well);
        ui.draw.push_clip(r);
        let (head, tail) = (pn_model::edit::handle_head(&s.f.p, &c), pn_model::edit::handle_tail(&s.f.p, &c));
        let far = Time::from_secs(3600.0);
        let has = (rate.to_frame_round(c.start - head.min(far)), rate.to_frame_round(c.end() + tail.min(far)));
        let uses = (rate.to_frame_round(c.start), rate.to_frame_round(c.end()));
        let aspect = q.width.max(1) as f32 / q.height.max(1) as f32;
        let step = ((STRIP * aspect / FRAME).floor() as i64).max(1);
        let px = ((STRIP * ui.draw.scale) as u32).next_multiple_of(18);
        let n = (r.w * 0.5 / (FRAME * step as f32)).ceil() as i64 + 1;
        for i in -n..n {
            let f = zero + i * step;
            let b = rect(x(f), r.y, FRAME * step as f32, r.h);
            if b.r() < r.x || b.x > r.r() || f + step <= has.0 || f >= has.1 {
                continue;
            }
            let at = f.clamp(has.0, has.1 - 1);
            if let Some(tex) = picture(s, q, &c, rate.from_frame(at), px) {
                let whole = rect(b.x, b.y, STRIP * aspect, b.h);
                ui.draw.push_clip(b);
                ui.draw.image(whole, &tex, &ImageOpts { opaque: true, ..Default::default() });
                ui.draw.pop_clip();
            }
            ui.draw.rect(rect(b.x, b.y, ui.draw.hair(), b.h), th.bg_app);
        }
        // what is not used, and where there is nothing
        let dim = Color::black(0.6);
        for (a, b) in [(has.0, uses.0), (uses.1, has.1)] {
            if b > a {
                let d = rect(x(a), r.y, (b - a) as f32 * FRAME, r.h).intersect(&r);
                ui.draw.rect(d, dim);
            }
        }
        if let Some(t) = trans {
            let (a, b) = (x(rate.to_frame_round(t.from)), x(rate.to_frame_round(t.to)));
            let tr = rect(a, r.y, b - a, r.h);
            bow(ui, tr, t, false);
            ui.draw.stroke(tr, 0.0, ui.draw.hair(), th.text_2);
            if tr.w >= 64.0 {
                ui.draw.text_elided(rect(tr.x + 4.0, tr.y + 2.0, tr.w - 8.0, 12.0), trans_name(t), T10, th.text_1, Align::Left, Elide::End);
            }
            ui.node(Wid::NONE, ("trim_film_transition", p.key()), tr.intersect(&r), Role::Text, trans_name(t), |n| {
                n.value(format!("{}", rate.to_frame_round(t.dur)));
            });
        }
        let id = ui.make_id(("film", p.key()));
        let o = ui.interact(r, id, Sense::PART | Sense::DRAG);
        let live = self.pull.as_ref().is_some_and(|x| x.part == p || x.part == Part::Both);
        let on = chosen(s, e, p) || chosen(s, e, Part::Both);
        // the edge: a bracket towards its clip
        let ex = x(rate.to_frame_round(now));
        let ink = if live { th.accent } else if on { th.sel_edge } else { th.text_2 };
        ui.draw.rect(rect(ex - 1.0, r.y, 2.0, r.h), ink);
        let leg = if p == Part::Out { ex - 6.0 } else { ex };
        for y in [r.y, r.b() - 2.0] {
            ui.draw.rect(rect(leg, y, 6.0, 2.0), ink);
        }
        ui.draw.pop_clip();
        ui.node(id, ("film", p.key()), r, Role::Slider, tr(if p == Part::Out { "trim.out" } else { "trim.in" }).text, |n| {
            n.value(rate.timecode(rate.to_frame_round(now + q.start_tc), q.drop_frame));
            n.flag(Flags::SELECTED, on);
        });
        self.handle(ui, s, q, e, p, &o);
    }
    /// A click chooses the edge, a drag trims it: the same commands as of the edge on the timeline.
    fn handle(&mut self, ui: &mut Ui, s: &mut Session, q: &SequenceRef, e: &TrimEdit, p: Part, o: &Response) {
        if o.hovered || o.dragging {
            ui.cursor(Cursor::ResizeH);
            ui.set_hint(tr(if p == Part::Both { "trim.hint_roll" } else { "trim.hint" }).text);
        }
        if o.clicked {
            choose(s, e, p);
        }
        if o.drag_started && o.button == MouseButton::Left && self.pull.is_none() {
            choose(s, e, p);
            let ripple = p != Part::Both && ui.quasimode("trim.ripple");
            if ripple {
                ui.use_quasimode();
            }
            let of = if p == Part::Out { e.left } else { e.right.or(e.left) };
            let name = of.and_then(|i| q.clip(i)).map(|c| c.name.clone()).unwrap_or_default();
            let verb = tr(if p == Part::Both { "tl.roll" } else if ripple { "tl.ripple" } else { "tl.trim" });
            self.pull = Some(Pull {
                part: p,
                edit: e.clone(),
                cut: cut(q, e),
                frames: ((o.total.x - o.delta.x) / FRAME) as f64,
                ripple,
                began: false,
                sent: None,
                asked: 0,
                applied: 0,
                err: None,
                out: Value::Null,
                label: format!("{verb} · {name}"),
            });
        }
        if !(o.dragging || o.drag_ended) || self.pull.as_ref().is_none_or(|x| x.part != p) {
            return;
        }
        let Some(mut x) = self.pull.take() else { return };
        if ui.input.take(Mods::NONE, Key::Escape) {
            ui.release();
            if x.began {
                let _ = s.drag(EditPhase::Cancel, "", "trim", Value::Null);
            }
            return;
        }
        let fine = if grammar::careful(mods(ui)) { grammar::FINE } else { 1.0 };
        x.frames += (o.delta.x * fine / FRAME) as f64;
        x.asked = x.frames.round() as i64;
        x.pass(s, linked(ui, s));
        if o.drag_ended {
            if x.began {
                let done = match x.sent.clone().filter(|_| x.err.is_none()) {
                    Some(a) => s.drag_out(EditPhase::End, "", "trim", a).map(drop),
                    None => s.drag(EditPhase::Cancel, "", "trim", Value::Null),
                };
                if let Err(e) = done {
                    ui.set_hint(&e);
                }
            }
            return;
        }
        let (text, warn) = x.words(q.rate);
        ui.drag_plate(&text, warn);
        ui.repaint();
        self.pull = Some(x);
    }
    /// A drag whose edit has gone ends as it stands.
    fn lost(&mut self, s: &mut Session) {
        if let Some(x) = self.pull.take().filter(|x| x.began) {
            let _ = s.drag(EditPhase::Cancel, "", "trim", x.sent.unwrap_or_default());
        }
    }
    fn forget(&mut self, r: &Renders) {
        for i in 0..std::mem::take(&mut self.used) {
            r.clear(SLOT + i as u32);
        }
        self.made.clear();
    }
}

impl Pull {
    /// The command that the drag is now; None: nothing is asked.
    fn args(&self, s: &Session, linked: bool) -> Option<Value> {
        if self.asked == 0 {
            return None;
        }
        let delta = format!("{}f", self.asked);
        let one = |clip: Id, edge: Edge| {
            let op = if self.ripple { "ripple" } else { "resize" };
            in_sync(s, json!({"op": op, "clip": format!("clip:{clip}"), "edge": edge.id(), "delta": delta, "linked": linked, "overwrite": !self.ripple}), self.ripple)
        };
        match self.part {
            Part::Out => Some(one(self.edit.left?, Edge::Tail)),
            Part::In => Some(one(self.edit.right?, Edge::Head)),
            Part::Both => Some(json!({"op": "roll", "clip": format!("clip:{}", self.edit.right?), "edge": "head", "delta": delta, "linked": linked})),
        }
    }
    fn pass(&mut self, s: &mut Session, linked: bool) {
        let rest = |s: &mut Session| {
            let doc = s.app.engine.doc.clone();
            let _ = doc.gesture(|_| Ok(()));
            let p = doc.snapshot();
            (s.f.seq, s.f.p) = (p.active().cloned(), p);
        };
        let Some(a) = self.args(s, linked) else {
            if self.began {
                rest(s);
            }
            (self.sent, self.err, self.applied, self.out) = (None, None, 0, Value::Null);
            return;
        };
        if self.sent.as_ref() == Some(&a) {
            return;
        }
        let phase = if self.began { EditPhase::Change } else { EditPhase::Begin };
        self.began = true;
        match s.drag_out(phase, &self.label, "trim", a.clone()) {
            Ok(o) => {
                self.applied = o.json["applied_f"].as_i64().unwrap_or(self.asked);
                (self.err, self.out) = (None, o.json);
            }
            Err(e) => {
                rest(s);
                (self.err, self.applied) = (Some(e), 0);
            }
        }
        self.sent = Some(a);
    }
    fn words(&self, rate: FrameRate) -> (String, bool) {
        if let Some(e) = &self.err {
            return (e.clone(), true);
        }
        let mut text = delta_text(rate, self.applied);
        let kept = crate::timeline::kept(&self.out);
        if !kept.is_empty() {
            text = format!("{text}  {kept}");
        }
        let short = (self.asked - self.applied).abs();
        if short > 0 {
            text = format!("{text}  {}", trf("tl.no_media", &[("n", &short.to_string())]));
        }
        (text, short > 0)
    }
}
/// Where the edit is.
fn cut(q: &Sequence, e: &TrimEdit) -> Time {
    let at = e.right.and_then(|i| q.clip(i)).map(|c| c.start);
    at.or_else(|| e.left.and_then(|i| q.clip(i)).map(|c| c.end())).unwrap_or_default()
}
fn edges(e: &TrimEdit, p: Part) -> Vec<Obj> {
    let (l, r) = (e.left.map(|c| Obj::Cut(c, Edge::Tail)), e.right.map(|c| Obj::Cut(c, Edge::Head)));
    match p {
        Part::Out => l.into_iter().collect(),
        Part::In => r.into_iter().collect(),
        Part::Both => l.into_iter().chain(r).collect(),
    }
}
fn chosen(s: &Session, e: &TrimEdit, p: Part) -> bool {
    let (l, r) = (edges(e, Part::Out), edges(e, Part::In));
    let on = |v: &[Obj]| !v.is_empty() && v.iter().all(|o| s.sel.contains(o));
    match p {
        Part::Out => on(&l) && !on(&r),
        Part::In => on(&r) && !on(&l),
        Part::Both => on(&l) && on(&r),
    }
}
fn choose(s: &mut Session, e: &TrimEdit, p: Part) {
    let v = edges(e, p);
    let Some(first) = v.first().cloned() else { return };
    s.sel.set(v);
    s.sel.lead = Some(first);
    s.sub.clear();
    s.held = true;
}
fn transition(s: &Session, q: &Sequence, e: &TrimEdit) -> Option<Trans> {
    if let Some((t, i, _)) = e.right.and_then(|c| q.find(c)) {
        return Trans::of(&s.f.p, t, i, Edge::Head);
    }
    let (t, i, _) = q.find(e.left?)?;
    Trans::of(&s.f.p, t, i, Edge::Tail)
}
fn trans_name(x: &Trans) -> &str {
    schemas::transition(&x.kind).map(schema_name).unwrap_or(&x.kind)
}
/// A frame of a clip for the film, also of what it does not use of its media.
fn picture(s: &Session, q: &SequenceRef, c: &ClipRef, at: Time, px: u32) -> Option<pn_gpu::Tex> {
    let thumbs = &s.app.engine.thumbs;
    match s.f.p.media_item(c.media).filter(|m| c.kind == ClipKind::Media && m.info.has_video()) {
        Some(m) => thumbs.media_exactly(&s.f.p, m, c.grade.as_ref(), c.source_time(at).max(Time::ZERO), px, Prio::Visible),
        None if at >= c.start && at < c.end() => thumbs.timeline(crate::stamp::clip(s, c.id)?, &s.f.p, q, at, Some(c.id), px, Prio::Visible),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_pictures_stand_beside_each_other_and_four_in_a_square() {
        let a = rect(0.0, 0.0, 800.0, 400.0);
        let two = cells(a, 2, 16.0 / 9.0);
        assert_eq!(two[0].y, two[1].y);
        assert!(two[1].x > two[0].x);
        let four = cells(rect(0.0, 0.0, 800.0, 500.0), 4, 16.0 / 9.0);
        assert_eq!((four[0].y, four[1].y), (0.0, 0.0));
        assert!(four[2].y > 0.0 && four[2].x == 0.0);
        for (i, c) in four.iter().enumerate() {
            for d in &four[i + 1..] {
                assert!(c.intersect(d).is_empty());
            }
        }
    }
    #[test]
    fn a_frame_of_a_clip_stands_alone() {
        let mut p = Project::default();
        let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), start: Time::from_secs(5.0), dur: Time::from_secs(2.0), ..Default::default() };
        let cid = c.id;
        let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
        let q = Sequence { width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() };
        let (x, id) = one_frame(&Arc::new(p), &q, cid, Time::from_secs(0.5)).unwrap();
        let s = x.seq(id).unwrap();
        assert_eq!((s.width, s.video.len(), s.video[0].clips.len()), (64, 1, 1));
        let k = &s.video[0].clips[0];
        assert_eq!((k.start, k.key_origin), (Time::ZERO, Time::from_secs(0.5)));
    }
}
