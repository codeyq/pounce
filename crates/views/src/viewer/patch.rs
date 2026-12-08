//! A colour in the place of the picture, while a display is calibrated (hw-probe): codes of the output, drawn as a picture of them is drawn. Without the LUT of the surface while the
//! display is measured; with the one that is being made while that is looked at.
use super::picture::Painter;
use crate::session::Session;
use pn_commands::calibration::Shown;
use pn_gpu::{DisplayCodes, Fmt, Tex, gpu};
use pn_render::scopes::Source as Shot;
use pn_render::viewer::{MonitorLut, ViewerParams};
use pn_ui::core::WindowId;
use pn_ui::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct Patches {
    tex: Option<([f64; 3], Tex)>,
    painters: HashMap<WindowId, Painter>,
}
impl Patches {
    /// `video`: the display gets video levels.
    pub fn show(&mut self, ui: &mut Ui, s: &Session, p: &Shown, area: Rect, black: Color, video: Option<Arc<DisplayCodes>>) {
        ui.draw.rect(area, black);
        if self.tex.as_ref().is_none_or(|t| t.0 != p.code) {
            let px = [p.code[0] as f32, p.code[1] as f32, p.code[2] as f32, 1.0];
            let all: Vec<u8> = [px; 64].iter().flatten().flat_map(|v| v.to_ne_bytes()).collect();
            self.tex = Some((p.code, gpu().main.texture_from(8, 8, Fmt::RGBA32Float, &all)))
        }
        let Some((_, tex)) = &self.tex else { return };
        let mut look = ViewerParams::new([0.0; 4], [0.0; 4]);
        (look.split_line, look.video) = (false, video);
        if let Some(l) = &p.lut {
            let w = ui.waker();
            // (a colour without the LUT would be read as one with it: nothing is shown until it is there)
            match pn_render::luts::LutStore::global().soon(l, move || w.wake()) {
                Some(Ok(t)) => look.lut = Some(MonitorLut(t)),
                _ => return,
            }
        }
        let k = (p.area.clamp(0.01, 1.0) as f32).sqrt();
        let r = ui.draw.snap_rect(area.centered((area.w * k).ceil(), (area.h * k).ceil()));
        let c = &s.f.p.color;
        let rendering = pn_render::Rendering { drt: pn_color::Drt::parse(&c.drt), peak: c.peak_nits, white: c.paper_white, contrast: c.contrast, ..Default::default() };
        let shot = Shot { tex: tex.clone(), space: pn_color::space(&p.space), rendering };
        let painter = self.painters.entry(ui.window_id()).or_default().clone();
        painter.draw(ui, &shot, None, &look, r, area);
        ui.node(Id::NONE, "patch", r, Role::Custom, tr("calib.title").text, |n| {
            n.value(p.code.map(|v| num!("{v:.4}")).join(" "));
        });
    }
}
