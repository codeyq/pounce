//! The light of a photo or of its set: exposure, contrast, the tones, the curve.
use crate::desk::{cap, curves, source};
use crate::params::Params;
use crate::photo_desk::{head, row};
use crate::session::Session;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("photo.as_camera", "As in the camera", "相机画面"),
    ("photo.tone", "Auto", "自动"),
];
/// In the order in which a photo is usually developed.
pub(crate) const LIGHT: [&str; 7] = ["exposure", "contrast", "highlights", "shadows", "whites", "blacks", "mid_detail"];
/// What the curves of the page remember between two pictures of the window.
#[derive(Default)]
struct Kept {
    curves: curves::State,
    input: source::Input,
}
pub fn ui(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, r: Rect) {
    ScrollArea::vertical("photo").gap(0.0).show(ui, r, |ui| {
        // what it looked like in the camera, and what a screen has room for
        let mut b = ui.alloc_fill(32.0).inset2(dim::PAD, 4.0);
        let w = ((b.w - 6.0) * 0.5).floor();
        for (id, name) in [("photo.auto", "photo.as_camera"), ("grade.auto", "photo.tone")] {
            let r = b.cut_l(w);
            b.cut_l(6.0);
            let why = ui.cmds.reason(id).map(str::to_string);
            if Button::new(cap(name)).icon("wheel").small().unavailable(why.as_deref()).at(r).show(ui).clicked {
                ui.run(id)
            }
        }
        let nodes = s.target_nodes();
        let Some(mut p) = Params::of(s, &nodes, false, |d| LIGHT.contains(&d.id) || matches!(d.group, "curves" | "softclip")) else { return };
        LIGHT.iter().for_each(|id| row(ui, &mut p, id));
        if head(ui, "desk.curves") {
            let w = ui.avail().w;
            let r = ui.alloc_fill((w - 2.0 * dim::PAD).min(280.0) + 28.0).inset2(dim::PAD, 4.0);
            let id = ui.make_id("curves");
            let mut k = std::mem::take(ui.state::<Kept>(id));
            let input = k.input.get(ui, s);
            ui.scope("curves", |ui| curves::square(ui, s, c, &mut k.curves, &p, input.as_deref(), &nodes, r));
            *ui.state::<Kept>(id) = k;
        }
        p.apply(ui, s);
    });
}
