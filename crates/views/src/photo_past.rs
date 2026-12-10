//! The history of the photo in the viewer, in Info: what was done to it, newest first, also before the project was opened. A line is seen on the photo while the pointer is on
//! it; a press goes there, as one step.
use crate::session::Session;
use pn_commands::tools::photo_past::Row;
use pn_model::{Clip, HistoryItem, schemas};
use pn_ui::i18n::{Entry, Lang};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("past.title", "History", "历史"),
    ("past.start", "Before the first edit", "调整之前"),
    ("past.all", "Show all {n}", "显示全部 {n} 条"),
    ("past.back", "Back to: {what}", "回到：{what}"),
];
/// So many lines are seen until all of them are asked for.
const FEW: usize = 8;
#[derive(Default)]
struct Shown {
    of: (pn_base::Id, u64, u64),
    rows: Vec<Row>,
    /// The photo of which all lines are seen.
    all: pn_base::Id,
}
/// What a line is called.
fn name(r: &Row) -> String {
    if r.start {
        return tr("past.start").text.into();
    }
    // (what an agent set has the names that its rows have on this page)
    let of = |id: &str| {
        let d = [schemas::node(), schemas::clip_video()].into_iter().find_map(|t| t.defs.iter().find(|d| d.id == id));
        let fx = || schemas::video_fx(id).map_or_else(|| id.replace('_', " "), |f| crate::objects::schema_name(f).to_string());
        d.map_or_else(fx, |d| crate::photo_desk::own_name(d).unwrap_or_else(|| crate::params::param_name(d)).to_string())
    };
    let set = r.what.strip_prefix("Set ").map(|w| w.split(", ").map(of).collect::<Vec<_>>().join(if matches!(pn_ui::i18n::lang(), Lang::Zh | Lang::Ja) { "、" } else { ", " }));
    crate::history::step_name(&HistoryItem { label: set.unwrap_or_else(|| r.what.clone()), current: false, actor: r.actor.clone(), at: r.at, serial: 0, version: 0 })
}
/// The section of the tab Info. A photo to which nothing was done has none.
pub fn ui(ui: &mut Ui, s: &mut Session, c: &Clip) {
    let id = ui.make_id("past");
    let mut now = std::mem::take(ui.state::<Shown>(id));
    let of = (c.id, s.app.past.rev(), s.f.rev);
    if now.of != of && !s.dragging() {
        let album = s.seq().filter(|q| q.clip(c.id).is_some()).or_else(|| s.f.p.sequences.values().find(|q| q.album && q.clip(c.id).is_some())).cloned();
        match album.and_then(|q| s.app.past.rows(&s.f.p, &q, c)) {
            Some(rows) => (now.of, now.rows) = (of, rows),
            // (it is being read: until then nothing of another photo)
            None if now.of.0 != c.id => now.rows.clear(),
            None => {}
        }
    }
    if !now.rows.is_empty() && crate::photo_desk::head(ui, "past.title") {
        lines(ui, s, c, &mut now)
    }
    *ui.state::<Shown>(id) = now
}
fn lines(ui: &mut Ui, s: &mut Session, c: &Clip, now: &mut Shown) {
    let few = now.all != c.id && now.rows.len() > FEW + 1;
    for (i, w) in now.rows.iter().enumerate().take(if few { FEW } else { usize::MAX }) {
        let r = ui.alloc_fill(dim::ROW).inset2(dim::PAD, 1.0);
        let (key, text) = (format!("past.{i}"), name(w));
        let o = row(ui, &key, &text, &crate::files::clock(w.at), w.current, r);
        if w.current || !(o.hovered || o.clicked) {
            continue;
        }
        let alone = crate::photo_desk::alone(s);
        let ids: Vec<String> = crate::photo_desk::all(s, c).iter().map(|c| format!("clip:{}", c.id)).collect();
        let label = crate::photo_desk::step(s, c, alone, &trf("past.back", &[("what", &text)]));
        let a = json!({"op": "go_back", "ids": ids, "step": w.id, "alone": alone, "label": label});
        if o.clicked {
            s.run(ui, "photo", a);
        } else if !s.dragging() {
            s.hover_preview(ui, &text, &key, "photo", a)
        }
    }
    if few {
        let r = ui.alloc_fill(dim::ROW).inset2(dim::PAD, 1.0);
        if Button::new(Caption::keyed("past.all", &trf("past.all", &[("n", &now.rows.len().to_string())]))).ghost().small().at(r).show(ui).clicked {
            now.all = c.id;
            ui.relayout()
        }
    }
}
/// What was done at the left, when at the right.
fn row(ui: &mut Ui, key: &str, text: &str, when: &str, on: bool, r: Rect) -> Response {
    let id = ui.make_id(key);
    let (o, t) = (ui.interact(r, id, Sense::PART), ui.theme);
    if on || o.hovered {
        ui.draw.rrect(rect(r.x - 6.0, r.y, r.w + 12.0, r.h), R3, if on { t.bg_on } else { t.bg_hover })
    }
    let w = ui.draw.text.width(when, T10).ceil();
    ui.draw.text_in(r, when, T10, t.promote_if(t.text_3, on || o.hovered), Align::Right);
    let left = rect(r.x, r.y, (r.w - w - 8.0).max(0.0), r.h);
    ui.draw.text_elided(left, text, T11, if on || o.hovered { t.text_1 } else { t.text_2 }, Align::Left, Elide::End);
    ui.node(id, key, r, Role::Toggle, text, |n| {
        n.flag(Flags::CHECKED, on);
    });
    o
}
