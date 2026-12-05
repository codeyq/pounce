//! The tab Repair of the Photo page (docs/design/photo-page.md, 4.3): what takes things away, and everything that was repaired, one row each, drawn in the photo.
use crate::desk::cap;
use crate::photo_brush::{self, Tool};
use crate::photo_parts;
use crate::session::Session;
use crate::viewer::picture::Pic;
use pn_commands::tools::photo_parts::{apply, inverse, to_photo};
use pn_commands::tools::photo_repair::{self, How, Spot};
use pn_model::Clip;
use pn_ui::i18n::{Entry, tr, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("repair.repair", "Repair", "修复"),
    ("repair.how", "How", "方式"),
    ("repair.remove", "Remove", "移除"),
    ("repair.heal", "Heal", "修补"),
    ("repair.clone", "Clone", "仿制"),
    ("repair.red_eye", "Red eye", "红眼"),
    ("repair.dust", "Dust", "灰尘"),
    ("repair.people", "People in the background", "背景中的人物"),
    ("repair.find_dust", "Find dust", "查找灰尘"),
    ("repair.find_eyes", "Find red eyes", "查找红眼"),
    ("repair.size", "Size", "大小"),
    ("repair.soft", "Softness", "柔和度"),
    ("repair.brush", "Paint over it", "涂抹"),
    ("repair.again", "Another result", "另一个结果"),
    ("repair.delete", "Delete", "删除"),
    ("repair.none", "Nothing was repaired yet", "还没有修复"),
    ("repair.n", "{n} repaired", "已修复 {n} 处"),
    ("repair.photo", "This photo", "只这张"),
    ("repair.set", "Every photo of the set", "整组"),
];
const HOW: [(&str, &str); 3] = [("remove", "repair.remove"), ("heal", "repair.heal"), ("clone", "repair.clone")];

#[derive(Default)]
struct State {
    how: usize,
    chosen: Option<u32>,
    /// The tab is open: what was repaired is drawn in the photo.
    open: f64,
    drag: Option<(u32, bool, Vec2)>,
}
fn id() -> Id {
    Id::new("photo.repair")
}
fn word(s: &Spot) -> String {
    let k = if s.dust { "repair.dust" } else { match s.how { How::Remove => "repair.remove", How::Heal => "repair.heal", How::Clone => "repair.clone", How::RedEye => "repair.red_eye" } };
    if s.name.is_empty() { tr(k).text.to_string() } else { tr("part.person").text.to_string() }
}
fn call(c: &Clip, v: Value) -> Value {
    let mut a = json!({"op": "repair", "ids": [format!("clip:{}", c.id)]});
    if let (Some(a), Some(v)) = (a.as_object_mut(), v.as_object()) {
        a.extend(v.clone())
    }
    a
}
pub fn ui(ui: &mut Ui, s: &mut Session, c: &Clip, r: Rect) {
    let now = ui.time();
    ui.state::<State>(id()).open = now + 0.5;
    ScrollArea::vertical("photo.repair").pad(dim::PAD).gap(4.0).show(ui, r, |ui| {
        crate::photo_desk::own(ui, s, c);
        // ------------------------------------------------ by hand
        let names = HOW.map(|h| tr(h.1));
        let items = names.map(Choice::from);
        let mut at = ui.state::<State>(id()).how;
        let row = ui.alloc_fill(dim::CTL_S);
        if Segmented::new(cap("repair.how"), &items).at(row).show(ui, &mut at).changed {
            ui.state::<State>(id()).how = at;
            photo_brush::set_args(ui, json!({"op": "repair", "how": HOW[at.min(2)].0}))
        }
        let on = photo_brush::armed(ui) == Some(Tool::Repair);
        let row = ui.alloc_fill(24.0);
        if Button::new(cap("repair.brush")).icon("pen").on(on).at(row).show(ui).clicked {
            if on { photo_brush::put_away(ui) } else { photo_brush::arm(ui, s, Tool::Repair, json!({"op": "repair", "how": HOW[at.min(2)].0})) }
        }
        let (size, soft, all) = crate::desk::pick::brush_of(ui);
        let room = ["repair.size", "repair.soft"].map(|k| ui.draw.text.width(tr(k).text, T11).ceil()).into_iter().fold(0.0, f32::max);
        for (key, v, lo, hi) in [("repair.size", size * 100.0, 0.2, 20.0), ("repair.soft", soft * 100.0, 0.0, 100.0)] {
            let name = tr(key).text;
            let mut row = ui.alloc_fill(24.0);
            row.cut_l(room - ui.draw.text.width(name, T11).ceil());
            let d = ParamDesc::float(key, name).range(lo, hi).def(if key == "repair.size" { 2.0 } else { 50.0 }).unit("%").decimals(1);
            for a in ui.param_at(row, &d, &ParamVal::scalar(v), ParamLook::Inline) {
                if let Some((v, _)) = photo_parts::value(a, d.def[0]) {
                    let b = if key == "repair.size" { (v / 100.0, soft, all) } else { (size, v / 100.0, all) };
                    crate::desk::pick::set_brush(ui, b)
                }
            }
        }
        // ------------------------------------------------ found
        for (key, how, whose) in [("repair.find_dust", "dust", "repair.set"), ("repair.find_eyes", "red_eye", "repair.photo"), ("repair.people", "people", "repair.photo")] {
            let row = ui.alloc_fill(24.0);
            if Button::new(cap(key)).tip(tr(whose).text).at(row).show(ui).clicked {
                let name = tr(key).text;
                photo_parts::start(ui, s, name, call(c, json!({"how": how})))
            }
        }
        // ------------------------------------------------ what was repaired
        let list = photo_repair::of(c);
        let row = ui.alloc_fill(26.0);
        let text = if list.is_empty() { tr("repair.none").text.to_string() } else { trf("repair.n", &[("n", &list.len().to_string())]) };
        ui.draw.text_in(row, &text, T11, ui.theme.text_2, Align::Left);
        let chosen = ui.state::<State>(id()).chosen;
        for p in &list {
            let mut row = ui.alloc_fill(dim::CTL_S);
            let on = chosen == Some(p.id);
            let del = row.cut_r(24.0);
            let eye = row.cut_r(24.0);
            let key = format!("spot.{}", p.id);
            let text = format!("{}  {}", p.id, word(p));
            if Button::new(Caption::keyed(&key, &text)).small().ghost().on(on).at(row).show(ui).clicked {
                ui.state::<State>(id()).chosen = (!on).then_some(p.id)
            }
            if Button::new(Caption::keyed(&format!("{key}.on"), "")).icon(if p.off { "eye_off" } else { "eye" }).small().ghost().at(eye).show(ui).clicked {
                s.run(ui, "photo", call(c, json!({"spot": p.id, "off": !p.off, "label": word(p)})));
            }
            if Button::new(Caption::keyed(&format!("{key}.delete"), "")).icon("trash").small().ghost().at(del).show(ui).clicked {
                s.run(ui, "photo", call(c, json!({"spot": p.id, "remove_it": true, "label": tr("repair.delete").text})));
            }
            if on && p.how != How::RedEye && !p.points.is_empty() {
                let row = ui.alloc_fill(dim::CTL_S);
                if Button::new(cap("repair.again")).small().at(row).show(ui).clicked {
                    let name = tr("repair.again").text;
                    photo_parts::start(ui, s, name, call(c, json!({"spot": p.id, "again": true})))
                }
            }
        }
    });
}
/// Outlines of what was repaired, while the tab is open; of the chosen one also where it is taken from. Either is dragged.
pub fn in_photo(ui: &mut Ui, s: &mut Session, pic: &Pic) {
    let now = ui.time();
    if ui.state::<State>(id()).open < now || s.page != crate::session::Page::Photo {
        return;
    }
    let (Some(c), Some(q)) = (s.target_clip(), s.seq().filter(|q| q.album).cloned()) else { return };
    let Some(m) = s.f.p.media.get(&c.media).cloned() else { return };
    let list = photo_repair::of(&c);
    if list.is_empty() {
        return;
    }
    let photo = to_photo(&q, &c, &m);
    let frame = inverse(&photo);
    let map = pic.map();
    let screen = |p: [f32; 2]| { let a = apply(&frame, p.map(f64::from)); map.to_screen(vec2(a[0] as f32 * pic.size.x, a[1] as f32 * pic.size.y)) };
    let high = { let (a, b) = (screen([0.5, 0.0]), screen([0.5, 1.0])); (b.x - a.x).hypot(b.y - a.y) };
    let chosen = ui.state::<State>(id()).chosen;
    let area = pic.visible();
    let busy = photo_brush::armed(ui).is_some();
    let ring = |c: Vec2, r: f32| -> Vec<Vec2> { (0..40).map(|i| (i as f32 / 40.0 * std::f32::consts::TAU).sin_cos()).map(|(y, x)| vec2(c.x + x * r, c.y + y * r)).collect() };
    ui.draw.push_clip(area);
    let mut act = None;
    for p in list.iter().filter(|p| !p.points.is_empty()) {
        let r = (p.radius * high).max(5.0);
        let on = chosen == Some(p.id);
        let col = if on { ui.theme.accent } else { ui.theme.text_1.fade(if p.off { 0.35 } else { 0.8 }) };
        let pts: Vec<Vec2> = p.points.iter().map(|q| screen(*q)).collect();
        let mid = pts[0];
        let drag = ui.state::<State>(id()).drag.filter(|d| d.0 == p.id);
        let shift = |source: bool| drag.filter(|d| d.1 == source).map_or(vec2(0.0, 0.0), |d| d.2);
        let one = shift(false);
        if pts.len() == 1 {
            let v = ring(mid + one, r);
            ui.draw.polyline(&v, 2.5, ui.theme.osc_casing, true);
            ui.draw.polyline(&v, 1.0, col, true);
        } else {
            let v: Vec<Vec2> = pts.iter().map(|p| *p + one).collect();
            ui.draw.polyline(&v, 2.5, ui.theme.osc_casing, false);
            ui.draw.polyline(&v, 1.0, col, false);
        }
        let mut parts = vec![(false, mid)];
        if let (Some(f), true) = (p.from, on) {
            let from = screen([p.points[0][0] + f[0], p.points[0][1] + f[1]]) + shift(true);
            let v = ring(from, r);
            for k in v.chunks(2).filter(|k| k.len() == 2) {
                ui.draw.polyline(k, 1.5, ui.theme.accent, false);
            }
            ui.draw.polyline(&[mid + one, from], 1.0, ui.theme.accent.fade(0.5), false);
            parts.push((true, from));
        }
        if busy {
            continue;
        }
        for (source, at) in parts {
            let hit = rect(at.x - r, at.y - r, r * 2.0, r * 2.0).intersect(&area);
            let o = ui.interact(hit, Id::new(format!("photo.spot.{}.{source}", p.id)), Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::Grab);
            if o.clicked {
                ui.state::<State>(id()).chosen = Some(p.id)
            }
            if o.held && o.delta != vec2(0.0, 0.0) {
                let st = ui.state::<State>(id());
                st.chosen = Some(p.id);
                let was = st.drag.filter(|d| (d.0, d.1) == (p.id, source)).map_or(vec2(0.0, 0.0), |d| d.2);
                st.drag = Some((p.id, source, was + o.delta));
                ui.repaint();
            } else if !o.held && drag.is_some_and(|d| d.1 == source) {
                ui.state::<State>(id()).drag = None;
                act = Some((p.clone(), source, shift(source)))
            }
        }
    }
    ui.draw.pop_clip();
    let Some((p, source, by)) = act else { return };
    let back = |v: Vec2| { let a = map.to_picture(v); apply(&photo, [(a.x / pic.size.x) as f64, (a.y / pic.size.y) as f64]) };
    let name = word(&p);
    let a = if source {
        let f = p.from.unwrap_or([0.0; 2]);
        let to = back(screen([p.points[0][0] + f[0], p.points[0][1] + f[1]]) + by);
        json!({"spot": p.id, "source": to})
    } else {
        let to: Vec<[f64; 2]> = p.points.iter().map(|q| back(screen(*q) + by)).collect();
        json!({"spot": p.id, "points": to})
    };
    photo_parts::start(ui, s, &name, call(&c, a))
}
