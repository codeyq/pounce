//! Drops on the picture (C-33): seven plates for things that become clips, overwrite anywhere else; looks and effects go to the target.
use crate::objects::*;
use crate::session::Session;
use pn_base::Id;
use pn_base::*;
use pn_ui::core::Id as Wid;
use pn_ui::prelude::*;
use serde_json::{Value, json};

/// Command that names a way of placing, and the mode of `place`.
const WAYS: [(&str, &str); 7] = [
    ("place.insert", "insert"),
    ("place.overwrite", "overwrite"),
    ("place.replace", "replace"),
    ("place.fit", "fit_to_fill"),
    ("place.onTop", "on_top"),
    ("place.append", "append"),
    ("place.rippleOverwrite", "ripple_overwrite"),
];
const PLATE: Vec2 = Vec2 { x: 132.0, y: 32.0 };

/// Something that becomes a clip, as a source of `place`.
fn source(s: &Session, o: &Obj) -> Option<Value> {
    Some(match o {
        Obj::Media(i) => {
            let m = s.f.p.media.get(i)?;
            // with its marks, those of its sound too
            json!({"media": format!("media:{}", m.id)})
        }
        Obj::Timeline(i) if s.seq().is_some_and(|q| q.id != *i) => json!({"kind": "compound", "timeline": format!("timeline:{i}")}),
        Obj::Preset(p) => match p.split_once(':')? {
            ("title", x) => json!({"kind": "title", "preset": x, "name": crate::browser::apply::preset_title(p)}),
            ("generator", "adjustment") => json!({"kind": "adjustment", "name": crate::browser::apply::preset_title(p)}),
            ("generator", x) => json!({"kind": "generator", "generator": x, "name": crate::browser::apply::preset_title(p)}),
            _ => return None,
        },
        _ => return None,
    })
}
fn sources(s: &Session, d: &ObjDrag) -> Vec<Value> {
    d.0.iter().filter_map(|o| source(s, o)).collect()
}
/// What is dragged, in words for the step.
fn title(s: &Session, d: &ObjDrag) -> String {
    match &d.0[..] {
        [o] => crate::favourites::name(s, o),
        v => format!("{} {}", v.len(), v.first().map_or("", |o| o.kind().name())),
    }
}
/// What a look, still or effect does to the target.
fn onto_target(s: &Session, d: &ObjDrag) -> Option<(&'static str, Value)> {
    let o = d.0.first()?;
    let clips: Vec<Id> = s.target_clips().iter().map(|c| c.id).collect();
    if let Obj::Preset(p) = o {
        if let Some(k) = p.strip_prefix("fx:") {
            picture_fx(&crate::browser::apply::effect_id(p)?).then_some(())?;
            let v: Vec<String> = clips.iter().filter(|c| s.is_video(**c)).map(|c| format!("clip:{c}")).collect();
            return (!v.is_empty()).then(|| ("fx", json!({"op": "add", "clips": v, "type": k})));
        }
    }
    crate::favourites::apply(s, o, &clips).ok()
}
/// Something that becomes a clip is being dragged: the viewer shows the program for it.
pub fn placing(ui: &Ui, s: &Session) -> bool {
    ui.dragged::<ObjDrag>().is_some_and(|d| !sources(s, &d).is_empty())
}
/// There is no timeline yet: what is dropped makes one.
pub fn first(ui: &mut Ui, s: &mut Session, area: Rect) {
    let Some(d) = ui.dragged::<ObjDrag>() else { return };
    let v = sources(s, &d);
    if v.is_empty() {
        return;
    }
    let Some(x) = ui.drop_target::<ObjDrag>(area, |_| true) else { return };
    let name = ui.cmds.label(WAYS[5].0);
    if x.dropped {
        let what = title(s, &d);
        put(ui, s, &format!("{name} · {what}"), json!({"sources": v, "mode": WAYS[5].1}));
    } else if x.over {
        outline(ui, area.inset(8.0));
        ui.drag_plate(&name, false);
    }
}
/// Place, and select what was placed: it is the object now (G-18), and the viewer stays on it.
fn put(ui: &mut Ui, s: &mut Session, name: &str, mut a: Value) {
    a["label"] = json!(name);
    let Some(o) = s.run(ui, "place", a) else { return };
    let made = |v: &Value| v["video"].as_array().into_iter().flatten().filter_map(|x| x.as_str().and_then(owner_of)).collect::<Vec<Obj>>();
    let mut v = made(&o.json);
    v.extend(o.json["placed"].as_array().into_iter().flatten().flat_map(made));
    if let Some(Obj::Clip(c)) = v.first() {
        s.click(Obj::Clip(*c), None);
    }
}
/// While something is dragged over the program picture. `area` = the side, `picture` = the visible part of the picture.
pub fn program(ui: &mut Ui, s: &mut Session, area: Rect, picture: Rect) {
    let Some(d) = ui.dragged::<ObjDrag>() else { return };
    if crate::photo_join::out(ui, s, area) {
        return;
    }
    let v = sources(s, &d);
    if !v.is_empty() {
        let what = title(s, &d);
        place(ui, s, area, picture, v, &what);
        return;
    }
    let Some((tool, args)) = onto_target(s, &d) else { return };
    let name = d.0.first().map(|o| crate::favourites::name(s, o)).unwrap_or_default();
    let Some(x) = ui.drop_target::<ObjDrag>(picture, |_| true) else { return };
    if x.dropped {
        let mut a = args;
        a["label"] = json!(d.0.first().map_or(name.clone(), |o| format!("{} · {name}", crate::verbs::object::put(o))));
        s.run(ui, tool, a);
    } else if x.over {
        let key = format!("drop.{name}");
        s.hover_preview(ui, &name, &key, tool, args);
        outline(ui, picture);
        let on = s.target_clips().first().map(|c| crate::objects::clip_name(c).to_string()).unwrap_or_default();
        ui.drag_plate(&format!("{name} → {on}"), false);
    }
}
fn outline(ui: &mut Ui, r: Rect) {
    let t = ui.theme;
    ui.draw.stroke(r, 0.0, 1.0, t.accent);
}
fn place(ui: &mut Ui, s: &mut Session, area: Rect, picture: Rect, v: Vec<Value>, what: &str) {
    let t = ui.theme;
    let h = WAYS.len() as f32 * (PLATE.y + 4.0) - 4.0;
    let x = (picture.r() - 8.0 - PLATE.x).max(area.x + 4.0);
    let y = ui.draw.snap((picture.cy() - h * 0.5).clamp(area.y + 4.0, (area.b() - h - 4.0).max(area.y + 4.0)));
    // the plates first, then the picture as the place that overwrites
    let mut chosen = None;
    let mut on_picture = false;
    for (i, (cmd, mode)) in WAYS.iter().enumerate() {
        let r = rect(x, y + i as f32 * (PLATE.y + 4.0), PLATE.x, PLATE.y);
        let name = ui.cmds.label(cmd);
        let over = match ui.drop_target::<ObjDrag>(r, |_| true) {
            Some(d) if d.dropped => {
                chosen = Some((*cmd, *mode, true));
                true
            }
            Some(d) if d.over => {
                chosen = Some((*cmd, *mode, false));
                true
            }
            _ => false,
        };
        if over {
            ui.draw.rrect(r, R3, t.accent_24);
            ui.draw.stroke(r, R3, 1.0, t.accent);
        } else {
            ui.draw.rrect(r, R3, t.plate_drag);
        }
        let icon = ui.cmds.get(cmd).map_or("", |d| d.icon);
        ui.draw.icon(rect(r.x + 8.0, r.y, 16.0, r.h), icon, 16.0, t.text_1);
        ui.draw.text_in(rect(r.x + 30.0, r.y, r.w - 36.0, r.h), &name, T11, t.text_1, Align::Left);
        ui.node(Wid::NONE, *cmd, r, Role::Button, &name, |n| {
            n.command = (*cmd).into();
        });
    }
    if chosen.is_none() {
        on_picture = true;
        match ui.drop_target::<ObjDrag>(picture, |_| true) {
            Some(d) if d.dropped => chosen = Some((WAYS[1].0, WAYS[1].1, true)),
            Some(d) if d.over => {
                chosen = Some((WAYS[1].0, WAYS[1].1, false));
                outline(ui, picture);
            }
            _ => {}
        }
    }
    let Some((cmd, mode, dropped)) = chosen else { return };
    let name = ui.cmds.label(cmd);
    let a = match crate::verbs::cut::aim(s, mode, v.clone()) {
        Ok(a) => a,
        Err(e) => {
            ui.drag_plate(e, true);
            return;
        }
    };
    if dropped {
        let mut a = a;
        a["label"] = json!(format!("{name} · {what}"));
        if !crate::verbs::points::asks(s, ui, cmd, &a) {
            put(ui, s, &format!("{name} · {what}"), a);
        }
    } else {
        // what is seen before the choice: the source from its in point
        let mut a = a;
        if a["range"].is_object() {
            a["four_point"] = json!("ignore_source_out");
        }
        let key = format!("{cmd}.{}", v.len());
        s.hover_preview(ui, &name, &key, "place", a);
        if on_picture {
            ui.drag_plate(&name, false);
        }
    }
}
