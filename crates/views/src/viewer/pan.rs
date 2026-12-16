//! The rectangles of a move over a picture: the parts that fill the frame at the first and at the last picture of a clip (command `pan_zoom`).
//! Whose handles are shown is decided in `controls` (G-65); this only replaces the transform box of the same clip.
use super::controls::{What, shown, what};
use crate::session::Session;
use pn_base::Id;
use pn_base::*;
use pn_model::*;
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("pan.start", "Start", "起"),
    ("pan.end", "End", "止"),
    ("pan.turned", "Upright pictures only: reset rotation and flips first", "只用于正置的画面，请先重置旋转与翻转"),
];
#[derive(Default)]
pub struct Pan {
    /// The parts when a drag began.
    from: Option<[[f64; 4]; 2]>,
}
/// Clip whose parts are chosen in the viewer now: its handles would be shown (one rule for them and for the picture under them). Playing shows
/// the move itself.
pub fn editing(s: &Session, ui: &Ui) -> Option<Id> {
    if !s.toggles.pan || s.f.playing || s.toggles.compare || !super::may_be_handled(s, ui) {
        return None;
    }
    let What::Clip(id) = what(s) else { return None };
    let c = s.clip_ref(id)?;
    shown(s, c).then_some(id)
}
fn turned(c: &Clip) -> bool {
    ["rotation", "orient", "pitch", "yaw", "flip_h", "flip_v"].into_iter().any(|k| !c.video.is_default(k)) || c.video.animated("anchor")
}
fn geom(p: &[f64; 4]) -> BoxGeom {
    let c = vec2((p[0] + p[2] / 2.0) as f32, (p[1] + p[3] / 2.0) as f32);
    BoxGeom { center: c, size: vec2(p[2] as f32, p[3] as f32), anchor: c, ..Default::default() }
}
fn part(g: &BoxGeom, q: &Sequence) -> Value {
    let (fw, fh) = (q.width as f64, q.height as f64);
    let w = (g.size.x as f64).clamp(fw / 50.0, fw * 4.0);
    let h = w * fh / fw;
    let r = |x: f64| (x * 100.0).round() / 100.0;
    json!({"x": r(g.center.x as f64 - w / 2.0), "y": r(g.center.y as f64 - h / 2.0), "w": r(w)})
}
impl Pan {
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, id: Id) -> bool {
        let Some(c) = q.clip(id).cloned() else { return false };
        let locked = s.track_of(id).is_some_and(|t| t.0.locked);
        let why = if locked { Some(tr("viewer.locked").text) } else if turned(&c) { Some(tr("pan.turned").text) } else { None };
        let now = pn_commands::pan_parts(q, &c);
        let names = [tr("pan.start").text, tr("pan.end").text];
        let boxes = now.map(|p| geom(&p));
        // the way of the middle
        let (a, b) = (g.map.to_screen(boxes[0].center), g.map.to_screen(boxes[1].center));
        if (b - a).len() > 4.0 {
            ui.draw.line(a, b, 1.0, ui.theme.sel_edge);
        }
        let mut busy = false;
        for k in 0..2 {
            let addr = format!("clip:{id}.pan.{}", ["start", "end"][k]);
            let look = OscLook { subject: true, snap: s.toggles.snap, numbers: true, locked: why, ..OscLook::new(names[k], &addr) };
            let o = g.boxed(ui, ["pan.start", "pan.end"][k], &boxes[k], &BoxOpts { sides: false, rotate: false, anchor: false, ..BoxOpts::transform(look, vec2(q.width as f32, q.height as f32)) });
            let tl = g.map.to_screen(boxes[k].corner(0));
            ui.draw.text(tl.x + 6.0, tl.y + 16.0 + 14.0 * k as f32, names[k], T11.weight(600), ui.theme.sel_edge);
            busy |= o.busy;
            // a double-click on a handle puts that part back: the whole picture (G-31)
            if o.back.is_some() {
                let whole = json!({"zoom": 1.0, "cx": 0.5, "cy": 0.5});
                let other = part(&geom(&now[1 - k]), q);
                let (x, y) = if k == 0 { (whole, other) } else { (other, whole) };
                let label = format!("{} · {} · {}", tr("menu.pan").text, names[k], crate::objects::clip_name(&c));
                s.set(ui, EditPhase::Once, &label, "pan_zoom", json!({"op": "set", "clips": [format!("clip:{id}")], "start": x, "end": y}));
                continue;
            }
            let Some(e) = &o.edit else { continue };
            if e.phase.starts() {
                self.from = Some(now);
            }
            let base = self.from.unwrap_or(now);
            let other = part(&geom(&base[1 - k]), q);
            let mine = part(&e.value, q);
            let (x, y) = if k == 0 { (mine, other) } else { (other, mine) };
            let label = format!("{} · {} · {}", tr("menu.pan").text, names[k], crate::objects::clip_name(&c));
            s.set(ui, e.phase, &label, "pan_zoom", json!({"op": "set", "clips": [format!("clip:{id}")], "start": x, "end": y}));
            if e.phase.finishes() || e.phase == EditPhase::Cancel {
                self.from = None;
            }
        }
        busy
    }
}
