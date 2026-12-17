//! Perspective by hand (docs/design/photo-page.md, 4.1): lines that are to stand or lie are drawn over the photo, two to four of them; each of them is moved by its ends, and
//! the photo follows when it is let go. One line alone straightens. The lines are kept with the photo.
use crate::desk::pick::Aim;
use crate::session::{Page, Session};
use crate::viewer::picture::Pic;
use pn_commands::tools::photo_parts::{apply, inverse, to_photo};
use pn_commands::tools::photo_upright::{MOST_LINES, lines};
use pn_ui::i18n::{Entry, tr};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("guides.draw", "Draw lines", "画参考线"),
    ("guides.hint", "Draw along what stands or lies, two to four lines · drag an end to move it · ⌫ removes · Esc ends", "沿竖直或水平的边画线，2 到 4 条 · 拖动端点调整 · ⌫ 删除 · Esc 结束"),
    ("guides.most", "There are four lines already: move one, or remove one with ⌫", "已有 4 条线：移动其中一条，或按 ⌫ 删除"),
    ("guides.remove", "Remove line", "删除参考线"),
];
type Line = [f64; 4];
#[derive(Default)]
struct State {
    /// The line that was touched last, of which photo.
    chosen: Option<(pn_base::Id, usize)>,
    /// What is pulled: the line, its end (2: all of it), how it is now, and where the pointer took it.
    pull: Option<(usize, usize, Line, Vec2)>,
    /// The frame in which they were drawn last: a pull ends with the tool.
    drawn: u64,
}
fn id() -> Id {
    Id::new("photo.guides")
}
/// The photo whose lines are drawn: all of it is seen then, as while it is cropped.
pub fn on(s: &Session) -> Option<pn_base::Id> {
    if s.pick.aim != Some(Aim::Guide) || s.page != Page::Photo || s.f.playing || s.toggles.compare || !s.seq().is_some_and(|q| q.album) {
        return None;
    }
    s.clip_under_playhead().map(|c| c.id)
}
/// A line is being pulled: Esc is for that first, and for the tool when it is pressed again (G-26).
pub fn pulls(ui: &Ui) -> bool {
    ui.active() == id() && ui.state_ref::<State>(id()).is_some_and(|s| s.pull.is_some())
}
/// The button of the section Perspective.
pub fn button(ui: &mut Ui, s: &mut Session) {
    ui.space(4.0);
    let r = ui.alloc_fill(dim::CTL_S + 4.0).inset2(dim::PAD, 2.0);
    let on = s.pick.aim == Some(Aim::Guide);
    if Button::new(crate::desk::cap("guides.draw")).icon("pen").small().on(on).at(r).show(ui).clicked {
        s.pick.toggle(Aim::Guide)
    }
}
fn change(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, to: &[Line], name: &str) {
    let r = |l: &Line| l.map(|v| (v.clamp(0.0, 1.0) * 1e5).round() / 1e5);
    let v = if to.is_empty() { json!("off") } else { json!(to.iter().map(r).collect::<Vec<_>>()) };
    s.run(ui, "photo", json!({"op": "edit", "ids": crate::photo_desk::ids(s, c), "alone": true, "values": {"upright": v}, "label": crate::photo_desk::step(s, c, true, name)}));
}
/// The lines, and what the pointer does to them. True: one is pulled, and the place is looked at closely.
pub fn in_viewer(ui: &mut Ui, s: &mut Session, r: Rect, pic: &Pic) -> bool {
    let (Some(c), Some(q)) = (on(s).and_then(|c| s.clip_ref(c).cloned()), s.seq().cloned()) else { return false };
    let Some(m) = s.f.p.media.get(&c.media).cloned() else { return false };
    let mut now = lines(&c);
    let photo = to_photo(&q, &c, &m);
    let (frame, map) = (inverse(&photo), pic.map());
    let screen = |x: f64, y: f64| { let a = apply(&frame, [x, y]); map.to_screen(vec2(a[0] as f32 * pic.size.x, a[1] as f32 * pic.size.y)) };
    let back = |v: Vec2| { let p = pic.place(v); apply(&photo, [p.x as f64, p.y as f64]).map(|v| v.clamp(0.0, 1.0)) };
    let o = ui.interact(r, id(), Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::Crosshair);
    let here = ui.frame_no();
    let st = ui.state::<State>(id());
    if std::mem::replace(&mut st.drawn, here) + 1 < here || o.cancelled {
        st.pull = None
    }
    let mouse = ui.input.mouse;
    let chosen = ui.state::<State>(id()).chosen.filter(|x| x.0 == c.id && x.1 < now.len()).map(|x| x.1);
    if o.pressed {
        // an end, else a line, else a new one
        let ends = now.iter().enumerate().flat_map(|(i, l)| [(i, 0, screen(l[0], l[1])), (i, 1, screen(l[2], l[3]))]);
        let end = ends.map(|(i, e, p)| (i, e, (p - mouse).len())).filter(|x| x.2 < 10.0).min_by(|a, b| a.2.total_cmp(&b.2)).map(|x| (x.0, x.1));
        let whole = now.iter().enumerate().map(|(i, l)| (i, 2, beside(mouse, screen(l[0], l[1]), screen(l[2], l[3])))).filter(|x| x.2 < 7.0).min_by(|a, b| a.2.total_cmp(&b.2)).map(|x| (x.0, x.1));
        let p = back(mouse);
        let st = ui.state::<State>(id());
        st.pull = match end.or(whole) {
            Some((i, e)) => Some((i, e, now[i], mouse)),
            None if now.len() < MOST_LINES => Some((now.len(), 1, [p[0], p[1], p[0], p[1]], mouse)),
            None => None,
        };
        st.chosen = st.pull.map(|x| (c.id, x.0));
        if st.pull.is_none() {
            ui.set_hint(tr("guides.most").text)
        }
    }
    let mut done = false;
    if let Some((i, e, l, from)) = ui.state::<State>(id()).pull {
        let mut to = l;
        match e {
            0 | 1 => { let p = back(mouse); (to[e * 2], to[e * 2 + 1]) = (p[0], p[1]) }
            _ => for k in 0..2 { let a = screen(l[k * 2], l[k * 2 + 1]); let p = back(a + (mouse - from)); (to[k * 2], to[k * 2 + 1]) = (p[0], p[1]) },
        }
        if i < now.len() { now[i] = to } else { now.push(to) }
        if !o.held {
            let (a, b) = (screen(to[0], to[1]), screen(to[2], to[3]));
            ui.state::<State>(id()).pull = None;
            let there = i < lines(&c).len();
            // (a press beside the lines is none, and what was only touched stays)
            done = (a - b).len() > 24.0 && (!there || (mouse - from).len() > 0.5);
            if !done && !there {
                now.pop();
                ui.state::<State>(id()).chosen = None
            }
        }
        ui.repaint()
    }
    let pulled = ui.state::<State>(id()).pull.map(|x| x.0);
    let lit = pulled.or(chosen);
    // ------------------------------------------------ drawn
    let t = ui.theme;
    ui.draw.push_clip(r);
    for (i, l) in now.iter().enumerate() {
        let (a, b) = (screen(l[0], l[1]), screen(l[2], l[3]));
        let col = if lit == Some(i) { t.accent } else { t.text_1 };
        ui.draw.polyline(&[a, b], 3.0, t.osc_casing, false);
        ui.draw.polyline(&[a, b], 1.5, col, false);
        for p in [a, b] {
            ui.draw.circle(p, 4.5, t.osc_casing);
            ui.draw.circle(p, 3.5, col)
        }
    }
    ui.draw.pop_clip();
    ui.node(id(), "guides", r, Role::Group, tr("guides.draw").text, |n| { n.value(&now.len().to_string()); });
    ui.set_hint(tr("guides.hint").text);
    if done {
        change(ui, s, &c, &now, tr("photo.upright").text)
    } else if let Some(i) = chosen.filter(|_| pulled.is_none()) && ui.input.take(Mods::NONE, Key::Backspace) {
        now.remove(i);
        ui.state::<State>(id()).chosen = None;
        change(ui, s, &c, &now, tr("guides.remove").text)
    }
    pulled.is_some()
}
/// How far a place is from a line between two others.
fn beside(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    let k = (((p.x - a.x) * d.x + (p.y - a.y) * d.y) / (d.x * d.x + d.y * d.y).max(1e-6)).clamp(0.0, 1.0);
    (p - vec2(a.x + d.x * k, a.y + d.y * k)).len()
}
