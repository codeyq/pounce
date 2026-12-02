//! Cells of the pool's table that are written in place: a pencil appears at the end of the cell under the pointer, stars are pressed. What is
//! typed goes through `media_table`, as agents do it.
use crate::session::Session;
use pn_model::MediaItem;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("browser.col.scene", "Scene", "场"),
    ("browser.col.shot", "Shot", "镜"),
    ("browser.col.take", "Take", "条"),
    ("browser.col.flags", "Flags", "旗标"),
    ("browser.edit_cell", "Edit", "编辑"),
    ("browser.cell_tip", "Return keeps it, Esc takes it back", "回车保存，Esc 取消"),
];
type ItemId = pn_base::Id;
/// The cell that is being written.
pub struct Typing {
    pub id: ItemId,
    pub col: &'static str,
    pub text: String,
}
/// (column of the pool, column of `media_table`).
const TYPED: [(&str, &str); 6] = [("notes", "notes"), ("keys", "keywords"), ("reel", "reel"), ("scene", "scene"), ("shot", "shot"), ("take", "take")];

pub fn value(m: &MediaItem, col: &str) -> String {
    match col {
        "notes" => m.notes.clone(),
        "keys" => m.keywords.join(", "),
        _ => m.field(col).to_string(),
    }
}
fn store(s: &mut Session, ui: &mut Ui, m: &MediaItem, col: &str, v: serde_json::Value) {
    let l = format!("{} · {}", super::pool::col_title(col), m.name);
    let col = TYPED.iter().find(|x| x.0 == col).map_or(col, |x| x.1);
    s.run(ui, "media_table", json!({"op": "set", "cells": [{"id": format!("media:{}", m.id), "column": col, "value": v}], "label": l}));
    ui.relayout();
}
/// Draws what is written in place. False: the cell is drawn as it was.
pub fn show(ui: &mut Ui, s: &mut Session, typing: &mut Option<Typing>, m: &MediaItem, col: &str, r: Rect, it: &ItemOut) -> bool {
    if col == "rating" {
        return stars(ui, s, m, r, it);
    }
    if col == "flags" {
        crate::timeline::flag::draw(ui, r.x, r.cy(), &m.flags, ui.theme.bg_panel, ui.theme.text_1);
        return true;
    }
    let Some((key, _)) = TYPED.iter().find(|x| x.0 == col) else { return false };
    if typing.as_ref().is_some_and(|t| t.id == m.id && t.col == *key) {
        let t = typing.as_mut().expect("is being typed");
        let f = TextField::new("cell").at(rect(r.x - 4.0, r.y, r.w + 8.0, r.h.max(16.0))).show(ui, &mut t.text);
        if !ui.has_focus(f.id) && !f.ended && !f.cancelled {
            ui.set_focus(f.id, false);
        }
        if f.ended || f.cancelled {
            let t = typing.take().expect("was typed");
            if !f.cancelled && t.text.trim() != value(m, key) {
                store(s, ui, m, key, json!(t.text.trim()));
            }
            ui.relayout();
        }
        return true;
    }
    let v = value(m, key);
    let t = ui.theme;
    let ink = t.promote_if(t.text_2, it.lit);
    let id = it.resp.id.child(*key);
    let mut c = r;
    // also while it is pressed itself
    // (in the row that is chosen also for the keyboard)
    if ui.over_free(r) || ui.active() == id || it.lit && ui.walks() {
        let b = c.cut_r(16.0);
        let o = ui.interact(b, id, if it.lit { Sense::PART } else { Sense::CLICK });
        ui.draw.icon(b, "rename", 12.0, if o.hovered { t.text_1 } else { t.text_3 });
        ui.tooltip(&o, tr("browser.edit_cell").text, None, Some(tr("browser.cell_tip").text));
        ui.node(id, *key, b, Role::Button, tr("browser.edit_cell").text, |n| n.min_hit = 14.0);
        if o.clicked {
            *typing = Some(Typing { id: m.id, col: key, text: v.clone() });
            ui.relayout();
        }
    }
    ui.draw.text_elided(c, &v, T11, ink, Align::Left, Elide::End);
    true
}
/// Five stars under the pointer: pressing one rates, pressing the last one that is lit takes the rating away.
fn stars(ui: &mut Ui, s: &mut Session, m: &MediaItem, r: Rect, it: &ItemOut) -> bool {
    let own = (0..5i32).any(|i| ui.active() == it.resp.id.child(("star", i)));
    if m.rating < 0 || !own && !ui.over_free(r) && !(it.lit && ui.walks()) {
        return false;
    }
    let t = ui.theme;
    let one = t.promote_if(t.text_2, it.lit);
    let mut pressed = None;
    for i in 0..5i8 {
        let c = rect(r.x + i as f32 * 12.0, r.y, 12.0, r.h);
        let id = it.resp.id.child(("star", i as i32));
        let o = ui.interact(c, id, if it.lit { Sense::PART } else { Sense::CLICK });
        let on = i < m.rating;
        ui.draw.icon(c, if on { "star_filled" } else { "star" }, 10.0, if o.hovered { t.text_1 } else if on { one } else { t.text_4 });
        ui.node(id, format!("star.{}", i + 1), c, Role::Button, &(i + 1).to_string(), |n| n.min_hit = 12.0);
        if o.clicked {
            pressed = Some(if m.rating == i + 1 { 0 } else { i + 1 });
        }
    }
    if let Some(n) = pressed {
        store(s, ui, m, "rating", json!(n));
    }
    true
}
