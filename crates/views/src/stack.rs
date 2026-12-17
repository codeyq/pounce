//! Two timelines at the same time (edit-stacked): the upper one is the source, shown in the source viewer and cut from, the lower one is the one that is edited. What
//! goes down keeps what was done to it: the clips go, with their grades, effects and levels.
use crate::objects::Obj;
use crate::session::{Axis, Session};
use crate::timeline::label_color;
use pn_base::*;
use pn_model::*;
type Id = pn_base::Id;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("stack.title", "Source timeline", "源时间线"),
    ("stack.edge", "Height of the source timeline", "源时间线的高度"),
    ("stack.close", "Close the source timeline", "关闭源时间线"),
    ("stack.choose", "Choose the source timeline", "选择源时间线"),
    ("stack.none", "Another timeline is needed", "需要另一条时间线"),
    ("stack.hint", "Click: look at it · double-click: mark the clip · I and O: mark · Insert and Overwrite bring it down with its grades", "单击查看 · 双击标记片段 · I 与 O 标记入出点 · 插入与覆盖会连同调色带到下方"),
];
const HEAD: f32 = 26.0;
const RULER: f32 = 18.0;
const LABEL: f32 = 40.0;
/// The part of the panel that the upper one takes, as it is kept.
const PART: &str = "timeline/stack";
fn part(ui: &Ui) -> f32 {
    ui.persist.f32(PART).unwrap_or(0.4).clamp(0.2, 0.7)
}
/// How much of the panel the upper one takes.
pub fn height(ui: &Ui, area: f32) -> f32 {
    let part = part(ui);
    (area * part).floor().max(96.0).min(area - 120.0)
}
/// The timeline that is shown above, if it is still there and another one than the one that is edited.
pub fn shown(s: &Session) -> Option<SequenceRef> {
    let id = s.win.stack?;
    let own = s.seq().map_or(0, |q| q.id);
    s.f.p.seq(id).filter(|q| q.id != own).cloned()
}
/// Those that can be shown above, with their names: at a glance (those that are not read stay so). An album is none: photos have no time (G-13).
pub fn others(s: &Session) -> Vec<(Id, String)> {
    let own = s.seq().map_or(0, |q| q.id);
    let gone = s.f.p.trashed_bins();
    let mut v: Vec<(Id, String)> = s.f.p.sequences.glances().filter(|q| q.id != own && !q.album && !gone.contains(&q.bin)).map(|q| (q.id, q.name)).collect();
    v.sort_by(|a, b| a.1.cmp(&b.1));
    v
}
/// Shown above, and in the source viewer; None: no more.
pub fn set(s: &mut Session, ui: &mut Ui, id: Option<Id>) {
    s.win.stack = id;
    if let Some(i) = id
        && s.show_timeline(i)
    {
        picked(s, i);
    }
    ui.relayout();
}
/// The source is what is spoken of.
pub fn picked(s: &mut Session, id: Id) {
    if s.sel.iter().last() != Some(&Obj::Timeline(id)) {
        s.sel.replace(Obj::Timeline(id));
        s.hold()
    }
}
pub fn show(ui: &mut Ui, s: &mut Session, r: Rect) {
    let Some(q) = shown(s) else { return };
    let t = ui.theme;
    ui.push_scope("stack");
    let mut area = ui.draw.snap_rect(r);
    ui.draw.rect(area, t.bg_void);
    let edge = area.cut_b(5.0);
    divider(ui, r, edge);
    let head = area.cut_t(HEAD);
    ui.draw.rect(head, t.bg_panel);
    header(ui, s, head, &q);
    lanes(ui, s, area, &q);
    ui.node(pn_ui::prelude::Id::NONE, "pane", r, Role::Group, tr("stack.title").text, |n| {
        n.value(q.name.to_string());
    });
    ui.pop_scope();
}
/// An edge as the others: pulled, by the keys too, put back by a double-click and by Esc (G-31, G-61).
fn divider(ui: &mut Ui, whole: Rect, r: Rect) {
    let t = ui.theme;
    let id = ui.make_id("divider");
    let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::ResizeV);
    ui.draw.rect(rect(r.x, r.cy() - 0.5, r.w, 1.0), if o.hovered || o.held { t.accent } else { t.bg_app });
    let pulled = ui.edge(id, r);
    if o.double_clicked {
        ui.persist.remove(PART);
        ui.relayout()
    } else if !ui.kept_back(&o, &[PART]) && (o.dragging || pulled != 0.0) {
        // (the panel is as high as it was: the part of it that is above the pointer)
        let panel = (whole.h / part(ui)).max(1.0);
        let to = if pulled != 0.0 { part(ui) + pulled / panel } else { (ui.input.mouse.y - whole.y) / panel };
        ui.persist.set_f32(PART, to.clamp(0.2, 0.7));
        ui.relayout()
    }
    ui.node(id, "divider", r, Role::Splitter, tr("stack.edge").text, |n| n.min_hit = 5.0);
}
fn header(ui: &mut Ui, s: &mut Session, r: Rect, q: &SequenceRef) {
    let t = ui.theme;
    let mut c = r.inset2(8.0, 2.0);
    let b = c.cut_r(22.0);
    let o = IconButton::new("close", Caption::keyed("close", tr("stack.close").text)).small().at(b).show(ui);
    if o.clicked {
        set(s, ui, None);
        return;
    }
    c.cut_r(6.0);
    for id in ["place.overwrite", "place.insert"] {
        let w = ui.draw.text.width(&ui.cmds.label(id), T11.weight(500)) + 40.0;
        let b = c.cut_r(w.min(c.w));
        // (they speak of the source that is selected: this one)
        let o = Button::new(Caption::keyed(id, &ui.cmds.label(id))).at(b).show(ui);
        if o.clicked {
            s.show_timeline(q.id);
            picked(s, q.id);
            ui.run(id);
        }
        c.cut_r(6.0);
    }
    let items = others(s);
    let w = (ui.draw.text.width(&q.name, T12.weight(600)) + 28.0).min(c.w * 0.6);
    let b = c.cut_l(w);
    let o = Button::new(Caption::keyed("choose", &q.name)).at(b).show(ui);
    ui.tooltip(&o, tr("stack.choose").text, None, None);
    let menu = || items.iter().fold(Menu::new(), |m, x| m.item(&format!("timeline.{}", x.0), &x.1));
    if let Some(v) = ui.menu_button(&o, menu)
        && let Some(id) = v.strip_prefix("timeline.").and_then(|v| v.parse::<Id>().ok())
    {
        set(s, ui, Some(id))
    }
    c.cut_l(10.0);
    let (i, o) = (q.mark_in, q.mark_out);
    if i.is_some() || o.is_some() {
        let tc = |t: Time| q.rate.timecode(q.rate.to_frame(t) + q.rate.to_frame(q.start_tc), q.drop_frame);
        let text = format!("{} – {}", i.map_or("…".into(), tc), o.map_or("…".into(), tc));
        ui.draw.text_elided(c, &text, N10, t.text_2, Align::Left, Elide::End);
        ui.node(pn_ui::prelude::Id::NONE, "range", c, Role::Text, tr("stack.title").text, |n| {
            n.value(text.clone());
        });
    }
}
fn lanes(ui: &mut Ui, s: &mut Session, area: Rect, q: &SequenceRef) {
    let t = ui.theme;
    let len = q.duration().max(q.rate.frame_dur());
    let mut body = area;
    let labels = body.cut_l(LABEL.min(body.w * 0.2));
    ui.draw.rect(labels, t.bg_panel);
    let x = |time: Time| body.x + (time.0 as f64 / len.0 as f64 * body.w as f64) as f32;
    let tracks: Vec<TrackRef> = q.video.iter().rev().chain(&q.audio).cloned().collect();
    let room = (body.h - RULER).max(1.0);
    let h = (room / tracks.len().max(1) as f32).clamp(8.0, 44.0).floor();
    // what is marked
    let (mi, mo) = (q.mark_in, q.mark_out);
    if mi.is_some() || mo.is_some() {
        let (a, b) = (x(mi.unwrap_or_default()), x(mo.unwrap_or(len)));
        ui.draw.rect(rect(a, body.y, (b - a).max(1.0), body.h), t.accent.alpha(0.14));
    }
    let mut under: Option<(String, Time, Time)> = None;
    for (k, tr_) in tracks.iter().enumerate() {
        let y = body.y + RULER + k as f32 * h;
        if y + h > body.b() + 0.5 {
            break;
        }
        ui.draw.text_in(rect(labels.x, y, labels.w, h), &q.track_label(tr_.id), N10, t.text_3, Align::Center);
        for c in &tr_.clips {
            let r = rect(x(c.start), y + 1.0, (x(c.end()) - x(c.start)).max(1.0), h - 2.0);
            let ink = crate::overview::head(c, tr_.kind == TrackKind::Audio);
            let ink = if c.enabled { ink } else { ink.alpha(0.35) };
            ui.draw.rrect(r, 2.0, ink);
            if let Some(l) = label_color(c.label) {
                ui.draw.rect(rect(r.x, r.y, r.w, 2.0), l.head)
            }
            if r.w > 30.0 && h > 13.0 {
                // (letters for pictures on a clip that is on; one that is off is as pale as what lies under it, in both themes)
                let letters = if c.enabled { t.picture().text_1 } else { t.text_1 };
                ui.draw.text_elided(r.inset2(4.0, 0.0), crate::objects::clip_name(c), N10, letters, Align::Left, Elide::End);
            }
            if r.contains(ui.input.mouse) {
                under = Some((crate::objects::clip_name(c).to_string(), c.start, c.end()))
            }
        }
    }
    // the playhead of the source viewer
    let on = s.source.line.as_ref().is_some_and(|l| l.0 == q.id);
    if on {
        let at = s.app.engine.source.position();
        ui.draw.rect(rect(x(at) - 0.5, body.y, 1.0, body.h), t.accent);
        if s.app.engine.source.is_playing() {
            ui.repaint()
        }
    }
    let id = ui.make_id("lanes");
    let o = ui.interact(body, id, Sense::BUTTON.with(Sense::DRAG));
    if o.hovered {
        ui.set_hint(under.as_ref().map_or(tr("stack.hint").text, |u| u.0.as_str()));
    }
    if o.pressed || o.dragging {
        s.show_timeline(q.id);
        picked(s, q.id);
        let part = ((ui.input.mouse.x - body.x) / body.w.max(1.0)).clamp(0.0, 1.0) as f64;
        let at = q.rate.snap_down(Time((len.0 as f64 * part) as i64));
        s.app.engine.source.seek(at, o.dragging);
        ui.repaint();
    }
    if o.double_clicked
        && let Some((_, a, b)) = under
    {
        crate::verbs::time::set_marks(s, ui, Axis::Source, EditPhase::Once, Some(a), Some(b));
    }
    let frames = q.rate.to_frame(s.app.engine.source.position());
    // (in words: its name and where it is looked at)
    let at = q.rate.timecode(if on { frames } else { 0 } + q.rate.to_frame(q.start_tc), q.drop_frame);
    ui.node(id, "lanes", body, Role::Canvas, tr("stack.title").text, |n| {
        n.addr = format!("timeline:{}", q.id);
        n.value(format!("{} {at}", q.name));
    });
}
