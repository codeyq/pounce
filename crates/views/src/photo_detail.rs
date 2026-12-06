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
    ("photo.sharpening_first", "Sharpening comes first", "请先设置锐化数量"),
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
/// What makes a part of a photo sharp or soft, and what else of this tab a part can have: all but what is of the edges of the photo.
pub(crate) const PART: [&str; 3] = ["sharpen", "sharpen_radius", "blur"];
pub(crate) const PART_FX: [&str; 4] = ["texture", "clarity", "dehaze", "grain"];
pub fn ui(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, r: Rect) {
    ScrollArea::vertical("photo").gap(0.0).show(ui, r, |ui| {
        let nodes = s.target_nodes();
        // a part of a photo is as its node makes it; what is laid over the whole photo is not offered for it
        if s.target_node().and_then(|(k, n)| s.node(k, n)).is_some_and(pn_commands::tools::photo_parts::is_mask) {
            if let Some(mut p) = Params::of(s, &nodes, false, |d| NOISE.contains(&d.id) || PART.contains(&d.id) || PART_FX.contains(&d.id)) {
                PART.iter().chain(&NOISE).chain(&PART_FX).for_each(|id| row(ui, &mut p, id));
                p.apply(ui, s)
            }
            return;
        }
        // the amount, and beside it how wide it is and where (always: one sets them before or after the amount, as photographers do)
        ["photo.sharpening", "photo.sharpening_radius", "photo.sharpening_masking"].iter().for_each(|k| effect(ui, s, c, k));
        let Some(mut p) = Params::of(s, &nodes, false, |d| NOISE.contains(&d.id)) else { return };
        NOISE.iter().for_each(|id| row(ui, &mut p, id));
        p.apply(ui, s);
        let r = ui.alloc_fill(32.0).inset2(dim::PAD, 3.0);
        Button::cmd("photo.denoise").at(r).show(ui);
        let r = ui.alloc_fill(32.0).inset2(dim::PAD, 3.0);
        Button::cmd("photo.enlarge").at(r).show(ui);
        ["photo.texture", "photo.clarity", "photo.dehaze"].iter().for_each(|k| effect(ui, s, c, k));
        if head(ui, "photo.effects") {
            crate::photo_blur::ui(ui, s, c);
            effect(ui, s, c, "photo.vignette");
            effect(ui, s, c, "photo.grain")
        }
    });
}
