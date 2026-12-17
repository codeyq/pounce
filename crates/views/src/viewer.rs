//! The viewer (C-33): the one picture of the interface. It shows the selection, a media item on its own axis or the timeline at the playhead,
//! through the display transform of `pn_render::viewer`; overlays, comparison and on-screen controls lie over it and are never in the result.
use crate::objects::*;
use crate::session::{Axis, Page, Session};
use pn_base::*;
use pn_color::{Gamut, Transfer};
use pn_engine::export::ExportSettings;
use pn_engine::playback::ViewerFrame;
use pn_model::*;
use pn_render::viewer::{Compare as Mode, MonitorLut, ViewerParams, Zebra};
use pn_ui::core::{Id as Wid, WindowId};
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use std::sync::Arc;

pub mod angles;
pub mod compare;
pub mod controls;
pub mod drops;
pub mod header;
pub mod nodes;
pub mod annotate;
pub mod overlay;
pub mod pan;
pub mod patch;
pub mod picture;
pub mod rulers;
pub mod seen;
pub mod synced;
pub mod tethered;
pub mod readout;
pub mod renders;
pub mod tiles;
pub mod state;
pub mod text;
pub mod transport;
pub mod trim;
pub use state::{Reference, State, Wipe, WipeLine};

use angles::Angles;
use compare::Compare;
use controls::{Controls, Placed, What};
use header::{Ask, Head, Info};
use overlay::Readout;
use picture::{Painter, Pic, Side, shot_of};
use renders::{Renders, Want};
use state::*;
use transport::{Bar, player};
use trim::{Shown, Trim};

/// Panels lower than this have no transport (Audio page).
const LOW: f32 = 280.0;
const CAPTION: f32 = 20.0;
/// Height of a banner (C-16).
const BANNER: f32 = 28.0;
const THUMB: u32 = 8;

#[derive(Default)]
pub struct Viewer {
    pub synced: synced::Synced,
    sides: [Side; 2],
    renders: Option<Renders>,
    compare: Compare,
    head: Head,
    bar: Bar,
    controls: Controls,
    readout: Readout,
    source_side: readout::SourceSide,
    trim: Trim,
    pub angles: Angles,
    tiles: tiles::Grid,
    nodes: nodes::Views,
    navigators: [Painter; 2],
    thumb: Painter,
    loupe: Painter,
    /// Where the pictures were in the last pass, for commands that arrive before they are laid out.
    last: [Option<Pic>; 2],
    /// Since when an HDR picture is on a display without headroom.
    dim_since: Option<f64>,
    /// The same picture in other windows.
    clean: std::collections::HashMap<WindowId, Clean>,
    /// A colour in its place, while a display is calibrated.
    patches: patch::Patches,
    /// What a camera on a cable sees.
    tethered: tethered::Tethered,
    /// The job being looked at: what it was made from, and its settings.
    output: Option<(pn_model::ParamSet, Arc<ExportSettings>)>,
    /// The photo that is cropped by hand, or gets lines drawn.
    whole: Option<pn_base::Id>,
    /// The photo that was looked at last.
    looked: Option<pn_base::Id>,
}
/// What a side of the viewer needs to be drawn.
struct Pane<'a> {
    axis: Axis,
    key: &'a str,
    area: Rect,
    driven: bool,
    /// Surround around the fitted picture.
    pad: f32,
}
pub fn surround(t: &Theme, s: Surround) -> Color {
    match s {
        Surround::Black => t.bg_black,
        Surround::Dim => t.bg_surround,
        Surround::Grey10 => t.surround_10,
        Surround::Grey18 => t.surround_18,
        Surround::Checker => t.checker_0,
    }
}
/// What lies around the picture where it is no colour alone.
fn squares(ui: &mut Ui, s: &Session, r: Rect) {
    if s.viewer.surround == Surround::Checker {
        let t = ui.theme;
        ui.draw.checker(r, 0.0, 8.0, t.checker_0, t.checker_1);
        ui.node(Wid::NONE, "checker", r, Role::Custom, tr("viewer.sur_checker").text, |_| {});
    }
}
/// The log curve that what is shown was recorded with: of the source, or of the uppermost clip under the playhead that is a recording.
fn camera(s: &Session, axis: Axis) -> Option<pn_color::Transfer> {
    let of = |id: &str| pn_color::find_space(id).map(|d| d.space.tf).filter(|t| t.is_log());
    if axis == Axis::Source {
        return of(s.source_item()?.color_space());
    }
    let q = s.seq()?;
    let up = q.video.iter().rev().filter(|t| !t.muted).filter_map(|t| t.clips.iter().find(|c| c.enabled && c.start <= s.f.t && s.f.t < c.end()));
    up.filter(|c| c.kind == ClipKind::Media).find_map(|c| s.f.p.read_by(c)).and_then(|m| of(m.color_space()))
}
/// The LUT of a surface (cm-monitor-lut): the viewers, the picture on other displays, the scopes. None: there is none, or it is not read yet.
pub fn monitor_lut(ui: &Ui, s: &Session, surface: &str) -> Option<MonitorLut> {
    let id = s.f.p.color.monitor_lut(surface).filter(|l| !l.is_empty())?;
    let w = ui.waker();
    pn_render::luts::LutStore::global().soon(id, move || w.wake())?.ok().map(MonitorLut)
}
/// How the display shader shows pictures now; rects are filled in where it draws.
fn look(ui: &Ui, s: &Session, axis: Axis) -> ViewerParams {
    let (o, v) = (&s.overlays, &s.viewer);
    let mut p = ViewerParams::new([0.0; 4], [0.0; 4]);
    p.split_line = false;
    p.lut = monitor_lut(ui, s, "viewer");
    p.channel = v.channel;
    p.false_color = o.false_color.then_some(v.false_color);
    p.camera = camera(s, axis);
    p.peaking = o.peaking.then_some(v.peaking);
    if o.zebra {
        p.zebra = Zebra { high: v.zebra_high, mid: v.zebra_mid };
    }
    if o.gamut {
        p.warnings.gamut = Some(match v.gamut {
            GamutLimit::Output => pn_color::space(&s.f.p.color_shown().output).gamut,
            GamutLimit::Rec709 => Gamut::Rec709,
            GamutLimit::P3 => Gamut::P3D65,
        });
    }
    if o.limits {
        (p.warnings.illegal, p.warnings.shadows, p.warnings.highlights) = (v.limits.illegal, v.limits.crushed, v.limits.clipped);
    }
    if o.guides_on(axis) {
        p.mask = v.guides.aspect.filter(|_| v.guides.mask > 0.0).map(|a| (a, v.guides.mask));
    }
    if axis == Axis::Timeline {
        crate::photo_proof::look(ui, s, &mut p)
    }
    p
}
/// Run something of the renderer on the interface thread. A panic in it is an error like any other (E-10): said once, nothing is drawn.
pub fn guard<R>(what: &str, f: impl FnOnce() -> R) -> Option<R> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SAID: AtomicU32 = AtomicU32::new(0);
    let f = || {
        pn_base::fault::point(what);
        f()
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => Some(r),
        Err(_) => {
            if SAID.fetch_add(1, Ordering::Relaxed) < 20 {
                loge!("viewer", "internal error in {what}");
            }
            None
        }
    }
}
/// The job whose output the viewer shows (4.9), when it writes pictures of this timeline.
fn output_job(s: &Session) -> Option<pn_model::RenderJob> {
    if s.page != Page::Deliver {
        return None;
    }
    pn_engine::job::job(&s.f.p, s.ids(Kind::Job).last().copied()?)
}
/// Seconds that the picture of another photo of an album stays while the next one is drawn.
const ANOTHER: f64 = 0.15;
/// The moment whose picture is wanted (`Side::update`).
fn wanted(pb: &pn_engine::playback::Playback) -> Time {
    let st = pb.state();
    pb.peeked().filter(|_| !st.playing).unwrap_or(st.t)
}
/// What was made for another shape is not distorted into this one.
fn fits(f: &ViewerFrame, r: Rect) -> bool {
    let shape = |w: f32, h: f32| w / h.max(1.0);
    r.w < 64.0 || r.h < 64.0 || (shape(f.tex.width() as f32, f.tex.height() as f32) / shape(r.w, r.h) - 1.0).abs() < 0.04
}
/// The picture alone in a window, and the film beside the refreshes of its display.
#[derive(Clone, Default)]
struct Clean {
    painter: Painter,
    pace: Arc<parking_lot::Mutex<pn_engine::playback::Pace>>,
}
fn is_hdr(f: &ViewerFrame) -> bool {
    matches!(pn_color::space(&f.out_space).tf, Transfer::Pq | Transfer::Hlg)
}
/// Handles may lie over the picture: they are on, nothing else has it (a frame that is skimmed, a preview, the colour picker), and the page is
/// not one where it is only looked at (the output and the picture beside the mixer, 4.8, 4.9).
pub fn may_be_handled(s: &Session, ui: &Ui) -> bool {
    let clean = s.skim.is_some() || s.preview.is_some() || s.pick.active(ui);
    let only_looked_at = s.page == Page::Deliver || s.page == Page::Photo && !crate::photo_parts::has_handles(s) && crate::photo_crop::editing(s).is_none() || matches!(s.page, Page::Audio | Page::Media) && s.sub.is_empty();
    s.overlays.controls && !clean && !only_looked_at
}
/// The node whose output is shown instead of the grade's (`viewer.node`): that of the subject, else the target's.
pub fn shown_node(s: &Session) -> Option<(pn_base::Id, pn_base::Id)> {
    s.target_node().filter(|n| n.1 != 0 && s.grade_with(n.0, n.1).is_some())
}
impl Viewer {
    /// The picture of the timeline, where it was shown last.
    pub fn shown(&self) -> Option<&Pic> {
        self.last[Axis::Timeline as usize].as_ref()
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        self.renders.get_or_insert_with(|| Renders::new(s.app.engine.clone(), ui.waker()));
        self.commands(ui, s);
        let t = ui.theme;
        // things that become clips are dropped on the program, whatever is selected (G-37)
        // (the Photo page shows photos alone)
        let photo = s.page == Page::Photo;
        let axis = if photo || drops::placing(ui, s) { Axis::Timeline } else { s.viewer_axis() };
        let title = header::title(s, axis);
        let id = ui.id_of("viewer");
        let out = Panel::new("viewer", Caption::keyed("viewer", &title)).background(surround(t, s.viewer.surround)).show(ui, area, |_| {});
        ui.scope("viewer", |ui| {
            ui.panel_scope(id, |ui| {
                ui.draw.push_clip(area);
                let mut body = out.body;
                // (a photo has no time)
                let bar = (area.h >= LOW && s.page != Page::Photo).then(|| body.cut_b(transport::HEIGHT));
                let patch = s.app.calibration.shown("viewer");
                let camera = crate::photo_tether::shown(s);
                let (pics, split) = match (&patch, &camera) {
                    (Some(p), _) => {
                        self.patches.show(ui, s, p, body, t.bg_black, None);
                        ([None, None], None)
                    }
                    (None, Some(c)) => {
                        self.tethered.show(ui, s, c, body);
                        ([None, None], None)
                    }
                    (None, None) if photo && crate::photo_desk::empty(s) => {
                        crate::photo_desk::nothing(ui, s, body);
                        ([None, None], None)
                    }
                    (None, None) => self.body(ui, s, axis, body, s.toggles.beside && !photo && body.w >= 320.0),
                };
                let i = axis as usize;
                let shown = pics[i].as_ref().or(pics[1 - i].as_ref());
                s.viewer.draft = shown.is_some_and(|p| p.draft);
                s.viewer.kept = shown.and_then(|p| p.frame.as_ref()).is_some_and(|f| f.kept == Some(pn_engine::cache::From::Disk));
                let shows = transport::timeline(s, axis);
                let job = shows.as_ref().filter(|_| axis == Axis::Timeline).and_then(|q| self.output(s, q));
                let pb = player(s, axis);
                let info = Info {
                    axis,
                    size: shows.as_ref().map_or((0, 0), |q| job.as_ref().map_or(q.stored(), |j| j.frame_size(q))),
                    pixels: shows.as_ref().map_or((1, 1), |q| job.as_ref().map_or(q.pixel_aspect(), |j| j.par_of(q))),
                    rate: shows.as_ref().filter(|_| s.page != Page::Photo).map(|q| crate::bars::rate_text(q)),
                    wanted: shows.as_ref().map_or(0.0, |q| q.rate.fps() as f32),
                    // what is seen of it is counted at its own speed only
                    fps: Some(pb.stats().fps).filter(|f| pb.is_playing() && *f > 0.0),
                    faster: pb.state().speed.abs() > 1.0,
                    zoom: shown.map_or(1.0, |p| p.zoom),
                    fit: shown.is_none_or(|p| p.fit),
                    divisor: s.viewer.divisor.max(1),
                    away: axis == Axis::Timeline && !away(s).is_empty(),
                    playing: pb.is_playing(),
                    dropped: pb.stats().dropped,
                };
                let gid = ui.id_of("head");
                let ask = ui.focus_group(gid, |ui| self.head.show(ui, s, out.header, out.shows_subject, &info));
                if let Some(a) = ask {
                    self.answer(ui, s, a, axis);
                }
                if let Some(r) = bar {
                    let gid = ui.id_of("buttons");
                    ui.focus_group(gid, |ui| self.bar.show(ui, s, r, split));
                } else {
                    self.hidden_timecode(ui, s, body);
                }
                self.edr(ui, shown);
                self.last = pics;
                ui.draw.pop_clip();
            });
        });
    }
    /// The picture with everything over it and nothing around it, fitted on black (cinema, 4.10).
    pub fn picture(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        self.renders.get_or_insert_with(|| Renders::new(s.app.engine.clone(), ui.waker()));
        self.commands(ui, s);
        ui.draw.rect(area, ui.theme.bg_black);
        if let Some(p) = s.app.calibration.shown("viewer") {
            self.last = [None, None];
            return self.patches.show(ui, s, &p, area, ui.theme.bg_black, None);
        }
        let axis = s.viewer_axis();
        // the angles of a multicam clip on the whole display
        if let (true, Some(c)) = (s.viewer.grid_full, angles::target(s)) {
            let base = look(ui, s, Axis::Timeline);
            let mut r = area;
            let cap = r.cut_t(CAPTION);
            ui.scope("viewer", |ui| {
                if let Some(x) = &self.renders {
                    self.angles.show(ui, s, x, &c, cap, r, &base);
                }
                self.last = [None, None];
                self.hidden_timecode(ui, s, r);
            });
            return;
        }
        ui.scope("viewer", |ui| {
            let key = if axis == Axis::Source { "source" } else { "program" };
            let pic = self.pane(ui, s, &Pane { axis, key, area, driven: true, pad: 0.0 });
            s.viewer.draft = pic.as_ref().is_some_and(|p| p.draft);
            self.edr(ui, pic.as_ref());
            self.last = [None, None];
            self.last[axis as usize] = pic;
            self.hidden_timecode(ui, s, area);
        });
    }
    /// All windows are drawn. Where none of them shows the timeline, those who see it elsewhere (SRT) have it drawn for themselves.
    pub fn drawn(&mut self, ui: &Ui, s: &Session) {
        if let Some(card) = s.app.engine.video_out.size() {
            // the output of a video card shows the same frames: they have enough pixels for it
            let (axis, now) = (s.viewer_axis(), ui.frame_no());
            s.app.engine.video_out.shows(axis == Axis::Source);
            if let Some(q) = transport::timeline(s, axis).filter(|_| self.sides[axis as usize].asked_in(now)) {
                let f = Side::fit_px(rect(0.0, 0.0, card.0 as f32, card.1 as f32), vec2(q.width.max(1) as f32, q.height.max(1) as f32), 1.0, 0.0);
                self.sides[axis as usize].also(now, f[2] as u32, f[3] as u32)
            }
        }
        if !self.sides[Axis::Timeline as usize].asked_in(ui.frame_no()) {
            s.playback().left_window()
        }
    }
    /// The picture alone, fitted on black (another window): nothing over it, no false colours. It shows the frame that the viewer shows and
    /// asks for enough pixels for all of them; where the viewer is not on the page it does the asking.
    /// `light`: the display has more than SDR white to give. `video`: the display gets video levels, black around the picture too, and no light above white.
    pub fn reference(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, light: bool, video: Option<Arc<pn_gpu::DisplayCodes>>) {
        let light = light && video.is_none();
        let black = video.as_ref().map_or(ui.theme.bg_black, |d| {
            let c = d.window([pn_render::viewer::VIDEO_LEVELS[0]; 3]);
            Color { r: c[0] as f32, g: c[1] as f32, b: c[2] as f32, a: 1.0 }
        });
        ui.draw.rect(area, black);
        if let Some(p) = s.app.calibration.shown("feed") {
            return self.patches.show(ui, s, &p, area, black, video);
        }
        let axis = s.viewer_axis();
        let i = axis as usize;
        let Some(q) = transport::timeline(s, axis) else { return };
        let job = if axis == Axis::Timeline { self.output(s, &q) } else { None };
        let size = job.as_ref().map_or((q.width.max(1), q.height.max(1)), |j| j.frame_size(&q));
        let size = vec2(size.0 as f32, size.1 as f32);
        let k = ui.draw.scale;
        let f = Side::fit_px(area, size, k, 0.0);
        let r = rect(f[0] / k, f[1] / k, f[2] / k, f[3] / k);
        let px = if axis == Axis::Timeline && job.is_none() { crate::photo_desk::pixels(s, &q) } else { None }.unwrap_or(size);
        let now = ui.frame_no();
        if self.sides[i].asked_in(now) {
            self.sides[i].also(now, f[2] as u32, f[3] as u32);
        } else {
            let pb = player(s, axis);
            self.sides[i].update(ui, s, &pb, r, px, None, None, job);
        }
        if let Some(x) = self.sides[i].frame().filter(|x| fits(x, r)) {
            let Clean { painter: p, pace } = self.clean.entry(ui.window_id()).or_default().clone();
            let pb = player(s, axis);
            // a film goes by the refreshes of this window's display
            let film = pb.is_playing().then(|| {
                // (what is drawn last holds no playback of a film that was closed)
                let (pb, c) = (Arc::downgrade(&pb), s.f.p.color.clone());
                let now = move || {
                    let pb = pb.upgrade()?;
                    let f = pb.also_for(picture::refresh(), &pace).filter(|f| fits(f, r))?;
                    Some((pb, f))
                };
                let next = now.clone();
                pn_ui::presented::follows(ui.window_id(), move || next().map(|x| x.1.serial));
                Box::new(move || {
                    let (pb, f) = now()?;
                    pn_ui::presented::draws(f.serial);
                    if pn_ui::presented::watched() {
                        pb.draws(&f)
                    }
                    Some(shot_of(&f, &c))
                }) as Box<dyn Fn() -> Option<pn_render::scopes::Source>>
            });
            let mut plain = ViewerParams::new([0.0; 4], [0.0; 4]);
            plain.split_line = false;
            plain.video = video;
            plain.lut = monitor_lut(ui, s, "feed");
            p.draw_film(ui, &shot_of(&x, &s.f.p.color), film, None, &plain, r, area);
            // only while the picture needs it
            ui.plat.set_edr(light && is_hdr(&x));
        }
        ui.node(Wid::NONE, "reference", r, Role::Custom, &q.name, |n| {
            n.value(format!("{}×{}", size.x, size.y));
        });
    }
    /// The display gets its extra light only while an HDR picture is shown.
    fn edr(&self, ui: &mut Ui, pic: Option<&Pic>) {
        if let Some(f) = pic.and_then(|p| p.frame.as_ref()) {
            let on = is_hdr(f);
            ui.plat.set_edr(on);
        }
    }
    fn commands(&mut self, ui: &mut Ui, s: &mut Session) {
        if ui.command("viewer.wipe") {
            if s.toggles.compare {
                s.viewer.next_wipe();
            }
            s.toggles.compare = true;
            let name = format!("{} · {}", ui.cmds.label("viewer.wipe"), tr(s.viewer.wipe.key()).text);
            ui.set_hint(&name);
        }
        if ui.command("viewer.nodes") {
            s.viewer.nodes.on = !s.viewer.nodes.on;
            // the node that is chosen is shown at once
            let chosen = s.sub.iter().find_map(|o| if let Obj::CompNode(c, n) = o { Some((*c, *n)) } else { None });
            let v = &mut s.viewer.nodes;
            if let (true, Some(n), true) = (v.on, chosen, v.views.iter().all(|x| x.node().is_none())) {
                s.viewer.show_node(0, n)
            }
            ui.repaint();
        }
        let album = s.page == Page::Photo || s.seq().is_some_and(|q| q.album);
        ui.cmds.set_label("viewer.lightbox", album.then(|| tr("tiles.grid").text));
        ui.cmds.enable("viewer.map", if album { Ok(()) } else { Err(tr("map.only").text) });
        for (id, t) in [("viewer.tiles", Tiles::Compare), ("viewer.lightbox", Tiles::Lightbox), ("viewer.map", Tiles::Map)] {
            ui.cmds.set_on(id, s.viewer.tiles == t && !s.toggles.compare);
            if ui.command(id) {
                s.viewer.toggle_tiles(t);
                if s.viewer.tiles != Tiles::Off {
                    s.toggles.compare = false;
                }
                ui.repaint();
            }
        }
        let stills = if s.f.p.stills.is_empty() { Err(tr("reason.no_stills").text) } else { Ok(()) };
        for (id, dir) in [("still.next", 1), ("still.prev", -1)] {
            ui.cmds.enable(id, stills);
            if ui.command(id) {
                compare::cycle(s, dir);
            }
        }
        if ui.command("play.resolution") {
            let i = Resolution::ALL.iter().position(|r| *r == s.viewer.resolution).unwrap_or(0);
            s.viewer.resolution = Resolution::ALL[(i + 1) % Resolution::ALL.len()];
            let name = format!("{} · {}", ui.cmds.label("play.resolution"), tr(header::resolution_key(s.viewer.resolution)).text);
            ui.set_hint(&name);
            ui.repaint();
        }
        // the one under the pointer (G-15)
        for i in 0..2 {
            let Some(area) = self.last[i].as_ref().map(|p| p.area).filter(|a| ui.over(*a)) else { continue };
            for (id, ask) in [("view.actual", Ask::Actual), ("view.subject", Ask::Subject)] {
                if ui.command(id) {
                    let axis = if i == 0 { Axis::Timeline } else { Axis::Source };
                    self.zoom(ui, s, ask, axis, area);
                }
            }
        }
    }
    fn answer(&mut self, ui: &mut Ui, s: &mut Session, a: Ask, axis: Axis) {
        if a == Ask::GoToTarget {
            go_to_target(s);
            ui.relayout();
        } else if let Some(p) = &self.last[axis as usize] {
            let area = p.area;
            self.zoom(ui, s, a, axis, area);
        }
    }
    fn zoom(&mut self, ui: &mut Ui, s: &Session, a: Ask, axis: Axis, area: Rect) {
        let at = ui.over(area).then_some(ui.input.mouse);
        let side = &mut self.sides[axis as usize];
        // (the frame of an album begins above its photo)
        let area = side.area();
        match a {
            Ask::Fit => side.set_fit(),
            Ask::Zoom(z) => side.set_zoom(ui, area, z, None),
            Ask::Actual => side.set_zoom(ui, area, 1.0, at),
            Ask::Step(k) => {
                let z = self.last[axis as usize].as_ref().map_or(1.0, |p| p.zoom) * k;
                side.set_zoom(ui, area, z.clamp(0.25, 8.0), None)
            }
            Ask::Subject => {
                if let (Axis::Timeline, Some((q, r))) = (axis, s.seq().and_then(|q| Some((q, subject_rect(s, q)?)))) {
                    let k = crate::photo_desk::pixels(s, q).map_or(1.0, |p| p.x / q.width.max(1) as f32);
                    side.show_rect(ui, area, rect(r.x * k, r.y * k, r.w * k, r.h * k))
                }
            }
            Ask::GoToTarget => {}
        }
        ui.relayout();
    }
    /// Without a transport the commands open the timecode in the picture's corner.
    fn hidden_timecode(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let axis = s.axis();
        let pb = player(s, axis);
        let Some(q) = pb.sequence() else { return };
        let id = ui.id_of("timecode");
        let mut asked = false;
        for (cmd, first) in [("go.timecode", ""), ("go.timecodePlus", "+"), ("go.timecodeMinus", "−")] {
            if ui.command(cmd) {
                Timecode::open(ui, id, first);
                asked = true;
            }
        }
        let open = ui.popup_open(id.child("type")) || ui.editing_text() && ui.focus() == id;
        if !asked && !open {
            return;
        }
        let r = rect(area.x + 8.0, area.b() - 30.0, 110.0, 22.0);
        ui.draw.rrect(r, R2, ui.theme.plate);
        let mut f = q.rate.to_frame(pb.position());
        let last = (q.frame_count() - 1).max(0);
        let name = tr("viewer.timecode");
        let o = Timecode::new(Caption::keyed("timecode", name.text), transport::base(&q)).font(N13).range(0, last.max(f)).driven(true).at(r).show(ui, &mut f);
        if o.changed {
            transport::place(s, axis, q.rate.from_frame(f), true);
        }
    }
    // ---------------------------------------------------------------- body
    fn body(&mut self, ui: &mut Ui, s: &mut Session, axis: Axis, area: Rect, beside: bool) -> ([Option<Pic>; 2], Option<f32>) {
        let mut area = area;
        self.banner(ui, s, &mut area);
        // with an edge selected, playing shows the program
        if s.trim.is_some() {
            let base = look(ui, s, Axis::Timeline);
            if let Some(r) = &self.renders {
                match self.trim.show(ui, s, r, area, &base, s.f.playing && !s.dragging()) {
                    Shown::Pictures => return ([None, None], None),
                    Shown::Below(rest) => area = rest,
                    Shown::Nothing => {}
                }
            }
        }
        if !beside {
            let key = if axis == Axis::Source { "source" } else { "program" };
            let p = self.pane(ui, s, &Pane { axis, key, area, driven: true, pad: picture::PAD });
            return (if axis == Axis::Source { [None, p] } else { [p, None] }, None);
        }
        let many = angles::target(s);
        if let (None, Some(r)) = (&many, &self.renders) {
            self.angles.forget(r);
        }
        let w = ((area.w - 8.0) * 0.5).floor();
        let halves = [rect(area.x, area.y, w, area.h), rect(area.r() - w, area.y, w, area.h)];
        let mut pics = [None, None];
        for (half, a) in halves.into_iter().zip([Axis::Source, Axis::Timeline]) {
            let mut r = half;
            let cap = r.cut_t(CAPTION);
            let driven = s.axis() == a;
            if let (Axis::Source, Some(c), Some(x)) = (a, &many, &self.renders) {
                let base = look(ui, s, a);
                self.angles.show(ui, s, x, c, cap, r, &base);
                continue;
            }
            self.caption(ui, s, a, cap, driven);
            let key = if a == Axis::Source { "source" } else { "program" };
            pics[a as usize] = self.pane(ui, s, &Pane { axis: a, key, area: r, driven, pad: picture::PAD });
        }
        (pics, Some(area.cx()))
    }
    /// Beside: name, in and out, timecode of one axis.
    fn caption(&mut self, ui: &mut Ui, s: &mut Session, axis: Axis, r: Rect, driven: bool) {
        let t = ui.theme;
        let pb = player(s, axis);
        let Some(q) = transport::timeline(s, axis) else { return };
        let mut c = r.inset2(8.0, 0.0);
        let b = transport::base(&q);
        let tc = b.timecode(q.rate.to_frame(pb.position()));
        let w = ui.draw.text.width(&tc, N11).ceil();
        let tr_ = c.cut_r(w);
        ui.draw.text_in(tr_, &tc, N11, if driven { t.text_1 } else { t.text_2 }, Align::Right);
        c.cut_r(8.0);
        let (i, o) = crate::verbs::time::marks(s, axis);
        if i.is_some() || o.is_some() {
            let f = |t: Option<Time>, last: i64| t.map_or("–".to_string(), |t| b.timecode(q.rate.to_frame(t) - last));
            let m = format!("{} – {}", f(i, 0), f(o, 1));
            let w = ui.draw.text.width(&m, N10).ceil();
            if w + 60.0 < c.w {
                let mr = c.cut_r(w);
                ui.draw.text_in(mr, &m, N10, t.text_2, Align::Right);
                c.cut_r(8.0);
            }
        }
        let name = match axis {
            Axis::Timeline => q.name.clone(),
            Axis::Source => s.source_name(),
        };
        ui.draw.text_elided(c, &name, T11, if driven { t.text_1 } else { t.text_2 }, Align::Left, Elide::Middle);
        ui.node(Wid::NONE, if axis == Axis::Source { "caption.source" } else { "caption.program" }, r, Role::Text, &name, |n| {
            n.value(tc.clone());
            n.flag(Flags::SELECTED, driven);
        });
    }
    /// A picture that cannot be made; an HDR picture on a display that cannot show it.
    fn banner(&mut self, ui: &mut Ui, s: &Session, area: &mut Rect) {
        let hdr = self.last.iter().flatten().any(|p| p.frame.as_ref().is_some_and(|f| is_hdr(f)));
        let dim = hdr && ui.plat.headroom() <= 1.02;
        let now = ui.time();
        let dark = if dim { now - *self.dim_since.get_or_insert(now) } else { 0.0 };
        if !dim {
            self.dim_since = None;
        }
        // the picture that stands there is an old one: say why there is no new one
        if let Some(e) = player(s, s.viewer_axis()).error() {
            let r = area.cut_t(BANNER);
            let mut text = trf("viewer.cannot_render", &[("why", &e)]);
            if dark >= 1.5 {
                text.push_str("  +1");
            }
            ui.scope("failed", |ui| Banner { kind: ToastKind::Error, text: &text, actions: &[], dismiss: false }.show(ui, r));
            return;
        }
        if !dim {
            return;
        }
        if dark < 1.5 {
            ui.repaint_after((1.5 - dark) as f32 + 0.05);
            return;
        }
        let r = area.cut_t(BANNER);
        let action = tr("viewer.system_settings").text;
        if (Banner { kind: ToastKind::Warn, text: tr("viewer.no_hdr").text, actions: &[action], dismiss: false }).show(ui, r) == Some(0) {
            ui.plat.open_url("x-apple.systempreferences:com.apple.Displays-Settings.extension");
        }
    }
    /// Settings of the job whose output is shown.
    fn output(&mut self, s: &Session, q: &Sequence) -> Option<Arc<ExportSettings>> {
        let j = output_job(s).filter(|j| j.sequence == 0 || j.sequence == q.id);
        let Some(j) = j else {
            self.output = None;
            return None;
        };
        if self.output.as_ref().is_none_or(|o| o.0 != j.params) {
            let set = ExportSettings::from_params(&j.params).ok().filter(|x| x.kind != pn_engine::export::Kind::AudioOnly);
            self.output = set.map(|x| (j.params, Arc::new(x)));
        }
        self.output.as_ref().map(|o| o.1.clone())
    }
    /// One side: geometry, picture, everything over it.
    fn pane(&mut self, ui: &mut Ui, s: &mut Session, p: &Pane) -> Option<Pic> {
        let t = ui.theme;
        let pb = player(s, p.axis);
        let i = p.axis as usize;
        let timeline = p.axis == Axis::Timeline;
        let Some(q) = transport::timeline(s, p.axis) else {
            nothing(ui, s, p.axis, p.area);
            if timeline {
                drops::first(ui, s, p.area);
            }
            return None;
        };
        let own = vec2(q.width.max(1) as f32, q.height.max(1) as f32);
        let job = if timeline { self.output(s, &q) } else { None };
        let size = job.as_ref().map_or(own, |j| {
            let (w, h) = j.frame_size(&q);
            vec2(w as f32, h as f32)
        });
        ui.draw.push_clip(p.area);
        // (of an album the photo is the picture, not the frame that it lies in)
        // (and what it has of pixels are those of its file)
        let px = if timeline && job.is_none() { crate::photo_desk::pixels(s, &q) } else { None }.unwrap_or(size);
        // photos beside each other are looked at together: where the pointer is in one of them it is in all
        let survey = timeline && job.is_none() && crate::photo_survey::shown(s);
        let place = if survey { self.tiles.survey.lay(ui, s, &q, p.area) } else { None };
        let photo = if timeline { crate::photo_desk::framed(s, &q, place.unwrap_or(p.area.inset(p.pad)), px) } else { None };
        // what is cropped by hand, or gets lines drawn, is seen whole when that begins
        let whole = crate::photo_crop::editing(s).or_else(|| crate::photo_guides::on(s)).filter(|_| photo.is_some());
        if timeline && std::mem::replace(&mut self.whole, whole) != whole && whole.is_some() {
            self.sides[i].set_fit()
        }
        let z = photo.is_some() && self.sides[i].fitted() && s.viewer.tiles != Tiles::Lightbox && matches!(ui.peek_command(), Some(("view.fit", CmdPhase::Press | CmdPhase::Tap)));
        if z {
            ui.command_phase("view.fit");
        }
        if let Some(x) = photo {
            self.sides[i].keep_middle(x.0)
        }
        let (r, zoom) = self.sides[i].layout(ui, p.key, photo.map_or(p.area, |x| x.0), px, if photo.is_some() { 0.0 } else { p.pad });
        // another photo has another shape: at more than its whole size it is what is seen, and not what lies beside it
        let now = photo.filter(|_| place.is_none()).and_then(|_| s.clip_under_playhead()).map(|c| c.id);
        if let Some(x) = photo.filter(|_| timeline && std::mem::replace(&mut self.looked, now) != now && !self.sides[i].fitted()) {
            let by = crate::photo_desk::back_over(crate::photo_desk::on(r, x.1), p.area);
            self.sides[i].pull(ui, by)
        }
        // a photo that is seen whole: every pixel of it, where the pointer is; and back
        if z || std::mem::take(&mut self.tiles.survey.zoom) {
            let ask = if self.sides[i].fitted() { Ask::Actual } else { Ask::Fit };
            self.zoom(ui, s, ask, p.axis, place.unwrap_or(p.area))
        }
        let seen = place.unwrap_or_else(|| photo.map_or(p.area, |x| crate::photo_desk::covered(crate::photo_desk::on(r, x.1), ui.draw.scale).intersect(&p.area)));
        let id = ui.make_id((p.key, "picture"));
        // a pull that finds nothing is not a click
        let mut body = ui.interact(p.area, id, Sense::CLICK | Sense::DRAG);
        // ---------------------------------------------------------------- the frame
        // (a photo: the mask that the pointer is on, or that was just found)
        let film = if timeline && job.is_none() { crate::photo_brush::film(ui, s) } else { None };
        let key = film.or_else(|| (timeline && s.toggles.key && job.is_none()).then(|| compare::key_node(s)).flatten());
        let alone = key.filter(|_| s.viewer.key == KeyStyle::BlackWhite);
        // what this node gives on: for the whole picture, also while it plays
        let upto = (timeline && s.viewer.node && key.is_none() && job.is_none()).then(|| shown_node(s)).flatten();
        // (of a photo that is larger than the window what is on the screen comes first, where nothing else is made of it: those beside each other are drawn from whole ones)
        let (on, plain) = (r.intersect(&seen), !survey && key.is_none() && upto.is_none() && job.is_none() && !s.toggles.compare && !s.split && !s.viewer.nodes.on);
        pb.set_seen((timeline && q.album && plain && !on.is_empty()).then(|| [(on.x - r.x) / r.w, (on.y - r.y) / r.h, on.w / r.w, on.h / r.h]));
        let (frame, late, draft) = self.sides[i].update(ui, s, &pb, r, px, alone, upto, job.clone());
        let frame = frame.filter(|f| fits(f, r));
        // (in an album the picture of before is another photo while this one is developed: not shown under its name for longer than a step that is drawn at once
        // takes, which shows nothing black between them)
        let this_photo = (timeline && q.album).then(|| pn_engine::photos::photo_at(&q, wanted(&pb))).flatten();
        // (a picture says which photo it is of: the album may have changed since, or be another one)
        let another = this_photo.is_some() && late > ANOTHER && frame.as_ref().is_some_and(|f| f.photo != this_photo);
        let frame = frame.filter(|_| !another);
        // what lies in the picture goes where the output sizing takes it (handles, masks, picks)
        let sized = if timeline { pn_render::sizing::seen(&q, frame.as_ref().map_or(s.f.t, |f| f.t)).and_then(Warp::new) } else { None };
        let mut pic = Pic { area: seen, side: p.area, rect: r, size, zoom, fit: self.sides[i].fitted(), frame, late, draft, sized };
        let vis = pic.visible();
        squares(ui, s, p.area);
        ui.draw.rect(vis, t.bg_black);
        let mut base = look(ui, s, p.axis);
        let mut sides: Option<(String, String)> = None;
        if timeline && s.viewer.nodes.on && job.is_none() && !q.album {
            if let (Some(f), Some(r)) = (pic.frame.clone(), &self.renders) {
                ui.draw.rect(p.area, surround(t, s.viewer.surround));
                self.nodes.show(ui, s, r, &q, &f, p.area, &base);
            }
            ui.draw.pop_clip();
            return Some(pic);
        }
        if let Some(r) = self.renders.as_ref().filter(|_| timeline) {
            self.nodes.forget(r);
        }
        if let Some(r) = self.renders.as_ref().filter(|_| timeline) {
            if s.viewer.synced && key.is_none() && job.is_none() && !q.album {
                ui.draw.rect(p.area, surround(t, s.viewer.surround));
                self.synced.show(ui, s, r, &q, p.area, &base);
                ui.draw.pop_clip();
                return Some(pic);
            }
            self.synced.forget(r);
        }
        if survey {
            ui.draw.rect(p.area, surround(t, s.viewer.surround));
            squares(ui, s, p.area);
            let (place, shown) = (place.unwrap_or(p.area), photo.map_or(r, |x| crate::photo_desk::on(r, x.1)));
            let at = vec2((place.cx() - shown.x) / shown.w.max(1.0), (place.cy() - shown.y) / shown.h.max(1.0));
            let look = crate::photo_survey::Look { zoom: (!self.sides[i].fitted()).then_some(zoom), at };
            if let Some(r) = &self.renders {
                self.tiles.survey.show(ui, s, r, &q, pic.frame.as_ref(), p.area, &base, look)
            }
            ui.draw.pop_clip();
            return Some(pic);
        }
        if let Some(r) = self.renders.as_ref().filter(|_| timeline) {
            self.tiles.survey.forget(r);
            s.viewer.beside.clear()
        }
        if timeline && s.viewer.tiles != Tiles::Off && !s.toggles.compare && key.is_none() && job.is_none() {
            if q.album && s.viewer.tiles == Tiles::Lightbox {
                ui.draw.rect(p.area, surround(t, s.viewer.surround));
                self.tiles.album(ui, s, &q, p.area);
            } else if q.album && s.viewer.tiles == Tiles::Map {
                self.tiles.map.show(ui, s, &q, p.area);
            } else if let (Some(f), Some(r)) = (pic.frame.clone(), &self.renders) {
                ui.draw.rect(p.area, surround(t, s.viewer.surround));
                squares(ui, s, p.area);
                let order = crate::shots::order(ui);
                self.tiles.show(ui, s, r, &q, &f, p.area, &base, &mut self.compare, order);
            }
            ui.draw.pop_clip();
            return Some(pic);
        }
        if let Some(r) = self.renders.as_ref().filter(|_| timeline) {
            self.tiles.forget(r);
        }
        if let (Some(f), Some(r)) = (pic.frame.clone(), &self.renders) {
            let playing = pb.is_playing();
            let mut shown = f.clone();
            let mut other = None;
            let seq = q.id;
            if let Some(k) = key.filter(|_| alone.is_none()) {
                let pair = self.compare.pair(r, compare::KEY, Compare::want_key(s, seq, &f, k), &f, playing);
                (shown, other) = (pair.frame, pair.other);
                base.compare = match s.viewer.key {
                    KeyStyle::Split => Mode::Wipe { at: [0.5, 0.5], angle: 180.0, soft: 0.0 },
                    // (a colour is judged by itself: what it becomes is seen in what is meant)
                    _ if q.album && crate::photo_point::of(s, k) => Mode::Matte { outside: 0.2 },
                    // (of a photo what is around it is judged with it)
                    _ if q.album => Mode::Film { amount: 0.6 },
                    _ => Mode::Matte { outside: 0.25 },
                };
            } else if timeline && s.split && s.preview.is_some() && alone.is_none() && job.is_none() && !playing {
                // what is previewed stands: what it was before, at the left
                let pair = self.compare.pair(r, compare::REFERENCE, Compare::want_before(s, seq, &f), &f, playing);
                (shown, other) = (pair.frame, pair.other);
                base.compare = Mode::Wipe { at: [0.5, 0.5], angle: compare::BEFORE, soft: 0.0 };
                sides = Some((tr("viewer.before").text.to_string(), tr("viewer.after").text.to_string()));
            } else if timeline && s.toggles.compare && alone.is_none() && job.is_none() {
                match self.compare.want(s, seq, &f) {
                    Ok(w) => {
                        let pair = self.compare.pair(r, compare::REFERENCE, w, &f, playing);
                        (shown, other) = (pair.frame, pair.other);
                        base.compare = compare::mode(s, vec2(pic.rect.w * ui.draw.scale, pic.rect.h * ui.draw.scale));
                        sides = Some(compare::names(s));
                    }
                    Err(why) => ui.set_hint(tr(why).text),
                }
            } else if timeline {
                self.compare.forget(Some(r));
            }
            let shot = shot_of(&shown, &s.f.p.color);
            self.sides[i].painter.draw(ui, &shot, other.as_ref(), &base, pic.rect, vis);
            if let (Some(d), None) = (&shown.detail, &other) {
                let on = |[x, y, w, h]: [f32; 4]| rect(pic.rect.x + x * pic.rect.w, pic.rect.y + y * pic.rect.h, w * pic.rect.w, h * pic.rect.h);
                self.sides[i].detail.draw(ui, &pn_render::scopes::Source { tex: d.tex.clone(), ..shot.clone() }, None, &base, on(d.at), on(d.seen).intersect(&vis))
            }
            if other.is_none() {
                sides = sides.map(|s| (s.0, String::new()));
            }
            pic.frame = Some(shown);
        } else if let Some(c) = this_photo.filter(|_| another).and_then(|c| q.video.iter().find_map(|k| k.clips.iter().find(|x| x.id == c))) {
            // its small picture stands in, as the strip has it
            let at = photo.map_or(pic.rect, |x| crate::photo_desk::on(pic.rect, x.1));
            if let Some((tex, uv)) = crate::shots::Shots::small_of(ui, s, &q, c, at.h.min(360.0)) {
                ui.draw.image(at, &tex, &ImageOpts { uv, opaque: true, ..Default::default() });
            }
        }
        let name = if timeline { q.name.clone() } else { header::title(s, Axis::Source) };
        ui.node(id, p.key, vis, Role::Custom, &name, |n| {
            n.value(format!("{}×{} {}", size.x, size.y, header::percent(zoom)));
            n.min_hit = 1.0;
        });
        if timeline && self.offline(ui, s, &q, &pic) || !timeline && self.offline_source(ui, s, &pic) {
            ui.draw.pop_clip();
            return Some(pic);
        }
        // ---------------------------------------------------------------- over the picture
        self.overlays(ui, s, p, &q, &pic, &pb);
        if s.toggles.bypass && alone.is_none() && job.is_none() {
            overlay::bypassed(ui, &pic);
        }
        let playing = pb.is_playing();
        let handled = may_be_handled(s, ui);
        let mut busy = false;
        if timeline && q.sphere && pb.view().look.is_some() {
            // looked around in: a drag turns
            busy = around(ui, &pb, &pic, &body);
        } else if timeline && s.viewer.annotate.is_some() {
            busy = annotate::draw(ui, s, &q, &pic);
        } else if timeline && text::show(ui, s, &q, &pic) {
            busy = true;
        } else if timeline && (s.viewer.pen.is_some() || handled && (!playing || s.prefs.osc_playing)) {
            text::marks(ui, s, &q, &pic);
            busy = self.controls.show(ui, s, &q, &pic);
            if let Some(o) = self.controls.beside.take() {
                body = o;
            }
        }
        // rulers and guides lie on top of what is in the picture
        busy |= handled && rulers::show(ui, s, p.axis, &q, &pic);
        if timeline && s.split && s.preview.is_some() && key.is_none() {
            if let Some((a, b)) = sides.as_ref().filter(|x| !x.1.is_empty()) {
                let w = (ui.draw.text.width(b, T11) + 12.0).ceil();
                let hair = ui.draw.hair();
                let ink = ui.theme.text_1;
                ui.draw.rect(rect(pic.rect.cx() - hair * 0.5, vis.y, hair, vis.h), ink);
                ui.plate(vis.x + 8.0, vis.y + 8.0, a, T11);
                ui.plate(vis.r() - 8.0 - w, vis.y + 8.0, b, T11);
                ui.node(Wid::NONE, "sides", vis, Role::Text, &format!("{a} / {b}"), |_| {});
            }
        } else if timeline && s.toggles.compare && key.is_none() {
            busy |= self.wipe(ui, s, &pic, sides.as_ref());
        }
        if timeline {
            self.off_screen(ui, s, &q, &pic);
            drops::program(ui, s, p.area, vis);
        }
        let whole = photo.is_some() && pic.fit;
        if let Some(at) = (!whole).then(|| overlay::navigator(ui, s, &self.navigators[i], &pic)).flatten() {
            let area = self.sides[i].area();
            self.sides[i].center(ui, area, vec2(at.x * px.x / size.x, at.y * px.y / size.y));
        }
        overlay::waiting(ui, &pic);
        if timeline && crate::photo_grid::rejected(s) {
            ui.plate(vis.x + 6.0, vis.b() - 24.0, tr("grid.rejected").text, T10);
        }
        if timeline {
            crate::audio::voice::prompter(ui, s, p.area);
        }
        damaged(ui, s, &pic);
        if timeline {
            elsewhere(ui, s, &q, &pic);
        }
        self.pointer(ui, s, p, &q, &pic, &body, busy);
        ui.draw.pop_clip();
        Some(pic)
    }
    fn overlays(&mut self, ui: &mut Ui, s: &mut Session, p: &Pane, q: &Sequence, pic: &Pic, pb: &Arc<pn_engine::playback::Playback>) {
        if s.overlays.annotations && p.axis == Axis::Timeline {
            annotate::paint(ui, q, pb.peeked().unwrap_or(pb.position()), pic);
        }
        seen::paint(ui, s, p.axis, pb.peeked().unwrap_or(pb.position()), pic);
        if s.overlays.guides_on(p.axis) {
            overlay::guides(ui, s, pic);
        }
        rulers::paint(ui, s, p.axis, q, pic);
        if s.overlays.safe_on(p.axis) {
            overlay::safe_areas(ui, s, pic);
        }
        if s.overlays.false_color {
            overlay::legend(ui, s, pic, camera(s, p.axis));
        }
        if s.overlays.data {
            let t = pb.peeked().unwrap_or(pb.position());
            overlay::data(ui, s, p.axis, q, t, pic);
        }
    }
    /// The line, its plates and what is compared.
    fn wipe(&mut self, ui: &mut Ui, s: &mut Session, pic: &Pic, sides: Option<&(String, String)>) -> bool {
        let t = ui.theme;
        let mut busy = false;
        if s.viewer.wipe.line() {
            let name = tr(s.viewer.wipe.key()).text;
            let g = Gizmos::new(pic.flat(), pic.area);
            // (two states of a photo: where the line is says it all)
            let album = s.seq().is_some_and(|q| q.album);
            let look = OscLook { snap: s.toggles.snap, subject: !album, ..OscLook::new(name, "viewer.wipe") };
            let o = g.wipe(ui, "wipe", &s.viewer.line.into(), &look);
            if let Some(e) = &o.edit {
                s.viewer.line = e.value.into();
            }
            busy = o.busy || o.hovered;
            // (the line has no number: a double click puts it back, G-31)
            if o.open {
                s.viewer.center_line();
            }
            if busy {
                // also where nothing is chosen that could be reset
                ui.cmds.enable("object.reset", Ok(()));
                if ui.command("object.reset") {
                    s.viewer.center_line();
                }
            }
            // it is the viewer's own object, not a parameter of the project
            let other: Vec<Subject> = ui.drain::<Subject>().into_iter().filter(|m| m.0 != "viewer.wipe").collect();
            for m in other {
                ui.post(m);
            }
        } else if s.viewer.wipe == Wipe::Mix {
            let d = ParamDesc::float("mix", tr("viewer.wipe_mix").text).range(0.0, 100.0).def(50.0).unit("%").decimals(0);
            let mut v = s.viewer.mix * 100.0;
            let r = rect(pic.visible().cx() - 100.0, pic.visible().b() - 34.0, 200.0, 22.0);
            ui.draw.rrect(r.inset(-4.0), R2, t.plate);
            if ui.param_look(Place::At(r), ParamLook::Inline, &d, &mut v).changed {
                s.viewer.mix = v / 100.0;
            }
        }
        let Some((a, b)) = sides else { return busy };
        let vis = pic.visible();
        // where the two pictures are: in line with the angle of a wipe
        let (ar, br) = match s.viewer.wipe {
            Wipe::Horizontal => (Align::Left, true),
            _ => (Align::Left, false),
        };
        let _ = ar;
        ui.plate(vis.x + 8.0, vis.y + 8.0, a, T11);
        if b.is_empty() {
            return busy;
        }
        let w = (ui.draw.text.width(b, T11) + 12.0).ceil();
        if br {
            ui.plate(vis.x + 8.0, vis.b() - 26.0, b, T11);
        } else {
            ui.plate(vis.r() - 8.0 - w, vis.y + 8.0, b, T11);
        }
        ui.node(Wid::NONE, "sides", vis, Role::Text, &format!("{a} / {b}"), |_| {});
        busy
    }
    /// Clicks, menu, readout, loupe.
    fn pointer(&mut self, ui: &mut Ui, s: &mut Session, p: &Pane, q: &Sequence, pic: &Pic, body: &Response, busy: bool) {
        let vis = pic.visible();
        let timeline = p.axis == Axis::Timeline;
        let m = ui.input.mouse;
        if body.pressed && s.toggles.beside && !p.driven {
            transport::drive(s, p.axis);
        }
        let looked_at = s.page == Page::Deliver;
        // (a photo is there to be pressed wherever it is, also a rejected one: ui-spec 4.9a)
        let photo = s.clip_under_playhead().map(|c| c.id).filter(|_| timeline && s.page == Page::Photo && q.album);
        // a photo that is larger than the viewer goes along with the hand, where nothing else is pulled (a tool and a handle lie over it)
        if photo.is_some() && !pic.fit {
            if body.dragging && body.button == MouseButton::Left {
                ui.cursor(Cursor::Grabbing);
                self.sides[p.axis as usize].pull(ui, body.delta)
            } else if body.hovered && !busy {
                ui.cursor(Cursor::Grab)
            }
        }
        if body.clicked && !busy && timeline && !looked_at {
            match photo.or_else(|| controls::layer_at(s, q, pic.map().to_picture(m)).filter(|_| vis.contains(m))) {
                Some(c) => s.press_in_picture(c),
                None if s.axis() == Axis::Timeline => {
                    s.sel.clear();
                    s.sub.clear();
                    s.held = false;
                }
                None => {}
            }
            ui.relayout();
        }
        if body.double_clicked && !busy && timeline && !looked_at {
            match s.ids(Kind::Clip).last().filter(|c| s.seq().and_then(|q| q.clip(**c)).is_some_and(|c| c.kind == ClipKind::Title)) {
                Some(c) => text::edit(ui, s, *c, Some(m)),
                None => ui.run("object.open"),
            }
        }
        if let Some(c) = photo {
            let menu = body.id.child("photo");
            if body.right_clicked {
                if s.sel.contains(&Obj::Clip(c)) {
                    crate::photo_parts::up(s);
                    s.choose_clip()
                } else {
                    s.press_in_picture(c)
                }
                ui.open_context_menu(menu)
            }
            if ui.popup_open(menu) {
                crate::shots::menu(ui, s, menu)
            }
        } else if let Some(x) = ui.context_menu(body, || header::picture_menu(s)) {
            header::picture_choose(s, &x);
        }
        // ---------------------------------------------------------------- readout
        let inside = vis.contains(m) && ui.over(vis) && pic.rect.contains(m);
        if timeline {
            crate::photo_repair::in_photo(ui, s, pic);
            crate::photo_brush::ui(ui, s, pic)
        }
        let picking = timeline && crate::desk::pick::in_viewer(ui, s, p.area, pic);
        if picking && inside {
            self.magnifier(ui, s, pic, m);
        }
        if (s.viewer.probe || picking) && inside {
            let at = pic.frac(m);
            let radius = if picking { 1 } else { s.viewer.readout_radius() };
            self.readout.ask(ui, s, pic, at, radius);
            if s.viewer.probe && !busy {
                self.source_side.show(ui, s, pic, m, self.readout.value(), radius, timeline);
            }
        } else if p.driven {
            self.readout.clear();
        }
    }
    /// 9 x 9 pixels around the pointer, 12 pt each (C-26).
    fn magnifier(&mut self, ui: &mut Ui, s: &Session, pic: &Pic, m: Vec2) {
        let Some(f) = &pic.frame else { return };
        let t = ui.theme;
        let (w, h) = (f.tex.width() as f32, f.tex.height() as f32);
        let at = pic.frac(m);
        let px = vec2((at.x * w).floor().clamp(0.0, w - 1.0), (at.y * h).floor().clamp(0.0, h - 1.0));
        const D: f32 = 108.0;
        let mut x = m.x + 20.0;
        let mut y = m.y + 20.0;
        if x + D > pic.area.r() {
            x = m.x - 20.0 - D;
        }
        if y + D > pic.area.b() {
            y = m.y - 20.0 - D;
        }
        let b = ui.draw.snap_rect(rect(x, y, D, D));
        let c = D / 9.0;
        ui.draw.rect(b.inset(-1.0), t.osc_casing);
        ui.draw.rect(b, t.bg_black);
        // the pixel under the pointer in the middle cell
        let r = rect(b.x + (4.0 - px.x) * c, b.y + (4.0 - px.y) * c, w * c, h * c);
        self.loupe.draw(ui, &shot_of(f, &s.f.p.color), None, &ViewerParams::new([0.0; 4], [0.0; 4]), r, b);
        let mid = rect(b.x + 4.0 * c, b.y + 4.0 * c, c, c);
        ui.draw.stroke(mid.inset(-1.0), 0.0, 1.0, t.osc_casing);
        ui.draw.stroke(mid, 0.0, 1.0, t.osc_line);
        ui.node(Wid::NONE, "loupe", b, Role::Custom, tr("viewer.loupe").text, |_| {});
    }
    /// A held target that is not in the picture: its live thumbnail and the way to it (G-06).
    fn off_screen(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, pic: &Pic) {
        let v = away(s);
        let Some(c) = v.last() else {
            if let Some(r) = &self.renders {
                r.clear(THUMB);
            }
            return;
        };
        let t = ui.theme;
        let k = ui.draw.scale;
        let vis = pic.visible();
        if vis.w < 260.0 || vis.h < 120.0 {
            return;
        }
        let a = pic.size.x / pic.size.y.max(1.0);
        let (w, h) = if a >= 96.0 / 54.0 { (96.0, (96.0 / a).round()) } else { ((54.0 * a).round(), 54.0) };
        let name = tr("viewer.go").text;
        let bw = (ui.draw.text.width(name, T11.weight(500)) + 16.0).ceil();
        let pw = w.max(bw).max(96.0) + 12.0;
        let plate = ui.draw.snap_rect(rect(vis.r() - 12.0 - pw, vis.y + 12.0, pw, h + 6.0 + 18.0 + 6.0 + 18.0 + 6.0));
        ui.draw.rrect(plate, R3, t.plate_drag);
        let th = rect(plate.cx() - w * 0.5, plate.y + 6.0, w, h);
        ui.draw.rect(th, t.bg_black);
        let at = s.f.t.clamp(c.start, (c.end() - q.rate.frame_dur()).max(c.start));
        let want = Want::Frame {
            project: s.f.p.clone(),
            seq: q.id,
            t: at,
            w: (w * k).round() as u32,
            h: (h * k).round() as u32,
            only: Some(c.id),
            ungraded: s.toggles.bypass,
            key: None,
            draft: true,
        };
        if let Some(d) = self.renders.as_ref().and_then(|r| r.get(THUMB, want).0) {
            if let Some(shot) = &d.shot {
                self.thumb.draw(ui, shot, None, &ViewerParams::new([0.0; 4], [0.0; 4]), th, th);
            }
        }
        let nr = rect(plate.x + 6.0, th.b() + 4.0, plate.w - 12.0, 18.0);
        ui.draw.text_elided(nr, crate::objects::clip_name(c), T10, t.text_1, Align::Center, Elide::Middle);
        ui.node(Wid::NONE, "offscreen", plate, Role::Group, crate::objects::clip_name(c), |_| {});
        if Button::new(Caption::keyed("goToTarget", name)).small().at(rect(plate.cx() - bw * 0.5, nr.b() + 4.0, bw, 18.0)).show(ui).clicked {
            go_to_target(s);
            ui.relayout();
        }
    }
    /// Topmost clip under the playhead has no file.
    fn offline(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, pic: &Pic) -> bool {
        let t = player(s, Axis::Timeline).position();
        let top = q.video.iter().rev().filter(|k| !k.muted).find_map(|k| k.at(t).map(|x| x.1.clone()).filter(|c| c.enabled && c.kind != ClipKind::Adjustment));
        let Some(m) = top.filter(|c| c.kind == ClipKind::Media).and_then(|c| s.f.p.media.get(&c.media).cloned()).filter(|m| m.offline) else { return false };
        offline(ui, pic, &m, s.page == Page::Photo);
        true
    }
    fn offline_source(&mut self, ui: &mut Ui, s: &mut Session, pic: &Pic) -> bool {
        let Some(m) = s.skimmed().cloned().or_else(|| s.source_item()).filter(|m| m.offline) else { return false };
        offline(ui, pic, &m, false);
        true
    }
}
/// Surround only, or what to do about it (7.7).
fn nothing(ui: &mut Ui, s: &Session, axis: Axis, area: Rect) {
    // what to do about it stands where it is done: in the timeline and the browser
    let key = match axis {
        Axis::Source => "viewer.no_source",
        Axis::Timeline if s.page != Page::Media => "viewer.no_timeline",
        Axis::Timeline => "viewer.nothing",
    };
    let text = tr(key).text;
    let t = ui.theme;
    let r = rect(area.x + 8.0, area.cy() - 8.0, area.w - 16.0, 16.0);
    ui.draw.text_in(r, text, T11, t.text_3, Align::Center);
    ui.node(Wid::NONE, "nothing", r, Role::Text, text, |_| {});
}
/// The selected job renders another timeline than the one that is open.
fn elsewhere(ui: &mut Ui, s: &Session, q: &Sequence, pic: &Pic) {
    let Some(id) = output_job(s).map(|j| j.sequence).filter(|id| *id != 0 && *id != q.id) else { return };
    let name = s.f.p.sequences.glance(&id).map_or("?".to_string(), |q| q.name);
    let text = trf("viewer.other_timeline", &[("name", &name)]);
    let row = if pic.frame.as_ref().is_some_and(|f| !f.faults.is_empty()) { 1.0 } else { 0.0 };
    plate(ui, pic, row, "elsewhere", "timeline", ui.theme.text_2, &text, "");
}
/// Media in this frame that cannot be read, whose data is damaged, or that is late (the picture is the last one there was).
fn damaged(ui: &mut Ui, s: &Session, pic: &Pic) {
    let Some(f) = pic.frame.as_ref().filter(|f| !f.faults.is_empty()) else {
        // (a photo that is there in part says nothing of it)
        if let Some(m) = crate::photo_desk::cut(ui, s) {
            let text = trf("viewer.photo_cut", &[("names", &m.name)]);
            plate(ui, pic, 0.0, "damaged", "warning", ui.theme.err, &text, &m.path)
        }
        return;
    };
    let mut ids: Vec<_> = f.faults.iter().map(|x| x.media).collect();
    ids.dedup();
    let names: Vec<&str> = ids.iter().take(3).map(|i| s.f.p.media.get(i).map_or("?", |m| &*m.name)).collect();
    let worst = f.faults.iter().find(|x| !x.late() && !x.shown).or(f.faults.iter().find(|x| x.shown)).unwrap_or(&f.faults[0]);
    let (node, key, icon, ink) = match worst {
        x if x.late() => ("late", "viewer.late", "clock", ui.theme.text_2),
        x if x.shown => ("damaged", "viewer.damaged", "warning", ui.theme.err),
        x => {
            let key = match x.fault.word() {
                "missing" => "viewer.missing",
                "not_mounted" => "viewer.not_mounted",
                "forbidden" => "viewer.forbidden",
                _ if s.page == Page::Photo => "viewer.photo_unreadable",
                _ => "viewer.unreadable",
            };
            ("damaged", key, "warning", ui.theme.err)
        }
    };
    let text = trf(key, &[("names", &names.join(", "))]);
    plate(ui, pic, 0.0, node, icon, ink, &text, &worst.text);
}
/// A line of words at the top of the picture.
#[allow(clippy::too_many_arguments)]
fn plate(ui: &mut Ui, pic: &Pic, row: f32, key: &'static str, icon: &'static str, ink: Color, text: &str, value: &str) {
    let (t, vis) = (ui.theme, pic.visible());
    // in the corner: the middle of the edge belongs to the rotation handle
    let w = (ui.draw.text.width(text, T11) + 34.0).min(vis.w - 28.0).max(0.0);
    let mut r = rect(vis.x + 14.0, vis.y + 14.0 + row * 26.0, w, 22.0);
    ui.draw.rrect(r, R2, t.plate);
    ui.node(Wid::NONE, key, r, Role::Text, text, |n| {
        n.value(value.to_string());
    });
    ui.draw.icon(r.cut_l(24.0).inset(4.0), icon, 14.0, ink);
    r.cut_r(8.0);
    ui.draw.text_elided(r, text, T11, t.text_1, Align::Left, Elide::End);
}
fn offline(ui: &mut Ui, pic: &Pic, m: &MediaItem, photo: bool) {
    let t = ui.theme;
    let r = pic.visible();
    ui.draw.rect(r, t.bg_lane);
    ui.draw.push_clip(r);
    let step = 8.0 * std::f32::consts::SQRT_2;
    let mut x = r.x - r.h;
    while x < r.r() {
        ui.draw.line_butt(vec2(x, r.b()), vec2(x + r.h, r.y), 2.0, t.hist_fill);
        x += step;
    }
    ui.draw.pop_clip();
    let mut c = rect(r.x + 12.0, (r.cy() - 62.0).max(r.y + 4.0), r.w - 24.0, 124.0);
    ui.draw.icon(c.cut_t(48.0), "offline", 48.0, t.err);
    c.cut_t(8.0);
    let text = tr(if photo { "viewer.photo_gone" } else { "viewer.offline" }).text;
    let l = c.cut_t(16.0);
    ui.draw.text_in(l, text, T13.weight(600), t.text_1, Align::Center);
    let l = c.cut_t(18.0);
    ui.draw.text_elided(l, &m.path, T11, t.text_3, Align::Center, Elide::Middle);
    ui.node(Wid::NONE, "offline", r, Role::Text, text, |n| {
        n.value(m.path.to_string());
    });
    c.cut_t(8.0);
    let row = c.cut_t(22.0);
    let name = ui.cmds.label("media.relink");
    let w = (ui.draw.text.width(&name, T11.weight(500)) + 40.0).ceil();
    Button::cmd("media.relink").at(rect(row.cx() - w * 0.5, row.y, w, 22.0)).show(ui);
}
/// Video clips of a held target, when none of them is in the picture.
pub fn away(s: &Session) -> Vec<ClipRef> {
    let p = s.picked();
    if p.video().any(|c| c.start <= s.f.t && s.f.t < c.end()) { vec![] } else { p.video().cloned().collect() }
}
fn go_to_target(s: &mut Session) {
    let v = away(s);
    let Some(c) = v.last() else { return };
    let t = s.f.t.clamp(c.start, (c.end() - s.rate().frame_dur()).max(c.start));
    s.push_back();
    s.place_playhead(t, false);
}
/// The subject's bounds in frame pixels.
pub fn subject_rect(s: &Session, q: &Sequence) -> Option<Rect> {
    let of = |g: BoxGeom| {
        let c = [0u8, 1, 2, 3].map(|i| g.corner(i));
        let x = c.map(|p| p.x);
        let y = c.map(|p| p.y);
        let lo = |v: [f32; 4]| v.into_iter().fold(f32::MAX, f32::min);
        let hi = |v: [f32; 4]| v.into_iter().fold(f32::MIN, f32::max);
        rect(lo(x), lo(y), hi(x) - lo(x), hi(y) - lo(y))
    };
    match controls::subject(s) {
        What::Clip(c) | What::Crop(c) => q.clip(c).filter(|c| controls::shown(s, c)).map(|c| of(Placed::of(&s.f.p, q, c, s.f.t).geom())),
        What::Title(c) => {
            let c = q.clip(c).filter(|c| controls::shown(s, c))?;
            let b = controls::measured(q, c, s.f.t);
            Some(of(controls::title_geom(&Placed::of(&s.f.p, q, c, s.f.t), &b)))
        }
        What::Window(o, n, w) => {
            let x = s.node(o, n)?.windows.iter().find(|x| x.id == w)?.clone();
            let t = q.clip(o).map_or(s.f.t, |c| c.local_time(s.f.t));
            controls::window_rect(s, q, o, &x, t)
        }
        _ => None,
    }
}

pub const STRINGS: &[Entry] = &[
    ("viewer.source", "Source", "源"),
    ("viewer.timecode", "Timecode", "时间码"),
    ("viewer.duration", "Duration", "时长"),
    ("viewer.timeline_duration", "Timeline duration", "时间线时长"),
    ("viewer.shuttle", "Shuttle", "穿梭"),
    ("viewer.jog", "Jog", "慢转"),
    ("viewer.level", "Level", "电平"),
    ("viewer.scrub", "Scrub bar", "搓动条"),
    ("viewer.hint_axis", "Press to place the playhead, drag to scrub", "按下放置播放头，拖动搓动"),
    ("viewer.hint_key", "Animated: the change sets a keyframe at the playhead", "已有动画：更改会在播放头处写入关键帧"),
    ("viewer.in_to_out", "In to out", "入点到出点"),
    ("viewer.in", "In", "入点"),
    ("viewer.out", "Out", "出点"),
    ("viewer.zoom", "Zoom", "缩放"),
    ("viewer.fit", "Fit", "适合"),
    ("viewer.version", "Version", "版本"),
    ("viewer.overlays", "Overlays", "叠层"),
    ("viewer.dropped", "Dropped {n} frames", "掉帧 {n}"),
    ("viewer.trim", "Trim", "修剪"),
    ("viewer.angle", "Angle", "机位"),
    ("viewer.agent", "An agent is working", "智能体正在操作"),
    ("viewer.no_sound", "No sound: device not running", "无声：音频设备未运行"),
    ("viewer.other_timeline", "This job renders another timeline: {name}", "此任务渲染另一条时间线：{name}"),
    ("viewer.output_only", "Deliver shows the picture as it will be written", "交付页显示将要写出的画面"),
    ("viewer.title_text", "Title text", "标题文字"),
    ("viewer.skim", "Skim", "扫视"),
    ("viewer.preview", "Preview", "预览"),
    ("viewer.before", "Before", "之前"),
    ("viewer.after", "After", "之后"),
    ("viewer.compare_on", "Compare", "比较"),
    ("viewer.compare_with", "Compare with", "比较对象"),
    ("viewer.bypassed", "Bypassed", "旁路"),
    ("viewer.bypass_begun", "The picture is bypassed: no grades or effects are shown. P ends it.", "旁路开着：画面不显示调色和特效，按 P 关闭"),
    ("viewer.bypass_ended", "Bypass is off, so that your change can be seen", "已关闭旁路，才能看到改动"),
    ("viewer.key_on", "Key", "键"),
    ("viewer.solo", "Solo", "独奏"),
    ("viewer.false_color", "False colour", "伪色"),
    ("viewer.peaking", "Peaking", "峰值"),
    ("viewer.zebra", "Zebra", "斑马纹"),
    ("viewer.gamut", "Gamut", "色域"),
    ("viewer.limits", "Limits", "限值"),
    ("viewer.lut", "LUT {name}", "LUT {name}"),
    ("viewer.lut_gone", "LUT is missing: {name}", "缺少 LUT：{name}"),
    ("viewer.network", "Network is missing: {name}", "缺少模型：{name}"),
    ("viewer.illegal", "Illegal", "非法值"),
    ("viewer.crushed", "Crushed", "死黑"),
    ("viewer.clipped", "Clipped", "过曝"),
    ("viewer.safe", "Safe areas", "安全框"),
    ("viewer.guides", "Guides", "参考线"),
    ("viewer.data", "Data", "数据"),
    ("viewer.controls_off", "Controls off", "控件关"),
    ("viewer.proxy", "Proxy", "代理"),
    ("viewer.draft", "Draft", "低清"),
    ("viewer.motion", "Motion path", "运动路径"),
    ("viewer.motion_key", "Keyframe of the position", "位置关键帧"),
    ("viewer.motion_arm", "Curve of the path", "路径的曲线"),
    ("viewer.node_on", "Output of {name}", "{name} 的输出"),
    ("viewer.format", "Size and frame rate", "尺寸和帧率"),
    ("viewer.fps", "{n} fps", "{n} 帧/秒"),
    ("viewer.fps_of", "{n} / {of} fps", "{n} / {of} 帧/秒"),
    ("viewer.colour_own", "the node's own space", "节点自身的空间"),
    ("viewer.colour_unknown", "Unknown colour space “{id}”: {shown}", "未知色彩空间“{id}”：按 {shown}"),
    ("viewer.away", "Not on screen", "不在画面中"),
    ("viewer.go", "Go to it", "转到"),
    ("viewer.wipe_style", "Style", "样式"),
    ("viewer.wipe_v", "Vertical wipe", "垂直划像"),
    ("viewer.wipe_h", "Horizontal wipe", "水平划像"),
    ("viewer.wipe_d", "Diagonal wipe", "对角划像"),
    ("viewer.wipe_mix", "Mix", "混合"),
    ("viewer.wipe_diff", "Difference", "差值"),
    ("viewer.wipe_side", "Side by side", "左右并列"),
    ("viewer.wipe_grid", "Grid", "网格"),
    ("viewer.reference", "Reference", "参考"),
    ("viewer.current", "Current", "当前"),
    ("viewer.ungraded", "Ungraded", "未调色"),
    ("viewer.without", "Without {name}", "不含 {name}"),
    ("viewer.without_node", "Without this node", "不含此节点"),
    ("viewer.still", "Still", "静帧"),
    ("viewer.no_still", "The reference still is gone: choose another reference", "参考静帧已不存在：请选择其他参考"),
    ("viewer.no_version", "The clip has no such version: choose another reference", "片段没有这个版本：请选择其他参考"),
    ("viewer.channel", "Channel", "通道"),
    ("viewer.ch_rgb", "Colour", "彩色"),
    ("viewer.ch_r", "Red", "红"),
    ("viewer.ch_g", "Green", "绿"),
    ("viewer.ch_b", "Blue", "蓝"),
    ("viewer.ch_y", "Luma", "亮度"),
    ("viewer.ch_a", "Alpha", "透明度"),
    ("viewer.ch_s", "Saturation", "饱和度"),
    ("viewer.resolution", "Playback resolution", "播放分辨率"),
    ("viewer.res_auto", "Automatic", "自动"),
    ("viewer.res_full", "Full", "全分辨率"),
    ("viewer.res_half", "Half", "二分之一"),
    ("viewer.res_quarter", "Quarter", "四分之一"),
    ("viewer.surround", "Surround", "底色"),
    ("viewer.stopped_on_drop", "Stopped: a frame was dropped", "已停止：发生丢帧"),
    ("viewer.timecode", "Timecode", "时间码"),
    ("viewer.data_file", "File", "文件"),
    ("viewer.data_info", "Format", "格式"),
    ("viewer.sur_checker", "Checker", "棋盘格"),
    ("viewer.sur_black", "Black", "黑"),
    ("viewer.sur_dim", "Dim", "微暗"),
    ("viewer.key_style", "Key view", "键的显示"),
    ("viewer.key_highlight", "Highlight", "突出"),
    ("viewer.key_bw", "Black and white", "黑白"),
    ("viewer.key_split", "Split", "分屏"),
    ("viewer.safe_broadcast", "93 / 90 %", "93 / 90 %"),
    ("viewer.safe_legacy", "90 / 80 %", "90 / 80 %"),
    ("viewer.safe_social", "Social apps", "社交应用"),
    ("viewer.safe_43", "4:3 centre", "4:3 中央"),
    ("viewer.aspect", "Aspect", "画幅"),
    ("viewer.no_aspect", "No aspect", "无画幅"),
    ("viewer.mask", "Mask", "遮罩"),
    ("viewer.thirds", "Thirds", "三分"),
    ("viewer.grid", "Grid", "网格"),
    ("viewer.diagonals", "Diagonal", "对角"),
    ("viewer.center", "Centre", "中心"),
    ("viewer.fc_display", "Display", "显示"),
    ("viewer.fc_stops", "Stops", "档位"),
    ("viewer.fc_camera", "Camera", "摄影机"),
    ("viewer.peaking_color", "Peaking colour", "峰值颜色"),
    ("viewer.white", "White", "白"),
    ("viewer.red", "Red", "红"),
    ("viewer.green", "Green", "绿"),
    ("viewer.blue", "Blue", "蓝"),
    ("viewer.sensitivity", "Sensitivity", "灵敏度"),
    ("viewer.desaturate", "Less colour", "降低饱和"),
    ("viewer.zebra_above", "Above", "以上"),
    ("viewer.zebra_range", "Range", "范围"),
    ("viewer.level_high", "Level", "电平"),
    ("viewer.level_mid", "Centre", "中心"),
    ("viewer.level_width", "± Width", "± 宽度"),
    ("viewer.gamut_output", "Output", "输出"),
    ("viewer.probe", "Pixel readout", "像素读数"),
    ("viewer.loupe", "Loupe", "放大镜"),
    ("viewer.legend", "False colour legend", "伪色图例"),
    ("viewer.navigator", "Navigator", "导航"),
    ("viewer.px", "Pixel", "像素"),
    ("viewer.linear", "Linear", "线性"),
    ("viewer.stops", "Stops", "档"),
    ("viewer.data_rec", "Record", "录制"),
    ("viewer.data_src", "Source", "源"),
    ("viewer.data_clip", "Clip", "片段"),
    ("viewer.data_reel", "Reel", "卷号"),
    ("viewer.offline", "Media offline", "媒体离线"),
    ("viewer.unreadable", "Cannot be read here: {names}", "此处无法读取：{names}"),
    ("viewer.photo_gone", "The photo is not where it was", "照片不在原来的位置"),
    ("viewer.photo_unreadable", "The file is damaged and cannot be read: {names}", "文件已损坏，无法读取：{names}"),
    ("viewer.photo_cut", "The file is damaged, a part of the photo is missing: {names}", "文件已损坏，照片缺了一部分：{names}"),
    ("viewer.missing", "Missing here: {names}", "此处素材缺失：{names}"),
    ("viewer.not_mounted", "Not available here, the volume is not mounted: {names}", "此处素材不可用，磁盘未挂载：{names}"),
    ("viewer.forbidden", "No permission to read here: {names}", "此处素材没有读取权限：{names}"),
    ("viewer.late", "Late, the last picture stays: {names}", "画面稍晚，先保留上一幅：{names}"),
    ("viewer.damaged", "Damaged here, another picture stands in: {names}", "此处数据损坏，以相邻画面代替：{names}"),
    ("viewer.no_timeline", "No timeline", "没有时间线"),
    ("viewer.no_source", "Select a media item to see it here", "选择素材以在此查看"),
    ("viewer.nothing", "Nothing to show", "没有可显示的内容"),
    ("viewer.cannot_render", "Cannot render the picture: {why}", "无法渲染画面：{why}"),
    ("viewer.no_hdr", "Display is not in HDR mode", "显示器未处于 HDR 模式"),
    ("viewer.system_settings", "System settings", "系统设置"),
    ("viewer.locked", "The track is locked", "轨道已锁定"),
    ("viewer.no_free_track", "No free track above for a copy", "上方没有可放副本的空轨道"),
    ("viewer.n_clips", "{what} · {n} clips", "{what} · {n} 个片段"),
    ("viewer.shape", "Shape", "形状"),
    ("viewer.stroke", "Stroke", "笔画"),
    ("viewer.pick_thing", "Pick what is there", "拾取此处"),
    ("viewer.track_point", "Track point", "跟踪点"),
    ("reason.empty_timeline", "The timeline is empty", "时间线是空的"),
    ("reason.not_playing", "Nothing plays", "没有在播放"),
    ("reason.not_played", "Nothing was played yet", "还没有播放过"),
    ("reason.no_such_speed", "There is no further speed", "没有更多速度"),
    ("reason.no_in", "There is no in point", "没有入点"),
    ("reason.no_out", "There is no out point", "没有出点"),
    ("reason.no_marks", "There is no in or out point", "没有入点和出点"),
    ("reason.no_markers", "There are no markers", "没有标记"),
    ("reason.no_more_markers", "No further marker in this direction", "这个方向没有更多标记"),
    ("reason.no_media", "The clip has no media", "片段没有媒体"),
    ("reason.no_place", "No earlier place to go to", "没有可前往的位置"),
    ("reason.no_keyframe", "No keyframe in this direction", "这个方向没有关键帧"),
    ("reason.no_edit", "No edit point in this direction", "这个方向没有剪辑点"),
    ("reason.no_stills", "No stills yet: press G to grab one", "还没有静帧：按 G 抓取"),
];

/// Looking around in a picture of everything: what is under the pointer stays under it while it is dragged. True: it is.
fn around(ui: &mut Ui, pb: &pn_engine::playback::Playback, pic: &Pic, body: &Response) -> bool {
    let (Some([yaw, pitch, fov]), true) = (pb.view().look, body.dragging) else { return body.held };
    let d = body.delta;
    // degrees of a point in the middle
    let k = fov / pic.rect.w.max(1.0);
    pb.set_look(Some([(yaw - d.x * k).rem_euclid(360.0), (pitch + d.y * k).clamp(-90.0, 90.0), fov]), pb.view().eye);
    ui.repaint();
    true
}
