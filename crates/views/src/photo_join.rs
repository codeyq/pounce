//! Photos are dragged together and apart: onto a set they come into it, onto a photo that is in none they become one with it, and anywhere else they leave the set that
//! they were in. What will happen is said at the pointer, and the photos that it will be with are outlined.
use crate::objects::{Obj, ObjDrag};
use crate::session::Session;
use crate::shots::Shot;
use pn_base::Id as Num;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("join.into", "Into the group of {n}", "加入这个分组 {n} 张"),
    ("join.with", "One group with {name}", "与 {name} 编为一个分组"),
    ("join.out", "Out of the group, as it looks now", "移出分组并保留现在的样子"),
];
#[derive(Copy, Clone, Debug, PartialEq)]
enum To {
    /// With this photo, which is in a set of so many, or in none (0).
    With(Num, usize),
    Out,
}
/// Photos of the open album that are dragged.
fn dragged(ui: &Ui, s: &Session) -> Vec<Num> {
    let Some(d) = ui.dragged::<ObjDrag>() else { return vec![] };
    let v: Vec<Num> = d.0.iter().filter_map(|o| if let Obj::Clip(c) = o { Some(*c) } else { None }).collect();
    if v.len() == d.0.len() && v.iter().all(|c| s.photo_of(*c).is_some()) { v } else { vec![] }
}
fn set(s: &Session, c: Num) -> Num {
    s.photo_of(c).map_or(0, |c| c.group)
}
/// What becomes of them where they are let go; None: nothing.
fn to(s: &Session, v: &[Num], over: Option<Num>) -> Option<To> {
    match over {
        Some(c) if v.contains(&c) => None,
        Some(c) => {
            let g = set(s, c);
            let n = s.seq().filter(|_| g != 0).map_or(0, |q| q.video.iter().flat_map(|t| &t.clips).filter(|x| x.group == g).count());
            (g == 0 || v.iter().any(|x| set(s, *x) != g)).then_some(To::With(c, n))
        }
        None => v.iter().any(|x| set(s, *x) != 0).then_some(To::Out),
    }
}
fn put(ui: &mut Ui, s: &mut Session, v: &[Num], to: To, label: &str) {
    let ids: Vec<String> = v.iter().map(|c| format!("clip:{c}")).collect();
    let a = match to {
        To::With(c, _) => json!({"op": "join", "ids": ids, "to": format!("clip:{c}"), "label": label}),
        To::Out => json!({"op": "leave", "ids": ids, "as_seen": true, "label": label}),
    };
    s.run(ui, "photo", a);
    ui.relayout()
}
/// Over the strip or the grid. `at`: where its photos lie.
pub fn over(ui: &mut Ui, s: &mut Session, shots: &[Shot], at: &[(usize, Rect)], body: Rect) {
    let v = dragged(ui, s);
    if v.is_empty() {
        return;
    }
    let m = ui.input.mouse;
    // (beside a photo of a set one is in the set still)
    let hit = at.iter().find(|x| x.1.contains(m)).or_else(|| at.iter().find(|x| x.1.inset2(-4.0, -4.0).contains(m) && shots[x.0].clip.group != 0)).map(|x| shots[x.0].clip.id);
    let Some(to) = to(s, &v, hit) else { return };
    let Some(d) = ui.drop_target::<ObjDrag>(body, |_| true).filter(|d| d.over) else { return };
    let text = words(s, to);
    if let To::With(c, _) = to {
        let g = set(s, c);
        ui.draw.push_clip(body);
        for (_, r) in at.iter().filter(|x| shots[x.0].clip.id == c || g != 0 && shots[x.0].clip.group == g) {
            ui.draw.stroke(rect(r.x, r.y, r.w, r.h - crate::photo_grid::LINE).inset(-2.0), 0.0, 2.0, ui.theme.accent)
        }
        ui.draw.pop_clip()
    }
    ui.drag_plate(&text, false);
    if d.dropped {
        put(ui, s, &v, to, &text)
    }
}
fn words(s: &Session, to: To) -> String {
    match to {
        To::With(c, 0) => trf("join.with", &[("name", s.photo_of(c).map_or("", |c| c.name.as_str()))]),
        To::With(_, n) => trf("join.into", &[("n", &n.to_string())]),
        To::Out => tr("join.out").text.into(),
    }
}
/// Over the photo in the viewer: dragged out. False: no photos are dragged.
pub fn out(ui: &mut Ui, s: &mut Session, area: Rect) -> bool {
    let v = dragged(ui, s);
    if v.is_empty() {
        return false;
    }
    let Some(to) = to(s, &v, None) else { return true };
    let Some(d) = ui.drop_target::<ObjDrag>(area, |_| true).filter(|d| d.over) else { return true };
    let text = words(s, to);
    ui.drag_plate(&text, false);
    if d.dropped {
        put(ui, s, &v, to, &text)
    }
    true
}
