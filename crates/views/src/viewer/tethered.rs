//! What a camera on a cable sees now, in the place of the photo (photo-tether).
use super::picture::{PAD, Painter, Side};
use crate::session::Session;
use pn_base::{rect, vec2};
use pn_engine::tether::Seen;
use pn_gpu::{Fmt, Tex, gpu};
use pn_render::scopes::Source as Shot;
use pn_render::viewer::ViewerParams;
use pn_ui::prelude::*;

#[derive(Default)]
pub struct Tethered {
    tex: Option<(u64, Tex)>,
    painter: Painter,
}
impl Tethered {
    pub fn show(&mut self, ui: &mut Ui, s: &Session, seen: &Seen, area: Rect) {
        let m = &seen.1;
        if m.w == 0 || m.h == 0 {
            return;
        }
        if self.tex.as_ref().is_none_or(|t| t.0 != seen.0) {
            self.tex = Some((seen.0, gpu().main.texture_from(m.w, m.h, Fmt::RGBA32Float, bytemuck::cast_slice(&m.px))))
        }
        let Some((_, tex)) = &self.tex else { return };
        let k = ui.draw.scale;
        let f = Side::fit_px(area, vec2(m.w as f32, m.h as f32), k, PAD);
        let r = rect(f[0] / k, f[1] / k, f[2] / k, f[3] / k);
        let mut look = ViewerParams::new([0.0; 4], [0.0; 4]);
        look.split_line = false;
        look.lut = super::monitor_lut(ui, s, "viewer");
        let shot = Shot { tex: tex.clone(), space: pn_color::space("srgb"), rendering: Default::default() };
        self.painter.clone().draw(ui, &shot, None, &look, r, area);
        ui.node(Id::NONE, "tethered", r, Role::Image, tr("tether.live").text, |n| {
            n.value(format!("{}×{}", m.w, m.h));
        });
    }
}
