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
}
/// What the next click in the viewer names.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Aim {
    /// A person or a thing.
    Subject,
    /// What should have no colour: at white, in between, at black.
    White,
    Grey,
    Black,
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
/// The viewer calls this last, with the area and the rectangle of the whole picture on the screen. True while picking: the viewer draws its
/// loupe at the pointer.
pub fn in_viewer(ui: &mut Ui, s: &mut Session, area: Rect, picture: Rect) -> bool {
    let r = area.intersect(&picture);
    let m = ui.input.mouse;
    let frac = |p: Vec2| vec2(((p.x - picture.x) / picture.w.max(1e-3)).clamp(0.0, 0.9999), ((p.y - picture.y) / picture.h.max(1e-3)).clamp(0.0, 0.9999));
    s.pick.hover = (!r.is_empty() && ui.over(r)).then(|| frac(m));
    s.pick.phase = None;
    if let (Some(aim), false) = (s.pick.aim, r.is_empty()) {
        let id = ui.make_id("pick.aim");
        let o = ui.interact(r, id, Sense::CLICK).cursor(ui, Cursor::Crosshair);
        if ui.input.take(Mods::NONE, Key::Escape) {
            s.pick.aim = None;
        } else if o.clicked {
            s.pick.aim = None;
            s.pick.place = Some(Place { aim, at: frac(m), shift: ui.input.mods.shift() });
            ui.repaint();
        }
        let hint = match aim {
            Aim::Subject => tr("vision.click_subject"),
            Aim::White => tr("grade.click_white"),
            Aim::Grey => tr("grade.click_grey"),
            Aim::Black => tr("grade.click_black"),
        };
        ui.set_hint(hint.text);
        // colours are looked at pixel by pixel
        return aim != Aim::Subject;
    }
    if r.is_empty() || !s.pick.active(ui) {
        s.pick.began = false;
        return false;
    }
    let id = ui.make_id("pick");
    let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::Crosshair);
    if s.pick.armed.is_some() && !s.pick.began && ui.input.take(Mods::NONE, Key::Escape) {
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
