//! The light of a photo or of its set: exposure, contrast, the tones, the curve.
use crate::desk::{cap, curves, source};
use crate::params::Params;
use crate::photo_desk::{head, row};
use crate::session::Session;
use pn_ui::i18n::{Entry, tr};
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
/// The curve that is shown next.
fn sought(ui: &mut Ui) -> &mut Option<usize> {
    ui.state(Id::new("photo.curve"))
}
/// This curve is edited from now on ("r"), and is there to be.
pub(crate) fn show_curve(ui: &mut Ui, key: &str) {
    ui.persist.set_bool("section/desk.curves", true);
    *sought(ui) = curves::TONE.iter().position(|t| t.1 == key)
}
pub fn ui(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, r: Rect) {
    ScrollArea::vertical("photo").gap(0.0).show(ui, r, |ui| {
        // what a camera that stores RAW made of it, and what a screen has room for. (Both are of the whole photo: of a part there is neither.)
        let part = s.target_node().and_then(|(k, n)| s.node(k, n)).is_some_and(pn_commands::tools::photo_parts::is_mask);
        let raw = s.f.p.media.get(&c.media).is_some_and(|m| m.is_raw_photo());
        if !part {
            buttons(ui, s, c, raw)
        }
        let nodes = s.target_nodes();
        let Some(mut p) = Params::of(s, &nodes, false, |d| LIGHT.contains(&d.id) || matches!(d.group, "curves" | "softclip")) else { return };
        LIGHT.iter().for_each(|id| row(ui, &mut p, id));
        if !part {
            crate::photo_hdr::ui(ui, s, c)
        }
        if head(ui, "desk.curves") {
            // (all of it is seen without scrolling where the window has room for a curve at all)
            let most = (ui.avail().w - 2.0 * dim::PAD).min(280.0);
            let side = (r.h - if part { 0.0 } else { 32.0 + dim::ROW } - LIGHT.len() as f32 * dim::ROW - 28.0 - 36.0).min(most).max(112.0);
            let r = ui.alloc_fill(side + 36.0).inset2(dim::PAD, 4.0);
            let id = ui.make_id("curves");
            let mut k = std::mem::take(ui.state::<Kept>(id));
            if let Some(i) = sought(ui).take() {
                k.curves.channel = i
            }
            let input = k.input.get(ui, s);
            ui.scope("curves", |ui| curves::square(ui, s, c, &mut k.curves, &p, input.as_deref(), &nodes, r));
            *ui.state::<Kept>(id) = k;
        }
        p.apply(ui, s);
    });
}
/// What finds the light of a photo by itself.
fn buttons(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, raw: bool) {
    let mut b = ui.alloc_fill(32.0).inset2(dim::PAD, 4.0);
    let w = if raw { ((b.w - 6.0) * 0.5).floor() } else { b.w };
    if raw {
        let r = b.cut_l(w);
        b.cut_l(6.0);
        if Button::new(cap("photo.as_camera")).icon("reset").small().at(r).show(ui).clicked {
            let name = tr("photo.as_camera").text;
            let a = serde_json::json!({"op": "auto", "ids": crate::photo_desk::ids(s, c), "label": crate::photo_desk::step(s, c, false, name)});
            crate::verbs::grade::background(s, ui, name, "reset", "photo", a, |_| None)
        }
    }
    let why = ui.cmds.reason("grade.auto").map(str::to_string);
    if Button::new(cap("photo.tone")).icon("wheel").small().unavailable(why.as_deref()).at(b.cut_l(w)).show(ui).clicked {
        ui.run("grade.auto")
    }
}
