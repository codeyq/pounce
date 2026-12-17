//! Picking colours in the viewer (`'`, G-55): the viewer says where the pointer is and what it sweeps, the editor of the subject takes it.
use crate::session::Session;
use pn_ui::prelude::*;

/// What a picked colour does to a key.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Replace,
    Add,
    Remove,
}
/// Who takes picked colours.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Taker {
    #[default]
    None,
    Qualifier,
    Curve,
    Hue,
    Warp,
    /// A colour of a photo by itself.
    Point,
}
/// What the next click in the viewer names.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Aim {
    /// A person or a thing.
    Subject,
    /// A feature that a track goes by, or the place of a new one; stays until it is put away.
    Feature,
    /// A brush over the mask of an outline: every drag is a stroke, until it is put away.
    Paint,
    Erase,
    /// A mark that is stamped away by this effect; stays until it is put away.
    Stamp(pn_base::Id),
    /// A corner of the surface that this effect follows, four of them.
    Corner(pn_base::Id),
    /// What should have no colour: at white, in between, at black.
    White,
    Grey,
    Black,
    /// Lines of a photo that are to stand or lie; until it is put away.
    Guide,
    /// What of a photo is sharp.
    Focus,
}
impl Aim {
    /// Command of a picker that balances.
    pub const PICKERS: [(Aim, &'static str); 3] = [(Aim::Black, "pick.black"), (Aim::Grey, "pick.grey"), (Aim::White, "pick.white")];
}
/// A place that was clicked, fractions of the frame; `shift` was held.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Place {
    pub aim: Aim,
    pub at: Vec2,
    pub shift: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Pick {
    /// A button was pressed: the next press in the viewer picks.
    pub armed: Option<Mode>,
    /// Pointer in the picture, fractions of the frame.
    pub hover: Option<Vec2>,
    /// Places of the pick in progress and its phase in this pass.
    pub swept: Vec<Vec2>,
    pub phase: Option<EditPhase>,
    pub mode: Mode,
    /// Set by the editors that are visible; the subject decides between them.
    pub taker: Taker,
    /// `'` was held and nothing visible takes a colour: show the qualifier.
    pub open_qualifier: bool,
    pub aim: Option<Aim>,
    pub place: Option<Place>,
    /// The stroke that goes on, fractions of the frame, and the one that is finished.
    pub stroke: Vec<Vec2>,
    pub painted: Option<(Aim, Vec<Vec2>)>,
    /// How hard each point of it was pressed.
    pub press: Vec<f32>,
    began: bool,
}
impl Pick {
    pub fn active(&self, ui: &Ui) -> bool {
        ui.quasimode("pick.color") || self.armed.is_some()
    }
    /// A command that aims, again: not any more.
    pub fn toggle(&mut self, aim: Aim) {
        self.armed = None;
        self.aim = if self.aim == Some(aim) { None } else { Some(aim) };
    }
    /// It cannot be named now.
    pub fn no(&mut self, aim: Aim) {
        if self.aim == Some(aim) {
            self.aim = None;
        }
    }
    /// The place that was clicked for one of these.
    pub fn take(&mut self, aims: &[Aim]) -> Option<Place> {
        if self.place.is_some_and(|p| aims.contains(&p.aim)) { self.place.take() } else { None }
    }
}
/// Half the width of the brush, heights of the frame, its soft share, and whether a stroke is for the whole clip.
pub fn brush_of(ui: &Ui) -> (f32, f32, bool) {
    let v = ui.persist.floats("mask_brush").unwrap_or_default();
    (v.first().copied().unwrap_or(0.02).clamp(0.002, 0.2), v.get(1).copied().unwrap_or(0.5).clamp(0.0, 1.0), v.get(2).copied().unwrap_or(0.0) > 0.0)
}
pub fn set_brush(ui: &mut Ui, b: (f32, f32, bool)) {
    if brush_of(ui) != b {
        let flow = flow_of(ui);
        ui.persist.set_floats("mask_brush", &[b.0, b.1, b.2 as u32 as f32, flow]);
    }
}
/// How much of a mask one stroke over a photo makes, 0 to 1.
pub fn flow_of(ui: &Ui) -> f32 {
    ui.persist.floats("mask_brush").and_then(|v| v.get(3).copied()).unwrap_or(1.0).clamp(0.01, 1.0)
}
pub fn set_flow(ui: &mut Ui, flow: f32) {
    if flow_of(ui) != flow {
        let b = brush_of(ui);
        ui.persist.set_floats("mask_brush", &[b.0, b.1, b.2 as u32 as f32, flow]);
    }
}
/// How hard the pen is pressed at this moment. A finger and a mouse paint with all of the brush.
pub fn pressed(ui: &Ui) -> f32 {
    ui.input.pen().map_or(1.0, |p| p.clamp(0.05, 1.0))
}
/// As a command takes it: nothing, where it was pressed fully everywhere.
pub fn pressure(v: &[f32]) -> Option<serde_json::Value> {
    v.iter().any(|p| *p < 1.0).then(|| serde_json::json!(v.iter().map(|p| (p * 1000.0).round() / 1000.0).collect::<Vec<f32>>()))
}
/// A drag with the brush, and the brush at the pointer.
fn brush(ui: &mut Ui, s: &mut Session, r: Rect, pic: &crate::viewer::picture::Pic, aim: Aim, o: Response) {
    let m = ui.input.mouse;
    if o.pressed {
        s.pick.stroke.clear();
        s.pick.press.clear();
    }
    if o.pressed || o.held {
        let p = pic.place(m);
        let far = |q: &Vec2| (q.x - p.x).hypot(q.y - p.y) > 0.002;
        if s.pick.stroke.last().is_none_or(far) && s.pick.stroke.len() < pn_model::MaskStroke::POINTS {
            s.pick.stroke.push(p);
            s.pick.press.push(pressed(ui));
        }
        ui.repaint();
    } else if !s.pick.stroke.is_empty() {
        s.pick.painted = Some((aim, std::mem::take(&mut s.pick.stroke)));
        ui.repaint();
    }
    let map = pic.map();
    let to = |p: &Vec2| map.to_screen(vec2(p.x * pic.size.x, p.y * pic.size.y));
    let radius = brush_of(ui).0 * pic.rect.h;
    let col = if aim == Aim::Paint { ui.theme.info } else { ui.theme.err };
    ui.draw.push_clip(r);
    let pts: Vec<Vec2> = s.pick.stroke.iter().map(to).collect();
    if pts.len() > 1 {
        ui.draw.polyline(&pts, (radius * 2.0).max(1.0), col.fade(0.35), false);
    }
    if r.contains(m) {
        let ring: Vec<Vec2> = (0..32).map(|i| (i as f32 / 32.0 * std::f32::consts::TAU).sin_cos()).map(|(y, x)| vec2(m.x + x * radius, m.y + y * radius)).collect();
        ui.draw.polyline(&ring, 2.5, ui.theme.osc_casing, true);
        ui.draw.polyline(&ring, 1.0, col, true);
    }
    ui.draw.pop_clip();
}
/// The viewer calls this last, with the area and the rectangle of the whole picture on the screen. True while picking: the viewer draws its
/// loupe at the pointer.
pub fn in_viewer(ui: &mut Ui, s: &mut Session, area: Rect, pic: &crate::viewer::picture::Pic) -> bool {
    let picture = pic.rect;
    let r = area.intersect(&picture);
    let m = ui.input.mouse;
    // (through the output sizing: what is picked is what is seen there)
    let frac = |p: Vec2| {
        let q = pic.place(p);
        vec2(q.x.clamp(0.0, 0.9999), q.y.clamp(0.0, 0.9999))
    };
    s.pick.hover = (!r.is_empty() && ui.over(r)).then(|| frac(m));
    s.pick.phase = None;
    if s.pick.aim == Some(Aim::Guide) && !r.is_empty() {
        if ui.esc_of_tool() || crate::photo_guides::on(s).is_none() {
            s.pick.aim = None;
            return false;
        }
        return crate::photo_guides::in_viewer(ui, s, r, pic);
    }
    if let (Some(aim), false) = (s.pick.aim, r.is_empty()) {
        let id = ui.make_id("pick.aim");
        let sense = if matches!(aim, Aim::Paint | Aim::Erase) { Sense::CLICK | Sense::DRAG } else { Sense::CLICK };
        let o = ui.interact(r, id, sense).cursor(ui, Cursor::Crosshair);
        if o.cancelled {
            // (the stroke is given up, and the brush stays)
            s.pick.stroke.clear();
            s.pick.press.clear();
        } else if ui.esc_of_tool() {
            s.pick.aim = None;
            s.pick.stroke.clear();
        } else if matches!(aim, Aim::Paint | Aim::Erase) {
            brush(ui, s, r, pic, aim, o);
        } else if o.clicked {
            if !matches!(aim, Aim::Feature | Aim::Stamp(_) | Aim::Corner(_)) {
                s.pick.aim = None
            }
            s.pick.place = Some(Place { aim, at: frac(m), shift: ui.input.mods.shift() });
            ui.repaint();
        }
        let hint = match aim {
            Aim::Subject => tr("vision.click_subject"),
            Aim::Feature => tr("track.click_feature"),
            Aim::Paint => tr("vision.paint_here"),
            Aim::Stamp(_) => tr("mend.stamp.hint"),
            Aim::Corner(_) => tr("mend.corners.hint"),
            Aim::Erase => tr("vision.erase_here"),
            Aim::White => tr("grade.click_white"),
            Aim::Grey => tr("grade.click_grey"),
            Aim::Black => tr("grade.click_black"),
            Aim::Guide => tr("guides.hint"),
            Aim::Focus => tr("photo.lens_blur_press"),
        };
        ui.set_hint(hint.text);
        // colours are looked at pixel by pixel
        if matches!(aim, Aim::Corner(_)) {
            let map = pic.map();
            let pts: Vec<Vec2> = s.pick.stroke.iter().map(|p| map.to_screen(vec2(p.x * pic.size.x, p.y * pic.size.y))).collect();
            if pts.len() > 1 {
                ui.draw.polyline(&pts, 1.5, ui.theme.accent, false);
            }
            for p in &pts {
                ui.draw.rect(rect(p.x - 3.0, p.y - 3.0, 6.0, 6.0), ui.theme.accent);
            }
        }
        return !matches!(aim, Aim::Subject | Aim::Feature | Aim::Paint | Aim::Erase | Aim::Stamp(_) | Aim::Corner(_) | Aim::Focus);
    }
    if r.is_empty() || !s.pick.active(ui) {
        s.pick.began = false;
        return false;
    }
    let id = ui.make_id("pick");
    let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::Crosshair);
    if s.pick.armed.is_some() && !s.pick.began && ui.esc_of_tool() {
        s.pick.armed = None;
        return false;
    }
    if o.pressed {
        ui.use_quasimode();
        let mods = ui.input.mods;
        s.pick.mode = if mods.shift() {
            Mode::Add
        } else if mods.cmd() {
            Mode::Remove
        } else {
            s.pick.armed.unwrap_or_default()
        };
        s.pick.swept = vec![frac(m)];
        s.pick.phase = Some(EditPhase::Begin);
        s.pick.began = true;
    } else if s.pick.began {
        if ui.input.take(Mods::NONE, Key::Escape) {
            s.pick.phase = Some(EditPhase::Cancel);
            s.pick.began = false;
            ui.release();
        } else if !o.held {
            s.pick.phase = Some(EditPhase::End);
            s.pick.began = false;
            s.pick.armed = None;
        } else if o.delta != vec2(0.0, 0.0) {
            let (from, to) = (frac(m - o.delta), frac(m));
            // the pointer moves in steps: what lies between was swept too
            let n = ((o.delta.len() / 3.0).ceil() as usize).clamp(1, 64);
            for i in 1..=n {
                s.pick.swept.push(from + (to - from) * (i as f32 / n as f32));
            }
            s.pick.phase = Some(EditPhase::Change);
        }
    }
    ui.set_hint(&ui.cmds.label("pick.color"));
    true
}
