//! Keyframes and parameters as subjects (GT-3): interpolation, and the object verbs when no drawn row takes them.
use super::acts;
use crate::objects::{Kind, Obj};
use crate::params::{ParamRequest, Params};
use crate::session::Session;
use pn_base::Time;
use pn_model::{Keyframe, schemas};
use pn_model::params::num;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::{CmdPhase, PARAM_KEYS_TYPE, ParamAct, ParamSource, Toast, ToastKind, Ui, tr};
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("keyverb.no_key", "No keyframe is selected", "没有选中关键帧"),
    ("keyverb.no_param", "Choose a parameter first", "先选择一个参数"),
    ("keyverb.not_animatable", "This parameter cannot be animated", "此参数不能设关键帧"),
    ("keyverb.no_axes", "It is one number, or follows a path: it has no axes", "它是单个数值，或沿路径运动，没有可分离的轴"),
    ("keyverb.straight", "{n} stretches went differently on their axes and are straight now", "{n} 段各轴走法不同，现为直线"),
    ("keyverb.nothing", "There is nothing on the clipboard that fits", "剪贴板上没有合适的内容"),
];
/// Interpolation commands, for menus.
pub const INTERP: [&str; 12] = [
    "keyframe.linear", "keyframe.hold", "keyframe.easeIn", "keyframe.easeOut", "keyframe.easeBoth", "keyframe.bezier", "keyframe.spline", "keyframe.path", "keyframe.back",
    "keyframe.bounce", "keyframe.elastic", "keyframe.spring",
];
/// What a parameter does outside of its keyframes: command, word of the model.
pub const AGAIN: [(&str, &str); 3] = [("keyframe.loop", "loop"), ("keyframe.pingPong", "ping_pong"), ("keyframe.relative", "relative")];

/// A selected keyframe: parameter address without component, component, local time, the key.
struct Sel {
    addr: String,
    target: String,
    param: String,
    comp: Option<usize>,
    t: Time,
    /// local time + off = timeline time
    off: Time,
    key: Keyframe,
    obj: Obj,
}
fn selected(s: &Session) -> Vec<Sel> {
    let mut v = vec![];
    for o in s.sub.iter() {
        let Obj::Key(a, t) = o else { continue };
        let (addr, comp) = match a.split_once('[') {
            Some((x, c)) => (x.to_string(), c.trim_end_matches(']').parse().ok()),
            None => (a.to_string(), None),
        };
        let Some((own, table, param)) = s.param_at(&addr) else { continue };
        let Some(key) = s.table_ref(&own, table).and_then(|r| r.set.keys_of(r.schema, &param).and_then(|k| k.iter().find(|k| k.t == *t).copied())) else { continue };
        let off = s.clip_of(&own).map_or(Time::ZERO, |c| c.start - c.key_origin);
        v.push(Sel { target: s.table_addr(&own, table), addr, param, comp, t: *t, off, key, obj: o.clone() });
    }
    v
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let kind = s.sub.lead.as_ref().or_else(|| s.sub.iter().last()).map(Obj::kind);
    let any = match kind {
        Some(Kind::Key | Kind::Param) => Ok(()),
        _ => Err(tr("keyverb.no_key").text),
    };
    for id in INTERP {
        ui.cmds.enable(id, any);
        if !ui.cmds.has_curve(id) {
            ui.cmds.set_curve(id, course(id).into());
        }
    }
    let again = parameters(s);
    ui.cmds.enable("keyframe.reverse", any);
    let sub = ui.subject().split(['[', '@']).next().unwrap_or("").to_string();
    ui.cmds.enable("param.expression", if crate::inspector::formulas::able(s, &sub) { Ok(()) } else { Err(tr("formula.none").text) });
    for (id, how) in AGAIN {
        ui.cmds.enable(id, any);
        ui.cmds.set_on(id, !again.is_empty() && again.iter().all(|p| repeats(s, p) == Some(how)));
    }
    let axes = vectors(s);
    ui.cmds.enable("keyframe.separate", if any.is_err() { any } else if axes.is_empty() { Err(tr("keyverb.no_axes").text) } else { Ok(()) });
    ui.cmds.set_on("keyframe.separate", !axes.is_empty() && axes.iter().all(|a| a.3));
    // one parameter alone, as long as it is wanted
    ui.cmds.enable("keyframe.only", if s.keys_only.is_some() { Ok(()) } else { any });
    ui.cmds.set_on("keyframe.only", s.keys_only.is_some());
    // the editor as a table: it is shown by it
    let panel = crate::layout::PanelId::Keyframes;
    ui.cmds.enable("keyframe.sheet", match crate::layout::reason(s.page, panel) { Some(why) => Err(why), None => Ok(()) });
    let table = s.keys_sheet && crate::layout::shown(ui, s.page, panel);
    ui.cmds.set_on("keyframe.sheet", table);
    // the rows stand in the timeline
    let here = if s.seq().is_none() { Err(tr("reason.no_timeline").text) } else if crate::layout::shown(ui, s.page, crate::layout::PanelId::Timeline) { Ok(()) } else { Err(tr("reason.no_timeline_here").text) };
    ui.cmds.enable("keyframe.rows", here);
    if here.is_err() {
        ui.cmds.set_on("keyframe.rows", false);
    }
    if any.is_ok() || kind == Some(Kind::Point) {
        // values, points and keyframes travel through the pasteboard, not through the clipboard of clips
        for id in ["object.paste", "object.pasteInsert", "object.pasteOnto"] {
            ui.cmds.enable(id, Ok(()));
        }
    }
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !acts(phase) {
        return false;
    }
    let lead = s.sub.lead.clone().or_else(|| s.sub.iter().last().cloned());
    let kind = lead.as_ref().map(Obj::kind);
    match id {
        "param.next" | "param.prev" => {
            let list = rows(ui);
            if list.is_empty() {
                return false;
            }
            let all = ui.subject().to_string();
            let from = all.split(['[', '@']).next().unwrap_or("");
            let (n, back) = (list.len(), id == "param.prev");
            let k = match (list.iter().position(|a| *a == all).or_else(|| list.iter().position(|a| *a == from)), back) {
                (Some(i), false) => (i + 1) % n,
                (Some(i), true) => (i + n - 1) % n,
                (None, false) => 0,
                (None, true) => n - 1,
            };
            ui.choose_subject(&list[k]);
        }
        "param.expression" => {
            let a = ui.subject().split(['[', '@']).next().unwrap_or("").to_string();
            if crate::inspector::formulas::able(s, &a) {
                crate::inspector::formulas::ask(s, ui, &a)
            } else {
                s.toast(ui, Toast::new(ToastKind::Info, tr("formula.none").text))
            }
        }
        "keyframe.set" => set(s, ui, lead),
        "keyframe.separate" => separate(s, ui),
        "keyframe.reverse" => reverse(s, ui),
        "keyframe.sheet" => {
            let panel = crate::layout::PanelId::Keyframes;
            s.keys_sheet = !(s.keys_sheet && crate::layout::shown(ui, s.page, panel));
            if s.keys_sheet {
                crate::layout::show(ui, s.page, panel)
            }
            ui.relayout();
        }
        "keyframe.only" => {
            s.keys_only = match &s.keys_only {
                Some(_) => None,
                None => param_of(lead).and_then(|a| Some(std::sync::Arc::from(a.split('[').next()?.rsplit('.').next()?))),
            };
            ui.relayout();
        }
        _ if INTERP.contains(&id) => interp(s, ui, id),
        _ if AGAIN.iter().any(|a| a.0 == id) => again(s, ui, id),
        _ if id.starts_with("object.") && kind == Some(Kind::Key) => return key_verb(s, ui, id),
        _ if id.starts_with("object.") && kind == Some(Kind::Param) => return param_verb(s, ui, id, lead),
        _ => return false,
    }
    ui.repaint();
    true
}
/// Parameters that Tab walks through: those of the target in the Inspector, or of the page where there is none.
fn rows(ui: &mut Ui) -> Vec<String> {
    let v = ui.state::<Vec<String>>(crate::inspector::rows_id()).clone();
    if v.is_empty() { ui.param_order() } else { v }
}
fn param_of(lead: Option<Obj>) -> Option<String> {
    match lead? {
        Obj::Param(a) | Obj::Key(a, _) => Some(a.split(['[', '@']).next().unwrap_or(&a).to_string()),
        _ => None,
    }
}
/// A key at the playhead for the parameter that is worked on.
fn set(s: &mut Session, ui: &mut Ui, lead: Option<Obj>) {
    let Some(a) = param_of(lead) else {
        ui.set_hint(tr("keyverb.no_param").text);
        return;
    };
    if let Some(c) = a.strip_suffix(".remap").or(a.strip_suffix(".pace")).and_then(|c| c.strip_prefix("clip:")).and_then(|i| i.parse().ok()).and_then(|i| s.seq()?.clip(i).cloned()) {
        return ramp_point(s, ui, &c);
    }
    match s.param(&a) {
        Some((mut p, i)) if p.desc(i).animatable => {
            let id = p.def(i).id;
            p.push(id, ParamAct::Key);
            p.apply(ui, s);
        }
        _ => ui.set_hint(tr("keyverb.not_animatable").text),
    }
}
/// Free curves and motion paths with smooth tangents at the keys; keys that have them already keep them.
fn smooth(s: &mut Session, ui: &mut Ui, id: &str, keys: &[Sel], path: bool) {
    let label = format!("{} · {}", ui.cmds.label(id), crate::params::title_of(&keys[0].addr, s.seq().map(|q| &**q)));
    let ops: Vec<Value> = keys
        .iter()
        .map(|k| json!({"tool": "keyframe", "args": {"op": "smooth", "target": k.target, "param": k.param, "at": (k.t + k.off).secs(), "path": path}}))
        .collect();
    s.run(ui, "batch", json!({"ops": ops, "label": label}));
}
/// How the value comes from one key to the next.
fn course(id: &str) -> Vec<f32> {
    use crate::keyframes::{EASE_BOTH, EASE_IN, EASE_OUT};
    let bezier = |e: [f32; 4]| crate::params::look::sampled(|x| pn_model::params::bezier_ease(e[0], e[1], e[2], e[3], x));
    match id {
        "keyframe.linear" => crate::params::look::sampled(|x| x),
        "keyframe.hold" => crate::params::look::sampled(|x| if x < 1.0 { 0.0 } else { 1.0 }),
        "keyframe.easeIn" => bezier(EASE_IN),
        "keyframe.easeOut" => bezier(EASE_OUT),
        "keyframe.easeBoth" => bezier(EASE_BOTH),
        "keyframe.back" | "keyframe.bounce" | "keyframe.elastic" | "keyframe.spring" => {
            let k = pn_model::curves::preset(&format!("{}_out", &id[9..])).map(|(interp, ease)| Keyframe { interp, ease, ..Keyframe::new(Time::ZERO, 0.0) });
            let keys = [k.unwrap_or(Keyframe::new(Time::ZERO, 0.0)), Keyframe::new(Time::SECOND, 1.0)];
            crate::params::look::sampled(|x| pn_model::eval_keys(&keys, Time::from_secs(x as f64), false)[0])
        }
        _ => bezier(pn_model::params::EASE_DEFAULT),
    }
}
/// What the interpolation that is chosen now would shape: the stretch from the first key that is meant to the next one, in the local time of its
/// clip; whether it is one of its speed.
pub fn stretch(s: &Session) -> Option<(pn_base::Id, Time, Time, bool)> {
    if let Some(k) = meant(s).first() {
        let (o, t, param) = s.param_at(&k.addr)?;
        let clip = s.clip_of(&o).filter(|c| s.is_video(c.id))?;
        let next = s.table_ref(&o, t).and_then(|r| r.set.keys_of(r.schema, &param))?.iter().map(|x| x.t).find(|x| *x > k.t)?;
        return Some((clip.id, k.t, next, false));
    }
    s.sub.iter().find_map(|o| {
        let Obj::Key(a, t) = o else { return None };
        let id = a.strip_suffix(".remap").or(a.strip_suffix(".pace"))?.strip_prefix("clip:")?.parse().ok()?;
        let c = s.clip_ref(id).filter(|c| s.is_video(c.id))?;
        Some((id, *t, c.remap.iter().map(|p| p.t).find(|x| x > t)?, true))
    })
}
/// The keys that are selected, else the one whose segment the playhead is in.
fn meant(s: &Session) -> Vec<Sel> {
    let mut keys = selected(s);
    if keys.is_empty() {
        // the segment the playhead is in
        let a = param_of(s.sub.lead.clone()).and_then(|a| Some((s.param_at(&a)?, a)));
        if let Some(((o, t, param), addr)) = a {
            if let Some(r) = s.table_ref(&o, t) {
                let tol = Time(s.rate().frame_dur().0 / 2);
                let k = r.set.keys_of(r.schema, &param).and_then(|k| k.iter().rev().find(|k| k.t <= r.t + tol).copied());
                if let Some(key) = k {
                    let off = s.clip_of(&o).map_or(Time::ZERO, |c| c.start - c.key_origin);
                    keys.push(Sel { target: s.table_addr(&o, t), obj: Obj::Key(addr.as_str().into(), key.t), addr, param, comp: None, t: key.t, off, key });
                }
            }
        }
    }
    keys
}
fn interp(s: &mut Session, ui: &mut Ui, id: &str) {
    let keys = meant(s);
    let ramps: Vec<Obj> = s.sub.iter().filter(|o| matches!(o, Obj::Key(a, _) if is_ramp(a))).cloned().collect();
    if keys.is_empty() && ramps.is_empty() {
        ui.set_hint(tr("keyverb.no_key").text);
        return;
    }
    use crate::keyframes::{EASE_BOTH, EASE_IN, EASE_OUT};
    let (kind, ease) = match id {
        "keyframe.linear" => ("linear", None),
        "keyframe.hold" => ("hold", None),
        "keyframe.easeIn" => ("bezier", Some(EASE_IN)),
        "keyframe.easeOut" => ("bezier", Some(EASE_OUT)),
        "keyframe.easeBoth" => ("bezier", Some(EASE_BOTH)),
        "keyframe.spline" => ("spline", None),
        "keyframe.path" => ("path", None),
        _ => ("bezier", None),
    };
    if let "keyframe.back" | "keyframe.bounce" | "keyframe.elastic" | "keyframe.spring" = id {
        // (no course of the speed of a clip)
        if keys.is_empty() {
            ui.set_hint(tr("keyverb.no_key").text);
            return;
        }
        // where it arrives, then where it leaves, then at both ends
        let name = |side: &str| format!("{}_{side}", &id[9..]);
        let is = |n: &str| pn_model::curves::preset(n).is_some_and(|p| keys.iter().all(|k| (k.key.interp, k.key.ease) == p));
        let side = if is(&name("out")) { "in" } else if is(&name("in")) { "in_out" } else { "out" };
        let label = ui.cmds.label(id);
        edit(s, ui, &label, &keys, |_| json!({"preset": name(side)}));
        return;
    }
    if matches!(kind, "spline" | "path") && !keys.is_empty() {
        return smooth(s, ui, id, &keys, kind == "path");
    }
    let one = |k: &Sel| {
        let mut e = json!({"interp": kind});
        if let Some(x) = ease {
            e["ease"] = json!(x.map(num));
        }
        let _ = k;
        e
    };
    let label = ui.cmds.label(id);
    edit(s, ui, &label, &keys, one);
    for o in ramps {
        ramp_interp(s, ui, &label, &o, kind, ease);
    }
}
/// The parameters of the keys that are chosen, or of the one that is worked on: (address, target, parameter).
fn parameters(s: &Session) -> Vec<(String, String, String)> {
    let mut names: Vec<&str> = vec![];
    for o in s.sub.iter() {
        let Obj::Key(a, _) = o else { continue };
        let a = a.split('[').next().unwrap_or(a);
        // (thousands of keys of a few parameters)
        if names.last() != Some(&a) && !names.contains(&a) {
            names.push(a);
        }
    }
    let lead = param_of(s.sub.lead.clone());
    if names.is_empty() {
        names.extend(lead.as_deref());
    }
    let of = |a: &str| {
        let (own, table, id) = s.param_at(a)?;
        s.table_ref(&own, table).and_then(|r| r.set.keys_of(r.schema, &id))?;
        Some((a.to_string(), s.table_addr(&own, table), id))
    };
    names.into_iter().filter_map(of).collect()
}
/// Vectors among the parameters that are meant, axes as what they are of: (address of the whole, target, parameter, its axes have keyframes of their own).
fn vectors(s: &Session) -> Vec<(String, String, String, bool)> {
    let mut v: Vec<(String, String, String, bool)> = vec![];
    for (a, target, id) in parameters(s) {
        let Some(r) = s.param_at(&a).and_then(|(own, table, _)| s.table_ref(&own, table)) else { continue };
        let Some(d) = r.schema.def(&id).or_else(|| pn_model::params::axis_of(r.schema, &id).map(|(i, _)| &r.schema.defs[i])) else { continue };
        let path = r.set.keys(d.id).is_some_and(|k| k.iter().any(|k| k.interp == pn_model::Interp::Path));
        if d.ty.comps() > 1 && !path && !v.iter().any(|x| x.1 == target && x.2 == d.id) {
            v.push((format!("{target}.{}", d.id), target, d.id.to_string(), r.set.split(d.id)))
        }
    }
    v
}
/// Every axis gets keyframes of its own; once more all have one list again.
fn separate(s: &mut Session, ui: &mut Ui) {
    let list = vectors(s);
    let Some(first) = list.first() else {
        ui.set_hint(tr("keyverb.no_axes").text);
        return;
    };
    let op = if list.iter().all(|a| a.3) { "join" } else { "separate" };
    let label = format!("{} · {}", ui.cmds.label("keyframe.separate"), crate::params::title_of(&first.0, s.seq().map(|q| &**q)));
    let ops: Vec<Value> = list.iter().filter(|a| a.3 == (op == "join")).map(|a| json!({"tool": "keyframe", "args": {"op": op, "target": a.1, "param": a.2}})).collect();
    let Some(o) = s.run(ui, "batch", json!({"ops": ops, "label": label})) else { return };
    // what was chosen of an axis is of the whole now
    s.sub.set(vec![Obj::Param(first.0.as_str().into())]);
    let n: u64 = o.json["results"].as_array().into_iter().flatten().filter_map(|r| r["straight"].as_u64()).sum();
    if n > 0 {
        s.toast(ui, Toast::new(ToastKind::Info, trf("keyverb.straight", &[("n", &n.to_string())])))
    }
}
/// What the parameter at an address does outside of its keyframes, where that is the same on both sides.
fn repeats(s: &Session, p: &(String, String, String)) -> Option<&'static str> {
    use pn_model::Again;
    let (own, table, id) = s.param_at(&p.0)?;
    let a = s.table_ref(&own, table)?.set.around(&id);
    match (a.before, a.after) {
        (Again::Loop, Again::Loop) => Some("loop"),
        (Again::PingPong, Again::PingPong) => Some("ping_pong"),
        (Again::Relative, Again::Relative) => Some("relative"),
        _ => None,
    }
}
/// Outside of its keyframes a parameter repeats them; once more it stays where it is.
fn again(s: &mut Session, ui: &mut Ui, id: &str) {
    let list = parameters(s);
    let Some(how) = AGAIN.iter().find(|a| a.0 == id).map(|a| a.1).filter(|_| !list.is_empty()) else {
        ui.set_hint(tr("keyverb.no_key").text);
        return;
    };
    let mode = if list.iter().all(|p| repeats(s, p) == Some(how)) { "stay" } else { how };
    let label = format!("{} · {}", ui.cmds.label(id), crate::params::title_of(&list[0].0, s.seq().map(|q| &**q)));
    let ops: Vec<Value> = list.iter().map(|p| json!({"tool": "keyframe", "args": {"op": "loop", "target": p.1, "param": p.2, "mode": mode}})).collect();
    s.run(ui, "batch", json!({"ops": ops, "label": label}));
}
/// What lies between the first and the last of the chosen keyframes backwards; without keyframes all of the chosen parameter.
fn reverse(s: &mut Session, ui: &mut Ui) {
    let keys = selected(s);
    let label = ui.cmds.label("keyframe.reverse");
    if keys.len() > 1 {
        let edits: Vec<Value> = keys.iter().map(|k| json!({"target": k.target, "param": k.param, "at": (k.t + k.off).secs()})).collect();
        let name = crate::params::title_of(&keys[0].addr, s.seq().map(|q| &**q));
        s.run(ui, "keyframe", json!({"op": "reverse", "edits": edits, "label": format!("{label} · {name}")}));
        return;
    }
    let list = parameters(s);
    if list.is_empty() {
        ui.set_hint(tr("keyverb.no_key").text);
        return;
    }
    let name = crate::params::title_of(&list[0].0, s.seq().map(|q| &**q));
    let ops: Vec<Value> = list.iter().map(|p| json!({"tool": "keyframe", "args": {"op": "reverse", "target": p.1, "param": p.2}})).collect();
    s.run(ui, "batch", json!({"ops": ops, "label": format!("{label} · {name}")}));
}
/// The clip whose parameter repeats, from its start to its end in its own time.
pub fn whole(s: &Session) -> Option<(pn_base::Id, Time, Time)> {
    let (o, _, _) = s.param_at(&parameters(s).first()?.0)?;
    let c = s.clip_of(&o).filter(|c| s.is_video(c.id))?;
    Some((c.id, c.key_origin, c.key_origin + c.dur))
}
/// A point of the speed ramp at the playhead: the picture there stays what it is.
fn ramp_point(s: &mut Session, ui: &mut Ui, c: &pn_model::Clip) {
    if c.remap.len() >= 2 {
        add_point(s, ui, c, s.f.t);
    }
}
/// ⌥-click on the speed lane: a boundary at that place; the picture stays what it is. Without a ramp one is made of the whole clip.
pub fn speed_point(s: &mut Session, ui: &mut Ui, clip: pn_base::Id, at: Time) {
    let Some(c) = s.seq().and_then(|q| q.clip(clip)).cloned() else { return };
    if !add_point(s, ui, &c, at) {
        ui.answers(|ui| ui.set_hint(tr("tl.why_no_boundary").text));
    }
}
fn add_point(s: &mut Session, ui: &mut Ui, c: &pn_model::Clip, at: Time) -> bool {
    use pn_model::{Interp, RemapPoint};
    let t = c.local_time(at);
    let mut pts = c.remap.clone();
    if pts.len() < 2 {
        let (a, b) = c.source_range();
        let (first, last) = if c.reverse { (b, a) } else { (a, b) };
        pts = [(c.key_origin, first), (c.key_origin + c.dur, last)].map(|(t, src)| RemapPoint { t, src, interp: Interp::Linear, ..Default::default() }).to_vec();
    }
    let frame = s.rate().frame_dur();
    if c.freeze || !c.contains(at) || pts.iter().any(|p| (p.t - t).abs() < frame) {
        return false;
    }
    let i = pts.partition_point(|p| p.t < t);
    // it runs on as the stretch did that it divides
    let interp = if i == 0 { Interp::Linear } else { pts[i - 1].interp };
    pts.insert(i, RemapPoint { t, src: c.source_time(at), interp, ..Default::default() });
    let v: Vec<Value> = pts.iter().map(crate::keyframes::point).collect();
    let label = format!("{} · {}", tr("keys.add_point"), crate::objects::clip_name(c));
    if s.run(ui, "speed", json!({"op": "points", "clip": format!("clip:{}", c.id), "points": v, "ripple": false, "label": label})).is_some() {
        select(s, vec![Obj::Key(format!("clip:{}.remap", c.id).as_str().into(), t)]);
    }
    true
}
/// The address is of the frames or of the speeds of a ramp.
fn is_ramp(addr: &str) -> bool {
    addr.ends_with(".remap") || addr.ends_with(".pace")
}
fn ramp_interp(s: &mut Session, ui: &mut Ui, label: &str, o: &Obj, kind: &str, ease: Option<[f32; 4]>) {
    let Obj::Key(a, t) = o else { return };
    let Some(i) = a.strip_prefix("clip:").and_then(|x| x.split('.').next()?.parse().ok()) else { return };
    let Some(c) = s.seq().and_then(|q| q.clip(i)).cloned() else { return };
    if kind == "spline" {
        // a free curve of a ramp: its speed has no corner there
        let at = c.start + (*t - c.key_origin);
        s.run(ui, "speed", json!({"op": "smooth", "clip": format!("clip:{i}"), "at": at.secs(), "label": label}));
        return;
    }
    let interp = match kind {
        "hold" => pn_model::Interp::Hold,
        "bezier" => pn_model::Interp::Bezier,
        _ => pn_model::Interp::Linear,
    };
    let of = |p: &pn_model::RemapPoint| if p.t == *t { pn_model::RemapPoint { interp, ease: ease.unwrap_or(p.ease), ..*p } } else { *p };
    let pts: Vec<Value> = c.remap.iter().map(|p| crate::keyframes::point(&of(p))).collect();
    s.run(ui, "speed", json!({"op": "points", "clip": format!("clip:{i}"), "points": pts, "ripple": false, "label": label}));
}
/// One edit per keyframe of the model, as one step.
fn edit(s: &mut Session, ui: &mut Ui, label: &str, keys: &[Sel], f: impl Fn(&Sel) -> Value) -> bool {
    let mut edits: Vec<Value> = vec![];
    let mut seen: Vec<(&str, Time)> = vec![];
    for k in keys {
        if seen.contains(&(k.addr.as_str(), k.t)) {
            continue;
        }
        seen.push((&k.addr, k.t));
        let mut e = f(k);
        e["target"] = json!(k.target);
        e["param"] = json!(k.param);
        if e.get("at").is_none() {
            e["at"] = json!((k.t + k.off).secs());
        }
        edits.push(e);
    }
    if edits.is_empty() {
        return false;
    }
    let name = crate::params::title_of(&keys[0].addr, s.seq().map(|q| &**q));
    let name = if edits.len() > 1 { format!("{name} + {}", edits.len() - 1) } else { name };
    s.run(ui, "keyframe", json!({"op": "edit", "edits": edits, "label": format!("{label} · {name}")})).is_some()
}
fn select(s: &mut Session, v: Vec<Obj>) {
    let lead = v.last().cloned();
    s.sub.set(v);
    s.sub.lead = lead;
    s.remember_path();
}
fn key_verb(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    let keys = selected(s);
    let label = ui.cmds.label(id);
    let ramp = s.sub.iter().find(|o| matches!(o, Obj::Key(a, _) if is_ramp(a))).cloned();
    if let (true, Some(Obj::Key(a, t))) = (matches!(id, "object.remove" | "object.removeClose"), ramp) {
        // a point of the speed ramp
        if let Some(c) = a.strip_prefix("clip:").and_then(|x| x.split('.').next()?.parse().ok()).and_then(|i| s.seq()?.clip(i).cloned()) {
            let pts: Vec<Value> = c.remap.iter().filter(|p| p.t != t).map(crate::keyframes::point).collect();
            let args = if pts.len() < 2 { json!({"op": "reset", "clips": [format!("clip:{}", c.id)], "label": label}) } else { json!({"op": "points", "clip": format!("clip:{}", c.id), "points": pts, "ripple": false, "label": label}) };
            s.run(ui, "speed", args);
        }
        s.sub.clear();
        return true;
    }
    if keys.is_empty() {
        return false;
    }
    let frame = s.rate().frame_dur();
    match id {
        "object.remove" | "object.removeClose" => {
            let up = keys[0].addr.clone();
            if edit(s, ui, &label, &keys, |_| json!({"remove": true})) {
                select(s, vec![Obj::Param(up.as_str().into())]);
            }
        }
        "object.cut" => {
            copy(s, ui, &keys);
            let up = keys[0].addr.clone();
            if edit(s, ui, &label, &keys, |_| json!({"remove": true})) {
                select(s, vec![Obj::Param(up.as_str().into())]);
            }
        }
        "object.copy" => copy(s, ui, &keys),
        "object.paste" | "object.pasteInsert" => paste(s, ui),
        "object.enable" => {
            let on = keys.iter().all(|k| k.key.off);
            edit(s, ui, &label, &keys, |_| json!({"enabled": on}));
        }
        "object.reset" => {
            let defs: Vec<(String, Value)> = keys
                .iter()
                .map(|k| {
                    // (the default as commands speak it, G-52a)
                    let d = s.param_at(&k.addr).and_then(|(o, t, id)| s.table_ref(&o, t).and_then(|r| r.schema.def(&id))).map(|d| pn_model::spoken::show_json(pn_model::spoken::of_def(d), &pn_model::params::value_json(d, &d.def))).unwrap_or(Value::Null);
                    (k.addr.clone(), d)
                })
                .collect();
            edit(s, ui, &label, &keys, |k| json!({"v": defs.iter().find(|d| d.0 == k.addr).map(|d| d.1.clone()), "interp": "linear"}));
        }
        "object.duplicate" => {
            // the same values at the playhead (GT-3); where keyframes stand already, at the next frame that is free
            let mut here = s.f.t;
            let first = keys.iter().map(|k| k.t + k.off).min().unwrap_or(here);
            let taken = |here: Time| keys.iter().any(|k| key_at(s, k, here + (k.t + k.off - first)));
            while taken(here) && here - s.f.t < Time(frame.0 * 100_000) {
                here += frame;
            }
            let at = |k: &Sel| here + (k.t + k.off - first);
            if edit(s, ui, &label, &keys, |k| json!({"copy": true, "to": at(k).secs()})) {
                let v = keys.iter().map(|k| key_obj(k, at(k) - k.off)).collect();
                select(s, v);
            }
        }
        x if x.starts_with("object.nudge") => {
            let n = if x.ends_with("Stepped") { s.rate().nominal() } else { 1 };
            // careful: keys of sound go by a tenth of a frame, they are heard between frames
            let one = if x.ends_with("Fine") && keys.iter().all(|k| of_sound(s, k)) { frame / 10 } else { frame };
            let d = one * if x.contains("Back") { -n } else { n };
            let to = |k: &Sel| (k.t + k.off + d).max(Time::ZERO);
            if edit(s, ui, &label, &keys, |k| json!({"to": to(k).secs()})) {
                let v = keys.iter().map(|k| key_obj(k, to(k) - k.off)).collect();
                select(s, v);
            }
        }
        "object.pasteOnto" => paste_onto(s, ui, &label, &keys),
        "object.why" => ui.post(ParamRequest { addr: keys[0].addr.clone(), act: ParamAct::Why }),
        "object.address" => {
            let a: Vec<String> = keys.iter().map(|k| s.addr(&k.obj)).collect();
            ui.plat.set_clipboard_text(&a.join(" "));
        }
        "object.edit" | "object.open" => {
            let k = &keys[0];
            let to = k.t + k.off;
            let a = k.addr.clone();
            s.place_playhead(to, false);
            ui.type_over(&a);
        }
        _ => return false,
    }
    ui.repaint();
    true
}
/// A key of something that is heard.
fn of_sound(s: &Session, k: &Sel) -> bool {
    let Some((o, table, _)) = s.param_at(&k.addr) else { return false };
    s.table_ref(&o, table).is_some_and(|r| std::ptr::eq(r.schema, schemas::clip_audio()) || std::ptr::eq(r.schema, schemas::track_audio()) || std::ptr::eq(r.schema, schemas::send()) || schemas::audio_fx(r.schema.id).is_some_and(|f| std::ptr::eq(f, r.schema)))
}
fn key_obj(k: &Sel, t: Time) -> Obj {
    let a = match k.comp {
        Some(c) => format!("{}[{c}]", k.addr),
        None => k.addr.clone(),
    };
    Obj::Key(a.as_str().into(), t)
}
/// Is there a keyframe of the same parameter at this time of the timeline?
fn key_at(s: &Session, k: &Sel, t: Time) -> bool {
    let tol = Time(s.rate().frame_dur().0 / 2);
    let Some((o, table, id)) = s.param_at(&k.addr) else { return false };
    s.table_ref(&o, table).and_then(|r| r.set.keys_of(r.schema, &id).map(|v| v.iter().any(|x| (x.t + k.off - t).abs() < tol))).unwrap_or(false)
}
/// Copied keyframes, from the pasteboard.
fn copied(ui: &mut Ui) -> Value {
    let text = ui.plat.clipboard_data(PARAM_KEYS_TYPE).and_then(|b| String::from_utf8(b).ok()).or_else(|| ui.plat.clipboard_text()).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}
/// Value and easing of the copied keyframes on the selected ones, in their order; one is for all.
fn paste_onto(s: &mut Session, ui: &mut Ui, label: &str, keys: &[Sel]) {
    let v = copied(ui);
    let lanes: Vec<&Value> = v["lanes"].as_array().into_iter().flatten().collect();
    let mut n: Vec<(&str, usize)> = vec![];
    let mut sorted: Vec<&Sel> = keys.iter().collect();
    sorted.sort_by_key(|k| (k.addr.clone(), k.t));
    let mut found: Vec<(String, Time, Value)> = vec![];
    for k in sorted {
        let comps = s.param_at(&k.addr).and_then(|(o, t, id)| s.table_ref(&o, t).and_then(|r| r.schema.def(&id))).map_or(1, |d| d.ty.comps());
        let same = |l: &&&Value| l["param"].as_str().is_some_and(|a| a.rsplit('.').next() == Some(k.param.as_str()));
        let fits = |l: &&&Value| l["keys"][0]["v"].as_array().is_some_and(|c| c.len() == comps);
        let Some(l) = lanes.iter().find(|l| same(l) && fits(l)).or_else(|| lanes.iter().find(fits)) else { continue };
        let i = match n.iter_mut().find(|x| x.0 == k.addr) {
            Some(x) => {
                x.1 += 1;
                x.1
            }
            None => {
                n.push((&k.addr, 0));
                0
            }
        };
        let Some(from) = l["keys"].as_array().and_then(|a| a.get(i).or(a.last())) else { continue };
        let mut e = json!({"v": if comps == 1 { from["v"][0].clone() } else { from["v"].clone() }, "interp": from["interp"]});
        if from["interp"] == "bezier" {
            e["ease"] = from["ease"].clone();
        }
        found.push((k.addr.clone(), k.t, e));
    }
    if found.is_empty() {
        ui.set_hint(tr("keyverb.nothing").text);
        return;
    }
    let find = |k: &Sel| found.iter().find(|f| f.0 == k.addr && f.1 == k.t).map(|f| f.2.clone());
    let there: Vec<Sel> = selected(s).into_iter().filter(|k| find(k).is_some()).collect();
    edit(s, ui, label, &there, |k| find(k).unwrap_or_default());
}
/// Text an agent can read: keys by parameter, times from the first of them.
fn copy(s: &Session, ui: &mut Ui, keys: &[Sel]) {
    let first = keys.iter().map(|k| k.t + k.off).min().unwrap_or_default();
    let mut lanes: Vec<(String, usize, Vec<Value>)> = vec![];
    // of the whole of a vector whose axes have their own: what they have there
    let mut axes: Vec<(String, String, Vec<Value>)> = vec![];
    for k in keys {
        let at = s.param_at(&k.addr);
        let r = at.as_ref().and_then(|(o, t, _)| s.table_ref(o, *t));
        let i = r.as_ref().zip(at.as_ref()).and_then(|(r, at)| r.schema.find(&at.2));
        let n = r.as_ref().zip(i).map_or(1, |(r, i)| r.schema.defs[i].ty.comps());
        let one = |key: &Keyframe, n: usize| json!({"t": (k.t + k.off - first).secs(), "v": key.v[..n].iter().map(|x| num(*x)).collect::<Vec<Value>>(), "interp": key.interp, "ease": key.ease.map(num), "enabled": !key.off});
        let e = one(&k.key, n);
        match lanes.iter_mut().find(|l| l.0 == k.addr) {
            Some(l) if l.2.iter().any(|x| x["t"] == e["t"]) => continue,
            Some(l) => l.2.push(e),
            None => lanes.push((k.addr.clone(), n, vec![e])),
        }
        let Some((r, i)) = r.zip(i).filter(|_| k.key.gathered) else { continue };
        for (c, l) in r.set.axes(r.schema.defs[i].id).into_iter().flat_map(|a| a.iter().enumerate()) {
            let Some(own) = l.iter().find(|x| x.t == k.t) else { continue };
            let id = pn_model::params::axis_schema(r.schema, i, c).defs[0].id;
            match axes.iter_mut().find(|x| x.0 == k.addr && x.1 == id) {
                Some(x) => x.2.push(one(own, 1)),
                None => axes.push((k.addr.clone(), id.into(), vec![one(own, 1)])),
            }
        }
    }
    let lane = |(a, _, k): (String, usize, Vec<Value>)| {
        let own: Vec<Value> = axes.iter().filter(|x| x.0 == a).map(|x| json!({"param": x.1, "keys": x.2})).collect();
        let mut l = json!({"param": a, "keys": k});
        if !own.is_empty() {
            l["axes"] = json!(own)
        }
        l
    };
    let lanes: Vec<Value> = lanes.into_iter().map(lane).collect();
    let text = json!({"pounce": "keyframes", "lanes": lanes}).to_string();
    ui.plat.set_clipboard(&[(PARAM_KEYS_TYPE, text.clone().into_bytes())], Some(&text));
}
/// The same parameter in the target: of the clip that is the target now.
fn here(s: &Session, addr: &str) -> Option<String> {
    let (o, t, id) = s.param_at(addr)?;
    let c = s.target_clip()?;
    let o = match &o {
        Obj::Clip(i) if *i == c.id || s.target_clips().iter().any(|x| x.link != 0 && s.seq().and_then(|q| q.clip(*i)).is_some_and(|y| y.link == x.link)) => o,
        Obj::Clip(_) => Obj::Clip(c.id),
        Obj::Node(..) | Obj::Window(..) => s.same_part(&o, &c)?,
        _ => o,
    };
    let r = s.table_ref(&o, t)?;
    // (an axis, where the axes have their own)
    let axis = || pn_model::params::axis_of(r.schema, &id).filter(|x| r.set.split(r.schema.defs[x.0].id));
    r.schema.find(&id).or_else(|| axis().map(|x| x.0))?;
    Some(format!("{}.{id}", s.table_addr(&o, t)))
}
fn paste(s: &mut Session, ui: &mut Ui) {
    let v = copied(ui);
    let at = s.f.t;
    let mut edits = vec![];
    let mut sel = vec![];
    for l in v["lanes"].as_array().into_iter().flatten() {
        let Some(a) = l["param"].as_str().and_then(|a| here(s, a)) else { continue };
        let Some((o, t, id)) = s.param_at(&a) else { continue };
        let target = s.table_addr(&o, t);
        let off = s.clip_of(&o).map_or(Time::ZERO, |c| c.start - c.key_origin);
        // every axis its own, where it has its own here too
        let split = s.table_ref(&o, t).is_some_and(|r| r.set.split(&id));
        let own: Vec<(String, &Value)> = match l["axes"].as_array().filter(|_| split) {
            Some(a) => a.iter().flat_map(|x| x["keys"].as_array().into_iter().flatten().map(|k| (x["param"].as_str().unwrap_or(&id).to_string(), k))).collect(),
            None => l["keys"].as_array().into_iter().flatten().map(|k| (id.clone(), k)).collect(),
        };
        for (id, k) in own {
            let t = at + Time::from_secs(k["t"].as_f64().unwrap_or(0.0));
            let val = match k["v"].as_array() {
                Some(c) if c.len() == 1 => c[0].clone(),
                _ => k["v"].clone(),
            };
            edits.push(json!({"target": target, "param": id, "at": t.secs(), "add": true, "v": val, "interp": k["interp"], "enabled": k["enabled"]}));
            if k["interp"] == "bezier" {
                if let Some(e) = edits.last_mut() {
                    e["ease"] = k["ease"].clone();
                }
            }
            sel.push(Obj::Key(a.as_str().into(), t - off));
        }
    }
    if edits.is_empty() {
        ui.set_hint(tr("keyverb.nothing").text);
        return;
    }
    let label = format!("{} · {} {}", ui.cmds.label("object.paste"), edits.len(), Kind::Key.name());
    // (they are also of whoever made them where they were copied)
    let by: Vec<String> = v["lanes"].as_array().into_iter().flatten().filter_map(|l| l["param"].as_str()).flat_map(|a| pn_commands::makers::who_made(&s.app, a)).collect();
    if pn_model::by_ai::behind(&by, || s.run(ui, "keyframe", json!({"op": "edit", "edits": edits, "label": label}))).is_some() {
        select(s, sel);
    }
}
/// A parameter whose row is not on screen answers its verbs all the same.
fn param_verb(s: &mut Session, ui: &mut Ui, id: &str, lead: Option<Obj>) -> bool {
    let Some(Obj::Param(a)) = lead else { return false };
    if a.starts_with("ui:") || a.starts_with("app.") {
        return false;
    }
    // (crop, reject, copy and paste mean the photo)
    if crate::photo_keys::OF_THE_PHOTO.contains(&id) && crate::photo_keys::value_in_use(s) || crate::photo_keys::of_mask(s, id) {
        return false;
    }
    let Some((mut p, i)) = s.param(&a) else { return group_verb(s, ui, id, &a) };
    let id2 = p.def(i).id;
    if id == "object.enable" && !p.can_disable() {
        ui.set_hint(tr("ui.not_for_param").text);
        return true;
    }
    let locked = p.value(i).reason.map(str::to_string).filter(|_| !matches!(id, "object.copy" | "object.address" | "object.why"));
    if let Some(why) = locked {
        let h = format!("{} · {why}", ui.cmds.label(id));
        ui.set_hint(&h);
        return true;
    }
    if matches!(id, "object.solo" | "object.cut") {
        return false;
    }
    let acts = ui.verb_of_param(id, &p.desc(i), &p.value(i), &a);
    for x in acts {
        p.push(id2, x);
    }
    p.apply(ui, s);
    ui.repaint();
    true
}
/// A section as the subject: "clip:12.transform".
fn group_verb(s: &mut Session, ui: &mut Ui, id: &str, a: &str) -> bool {
    let Some((head, group)) = a.rsplit_once('.') else { return false };
    let Some(o) = s.object_at(head) else { return false };
    use crate::params::Table;
    for t in [Table::Main, Table::Audio, Table::Content, Table::Own, Table::Sizing] {
        let Some(mut p) = Params::table(s, std::slice::from_ref(&o), t, |_| true) else { continue };
        if !p.groups().contains(&group) {
            continue;
        }
        match id {
            "object.reset" => p.reset_group(group),
            "object.enable" if p.can_disable() => {
                let off = p.group_off(group);
                p.enable_group(group, off)
            }
            "object.address" => ui.plat.set_clipboard_text(a),
            _ => return false,
        }
        p.apply(ui, s);
        return true;
    }
    false
}
