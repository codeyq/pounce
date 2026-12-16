//! Ripples (G-97): the caller chooses which tracks follow (`ripple_tracks`) and is told what moved and what stayed. The rule itself is the
//! model's (`pn_model::edit::ripple`): on a track that is not the edit's own nothing is ever cut or shortened.
use crate::Args;
use pn_base::*;
use pn_model::edit::{RippleOptions, RippleReport, RippleTracks, rippling};
use pn_model::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

/// The argument of every command that can ripple.
pub(crate) fn arg() -> Value {
    json!({"type": "string", "enum": ["sync", "same", "all"], "description": "Tracks that follow when time is added or removed: sync (default) = those with sync lock; same = only the edited clips' own; all. Music, narration and whatever else spans the edit point stay as they are; a track that has no room stays and is named in ripple.stayed."})
}
/// Runs an edit with the tracks the caller asked for.
pub(crate) fn scoped<R>(a: &Args, p: &mut Project, f: impl FnOnce(&mut Project) -> Result<R>) -> Result<(R, RippleReport)> {
    let tracks = match a.str("ripple_tracks") {
        Some("same") => RippleTracks::Only(vec![]),
        Some("all") => RippleTracks::All,
        _ => RippleTracks::Locked,
    };
    rippling(RippleOptions { tracks }, || pn_model::edit::gapless::whole(p, f))
}
/// Commands that close or open time; a gap that was asked for is not one that is left behind.
fn ripples(a: &Args) -> bool {
    matches!(a.op(), "ripple_delete" | "extract" | "close_gap" | "close_all_gaps" | "ripple") || a.bool("ripple") == Some(true) || a.op() == "extend" && a.str("mode") == Some("ripple")
}
/// `ripple: {moved: [{track, by, clips}], stayed: [tracks], captions: {shortened, removed}, black: [...], out_of_sync: [...]}` in the result; `by` can be written into an
/// argument as it stands. Black and lost sync that were not there before are warned about, with the place, the length and what closes them.
pub(crate) fn tell(a: &Args, info: &mut Value, r: &RippleReport, before: &Project, after: &Project) {
    let captions = !r.shortened.is_empty() || !r.gone.is_empty();
    let none = r.moved.is_empty() && r.stayed.is_empty() && !captions && r.layers.is_empty();
    if none && !ripples(a) {
        return left_apart(a, info, before, after);
    }
    // (a track that an edit moved lies in a timeline that it changed: the others are looked at, and read, only when it is not there)
    let home = |id: Id| after.sequences.changed(&before.sequences).find(|s| s.track(id).is_some()).or_else(|| after.sequences.having_id(id).chain(before.sequences.having_id(id)).find(|s| s.track(id).is_some()));
    let label = |id: Id| home(id).map_or(String::new(), |s| s.track_label(id));
    let by = |id: Id, t: Time| home(id).map_or(json!(t.secs()), |s| json!(format!("{:+}f", s.rate.to_frame_round(t))));
    let moved: Vec<Value> = r.moved.iter().map(|m| json!({"track": label(m.track), "by": by(m.track, m.by), "clips": m.clips})).collect();
    let stayed: Vec<String> = r.stayed.iter().map(|id| label(*id)).collect();
    if !stayed.is_empty() {
        crate::warn(info, Some(format!("{} did not follow the ripple (no room, locked, or linked to what stays)", stayed.join(", "))))
    }
    if !r.layers.is_empty() {
        let cut: Vec<String> = r.layers.iter().map(|id| label(*id)).collect();
        crate::warn(info, Some(format!("{}: layers of what was edited lost the same time, so that they stay with their track", cut.join(", "))))
    }
    let mut o = json!({"moved": moved, "stayed": stayed});
    if captions {
        // (what they said in time that closed, G-97 h)
        o["captions"] = json!({"shortened": r.shortened.len(), "removed": r.gone.len()});
    }
    let (mut black, mut sync) = (vec![], vec![]);
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let Some(was) = before.sequences.get(id).filter(|w| !std::sync::Arc::ptr_eq(w, s)) else { continue };
        if a.op() != "insert_gap" {
            black.extend(new_black(was, s, after).into_iter().map(|x| x.tell(s, after, info)));
        }
        sync.extend(lost_sync(was, s));
    }
    if !sync.is_empty() {
        let first = &sync[0];
        let more = if sync.len() > 1 { format!(" (and {} more, see ripple.out_of_sync)", sync.len() - 1) } else { String::new() };
        let w = format!(
            "{} on {} is now {} out of sync with {} on {}{more}: make room on {} (trim or remove what is in the way) and repeat, or bring it back with edit(op=move, clips=[\"{}\"], dt=\"{}\", linked=false)",
            first.sound, first.on, first.by.trim_start_matches('+'), first.picture, first.of, first.on, first.sound, first.back
        );
        crate::warn(info, Some(w));
        o["out_of_sync"] = json!(sync.iter().take(24).map(|x| json!({"clip": x.sound, "track": x.on, "with": x.picture, "by": x.by})).collect::<Vec<_>>());
    }
    if !black.is_empty() {
        o["black"] = json!(black);
    }
    if none && o["black"].is_null() && o["out_of_sync"].is_null() {
        return;
    }
    info["ripple"] = o
}
/// The same of an edit that opens and closes no time, and what an edit of one clip alone (linked=false) has left to itself.
fn left_apart(a: &Args, info: &mut Value, before: &Project, after: &Project) {
    let (mut apart, mut alone) = (vec![], vec![]);
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let Some(was) = before.sequences.get(id).filter(|w| !std::sync::Arc::ptr_eq(w, s)) else { continue };
        apart.extend(lost_sync(was, s));
        if a.bool("linked") == Some(false) {
            alone.extend(left_alone(was, s))
        }
    }
    if let Some(x) = apart.first() {
        let more = if apart.len() > 1 { format!(" (and {} more, see out_of_sync)", apart.len() - 1) } else { String::new() };
        crate::warn(info, Some(format!("{} on {} is now {} out of sync with {} on {}{more}", x.sound, x.on, x.by.trim_start_matches('+'), x.picture, x.of)));
        info["out_of_sync"] = json!(apart.iter().take(24).map(|x| json!({"clip": x.sound, "track": x.on, "with": x.picture, "by": x.by})).collect::<Vec<_>>());
    }
    if !alone.is_empty() {
        info["left_alone"] = json!(alone.iter().take(24).map(|(c, on, of, why)| json!({"clip": format!("clip:{c}"), "track": on, "of": format!("clip:{of}"), "why": why})).collect::<Vec<_>>());
    }
}
/// Linked clips that are as they were while the other one was removed or runs otherwise: clip, its track, the other one, what became of it.
fn left_alone(was: &Sequence, s: &Sequence) -> Vec<(Id, String, Id, &'static str)> {
    let runs = |c: &Clip| (c.speed.to_bits(), c.reverse, c.freeze, c.remap.clone());
    let what = |c: &Clip| match s.clip(c.id) {
        None => Some("it was removed"),
        Some(x) if runs(x) != runs(c) => Some("it runs at another speed"),
        _ => None,
    };
    let mut gone: HashMap<Id, (Id, &'static str)> = HashMap::new();
    for c in was.tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0) {
        if let Some(why) = what(c) {
            gone.entry(c.link).or_insert((c.id, why));
        }
    }
    let on = |c: &Clip| was.find(c.id).map_or(String::new(), |f| was.track_label(f.0.id));
    let stays = was.tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0 && what(c).is_none());
    stays.filter_map(|c| gone.get(&c.link).map(|(of, why)| (c.id, on(c), *of, *why))).collect()
}
/// Time in which no picture shows, between what ends at `from` and what begins at `to`.
struct Black {
    from: Time,
    to: Time,
    left: Id,
    right: Id,
}
impl Black {
    fn tell(&self, s: &Sequence, p: &Project, info: &mut Value) -> Value {
        let f = |t: Time| s.rate.to_frame_round(t);
        let (x, y) = (f(self.from), f(self.to));
        let d = self.to - self.from;
        let mut how = vec![];
        if s.clip(self.left).is_some_and(|c| pn_model::edit::handle_tail(p, c) >= d) {
            how.push(format!("trim(op=resize, clip=\"clip:{}\", edge=tail, to=\"{y}f\", linked=false) lets the shot before go on", self.left))
        }
        if s.clip(self.right).is_some_and(|c| pn_model::edit::handle_head(p, c) >= d) {
            how.push(format!("trim(op=resize, clip=\"clip:{}\", edge=head, to=\"{x}f\", linked=false) begins the next one earlier", self.right))
        }
        if how.is_empty() {
            how.push("remove or trim the sound that keeps the picture from closing up, and repeat".into())
        }
        crate::warn(info, Some(format!("black remains at [{x}..{y}), {} frames from {}: {}", y - x, crate::tc(s, self.from), how.join("; or "))));
        json!({"from_f": x, "to_f": y, "frames": y - x, "before": format!("clip:{}", self.right), "after": format!("clip:{}", self.left)})
    }
}
/// Spans without any picture, from the first frame to the last clip of the picture.
fn black(s: &Sequence) -> Vec<(Time, Time)> {
    let mut v: Vec<(Time, Time)> = s.video.iter().flat_map(|t| t.clips.iter()).filter(|c| c.enabled).map(|c| (c.start, c.end())).collect();
    v.sort();
    let (mut at, mut out) = (Time::ZERO, vec![]);
    for (a, b) in v {
        if a > at {
            out.push((at, a))
        }
        at = at.max(b)
    }
    out
}
/// Black that the neighbours did not have between them before.
fn new_black(was: &Sequence, s: &Sequence, _p: &Project) -> Vec<Black> {
    let old = black(was);
    let pictures = |s: &Sequence| s.video.iter().flat_map(|t| t.clips.iter().cloned()).collect::<Vec<_>>();
    let now = pictures(s);
    let mut out = vec![];
    for (from, to) in black(s) {
        let left = now.iter().find(|c| c.end() == from).map_or(0, |c| c.id);
        let Some(right) = now.iter().find(|c| c.start == to).map(|c| c.id) else { continue };
        let end = was.clip(left).map_or(Time::ZERO, |c| c.end());
        // between the same two, where both were there
        let before: i64 = was.clip(right).map_or(0, |r| old.iter().map(|(a, b)| (b.0.min(r.start.0) - a.0.max(end.0)).max(0)).sum());
        if (to - from).0 > before {
            out.push(Black { from, to, left, right })
        }
    }
    out
}
struct Lost {
    sound: String,
    on: String,
    picture: String,
    of: String,
    by: String,
    back: String,
}
/// Where the content of a clip would begin on the timeline: trims do not change it, moves do.
fn origin(c: &Clip) -> f64 {
    let plain = c.kind == ClipKind::Media && c.remap.is_empty() && !c.reverse && !c.freeze && c.speed > 0.0;
    c.start.secs() - if plain { c.src_in.secs() / c.speed } else { 0.0 }
}
/// Links of clips that are other objects now than they were in the same place. The two of any other link are as they were: they cannot have moved apart.
fn changed_links(was: &Sequence, s: &Sequence) -> Vec<Id> {
    let mut out = vec![];
    for t in s.tracks() {
        let old = was.track(t.id);
        if !crate::keyed::whole() && old.is_some_and(|o| Arc::ptr_eq(o, t)) {
            continue;
        }
        for (i, c) in t.clips.iter().enumerate() {
            // (what is in the same place, with the same content in it, has not moved)
            let there = old.and_then(|o| o.clips.get(i)).filter(|_| !crate::keyed::whole());
            if !there.is_some_and(|x| Arc::ptr_eq(x, c) || (x.id == c.id && x.link == c.link && x.speed == c.speed && origin(x) == origin(c))) && c.link != 0 {
                out.push(c.link);
            }
        }
    }
    // (few nearly always; looked up by halving)
    out.sort_unstable();
    out.dedup();
    out
}
/// Linked sound that has moved against its picture.
fn lost_sync(was: &Sequence, s: &Sequence) -> Vec<Lost> {
    let links = changed_links(was, s);
    if links.is_empty() {
        return vec![];
    }
    let of_these = |id: &Id| links.binary_search(id).is_ok();
    let frame = s.rate.frame_dur().secs();
    let mut out = vec![];
    let mut sound: HashMap<Id, Vec<(&TrackRef, &ClipRef)>> = HashMap::new();
    for t in &s.audio {
        t.clips.iter().filter(|c| c.link != 0 && of_these(&c.link)).for_each(|c| sound.entry(c.link).or_default().push((t, c)));
    }
    let pictures = || s.video.iter().flat_map(|t| t.clips.iter().map(move |c| (t, c))).filter(|x| x.1.link != 0 && of_these(&x.1.link));
    let mut need: Vec<Id> = pictures().map(|x| x.1.id).chain(sound.values().flatten().map(|x| x.1.id)).collect();
    need.sort_unstable();
    let old: HashMap<Id, &ClipRef> = was.tracks().flat_map(|t| &t.clips).filter(|c| c.link != 0 && need.binary_search(&c.id).is_ok()).map(|c| (c.id, c)).collect();
    for (t, p) in pictures() {
        for (u, c) in sound.get(&p.link).into_iter().flatten() {
            let (Some(p0), Some(c0)) = (old.get(&p.id), old.get(&c.id)) else { continue };
            if p0.link != c0.link || p0.speed != p.speed || c0.speed != c.speed {
                continue;
            }
            let d = (origin(c) - origin(p)) - (origin(c0) - origin(p0));
            if d.abs() > 0.5 * frame {
                let n = (d / frame).round() as i64;
                out.push(Lost { sound: format!("clip:{}", c.id), on: s.track_label(u.id), picture: format!("clip:{}", p.id), of: s.track_label(t.id), by: format!("{n:+}f"), back: format!("{:+}f", -n) })
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::*;
    /// Selected kit: two shots on V1, music across both on A1.
    fn kit() -> Arc<App> {
        let mut p = Project::default();
        let r = FrameRate::new(25, 1);
        let info = |video: bool| MediaInfo {
            duration: Time::SECOND * 60,
            video: if video { vec![VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1500, duration: Time::SECOND * 60, par: 1.0, ..Default::default() }] } else { vec![] },
            audio: if video { vec![] } else { vec![AudioStream { sample_rate: 48000, channels: 2, duration: Time::SECOND * 60, ..Default::default() }] },
            ..Default::default()
        };
        let v = p.add_media(MediaItem { name: "v".into(), path: "/v".into(), offline: true, info: info(true), ..Default::default() });
        let m = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), offline: true, info: info(false), ..Default::default() });
        let clip = |p: &mut Project, media, a, b| Arc::new(Clip { id: p.new_id(), media, start: r.from_frame(a), dur: r.from_frame(b - a), src_in: Time::SECOND, ..Default::default() });
        let (a, b, c) = (clip(&mut p, v, 0, 50), clip(&mut p, v, 50, 100), clip(&mut p, m, 0, 200));
        let (tv, ta) = (p.new_id(), p.new_id());
        let id = p.add_sequence(Sequence {
            rate: r,
            width: 64,
            height: 64,
            video: vec![Arc::new(Track { id: tv, clips: vec![a, b], ..Default::default() })],
            audio: vec![Arc::new(Track { id: ta, kind: TrackKind::Audio, clips: vec![c], ..Default::default() })],
            ..Default::default()
        });
        p.active_sequence = id;
        let app = App::new(Engine::new());
        app.engine.doc.reset(p);
        app
    }
    /// G-97: the bed is the same clip, byte for byte, whatever happens to the picture above it, each time in one step of history.
    #[test]
    fn music_is_never_cut() {
        let r = FrameRate::new(25, 1);
        let app = kit();
        let s = app.project().active().cloned().unwrap();
        let (one, two, music) = (s.video[0].clips[0].id, s.video[0].clips[1].id, s.audio[0].clips[0].clone());
        let media = s.video[0].clips[0].media;
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        let c = format!("clip:{one}");
        for (tool, a, start) in [
            ("trim", json!({"op": "ripple", "clip": c, "edge": "tail", "delta": "-10f"}), 40),
            ("trim", json!({"op": "to_playhead", "clips": [c], "edge": "tail", "at": "30f", "ripple": true}), 30),
            ("edit", json!({"op": "ripple_delete", "clips": [c]}), 0),
            ("edit", json!({"op": "extract", "from": "10f", "to": "20f", "tracks": ["V1"]}), 40),
            ("place", json!({"source": {"media": format!("media:{media}"), "in": "0f", "out": "25f"}, "mode": "insert", "at": "50f", "track": "V1"}), 75),
            ("speed", json!({"op": "set", "clips": [c], "speed": 2}), 25),
        ] {
            let o = call(tool, a.clone());
            let q = app.project().active().cloned().unwrap();
            assert_eq!(q.audio[0].clips, [music.clone()], "{tool} {a}");
            assert_eq!(q.clip(two).unwrap().start, r.from_frame(start), "{tool} {a}: {o}");
            // of the clip in which the time was, the part behind it moves too
            let clips = 1 + (a["op"] == "extract") as usize;
            assert_eq!(o["ripple"]["moved"], json!([{"track": "V1", "by": format!("{:+}f", start - 50), "clips": clips}]), "{tool} {a}: {o}");
            // rehearsed, it says the same
            app.engine.doc.undo();
            assert_eq!(app.project().active().unwrap().clip(two).unwrap().start, r.from_frame(50), "one step");
            let mut dry = a.clone();
            dry["dry_run"] = json!(true);
            assert_eq!(call(tool, dry)["ripple"], o["ripple"], "{tool} {a}");
        }
    }
    /// What lies behind the bed moves with a ripple it has room for, and stays, named, with a larger one.
    #[test]
    fn a_track_without_room_is_named() {
        let app = kit();
        let r = FrameRate::new(25, 1);
        let s = app.project().active().cloned().unwrap();
        let mut p = (*app.project()).clone();
        let t = s.audio[0].id;
        let bed = s.audio[0].clips[0].clone();
        let sting = Clip { id: p.new_id(), media: bed.media, start: r.from_frame(250), dur: r.from_frame(25), ..Default::default() };
        let id = sting.id;
        p.track_mut(s.id, t).unwrap().clips.push(Arc::new(sting));
        app.engine.doc.reset(p);
        let c = format!("clip:{}", s.video[0].clips[0].id);
        let trim = |how: Value, d: &str| {
            let mut a = json!({"op": "ripple", "clip": c, "edge": "tail", "delta": d});
            a.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
            app.call(&Ctx::none(), "trim", a).unwrap().json
        };
        let at = || app.project().active().unwrap().clip(id).unwrap().start;
        // the bed ends at 200, the sting begins at 250: 25 frames fit, the 49 of a long trim too, 60 do not
        let o = trim(json!({}), "-25f");
        assert_eq!((at(), o["ripple"]["stayed"].as_array().unwrap().len()), (r.from_frame(225), 0), "{o}");
        assert!(o["ripple"]["moved"].as_array().unwrap().contains(&json!({"track": "A1", "by": "-25f", "clips": 1})) && o["warnings"].is_null(), "{o}");
        app.engine.doc.undo();
        // only the picture: the sting does not move, and that is what was asked for
        let o = trim(json!({"ripple_tracks": "same"}), "-25f");
        assert!(at() == r.from_frame(250) && o["ripple"]["stayed"] == json!([]) && o["warnings"].is_null(), "{o}");
        app.engine.doc.undo();
        // the gap is made smaller than the ripple
        app.call(&Ctx::none(), "edit", json!({"op": "move", "clips": [format!("clip:{id}")], "to": "210f"})).unwrap();
        let o = trim(json!({}), "-25f");
        assert_eq!((at(), &o["ripple"]["stayed"]), (r.from_frame(210), &json!(["A1"])), "{o}");
        assert!(o["warnings"][0].as_str().unwrap().contains("A1 did not follow"), "{o}");
        assert_eq!(app.project().active().unwrap().audio[0].clips[0], bed);
        // without sync lock it stays by itself; "all" takes it along where it can
        app.engine.doc.undo();
        app.engine.doc.undo();
        app.call(&Ctx::none(), "track", json!({"op": "set", "track": "A1", "values": {"sync_lock": false}})).unwrap();
        trim(json!({}), "-25f");
        assert_eq!(at(), r.from_frame(250));
        app.engine.doc.undo();
        trim(json!({"ripple_tracks": "all"}), "-25f");
        assert_eq!((at(), app.project().active().unwrap().audio[0].sync_lock), (r.from_frame(225), false));
    }
    /// Three shots of 100 frames with linked sound; the sound of the third leads by 15 frames (a J cut).
    fn j_cut() -> (Arc<App>, [Id; 3], [Id; 3]) {
        let r = FrameRate::new(25, 1);
        let mut p = Project::default();
        let dur = Time::SECOND * 60;
        let info = MediaInfo {
            duration: dur,
            video: vec![VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1500, duration: dur, par: 1.0, ..Default::default() }],
            audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: dur, ..Default::default() }],
            ..Default::default()
        };
        let m = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), offline: true, info, ..Default::default() });
        let links = [p.new_id(), p.new_id(), p.new_id()];
        let mut clip = |a: i64, b: i64, link, lead: i64| {
            let id = p.new_id();
            Arc::new(Clip { id, media: m, name: "c".into(), start: r.from_frame(a - lead), dur: r.from_frame(b - a + lead), src_in: Time::SECOND * 10 - r.from_frame(lead), link, ..Default::default() })
        };
        let [l1, l2, l3] = links;
        let v = [clip(0, 100, l1, 0), clip(100, 215, l2, 0), clip(215, 315, l3, 0)];
        // the second's sound ends where the third's begins
        let mut s2 = clip(100, 215, l2, 0);
        Arc::make_mut(&mut s2).dur = r.from_frame(100);
        let a = [clip(0, 100, l1, 0), s2, clip(215, 315, l3, 15)];
        let (vi, ai) = (v.clone().map(|c| c.id), a.clone().map(|c| c.id));
        let (tv, ta) = (p.new_id(), p.new_id());
        let id = p.add_sequence(Sequence {
            rate: r,
            width: 64,
            height: 64,
            video: vec![Arc::new(Track { id: tv, clips: v.to_vec(), ..Default::default() })],
            audio: vec![Arc::new(Track { id: ta, kind: TrackKind::Audio, clips: a.to_vec(), ..Default::default() })],
            ..Default::default()
        });
        p.active_sequence = id;
        let app = App::new(Engine::new());
        app.engine.doc.reset(p);
        (app, vi, ai)
    }
    /// N5 of  a ripple that leaves black says where, how long, and which call closes it; that call does.
    #[test]
    fn black_and_lost_sync_are_told() {
        for how in [json!({}), json!({"ripple_tracks": "same"})] {
            let (app, v, _) = j_cut();
            let mut a = json!({"op": "ripple_delete", "clips": [format!("clip:{}", v[1])]});
            a.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
            let run = |tool: &str, a: &Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
            let mut dry = a.clone();
            dry["dry_run"] = json!(true);
            let d = run("edit", &dry);
            let o = run("edit", &a);
            assert_eq!(d["ripple"], o["ripple"], "rehearsed, it says the same");
            assert_eq!(o["ripple"]["black"], json!([{"from_f": 100, "to_f": 115, "frames": 15, "before": format!("clip:{}", v[2]), "after": format!("clip:{}", v[0])}]), "{o}");
            let w = o["warnings"].as_array().unwrap().iter().find_map(|w| w.as_str().filter(|w| w.contains("black remains at [100..115), 15 frames"))).unwrap_or_else(|| panic!("{o}"));
            assert!(w.contains(&format!("trim(op=resize, clip=\"clip:{}\", edge=tail, to=\"115f\", linked=false)", v[0])), "{w}");
            run("trim", &json!({"op": "resize", "clip": format!("clip:{}", v[0]), "edge": "tail", "to": "115f", "linked": false}));
            assert!(super::black(app.project().active().unwrap()).is_empty());
            // a gap that was there before is not new
            let (app, v, _) = j_cut();
            app.call(&Ctx::none(), "edit", json!({"op": "delete", "clips": [format!("clip:{}", v[0])]})).unwrap();
            let o = app.call(&Ctx::none(), "trim", json!({"op": "ripple", "clip": format!("clip:{}", v[2]), "edge": "tail", "delta": "-10f"})).unwrap().json;
            assert!(o["ripple"]["black"].is_null(), "{o}");
        }
        // sound that cannot follow: the picture goes on alone, and both are named
        let (app, v, s) = j_cut();
        let mut p = (*app.project()).clone();
        let q = p.active().unwrap().clone();
        let r = q.rate;
        // the second's sound goes on under the third, on a track of its own with no room in front of the third's
        let t = p.new_id();
        let bed = Clip { id: p.new_id(), media: q.video[0].clips[0].media, start: r.from_frame(0), dur: r.from_frame(215), ..Default::default() };
        let mut third = (**q.clip(s[2]).unwrap()).clone();
        third.start = r.from_frame(215);
        third.dur = r.from_frame(100);
        let sq = p.seq_mut(q.id).unwrap();
        Arc::make_mut(&mut sq.audio[0]).clips.retain(|c| c.id != s[2]);
        sq.audio.push(Arc::new(Track { id: t, kind: TrackKind::Audio, clips: vec![Arc::new(bed), Arc::new(third)], ..Default::default() }));
        app.engine.doc.reset(p);
        let o = app.call(&Ctx::none(), "trim", json!({"op": "ripple", "clip": format!("clip:{}", v[1]), "edge": "tail", "delta": "-40f", "linked": false})).unwrap().json;
        let after = app.project().active().unwrap().clone();
        let moved = r.to_frame_round(after.clip(v[2]).unwrap().start) - 215;
        let heard = r.to_frame_round(after.clip(s[2]).unwrap().start) - 215;
        if moved != heard {
            let l = &o["ripple"]["out_of_sync"][0];
            assert_eq!((l["clip"].clone(), l["by"].clone()), (json!(format!("clip:{}", s[2])), json!(format!("{:+}f", heard - moved))), "{o}");
            assert!(o["warnings"].to_string().contains("out of sync"), "{o}");
        } else {
            assert!(o["ripple"]["out_of_sync"].is_null(), "{o}");
        }
        assert!(moved != 0 || o["warnings"].is_array(), "{o}");
    }

    /// What has moved apart is the same, whether only links of changed clips are looked at or all.
    #[test]
    fn what_moved_apart_is_the_same() {
        use crate::keyed::tests::{kit, muddled, twice};
        let p = kit(40);
        let (w, sid) = (p.active().unwrap().clone(), p.active_sequence);
        let mut found = 0;
        for seed in 0..600 {
            let q = muddled(&p, seed);
            let s = q.sequences[&sid].clone();
            let (a, b) = twice(|| super::lost_sync(&w, &s).iter().map(|x| format!("{} {} {} {}", x.sound, x.picture, x.by, x.back)).collect::<Vec<_>>());
            assert_eq!(a, b, "{seed}");
            found += a.len();
        }
        assert!(found > 20, "the edits move sound from its picture: {found}");
    }
}
