//! The tab Repair of the Photo page (docs/design/photo-page.md, 4.3): what takes things away, and everything that was repaired, one row each, drawn in the photo.
use crate::desk::cap;
use crate::objects::Obj;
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
    ("repair.people", "Find people in the background", "查找背景中的人物"),
    ("repair.find_dust", "Find dust", "查找灰尘"),
    ("repair.find_eyes", "Find red eyes", "查找红眼"),
    ("repair.size", "Size", "大小"),
    ("repair.soft", "Softness", "柔和度"),
    ("repair.brush", "Paint over it", "涂抹"),
    ("repair.again", "Another result", "另一个结果"),
    ("repair.whole", "Remove all of it", "移除整个物体"),
    ("repair.large", "{n}% of the photo is replaced: so much mostly leaves traces", "替换了照片的 {n}%：范围这么大，通常会留下痕迹"),
    ("repair.left", "Part of it goes on beyond the stroke and is cut off: paint over the rest too", "有一部分在笔迹之外，被截断了：把剩下的也涂上"),
    ("repair.delete", "Delete", "删除"),
    ("repair.on", "Enable", "启用"),
    ("repair.off", "Disable", "停用"),
    ("repair.none", "Nothing was repaired yet", "还没有修复"),
    ("repair.no_dust", "No dust was found", "没有找到灰尘"),
    ("repair.n", "{n} repaired", "已修复 {n} 处"),
    ("repair.photo", "This photo", "只这张"),
    ("repair.set", "Every photo of the group", "整个分组"),
    ("repair.no_photo", "The photo is not removed while repairing: no repair is chosen", "修复时不会移除照片：没有选中修复"),
];
const HOW: [(&str, &str); 4] = [("remove", "repair.remove"), ("heal", "repair.heal"), ("clone", "repair.clone"), ("red_eye", "repair.red_eye")];

#[derive(Default)]
struct State {
    how: usize,
    /// The tab is open: what was repaired is drawn in the photo.
    open: f64,
    drag: Option<(u32, bool, Vec2)>,
    /// The frame in which the places were drawn last: what was pulled then and is not there any more is not pulled.
    drawn: u64,
    /// Lines around what is replaced, by photo and spot, with what they were made of.
    lines: std::collections::HashMap<(u64, u32), (u64, Lines)>,
}
type Lines = std::sync::Arc<Vec<Vec<[f32; 2]>>>;
/// The line around what a spot replaces, made once.
fn lines(ui: &mut Ui, clip: u64, p: &Spot, aspect: f32) -> Lines {
    let mut k = pn_base::hash64(bytemuck::cast_slice(&p.points), p.radius.to_bits() as u64);
    k ^= p.patches.as_ref().map_or(0, |q| pn_base::hash64(q.cells.as_bytes(), p.whole as u64));
    let st = ui.state::<State>(id());
    if let Some(l) = st.lines.get(&(clip, p.id)).filter(|l| l.0 == k) {
        return l.1.clone();
    }
    let l: Lines = std::sync::Arc::new(photo_repair::outline(p, aspect));
    if st.lines.len() > 500 {
        st.lines.clear()
    }
    st.lines.insert((clip, p.id), (k, l.clone()));
    l
}
fn id() -> Id {
    Id::new("photo.repair")
}
/// What a place that was repaired is called: its number and what was done there.
pub(crate) fn name(c: &Clip, i: u32) -> String {
    photo_repair::of(c).iter().find(|s| s.id == i).map_or(String::new(), |s| format!("{i}  {}", word(s)))
}
/// The one that is chosen in this photo.
fn lit(s: &Session, c: &Clip) -> Option<u32> {
    match s.sub.lead.as_ref().or_else(|| s.sub.iter().last()) {
        Some(Obj::Spot(k, i)) if *k == c.id => Some(*i),
        _ => None,
    }
}
/// What was just repaired is chosen, as long as nobody chose something else meanwhile.
pub(crate) fn made(ui: &mut Ui, s: &mut Session, v: &Value) {
    let Some(c) = s.target_clip() else { return };
    let own = v["repaired"].as_array().into_iter().flatten().find(|x| x["photo"] == json!(format!("clip:{}", c.id)));
    let free = s.sub.is_empty() || photo_parts::is_whole(s) || s.sub.iter().all(|o| matches!(o, Obj::Spot(..) | Obj::Param(_)));
    let now = ui.time();
    if let Some([one]) = own.and_then(|x| x["spots"].as_array()).map(|v| &v[..])
        && free
        && ui.state::<State>(id()).open >= now
        && let Some(i) = one.as_u64()
    {
        s.set_sub(Obj::Spot(c.id, i as u32));
        ui.relayout()
    }
}
/// Why ⌫ takes nothing away: somebody repairs, and no repair is chosen. The photo is not what they mean.
pub(crate) fn keeps_the_photo(ui: &mut Ui, s: &Session) -> Option<&'static str> {
    let on = s.page == crate::session::Page::Photo && photo_brush::armed(ui) == Some(Tool::Repair);
    (on && !s.sub.iter().any(|o| matches!(o, Obj::Spot(..)))).then(|| tr("repair.no_photo").text)
}
/// ⌫ and D of a repair. (Everything else has no meaning for it.)
pub(crate) fn verb(s: &mut Session, ui: &mut Ui, verb: &str, v: &[Obj]) -> bool {
    let Some(Obj::Spot(k, i)) = v.first() else { return false };
    let Some((c, p)) = s.clip_ref(*k).cloned().and_then(|c| photo_repair::of(&c).into_iter().find(|p| p.id == *i).map(|p| (c, p))) else { return false };
    let more = match verb {
        "object.remove" | "object.removeClose" => json!({"spot": i, "remove_it": true}),
        "object.enable" => json!({"spot": i, "off": !p.off}),
        _ => {
            ui.set_hint(&format!("{}: {} {}", ui.cmds.label(verb), tr("reason.not_for").text, tr("repair.repair").text));
            return true;
        }
    };
    let mut a = call(s, &c, more);
    a["label"] = json!(format!("{} · {}", ui.cmds.label(verb), word(&p)));
    s.run(ui, "photo", a);
    true
}
fn word(s: &Spot) -> String {
    let k = if s.dust { "repair.dust" } else { match s.how { How::Remove => "repair.remove", How::Heal => "repair.heal", How::Clone => "repair.clone", How::RedEye => "repair.red_eye" } };
    if s.name.is_empty() { tr(k).text.to_string() } else { tr("part.person").text.to_string() }
}
/// For this photo and the others that are chosen.
fn call(s: &Session, c: &Clip, v: Value) -> Value {
    let mut a = json!({"op": "repair", "ids": crate::photo_desk::ids(s, c)});
    if let (Some(a), Some(v)) = (a.as_object_mut(), v.as_object()) {
        a.extend(v.clone())
    }
    a
}
pub fn ui(ui: &mut Ui, s: &mut Session, c: &Clip, r: Rect) {
    let now = ui.time();
    ui.state::<State>(id()).open = now + 0.5;
    ScrollArea::vertical("photo.repair").pad(dim::PAD).gap(4.0).show(ui, r, |ui| {
        crate::photo_desk::own(ui, s, c, 0.0);
        // ------------------------------------------------ by hand
        let names = HOW.map(|h| tr(h.1));
        let items = names.map(Choice::from);
        let mut at = ui.state::<State>(id()).how;
        let row = ui.alloc_fill(dim::CTL_S);
        if Segmented::new(cap("repair.how"), &items).at(row).show(ui, &mut at).changed {
            ui.state::<State>(id()).how = at;
            photo_brush::set_args(ui, json!({"op": "repair", "how": HOW[at.min(HOW.len() - 1)].0}))
        }
        let on = photo_brush::armed(ui) == Some(Tool::Repair);
        let row = ui.alloc_fill(24.0);
        if Button::new(cap("repair.brush")).icon("pen").on(on).at(row).show(ui).clicked {
            if on { photo_brush::put_away(ui) } else { photo_brush::arm(ui, s, Tool::Repair, json!({"op": "repair", "how": HOW[at.min(HOW.len() - 1)].0})) }
        }
        let (size, soft, all) = crate::desk::pick::brush_of(ui);
        for (key, v, lo, hi) in [("repair.size", size * 100.0, 0.2, 20.0), ("repair.soft", soft * 100.0, 0.0, 100.0)] {
            let d = ParamDesc::float(key, tr(key).text).range(lo, hi).def(if key == "repair.size" { 2.0 } else { 50.0 }).unit("%").decimals(1);
            // (as wide as the rows of the other tabs)
            let row = ui.alloc_fill(dim::ROW).inset2(-dim::PAD, 0.0);
            for a in ui.param_at(row, &d, &ParamVal::scalar(v), ParamLook::Row) {
                if let Some((v, _)) = photo_parts::value(a, d.def[0]) {
                    let b = if key == "repair.size" { (v / 100.0, soft, all) } else { (size, v / 100.0, all) };
                    crate::desk::pick::set_brush(ui, b)
                }
            }
        }
        // ------------------------------------------------ found
        for (key, how, whose) in [("repair.find_dust", "dust", "repair.set"), ("repair.find_eyes", "red_eye", "repair.photo"), ("repair.people", "people", "repair.photo")] {
            let row = ui.alloc_fill(24.0);
            let o = Button::new(cap(key)).tip(tr(whose).text).at(row).show(ui);
            if o.clicked {
                let name = tr(key).text;
                let a = call(s, c, json!({"how": how}));
                photo_parts::start(ui, s, name, a)
            }
            // what is looked for is seen
            if how == "dust" {
                crate::photo_versions::spots(ui, s, c, o.hovered)
            }
        }
        // ------------------------------------------------ what was repaired
        let list = photo_repair::of(c);
        let row = ui.alloc_fill(26.0);
        let text = if list.is_empty() { tr("repair.none").text.to_string() } else { trf("repair.n", &[("n", &list.len().to_string())]) };
        ui.draw.text_in(row, &text, T11, ui.theme.text_2, Align::Left);
        let chosen = lit(s, c);
        for p in &list {
            let mut row = ui.alloc_fill(dim::CTL_S);
            let on = chosen == Some(p.id);
            let del = row.cut_r(24.0);
            let eye = row.cut_r(24.0);
            let key = format!("spot.{}", p.id);
            let text = format!("{}  {}", p.id, word(p));
            let o = crate::photo_desk::line(ui, &key, &text, on, row);
            if o.clicked || o.right_clicked {
                s.set_sub(Obj::Spot(c.id, p.id));
                ui.relayout()
            }
            // (its menu has what the keys do to it, G-24)
            if let Some(x) = ui.context_menu(&o, || Menu::new().cmd("object.enable").cmd("object.remove")) {
                ui.run(&x)
            }
            if Button::new(Caption::keyed(&format!("{key}.on"), tr(if p.off { "repair.on" } else { "repair.off" }).text)).icon(if p.off { "eye_off" } else { "eye" }).small().ghost().at(eye).show(ui).clicked {
                let a = call(s, c, json!({"spot": p.id, "off": !p.off, "label": word(p)}));
                s.run(ui, "photo", a);
            }
            if Button::new(Caption::keyed(&format!("{key}.delete"), tr("repair.delete").text)).icon("trash").small().ghost().at(del).show(ui).clicked {
                let a = call(s, c, json!({"spot": p.id, "remove_it": true, "label": tr("repair.delete").text}));
                s.run(ui, "photo", a);
            }
            // (what cannot be done well says how much it is)
            if p.large > 0.0 {
                let row = ui.alloc_fill(28.0);
                let t = trf("repair.large", &[("n", &format!("{:.0}", (p.large * 100.0).max(1.0)))]);
                ui.draw.text_wrapped(row, &t, T10, ui.theme.text_3, Align::Left, 2);
            }
            // (nor does what hangs in the air now go unsaid)
            if !p.left().is_empty() && !p.off {
                let row = ui.alloc_fill(28.0);
                ui.draw.text_wrapped(row, tr("repair.left").text, T10, ui.theme.text_3, Align::Left, 2);
            }
            if on && p.how != How::RedEye && !p.points.is_empty() {
                let row = ui.alloc_fill(dim::CTL_S);
                if Button::new(cap("repair.again")).small().at(row).show(ui).clicked {
                    let name = tr("repair.again").text;
                    let a = call(s, c, json!({"spot": p.id, "again": true}));
                    photo_parts::start(ui, s, name, a)
                }
                // a part of a thing: all of it is offered
                if p.more {
                    let row = ui.alloc_fill(dim::CTL_S);
                    if Button::new(cap("repair.whole")).small().at(row).show(ui).clicked {
                        let name = tr("repair.whole").text;
                        let a = call(s, c, json!({"spot": p.id, "whole": true}));
                        photo_parts::start(ui, s, name, a)
                    }
                }
            }
        }
    });
}
/// Outlines of what is replaced, while the tab is open; of the chosen one also where it is taken from. Either is dragged.
pub fn in_photo(ui: &mut Ui, s: &mut Session, pic: &Pic) {
    let now = ui.time();
    if ui.state::<State>(id()).open < now || s.page != crate::session::Page::Photo {
        return;
    }
    let (Some(c), Some(q)) = (s.target_clip(), s.seq().filter(|q| q.album).cloned()) else { return };
    let Some(m) = s.f.p.media.get(&c.media).cloned() else { return };
    let list = photo_repair::of(&c);
    let now_in = ui.frame_no();
    let st = ui.state::<State>(id());
    let gone = std::mem::replace(&mut st.drawn, now_in) + 1 < now_in;
    st.drag = st.drag.filter(|d| !gone && list.iter().any(|p| p.id == d.0));
    if list.is_empty() {
        return;
    }
    let photo = to_photo(&q, &c, &m);
    let frame = inverse(&photo);
    let map = pic.map();
    let screen = |p: [f32; 2]| { let a = apply(&frame, p.map(f64::from)); map.to_screen(vec2(a[0] as f32 * pic.size.x, a[1] as f32 * pic.size.y)) };
    let high = { let (a, b) = (screen([0.5, 0.0]), screen([0.5, 1.0])); (b.x - a.x).hypot(b.y - a.y) };
    let chosen = lit(s, &c);
    let area = pic.visible();
    let busy = photo_brush::armed(ui).is_some();
    let ring = |c: Vec2, r: f32| -> Vec<Vec2> { (0..40).map(|i| (i as f32 / 40.0 * std::f32::consts::TAU).sin_cos()).map(|(y, x)| vec2(c.x + x * r, c.y + y * r)).collect() };
    ui.draw.push_clip(area);
    let mut act = None;
    let aspect = { let (a, b) = (screen([0.0, 0.5]), screen([1.0, 0.5])); (b.x - a.x).hypot(b.y - a.y) / high.max(1.0) };
    for p in list.iter().filter(|p| p.points.is_empty()) {
        let col = if chosen == Some(p.id) { ui.theme.accent } else { ui.theme.text_1.fade(if p.off { 0.35 } else { 0.8 }) };
        for l in lines(ui, c.id, p, aspect).iter() {
            let v: Vec<Vec2> = l.iter().map(|q| screen(*q)).collect();
            ui.draw.polyline(&v, 2.5, ui.theme.osc_casing, true);
            ui.draw.polyline(&v, 1.0, col, true);
        }
    }
    for p in list.iter().filter(|p| !p.points.is_empty()) {
        let r = (p.radius * high).max(5.0);
        let on = chosen == Some(p.id);
        let col = if on { ui.theme.accent } else { ui.theme.text_1.fade(if p.off { 0.35 } else { 0.8 }) };
        let pts: Vec<Vec2> = p.points.iter().map(|q| screen(*q)).collect();
        let mid = pts[0];
        let drag = ui.state::<State>(id()).drag.filter(|d| d.0 == p.id);
        let shift = |source: bool| drag.filter(|d| d.1 == source).map_or(vec2(0.0, 0.0), |d| d.2);
        let one = shift(false);
        if pts.len() == 1 && !p.whole {
            let v = ring(mid + one, r);
            ui.draw.polyline(&v, 2.5, ui.theme.osc_casing, true);
            ui.draw.polyline(&v, 1.0, col, true);
        } else {
            for l in lines(ui, c.id, p, aspect).iter() {
                let v: Vec<Vec2> = l.iter().map(|q| screen(*q) + one).collect();
                ui.draw.polyline(&v, 2.5, ui.theme.osc_casing, true);
                ui.draw.polyline(&v, 1.0, col, true);
            }
        }
        // where something is cut off
        for q in p.left().iter().filter(|_| !p.off) {
            let v = ring(screen(*q), 6.0);
            ui.draw.polyline(&v, 3.5, ui.theme.osc_casing, true);
            ui.draw.polyline(&v, 1.5, ui.theme.warn, true);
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
            if o.pressed && chosen != Some(p.id) {
                s.set_sub(Obj::Spot(c.id, p.id));
                ui.relayout()
            }
            if o.cancelled {
                ui.state::<State>(id()).drag = None;
                ui.relayout()
            } else if o.held && o.delta != vec2(0.0, 0.0) {
                let st = ui.state::<State>(id());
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
    let a = call(s, &c, a);
    photo_parts::start(ui, s, &name, a)
}
