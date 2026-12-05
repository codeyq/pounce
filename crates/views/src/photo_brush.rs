//! What is drawn in a photo with the pointer (docs/design/photo-page.md, 4.2 and 4.3): strokes of a brush, gradients, ellipses, a place that is pressed; and which mask
//! lies over the photo as a film of colour. What was drawn becomes one command, in places of the photo.
use crate::desk::pick::{brush_of, set_brush};
use crate::session::Session;
use crate::viewer::picture::Pic;
use pn_commands::tools::photo_parts::{apply, to_photo};
use pn_ui::i18n::{Entry, tr};
use pn_ui::prelude::*;
use serde_json::{Value, json};

type Num = pn_base::Id;

pub const STRINGS: &[Entry] = &[
    ("brush.paint", "Paint over what belongs to it · [ ] size · Esc ends", "涂抹属于它的部分 · [ ] 大小 · Esc 结束"),
    ("brush.linear", "Drag from where it is full to where it ends · Esc cancels", "从完全生效处拖到消失处 · Esc 取消"),
    ("brush.radial", "Drag from the middle to a corner · Esc cancels", "从中心向一角拖动 · Esc 取消"),
    ("brush.color", "Press a colour in the photo · Esc cancels", "点按照片中的颜色 · Esc 取消"),
    ("brush.person", "Press the person · Esc cancels", "点按人物 · Esc 取消"),
    ("brush.repair", "Press a spot or paint over it · [ ] size · Esc ends", "点按或涂抹要修复的位置 · [ ] 大小 · Esc 结束"),
];
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Tool {
    /// A new mask, or more of one.
    Paint,
    Linear,
    Radial,
    Colour,
    Person,
    /// Until it is put away.
    Repair,
}
#[derive(Default)]
struct State {
    tool: Option<(Tool, Value)>,
    stroke: Vec<Vec2>,
    /// Mask that lies over the photo (owner, node), and until when.
    film: Option<(Num, Num)>,
    until: f64,
    flash: f64,
}
fn id() -> Id {
    Id::new("photo.brush")
}
/// The next press or drag in the photo is for this; `args`: the command that it becomes.
pub fn arm(ui: &mut Ui, s: &mut Session, tool: Tool, args: Value) {
    s.pick.aim = None;
    let st = ui.state::<State>(id());
    st.stroke.clear();
    st.tool = Some((tool, args));
    ui.repaint();
}
pub fn put_away(ui: &mut Ui) {
    ui.state::<State>(id()).tool = None
}
pub fn armed(ui: &mut Ui) -> Option<Tool> {
    ui.state::<State>(id()).tool.as_ref().map(|t| t.0)
}
/// The command of a tool that stays.
pub fn set_args(ui: &mut Ui, args: Value) {
    if let Some(t) = &mut ui.state::<State>(id()).tool {
        t.1 = args
    }
}
/// A mask lies over the photo while this is said.
pub fn show(ui: &mut Ui, owner: Num, node: Num) {
    let now = ui.time();
    let st = ui.state::<State>(id());
    (st.film, st.until) = (Some((owner, node)), now + 0.12);
    ui.repaint();
}
/// What was just found is seen for a moment.
pub fn flash(ui: &mut Ui) {
    let now = ui.time();
    ui.state::<State>(id()).flash = now + 1.0;
    ui.repaint();
}
/// The mask that lies over the photo now, as the viewer asks for it: clip and node.
pub fn film(ui: &mut Ui, s: &Session) -> Option<(Num, Num)> {
    if s.page != crate::session::Page::Photo {
        return None;
    }
    let now = ui.time();
    let st = ui.state::<State>(id());
    let (held, flash, of) = (now < st.until, now < st.flash, st.film);
    if !held && !flash {
        return None;
    }
    ui.repaint();
    let c = s.target_clip()?.id;
    match of.filter(|_| held) {
        Some((_, n)) => Some((c, n)),
        None => s.target_node().filter(|t| t.1 != 0).map(|t| (c, t.1)),
    }
}
/// The viewer calls this after its handles.
pub fn ui(ui: &mut Ui, s: &mut Session, pic: &Pic) {
    let Some((tool, args)) = ui.state::<State>(id()).tool.clone() else { return };
    let photo = s.target_clip().filter(|_| s.page == crate::session::Page::Photo);
    let (Some(c), Some(q)) = (photo, s.seq().filter(|q| q.album).cloned()) else { return put_away(ui) };
    let Some(m) = s.f.p.media.get(&c.media).cloned() else { return };
    if ui.input.take(Mods::NONE, Key::Escape) {
        return put_away(ui);
    }
    let area = pic.visible();
    let o = ui.interact(area, Id::new("photo.brush.area"), Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::Crosshair);
    let brush = matches!(tool, Tool::Paint | Tool::Repair);
    if brush {
        let (r, soft, all) = brush_of(ui);
        for (key, k) in [(Key::Char('['), 1.0 / 1.15), (Key::Char(']'), 1.15)] {
            if ui.input.take(Mods::NONE, key) {
                set_brush(ui, ((r * k).clamp(0.002, 0.2), soft, all))
            }
            if ui.input.take(Mods::SHIFT, key) {
                set_brush(ui, (r, (soft + if k > 1.0 { 0.1 } else { -0.1 }).clamp(0.0, 1.0), all))
            }
        }
    }
    let mouse = ui.input.mouse;
    let place = pic.place(mouse);
    let mut st = std::mem::take(&mut ui.state::<State>(id()).stroke);
    if o.pressed {
        st.clear()
    }
    let mut done = None;
    if o.pressed || o.held {
        let far = |q: &Vec2| (q.x - place.x).hypot(q.y - place.y) > 0.002;
        match tool {
            Tool::Linear | Tool::Radial => {
                st.truncate(1);
                st.push(place);
            }
            Tool::Colour | Tool::Person => {
                st.clear();
                st.push(place);
            }
            _ if st.last().is_none_or(far) && st.len() < 500 => st.push(place),
            _ => {}
        }
        ui.repaint();
    } else if !st.is_empty() {
        done = Some(std::mem::take(&mut st))
    }
    // ------------------------------------------------ what is drawn so far
    let map = pic.map();
    let to = |p: &Vec2| map.to_screen(vec2(p.x * pic.size.x, p.y * pic.size.y));
    let (radius, soft, _) = brush_of(ui);
    let px = radius * pic.rect.h;
    let col = ui.theme.info;
    ui.draw.push_clip(area);
    let pts: Vec<Vec2> = st.iter().map(to).collect();
    match tool {
        Tool::Paint | Tool::Repair => {
            if pts.len() > 1 {
                ui.draw.polyline(&pts, (px * 2.0).max(1.0), col.fade(0.35), false);
            }
            if area.contains(mouse) {
                let ring = |r: f32| -> Vec<Vec2> { (0..40).map(|i| (i as f32 / 40.0 * std::f32::consts::TAU).sin_cos()).map(|(y, x)| vec2(mouse.x + x * r, mouse.y + y * r)).collect() };
                ui.draw.polyline(&ring(px), 2.5, ui.theme.osc_casing, true);
                ui.draw.polyline(&ring(px), 1.0, col, true);
                if soft > 0.05 {
                    ui.draw.polyline(&ring(px * (1.0 - soft)), 1.0, col.fade(0.5), true);
                }
            }
        }
        Tool::Linear if pts.len() == 2 => {
            let (a, b) = (pts[0], pts[1]);
            let d = vec2(b.x - a.x, b.y - a.y);
            let n = vec2(-d.y, d.x);
            for (p, k) in [(a, 1.0), (vec2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5), 0.5), (b, 1.0)] {
                ui.draw.polyline(&[vec2(p.x - n.x * 4.0, p.y - n.y * 4.0), vec2(p.x + n.x * 4.0, p.y + n.y * 4.0)], 1.0, col.fade(k), false);
            }
            ui.draw.polyline(&pts, 1.0, col, false);
        }
        Tool::Radial if pts.len() == 2 => {
            let (a, b) = (pts[0], pts[1]);
            let ring: Vec<Vec2> = (0..64).map(|i| (i as f32 / 64.0 * std::f32::consts::TAU).sin_cos()).map(|(y, x)| vec2(a.x + x * (b.x - a.x), a.y + y * (b.y - a.y))).collect();
            ui.draw.polyline(&ring, 2.5, ui.theme.osc_casing, true);
            ui.draw.polyline(&ring, 1.0, col, true);
        }
        _ => {}
    }
    ui.draw.pop_clip();
    ui.set_hint(tr(match tool { Tool::Paint => "brush.paint", Tool::Linear => "brush.linear", Tool::Radial => "brush.radial", Tool::Colour => "brush.color", Tool::Person => "brush.person", Tool::Repair => "brush.repair" }).text);
    ui.state::<State>(id()).stroke = st;
    // ------------------------------------------------ what it becomes
    let Some(v) = done else { return };
    if matches!(tool, Tool::Linear | Tool::Radial) && (v.len() < 2 || (v[0].x - v[1].x).hypot(v[0].y - v[1].y) < 0.01) {
        return;
    }
    let m = to_photo(&q, &c, &m);
    let at = |p: &Vec2| apply(&m, [p.x as f64, p.y as f64]);
    let points: Vec<Value> = v.iter().map(|p| { let a = at(p); json!([a[0], a[1]]) }).collect();
    let mut a = args;
    a["ids"] = json!([format!("clip:{}", c.id)]);
    a["points"] = json!(points);
    if brush {
        // heights of the photo, not of the frame
        let (x, y) = (at(&v[0]), at(&vec2(v[0].x, v[0].y + radius)));
        a["radius"] = json!(((y[1] - x[1]).abs()).clamp(0.0005, 0.5));
        a["soft"] = json!(soft);
    }
    let name = match tool { Tool::Repair => tr("repair.repair").text, _ => crate::photo_parts::name_of(a["part"].as_str().unwrap_or("")) };
    if tool == Tool::Person || tool == Tool::Repair {
        // (it is looked for: not in the way of the next stroke)
        crate::photo_parts::start(ui, s, name, a);
        if tool == Tool::Person {
            put_away(ui)
        }
        return;
    }
    a["label"] = json!(name);
    if let Some(o) = s.run(ui, "photo", a) {
        crate::photo_parts::chosen(ui, s, &o.json);
        match (tool, o.json["mask"].as_str()) {
            // the next stroke goes on with this mask
            (Tool::Paint, Some(k)) => set_args(ui, json!({"op": "mask", "part": "brush", "mask": k})),
            _ => put_away(ui),
        }
    }
}
