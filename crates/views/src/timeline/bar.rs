//! Edit bar (4.6 ED5): the timecode, commands with their names, zoom and track height. No tools.
use super::Timeline;
use super::geom::{Geom, HEIGHTS, PPF_MAX};
use super::nav::{fit_scale, zoom_to};
use super::prelude::*;

const ALL: [&str; 11] =
    ["cut.split", "place.insert", "place.overwrite", "place.replace", "place.onTop", "place.append", "transition.add", "title.add", "subtitle.add", "marker.add", "clip.link"];
/// Those that stand in the bar whatever its width.
const FIRST: usize = 3;
const GAP: f32 = 2.0;
const H: f32 = 22.0;
const PAD: f32 = 8.0;

#[derive(Default)]
pub struct Bar {
    /// Zoom before a drag of the slider.
    from: Option<(Time, f64)>,
    /// Position of the thumb that the pointer asks for.
    acc: f32,
}
fn width(ui: &mut Ui, id: &str) -> f32 {
    let l = ui.cmds.label(id);
    (ui.draw.text.width(&l, T11.weight(500)).ceil() + 16.0 + 6.0 + 2.0 * PAD).ceil()
}
/// Which commands of these widths stand in the bar: what does not fit goes from the end, the subtitle first (it is the least used of them).
fn fitting(w: &[f32], room: f32, more: f32) -> Vec<usize> {
    let mut v: Vec<usize> = (0..w.len()).collect();
    let mut go = ALL.iter().position(|c| *c == "subtitle.add");
    loop {
        let need = v.iter().map(|i| w[*i] + GAP).sum::<f32>() - GAP + if v.len() < w.len() { GAP + more } else { 0.0 };
        if need <= room || v.len() <= FIRST {
            return v;
        }
        match go.take().and_then(|i| v.iter().position(|x| *x == i)) {
            Some(k) => drop(v.remove(k)),
            None => drop(v.pop()),
        }
    }
}
/// Button with an icon of 16 and the name.
fn button(ui: &mut Ui, id: &str, r: Rect) {
    let t = ui.theme;
    let name = ui.cmds.label(id);
    let st = ui.cmds.state(id);
    let icon = ui.cmds.get(id).map_or("", |d| d.icon);
    let help = ui.cmds.get(id).map_or("", |d| d.help());
    let key = ui.cmds.shortcut(id);
    if let Some(why) = &st.reason {
        ui.push_reason(why);
    }
    let wid = ui.make_id(id);
    let o = ui.interact(r, wid, Sense::PART);
    let hv = if o.unavailable { 0.0 } else { ui.hover(wid, o.hovered) };
    let down = o.held && o.hovered;
    let fill = if down { t.bg_pressed } else { t.bg_hover.alpha(hv) };
    if fill.a > 0.0 {
        ui.draw.rrect(r, R3, fill);
    }
    let ink = if o.unavailable {
        t.text_4
    } else if hv > 0.5 || down {
        t.text_1
    } else {
        t.text_2
    };
    let mut c = r.inset2(PAD, 0.0);
    let i = c.cut_l(16.0);
    ui.draw.icon(i, icon, 16.0, ink);
    c.cut_l(6.0);
    ui.draw.text_in(c, &name, T11.weight(500), ink, Align::Left);
    if o.clicked {
        ui.run(id);
    }
    ui.tooltip_of(&o, &name, key, st.reason.as_deref().or((!help.is_empty()).then_some(help)), id);
    ui.node(wid, id, r, Role::Button, &name, |n| n.command = id.into());
    if st.reason.is_some() {
        ui.pop_reason();
    }
}
impl Bar {
    pub fn show(&mut self, tl: &mut Timeline, ui: &mut Ui, s: &mut Session, area: Rect) {
        let t = ui.theme;
        let area = ui.draw.snap_rect(area);
        ui.draw.rect(area, t.bg_header);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(area.x, area.b() - hair, area.w, hair), t.bg_app);
        ui.push_scope("editbar");
        ui.draw.push_clip(area);
        let gid = ui.id_of("tools");
        ui.group_begin(gid);
        let mut r = area;
        let hc = Geom::header_width(ui).min(area.w * 0.5);
        let left = r.cut_l(hc);
        let y = (area.cy() - H * 0.5).round();
        let has = s.seq().is_some();
        if let Some(q) = s.seq().cloned() {
            let base = TimeBase { rate: q.rate, drop: q.drop_frame, start: q.rate.to_frame_round(q.start_tc) };
            let mut f = q.rate.to_frame(s.f.t);
            let w = ui.draw.text.width("−00:00:00:00", N18).ceil() + 8.0;
            let tr_ = rect(left.r() - 12.0 - w + 4.0, area.cy() - 12.0, w, 24.0);
            let o = Timecode::new(tr("tl.timecode"), base).driven(s.axis() == Axis::Timeline).at(tr_).key("timecode").show(ui, &mut f);
            if o.began {
                s.push_back();
            }
            if o.changed {
                s.place_playhead(q.rate.from_frame(f.max(0)), !o.ended);
            }
        }
        // right side
        let mut x = area.r() - 8.0;
        let mut place = |w: f32| {
            x -= w;
            let r = rect(x, y, w, H);
            x -= 4.0;
            r
        };
        let hr = place(H);
        let o = IconButton::new("track_height", tr("tl.height")).at(hr).key("height").show(ui);
        let pick = ui.menu_button(&o, || {
            let mut m = Menu::new();
            for h in HEIGHTS {
                m = m.item(&format!("{h:.0}"), trf("tl.points", &[("n", &format!("{h:.0}"))]));
            }
            m.sep().cmds(&["track.taller", "track.shorter"]).sep().item("reset", tr("tl.reset_heights").text)
        });
        if let (Some(c), Some(q)) = (pick, s.seq().cloned()) {
            let mut ids = s.ids(Kind::Track);
            if ids.is_empty() {
                ids = q.tracks().map(|t| t.id).collect();
            }
            for k in ids.into_iter().filter_map(|i| q.track(i)) {
                match c.parse::<f32>() {
                    Ok(h) => tl.views.set_height(ui, k, h),
                    Err(_) => tl.views.reset(ui, k),
                }
            }
        }
        if let Some(q) = s.seq().cloned() {
            let sr = place(96.0);
            self.zoom(ui, s, &q, sr);
            let fr = place(H);
            let name = ui.cmds.label("view.fit");
            let key = ui.cmds.shortcut("view.fit");
            let o = IconButton::new("zoom_timeline", Caption::keyed("fit", &name)).at(fr).key("fit").show(ui);
            let _ = key;
            if o.clicked {
                s.tl.scale = fit_scale(&q, s.tl.width);
                s.tl.origin = Time::ZERO;
                ui.relayout();
            }
        }
        // commands with their names: all, or those that fit and a menu with the rest
        let room = x - r.x - 8.0;
        let name = tr("ui.more");
        let more = (ui.draw.text.width(name.text, T11.weight(500)).ceil() + 2.0 * PAD + 14.0).ceil() + 8.0;
        let all: Vec<f32> = ALL.iter().map(|id| width(ui, id)).collect();
        let shown = fitting(&all, room, more);
        let mut cx = r.x + 8.0;
        if has {
            for i in shown.iter().copied() {
                button(ui, ALL[i], rect(cx, y, all[i], H));
                cx += all[i] + GAP;
            }
            if shown.len() < ALL.len() {
                let o = Button::new(name).ghost().at(rect(cx, y, more, H)).key("more").show(ui);
                ui.menu_button(&o, || (0..ALL.len()).filter(|i| !shown.contains(i)).fold(Menu::new(), |m, i| if i == 6 { m.sep().cmd(ALL[i]) } else { m.cmd(ALL[i]) }));
            }
        }
        ui.group_end();
        ui.draw.pop_clip();
        ui.pop_scope();
    }
    /// Zoom slider, logarithmic from everything to single frames.
    fn zoom(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, r: Rect) {
        let t = ui.theme;
        let (lo, hi) = (fit_scale(q, s.tl.width).ln(), (PPF_MAX * q.rate.fps()).ln());
        let span = (hi - lo).max(1e-6);
        let u = ((s.tl.scale.max(1e-9).ln() - lo) / span).clamp(0.0, 1.0) as f32;
        let id = ui.make_id("zoom");
        let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG | Sense::VALUE).cursor(ui, Cursor::ResizeH);
        let k = ui.nudged(id);
        if k != 0.0 {
            zoom_to(s, (lo + (u + k * 0.01).clamp(0.0, 1.0) as f64 * span).exp());
            ui.relayout();
        }
        // (no number to type: back to where everything is seen, G-31)
        if o.double_clicked {
            s.tl.scale = fit_scale(q, s.tl.width);
            s.tl.origin = Time::ZERO;
            ui.relayout();
        }
        if o.drag_started {
            self.from = Some((s.tl.origin, s.tl.scale));
            self.acc = u;
        }
        // relative like every value: nothing jumps to the pointer
        if let Some((origin, scale)) = self.from {
            if o.dragging && ui.input.take(Mods::NONE, Key::Escape) {
                (s.tl.origin, s.tl.scale) = (origin, scale);
                self.from = None;
                ui.release();
                ui.relayout();
            } else if !o.held {
                self.from = None;
            } else if !o.drag_started && o.delta.x != 0.0 {
                let m = ui.input.mods;
                let k = if grammar::careful(m) { grammar::FINE } else { 1.0 };
                self.acc = (self.acc + o.delta.x / r.w * k).clamp(0.0, 1.0);
                let v = if grammar::stepped(m) { (self.acc * 10.0).round() / 10.0 } else { self.acc };
                zoom_to(s, (lo + v as f64 * span).exp());
                ui.relayout();
            }
        }
        let live = self.from.is_some();
        let cy = r.cy();
        let track = ui.on_surface(t.bg_header, |ui| ui.surface().line);
        ui.draw.rrect(rect(r.x, cy - 1.5, r.w, 3.0), 1.5, track);
        // the slit of every slider (C-07), whole at the ends of the track too
        let x = r.x + 2.5 + u * (r.w - 5.0);
        ui.draw.rrect(rect(r.x, cy - 1.5, (x - r.x).max(0.0), 3.0), 1.5, if live { t.accent } else { t.fill_rest });
        let (w, h, c) = if live {
            (3.0, 15.0, t.accent)
        } else if o.hovered {
            (6.0, 14.0, t.text_1)
        } else {
            (5.0, 13.0, t.text_1)
        };
        ui.draw.slit(vec2(x, cy), w, h, c, None);
        ui.tooltip(&o, tr("tl.zoom").text, None, None);
        let val = num!("{:.2}", s.tl.scale / q.rate.fps());
        ui.node(id, "zoom", r, Role::Slider, tr("tl.zoom").text, |n| {
            n.value(val);
        });
    }
}
