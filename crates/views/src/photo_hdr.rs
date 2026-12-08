//! Photos on an HDR display: light above white, as much as a person wants of it. What an SDR display gets is the photo without it.
use crate::photo_desk::{dragged, has, said, switch};
use crate::session::{Page, Session};
use crate::viewer::state::Tiles;
use pn_commands::tools::photo_hdr as made;
use pn_ui::i18n::{Entry, tr};
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("photo.hdr", "HDR", "HDR"),
    ("photo.hdr_amount", "HDR amount", "HDR 强度"),
    ("photo.hdr_ends", "The profile or the look ends at white: there is no light above it", "所用的配置文件或风格到白色为止，没有更亮的光"),
];
/// The colour space in which the photo of the viewer is made, where that is HDR: one photo, on a display that has more than white to give.
pub fn output(s: &Session) -> Option<&'static str> {
    let one = s.page == Page::Photo && s.viewer.tiles == Tiles::Off && !s.toggles.key && !s.toggles.bypass && crate::displays::home(s).is_some_and(|d| d.headroom > 1.02);
    s.seq().filter(|q| one && q.album)?;
    let c = s.clip_under_playhead()?;
    let m = s.f.p.media.get(&c.media)?;
    (made::now(&c, m) > 0.0 && !made::ends(&c)).then_some(made::SPACE)
}
/// Somebody changed it.
pub fn changed(c: &pn_model::Clip) -> bool {
    c.grade.as_ref().is_some_and(|g| g.pipeline.hdr.is_some())
}
/// The photo, or its set, shows its light above white, and how much of it.
pub fn ui(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip) {
    let name = tr("photo.hdr").text;
    if made::ends(c) {
        let r = ui.alloc_fill(dim::ROW);
        let d = ParamDesc { animatable: false, ..ParamDesc::bool("hdr", name) };
        ui.param_at(r, &d, &ParamVal { reason: Some(tr("photo.hdr_ends").text), ..ParamVal::scalar(0.0).addr("ui:photo/hdr") }, ParamLook::Row);
        return;
    }
    let has = has(s, c, |x| s.f.p.media.get(&x.media).map_or(0.0, |m| made::now(x, m)));
    switch(ui, s, c, "photo.hdr", "hdr", has, serde_json::json!(100), serde_json::json!(0));
    if has.most() <= 0.0 {
        return;
    }
    // (both rows are of one value)
    let d = ParamDesc { animatable: false, ..ParamDesc::float("hdr_amount", tr("photo.hdr_amount").text).range(0.0, 200.0).def(100.0).decimals(0).unit("%") };
    let r = ui.alloc_fill(dim::ROW);
    for a in ui.param_at(r, &d, &has.val().addr("ui:photo/hdr_amount"), ParamLook::Row) {
        let Some((v, phase)) = said(ui, "ui:photo/hdr_amount", a, &has, serde_json::json!(100), 1.0) else { continue };
        dragged(ui, s, c, phase, serde_json::json!({"hdr": v}), d.name)
    }
}
