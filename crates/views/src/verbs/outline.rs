//! Outlines in which an effect works, from the menu of the effect: made, put on a face, made to follow the picture, turned round, taken away. Their handles are
//! in the viewer while the effect is selected.
use super::{acts, grade};
use crate::objects::{Obj, find_fx};
use crate::session::Session;
use pn_base::Id;
use pn_model::Effect;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{CmdPhase, Ui, tr};
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("outline.none", "Select an effect of the picture", "请选择一个画面特效"),
    ("outline.sound", "Outlines limit effects of the picture", "轮廓只能限制画面特效"),
    ("outline.nothing", "The effect works in the whole picture: it has no outline", "该特效作用于整个画面：没有轮廓"),
    ("outline.has", "The effect has an outline already", "该特效已有轮廓"),
    ("outline.clip", "A face is found in the pictures of one clip: put the effect on the clip", "人脸只能在单个片段的画面中查找：请把特效放到片段上"),
    ("outline.many", "One effect at a time", "每次只能处理一个特效"),
    ("outline.in", "In an outline", "仅在轮廓内"),
];
const IDS: [&str; 6] = ["outline.ellipse", "outline.rectangle", "outline.face", "outline.follow", "outline.invert", "outline.remove"];

/// The effects that are meant, with the clip they are of (0: of a track, the timeline or a group).
fn meant(s: &Session) -> Vec<(Id, Effect)> {
    let Some(q) = s.seq() else { return vec![] };
    let of = |f: Id| q.video.iter().flat_map(|t| &t.clips).find(|c| c.fx.iter().any(|e| e.id == f)).map_or(0, |c| c.id);
    s.subjects().iter().filter_map(|o| if let Obj::Fx(_, f) = o { find_fx(q, *f).map(|e| (of(*f), e.clone())) } else { None }).collect()
}
fn video(e: &Effect) -> bool {
    pn_model::schemas::video_fx(&e.kind).is_some() || e.kind == "comp"
}
/// Why a command has nothing to do.
fn no(id: &str, v: &[(Id, Effect)]) -> Option<&'static str> {
    let some = v.iter().any(|x| !x.1.masks.is_empty());
    let key = match id {
        _ if v.is_empty() => "outline.none",
        _ if !v.iter().all(|x| video(&x.1)) => "outline.sound",
        "outline.ellipse" | "outline.rectangle" => return None,
        "outline.face" if v.len() > 1 => "outline.many",
        "outline.face" if v[0].0 == 0 => "outline.clip",
        "outline.face" if some => "outline.has",
        "outline.face" => return None,
        _ if !some => "outline.nothing",
        "outline.follow" if v.len() > 1 => "outline.many",
        _ => return None,
    };
    Some(tr(key).text)
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let v = meant(s);
    let lock = v.iter().find_map(|x| s.seq().and_then(|q| q.video.iter().find(|t| t.locked && t.clips.iter().any(|c| c.id == x.0)))).is_some();
    for id in IDS {
        let why = no(id, &v).or(lock.then(|| tr("viewer.locked").text));
        ui.cmds.enable(id, why.map_or(Ok(()), Err));
    }
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !IDS.contains(&id) {
        return false;
    }
    if !acts(phase) {
        return true;
    }
    let v = meant(s);
    if no(id, &v).is_some() {
        return true;
    }
    let name = ui.cmds.label(id).to_string();
    let here = s.seq().and_then(|q| q.clip(v[0].0)).is_some_and(|c| c.contains(s.f.t));
    let at = |mut a: serde_json::Value| {
        if here {
            a["at"] = json!("playhead")
        }
        a
    };
    let one = format!("fx:{}", v[0].1.id);
    match id {
        "outline.face" => return background(s, ui, &name, "user", "mask", at(json!({"op": "add", "target": one, "shape": "face"}))),
        "outline.follow" => return background(s, ui, &name, "loop", "motion_track", at(json!({"op": "node", "target": one}))),
        _ => {}
    }
    let mut ops = vec![];
    for (_, e) in &v {
        let target = format!("fx:{}", e.id);
        match id {
            "outline.ellipse" | "outline.rectangle" => ops.push(json!({"tool": "mask", "args": {"op": "add", "target": target, "shape": &id["outline.".len()..]}})),
            "outline.invert" => ops.extend(e.masks.iter().map(|m| json!({"tool": "mask", "args": {"op": "set", "target": target, "shape": m.id.to_string(), "invert": !m.invert}}))),
            _ => ops.extend(e.masks.iter().map(|m| json!({"tool": "mask", "args": {"op": "delete", "target": target, "shape": m.id.to_string()}}))),
        }
    }
    s.run(ui, "batch", json!({"label": name, "ops": ops}));
    true
}
/// What looks at the pictures of a clip takes a while.
fn background(s: &mut Session, ui: &mut Ui, name: &str, icon: &'static str, tool: &'static str, mut args: serde_json::Value) -> bool {
    args["label"] = json!(name);
    grade::background(s, ui, name, icon, tool, args, |_| None);
    true
}
