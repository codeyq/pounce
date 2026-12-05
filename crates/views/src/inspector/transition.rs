//! A transition: kind, length, place on the cut, parameters, its course as a curve that is pulled, and the media beside the cut.
use super::grid::{Grid, Head, labelled};
use crate::objects::{Edge, Kind, Obj};
use crate::params::{Params, Table};
use crate::session::Session;
use pn_model::edit::{Room, frames_before, missing_word};
use pn_model::transition::{Ease, own_ease};
use pn_model::*;
use pn_ui::core::grammar;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("trans.place", "Place on the cut", "相对剪辑点"),
    ("trans.start", "Start", "起点"),
    ("trans.center", "Centre", "居中"),
    ("trans.end", "End", "终点"),
    ("trans.curve", "Course", "进程曲线"),
    ("trans.handle_out", "Curve start", "曲线起点手柄"),
    ("trans.handle_in", "Curve end", "曲线终点手柄"),
    ("trans.after", "Spare after the cut", "剪辑点之后的余量"),
    ("trans.before", "Spare before the cut", "剪辑点之前的余量"),
    ("trans.frames", "{n} frames", "{n} 帧"),
    ("trans.endless", "Without end", "无限"),
    ("trans.lacks", "{n} frames are missing: {what}", "缺 {n} 帧素材:{what}"),
    ("trans.held", "the edge frame stands", "边缘帧静止"),
    ("trans.bounced", "frames beside it run backwards", "相邻画面倒放"),
    ("trans.repeated", "frames beside it run again", "相邻画面重复"),
    ("trans.only_custom", "Only with a custom course", "仅在自定义进程时有效"),
    ("trans.smooth_note", "What does not move along dissolves", "无法跟随运动的部分会叠化"),
];
/// Inside a clip it is a closed section.
pub fn show(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj], in_clip: bool) {
    let Some(o) = objs.first().cloned() else { return };
    let Obj::Transition(_, e) = o else { return };
    let mut own = Params::own(s, objs, |_| true);
    let mut p = Params::table(s, objs, Table::Main, |_| true);
    let addr = s.addr(&o);
    let name = s.name(&o);
    let end = tr(if e == Edge::Head { "clip.head" } else { "clip.tail" }).text;
    let custom = p.as_ref().and_then(|p| p.index("ease").map(|i| p.value(i).v[0] as usize)) == Some(6);
    let rows = |g: &Grid, p: &Option<Params>| p.as_ref().map_or(0, |p| p.groups().iter().map(|x| g.rows(p, x, &[]).len()).sum::<usize>());
    let n = rows(g, &own) + rows(g, &p);
    if n == 0 && !g.plain(&name) {
        return;
    }
    ui.push_scope(addr.as_str());
    let key = format!("transition/{}", e.id());
    let modified = p.as_ref().is_some_and(|p| p.modified(None));
    let on = own.as_ref().and_then(|p| p.index("enabled").map(|i| p.value(i).v[0] > 0.5));
    let h = Head { key: &key, title: &name, icon: "transition", note: if in_clip { end } else { "" }, addr: &addr, kind: Kind::Transition.name(), closed: in_clip, modified, enable: on, ..Default::default() };
    let out = g.head(ui, &h, false);
    if let (true, Some(p), Some(on)) = (out.toggled, &mut own, on) {
        p.push("enabled", ParamAct::Set { v: [!on as u8 as f32, 0.0, 0.0, 0.0], comps: 1, delta: None, phase: EditPhase::Once });
    }
    g.shown += 1 + n;
    if out.open {
        if let Some(k) = at(s, &o).map(|t| t.kind.clone()) {
            g.undrawn(ui, &k)
        }
        if let Some(p) = &mut own {
            p.with_ui(ui);
            for group in p.groups() {
                for i in g.rows(p, group, &[]) {
                    g.row(ui, s, p, i, None);
                    if p.def(i).id == "align" && joined(s, &o) {
                        place(g, ui, s, objs);
                    }
                }
                if out.reset {
                    p.reset_group(group);
                }
            }
        }
        if let Some(p) = &mut p {
            p.with_ui(ui);
            for group in p.groups() {
                for i in g.rows(p, group, &[]) {
                    // the numbers of the handles count while the curve is one's own
                    let off = (!custom && matches!(p.def(i).id, "ease_from" | "ease_to")).then(|| tr("trans.only_custom").text);
                    g.row(ui, s, p, i, off);
                }
                if group == "ease" {
                    curve(g, ui, s, objs);
                }
                if out.reset {
                    p.reset_group(group);
                }
            }
        }
        media(g, ui, s, &o);
        if let Some(k) = at(s, &o).map(|t| t.kind.clone()) {
            let of: Vec<String> = objs.iter().filter(|o| at(s, o).is_some_and(|t| t.kind == k)).map(|o| s.addr(o)).collect();
            super::fx::presses(g, ui, s, (&k, pn_model::plug::Kind::Transition), &of, &name)
        }
        ui.space(6.0);
    }
    ui.pop_scope();
    for p in [own, p].into_iter().flatten() {
        p.apply(ui, s);
    }
}
fn joined(s: &Session, o: &Obj) -> bool {
    let Obj::Transition(i, Edge::Head) = o else { return false };
    s.seq().and_then(|q| q.find(*i)).is_some_and(|(k, i, _)| k.adjacent_prev(i).is_some())
}
fn at<'a>(s: &'a Session, o: &Obj) -> Option<&'a Transition> {
    let Obj::Transition(i, e) = o else { return None };
    let c = s.seq()?.clip(*i)?;
    if *e == Edge::Head { c.head.as_ref() } else { c.tail.as_ref() }
}
/// Start, centre, end: what nearly every transition has. The number stays its row above.
fn place(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    if !g.plain(tr("trans.place").text) {
        return;
    }
    let r = ui.alloc_fill(dim::ROW);
    if !ui.builds(r) {
        return;
    }
    let v = labelled(ui, r, tr("trans.place").text);
    let items = [Choice::new("start", tr("trans.start").text), Choice::new("center", tr("trans.center").text), Choice::new("end", tr("trans.end").text)];
    let of: Vec<f32> = objs.iter().filter_map(|o| at(s, o)).map(|t| t.align).collect();
    let near = [0.0f32, 0.5, 1.0].iter().position(|y| !of.is_empty() && of.iter().all(|x| (x - y).abs() < 1e-3));
    let mut n = near.unwrap_or(usize::MAX);
    if Segmented::new(Caption::keyed("place", tr("trans.place").text), &items).mixed(near.is_none()).at(v.mid_strip(dim::CTL_S)).show(ui, &mut n).changed && n < 3 {
        let a: Vec<String> = objs.iter().map(|o| s.addr(o)).collect();
        let label = format!("{} · {}", tr("trans.place").text, s.name(&objs[0]));
        s.run(ui, "param_set", json!({"targets": a, "values": {"align": n as f32 * 0.5}, "label": label}));
    }
}
/// The progress over time. Its two handles are pulled; a course from the list becomes one's own the moment it is touched.
fn curve(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let Some(x) = objs.first().and_then(|o| at(s, o)).cloned() else { return };
    if !g.plain(tr("trans.curve").text) {
        return;
    }
    let t = ui.theme;
    let row = ui.alloc_fill(104.0);
    if !ui.builds(row) {
        return;
    }
    let v = labelled(ui, rect(row.x, row.y, row.w, dim::ROW), tr("trans.curve").text);
    let b = rect(v.x, row.y + 4.0, v.w, 96.0);
    let hair = ui.draw.hair();
    ui.draw.rect(b, t.bg_well);
    for k in 1..4 {
        let f = k as f32 * 0.25;
        ui.draw.rect(rect(b.x + b.w * f, b.y, hair, b.h), t.line_soft);
        ui.draw.rect(rect(b.x, b.y + b.h * f, b.w, hair), t.line_soft);
    }
    let g2 = b.inset(6.0);
    let pos = |x: f32, y: f32| vec2(g2.x + g2.w * x, g2.b() - g2.h * y);
    let ease = Ease::of(&x).or(own_ease(&x.kind));
    // where the playhead is in it
    if let Some((from, to)) = span(s, &objs[0]) {
        let f = (s.f.t - from).secs() / (to - from).secs().max(1e-6);
        if (0.0..=1.0).contains(&f) {
            let p = pos(f as f32, 0.0);
            ui.draw.rect(rect(p.x, b.y, hair, b.h), t.sel_edge);
        }
    }
    let pts: Vec<Vec2> = (0..=48).map(|i| i as f32 / 48.0).map(|x| pos(x, ease.at(x))).collect();
    ui.draw.polyline(&pts, 1.5, t.text_1, false);
    let custom = matches!(Ease::of(&x), Ease::Custom(_));
    let h = ease.handles();
    let targets: Vec<String> = objs.iter().map(|o| s.addr(o)).collect();
    let label = format!("{} · {}", tr("trans.curve").text, s.name(&objs[0]));
    let mut edit: Option<([f32; 4], EditPhase)> = None;
    for k in 0..2usize {
        let end = pos(k as f32, k as f32);
        let p = pos(h[k * 2], h[k * 2 + 1]);
        let name = tr(if k == 0 { "trans.handle_out" } else { "trans.handle_in" }).text;
        ui.draw.line_butt(end, p, hair, t.text_3);
        let hit = rect(p.x - 9.0, p.y - 9.0, 18.0, 18.0);
        let id = ui.make_id(("ease", k));
        let o = ui.interact(hit, id, Sense::CLICK | Sense::DRAG);
        if o.drag_started && o.button == MouseButton::Left {
            *ui.state::<([f32; 4], bool)>(id) = (h, false);
        }
        if o.dragging || o.drag_ended {
            let (mut n, began) = *ui.state::<([f32; 4], bool)>(id);
            let fine = if grammar::careful(ui.input.mods) { grammar::FINE } else { 1.0 };
            n[k * 2] = (n[k * 2] + o.delta.x * fine / g2.w).clamp(0.0, 1.0);
            n[k * 2 + 1] = (n[k * 2 + 1] - o.delta.y * fine / g2.h).clamp(0.0, 1.0);
            if ui.input.take(pn_ui::core::Mods::NONE, pn_ui::core::Key::Escape) {
                ui.release();
                edit = Some((h, EditPhase::Cancel));
            } else if o.drag_ended {
                edit = began.then_some((n, EditPhase::End));
            } else if o.delta != vec2(0.0, 0.0) {
                edit = Some((n, if began { EditPhase::Change } else { EditPhase::Begin }));
                *ui.state::<([f32; 4], bool)>(id) = (n, true);
            }
        }
        ui.draw.circle(p, if o.hovered || o.dragging { 4.5 } else { 3.5 }, if o.dragging { t.accent } else if custom { t.text_1 } else { t.text_2 });
        ui.tooltip(&o, name, None, None);
        ui.node(id, ("ease", k), hit, Role::Key, name, |n| {
            n.value(&num!("{:.2}, {:.2}", h[k * 2], h[k * 2 + 1]));
            n.min_hit = 14.0;
        });
    }
    if let Some((n, phase)) = edit {
        let r = |x: f32| (x * 1000.0).round() / 1000.0;
        let a = json!({"targets": targets, "values": {"ease": "custom", "ease_from": [r(n[0]), r(n[1])], "ease_to": [r(n[2]), r(n[3])]}});
        if let Err(e) = s.drag(phase, &label, "param_set", a) {
            ui.set_hint(&e);
        }
        ui.repaint();
    }
}
fn span(s: &Session, o: &Obj) -> Option<(pn_base::Time, pn_base::Time)> {
    let Obj::Transition(i, e) = o else { return None };
    let (k, i, _) = s.seq()?.find(*i)?;
    crate::timeline::transition_at(&s.f.p, k, i, *e).map(|x| (x.from, x.to))
}
/// Media beside the cut, what is missing, and what can be done about it.
fn media(g: &mut Grid, ui: &mut Ui, s: &mut Session, o: &Obj) {
    let Obj::Transition(i, e) = o else { return };
    let (Some(q), Some(x)) = (s.seq().cloned(), at(s, o).cloned()) else { return };
    if !joined(s, o) {
        return;
    }
    let Ok(room) = Room::at(&s.f.p, &q, *i, *e == Edge::Head) else { return };
    let text = |n: Option<i64>| n.map_or_else(|| tr("trans.endless").text.to_string(), |n| trf("trans.frames", &[("n", &n.to_string())]));
    g.fact(ui, "room.after", tr("trans.after").text, &text(room.after));
    g.fact(ui, "room.before", tr("trans.before").text, &text(room.before));
    let n = q.rate.to_frame_round(x.dur);
    let (b, a) = room.lacks(n, frames_before(n, x.align as f64));
    if a + b > 0 {
        let what = stands_in(missing_word(&x));
        g.hint(ui, &trf("trans.lacks", &[("n", &(a + b).to_string()), ("what", tr(what).text)]), ui.theme.warn);
        g.buttons(ui, &["transition.fit"]);
        g.buttons(ui, &["transition.trim"]);
    }
    if x.kind == "morph_cut" {
        g.hint(ui, tr("trans.smooth_note").text, ui.theme.text_3);
    }
}
/// The word for what stands in for missing media.
pub fn stands_in(word: &str) -> &'static str {
    match word {
        w if w.contains("held") => "trans.held",
        w if w.contains("backwards") => "trans.bounced",
        _ => "trans.repeated",
    }
}
/// Arguments of a call that does something with the transitions or cuts that are meant.
pub fn edits(v: &[(pn_base::Id, Edge)]) -> Value {
    json!(v.iter().map(|(c, e)| format!("clip:{c}.{}", e.id())).collect::<Vec<_>>())
}
