//! Transport, marks, going places (ui-spec 7.2 Time, Go). Everything acts on the axis of the selection (G-08): a media item its own, else the
//! timeline.
use super::acts;
use crate::objects::*;
use crate::params::{lookup, lookup_content};
use crate::session::{Axis, FILE_ID, LINE_ID, REEL_ID, Session};
use pn_base::*;
use pn_engine::playback::Playback;
use pn_model::*;
use pn_ui::prelude::{CmdPhase, EditPhase, Key, Ui, tr};
use serde_json::json;
use std::sync::Arc;

/// Steps repeat at this rate while K and J or L are held, after this time.
const HOLD: f64 = 0.4;
/// K held with J or L that stays down: as fast as this, until J or L is let go.
const SLOW: f64 = 0.25;

pub fn update(s: &mut Session, ui: &mut Ui) {
    crate::viewer::text::update(ui, s);
    let pb = s.player();
    let st = pb.state();
    ui.cmds.enable("viewer.controls", if s.page == crate::session::Page::Deliver { Err(tr("viewer.output_only").text) } else { Ok(()) });
    ui.cmds.set_on("play.loop", s.toggles.looping);
    ui.cmds.set_on("play.toggle", st.playing && st.speed > 0.0);
    ui.cmds.set_on("play.reverse", st.playing && st.speed < 0.0);
    let there = pb.sequence().is_some_and(|q| q.frame_count() > 0);
    let empty = if there { Ok(()) } else { Err(tr(if s.axis() == Axis::Timeline { "reason.empty_timeline" } else { "reason.no_source" }).text) };
    for id in [
        "play.toggle", "play.reverse", "play.shuttleBack", "play.shuttleForward", "play.half", "play.review", "play.around", "play.inOut", "step.back", "step.forward", "step.backFine",
        "step.forwardFine", "step.backStepped", "step.forwardStepped", "mark.in", "mark.out", "mark.soundIn", "mark.soundOut", "go.start", "go.end", "go.timecode", "go.timecodePlus", "go.timecodeMinus",
    ] {
        ui.cmds.enable(id, empty);
    }
    ui.cmds.set_on("play.half", st.playing && !st.review && st.speed == 0.5);
    ui.cmds.set_on("play.review", st.review);
    for (id, faster) in [("play.slower", false), ("play.faster", true)] {
        let why = if !st.playing { Err(tr("reason.not_playing").text) } else { rung(st.speed, faster).map(|_| ()).ok_or(tr("reason.no_such_speed").text) };
        ui.cmds.enable(id, why);
    }
    for id in ["play.again", "play.return"] {
        ui.cmds.enable(id, if pb.began().is_some() { Ok(()) } else { Err(tr("reason.not_played").text) });
    }
    if s.skimmed_at().is_some() {
        ui.cmds.enable("mark.in", Ok(()));
        ui.cmds.enable("mark.out", Ok(()));
    }
    let (i, o) = marks(s, s.axis());
    let (x, y) = sound_marks(s, s.axis());
    ui.cmds.enable("go.in", if i.is_some() { Ok(()) } else { Err(tr("reason.no_in").text) });
    ui.cmds.enable("go.out", if o.is_some() { Ok(()) } else { Err(tr("reason.no_out").text) });
    ui.cmds.enable("mark.clear", if i.is_some() || o.is_some() || x.is_some() || y.is_some() { Ok(()) } else { Err(tr("reason.no_marks").text) });
    let markers = if markers(s).is_empty() { Err(tr("reason.no_markers").text) } else { Ok(()) };
    ui.cmds.enable("marker.next", markers);
    ui.cmds.enable("marker.prev", markers);
    let src = source_of_target(s).is_some();
    let no_src = if s.target_clip().is_some() { tr("reason.no_media").text } else { s.no_target() };
    ui.cmds.enable("go.source", if src { Ok(()) } else { Err(no_src) });
    ui.cmds.enable("go.reveal", if src { Ok(()) } else { Err(no_src) });
    slow(s, ui);
    back_from_around(s);
}
/// K held with J or L: one frame per press (`play.shuttleForward`), and slow motion while it stays down. K let go first: it goes on, and J or L doubles it from
/// there.
fn slow(s: &mut Session, ui: &mut Ui) {
    #[derive(Clone, Copy, Default)]
    struct Held {
        dir: i64,
        from: f64,
        plays: bool,
    }
    let id = pn_ui::prelude::Id::new("play.slow");
    let (k, j, l) = (ui.key_down(Key::Char('k')), ui.key_down(Key::Char('j')), ui.key_down(Key::Char('l')));
    let dir = match (k, j, l) {
        // (an album does not play)
        _ if ui.editing_text() || ui.quasimode("trim.ripple") || s.page == crate::session::Page::Photo => 0,
        (true, true, false) => -1,
        (true, false, true) => 1,
        _ => 0,
    };
    let now = ui.time();
    let mut h = *ui.state::<Held>(id);
    if dir != h.dir {
        let stays = !k && if h.dir > 0 { l } else { j };
        if h.plays && !stays {
            s.player().pause()
        }
        h = Held { dir, from: now + HOLD, plays: false };
    } else if dir != 0 && !h.plays && now >= h.from {
        h.plays = true;
        s.player().play(SLOW * dir as f64)
    }
    *ui.state::<Held>(id) = h;
    if dir != 0 {
        ui.repaint();
    }
}
/// After playing around a place the playhead returns to it.
fn back_from_around(s: &mut Session) {
    if let Some((t, axis, end)) = s.viewer.around {
        let pb = player(s, axis);
        if !pb.is_playing() {
            s.viewer.around = None;
            if pb.position() >= end {
                pb.seek(t, false);
            }
        } else if pb.range().is_none() {
            s.viewer.around = None;
        }
    }
}
pub fn player(s: &Session, axis: Axis) -> Arc<Playback> {
    if axis == Axis::Source { s.app.engine.source.clone() } else { s.playback().clone() }
}
/// Length of the axis being driven.
fn end(s: &Session) -> Time {
    s.player().sequence().map(|q| q.duration()).unwrap_or_default()
}
fn rate(s: &Session) -> FrameRate {
    s.player().sequence().map(|q| q.rate).unwrap_or_default()
}
/// In and out of an axis; out is exclusive.
pub fn marks(s: &Session, axis: Axis) -> (Option<Time>, Option<Time>) {
    if axis == Axis::Source { s.source_marks() } else { s.seq().map(|q| (q.mark_in, q.mark_out)).unwrap_or_default() }
}
/// Set both marks of an axis: a complete edit or a step of a drag.
pub fn set_marks(s: &mut Session, ui: &mut Ui, axis: Axis, phase: EditPhase, i: Option<Time>, o: Option<Time>) {
    set_marks_as(s, ui, axis, phase, i, o, None)
}
/// `cmd`: the command that did it, when it was not the range as a whole.
fn set_marks_as(s: &mut Session, ui: &mut Ui, axis: Axis, phase: EditPhase, i: Option<Time>, o: Option<Time>, cmd: Option<&str>) {
    let q = |t: Option<Time>| t.map_or(String::new(), |t| t.secs().to_string());
    let name_of = |clear: bool| ui.cmds.get(if clear { "mark.clear" } else { "mark.extent" }).map_or("", |d| d.name());
    let what = cmd.and_then(|c| ui.cmds.get(c)).map_or_else(|| name_of(i.is_none() && o.is_none()), |d| d.name());
    if axis == Axis::Timeline {
        let a = if i.is_none() && o.is_none() { json!({"op": "clear_range"}) } else { json!({"op": "set_range", "in": q(i), "out": q(o)}) };
        let name = s.seq().map(|x| x.name.clone()).unwrap_or_default();
        let l = format!("{what} · {name}");
        s.set(ui, phase, &l, "timeline", a);
    } else if let Some(id) = s.source.line.as_ref().map(|l| l.0) {
        let mut a = if i.is_none() && o.is_none() { json!({"op": "clear_range"}) } else { json!({"op": "set_range", "in": q(i), "out": q(o)}) };
        a["timeline"] = json!(format!("timeline:{id}"));
        let l = format!("{what} · {}", s.source_name());
        s.set(ui, phase, &l, "timeline", a);
    } else if s.source.media == FILE_ID || s.source.media == REEL_ID {
        // not in the project (yet): kept with the session
        s.source.marks.insert(s.source.media, (i, o));
    } else if s.source.media != 0 {
        let name = s.source_item().map(|m| m.name.clone()).unwrap_or_default();
        let l = format!("{what} · {name}");
        let mut a = json!({"op": "mark", "ids": [format!("media:{}", s.source.media)], "in": q(i), "out": q(o)});
        if i.is_none() && o.is_none() {
            // nothing is marked: the sound neither
            a["sound_in"] = json!("");
            a["sound_out"] = json!("");
        }
        s.set(ui, phase, &l, "media_set", a);
    }
}
/// Marks of the sound of an axis, where they are not those of the picture.
pub fn sound_marks(s: &Session, axis: Axis) -> (Option<Time>, Option<Time>) {
    if axis == Axis::Source {
        s.f.p.media.get(&s.source.media).map(|m| (m.sound_in, m.sound_out)).unwrap_or_default()
    } else {
        s.seq().map(|q| (q.sound_in, q.sound_out)).unwrap_or_default()
    }
}
/// Marks the sound at the playhead: in and out never cross, the other one gives way.
fn mark_sound(s: &mut Session, ui: &mut Ui, in_: bool) {
    let axis = s.axis();
    let t = rate(s).snap_down(s.player().position());
    let (i, o) = sound_marks(s, axis);
    let (i, o) = if in_ { (Some(t), o.filter(|o| *o > t)) } else { (i.filter(|i| *i <= t), Some(t + rate(s).frame_dur())) };
    let q = |t: Option<Time>| t.map_or(String::new(), |t| t.secs().to_string());
    let what = ui.cmds.label(if in_ { "mark.soundIn" } else { "mark.soundOut" });
    if axis == Axis::Timeline {
        let name = s.seq().map(|x| x.name.clone()).unwrap_or_default();
        s.set(ui, EditPhase::Once, &format!("{what} · {name}"), "timeline", json!({"op": "set_range", "sound_in": q(i), "sound_out": q(o)}));
    } else if s.source.media != 0 && s.source.media != FILE_ID && s.source.media != REEL_ID && s.source.media != LINE_ID {
        let name = s.source_item().map(|m| m.name.clone()).unwrap_or_default();
        let a = json!({"op": "mark", "ids": [format!("media:{}", s.source.media)], "sound_in": q(i), "sound_out": q(o)});
        s.set(ui, EditPhase::Once, &format!("{what} · {name}"), "media_set", a);
    } else {
        ui.set_hint(tr("reason.no_source").text);
    }
}
/// Places of the markers on the driven axis.
fn markers(s: &Session) -> Vec<Time> {
    if s.axis() == Axis::Source { vec![] } else { s.seq().map(|q| crate::marks::moments(q)).unwrap_or_default() }
}
fn jump(s: &mut Session, t: Time) {
    let t = t.max(Time::ZERO);
    if s.axis() == Axis::Timeline {
        s.push_back();
    }
    s.player().seek(t, false);
}
fn step(s: &mut Session, frames: i64) {
    let pb = s.player();
    let last = pb.sequence().map_or(0, |q| q.frame_count() - 1).max(0);
    let here = pb.sequence().map_or(0, |q| q.rate.to_frame(pb.position()));
    let n = (here + frames).clamp(0, last.max(here)) - here;
    pb.step_frames(n);
}
/// A tenth of a frame: the picture stays, the sound at the place is heard.
fn step_fine(s: &mut Session, dir: i64) {
    let pb = s.player();
    pb.pause();
    let t = (pb.position() + rate(s).frame_dur() / 10 * dir).clamp(Time::ZERO, end(s).max(Time::ZERO));
    pb.seek_fine(t, true);
}
fn mark(s: &mut Session, ui: &mut Ui, in_: bool) {
    // the card under the pointer shows a frame: that one is meant
    if let Some((m, t)) = s.skimmed_at() {
        let fd = m.info.video.first().map_or(Time::SECOND / 24, |v| v.rate.frame_dur());
        let (i, o) = if in_ { (Some(t), m.mark_out.filter(|o| *o > t)) } else { (m.mark_in.filter(|i| *i <= t), Some(t + fd)) };
        let q = |t: Option<Time>| t.map_or(String::new(), |t| t.secs().to_string());
        let label = format!("{} · {}", ui.cmds.label(if in_ { "mark.in" } else { "mark.out" }), m.name);
        s.set(ui, EditPhase::Once, &label, "media_set", json!({"op": "mark", "ids": [format!("media:{}", m.id)], "in": q(i), "out": q(o)}));
        return;
    }
    let axis = s.axis();
    let t = rate(s).snap_down(s.player().position());
    let (i, o) = marks(s, axis);
    let fd = rate(s).frame_dur();
    // in and out never cross: the other one gives way
    let (i, o) = if in_ { (Some(t), o.filter(|o| *o > t)) } else { (i.filter(|i| *i <= t), Some(t + fd)) };
    set_marks_as(s, ui, axis, EditPhase::Once, i, o, Some(if in_ { "mark.in" } else { "mark.out" }));
}
/// Media item of the target clip and the media time under the playhead.
fn source_of_target(s: &Session) -> Option<(Id, Time)> {
    let c = s.target_clip().filter(|c| c.kind == ClipKind::Media && c.media != 0)?;
    let t = s.f.t.clamp(c.start, (c.end() - Time(1)).max(c.start));
    Some((c.media, c.source_time(t)))
}
/// Edit points of the tracks that count: the selected clip's track, else those with auto-select.
fn edits(s: &Session) -> Vec<Time> {
    let Some(q) = s.seq() else { return vec![] };
    let own = s.ids(Kind::Clip).first().and_then(|c| q.find(*c)).map(|f| f.0.id);
    let on: Vec<Id> = pn_model::edit::selected_tracks(q).iter().map(|t| t.id).collect();
    let mut v: Vec<Time> =
        q.tracks().filter(|t| own.map_or(on.contains(&t.id), |o| t.id == o)).flat_map(|t| t.clips.iter()).flat_map(|c| [c.start, c.end()]).collect();
    v.sort();
    v.dedup();
    v
}
/// The clip that marks are put around while nothing is selected: the topmost one under the playhead on a track with auto-select, then sound.
fn under_playhead(s: &Session) -> Option<ClipRef> {
    let q = s.seq()?;
    let on: Vec<Id> = pn_model::edit::selected_tracks(q).iter().map(|t| t.id).collect();
    q.video.iter().rev().chain(&q.audio).filter(|t| on.contains(&t.id) && !t.muted).find_map(|t| t.at(s.f.t).map(|x| x.1.clone()).filter(|c| c.enabled))
}
/// Nearest keyframe of any parameter of the target clip, before or after the playhead.
fn keyframe(s: &Session, next: bool) -> Option<Time> {
    let q = s.seq()?;
    let c = s.target_clip()?;
    let local = c.local_time(s.f.t);
    let tol = Time(q.rate.frame_dur().0 / 2);
    let mut sets: Vec<&ParamSet> = vec![&c.video, &c.audio, &c.gen_params];
    sets.extend(c.fx.iter().chain(&c.afx).map(|e| &e.params));
    for n in c.grade.iter().flat_map(|g| &g.nodes) {
        sets.push(&n.params);
        sets.extend(n.windows.iter().map(|w| &w.params));
    }
    let keys = sets.into_iter().flat_map(|p| p.iter()).filter_map(|v| v.keys.as_ref()).flat_map(|k| k.iter().map(|k| k.t));
    let hit = if next { keys.filter(|k| *k > local + tol).min() } else { keys.filter(|k| *k < local - tol).max() }?;
    Some((s.f.t + (hit - local)).clamp(c.start, (c.end() - q.rate.frame_dur()).max(c.start)))
}
/// The subject is a parameter: its own keyframes come first.
fn subject_keys(s: &mut Session, next: bool) -> bool {
    let Some(Obj::Param(a)) = s.sub.lead.clone().or_else(|| s.sub.iter().last().cloned()) else { return false };
    let Some((target, id)) = a.rsplit_once('.') else { return false };
    let Some(q) = s.seq().cloned() else { return false };
    let has = owner_of(&a).is_some_and(|o| {
        let content = if let Obj::Clip(c) = &o { s.clip_ref(*c).and_then(|c| lookup_content(c, s.f.t)).is_some_and(|r| r.set.animated(id)) } else { false };
        content || [false, true].iter().any(|audio| lookup(&q, &o, s.f.t, *audio).is_some_and(|r| r.set.animated(id)))
    });
    if has {
        let (target, id) = (target.to_string(), id.to_string());
        s.go_key(&target, &id, next);
    }
    has
}
/// Speeds of a ladder.
const LADDER: [f64; 9] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];
/// The next one below or above a speed (its direction stays).
fn rung(speed: f64, faster: bool) -> Option<f64> {
    let v = speed.abs();
    let next = if faster { LADDER.into_iter().find(|x| *x > v + 1e-6) } else { LADDER.into_iter().rfind(|x| *x < v - 1e-6) };
    next.map(|x| x.copysign(speed))
}
/// The pitch is kept up to here, and what plays can go on without a gap.
const GAPLESS: f64 = 16.0;
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    let pb = s.player();
    match id {
        "play.toggle" => match phase {
            CmdPhase::Press | CmdPhase::Begin => pb.toggle(),
            // Space turned out to be a pan
            CmdPhase::Revert => pb.toggle(),
            _ => {}
        },
        _ if !acts(phase) => return false,
        "play.reverse" => {
            let st = pb.state();
            if st.playing && st.speed < 0.0 { pb.pause() } else { pb.play(-1.0) }
        }
        "play.stop" => pb.pause(),
        "play.again" => {
            pb.again();
        }
        "play.return" => {
            pb.back();
        }
        "play.shuttleForward" | "play.shuttleBack" => {
            let dir = if id == "play.shuttleForward" { 1.0 } else { -1.0 };
            if super::multicam::shuttle(s, ui, dir) {
                return true;
            }
            let st = pb.state();
            if ui.key_down(Key::Char('k')) {
                step(s, dir as i64)
            } else if st.playing && st.speed * dir > 0.0 {
                let v = (st.speed * 2.0).clamp(-32.0, 32.0);
                if v.abs() <= GAPLESS { pb.set_speed(v) } else { pb.play(v) }
            } else {
                pb.play(dir)
            }
        }
        "play.half" => {
            let st = pb.state();
            match st.playing {
                true if st.speed == 0.5 && !st.review => pb.pause(),
                true if st.speed > 0.0 => pb.set_speed(0.5),
                _ => pb.play(0.5),
            }
        }
        "play.review" => if pb.state().review { pb.pause() } else { pb.play_review() },
        "play.slower" | "play.faster" => {
            if let Some(v) = rung(pb.state().speed, id == "play.faster") {
                pb.set_speed(v)
            }
        }
        "play.loop" => {
            s.toggles.looping = !s.toggles.looping;
            s.app.engine.playback.set_loop(s.toggles.looping);
            s.app.engine.source.set_loop(s.toggles.looping);
        }
        "play.around" => {
            let t = rate(s).snap_down(pb.position());
            let d = Time::from_secs(s.prefs.around as f64);
            let (a, b) = ((t - d).max(Time::ZERO), (t + d).min(end(s)));
            let (a, b) = (rate(s).snap_down(a), rate(s).snap(b));
            if b > a {
                pb.play_range(a, b, 1.0);
                s.viewer.around = Some((t, s.axis(), b - rate(s).frame_dur()));
            }
        }
        "play.inOut" => {
            let (i, o) = marks(s, s.axis());
            let (a, b) = (i.unwrap_or(Time::ZERO), o.unwrap_or(end(s)).min(end(s)));
            if b > a {
                pb.play_range(a, b, 1.0)
            }
        }
        // (an album has no time inside of a photo: a photo is the unit, a set the larger one)
        "step.back" | "step.forward" | "step.backStepped" | "step.forwardStepped" if s.axis() == Axis::Timeline && crate::photo_grid::go(s, ui, if id.starts_with("step.back") { -1 } else { 1 }, id.ends_with("Stepped")) => {}
        "step.back" => step(s, -1),
        "step.forward" => step(s, 1),
        "step.backFine" => step_fine(s, -1),
        "step.forwardFine" => step_fine(s, 1),
        "step.backStepped" => step(s, -(rate(s).nominal())),
        "step.forwardStepped" => step(s, rate(s).nominal()),
        "mark.in" => mark(s, ui, true),
        "mark.out" => mark(s, ui, false),
        "mark.soundIn" => mark_sound(s, ui, true),
        "mark.soundOut" => mark_sound(s, ui, false),
        "mark.clear" => {
            let a = s.axis();
            set_marks(s, ui, a, EditPhase::Once, None, None)
        }
        "mark.extent" => {
            if s.axis() == Axis::Source {
                let e = end(s);
                set_marks(s, ui, Axis::Source, EditPhase::Once, Some(Time::ZERO), Some(e))
            } else {
                let mut v: Vec<(Time, Time)> = s.sel.iter().filter_map(|o| s.extent(o)).collect();
                // what only follows the playhead was not chosen
                if v.is_empty() || s.clip_follows() {
                    v = under_playhead(s).map(|c| (c.start, c.end())).into_iter().collect();
                }
                match (v.iter().map(|x| x.0).min(), v.iter().map(|x| x.1).max()) {
                    (Some(a), Some(b)) => set_marks(s, ui, Axis::Timeline, EditPhase::Once, Some(a), Some(b)),
                    _ => ui.set_hint(s.no_target()),
                }
            }
        }
        "go.start" => jump(s, Time::ZERO),
        "go.end" => {
            let t = end(s) - rate(s).frame_dur();
            jump(s, t)
        }
        "go.in" => {
            if let Some(t) = marks(s, s.axis()).0 {
                jump(s, t)
            }
        }
        "go.out" => {
            if let Some(t) = marks(s, s.axis()).1 {
                let t = t - rate(s).frame_dur();
                jump(s, t)
            }
        }
        "go.back" | "go.forward" => {
            if !s.go_back(id == "go.forward") {
                ui.set_hint(tr("reason.no_place").text);
            }
        }
        "go.source" => {
            if let Some((m, t)) = source_of_target(s) {
                s.show_source(m);
                s.sel.replace(Obj::Media(m));
                s.held = true;
                s.app.engine.source.seek(t, false);
            }
        }
        "go.reveal" => {
            if let Some((m, _)) = source_of_target(s) {
                s.sel.replace(Obj::Media(m));
                s.held = true;
                super::media::reveal(s, ui, Obj::Media(m));
            }
        }
        "marker.next" | "marker.prev" => {
            let t = pb.position();
            let m = markers(s);
            let hit = if id == "marker.next" { m.into_iter().filter(|x| *x > t).min() } else { m.into_iter().filter(|x| *x < t).max() };
            match hit {
                Some(t) => jump(s, t),
                None => ui.set_hint(tr("reason.no_more_markers").text),
            }
        }
        "keyframe.next" | "keyframe.prev" => {
            let next = id == "keyframe.next";
            if !subject_keys(s, next) {
                match keyframe(s, next) {
                    Some(t) => {
                        s.push_back();
                        s.place_playhead(t, false)
                    }
                    None => ui.set_hint(tr("reason.no_keyframe").text),
                }
            }
        }
        // nothing selected, a clip or a parameter of one: the edits of its track (G-35); the clip that begins there is chosen (G.0)
        "selection.prev" | "selection.next" | "selection.first" | "selection.last" => {
            if !(s.sub.iter().all(|o| o.kind() == Kind::Param) && s.sel.iter().all(|o| o.kind() == Kind::Clip)) {
                return false;
            }
            let own = s.ids(Kind::Clip).first().and_then(|c| s.seq()?.find(*c)).map(|f| f.0.id);
            let (t, v) = (s.f.t, edits(s));
            let hit = match id {
                "selection.prev" => v.into_iter().filter(|x| *x < t).max(),
                "selection.next" => v.into_iter().filter(|x| *x > t).min(),
                "selection.first" => v.first().copied(),
                _ => v.last().copied(),
            };
            match hit {
                Some(t) => {
                    s.push_back();
                    s.place_playhead(t, false);
                    // on its track; where that has a gap, or nothing was selected: what is seen there
                    let t = s.f.t;
                    let c = own.and_then(|k| s.seq()?.track(k)?.at(t).map(|x| x.1.id)).or_else(|| if own.is_none() { s.clip_under_playhead().map(|c| c.id) } else { None });
                    if let Some(c) = c {
                        s.reach(c);
                    }
                    ui.relayout();
                }
                None => ui.set_hint(tr("reason.no_edit").text),
            }
        }
        _ => return false,
    }
    ui.repaint();
    true
}
