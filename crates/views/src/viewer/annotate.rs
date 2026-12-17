//! What is drawn on markers (edit-annotations): seen over the picture at the time of the marker, and drawn by hand: one drag makes one shape on the marker that is
//! chosen or lies under the playhead, else on a new one. Never part of the result (a file has it where its job says so).
use super::picture::Pic;
use crate::objects::Obj;
use crate::session::Session;
use pn_base::*;
use pn_model::{Drawing, DrawingKind, Sequence};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("annotate.drawing", "Drawing on the picture", "正在画面上批注"),
    ("annotate.hint", "Drag: draw · Esc: leave", "拖动：绘制 · Esc：放弃"),
    ("annotate.none", "Nothing is drawn here", "这里没有批注"),
    ("annotate.name", "Annotation", "画面批注"),
    ("annotate.label", "Annotation · {kind}", "批注 · {kind}"),
    ("annotate.arrow", "Arrow", "箭头"),
    ("annotate.line", "Line", "直线"),
    ("annotate.ellipse", "Ellipse", "椭圆"),
    ("annotate.rectangle", "Rectangle", "矩形"),
    ("annotate.stroke", "Freehand", "手绘"),
];
/// A shape that is being drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Making {
    pub kind: DrawingKind,
    pub points: Vec<[f32; 2]>,
    pub down: bool,
}
pub fn kind_name(k: DrawingKind) -> &'static str {
    tr(match k {
        DrawingKind::Arrow => "annotate.arrow",
        DrawingKind::Line => "annotate.line",
        DrawingKind::Ellipse => "annotate.ellipse",
        DrawingKind::Rectangle => "annotate.rectangle",
        DrawingKind::Stroke => "annotate.stroke",
    })
    .text
}
/// The marker that is meant: the chosen one, else the one at the playhead.
pub fn marker(s: &Session) -> Option<pn_base::Id> {
    let q = s.seq()?;
    let chosen = s.sel.iter().find_map(|o| if let Obj::Marker(m) = o { Some(*m) } else { None }).filter(|m| pn_model::edit::marker(q, *m).is_some());
    chosen.or_else(|| q.markers.iter().find(|m| !m.off && q.rate.snap_down(m.t) == q.rate.snap_down(s.f.t)).map(|m| m.id))
}
fn shape(ui: &mut Ui, pic: &Pic, d: &Drawing) {
    let (w, h) = (pic.rect.w, pic.rect.h);
    let [r, g, b] = d.rgb();
    let c = Color { r, g, b, a: 1.0 };
    let width = d.stroke(h).max(1.0);
    for l in d.lines(w, h) {
        let p: Vec<Vec2> = l.iter().map(|q| vec2(pic.rect.x + q[0], pic.rect.y + q[1])).collect();
        ui.draw.polyline(&p, width + 2.0, veil(0.45), false);
        ui.draw.polyline(&p, width, c, false);
    }
}
/// The shapes of the moment.
pub fn paint(ui: &mut Ui, q: &Sequence, t: Time, pic: &Pic) {
    let list = pn_model::drawn::at(q, t);
    if list.is_empty() {
        return;
    }
    ui.draw.push_clip(pic.area);
    list.iter().for_each(|d| shape(ui, pic, d));
    ui.draw.pop_clip();
    ui.node(pn_ui::core::Id::NONE, "annotations", pic.rect, Role::Custom, tr("annotate.name").text, |n| {
        n.value(list.iter().map(|d| kind_name(d.kind)).collect::<Vec<_>>().join(" "));
    });
}
/// Drawing by hand; true while it goes on.
pub fn draw(ui: &mut Ui, s: &mut Session, q: &Sequence, pic: &Pic) -> bool {
    let Some(mut m) = s.viewer.annotate.clone() else { return false };
    if s.f.playing || ui.esc_of_tool() {
        s.viewer.annotate = None;
        ui.repaint();
        return false;
    }
    ui.set_hint(tr("annotate.hint").text);
    let id = ui.make_id("annotate");
    let o = ui.interact(pic.area, id, Sense::CLICK | Sense::DRAG);
    if o.hovered || o.held {
        ui.cursor(Cursor::Crosshair);
    }
    ui.node(id, "annotate", pic.area, Role::Canvas, tr("annotate.drawing").text, |n| {
        n.value(kind_name(m.kind));
    });
    let round = |x: f32| (x * 1e5).round() / 1e5;
    let at = |p: Vec2| [round(((p.x - pic.rect.x) / pic.rect.w.max(1.0)).clamp(0.0, 1.0)), round(((p.y - pic.rect.y) / pic.rect.h.max(1.0)).clamp(0.0, 1.0))];
    let here = at(ui.input.mouse);
    if o.cancelled {
        // (what was drawn so far is given up, and the tool stays)
        m.down = false;
        m.points.clear();
        s.viewer.annotate = Some(m);
        ui.repaint();
        return true;
    }
    if o.pressed && o.button == MouseButton::Left {
        (m.down, m.points) = (true, vec![at(o.origin)]);
    } else if m.down && o.held {
        if m.kind == DrawingKind::Stroke {
            // (points that a hand makes, no closer than it trembles)
            let far = m.points.last().is_none_or(|l| ((l[0] - here[0]) * pic.rect.w).hypot((l[1] - here[1]) * pic.rect.h) >= 2.0);
            if far && m.points.len() < pn_model::MAX_POINTS {
                m.points.push(here)
            }
        } else {
            m.points.truncate(1);
            m.points.push(here);
        }
    }
    // as those that are there are, else as they begin
    let mark = marker(s);
    let like = mark.and_then(|i| pn_model::edit::marker(q, i)).and_then(|x| x.marker.shapes.last().cloned()).unwrap_or_default();
    let new = Drawing { kind: m.kind, points: m.points.clone(), ..like };
    if m.points.len() > 1 {
        ui.draw.push_clip(pic.area);
        shape(ui, pic, &new);
        ui.draw.pop_clip();
    }
    let done = m.down && !o.held;
    if !done {
        s.viewer.annotate = Some(m);
        ui.repaint();
        return true;
    }
    s.viewer.annotate = None;
    // (a press without a drag draws nothing)
    if new.points.len() < 2 || new.problem().is_some() || new.points.iter().all(|p| *p == new.points[0]) {
        return true;
    }
    let label = trf("annotate.label", &[("kind", kind_name(m.kind))]);
    let args = match mark {
        Some(i) => json!({"op": "annotate", "id": format!("marker:{i}"), "shapes": [new], "keep": true, "label": label}),
        None => json!({"op": "add", "at": "playhead", "shapes": [new], "label": label}),
    };
    if let Some(out) = s.run(ui, "marker", args) {
        if let Some(i) = mark.or_else(|| out.json["id"].as_u64()) {
            s.sel.replace(Obj::Marker(i));
            s.sub.clear();
        }
    }
    ui.relayout();
    true
}
