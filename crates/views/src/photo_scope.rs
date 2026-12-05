//! The histogram of the result at the top of the column, without what lies beside the photo in its album.
use crate::scopes::Scopes;
use crate::session::Session;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[];
/// Takes what it needs off the top of `r`.
pub fn ui(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, scopes: &mut Scopes, r: &mut Rect) {
    // (with less than 54 there is no room for anything over its scale)
    let h = if ui.screen().w < 1500.0 { 54.0 } else { 64.0 };
    let b = r.cut_t(h);
    let part = s.seq().and_then(|q| Some(pn_commands::tools::photo_part(q, c, s.f.p.media.get(&c.media)?)));
    scopes.one(ui, s, pn_render::scopes::Scope::Histogram, part, b)
}
