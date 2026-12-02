//! The edit that is chosen moved by five frames, and played around again and again (the trim editor, 6.8).
use super::acts;
use super::cut::chosen_edges;
use crate::objects::{Edge, Obj};
use crate::session::Session;
use pn_base::{Id, Time};
use pn_ui::prelude::*;

/// Frames of the larger step.
const MANY: i64 = 5;

pub fn update(s: &mut Session, ui: &mut Ui) {
    let edges = s.sel.iter().any(|o| matches!(o, Obj::Cut(..)));
    for id in ["trim.backFive", "trim.forwardFive"] {
        ui.cmds.enable(id, if edges { Ok(()) } else { Err(tr("reason.no_edit_chosen").text) });
    }
    // (it acts on what extending an edit acts on)
    let why = ui.cmds.reason("trim.extend").map(str::to_string);
    ui.cmds.enable("play.loopEdit", why.as_deref().map_or(Ok(()), Err));
    follow(s, ui);
    ui.cmds.set_on("play.loopEdit", s.viewer.edit_loop.is_some());
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !acts(phase) {
        return false;
    }
    match id {
        "trim.backFive" | "trim.forwardFive" => {
            let v: Vec<(Id, Edge)> = s.sel.iter().filter_map(|o| if let Obj::Cut(c, e) = o { Some((*c, *e)) } else { None }).collect();
            if v.is_empty() {
                ui.set_hint(tr("reason.no_edit_chosen").text);
                return true;
            }
            let of = s.sel.to_vec();
            let name = if of.len() == 1 { s.name(&of[0]) } else { format!("{} {}", super::cut::cuts(&s.seq().cloned().unwrap_or_default(), &v), crate::objects::Kind::Cut.name()) };
            let label = format!("{} · {name}", ui.cmds.label(id));
            super::object::shift_edges(s, ui, &v, if id == "trim.backFive" { -MANY } else { MANY }, label);
        }
        "play.loopEdit" => {
            if s.viewer.edit_loop.is_some() {
                s.playback().pause();
                end(s);
            } else if let Some((c, e)) = chosen_edges(s).first().copied() {
                // what is looped is the subject: its pictures come when it stops
                if !s.sel.contains(&Obj::Cut(c, e)) {
                    s.sel.replace(Obj::Cut(c, e));
                    s.sub.clear();
                    s.held = true;
                }
                let was = s.toggles.looping;
                start(s, c, e, was);
            } else {
                ui.set_hint(tr("cut.no_edit").text);
            }
        }
        _ => return false,
    }
    ui.repaint();
    true
}
fn place(s: &Session, clip: Id, edge: Edge) -> Option<Time> {
    s.clip_ref(clip).map(|c| if edge == Edge::Head { c.start } else { c.end() })
}
fn start(s: &mut Session, clip: Id, edge: Edge, was: bool) {
    let (Some(at), Some(q)) = (place(s, clip, edge), s.seq().cloned()) else { return };
    let d = Time::from_secs(s.prefs.around as f64);
    let (a, b) = (q.rate.snap_down((at - d).max(Time::ZERO)), q.rate.snap((at + d).min(q.duration())));
    if b <= a {
        return;
    }
    // (looping is a state of the cluster: it is seen while it is on for this)
    s.toggles.looping = true;
    let pb = s.playback().clone();
    pb.set_loop(true);
    pb.play_range(a, b, 1.0);
    s.viewer.edit_loop = Some((clip, edge, at, was));
}
fn end(s: &mut Session) {
    if let Some((.., was)) = s.viewer.edit_loop.take() {
        s.toggles.looping = was;
        s.playback().set_loop(was);
    }
}
/// The edit was trimmed: the loop goes on around where it is now. Something else is played, or nothing: it is over.
fn follow(s: &mut Session, ui: &mut Ui) {
    let Some((clip, edge, at, was)) = s.viewer.edit_loop else { return };
    if super::multicam::trims(ui) {
        return;
    }
    let pb = s.playback().clone();
    match place(s, clip, edge) {
        Some(now) if pb.is_playing() && pb.range().is_some() => {
            if now != at && !s.dragging() {
                start(s, clip, edge, was);
            }
        }
        Some(_) => end(s),
        None => {
            pb.pause();
            end(s)
        }
    }
}
