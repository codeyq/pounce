//! A lesson that no agent has given: how something that is pointed at is used (C-59). It is done once on the copy, and what came of it is shown as every other step is, on that copy and nowhere
//! else. A value is set to another one; a command of the interface is pressed, if it is one that can be tried out (`lesson::can_be_tried`).
use super::{Loaded, Replay, Shell, lesson};
use crate::objects::Obj;
use crate::session::Session;
use pn_model::ClipKind;
use crate::verbs;
use pn_commands::replay::{Fate, Run, Step, Wish};
use pn_commands::tools::params::split_param;
use pn_commands::{App, Ctx};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::mpsc::channel;

/// Things of a film that have values.
const OF: [&str; 8] = ["clip:", "node:", "window:", "mask:", "fx:", "title:", "generator:", "track:"];
/// There is a lesson of it. `off`: it cannot be used now.
pub fn can_show(s: &Session, ui: &Ui, command: &str, addr: &str, off: bool) -> bool {
    if off || !s.open || s.app.is_copy() {
        return false;
    }
    if s.param(addr).is_some() {
        return value(s, addr).is_some();
    }
    !command.is_empty() && lesson::can_be_tried(command) && ui.cmds.get(command).is_some() && ui.cmds.reason(command).is_none() && comes_to_something(s, command)
}
/// The command would do something here. (Those that are not grey, and do nothing to what is chosen; and those that look for something in the picture first.)
fn comes_to_something(s: &Session, command: &str) -> bool {
    let clips = s.target_clips();
    match command {
        "cut.scenes" | "cut.scenesHeld" | "gap.closeAll" => false,
        // (a step of the arrow keys is too small to be seen)
        x if x.starts_with("object.nudge") => false,
        "clip.freeze" | "clip.reverse" => !clips.is_empty() && clips.iter().all(|c| c.kind == ClipKind::Media),
        "flag.clear" => clips.iter().any(|c| !c.flags.is_empty()),
        "crop.reset" => {
            let t = pn_model::schemas::clip_video();
            t.find("crop").is_some_and(|i| clips.iter().any(|c| c.video.get(t, i, pn_base::Time::ZERO).iter().any(|x| *x != 0.0)))
        }
        _ => true,
    }
}
/// Shows it. Nothing happens when an agent's hand presses it.
pub fn show_how(s: &Session, command: &str, addr: &str) {
    if !s.driven {
        let addr = if s.param(addr).is_some() { addr } else { "" };
        s.app.replay.put(Wish::How { command: command.into(), addr: addr.into() })
    }
}
/// Another value that a parameter could have: a fifth of its range further.
fn value(s: &Session, addr: &str) -> Option<[f32; 4]> {
    let (p, i) = s.param(addr).filter(|_| OF.iter().any(|k| addr.starts_with(k)))?;
    let (d, v) = (p.desc(i), p.value(i));
    if v.mixed || v.reason.is_some() || v.off {
        return None;
    }
    let mut to = v.v;
    match d.kind {
        ParamKind::Bool => to[0] = if to[0] > 0.5 { 0.0 } else { 1.0 },
        k if k.numeric() && d.smax > d.smin => {
            let by = 0.2 * (d.smax - d.smin);
            for x in &mut to[..k.comps()] {
                *x = if *x + by <= d.smax { *x + by } else { *x - by }
            }
        }
        _ => return None,
    }
    Some(to)
}
pub(super) fn begin(sh: &mut Shell, ui: &Ui, command: String, addr: String) {
    if sh.replay.is_some() {
        return;
    }
    let (tx, rx) = channel();
    let (state, wake) = (sh.s.app.engine.doc.snapshot(), ui.waker());
    pn_base::sys::spawn("pounce.replay", pn_base::sys::Qos::UserInitiated, move || {
        let run = Run { id: String::new(), actor: "person".into(), calls: vec![] };
        let _ = tx.send(Ok(Some(Loaded { app: App::copy_of(&state), run, steps: vec![], first: 0, how: Some((command, addr)) })));
        wake.wake();
    });
    sh.replay = Some(Box::new(Replay::new(rx)));
}
/// It is done on the copy: what came of it. None: nothing did.
pub(super) fn step(i: &mut Shell, ui: &mut Ui, command: &str, addr: &str, chosen: Vec<Obj>) -> Option<Step> {
    let app: Arc<App> = i.s.app.clone();
    let before = app.engine.doc.snapshot();
    let s = &mut i.s;
    s.begin_frame();
    crate::host::select(s, chosen);
    s.begin_frame();
    let (tool, args): (String, Value) = if addr.is_empty() {
        let calls = s.dry(|s| {
            verbs::run(s, ui, command, CmdPhase::Press);
        });
        for (tool, a) in &calls {
            app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).ok()?;
        }
        // (what was pressed is how it is done)
        let (tool, mut a) = calls.into_iter().next()?;
        a[lesson::PRESSED] = json!(command);
        (tool, a)
    } else {
        let to = value(s, addr)?;
        let (mut p, n) = s.param(addr)?;
        let id = p.desc(n).id.to_string();
        p.edit(&id, to, EditPhase::Once);
        p.apply(ui, s);
        ("param_set".into(), json!({"targets": [split_param(addr).0], "values": {id: to[0]}}))
    };
    let after = app.engine.doc.snapshot();
    app.engine.doc.show(&before);
    s.forget_gesture();
    s.begin_frame();
    if Arc::ptr_eq(&before, &after) {
        return None;
    }
    let op = args["op"].as_str().unwrap_or("").to_string();
    Some(Step { calls: vec![0], tool, op, args, fate: Fate::Done, error: None, label: ui.cmds.label(command), more: 0, alike: false, turns: 1, part: None, states: Ok((before, after)), pressed: false })
}
