//! `title op=introduce`: the picture stands still, all but who is in it lose their colour, and their name comes beside them.
use super::*;
use pn_model::edit as ed;
use pn_model::{Interp, Keyframe};
use std::sync::Arc;

/// Seconds.
const LONG: f64 = 2.5;
/// How much closer the picture comes while it stands.
const CLOSER: f32 = 1.07;

/// Where somebody is in the picture, 0..1 of it: left, top, right, bottom.
pub(super) type Place = [f64; 4];

/// The recording that is seen at a time.
pub(super) fn seen(seq: &Sequence, at: Time) -> Option<ClipRef> {
    let solo = seq.video.iter().any(|t| t.solo);
    seq.video.iter().rev().filter(|t| !t.muted && (!solo || t.solo)).flat_map(|t| &t.clips).find(|c| c.enabled && c.contains(at) && c.kind == ClipKind::Media).cloned()
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let at = seq.rate.snap_down(a.time("at", app, &seq)?.unwrap_or_else(|| app.playhead(&seq)));
    let text = a.str("text").unwrap_or("Name").trim().to_string();
    ensure!(!text.is_empty(), "text: who it is (a second line: what they are)");
    let dur = a.dur("dur", seq.rate)?.unwrap_or(Time::from_secs(LONG));
    ensure!((0.5..=30.0).contains(&dur.secs()), "dur: from 0.5 to 30 seconds, not {:.2}", dur.secs());
    let x = match a.get("clip") {
        Some(_) => seq.clip(a.clip("clip", app, &seq)?).cloned(),
        None => seen(&seq, at),
    };
    let x = x.with_context(|| format!("no recording is seen at {}", tc(&seq, at)))?;
    super::comp::pictures(&seq, &[x.id])?;
    ensure!(x.kind == ClipKind::Media, "{} is no recording", cid(x.id));
    ensure!(x.contains(at), "{} is not in {} '{}', which lies from {} to {}", tc(&seq, at), cid(x.id), x.name, tc(&seq, x.start), tc(&seq, x.end()));
    let photo = p.media.get(&x.media).is_some_and(|m| m.info.is_still());
    let tl = format!("timeline:{}", seq.id);
    let f = |t: Time| format!("{}f", seq.rate.to_frame(t));
    let (o, info) = app.batch(a, "Introduction", || {
        let call = |tool: &str, mut v: Value| -> Result<Value> {
            ensure!(!(c.cancelled)(), "cancelled");
            v["timeline"] = json!(tl);
            Ok(app.call(c, tool, v)?.json)
        };
        // a photo stands still by itself: a part of it
        let still = if photo { part(app, seq.id, x.id, at, dur)? } else { frozen(&call("edit", json!({"op": "freeze", "clips": [cid(x.id)], "at": f(at), "dur": f(dur)}))?["clip"])? };
        let who = background(&call, still, &f(at))?;
        let now = app.project();
        let s = now.seq(seq.id).context("the timeline is gone")?;
        let y = s.clip(still).context("the picture is gone")?.clone();
        app.mutate(&Args::new(json!({}))?, "Introduction", |p| {
            let k = p.clip_mut(seq.id, still)?;
            let vs = schemas::clip_video();
            let (from, to) = (k.local_time(y.start), k.local_time(y.end()));
            let z = k.video.value(vs, "zoom", from);
            let key = |t: Time, m: f32| Keyframe { interp: Interp::Bezier, ease: [0.1, 0.6, 0.3, 1.0], ..Keyframe::vec(t, [z[0] * m, z[1] * m, 0.0, 0.0]) };
            k.video.set_keys(vs, "zoom", vec![key(from, 1.0), key(to, CLOSER)])
        })?;
        let begin = seq.rate.snap(y.start + Time::from_secs((y.dur.secs() * 0.1).min(0.2)));
        let t = call("title", json!({"op": "add", "text": text, "at": f(begin), "dur": f(y.end() - begin), "values": look(&seq, who)}))?;
        let mut o = json!({"picture": cid(still), "title": t["clip"], "found": who.is_some()});
        // (a head that is cut is where the light goes on)
        if y.start > x.start && !photo {
            call("transition", json!({"op": "set", "edits": [format!("clip:{still}.head")], "type": "flash", "dur": (y.dur.secs() * 0.2).min(0.32), "align": "center"}))?;
        }
        // (a rehearsal leaves no file)
        if a.bool("sound").unwrap_or(true) && a.bool("dry_run") != Some(true) {
            // (beside the sounds of transitions, not where the recording has none now)
            let track = app.mutate(&Args::new(json!({}))?, "Introduction", |p| {
                let free = |t: &&Arc<Track>| !t.locked && t.name == super::sounds::TRACK && t.clips.iter().all(|x| x.end() <= y.start || x.start >= y.start + Time::SECOND);
                let have = p.seq(seq.id).context("timeline")?.audio.iter().find(free).map(|t| t.id);
                let id = match have {
                    Some(t) => t,
                    None => ed::add_track(p, seq.id, TrackKind::Audio, None, super::sounds::TRACK)?,
                };
                Ok(p.seq(seq.id).context("timeline")?.track_label(id))
            })?;
            o["sound"] = call("sound_library", json!({"op": "add", "sound": "shutter", "at": f(y.start), "track": track.0}))?["clip"].clone()
        }
        Ok(o)
    })?;
    Ok(with(info, o).into())
}
fn frozen(v: &Value) -> Result<Id> {
    crate::id_of(v).context("nothing was frozen")
}
/// The part of a photo from a time on.
fn part(app: &App, seq: Id, clip: Id, at: Time, dur: Time) -> Result<Id> {
    app.mutate(&Args::new(json!({}))?, "Split", |p| {
        let x = p.clip_mut(seq, clip)?.clone();
        let mid = if at > x.start { ed::split_clip(p, seq, clip, at, false)? } else { clip };
        let end = at.max(x.start) + dur;
        if end < x.end() {
            ed::split_clip(p, seq, mid, end, false)?;
        }
        Ok(mid)
    })
    .map(|r| r.0)
}
/// Who or what is seen in a clip: a node of its grade works there alone. The answer of the search, where it is (shares of the picture), and what it is: people or things.
pub(super) fn subject(call: &dyn Fn(&str, Value) -> Result<Value>, clip: Id, at: &str, node: &Value) -> Result<Option<(Value, Place, &'static str)>> {
    let find = |v: Value| -> Result<Option<Value>> {
        match call("mask", with(json!({"op": "object", "clip": cid(clip), "at": at}), v)) {
            Ok(o) => Ok(Some(o)),
            Err(e) if format!("{e:#}").contains("cancelled") => Err(e),
            Err(_) => Ok(None),
        }
    };
    let of = |m: &Value| -> Option<Place> {
        let b = &m["bounds_at"];
        let v = ["x", "y", "w", "h"].map(|k| b[k].as_f64());
        let [Some(x), Some(y), Some(w), Some(h)] = v else { return None };
        (w > 0.02 && h > 0.02).then_some([x, y, x + w, y + h])
    };
    if let Some(o) = find(json!({"subject": "people", "target": node}))? {
        return Ok(o["masks"][0].as_object().and_then(|_| of(&o["masks"][0])).map(|b| (o, b, "people")));
    }
    let Some(o) = find(json!({"subject": "objects"}))? else { return Ok(None) };
    // the largest thing
    let largest = o["masks"].as_array().into_iter().flatten().max_by(|x, y| x["area"].as_f64().unwrap_or(0.0).total_cmp(&y["area"].as_f64().unwrap_or(0.0)));
    let Some((b, point)) = largest.and_then(|m| Some((of(m)?, m["point"].as_array()?.clone()))) else { return Ok(None) };
    Ok(find(json!({"subject": "objects", "target": node, "point": point}))?.map(|o| (o, b, "objects")))
}
/// What is not somebody has no colour and less light; where they are. None: nobody and nothing was found, and the whole picture has it.
fn background(call: &dyn Fn(&str, Value) -> Result<Value>, clip: Id, at: &str) -> Result<Option<Place>> {
    let node = call("grade_node", json!({"op": "add", "clip": cid(clip), "label": "Background"}))?["address"].clone();
    let found = subject(call, clip, at, &node)?;
    let values = if found.is_some() { json!({"saturation": -100, "exposure": -1.3}) } else { json!({"saturation": -70, "exposure": -0.8}) };
    call("param_set", json!({"target": node, "values": values}))?;
    let Some((o, b, _)) = found else { return Ok(None) };
    for w in o["windows"].as_array().into_iter().flatten() {
        call("grade_node", json!({"op": "window_set", "window": w, "invert": true}))?;
    }
    Ok(Some(b))
}
/// How the name looks: on the side where there is room.
fn look(seq: &Sequence, who: Option<Place>) -> Value {
    let wide = seq.width > seq.height;
    let common = json!({"weight": 800, "shadow": true, "shadow_blur": 18, "line": true, "line_color": "#ffc400", "line_width": 6, "second_size": 45, "second_weight": 500, "anim_in_dur": 0.45, "anim_out": "fade", "anim_out_dur": 0.2});
    let (left, right) = who.map_or((0.0, 1.0), |b| (b[0], 1.0 - b[2]));
    let room = left.max(right);
    with(
        common,
        match who {
            Some(_) if wide && room >= 0.28 => {
                let (side, x, anim) = if right >= left { ("right", 0.94, "slide_left") } else { ("left", 0.06, "slide_right") };
                json!({"size": 110, "align": side, "valign": "middle", "position": [x, 0.5], "max_width": (room - 0.08).max(0.25), "anim_in": anim})
            }
            // over their heads, or at their feet
            Some(b) if !wide && b[1] > 0.24 => json!({"size": 110, "align": "center", "valign": "middle", "position": [0.5, (b[1] * 0.55).max(0.13)], "max_width": 0.9, "anim_in": "rise"}),
            _ if wide => json!({"size": 96, "align": "left", "valign": "bottom", "position": [0.06, 0.9], "max_width": 0.8, "anim_in": "slide_right"}),
            _ => json!({"size": 110, "align": "center", "valign": "bottom", "position": [0.5, 0.8], "max_width": 0.9, "anim_in": "rise"}),
        },
    )
}
