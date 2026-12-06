//! Single colours of a photo or of its set (docs/design/photo-page.md, 4.1): a press on the photo picks one, its chip chooses it, its rows say what it becomes. It is a node,
//! so that D, ⌫ and R do to it what they do to everything; what is beside it goes on changing the whole photo.
use crate::desk::pick::{Mode, Taker};
use crate::objects::Obj;
use crate::photo_desk::{alone, ids, set, step};
use crate::session::{Page, Session};
use pn_commands::tools::photo_point::{Colour, is_point, of_photo};
use pn_ui::i18n::{Entry, tr};
use pn_ui::prelude::*;
use serde_json::{Value, json};

type Num = pn_base::Id;

pub const STRINGS: &[Entry] = &[
    ("photo.point", "Point colour", "点颜色"),
    ("photo.point_pick", "Pick a colour in the photo", "在照片中取色"),
    ("photo.range", "Range", "范围"),
];
/// A colour of a photo of the Photo page, and not a part of it: the node that it is.
pub fn here(s: &Session, owner: Num, node: Num) -> bool {
    s.page == Page::Photo && s.node(owner, node).is_some_and(is_point)
}
/// The node of what a photo shows is a colour of it, or of its set.
pub fn of(s: &Session, (clip, node): (Num, Num)) -> bool {
    s.page == Page::Photo && s.clip_ref(clip).is_some_and(|c| of_photo(&s.f.p, c).iter().any(|x| x.1.id == node))
}
/// The node of the whole photo (or set) beside it: what the sliders change while a colour is chosen.
pub fn beside(s: &Session, owner: Num, node: Num) -> Option<Num> {
    let g = s.grade_with(owner, node)?;
    let whole = |n: &&pn_model::Node| n.kind == pn_model::NodeType::Corrector && !pn_commands::tools::photo_parts::is_mask(n) && !is_point(n);
    g.nodes.iter().filter(whole).find(|n| n.label.is_empty()).or(g.nodes.iter().find(whole)).map(|n| n.id)
}
/// The colour that is lit, by its node.
fn lit(ui: &mut Ui) -> &mut Option<(Num, Num)> {
    ui.state::<Option<(Num, Num)>>(Id::new("photo.point.lit"))
}
/// One of the colours of the mixer was pressed instead.
pub fn put_out(ui: &mut Ui, s: &mut Session) {
    if lit(ui).take().is_some_and(|(k, n)| s.sub.contains(&Obj::Node(k, n))) {
        s.sub.clear()
    }
}
/// A colour of what is lit above is: the set, or this photo.
pub fn lit_here(ui: &mut Ui, s: &Session, c: &pn_model::Clip) -> bool {
    let owner = set(s, c).unwrap_or(c.id);
    lit(ui).is_some_and(|(k, n)| k == owner && here(s, k, n))
}
/// Arguments of a change of one that is there.
fn args(s: &Session, c: &pn_model::Clip, (k, n): (Num, Num)) -> Value {
    json!({"op": "point", "ids": ids(s, c), "alone": alone(s), "node": format!("node:{k}/{n}")})
}
/// D, ⌫ and R of a colour. False: it is none.
pub fn verb(s: &mut Session, ui: &mut Ui, id: &str, list: &[(Num, Num)]) -> bool {
    let (Some(c), [one]) = (s.target_clip(), list) else { return false };
    if !here(s, one.0, one.1) {
        return false;
    }
    let more = match id {
        "object.remove" | "object.removeClose" => json!({"remove_it": true}),
        "object.enable" => json!({"off": s.node(one.0, one.1).is_some_and(|n| n.enabled)}),
        "object.reset" => json!({"hue": 0, "saturation": 0, "luminance": 0, "range": 50}),
        _ => return false,
    };
    let mut a = args(s, &c, *one);
    a["alone"] = json!(one.0 == c.id);
    a["label"] = json!(format!("{} · {}", ui.cmds.label(id), tr("photo.point").text));
    if let (Some(a), Some(m)) = (a.as_object_mut(), more.as_object()) {
        a.extend(m.clone())
    }
    if s.run(ui, "photo", a).is_some() && id.starts_with("object.remove") {
        put_out(ui, s)
    }
    true
}
/// Takes the colour that was pressed in the photo (`'`, or the pipette).
fn take(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip) {
    let picking = s.pick.active(ui);
    if picking || s.pick.phase.is_some() {
        s.pick.taker = Taker::Point
    }
    if s.pick.phase != Some(EditPhase::End) {
        return;
    }
    let (Some(at), Some(q)) = (s.pick.swept.last().copied(), s.seq().filter(|q| q.album).cloned()) else { return };
    let Some(m) = s.f.p.media.get(&c.media).cloned() else { return };
    let [x, y, w, h] = pn_commands::tools::photo_part(&q, c, &m);
    let xy = [((at.x - x) / w.max(1e-6)).clamp(0.0, 1.0), ((at.y - y) / h.max(1e-6)).clamp(0.0, 1.0)];
    let name = tr("photo.point").text;
    let alone = alone(s);
    let a = json!({"op": "point", "ids": ids(s, c), "alone": alone, "xy": xy, "label": step(s, c, alone, name)});
    let Some(o) = s.run(ui, "photo", a) else { return };
    let made = o.json["node"].as_str().and_then(|n| n.strip_prefix("node:")?.split_once('/')).and_then(|(k, n)| Some((k.parse().ok()?, n.parse().ok()?)));
    if let Some((k, n)) = made {
        *lit(ui) = Some((k, n));
        s.set_sub(Obj::Node(k, n));
        ui.relayout()
    }
}
/// The pipette, and a chip for each colour that was picked. True: one of them is lit, and its rows are there instead of those of the mixer.
pub fn ui(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, pipette: Rect) -> bool {
    take(ui, s, c);
    let on = s.pick.active(ui) && s.pick.taker == Taker::Point;
    if IconButton::new("eyedropper", tr("photo.point_pick")).small().on(on).at(pipette).show(ui).clicked {
        s.pick.armed = if s.pick.armed.is_some() { None } else { Some(Mode::Replace) };
        s.pick.taker = Taker::Point
    }
    let owner = set(s, c).unwrap_or(c.id);
    let p = s.f.p.clone();
    // those of what is lit above: the set, or this photo
    let list: Vec<(Num, bool, Colour)> = of_photo(&p, c).into_iter().filter(|x| x.0 == owner).map(|x| (x.1.id, x.1.enabled, x.2)).collect();
    // (chosen by its name in the history, or anywhere else)
    if let Some(Obj::Node(k, n)) = s.sub.lead.clone().or_else(|| s.sub.iter().last().cloned()).filter(|_| s.sub.len() == 1)
        && k == owner
        && list.iter().any(|x| x.0 == n)
    {
        *lit(ui) = Some((k, n))
    }
    let at = *lit(ui);
    let mut pressed = None;
    const WIDE: f32 = 34.0;
    let per = ((ui.avail().w - 2.0 * dim::PAD) / WIDE).floor().max(1.0) as usize;
    for (r, row) in list.chunks(per).enumerate() {
        let mut line = ui.alloc_fill(26.0).inset2(dim::PAD, 0.0);
        for (i, (n, enabled, x)) in row.iter().enumerate() {
            let b = line.cut_l(WIDE).inset2(2.0, 0.0);
            let key = format!("point.{}", r * per + i + 1);
            let id = ui.make_id(&key);
            let o = ui.interact(b, id, Sense::BUTTON);
            let (sw, t, is) = (b.top_strip(20.0), ui.theme, at == Some((owner, *n)));
            if is {
                ui.draw.rrect(sw.inset(-2.0), 5.0, t.text_1);
                ui.draw.rrect(sw.inset(-1.0), 4.0, t.bg_panel)
            }
            let [r, g, b_] = x.rgb();
            ui.draw.rrect(sw, 3.0, Color::new(r, g, b_, if *enabled { 1.0 } else { 0.35 }));
            if !enabled {
                ui.draw.line(vec2(sw.x + 5.0, sw.cy()), vec2(sw.r() - 5.0, sw.cy()), 1.0, t.text_1)
            }
            if (x.hue, x.saturation, x.luminance) != (0.0, 0.0, 0.0) {
                ui.draw.circle(vec2(sw.cx(), sw.b() + 3.5), 1.5, t.text_2)
            }
            ui.tooltip(&o, tr("photo.point").text, None, None);
            ui.node(id, &key, b, Role::Button, tr("photo.point").text, |n| {
                n.flag(Flags::SELECTED, is);
            });
            if o.hovered {
                crate::photo_brush::show(ui, owner, *n)
            }
            if o.pressed {
                pressed = Some(*n)
            }
        }
    }
    if let Some(n) = pressed {
        *lit(ui) = Some((owner, n));
        s.set_sub(Obj::Node(owner, n));
        ui.relayout()
    }
    let Some((n, _, x)) = lit(ui).filter(|l| l.0 == owner).and_then(|l| list.iter().find(|x| x.0 == l.1).copied()) else { return false };
    ui.scope("point", |ui| rows(ui, s, c, (owner, n), &x));
    true
}
fn rows(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, node: (Num, Num), x: &Colour) {
    let held = ui.make_id("held");
    for (k, name, least, def, now) in [("hue", "photo.hue", -100.0, 0.0, x.hue), ("saturation", "photo.saturation", -100.0, 0.0, x.saturation), ("luminance", "photo.luminance", -100.0, 0.0, x.luminance), ("range", "photo.range", 0.0, 50.0, x.range)] {
        let name = tr(name).text;
        let d = ParamDesc { animatable: false, ..ParamDesc::float(k, name).range(least, 100.0).def(def).decimals(0) };
        let r = ui.alloc_fill(dim::ROW);
        let addr = format!("{}{k}", crate::photo_desk::ROWS);
        for a in ui.param_at(r, &d, &ParamVal::scalar(now as f32).addr(&addr), ParamLook::Row) {
            let Some((v, phase)) = crate::photo_parts::value(a, def) else { continue };
            *ui.state::<bool>(held) = matches!(phase, EditPhase::Begin | EditPhase::Change);
            let mut a = args(s, c, node);
            a[k] = json!(v.round());
            if let Err(e) = s.drag(phase, &step(s, c, node.0 == c.id, name), "photo", a) {
                ui.set_hint(&e)
            }
        }
    }
    // what is meant is seen while one of them is held
    if *ui.state::<bool>(held) {
        crate::photo_brush::show(ui, node.0, node.1)
    }
}
