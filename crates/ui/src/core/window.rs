//! Several windows, one interface: `ui.window(...)` builds the contents of another window in the same pass, with the same tree, focus,
//! commands, popovers and drags. Every window has a painter (its display has its own scale) and is presented by itself.
use super::layout::{Dir, Region};
use super::{Id, LayerRec, Ui};
use crate::render::Painter;
use pn_base::{Rect, Vec2, rect, vec2};

/// A window of the application.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u8);
impl WindowId {
    pub const MAIN: WindowId = WindowId(0);
    pub fn is_main(self) -> bool {
        self.0 == 0
    }
}
/// What a further window is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum WindowKind {
    /// With the window buttons; can be moved, resized, taken full screen. Its place is remembered per arrangement of displays; the first
    /// time it opens on another display than the main window.
    #[default]
    Window,
    /// Covers a display completely: a clean picture. Gets the pointer, never the keyboard.
    Display(u32),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowOpts {
    pub kind: WindowKind,
    pub title: String,
    /// First and least size in points (0 = 960 x 600 and 480 x 320).
    pub size: Vec2,
    pub min: Vec2,
}
/// A connected display.
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub id: u32,
    pub name: String,
    pub size: Vec2,
    pub scale: f32,
    /// The one with the main window.
    pub main: bool,
    pub hz: f32,
    /// Extra light it can show above SDR white: 1 = none.
    pub headroom: f32,
    /// The same at this moment, as the display is set.
    pub now: f32,
    /// It is in a reference mode (a preset for grading): up to here light is shown as it is meant, whatever the brightness is set to. 0: it is in none.
    pub reference: f32,
}
impl Display {
    /// How bright a picture may be on a display: what it can show now, and in a reference mode no more than is shown as it is meant.
    pub fn most(now: f32, reference: f32) -> f32 {
        if reference > 1.0 { now.min(reference) } else { now }.max(1.0)
    }
}
/// Of the rates that a display can go at the one for a picture of so many frames a second, when it is another one than now: every frame stays equally long. A rate
/// that is a multiple within the rounding of what displays say (59.94 for 29.97), the nearest one to the one it has; else one that is off by a thousandth (60). None:
/// it is one already, or there is none.
pub fn rate_for(now: f64, all: &[f64], frames: f64) -> Option<f64> {
    let off = |hz: f64| {
        let n = (hz / frames).round();
        if n < 1.0 || hz <= 0.0 { f64::INFINITY } else { (hz / (n * frames) - 1.0).abs() }
    };
    let best = |most: f64| {
        let fits = |hz: &f64| off(*hz) <= most;
        if fits(&now) {
            return Some(now);
        }
        all.iter().copied().filter(fits).min_by(|a, b| (a - now).abs().total_cmp(&(b - now).abs()).then(b.total_cmp(a)))
    };
    best(0.000_4).or_else(|| best(0.001_5)).filter(|hz| *hz != now)
}
/// A window as the host has it now.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct WindowView {
    /// Points and device pixels per point.
    pub size: Vec2,
    pub scale: f32,
    pub p3: bool,
    /// The person asked to close it (its button, or its display is gone).
    pub close: bool,
}
/// Result of `Ui::window`.
#[derive(Clone, Debug)]
pub struct WindowOut<R> {
    /// None until the window is there (the next frame).
    pub inner: Option<R>,
    pub id: WindowId,
    /// The person closed it: stop calling `window`.
    pub closed: bool,
}
/// Painter and place of a further window.
pub(crate) struct WinRec {
    pub id: WindowId,
    pub key: String,
    pub draw: Painter,
    pub size: Vec2,
    pub scale: f32,
    pub p3: bool,
    /// Built in this pass / in this frame.
    pub seen: u64,
    pub live: bool,
    /// Its layers in this pass: everything after the first is a popover.
    pub root: u16,
}
/// What belongs to the window being built.
struct Place {
    size: Vec2,
    backing: f32,
    p3: bool,
    win: WindowId,
    mouse: Vec2,
    inside: bool,
}

impl Ui {
    /// The window being built.
    pub fn window_id(&self) -> WindowId {
        self.win
    }
    /// Contents of another window. It is open as long as this is called in every pass; a window nobody builds is closed. Call it outside of
    /// panels, popovers and clips: it does not inherit them. Inside, `ui.screen()`, `ui.plat.set_edr`, `headroom`, `titlebar_inset`,
    /// `toggle_fullscreen` mean this window.
    pub fn window<R>(&mut self, key: &str, o: &WindowOpts, f: impl FnOnce(&mut Ui) -> R) -> WindowOut<R> {
        debug_assert!(self.win.is_main(), "windows do not contain windows");
        let id = self.plat.open_window(key, o);
        if id.is_main() {
            return WindowOut { inner: None, id, closed: false };
        }
        let k = match self.m.windows.iter().position(|w| w.id == id) {
            Some(k) => k,
            None => {
                let rec = WinRec {
                    id,
                    key: key.into(),
                    draw: Painter::new(),
                    size: vec2(0.0, 0.0),
                    scale: 1.0,
                    p3: true,
                    seen: 0,
                    live: true,
                    root: 0,
                };
                self.m.windows.push(rec);
                self.m.windows.len() - 1
            }
        };
        self.m.windows[k].live = true;
        let Some(v) = self.plat.window_view(id) else { return WindowOut { inner: None, id, closed: false } };
        if self.m.windows[k].seen == self.pass_no {
            return WindowOut { inner: None, id, closed: v.close };
        }
        let s = self.opts.scale.clamp(0.5, 3.0);
        let (pass, first) = (self.pass_no, self.first_pass);
        let record = self.draw.enabled;
        let rec = &mut self.m.windows[k];
        rec.seen = pass;
        (rec.size, rec.scale, rec.p3) = (vec2(v.size.x / s, v.size.y / s), v.scale, v.p3);
        rec.draw.begin(rec.size, v.scale * s, v.p3, first);
        rec.draw.enabled = record;
        rec.root = self.m.layers.len() as u16;
        let full = rect(0.0, 0.0, rec.size.x, rec.size.y);
        self.m.layers.push(LayerRec { z: 0, block: full, modal: false, popup: Id::NONE, win: id, grip: false, card: false });
        let root = self.m.windows[k].root;
        let inner = self.in_window(id, |ui| {
            let stack = std::mem::replace(&mut ui.layer_stack, vec![root]);
            let g = ui.default_gap;
            let regions = std::mem::replace(&mut ui.regions, vec![Region::new(full, Dir::Col, g)]);
            let reasons = std::mem::take(&mut ui.reasons);
            let panels = std::mem::take(&mut ui.panels);
            let panel = ui.theme.bg_panel;
            ui.push_scope(key);
            let r = ui.on_surface(panel, f);
            ui.pop_scope();
            (ui.layer_stack, ui.regions, ui.reasons, ui.panels) = (stack, regions, reasons, panels);
            r
        });
        WindowOut { inner: Some(inner), id, closed: v.close }
    }
    /// Draw into a window: its painter, size and pointer.
    pub(crate) fn in_window<R>(&mut self, id: WindowId, f: impl FnOnce(&mut Ui) -> R) -> R {
        if id == self.win {
            return f(self);
        }
        // Back to the main window first: the painter in `draw` belongs to it or to the one being built.
        let Some(k) = self.m.windows.iter().position(|w| w.id == id && w.seen == self.pass_no) else {
            // the window is gone; its tooltip or ghost with it
            return f(self);
        };
        let old = Place {
            size: self.size,
            backing: self.backing,
            p3: self.p3,
            win: self.win,
            mouse: self.input.mouse,
            inside: self.input.inside,
        };
        std::mem::swap(&mut self.draw, &mut self.m.windows[k].draw);
        let w = &self.m.windows[k];
        (self.size, self.backing, self.p3, self.win) = (w.size, w.scale, w.p3, id);
        self.point_into(id);
        self.plat.select_window(id);
        let r = f(self);
        self.plat.select_window(old.win);
        std::mem::swap(&mut self.draw, &mut self.m.windows[k].draw);
        (self.size, self.backing, self.p3, self.win) = (old.size, old.backing, old.p3, old.win);
        (self.input.mouse, self.input.inside) = (old.mouse, old.inside);
        r
    }
    /// The pointer as a window sees it: far away unless it is the one under it.
    pub(crate) fn point_into(&mut self, id: WindowId) {
        (self.input.mouse, self.input.inside) = if self.input.win == id { self.input.pointer } else { (vec2(-1e4, -1e4), false) };
    }
    /// After the contents: painters that were filled are done.
    pub(crate) fn finish_windows(&mut self) {
        let pass = self.pass_no;
        for w in self.m.windows.iter_mut().filter(|w| w.seen == pass) {
            w.draw.finish();
        }
    }
    /// At the end of a frame: windows nobody builds any more are closed.
    pub(crate) fn close_windows(&mut self) {
        let mut gone = vec![];
        self.m.windows.retain(|w| {
            if !w.live {
                gone.push(w.id);
            }
            w.live
        });
        for id in gone {
            self.plat.close_window_of(id);
            if self.input.win == id {
                self.input.win = WindowId::MAIN;
                self.input.pointer = (vec2(-1e4, -1e4), false);
            }
            if self.m.active.is_some_and(|a| a.win == id) {
                self.m.active = None;
            }
        }
        for w in &mut self.m.windows {
            w.live = false;
        }
    }
    /// Painter of a window that was built in this frame.
    pub(crate) fn window_draw(&mut self, id: WindowId) -> Option<&mut Painter> {
        if id.is_main() {
            return Some(&mut self.draw);
        }
        self.m.windows.iter_mut().find(|w| w.id == id && w.size.x > 0.0).map(|w| &mut w.draw)
    }
    /// Further windows that were built in this frame.
    pub fn windows(&self) -> Vec<WindowId> {
        self.m.windows.iter().filter(|w| w.seen > 0 && w.size.x > 0.0).map(|w| w.id).collect()
    }
    /// Id of a window by its key.
    pub fn window_named(&self, key: &str) -> Option<WindowId> {
        self.m.windows.iter().find(|w| w.key == key).map(|w| w.id)
    }
    /// Size of a window.
    pub fn window_rect(&self, id: WindowId) -> Rect {
        if id == self.win {
            return self.screen();
        }
        self.m.windows.iter().find(|w| w.id == id).map_or(self.screen(), |w| rect(0.0, 0.0, w.size.x, w.size.y))
    }
}
