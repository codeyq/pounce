//! The ruler (6.2): an axis with the in and out ears and the markers as objects on it.
use super::drag::{Drag, What, timecode};
use super::geom::Geom;
use super::prelude::*;
use super::snap::{Field, Offer, marker_name};
use serde_json::json;

/// Which of the in/out parts is dragged.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Ear {
    In,
    Out,
    Band,
}
#[derive(Default)]
pub struct RulerState {
    /// The ear in the hand: of the picture's marks, of those of the sound.
    ear: [Option<(Ear, f64, (Option<Time>, Option<Time>), bool)>; 2],
    pub scrubbing: bool,
    /// Edit points, for stepped scrubbing; made when needed.
    targets: (usize, Vec<i64>),
}
pub enum Ask {
    Menu,
    MarkerMenu(Id),
    MarkerOpen(Id),
    Drag(Box<Drag>),
    /// The user scrolled or placed the playhead by hand.
    Placed,
}
impl RulerState {
    fn targets(&mut self, s: &Session, seq: &SequenceRef) -> Vec<i64> {
        let key = crate::number::number(seq);
        if self.targets.0 != key {
            let mut v: Vec<i64> = pn_model::edit::edit_points(seq).into_iter().map(|t| seq.rate.to_frame_round(t)).collect();
            v.extend([seq.mark_in, seq.mark_out].into_iter().flatten().map(|t| seq.rate.to_frame_round(t)));
            self.targets = (key, v);
        }
        let _ = s;
        self.targets.1.clone()
    }
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, live: Option<Id>) -> Vec<Ask> {
        let mut asks = vec![];
        let Some(seq) = s.seq().cloned() else { return asks };
        let t = ui.theme;
        let r = g.ruler;
        let base = g.ax.base(&seq);
        let view = View { x: g.ax.origin, y: 0.0, zx: g.ax.ppf, zy: 1.0 };
        let rate = seq.rate;
        let fr = |x: Time| rate.to_frame_round(x);
        let head = rate.to_frame(s.f.t);
        let targets = if self.scrubbing && grammar::stepped(ui.input.mods) { self.targets(s, &seq) } else { vec![] };
        // signs that would cover each other: markers give way into the label band, and labels to them
        // a marker that was clicked stays under the pointer
        let pointer = r.contains(ui.input.mouse).then_some(ui.input.mouse.x);
        let chosen: Vec<Id> = seq.markers.iter().filter(|m| s.sel.contains(&Obj::Marker(m.id))).map(|m| m.id).collect();
        let places = places(&seq, g, s.f.t, pointer, &chosen);
        let signs: Vec<Rect> = places.iter().filter(|p| p.2).map(|p| rect(p.1 - 5.0, r.y + 1.0, 10.0, 12.0)).collect();
        // the axis; ears and markers lie above it
        let out = Ruler::new("ruler", base, view).signs(&signs).targets(&targets).head(head).range(seq.mark_in.map(fr), seq.mark_out.map(fr)).len((fr(seq.duration()) + 1).max(1)).show(ui, r);
        if let Some(k) = out.seek {
            self.scrubbing = k.phase != EditPhase::End;
            if k.phase == EditPhase::Begin {
                s.push_back();
            }
            let at = rate.from_frame(k.frame.floor().max(0.0) as i64);
            if k.phase != EditPhase::End {
                s.place_playhead(at, true);
            }
            asks.push(Ask::Placed);
        }
        if !ui.input.any_down() {
            self.scrubbing = false;
        }
        if out.menu.is_some() {
            asks.push(Ask::Menu);
        }
        if let Some(f) = out.hover {
            if crate::browser::card::skims(ui, s) && !s.f.playing && f >= 0.0 {
                s.skim = Some(rate.from_frame(f.floor() as i64));
            }
        }
        ui.draw.push_clip(r);
        ui.push_scope("ruler");
        // markers
        for (m, x, crowded) in &places {
            let (m, x, crowded) = (*m, *x, *crowded);
            let end = g.ax.x(m.t + m.dur);
            if end.max(x) < r.x - 8.0 || x > r.r() + 8.0 {
                continue;
            }
            let chip = super::clip::label(m.color).map_or(t.text_3, |l| l.chip(t));
            let o = Obj::Marker(m.id);
            let selected = s.sel.contains(&o);
            if m.dur.0 > 0 && end > x && !m.off {
                ui.draw.rect(rect(x, r.y + 22.0, end - x, 3.0), chip.alpha(0.45).over(t.bg_lane));
            }
            let top = if crowded { r.y + 2.0 } else { r.y + 12.0 };
            ui.marker_sized(x, top, if crowded { 10.0 } else { 13.0 }, &MarkerLook { color: chip, selected, note: !m.note.is_empty(), off: m.off });
            let name = marker_name(&seq, m);
            // the end of a span is its length
            if m.dur.0 > 0 {
                let er = rect(end - 4.0, r.y + 19.0, 8.0, 8.0);
                let eid = ui.id_of(("marker-end", m.id));
                let eo = ui.interact(er, eid, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::ResizeH);
                ui.node(eid, ("marker-end", m.id), er, Role::Key, &name, |n| n.min_hit = 8.0);
                if eo.drag_started {
                    select(s, o.clone());
                    asks.extend(Drag::new(s, g, What::Marker { id: m.id, end: true }, eo.origin).map(|d| Ask::Drag(Box::new(d))));
                }
            }
            let hit = Ui::marker_hit(x, top);
            let id = ui.id_of(("marker", m.id));
            let resp = ui.interact(hit, id, Sense::CLICK | Sense::DRAG);
            let tc = timecode(&seq, m.t);
            ui.node(id, ("marker", m.id), hit, Role::Key, &name, |n| {
                n.value(tc.clone()).flag(Flags::SELECTED, selected);
                n.addr = format!("marker:{}", m.id);
                n.min_hit = 12.0;
            });
            if resp.hovered || live == Some(m.id) {
                let h = ui.draw.hair();
                let (x, y0, y1) = (ui.draw.snap(x), g.video.y, g.audio.b());
                ui.overlay(|ui| ui.draw.rect(rect(x, y0, h, y1 - y0), chip));
                let sub = if m.note.is_empty() { tc.clone() } else { format!("{tc}\n{}", m.note) };
                ui.tooltip(&resp, &name, None, Some(&sub));
                ui.set_hint(&format!("{name} · {}", tr("tl.hint_marker")));
            }
            if resp.clicked {
                match grammar::select_mode(ui.input.mods) {
                    grammar::SelMode::Replace => s.click(o.clone(), Some(m.t)),
                    mode => {
                        let all: Vec<(Time, Id)> = seq.markers.iter().map(|m| (m.t, m.id)).collect();
                        s.sel.click(o.clone(), mode, &|a, b| {
                            let at = |o: &Obj| all.iter().position(|x| *o == Obj::Marker(x.1)).unwrap_or(0);
                            all[at(a).min(at(b))..=at(a).max(at(b))].iter().map(|x| Obj::Marker(x.1)).collect()
                        });
                        s.hold();
                    }
                }
                s.sub.clear();
                if resp.double_clicked {
                    asks.push(Ask::MarkerOpen(m.id));
                }
            }
            if resp.right_clicked {
                if !selected {
                    select(s, o.clone());
                }
                asks.push(Ask::MarkerMenu(m.id));
            }
            if resp.drag_started && resp.button == MouseButton::Left {
                select(s, o);
                asks.extend(Drag::new(s, g, What::Marker { id: m.id, end: false }, resp.origin).map(|d| Ask::Drag(Box::new(d))));
            }
        }
        // in front of the markers, and first under the pointer
        self.ears(ui, s, g, &seq, false);
        self.ears(ui, s, g, &seq, true);
        crate::kept::line(ui, s, r, seq.id, &|f| g.ax.x(rate.from_frame(f)));
        ui.pop_scope();
        ui.draw.pop_clip();
        asks
    }
    /// In and out: right triangles with vertical outer edges, the band between them. Marks of the sound are half as high, in the colour of sound.
    fn ears(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, seq: &SequenceRef, sound: bool) {
        let (a, b) = if sound { (seq.sound_in, seq.sound_out) } else { (seq.mark_in, seq.mark_out) };
        let hand = sound as usize;
        if a.is_none() && b.is_none() {
            self.ear[hand] = None;
            return;
        }
        let t = ui.theme;
        let r = g.ruler;
        let (xa, xb) = (a.map(|t| g.ax.x(t)), b.map(|t| g.ax.x(t)));
        let mut live = None;
        let mut parts: Vec<(Ear, &str, Rect, Tr)> = vec![];
        // where both stand at the same place the upper half is the picture's
        let (y, h) = if sound { (r.y + 20.0, 7.0) } else { (r.y + 13.0, 14.0) };
        if let (Some(x0), Some(x1), false) = (xa, xb, sound) {
            // the end of a marker's span has its own 3 pt above the band
            let ends = crate::marks::all(seq).into_iter().filter(|m| m.dur.0 > 0 && !m.off).map(|m| g.ax.x(m.t + m.dur)).collect::<Vec<_>>();
            let h = if ends.into_iter().any(|x| (x - ui.input.mouse.x).abs() <= 4.0) { 3.0 } else { 6.0 };
            parts.push((Ear::Band, "band", rect(x0, r.b() - h, (x1 - x0).max(0.0), h), tr("tl.in_to_out")));
        }
        if let Some(x) = xa {
            parts.push((Ear::In, if sound { "sound_in" } else { "in" }, rect(x - 2.0, y, 12.0, h), tr(if sound { "tl.sound_in" } else { "tl.in" })));
        }
        if let Some(x) = xb {
            parts.push((Ear::Out, if sound { "sound_out" } else { "out" }, rect(x - 10.0, y, 12.0, h), tr(if sound { "tl.sound_out" } else { "tl.out" })));
        }
        for (which, key, pr, name) in parts {
            let id = ui.id_of(key);
            let o = ui.interact(pr, id, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::ResizeH);
            let at = if which == Ear::Out { b } else { a };
            let tc = at.map(|t| timecode(seq, t)).unwrap_or_default();
            ui.tooltip(&o, name.text, None, Some(&tc));
            ui.node(id, key, pr, Role::Key, name.text, |n| {
                n.value(tc);
                n.min_hit = 6.0;
            });
            if o.drag_started && o.button == MouseButton::Left {
                self.ear[hand] = Some((which, g.ax.frame_at(o.origin.x), (a, b), false));
            }
            if let Some((w, from, old, began)) = self.ear[hand].filter(|e| e.0 == which) {
                live = Some(w);
                let cancel = ui.input.take(Mods::NONE, Key::Escape);
                let (na, nb) = self.moved(ui, s, g, seq, w, from, old);
                let label = match (w, sound) {
                    (Ear::In, false) => tr("tl.in"),
                    (Ear::Out, false) => tr("tl.out"),
                    (Ear::In, true) => tr("tl.sound_in"),
                    (Ear::Out, true) => tr("tl.sound_out"),
                    (Ear::Band, _) => tr("tl.in_to_out"),
                };
                let mut args = json!({"op": "set_range"});
                for (k, v) in [(if sound { "sound_in" } else { "in" }, na), (if sound { "sound_out" } else { "out" }, nb)] {
                    if let Some(v) = v {
                        args[k] = json!(format!("{}f", seq.rate.to_frame_round(v)));
                    }
                }
                if cancel || !o.held {
                    if began {
                        let _ = s.drag(if cancel { EditPhase::Cancel } else { EditPhase::End }, label.text, "timeline", args);
                    }
                    if cancel {
                        ui.release();
                    }
                    self.ear[hand] = None;
                } else if began || (na, nb) != (a, b) {
                    let _ = s.drag(if began { EditPhase::Change } else { EditPhase::Begin }, label.text, "timeline", args);
                    self.ear[hand] = Some((w, from, old, true));
                    let shown = if w == Ear::Out { nb } else { na };
                    ui.drag_plate(&format!("{}  {}", label.text, shown.map(|t| timecode(seq, t)).unwrap_or_default()), false);
                }
            }
        }
        let rest = if sound { CLIP_AUDIO.ink } else { t.text_1 };
        let c = |e: Ear| if live == Some(e) || live == Some(Ear::Band) { t.accent } else { rest };
        let h = ui.draw.hair();
        let (y0, y1) = if sound { (r.y + 20.0, r.y + 25.0) } else { (r.y + 15.0, r.y + 25.0) };
        if let (Some(x0), Some(x1), true) = (xa, xb, sound) {
            ui.draw.rect(rect(x0, r.b() - 6.0, (x1 - x0).max(0.0), 2.0), if live.is_some() { t.accent } else { rest });
        }
        if let (Some(x0), Some(x1), false) = (xa, xb, sound) {
            ui.draw.rect(rect(x0, r.b() - 3.0, (x1 - x0).max(0.0), 3.0), if live.is_some() { t.accent } else { t.text_3 });
        }
        if let Some(x) = xa {
            ui.draw.poly(&[vec2(x, y0), vec2(x, y1), vec2(x + 8.0, y1)], c(Ear::In), Some((h, t.bg_app)));
        }
        if let Some(x) = xb {
            ui.draw.poly(&[vec2(x, y0), vec2(x, y1), vec2(x - 8.0, y1)], c(Ear::Out), Some((h, t.bg_app)));
        }
    }
    fn moved(&self, ui: &Ui, s: &Session, g: &Geom, seq: &Sequence, w: Ear, from: f64, old: (Option<Time>, Option<Time>)) -> (Option<Time>, Option<Time>) {
        let k = if grammar::careful(ui.input.mods) { grammar::FINE as f64 } else { 1.0 };
        let d = Time(((g.ax.frame_at(ui.input.mouse.x) - from) * k * g.ax.fd) as i64);
        let rate = seq.rate;
        let home: Vec<Time> = [old.0, old.1].into_iter().flatten().collect();
        let f = Field { s, seq, g, moving: &|_| false, home: &home, playhead: true, keys: &[] };
        let land = |t: Time| -> Time {
            let o = [Offer { t: t + d }];
            let hit = if grammar::stepped(ui.input.mods) { f.land(&o) } else if s.toggles.snap && !grammar::careful(ui.input.mods) { f.snap(&o, None) } else { None };
            rate.snap((t + d + hit.map_or(Time::ZERO, |h| h.by)).max(Time::ZERO))
        };
        let fd = rate.frame_dur();
        match w {
            Ear::In => {
                let x = old.0.map(land);
                (x.map(|x| old.1.map_or(x, |o| x.min(o - fd))), old.1)
            }
            Ear::Out => {
                let x = old.1.map(land);
                (old.0, x.map(|x| old.0.map_or(x.max(fd), |i| x.max(i + fd))))
            }
            Ear::Band => {
                let (Some(a), Some(b)) = old else { return old };
                let n = land(a);
                (Some(n), Some(n + (b - a)))
            }
        }
    }
}
/// Where markers stand, in the order they are drawn: those near an ear, the playhead or the marker before them in the label band, which is smaller.
/// Where markers stand, and whether they give way upwards. A chosen one under the pointer does not give way to the playhead: a click on it puts the
/// playhead there, and the second click of a double-click finds it where the first one did.
fn places<'a>(seq: &'a Sequence, g: &Geom, head: Time, pointer: Option<f32>, chosen: &[Id]) -> Vec<(&'a Marker, f32, bool)> {
    let marks: Vec<f32> = [seq.mark_in, seq.mark_out].into_iter().flatten().map(|t| g.ax.x(t)).collect();
    let head = g.ax.x(seq.rate.snap_down(head));
    let mut order: Vec<usize> = (0..seq.markers.len()).collect();
    order.sort_by_key(|i| seq.markers[*i].t);
    let (mut low, mut high) = (f32::MIN, f32::MIN);
    let mut up = vec![false; seq.markers.len()];
    for i in order {
        let x = g.ax.x(seq.markers[i].t);
        let held = pointer.is_some_and(|p| (p - x).abs() < 7.0) && chosen.contains(&seq.markers[i].id);
        let beside = marks.iter().any(|y| (x - y).abs() < 10.0) || (x - head).abs() < 10.0 && !held;
        up[i] = beside || x - low < 10.0 && x - high >= 9.0;
        if up[i] {
            high = x;
        } else {
            low = x;
        }
    }
    seq.markers.iter().zip(up).map(|(m, up)| (m, g.ax.x(m.t), up)).collect()
}
/// Drags select without moving the playhead (G-19).
pub fn select(s: &mut Session, o: Obj) {
    if !s.sel.contains(&o) {
        s.held = o.kind() != Kind::Clip;
        s.sel.replace(o);
    }
    // what was pressed is the subject, not a part of it that was worked on before
    s.sub.clear();
}
