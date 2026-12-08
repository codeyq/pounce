//! A recording whose input colour space is a guess (G-60). Where that is said stand the spaces that it is likely to be in, each a press away: the one that is lit is seen
//! in the viewer (G-81), a press sets it for the recording, and what was chosen goes on to the other recordings of the camera that are as uncertain, in the same step.
use crate::bars::short_space;
use crate::session::Session;
use pn_base::{Rect, rect};
use pn_commands::doubt;
use pn_model::MediaItem;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("doubt.alike", "{space} for {n} more from this camera", "此摄影机的另外 {n} 条素材也用 {space}"),
    ("doubt.alike_tip", "Recordings of the same camera that are as uncertain", "同一摄影机中同样不确定的素材"),
];
/// A row of small buttons, and between two of them.
const ROW: f32 = 24.0;
const GAP: f32 = 4.0;

/// What stands on a button.
fn name(d: &pn_color::SpaceDef, all: &[&'static pn_color::SpaceDef]) -> String {
    let short = |d: &pn_color::SpaceDef| if d.id == "rec709" { "Rec.709".into() } else if pn_color::closed(d.id).is_some() { d.name.to_string() } else { short_space(d.id) };
    let s = short(d);
    // two of a name are told apart by the gamut
    let twice = all.iter().filter(|x| short(x) == s).count() > 1;
    match d.name.split_once(" / ") {
        Some((_, gamut)) if twice => format!("{s} / {gamut}"),
        _ => s,
    }
}
fn width(ui: &mut Ui, text: &str) -> f32 {
    (ui.draw.text.width(text, T11.weight(500)).ceil() + 16.0).max(44.0)
}
/// The names by rows, as many in one as it holds.
fn rows(ui: &mut Ui, names: &[String], w: f32) -> Vec<Vec<(usize, f32)>> {
    let mut v: Vec<Vec<(usize, f32)>> = vec![];
    let mut left = 0.0;
    for (i, n) in names.iter().enumerate() {
        let b = width(ui, n).min(w);
        if v.is_empty() || b > left {
            v.push(vec![]);
            left = w;
        }
        v.last_mut().unwrap().push((i, b));
        left -= b + GAP;
    }
    v
}
/// How high it is in so much room; 0: there is no doubt.
pub fn height(ui: &mut Ui, s: &Session, m: &MediaItem, w: f32) -> f32 {
    if !doubt::guessed(m) {
        return 0.0;
    }
    let all = doubt::likely(m);
    let names: Vec<String> = all.iter().map(|d| name(d, &all)).collect();
    let n = rows(ui, &names, w).len() + !doubt::alike(&s.f.p, m).is_empty() as usize;
    n as f32 * ROW
}
/// The spaces of a recording that is in doubt, in `r` (`height` of it).
pub fn show(ui: &mut Ui, s: &mut Session, mut r: Rect, m: &Arc<MediaItem>) {
    if !doubt::guessed(m) {
        return;
    }
    let all = doubt::likely(m);
    let names: Vec<String> = all.iter().map(|d| name(d, &all)).collect();
    let args = |space: &str, more: Value| {
        let mut a = json!({"op": "input", "ids": [format!("media:{}", m.id)], "space": space});
        if more == true {
            a["alike"] = more
        }
        a
    };
    let (mut lit, mut chosen) = (None, None);
    ui.scope("doubt", |ui| {
        for line in rows(ui, &names, r.w) {
            let mut b = r.cut_t(ROW).mid_strip(dim::CTL_S);
            for (i, w) in line {
                // what is chosen is engaged; what was recognised is not, until somebody says so
                let on = !m.color_space_override.is_empty() && pn_color::input_space(&m.color_space_override).is_some_and(|d| d.id == all[i].id);
                let o = Button::new(Caption::keyed(all[i].id, &names[i])).small().on(on).tip(crate::said::space(all[i])).at(b.cut_l(w)).show(ui);
                b.cut_l(GAP);
                if o.clicked {
                    chosen = Some((i, false))
                } else if o.hovered || ui.focus_ring(o.id) {
                    lit = Some((i, false))
                }
            }
        }
        let others = doubt::alike(&s.f.p, m).len();
        if others > 0 {
            // the space that it is read in now
            let now = pn_color::input_space(m.color_space()).and_then(|d| all.iter().position(|x| x.id == d.id)).unwrap_or(0);
            let text = trf("doubt.alike", &[("space", &names[now]), ("n", &others.to_string())]);
            let b = r.cut_t(ROW).mid_strip(dim::CTL_S);
            let w = width(ui, &text).min(b.w);
            let o = Button::new(Caption::keyed("alike", &text)).small().tip(tr("doubt.alike_tip").text).at(rect(b.x, b.y, w, b.h)).show(ui);
            if o.clicked {
                chosen = Some((now, true))
            } else if o.hovered {
                lit = Some((now, true))
            }
        }
    });
    if let Some((i, more)) = chosen {
        let mut a = args(all[i].id, json!(more));
        a["label"] = json!(format!("{} · {}", tr("pipe.input"), m.name));
        s.run(ui, "color_manage", a);
    } else if let Some((i, more)) = lit {
        s.hover_preview(ui, &names[i], &format!("doubt/{}/{}/{more}", m.id, all[i].id), "color_manage", args(all[i].id, json!(more)));
    }
}
