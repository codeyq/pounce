//! Rulers along the picture and lines of one's own to lay things on (play-guides-rulers): a drag out of a ruler makes a guide, a guide that is dragged back goes; while
//! the rulers are shown guides are moved, locked and coloured, and what is dragged in the picture snaps to those that are seen.
use super::picture::Pic;
use pn_ui::core::Id as Wid;
use crate::session::{Axis, Session};
use pn_base::*;
use pn_model::drawn::Guide;
use pn_model::Sequence;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("ruler.across", "Ruler across", "水平标尺"),
    ("ruler.down", "Ruler down", "垂直标尺"),
    ("ruler.tip", "Drag out a guide", "拖出参考线"),
    ("ruler.guide", "Guide", "参考线"),
    ("ruler.add", "Add guide", "添加参考线"),
    ("ruler.move", "Move guide", "移动参考线"),
    ("ruler.remove", "Remove guide", "移除参考线"),
    ("ruler.lock", "Lock guide", "锁定参考线"),
    ("ruler.color", "Guide colour", "参考线颜色"),
    ("ruler.locked", "The guide is locked", "参考线已锁定"),
    ("ruler.none", "There are no guides", "没有参考线"),
    ("ruler.hint", "Drag: move · onto the ruler: remove", "拖动：移动 · 拖回标尺：移除"),
];
/// How high the ruler across is, and how wide the one down: its numbers stand in it.
pub const THICK: f32 = 14.0;
const SIDE: f32 = 30.0;

/// A guide that is being dragged: which one (none: a new one), and where it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drag {
    pub which: Option<usize>,
    pub upright: bool,
    pub at: f32,
}
/// Lines of the frame that the guides of one side are, in its pixels.
pub fn lines(s: &Session, axis: Axis, q: &Sequence, size: Vec2) -> (Vec<f32>, Vec<f32>) {
    let (mut xs, mut ys) = (vec![], vec![]);
    if s.overlays.own_guides_on(axis) {
        for g in &q.guides {
            if g.upright { xs.push(g.at * size.x) } else { ys.push(g.at * size.y) }
        }
    }
    (xs, ys)
}
fn color(t: &Theme, g: &Guide) -> Color {
    crate::timeline::label_color(g.color).map_or(t.accent, |l| l.chip)
}
/// The distance between two numbers of a ruler: 1, 2 or 5 and noughts, at least this many of its own unit.
pub fn step(least: f32) -> f32 {
    let ten = 10f32.powf(least.max(1e-3).log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * ten).find(|s| *s >= least - 1e-6).unwrap_or(10.0 * ten)
}
/// The guides, where the side shows them.
pub fn paint(ui: &mut Ui, s: &Session, axis: Axis, q: &Sequence, pic: &Pic) {
    if !s.overlays.own_guides_on(axis) || q.guides.is_empty() {
        return;
    }
    let t = ui.theme;
    let h = ui.draw.hair();
    let moving = s.viewer.guide.as_ref().and_then(|d| d.which);
    ui.draw.push_clip(pic.area);
    for (i, g) in q.guides.iter().enumerate().filter(|(i, _)| Some(*i) != moving) {
        let r = place(ui, pic, g.upright, g.at, h);
        ui.draw.rect(r, color(t, g));
        ui.node(Wid::NONE, ("guide", i), r.inset(-1.0), Role::Ruler, tr("ruler.guide").text, |n| {
            n.value(words(g, pic.size)).flag(Flags::READONLY, g.locked);
        });
    }
    ui.draw.pop_clip();
}
fn words(g: &Guide, size: Vec2) -> String {
    let l = if g.upright { size.x } else { size.y };
    format!("{:.1} px {:.2} %", g.at * l, g.at * 100.0)
}
fn place(ui: &Ui, pic: &Pic, upright: bool, at: f32, h: f32) -> Rect {
    if upright {
        rect(ui.draw.snap(pic.rect.x + at * pic.rect.w), pic.area.y, h, pic.area.h)
    } else {
        rect(pic.area.x, ui.draw.snap(pic.rect.y + at * pic.rect.h), pic.area.w, h)
    }
}
fn set(s: &mut Session, ui: &mut Ui, list: &[Guide], label: &str) {
    s.run(ui, "timeline", json!({"op": "guides", "guides": list, "label": label}));
    ui.relayout();
}
/// The rulers of one side, and the guides by hand. True while the pointer is on one of them.
pub fn show(ui: &mut Ui, s: &mut Session, axis: Axis, q: &Sequence, pic: &Pic) -> bool {
    if !s.overlays.rulers_on(axis) || pic.area.w < 80.0 || pic.area.h < 80.0 {
        return false;
    }
    let t = ui.theme;
    let mut busy = false;
    let top = rect(pic.area.x, pic.area.y, pic.area.w, THICK);
    let left = rect(pic.area.x, pic.area.y + THICK, SIDE, pic.area.h - THICK);
    let pct = s.viewer.ruler_percent;
    for (across, r) in [(true, top), (false, left)] {
        ui.draw.rect(r, t.bg_panel);
        let (from, len, own) = if across { (pic.rect.x, pic.rect.w, pic.size.x) } else { (pic.rect.y, pic.rect.h, pic.size.y) };
        let whole = if pct { 100.0 } else { own };
        let unit = len / whole.max(1.0);
        let by = step(52.0 / unit.max(1e-4));
        let (a, b) = if across { (r.x, r.r()) } else { (r.y, r.b()) };
        ui.draw.push_clip(r);
        let mut n = ((a - from) / (by * unit)).floor() as i32;
        while from + n as f32 * by * unit <= b {
            for k in 0..5 {
                let p = ui.draw.snap(from + (n as f32 + k as f32 / 5.0) * by * unit);
                let l = if k > 0 { 4.0 } else if across { THICK } else { SIDE };
                let h = ui.draw.hair();
                let m = if across { rect(p, r.b() - l, h, l) } else { rect(r.r() - l, p, l, h) };
                ui.draw.rect(m, t.line_firm);
            }
            let say = format!("{}", n as f32 * by);
            let p = from + n as f32 * by * unit;
            if across {
                ui.draw.text(p + 3.0, r.y + 9.0, &say, N10, t.text_3);
            } else {
                ui.draw.text(r.x + 2.0, p + 10.0, &say, N10, t.text_3);
            }
            n += 1;
        }
        ui.draw.pop_clip();
        let id = ui.make_id(("ruler", across as u8));
        let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG);
        let name = tr(if across { "ruler.across" } else { "ruler.down" }).text;
        ui.node(id, if across { "ruler.across" } else { "ruler.down" }, r, Role::Canvas, name, |n| {
            n.value(if pct { "%" } else { "px" });
        });
        if o.hovered {
            ui.set_hint(tr("ruler.tip").text);
            busy = true;
        }
        if o.pressed && o.button == MouseButton::Left && axis == Axis::Timeline {
            s.viewer.guide = Some(Drag { which: None, upright: !across, at: f32::NAN });
        }
    }
    ui.draw.rect(rect(pic.area.x, pic.area.y, SIDE, THICK), t.bg_panel);
    if axis != Axis::Timeline || !s.overlays.own_guides_on(axis) && s.viewer.guide.is_none() {
        return busy;
    }
    // guides by hand
    let inside = rect(pic.area.x + SIDE, pic.area.y + THICK, pic.area.w - SIDE, pic.area.h - THICK);
    let guides = q.guides.clone();
    for (i, g) in guides.iter().enumerate() {
        let r = place(ui, pic, g.upright, g.at, 1.0).intersect(&inside);
        let grab = if g.upright { rect(r.x - 3.0, r.y, 7.0, r.h) } else { rect(r.x, r.y - 3.0, r.w, 7.0) };
        let id = ui.make_id(("guide", i));
        let o = ui.interact(grab, id, Sense::CLICK | Sense::DRAG);
        if o.hovered || o.held {
            busy = true;
            ui.set_hint(tr(if g.locked { "ruler.locked" } else { "ruler.hint" }).text);
            ui.cursor(if g.locked { Cursor::Arrow } else if g.upright { Cursor::ResizeH } else { Cursor::ResizeV });
        }
        if o.pressed && o.button == MouseButton::Left && !g.locked && s.viewer.guide.is_none() {
            s.viewer.guide = Some(Drag { which: Some(i), upright: g.upright, at: g.at });
        }
        let menu = || {
            Menu::new().item("lock", tr("ruler.lock").text).checked(g.locked).item("remove", tr("ruler.remove").text).sep().labels()
        };
        if let Some(c) = ui.context_menu(&o, menu) {
            let mut list = guides.clone();
            match c.as_str() {
                "lock" => list[i].locked = !g.locked,
                "remove" => drop(list.remove(i)),
                x => list[i].color = serde_json::from_value(json!(x.strip_prefix("label.").unwrap_or("none"))).unwrap_or_default(),
            }
            set(s, ui, &list, tr(match c.as_str() { "lock" => "ruler.lock", "remove" => "ruler.remove", _ => "ruler.color" }).text);
            return true;
        }
    }
    let Some(mut d) = s.viewer.guide.clone() else { return busy };
    let m = ui.input.mouse;
    let gone = if d.upright { m.x < inside.x } else { m.y < inside.y } || !pic.area.contains(m);
    d.at = if d.upright { (m.x - pic.rect.x) / pic.rect.w.max(1.0) } else { (m.y - pic.rect.y) / pic.rect.h.max(1.0) };
    if s.toggles.snap && !ui.input.mods.has(Mods::CTRL) {
        // whole pixels, and the middle and the thirds of the frame
        let l = if d.upright { pic.size.x } else { pic.size.y };
        d.at = (d.at * l).round() / l.max(1.0);
        let on = if d.upright { pic.rect.w } else { pic.rect.h };
        if let Some(k) = [0.0, 1.0 / 3.0, 0.5, 2.0 / 3.0, 1.0].into_iter().find(|k| ((k - d.at) * on).abs() < 5.0) {
            d.at = k
        }
    }
    if ui.input.take(Mods::NONE, Key::Escape) {
        s.viewer.guide = None;
        ui.repaint();
        return true;
    }
    if ui.input.down[0] {
        let r = place(ui, pic, d.upright, d.at, 1.0);
        if !gone {
            ui.draw.rect(r, t.accent);
            let l = if d.upright { pic.size.x } else { pic.size.y };
            let say = if pct { format!("{:.2} %", d.at * 100.0) } else { format!("{:.0}", d.at * l) };
            ui.plate(m.x + 12.0, m.y + 12.0, &say, N11);
        }
        s.viewer.guide = Some(d);
        ui.repaint();
        return true;
    }
    s.viewer.guide = None;
    let mut list = guides;
    let (key, changed) = match d.which {
        Some(i) if i >= list.len() => return true,
        Some(i) if gone => {
            list.remove(i);
            ("ruler.remove", true)
        }
        Some(i) => {
            let was = std::mem::replace(&mut list[i].at, d.at);
            ("ruler.move", was != d.at)
        }
        None if gone || !d.at.is_finite() => return true,
        None => {
            list.push(Guide { upright: d.upright, at: d.at, ..Default::default() });
            *s.overlays.own_guides_of(axis) = true;
            ("ruler.add", true)
        }
    };
    if changed {
        let name = tr(key).text.to_string();
        set(s, ui, &list, &name);
    }
    true
}
