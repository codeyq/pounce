//! Cells of the marker list that are written in place: a pencil appears at the end of the cell under the pointer, the colour is chosen from the mark
//! before the name. What is written goes through `marker`, as agents do it.
use crate::session::Session;
use pn_model::{Marker, Sequence};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("index.keywords", "Keywords", "关键词"),
    ("index.belongs", "On", "所属"),
    ("index.colour", "Colour", "颜色"),
    ("index.all_colours", "All colours", "全部颜色"),
    ("index.no_time", "Not a time of this timeline", "不是这条时间线上的时间"),
];
/// The cell that is being written.
pub struct Typing {
    id: pn_base::Id,
    col: &'static str,
    text: String,
    /// What was refused: left alone the second time, the cell has its old value again.
    refused: Option<String>,
}
/// Columns that are written, with the words that name them.
const TYPED: [(&str, &str); 5] = [("name", "browser.col.name"), ("start", "index.start"), ("dur", "browser.col.dur"), ("note", "index.note"), ("keys", "index.keywords")];
fn base(q: &Sequence, at: bool) -> TimeBase {
    TimeBase { rate: q.rate, drop: q.drop_frame, start: if at { q.rate.to_frame_round(q.start_tc) } else { 0 } }
}
/// What stands in a cell.
pub fn value(q: &Sequence, m: &Marker, col: &str) -> String {
    match col {
        "name" => m.name.clone(),
        "start" => base(q, true).timecode(q.rate.to_frame_round(m.t)),
        "dur" if m.dur.0 > 0 => base(q, false).timecode(q.rate.to_frame_round(m.dur)),
        "note" => m.note.clone(),
        "keys" => m.keywords.join(", "),
        _ => String::new(),
    }
}
fn store(ui: &mut Ui, s: &mut Session, m: &Marker, what: &str, args: Value) -> bool {
    let name = s.name(&crate::objects::Obj::Marker(m.id));
    let mut a = json!({"op": "set", "id": format!("marker:{}", m.id), "label": format!("{what} · {name}")});
    for (k, v) in args.as_object().into_iter().flatten() {
        a[k] = v.clone();
    }
    let done = s.run(ui, "marker", a).is_some();
    ui.relayout();
    done
}
/// What was typed, as `marker` takes it. None: no time of this timeline.
fn read(q: &Sequence, m: &Marker, col: &str, text: &str) -> Option<Value> {
    let text = text.trim();
    Some(match col {
        "name" => json!({"name": text}),
        "note" => json!({"note": text}),
        "keys" => json!({"keywords": text.split([',', '，']).map(str::trim).filter(|w| !w.is_empty()).collect::<Vec<_>>()}),
        "start" => json!({"at": format!("{}f", parse_time(&base(q, true), text, q.rate.to_frame_round(m.t)).filter(|f| *f >= 0)?)}),
        _ if text.is_empty() => json!({"dur": "0f"}),
        _ => json!({"dur": format!("{}f", parse_time(&base(q, false), text, q.rate.to_frame_round(m.dur)).filter(|f| *f >= 0)?)}),
    })
}
/// Draws a cell of a marker. False: it is drawn like those of other lists.
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, s: &mut Session, q: &Sequence, typing: &mut Option<Typing>, m: &Marker, col: &str, r: Rect, it: &ItemOut) -> bool {
    let Some((key, title)) = TYPED.iter().find(|x| x.0 == col) else { return false };
    let mut c = r;
    if *key == "name" {
        colour(ui, s, m, &mut c, it);
    }
    if typing.as_ref().is_some_and(|t| t.id == m.id && t.col == *key) {
        let t = typing.as_mut().expect("is being typed");
        let f = TextField::new(Caption::keyed("cell", tr(title).text)).at(rect(c.x - 4.0, c.y, c.w + 8.0, c.h.max(16.0))).show(ui, &mut t.text);
        if !ui.has_focus(f.id) && !f.ended && !f.cancelled {
            ui.set_focus(f.id, false);
        }
        if f.ended || f.cancelled {
            let t = typing.take().expect("was typed");
            if !f.cancelled && t.text.trim() != value(q, m, key) && t.refused.as_ref() != Some(&t.text) {
                let done = match read(q, m, key, &t.text) {
                    Some(v) => store(ui, s, m, tr(title).text, v),
                    None => {
                        let why = tr("index.no_time").text;
                        if !ui.typed_refused(why) {
                            s.toast(ui, Toast::new(ToastKind::Error, why))
                        }
                        false
                    }
                };
                // the field says why, and has what was typed
                if !done {
                    *typing = Some(Typing { refused: Some(t.text.clone()), ..t })
                }
            }
            ui.relayout();
        }
        return true;
    }
    let t = ui.theme;
    let v = value(q, m, key);
    let id = it.resp.id.child(*key);
    // (in the row that is chosen also for the keyboard)
    if ui.over_free(r) || ui.active() == id || it.lit && ui.walks() {
        let b = c.cut_r(16.0);
        let o = ui.interact(b, id, if it.lit { Sense::PART } else { Sense::CLICK });
        ui.draw.icon(b, "rename", 12.0, if o.hovered { t.text_1 } else { t.text_3 });
        ui.tooltip(&o, tr("browser.edit_cell").text, None, Some(tr("browser.cell_tip").text));
        ui.node(id, *key, b, Role::Button, tr("browser.edit_cell").text, |n| n.min_hit = 14.0);
        if o.clicked {
            *typing = Some(Typing { id: m.id, col: key, text: v.clone(), refused: None });
            ui.relayout();
        }
    }
    let (one, two) = (t.promote_if(t.text_1, it.lit), t.promote_if(t.text_2, it.lit));
    match *key {
        "name" => {
            let v = if v.is_empty() { s.name(&crate::objects::Obj::Marker(m.id)) } else { v };
            ui.draw.text_elided(c, &v, T11, if m.off { t.text_4 } else { one }, Align::Left, Elide::Middle);
        }
        "start" | "dur" => drop(ui.draw.text_elided(c, &v, N11, two, Align::Right, Elide::End)),
        _ => drop(ui.draw.text_elided(c, &v, T11, two, Align::Left, Elide::End)),
    }
    true
}
/// The mark of its colour before the name: pressed, the colours to choose from.
fn colour(ui: &mut Ui, s: &mut Session, m: &Marker, c: &mut Rect, it: &ItemOut) {
    let b = c.cut_l(12.0);
    let id = it.resp.id.child("colour");
    let o = ui.interact(b, id, if it.lit { Sense::PART } else { Sense::CLICK });
    let chip = super::card::label_color(ui.theme, m.color).unwrap_or(ui.theme.text_3);
    let side = if o.hovered { 8.0 } else { 6.0 };
    ui.draw.rrect(rect(b.x, b.cy() - side * 0.5, side, side), 1.0, chip);
    let word = tr("index.colour").text;
    ui.tooltip(&o, word, None, None);
    ui.node(id, "colour", b, Role::Button, word, |n| {
        n.min_hit = 12.0;
        n.value(LABELS.iter().find(|l| l.id == super::card::label_id(m.color)).map_or("", |l| pick(l.en, l.zh)));
    });
    c.cut_l(2.0);
    let menu = id.child("menu");
    if o.clicked {
        ui.open_context_menu(menu);
    }
    let pick = ui.context_menu_at(menu, || LABELS.iter().fold(Menu::new(), |x, l| x.item(l.id, pick(l.en, l.zh)).icon("marker").checked(l.id == super::card::label_id(m.color))));
    if let Some(k) = pick {
        let _ = store(ui, s, m, word, json!({"color": k}));
    }
}
