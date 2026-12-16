//! The crop of a photo by hand (docs/design/photo-page.md, 4.1): while it is the subject the whole photo is seen, what is cut off is dark, and the crop has the handles
//! that everything in the picture has. A corner keeps the shape, a side changes it; a pull beside the crop turns the photo.
use crate::session::{Page, Session};
use crate::viewer::controls::{What, subject};
use crate::viewer::picture::Pic;
use pn_commands::tools::photo_room;
use pn_model::{Clip, Sequence};
use pn_ui::i18n::{Entry, tr};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("crop.tool", "Crop by hand", "手动裁切"),
    ("crop.hint", "Corner: same shape · beside: turn", "角：比例不变 · 外侧：旋转"),
    ("crop.turn_left", "Turn left", "向左旋转"),
    ("crop.turn_right", "Turn right", "向右旋转"),
    ("crop.mirror", "Mirror", "水平翻转"),
    ("crop.flip", "Flip", "垂直翻转"),
];
/// The address whose owner has the handles.
pub fn addr(c: &Clip) -> String {
    format!("clip:{}.crop", c.id)
}
/// The photo whose crop is the subject.
pub fn editing(s: &Session) -> Option<pn_base::Id> {
    if s.page != Page::Photo || s.f.playing || s.toggles.compare || !s.seq().is_some_and(|q| q.album) {
        return None;
    }
    match subject(s) {
        What::Crop(c) => s.clip_under_playhead().filter(|x| x.id == c).map(|x| x.id),
        _ => None,
    }
}
/// The title of the section, with the tool beside it: the handles in the photo, as a press on the title has them. A second press of either: they go.
pub fn head(ui: &mut Ui, s: &mut Session, c: &Clip) -> bool {
    enter(ui, s);
    let (own, on) = (addr(c), editing(s).is_some());
    let note = if c.group != 0 { crate::photo_parts::these(s) } else { String::new() };
    let o = Section::new(crate::desk::cap("photo.crop")).persist("photo.crop").addr(&own).note(&note).tool("crop", crate::desk::cap("crop.tool"), on).show(ui);
    // (`R` of the crop that is the subject comes to its title first: it ends the crop by hand too, and takes nothing away)
    if on && (o.tool || o.resp.pressed || o.reset) {
        end(ui, s)
    } else if o.tool || o.resp.pressed {
        open(ui, s, c)
    }
    o.open
}
/// The crop by hand of a photo begins: its handles in the photo (not in one of several), on the tab Frame. Compare has no handles: it ends.
pub fn open(ui: &mut Ui, s: &mut Session, c: &Clip) {
    // (a look was chosen: now the photo is, as that is what is cropped)
    if !s.sel.contains(&crate::objects::Obj::Clip(c.id)) {
        s.click(crate::objects::Obj::Clip(c.id), None)
    }
    crate::photo_survey::one(s);
    s.toggles.compare = false;
    crate::photo_desk::show_tab(ui, "photo.frame");
    ui.choose_subject(&addr(c))
}
/// It begins, or it ends: `R` of a photo (GT-3).
pub fn toggle(ui: &mut Ui, s: &mut Session, c: &Clip) {
    if cropping(s) == Some(c.id) {
        end(ui, s)
    } else {
        open(ui, s, c);
        // what the handles do is the answer of the key (the subject changes in the next pass: nothing would be said otherwise)
        ui.say(tr("crop.hint").text)
    }
}
/// It ends, and the crop stays: what was asked to make it the subject in this pass is not done either.
pub fn end(ui: &mut Ui, s: &mut Session) {
    let Some(c) = cropping(s) else { return };
    let own = format!("clip:{c}.crop");
    let other: Vec<Subject> = ui.drain::<Subject>().into_iter().filter(|m| m.0 != own).collect();
    other.into_iter().for_each(|m| ui.post(m));
    s.sub.clear();
    ui.relayout()
}
/// The photo whose crop is the subject on the Photo page, whatever the viewer shows meanwhile.
pub fn cropping(s: &Session) -> Option<pn_base::Id> {
    if s.page != Page::Photo || !s.seq().is_some_and(|q| q.album) {
        return None;
    }
    match subject(s) {
        What::Crop(c) => Some(c),
        _ => None,
    }
}
/// Enter keeps the crop and ends the crop by hand: before the verbs, which would edit the value of the crop and find nothing to do.
fn enter(ui: &mut Ui, s: &mut Session) {
    if cropping(s).is_some() && ui.command("object.edit") {
        end(ui, s)
    }
}
/// While a photo is cropped by hand, Enter and `R` end it (they mean nothing else for the crop then).
pub fn update(s: &Session, ui: &mut Ui) {
    if cropping(s).is_some() {
        ui.cmds.enable("object.edit", Ok(()));
        ui.cmds.enable("object.reset", Ok(()))
    }
}
/// The same photo with what was cut off.
pub fn whole(c: &Clip) -> Clip {
    let mut c = c.clone();
    c.video.reset("crop");
    c
}
#[derive(Default)]
struct State {
    /// The crop and the angle when the pull began, and where the pointer was.
    from: Option<([f64; 4], f64, Vec2)>,
    /// A pull beside the crop turns the photo.
    turning: bool,
}
/// The least that is left of a photo, of its width and height.
const LEAST: f64 = 0.02;
/// `by`: how much that is, for the other photos that are chosen.
fn change(ui: &mut Ui, s: &mut Session, c: &Clip, phase: EditPhase, name: &str, values: Value, by: Value) {
    let ids = crate::photo_desk::ids(s, c);
    let of = |ids: &[String], v: Value| json!({"op": "edit", "ids": ids, "alone": true, "values": v});
    let (tool, a) = match &ids[1..] {
        [] => ("photo", of(&ids, values)),
        others => ("batch", json!({"ops": [{"tool": "photo", "args": of(&ids[..1], values)}, {"tool": "photo", "args": of(others, by)}]})),
    };
    if let Err(e) = s.drag(phase, &crate::photo_desk::step(s, c, true, name), tool, a) {
        ui.set_hint(&e)
    }
}
/// How much of a crop was changed.
fn more(from: [f64; 4], to: &Value) -> Value {
    json!({"crop": {"add": (0..4).map(|k| to["crop"][k].as_f64().unwrap_or(from[k]) - from[k]).collect::<Vec<_>>()}})
}
/// What is cut off is dark, the crop has its handles. True: the picture has nothing else to press while it is cropped.
pub fn handles(ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, pic: &Pic, id: pn_base::Id) -> bool {
    enter(ui, s);
    if cropping(s).is_none() {
        return false;
    }
    let Some(c) = q.clip(id).cloned() else { return false };
    let Some(m) = s.f.p.media.get(&c.media).cloned() else { return false };
    let room = photo_room(q, &c, &m);
    let crop = room.crop();
    let [fx, fy, fw, fh] = pn_commands::tools::photo_part(q, &whole(&c), &m);
    let (fw, fh) = (fw * g.map.size.x, fh * g.map.size.y);
    let (fx, fy) = (fx * g.map.size.x, fy * g.map.size.y);
    let place = |r: [f64; 4]| BoxGeom {
        center: vec2(fx + (r[0] + r[2] * 0.5) as f32 * fw, fy + (r[1] + r[3] * 0.5) as f32 * fh),
        size: vec2(r[2] as f32 * fw, r[3] as f32 * fh),
        rotation: 0.0,
        anchor: vec2(fx + (r[0] + r[2] * 0.5) as f32 * fw, fy + (r[1] + r[3] * 0.5) as f32 * fh),
        ..Default::default()
    };
    let now = place(crop);
    // ---------------------------------------------------------------- what is cut off, and thirds
    let at = |x: f32, y: f32| g.map.to_screen(vec2(x, y));
    let (a, b) = (at(now.center.x - now.size.x * 0.5, now.center.y - now.size.y * 0.5), at(now.center.x + now.size.x * 0.5, now.center.y + now.size.y * 0.5));
    let (pa, pb) = (at(fx, fy), at(fx + fw, fy + fh));
    let dark = ui.theme.bg_black.alpha(0.75);
    ui.draw.push_clip(pic.area);
    for r in [(pa.x, pa.y, pb.x, a.y), (pa.x, b.y, pb.x, pb.y), (pa.x, a.y, a.x, b.y), (b.x, a.y, pb.x, b.y)] {
        if r.2 > r.0 && r.3 > r.1 {
            ui.draw.rect(rect(r.0, r.1, r.2 - r.0, r.3 - r.1), dark)
        }
    }
    let (hair, t) = (ui.draw.hair(), ui.theme);
    for k in [1.0 / 3.0, 2.0 / 3.0] {
        let (x, y) = (ui.draw.snap(a.x + (b.x - a.x) * k), ui.draw.snap(a.y + (b.y - a.y) * k));
        ui.draw.rect(rect(x, a.y, hair, b.y - a.y), t.osc_guide);
        ui.draw.rect(rect(a.x, y, b.x - a.x, hair), t.osc_guide)
    }
    ui.draw.pop_clip();
    // ---------------------------------------------------------------- handles
    let key = Id::new("photo.crop");
    let name = tr("photo.crop").text;
    // (beside the crop: below the handles)
    let id = ui.make_id("photo.crop.turn");
    let turn = ui.interact(pic.side, id, Sense::DRAG | Sense::CLICK);
    let own = addr(&c);
    let look = OscLook { subject: true, snap: s.toggles.snap, numbers: false, ..OscLook::new(name, &own) };
    let o = g.boxed(ui, "crop", &now, &BoxOpts { anchor: false, line: true, land: true, across: true, ..BoxOpts::transform(look, vec2(0.0, 0.0)) });
    let round = |r: [f64; 4]| r.map(|v| (v * 1e6).round() / 1e6);
    let angle = |v: f64| ((v.clamp(-45.0, 45.0)) * 100.0).round() / 100.0;
    // a double-click on a handle puts back what it changes (G-31): the angle, or all that was cut off
    if let Some(p) = o.back {
        let (what, values) = if p == OscPart::Rotate {
            (tr("photo.straighten").text, json!({"straighten": 0.0, "crop": round(room.turned(crop, room.turn(), 0.0))}))
        } else {
            (name, json!({"crop": round(room.towards(crop, [0.0, 0.0, 1.0, 1.0]))}))
        };
        let by = match values["straighten"].as_f64() {
            Some(to) => json!({"straighten": {"add": to - room.turn()}}),
            None => more(crop, &values),
        };
        change(ui, s, &c, EditPhase::Once, what, values, by);
        return o.busy;
    }
    if let Some(e) = &o.edit {
        if e.phase.starts() || ui.state::<State>(key).from.is_none() {
            ui.state::<State>(key).from = Some((crop, room.turn(), ui.input.mouse))
        }
        let Some((from, was, _)) = ui.state::<State>(key).from else { return o.busy };
        let (start, v) = (place(from), &e.value);
        let values = match e.part {
            OscPart::Rotate => {
                let to = angle(was + v.rotation as f64);
                json!({"straighten": to, "crop": round(room.turned(from, was, to))})
            }
            OscPart::Body => {
                let d = v.center - start.center;
                json!({"crop": round(room.towards(from, [from[0] + (d.x / fw) as f64, from[1] + (d.y / fh) as f64, from[2], from[3]]))})
            }
            p => {
                // the side that is pulled, or both of a corner: what lies across from it stays, and a corner keeps the shape
                let (mut w, mut h) = (from[2] * (v.size.x / start.size.x) as f64, from[3] * (v.size.y / start.size.y) as f64);
                let [top, right, bottom, left] = match p {
                    OscPart::Edge(i) => [0, 1, 2, 3].map(|k| k == i),
                    OscPart::Corner(i) => {
                        let k = (w / from[2]).max(LEAST / from[2].min(from[3]));
                        (w, h) = (from[2] * k, from[3] * k);
                        [i < 2, i == 1 || i == 2, i > 1, i == 0 || i == 3]
                    }
                    _ => [false; 4],
                };
                (w, h) = (w.max(LEAST), h.max(LEAST));
                let [mut x0, mut y0, mut x1, mut y1] = [from[0], from[1], from[0] + from[2], from[1] + from[3]];
                if left { x0 = x1 - w }
                if right { x1 = x0 + w }
                if top { y0 = y1 - h }
                if bottom { y1 = y0 + h }
                json!({"crop": round(room.towards(from, [x0, y0, x1 - x0, y1 - y0]))})
            }
        };
        let what = if e.part == OscPart::Rotate { tr("photo.straighten").text } else { name };
        let by = match values["straighten"].as_f64() {
            Some(to) => json!({"straighten": {"add": to - was}}),
            None => more(from, &values),
        };
        change(ui, s, &c, e.phase, what, values, by);
        if e.phase.finishes() || e.phase == EditPhase::Cancel {
            ui.state::<State>(key).from = None
        }
    } else if turn.held || turn.released || ui.state::<State>(key).turning {
        // how far the pointer has gone round the middle of the photo
        let mid = at(fx + fw * 0.5, fy + fh * 0.5);
        if turn.pressed {
            ui.state::<State>(key).from = Some((crop, room.turn(), ui.input.mouse))
        }
        let turning = ui.state::<State>(key).turning;
        let phase = match turning {
            false if turn.dragging => Some(EditPhase::Begin),
            false => None,
            true if ui.input.take(Mods::NONE, Key::Escape) => {
                ui.release();
                Some(EditPhase::Cancel)
            }
            true if turn.dragging && turn.held => Some(EditPhase::Change),
            true => Some(EditPhase::End),
        };
        if let Some((phase, (from, was, p))) = phase.zip(ui.state::<State>(key).from) {
            let (u, v) = (p - mid, ui.input.mouse - mid);
            let d = (u.x * v.y - u.y * v.x).atan2(u.x * v.x + u.y * v.y).to_degrees() as f64;
            let to = angle(was + if ui.input.mods.shift() { d * 0.2 } else { d });
            // (nothing is said twice: where the pointer rests nothing is computed)
            if phase != EditPhase::Change || (to - room.turn()).abs() > 1e-6 {
                change(ui, s, &c, phase, tr("photo.straighten").text, json!({"straighten": to, "crop": round(room.turned(from, was, to))}), json!({"straighten": {"add": to - was}}));
            }
            ui.state::<State>(key).turning = !phase.finishes()
        }
        if !turn.held {
            *ui.state::<State>(key) = State::default()
        }
    }
    if turn.hovered && !o.busy {
        ui.cursor(Cursor::Icon("rotate", 12.0, 12.0))
    }
    if turn.hovered || o.busy {
        ui.set_hint(tr("crop.hint").text)
    }
    true
}
/// How the chosen photos lie in their frames, by a command.
pub fn set(s: &mut Session, ui: &mut Ui, values: Value, name: &str) {
    let Some(c) = s.target_clip() else { return };
    let a = json!({"op": "edit", "ids": crate::photo_desk::ids(s, &c), "alone": true, "values": values, "label": crate::photo_desk::step(s, &c, true, name)});
    s.run(ui, "photo", a);
}
/// Turned by a quarter, mirrored: one row below the shapes.
pub fn quarters(ui: &mut Ui, s: &mut Session, c: &Clip) {
    let mut r = ui.alloc_fill(dim::CTL_S + 4.0).inset2(dim::PAD, 2.0);
    let on = |k: &str| c.video.float(pn_model::schemas::clip_video(), k, c.key_origin) > 0.5;
    let turn = |k: i32| json!({"turn": {"add": k}});
    let all = [
        ("crop.turn_left", "rotate_left", turn(-90), false),
        ("crop.turn_right", "rotate", turn(90), false),
        ("crop.mirror", "flip_h", json!({"flip_h": !on("flip_h")}), on("flip_h")),
        ("crop.flip", "flip_v", json!({"flip_v": !on("flip_v")}), on("flip_v")),
    ];
    let w = (r.w / all.len() as f32).floor();
    for (k, icon, v, lit) in all {
        let b = r.cut_l(w);
        let b = rect((b.cx() - 13.0).round(), b.y, 26.0, b.h);
        if IconButton::new(icon, tr(k)).small().on(lit).at(b).show(ui).clicked {
            let a = json!({"op": "edit", "ids": crate::photo_desk::ids(s, c), "alone": true, "values": v, "label": crate::photo_desk::step(s, c, true, tr(k).text)});
            s.run(ui, "photo", a);
        }
    }
}
