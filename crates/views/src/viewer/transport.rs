//! Transport (C-34), scrub bar (GT-8), timecode (C-52), jog and shuttle (C-51), speed and a small level meter.
use crate::session::{Axis, Page, Session};
pub use crate::verbs::time::player;
use crate::verbs::time::{marks, set_marks};
use pn_base::*;
use pn_model::{Sequence, SequenceRef};
use pn_ui::core::Id;
use pn_ui::prelude::*;

pub const HEIGHT: f32 = dim::TOOL;
const SCRUB: f32 = 8.0;
const BTN: f32 = 28.0;
const GAP: f32 = 2.0;
/// Press and hold on a step button.
const REPEAT_AFTER: f32 = 0.4;
const REPEAT_EVERY: f64 = 1.0 / 12.0;

#[derive(Default)]
pub struct Bar {
    levels: [Ballistics; 2],
    hold: Option<(Id, f64)>,
    scroll: f32,
    ear: Option<Ear>,
    /// Speed before the shuttle was taken.
    shuttling: bool,
}
/// In, out or the band between them being dragged.
#[derive(Clone, Copy)]
struct Ear {
    axis: Axis,
    which: u8,
    start: (i64, i64),
    acc: f64,
    began: bool,
}
pub fn base(q: &Sequence) -> TimeBase {
    TimeBase { rate: q.rate, drop: q.drop_frame, start: q.rate.to_frame(q.start_tc) }
}
/// The timeline of an axis; the source side has one only while something is on it.
pub fn timeline(s: &Session, axis: Axis) -> Option<SequenceRef> {
    let there = axis == Axis::Timeline || s.source.media != 0 || s.skimmed().is_some();
    there.then(|| player(s, axis).sequence()).flatten()
}
/// Put the playhead of an axis somewhere by hand.
pub fn place(s: &mut Session, axis: Axis, t: Time, scrub: bool) {
    if axis == Axis::Timeline { s.place_playhead(t, scrub) } else { player(s, axis).seek(t, scrub) }
}
/// Make the axis the driven one (G-03 d): pressing the source's axis selects its media item.
pub fn drive(s: &mut Session, axis: Axis) {
    if axis != Axis::Source || s.axis() == Axis::Source || s.source.media == 0 {
        return;
    }
    let of = match &s.source.reel {
        Some(r) => Some(crate::Obj::Bin(r.bin)),
        None => s.source.file.is_none().then_some(crate::Obj::Media(s.source.media)),
    };
    if let Some(o) = of {
        s.sel.replace(o);
        s.held = true;
    }
}
impl Bar {
    /// `split` = x of the gap between source and program (Beside).
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, r: Rect, split: Option<f32>) {
        let t = ui.theme;
        let r = ui.draw.snap_rect(r);
        ui.draw.rect(r, t.bg_panel);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(r.x, r.y, r.w, hair), t.bg_app);
        let axis = s.axis();
        let mut row = r;
        let strip = row.cut_t(SCRUB);
        match split {
            Some(x) => {
                self.scrub(ui, s, Axis::Source, rect(strip.x, strip.y, x - 4.0 - strip.x, strip.h), axis == Axis::Source);
                self.scrub(ui, s, Axis::Timeline, rect(x + 4.0, strip.y, strip.r() - x - 4.0, strip.h), axis == Axis::Timeline);
            }
            // wherever no other axis of what the viewer shows is visible; its place is always kept
            None if s.viewer_axis() == Axis::Source || s.page == Page::Media => self.scrub(ui, s, s.viewer_axis(), strip, s.viewer_axis() == axis),
            None => {}
        }
        ui.scope("transport", |ui| self.row(ui, s, axis, row));
    }
    fn row(&mut self, ui: &mut Ui, s: &mut Session, axis: Axis, r: Rect) {
        let t = ui.theme;
        let w = r.w;
        let pb = player(s, axis);
        let seq = pb.sequence();
        // two-finger scrolling over the bar jogs
        let sid = ui.id_of("scroll");
        let so = ui.interact(r, sid, Sense::SCROLL.with(Sense::THROUGH));
        if so.scroll.x != 0.0 {
            self.scroll -= so.scroll.x;
            let n = (self.scroll / 8.0).trunc();
            self.scroll -= n * 8.0;
            jog(ui, &pb, n as i64);
        }
        // ---------------------------------------------------------------- timecode
        let big = w >= 480.0;
        let font = if big { N18 } else { N13 };
        let tw = ui.draw.text.width("−00:00:00:00", font).ceil() + 8.0;
        let tr_ = rect(r.x + 6.0, r.cy() - font.lh.max(20.0) * 0.5, tw, font.lh.max(20.0));
        let tid = ui.id_of("timecode");
        for (cmd, first) in [("go.timecode", ""), ("go.timecodePlus", "+"), ("go.timecodeMinus", "−")] {
            if ui.command(cmd) {
                Timecode::open(ui, tid, first);
            }
        }
        let mut left = tr_.r();
        if let Some(q) = &seq {
            let last = (q.frame_count() - 1).max(0);
            let mut f = q.rate.to_frame(pb.position());
            let name = tr("viewer.timecode");
            let o = Timecode::new(Caption::keyed("timecode", name.text), base(q)).font(font).range(0, last.max(f)).driven(true).at(tr_).show(ui, &mut f);
            if o.changed {
                if o.began && axis == Axis::Timeline {
                    s.push_back();
                }
                place(s, axis, q.rate.from_frame(f), true);
            }
        } else {
            ui.draw.text_in(tr_.inset2(4.0, 0.0), "--:--:--:--", font, t.text_4, Align::Left);
        }
        let st = pb.state();
        let mut taken = vec![tr_];
        if w >= 560.0 {
            // speed, when it is not one
            let sr = rect(left + 4.0, r.y, 44.0, r.h);
            if st.playing && (st.speed != 1.0 || st.review) {
                // (a fast review has the speed of the clip it is in)
                let v = format!("{}{}{}×", if st.review { "» " } else { "" }, if st.speed < 0.0 { "−" } else { "" }, num(st.speed.abs()));
                ui.draw.text_in(sr, &v, N11, t.text_2, Align::Left);
                ui.node(Id::NONE, "speed", sr, Role::Text, &v, |_| {});
            }
            left = sr.r();
        }
        // ---------------------------------------------------------------- right side
        let mut x = r.r() - 10.0;
        let has = seq.is_some();
        if w >= 480.0 {
            if let Some(q) = &seq {
                let (i, o) = marks(s, axis);
                let d = match (i, o) {
                    (None, None) => q.duration(),
                    (i, o) => o.unwrap_or(q.duration()) - i.unwrap_or(Time::ZERO),
                };
                let v = q.rate.timecode(q.rate.to_frame_round(d), false);
                let dw = ui.draw.text.width("00:00:00:00", N11).ceil();
                let dr = rect(x - dw, r.y, dw, r.h);
                ui.draw.text_in(dr, &v, N11, if i.is_some() || o.is_some() { t.text_1 } else { t.text_2 }, Align::Right);
                ui.node(Id::NONE, "duration", dr, Role::Text, tr("viewer.duration").text, |n| {
                    n.value(v.clone());
                });
                taken.push(dr);
                x = dr.x - 8.0;
            }
        }
        if w >= 322.0 {
            self.button(ui, "mark.out", rect(x - BTN, r.y, BTN, r.h), "mark_out", 16.0, false, false);
            self.button(ui, "mark.in", rect(x - 2.0 * BTN - GAP, r.y, BTN, r.h), "mark_in", 16.0, false, false);
            taken.push(rect(x - 2.0 * BTN - GAP, r.y, 2.0 * BTN + GAP, r.h));
            x -= 2.0 * BTN + GAP + 10.0;
        }
        if w >= 560.0 {
            let m = rect(x - 9.0, r.cy() - 10.0, 9.0, 20.0);
            self.meter(ui, s, m);
            taken.push(m);
            x -= 9.0 + 12.0;
        }
        self.controls(ui, s, axis, r, left, x, has && axis == Axis::Source, &mut taken);
        let apart = |(i, a): (usize, &Rect)| taken[i + 1..].iter().all(|b| a.r() <= b.x + 0.5 || b.r() <= a.x + 0.5);
        debug_assert!(w < 240.0 || taken.iter().enumerate().all(apart), "transport {w}: {taken:?}");
    }
    /// Buttons between `left` and `right`, with jog and shuttle for a `source`.
    #[allow(clippy::too_many_arguments)]
    fn controls(&mut self, ui: &mut Ui, s: &mut Session, axis: Axis, r: Rect, left: f32, right: f32, source: bool, taken: &mut Vec<Rect>) {
        let pb = player(s, axis);
        let st = pb.state();
        // what there is room for between the timecode and the marks (C-34); jog and shuttle come before the less used buttons
        const ALL: &[&str] = &["go.start", "selection.prev", "step.back", "play.reverse", "play.toggle", "step.forward", "selection.next", "go.end"];
        const ONWARD: &[&str] = &["go.start", "selection.prev", "step.back", "play.toggle", "step.forward", "selection.next", "go.end"];
        const FEW: &[&str] = &["selection.prev", "step.back", "play.toggle", "step.forward", "selection.next"];
        const SETS: [(&[&str], bool); 5] = [(ALL, true), (ALL, false), (ONWARD, false), (FEW, false), (&["play.toggle"], false)];
        let full = |(set, looped): (&[&str], bool)| set.len() as f32 * (BTN + GAP) - GAP + if looped { 12.0 + BTN } else { 0.0 };
        let room = right - 4.0 - (left + 8.0);
        let strips = if source && full(SETS[3]) + 2.0 * (96.0 + 12.0) <= room { 96.0 + 12.0 } else { 0.0 };
        let source = strips > 0.0;
        let (set, looped) = SETS.into_iter().find(|x| full(*x) + 2.0 * strips <= room).unwrap_or(SETS[4]);
        let full = full((set, looped));
        let (lo, hi) = (left + 8.0 + strips, right - 4.0 - strips);
        let mut bx = r.cx() - full * 0.5;
        if bx < lo || bx + full > hi {
            bx = ((lo + hi - full) * 0.5).max(lo);
        }
        let bx = ui.draw.snap(bx);
        if source {
            let sr = rect(bx - 12.0 - 96.0, r.cy() - 9.0, 96.0, 18.0);
            taken.push(sr);
            let (v, _) = Shuttle::new(tr("viewer.shuttle")).at(sr).show(ui);
            match v {
                Some((speed, EditPhase::Begin | EditPhase::Change)) => {
                    self.shuttling = true;
                    if speed.abs() < 0.05 {
                        pb.pause()
                    } else if (pb.state().speed - speed as f64).abs() > 0.05 * speed.abs() as f64 || !pb.is_playing() {
                        pb.play(speed as f64)
                    }
                }
                Some(_) if std::mem::take(&mut self.shuttling) => pb.pause(),
                _ => {}
            }
            let jr = rect(bx + full + 12.0, r.cy() - 9.0, 96.0, 18.0);
            taken.push(jr);
            let (n, _) = Jog::new(tr("viewer.jog")).at(jr).show(ui);
            jog(ui, &pb, n);
        }
        taken.push(rect(bx, r.y, full, r.h));
        let mut cx = bx;
        for id in set {
            let b = rect(cx, r.y, BTN, r.h);
            cx += BTN + GAP;
            let (icon, size, on) = match *id {
                "play.toggle" if st.playing && st.speed > 0.0 => ("pause", 20.0, true),
                "play.toggle" => ("play", 20.0, false),
                "play.reverse" if st.playing && st.speed < 0.0 => ("pause", 16.0, true),
                "selection.prev" => ("prev_edit", 16.0, false),
                "selection.next" => ("next_edit", 16.0, false),
                id => (ui.cmds.get(id).map_or("", |d| d.icon), 16.0, false),
            };
            let repeat = matches!(*id, "step.back" | "step.forward");
            self.button(ui, id, b, icon, size, on, repeat);
            if *id == "play.toggle" {
                ui.accept_first_click(b);
            }
        }
        if looped {
            let on = s.toggles.looping;
            self.button(ui, "play.loop", rect(cx - GAP + 12.0, r.y, BTN, r.h), "loop", 16.0, on, false);
        }
    }
    /// 28 pt button that runs a command; step buttons act on press and repeat while held.
    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, ui: &mut Ui, cmd: &'static str, r: Rect, icon: &str, size: f32, on: bool, repeat: bool) {
        let t = ui.theme;
        let r = ui.draw.snap_rect(rect(r.x, r.cy() - 14.0, r.w, r.h.min(28.0)));
        let id = ui.make_id(cmd);
        ui.runs(id, cmd);
        let reason = ui.cmds.reason(cmd).map(str::to_string);
        if let Some(x) = &reason {
            ui.push_reason(x);
        }
        let o = ui.interact(r, id, Sense::PART);
        let hv = if o.unavailable { 0.0 } else { ui.hover(id, o.hovered) };
        let down = o.held && o.hovered && !o.unavailable;
        let fill = if o.unavailable {
            Color::CLEAR
        } else if down {
            t.bg_pressed
        } else if on {
            t.bg_on
        } else {
            t.bg_hover.alpha(hv)
        };
        let b = rect(r.x, r.cy() - 13.0, r.w, r.h.min(26.0));
        if fill.a > 0.0 {
            ui.draw.rrect(b, R3, fill);
        }
        let ink = match (o.unavailable, on) {
            (true, _) => t.text_4,
            (_, true) => t.accent.mix(t.accent_hi, hv),
            _ if hv > 0.5 || down => t.text_1,
            _ => t.text_2,
        };
        ui.draw.icon(r, icon, size, ink);
        let (label, sc) = (ui.cmds.label(cmd), ui.cmds.shortcut(cmd));
        ui.tooltip(&o, &label, sc, reason.as_deref());
        ui.node(id, cmd, r, if on { Role::Toggle } else { Role::Button }, &label, |n| {
            n.flag(Flags::CHECKED, on).command = cmd.into();
            n.shortcut = sc.map_or(String::new(), |s| s.label());
            n.icon_only = true;
        });
        if reason.is_some() {
            ui.pop_reason();
        }
        if repeat {
            let now = ui.time();
            if o.pressed {
                self.hold = Some((id, now + REPEAT_AFTER as f64));
                ui.run(cmd);
            } else if o.held && o.hovered {
                if let Some((h, next)) = &mut self.hold {
                    if *h == id && now >= *next {
                        *next = now + REPEAT_EVERY;
                        ui.run(cmd);
                    }
                    ui.repaint();
                }
            } else {
                // a press has run it already; the keyboard has not
                let pressed = self.hold.take_if(|h| h.0 == id && !o.held).is_some();
                if o.clicked && !pressed {
                    ui.run(cmd);
                }
            }
        } else if o.clicked {
            ui.run(cmd);
        }
    }
    fn meter(&mut self, ui: &mut Ui, s: &Session, r: Rect) {
        let m = s.app.engine.sound.meters();
        let db = |v: f32| if v > 1e-5 { 20.0 * v.log10() } else { -100.0 };
        let dt = ui.dt();
        let mut moving = false;
        for (i, l) in self.levels.iter_mut().enumerate() {
            moving |= l.feed(db(m.master.peak[i]), db(m.master.rms[i]), None, m.master.peak[i] >= 1.0, dt);
            l.level.over = false;
        }
        if moving {
            ui.repaint();
        }
        let v = [self.levels[0].level, self.levels[1].level];
        Meter::new(tr("viewer.level"), &v).bar(4.0, 1.0).plain().show(ui, r);
    }
    // ---------------------------------------------------------------- scrub bar
    fn scrub(&mut self, ui: &mut Ui, s: &mut Session, axis: Axis, r: Rect, driven: bool) {
        let t = ui.theme;
        let pb = player(s, axis);
        let Some(q) = timeline(s, axis) else { return };
        let len = q.frame_count().max(1);
        let key = if axis == Axis::Source { "scrub.source" } else { "scrub" };
        let line = ui.draw.snap_rect(rect(r.x + 10.0, r.y, (r.w - 20.0).max(20.0), r.h));
        let v = View { x: 0.0, y: 0.0, zx: line.w as f64 / len as f64, zy: 1.0 };
        let x = |f: i64| v.sx(line, f as f64);
        let id = ui.make_id(key);
        let hit = rect(r.x, r.y, r.w, r.h + 4.0);
        let (i, o) = marks(s, axis);
        let frames = |t: Time| q.rate.to_frame(t);
        let range = (i.is_some() || o.is_some()).then(|| (i.map_or(0, frames), o.map_or(len, frames).min(len)));
        let mut targets: Vec<i64> = q.tracks().flat_map(|t| t.clips.iter()).flat_map(|c| [frames(c.start), frames(c.end())]).collect();
        targets.extend(q.markers.iter().filter(|m| !m.off).map(|m| frames(m.t)));
        targets.extend(range.iter().flat_map(|m| [m.0, m.1]));
        let a = ui.interact(hit, id, Sense::CLICK | Sense::DRAG);
        if a.hovered {
            ui.set_hint(tr("viewer.hint_axis").text);
        }
        if a.pressed {
            drive(s, axis);
            *ui.state::<Time>(id.child("from")) = player(s, axis).position();
        }
        if let Some(k) = axis_drag(ui, &a, line, &v, &targets, base(&q), Some(len)) {
            let t = q.rate.from_frame(k.frame as i64);
            match k.phase {
                // (the last place, in full: what was seen on the way may have been a draft)
                _ if axis == Axis::Timeline => s.scrub(t, if k.phase == EditPhase::End { EditPhase::Change } else { k.phase }),
                EditPhase::Cancel => place(s, axis, *ui.state::<Time>(id.child("from")), false),
                _ => place(s, axis, t, true),
            }
        }
        let menu = || Menu::new().cmds(&["mark.in", "mark.out", "mark.extent", "mark.clear"]).sep().cmds(&["go.in", "go.out", "go.timecode"]).sep().cmds(&["play.inOut", "play.around", "play.loop"]);
        ui.context_menu(&a, menu);
        // what is there
        let hair = ui.draw.hair();
        ui.draw.rect(rect(line.x, line.y + hair, line.w, line.h - hair), t.bg_well);
        if let Some((m0, m1)) = range {
            ui.draw.rect(rect(line.x, line.y + hair, (x(m0) - line.x).max(0.0), line.h - hair), t.bg_app);
            ui.draw.rect(rect(x(m1), line.y + hair, (line.r() - x(m1)).max(0.0), line.h - hair), t.bg_app);
        }
        for m in q.markers.iter().filter(|m| !m.off) {
            let c = LABELS.iter().find(|l| serde_json::to_value(m.color).is_ok_and(|v| v == l.id)).map_or(t.text_2, |l| l.chip(t));
            ui.draw.rect(rect(x(frames(m.t)), line.y + 1.0, 1.0, 4.0), c);
        }
        if let Some(m) = range {
            self.ears(ui, s, axis, line, &v, m, &targets, &q);
        }
        // marks of the sound: a line in its colour
        let (si, so) = crate::verbs::time::sound_marks(s, axis);
        if si.is_some() || so.is_some() {
            let (x0, x1) = (x(si.or(i).map_or(0, frames)), x(so.or(o).map_or(len, frames).min(len)));
            let bar = rect(x0, line.y + hair, (x1 - x0).max(1.0), 2.0);
            ui.draw.rect(bar, CLIP_AUDIO.ink);
            ui.node(Id::NONE, "sound", bar, Role::Image, tr("tl.sound_in").text, |n| {
                n.min_hit = 0.0;
            });
        }
        // playhead
        let f = frames(pb.position());
        let px = ui.draw.snap(x(f.clamp(0, len)));
        let c = if driven { t.accent } else { t.accent_dim };
        ui.draw.push_clip(rect(r.x, r.y, r.w, r.h + 2.0));
        ui.draw.rect(rect(px, line.y + hair, 1.0, line.h - hair), c);
        let p = vec2(px + 0.5, line.cy() + 0.5);
        ui.draw.circle(p, 4.0 + hair, t.bg_app);
        ui.draw.circle(p, 4.0, c);
        let pw = if pb.is_playing() {
            1.0
        } else if a.held {
            3.5
        } else {
            2.0
        };
        ui.draw.slit(p, pw, 6.0, t.bg_app, None);
        ui.draw.pop_clip();
        let val = base(&q).timecode(f);
        let name = tr("viewer.scrub");
        ui.node(id, key, hit, Role::Ruler, name.text, |n| {
            n.value(val);
            n.min_hit = 8.0;
        });
    }
    #[allow(clippy::too_many_arguments)]
    fn ears(&mut self, ui: &mut Ui, s: &mut Session, axis: Axis, r: Rect, v: &View, (a, b): (i64, i64), targets: &[i64], q: &Sequence) {
        let t = ui.theme;
        let (xa, xb) = (v.sx(r, a as f64), v.sx(r, b as f64));
        let band = rect(xa, r.b() - 3.0, (xb - xa).max(0.0), 3.0);
        let parts = [("band", band, 3u8), ("in", rect(xa - 3.0, r.y, 11.0, r.h + 3.0), 1), ("out", rect(xb - 8.0, r.y, 11.0, r.h + 3.0), 2)];
        let names = [tr("viewer.in_to_out"), tr("viewer.in"), tr("viewer.out")];
        let mut live = 0;
        for ((key, pr, which), name) in parts.into_iter().zip(names) {
            let id = ui.make_id((if axis == Axis::Source { "source" } else { "program" }, key));
            let o = ui.interact(pr, id, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::ResizeH);
            if o.drag_started && o.button == MouseButton::Left {
                self.ear = Some(Ear { axis, which, start: (a, b), acc: 0.0, began: false });
            }
            if let Some(mut e) = self.ear.filter(|e| e.axis == axis && e.which == which) {
                live = which;
                let time = |m: (i64, i64)| (Some(q.rate.from_frame(m.0)), Some(q.rate.from_frame(m.1)));
                if ui.input.take(Mods::NONE, Key::Escape) {
                    self.ear = None;
                    ui.release();
                    if e.began {
                        let m = time(e.start);
                        set_marks(s, ui, axis, EditPhase::Cancel, m.0, m.1);
                    }
                } else if !o.held {
                    self.ear = None;
                    if e.began {
                        let m = time((a, b));
                        set_marks(s, ui, axis, EditPhase::End, m.0, m.1);
                    }
                } else {
                    let moved = if o.drag_started { o.total.x } else { o.delta.x };
                    e.acc += moved as f64 * if grammar::careful(ui.input.mods) { grammar::FINE as f64 } else { 1.0 } / v.zx;
                    let stepped = grammar::stepped(ui.input.mods);
                    let land = |f: f64| {
                        let near = targets.iter().copied().filter(|x| ![e.start.0, e.start.1].contains(x)).min_by(|p, q| (*p as f64 - f).abs().total_cmp(&(*q as f64 - f).abs()));
                        if stepped { near.unwrap_or(f.round() as i64) } else { f.round() as i64 }
                    };
                    let len = q.frame_count().max(1);
                    let (s0, s1) = e.start;
                    let m = match which {
                        1 => (land(s0 as f64 + e.acc).clamp(0, s1 - 1), s1),
                        2 => (s0, land(s1 as f64 + e.acc).clamp(s0 + 1, len)),
                        _ => {
                            let n = land(s0 as f64 + e.acc).clamp(0, (len - (s1 - s0)).max(0));
                            (n, n + s1 - s0)
                        }
                    };
                    if m != (a, b) {
                        let phase = if e.began { EditPhase::Change } else { EditPhase::Begin };
                        e.began = true;
                        let x = time(m);
                        set_marks(s, ui, axis, phase, x.0, x.1);
                    }
                    self.ear = Some(e);
                    let tc = base(q).timecode(if which == 2 { m.1 - 1 } else { m.0 });
                    ui.drag_plate(&tc, false);
                }
            }
            let val = base(q).timecode(if which == 2 { b - 1 } else { a });
            ui.node(id, key, pr, Role::Key, name.text, |n| {
                n.value(val);
                n.min_hit = 3.0;
            });
        }
        let c = if live != 0 { t.accent } else { t.text_1 };
        ui.draw.rect(rect(band.x, r.b() - 2.0, band.w, 2.0), if live != 0 { t.accent } else { t.text_3 });
        let hair = ui.draw.hair();
        let (y0, y1) = (r.y + 1.0, r.b());
        ui.draw.poly(&[vec2(xa, y0), vec2(xa, y1), vec2(xa + 6.0, y1)], c, Some((hair, t.bg_app)));
        ui.draw.poly(&[vec2(xb, y0), vec2(xb, y1), vec2(xb - 6.0, y1)], c, Some((hair, t.bg_app)));
    }
}
/// "2", "0.5", "1.25"
fn jog(ui: &mut Ui, pb: &std::sync::Arc<pn_engine::playback::Playback>, n: i64) {
    if n == 0 {
        return;
    }
    let was = pb.position();
    pb.step_frames(n);
    if pb.position() != was {
        ui.moved();
    }
}
fn num(v: f64) -> String {
    let s = format!("{v:.2}");
    pn_ui::i18n::digits(s.trim_end_matches('0').trim_end_matches('.').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speeds_are_short() {
        assert_eq!((num(2.0), num(0.5), num(1.25), num(32.0)), ("2".into(), "0.5".into(), "1.25".into(), "32".into()));
    }
}
