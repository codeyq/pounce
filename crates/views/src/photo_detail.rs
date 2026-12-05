//! Detail of a photo or of its set: sharpening, noise, presence, and effects over the whole picture.
use crate::params::Params;
use crate::photo_desk::{effect, head, row};
use crate::session::Session;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("photo.sharpening", "Sharpening", "锐化"),
    ("photo.sharpening_radius", "Radius", "半径"),
    ("photo.sharpening_masking", "Masking", "蒙版限制"),
    ("photo.noise_luminance", "Luminance noise", "明亮度降噪"),
    ("photo.noise_colour", "Colour noise", "颜色降噪"),
    ("photo.effects", "Effects", "效果"),
    ("photo.dehaze", "Dehaze", "去雾"),
    ("photo.clarity", "Clarity", "清晰度"),
    ("photo.texture", "Texture", "纹理"),
    ("photo.vignette", "Vignette", "暗角"),
    ("photo.grain", "Grain", "颗粒"),
];
pub(crate) const NOISE: [&str; 2] = ["nr_luma", "nr_chroma"];
pub fn ui(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, r: Rect) {
    ScrollArea::vertical("photo").gap(0.0).show(ui, r, |ui| {
        effect(ui, s, c, "photo.sharpening", 0.0);
        if crate::photo_desk::now(s, c, "sharpening") > 0.0 {
            effect(ui, s, c, "photo.sharpening_radius", 0.0);
            effect(ui, s, c, "photo.sharpening_masking", 0.0)
        }
        let nodes = s.target_nodes();
        let Some(mut p) = Params::of(s, &nodes, false, |d| NOISE.contains(&d.id)) else { return };
        NOISE.iter().for_each(|id| row(ui, &mut p, id));
        p.apply(ui, s);
        let r = ui.alloc_fill(32.0).inset2(dim::PAD, 3.0);
        Button::cmd("photo.denoise").at(r).show(ui);
        ["photo.texture", "photo.clarity", "photo.dehaze"].iter().for_each(|k| effect(ui, s, c, k, -100.0));
        if head(ui, "photo.effects") {
            effect(ui, s, c, "photo.vignette", -100.0);
            effect(ui, s, c, "photo.grain", 0.0)
        }
    });
}
