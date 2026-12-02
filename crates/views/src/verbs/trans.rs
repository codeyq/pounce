//! Transitions by key and menu: toggling cut, dissolve and smooth cut, the place on the cut, media that is missing, the default, all at once.
use super::acts;
use super::cut::{all, cuts_between, linked_points, named, points, selected};
use crate::browser::apply::preferred_on;
use crate::inspector::transition::edits;
use crate::objects::*;
use crate::session::Session;
use pn_base::Id;
use pn_model::Transition;
use pn_model::edit::{Room, frames_before};
use pn_ui::i18n::Entry;
use pn_ui::prelude::{CmdPhase, Toast, ToastKind, Ui, tr, trf};
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("trans.none", "No transition here", "此处没有转场"),
    ("trans.enough", "No media is missing", "素材充足"),
    ("trans.not_saved", "Save the project first: the picture of the wipe lies beside it", "请先存储项目：划像的画面放在项目旁边"),
    ("trans.no_cut_in", "It does not lie between two clips", "转场不在两个片段之间"),
    ("trans.now_cut", "Cut", "剪切"),
    ("trans.is_default", "Default transition: {name}", "默认转场:{name}"),
    ("trans.short_many", "{n} of {m} transitions have too little media", "{m} 个转场中有 {n} 个素材余量不足"),
];
const IDS: [&str; 10] = [
    "transition.toggle", "transition.short", "transition.fit", "transition.trim", "transition.alignStart", "transition.alignCenter", "transition.alignEnd", "transition.replaceAll", "transition.makeDefault",
    "transition.wipe",
];
/// Transitions that are meant: the selected ones, else those on the selected edits, else the one on the nearest edit.
fn meant(s: &Session) -> Vec<(Id, Edge)> {
    let Some(q) = s.seq() else { return vec![] };
    let own: Vec<(Id, Edge)> = s.sel.iter().filter_map(|o| if let Obj::Transition(c, e) = o { Some((*c, *e)) } else { None }).collect();
    let v = if own.is_empty() { points(s).iter().filter_map(|p| p.home()).collect() } else { own };
    v.into_iter().filter(|(c, e)| at(q.clip(*c), *e).is_some()).collect()
}
fn at(c: Option<&pn_model::ClipRef>, e: Edge) -> Option<&Transition> {
    let c = c?;
    if e == Edge::Head { c.head.as_ref() } else { c.tail.as_ref() }
}
fn joined(s: &Session, v: &[(Id, Edge)]) -> bool {
    let Some(q) = s.seq() else { return false };
    v.iter().any(|(c, e)| *e == Edge::Head && q.find(*c).is_some_and(|(k, i, _)| k.adjacent_prev(i).is_some()))
}
fn lacks(s: &Session, v: &[(Id, Edge)]) -> bool {
    let Some(q) = s.seq() else { return false };
    v.iter().any(|(c, e)| {
        let Some(t) = at(q.clip(*c), *e) else { return false };
        let n = q.rate.to_frame_round(t.dur);
        Room::at(&s.f.p, q, *c, *e == Edge::Head).is_ok_and(|r| r.lacks(n, frames_before(n, t.align as f64)) != (0, 0))
    })
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let tl = if s.seq().is_some() { Ok(()) } else { Err(tr("reason.no_timeline").text) };
    let edit = tl.and(if points(s).is_empty() { Err(tr("cut.no_edit").text) } else { Ok(()) });
    ui.cmds.enable("transition.toggle", edit);
    ui.cmds.enable("transition.short", tl);
    let v = meant(s);
    let some = tl.and(if v.is_empty() { Err(tr("trans.none").text) } else { Ok(()) });
    for id in ["transition.replaceAll", "transition.makeDefault"] {
        ui.cmds.enable(id, some);
    }
    let on_cut = some.and(if joined(s, &v) { Ok(()) } else { Err(tr("trans.no_cut_in").text) });
    for id in ["transition.alignStart", "transition.alignCenter", "transition.alignEnd"] {
        ui.cmds.enable(id, on_cut);
    }
    // what passes is found in the recording before the cut
    let before = v.first().and_then(|(c, _)| s.seq()?.find(*c).and_then(|(k, i, _)| k.adjacent_prev(i).cloned()));
    let film = before.is_some_and(|c| c.kind == pn_model::ClipKind::Media && s.is_video(c.id));
    let wipe = on_cut.and(if film { Ok(()) } else { Err(tr("vision.no_footage").text) }).and(if s.f.p.path.is_empty() { Err(tr("trans.not_saved").text) } else { Ok(()) });
    ui.cmds.enable("transition.wipe", wipe);
    let short = on_cut.and(if lacks(s, &v) { Ok(()) } else { Err(tr("trans.enough").text) });
    for id in ["transition.fit", "transition.trim"] {
        ui.cmds.enable(id, short);
    }
}
/// What a transition is, as arguments that make it again.
fn again(t: &Transition) -> Value {
    let mut a = json!({"type": t.kind, "dur": t.dur.secs().to_string(), "align": t.align});
    if let Some(sc) = pn_model::schemas::transition(&t.kind) {
        let v = t.params.to_view(sc, None);
        if v.as_object().is_some_and(|o| !o.is_empty()) {
            a["values"] = v;
        }
    }
    a
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !acts(phase) || !IDS.contains(&id) {
        return false;
    }
    let Some(q) = s.seq().cloned() else { return true };
    let what = |v: &[(Id, Edge)]| match v {
        [(c, _)] => q.clip(*c).map_or(String::new(), |c| c.name.clone()),
        _ => trf("cut.n_cuts", &[("n", &v.len().to_string())]),
    };
    match id {
        "transition.toggle" => {
            let several = s.sel.len() > 1 && selected(s);
            let own = if several { cuts_between(s) } else { points(s) };
            let linked = crate::timeline::linked(ui, s);
            let v: Vec<(Id, Edge)> = linked_points(s, &own, linked).iter().filter_map(|p| p.home()).collect();
            let Some(first) = own.first().and_then(|p| p.home()) else {
                ui.set_hint(tr("cut.no_edit").text);
                return true;
            };
            let l = named(ui, id, &what(&own.iter().filter_map(|p| p.home()).collect::<Vec<_>>()));
            // where it goes is decided here, once, and said to every call: pictures and sound have preferences of their own
            let lead = v.iter().copied().find(|(c, _)| s.is_video(*c)).unwrap_or(first);
            let next = match at(q.clip(lead.0), lead.1).filter(|t| !t.off) {
                None => "dissolve",
                Some(t) if t.kind == "morph_cut" || !s.is_video(lead.0) => "cut",
                Some(_) => "smooth",
            };
            let calls: Vec<(&'static str, Value)> = [false, true]
                .into_iter()
                .filter_map(|audio| {
                    let e: Vec<(Id, Edge)> = v.iter().copied().filter(|(c, _)| s.is_video(*c) != audio).collect();
                    let mut a = preferred_on("toggle", edits(&e), audio);
                    a["to"] = json!(next);
                    (!e.is_empty()).then_some(("transition", a))
                })
                .collect();
            if all(s, ui, l, calls).is_some() {
                // the edit stays the subject, as what it now is
                if !several {
                    let now = if next == "cut" { Obj::Cut(first.0, first.1) } else { Obj::Transition(first.0, first.1) };
                    s.sel.replace(now);
                    s.held = true;
                }
                if next == "cut" {
                    ui.set_hint(tr("trans.now_cut").text);
                }
            }
        }
        "transition.short" => {
            let v = short(s);
            if v.is_empty() {
                ui.set_hint(tr("trans.enough").text);
                return true;
            }
            s.sel.set(v.into_iter().map(|(c, e)| Obj::Transition(c, e)));
            s.held = true;
        }
        "transition.fit" | "transition.trim" => {
            let calls: Vec<(&'static str, Value)> = meant(s)
                .into_iter()
                .filter_map(|(c, e)| {
                    let mut a = again(at(q.clip(c), e)?);
                    (a["op"], a["edits"], a["handles"]) = (json!("set"), edits(&[(c, e)]), json!(if id == "transition.fit" { "fit" } else { "trim" }));
                    Some(("transition", a))
                })
                .collect();
            let l = named(ui, id, &what(&meant(s)));
            if !calls.is_empty() {
                all(s, ui, l, calls);
            }
        }
        "transition.alignStart" | "transition.alignCenter" | "transition.alignEnd" => {
            let x = match id {
                "transition.alignStart" => 0.0,
                "transition.alignCenter" => 0.5,
                _ => 1.0,
            };
            let v = meant(s);
            let a: Vec<String> = v.iter().map(|(c, e)| format!("transition:{c}.{}", e.id())).collect();
            let l = named(ui, id, &what(&v));
            s.run(ui, "param_set", json!({"targets": a, "values": {"align": x}, "label": l}));
        }
        "transition.wipe" => {
            let v = meant(s);
            let Some((c, e)) = v.first().copied() else { return true };
            let l = named(ui, id, &what(&v[..1]));
            let a = json!({"op": "wipe", "target": format!("transition:{c}.{}", e.id()), "label": l});
            super::grade::background(s, ui, &l, "transition", "mask", a, |_| None);
        }
        "transition.replaceAll" => {
            let Some((c, e)) = meant(s).first().copied() else { return true };
            let Some(t) = at(q.clip(c), e) else { return true };
            let mut a = again(t);
            (a["op"], a["everywhere"]) = (json!("replace"), json!(true));
            // length and place of the others stay theirs
            if let Some(m) = a.as_object_mut() {
                m.remove("dur");
                m.remove("align");
            }
            let l = named(ui, id, &q.name);
            all(s, ui, l, vec![("transition", a)]);
        }
        _ => {
            let Some((c, e)) = meant(s).first().copied() else { return true };
            let Some(t) = at(q.clip(c), e) else { return true };
            let name = s.name(&Obj::Transition(c, e));
            let mut a = again(t);
            (a["op"], a["sound"]) = (json!("default"), json!(!s.is_video(c)));
            if s.run(ui, "transition", a).is_some() {
                s.toast(ui, Toast::new(ToastKind::Info, trf("trans.is_default", &[("name", &name)])));
            }
        }
    }
    true
}
/// Transitions with too little media: between the selected clips, else of the whole timeline.
fn short(s: &Session) -> Vec<(Id, Edge)> {
    let Some(q) = s.seq() else { return vec![] };
    let of = |c: &pn_model::ClipRef| [(c.head.is_some(), Edge::Head), (c.tail.is_some(), Edge::Tail)].into_iter().filter(|x| x.0).map(|x| (c.id, x.1)).collect::<Vec<_>>();
    let v: Vec<(Id, Edge)> = match s.sel.len() > 1 && selected(s) {
        true => cuts_between(s).iter().filter_map(|p| p.home()).filter(|(c, e)| at(q.clip(*c), *e).is_some()).collect(),
        false => q.tracks().filter(|k| !k.locked).flat_map(|k| &k.clips).flat_map(of).collect(),
    };
    v.into_iter().filter(|x| at(q.clip(x.0), x.1).is_some_and(|t| !t.off) && lacks(s, &[*x])).collect()
}
/// What a call that put transitions had to say, whichever way it was asked for (key, menu, Browser, drop): too little media comes with the way to
/// mend it, next to the picture that shows what stands in (G-58: nothing asks).
pub fn said(s: &mut Session, ui: &mut Ui, tool: &str, o: &Value) {
    let parts: Vec<&Value> = match tool {
        "transition" => vec![o],
        "batch" => o["results"].as_array().into_iter().flatten().filter(|r| r["transitions"].is_array()).collect(),
        _ => return,
    };
    let sum = |k: &str| parts.iter().filter_map(|r| r[k].as_u64()).sum::<u64>();
    let (n, m) = (sum("short"), sum("count"));
    let one = parts.iter().filter_map(|r| r["transitions"].as_array()).flatten().find(|x| x["missing_frames"].is_object());
    match (n, one) {
        (0, _) => {
            let w = parts.iter().filter_map(|r| r["warnings"].as_array()).flatten().find_map(|w| w.as_str()).map(str::to_string);
            if let Some(w) = w {
                s.toast(ui, Toast::new(ToastKind::Warn, w));
            }
        }
        // a picture and the sound linked to it are one edit to a person: it is selected, what mends it is one press away
        (_, Some(x)) if m as usize == parts.len() => {
            let l = &x["missing_frames"];
            let frames = l["before_cut"].as_i64().unwrap_or(0) + l["after_cut"].as_i64().unwrap_or(0);
            let what = tr(crate::inspector::transition::stands_in(l["shown_instead"].as_str().unwrap_or(""))).text;
            let fit = ui.cmds.label("transition.fit").to_string();
            s.toast(ui, Toast::new(ToastKind::Warn, trf("trans.lacks", &[("n", &frames.to_string()), ("what", what)])).action(fit, "transition.fit"));
        }
        _ => {
            let show = ui.cmds.label("transition.short").to_string();
            s.toast(ui, Toast::new(ToastKind::Warn, trf("trans.short_many", &[("n", &n.to_string()), ("m", &m.to_string())])).action(show, "transition.short"));
        }
    }
}
