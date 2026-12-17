//! An outline that is drawn on the picture by hand: a press makes a corner, a drag a curve, the first point (or Return, or a double click) closes it. Where
//! the picture of the clip lies on the frame is where the points lie on the picture.
use super::*;
use pn_model::vector::VPoint;
use pn_ui::i18n::Entry;

pub const STRINGS: &[Entry] = &[
    ("pen.drawing", "Drawing an outline", "正在画轮廓"),
    ("pen.hint", "Click: corner · drag: curve · first point or Return: close · ⌫: take back · Esc: leave", "点按：角点 · 拖动：曲线 · 第一个点或回车：闭合 · ⌫：撤回一点 · Esc：放弃"),
    ("pen.few", "An outline has three points or more", "轮廓至少需要三个点"),
    ("pen.name", "Outline", "轮廓"),
];
/// How near to the first point (on the screen) closes it.
const NEAR: f32 = 9.0;

/// An outline that is being drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    /// "clip:12" or "fx:88".
    pub target: String,
    /// The clip on whose picture it lies; 0: on the frame.
    pub clip: Id,
    pub name: String,
    /// 0..1 of the picture.
    pub pts: Vec<VPoint>,
    /// The handles of the last point are pulled.
    pub pulling: bool,
}
impl Controls {
    pub(super) fn draw_outline(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos) -> bool {
        let Some(mut d) = s.viewer.pen.clone() else { return false };
        let t = ui.theme;
        let clip = q.clip(d.clip).cloned();
        let gone = d.clip != 0 && !clip.as_ref().is_some_and(|c| shown(s, c));
        if gone || s.f.playing || ui.esc_of_tool() {
            s.viewer.pen = None;
            ui.repaint();
            return false;
        }
        let placed = clip.filter(|c| c.kind != ClipKind::Adjustment).map(|c| Placed::of(&s.f.p, q, &c, s.f.t));
        let size = placed.as_ref().map_or(g.map.size, |l| l.natural);
        let to = |p: [f32; 2]| {
            let v = mul(vec2(p[0], p[1]), size);
            g.map.to_screen(placed.as_ref().map_or(v, |l| l.to_frame(v - size * 0.5)))
        };
        let of = |m: Vec2| {
            let f = g.map.to_picture(m);
            let v = placed.as_ref().map_or(f, |l| l.to_layer(f) + size * 0.5);
            let p = div(v, size);
            [round(p.x, 5), round(p.y, 5)]
        };
        ui.set_hint(tr("pen.hint").text);
        let id = ui.make_id("pen");
        let o = ui.interact(g.area, id, Sense::CLICK | Sense::DRAG);
        let m = ui.input.mouse;
        let over = o.hovered || o.held;
        if over {
            ui.cursor(Cursor::Crosshair);
        }
        let first = d.pts.first().map(|p| to(p.p));
        let closes = d.pts.len() >= 3 && first.is_some_and(|p| (p - m).len() <= NEAR);
        let mut close = ui.input.take(Mods::NONE, Key::Enter);
        if ui.input.take(Mods::NONE, Key::Backspace) {
            d.pts.pop();
            d.pulling = false;
        }
        if o.cancelled && d.pulling {
            // (the point that was being made)
            d.pts.pop();
        }
        if o.pressed && o.button == MouseButton::Left {
            // (the second press of a double click lies on the point that the first one made)
            if o.clicks >= 2 && d.pts.len() >= 3 || closes {
                close = true;
            } else {
                let p = of(m);
                d.pts.push(VPoint::corner(p[0], p[1]));
                d.pulling = true;
            }
        } else if d.pulling && o.held {
            if let Some(p) = d.pts.last_mut() {
                let h = of(m);
                // a hand that trembles makes no curve
                let far = (to(p.p) - m).len() > 4.0;
                (p.h_out, p.h_in) = if far { (h, [2.0 * p.p[0] - h[0], 2.0 * p.p[1] - h[1]]) } else { (p.p, p.p) };
            }
        }
        if !o.held {
            d.pulling = false;
        }
        // what is there, and where the next stretch would go
        let mut line: Vec<Vec2> = vec![];
        let stretch = |a: &VPoint, b: &VPoint, line: &mut Vec<Vec2>| {
            line.extend((0..=16).map(|j| j as f32 / 16.0).map(|x| {
                let y = 1.0 - x;
                to(std::array::from_fn(|c| a.p[c] * y * y * y + 3.0 * a.h_out[c] * y * y * x + 3.0 * b.h_in[c] * y * x * x + b.p[c] * x * x * x))
            }))
        };
        d.pts.windows(2).for_each(|w| stretch(&w[0], &w[1], &mut line));
        ui.draw.push_clip(g.area);
        if line.len() > 1 {
            ui.draw.polyline(&line, 2.5, veil(0.6), false);
            ui.draw.polyline(&line, 1.25, t.osc_line, false);
        }
        if let (Some(a), true, false) = (d.pts.last(), over, d.pulling) {
            let b = if closes { d.pts[0] } else { VPoint::corner(of(m)[0], of(m)[1]) };
            let mut next = vec![];
            stretch(a, &b, &mut next);
            ui.draw.polyline(&next, 1.0, t.sel_edge, false);
        }
        for (i, p) in d.pts.iter().enumerate() {
            let c = to(p.p);
            if p.h_out != p.p {
                for h in [p.h_in, p.h_out] {
                    ui.draw.line(c, to(h), 1.0, t.text_3);
                    ui.draw.circle(to(h), 2.5, t.text_2);
                }
            }
            let r = if i == 0 && closes { 5.0 } else { 3.5 };
            ui.draw.circle(c, r + 1.0, veil(0.6));
            ui.draw.circle(c, r, if i == 0 { t.accent } else { t.sel_edge });
            ui.node(pn_ui::core::Id::NONE, ("pen.point", i), rect(c.x - 5.0, c.y - 5.0, 10.0, 10.0), Role::Custom, &d.name, |_| {});
        }
        ui.draw.pop_clip();
        ui.node(id, "pen", g.area, Role::Canvas, tr("pen.drawing").text, |n| {
            n.value(d.pts.len().to_string());
        });
        if close && d.pts.len() < 3 {
            s.say(ui, tr("pen.few").text.to_string());
            close = false;
        }
        if !close {
            s.viewer.pen = Some(d);
            ui.repaint();
            return true;
        }
        s.viewer.pen = None;
        let points: Vec<Value> = d.pts.iter().map(|p| json!({"p": p.p, "in": p.h_in, "out": p.h_out})).collect();
        let label = format!("{} · {}", tr("pen.name").text, d.name);
        if let Some(f) = s.run(ui, "mask", json!({"op": "add", "target": d.target, "shape": "path", "points": points, "label": label})).and_then(|o| o.json["fx"].as_str()?.strip_prefix("fx:")?.parse::<Id>().ok()) {
            s.set_sub(Obj::Fx(d.clip, f));
        }
        true
    }
}
