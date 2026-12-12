//! Somebody or something of a clip by itself, in front of the rest: what lies below is seen around it (`mask op=cut_out`), words come between (`title op=behind`), a photo has depth
//! (`pan_zoom op=depth`).
use super::dolly::{Lies, lies};
use super::*;
use crate::tools::introduce::{Place, subject};
use pn_model::edit as ed;
use pn_model::{Interp, Keyframe};

/// Seconds of words when nobody says how many; of a clip that is not longer all of it.
const WORDS: f64 = 6.0;
const ALL: f64 = 10.0;
/// How much a photo grows, and how much more what is in front.
const GROWS: f64 = 1.06;
const MORE: f64 = 1.1;

/// Of the outline: less than the first is nothing, more than the second all.
const SURE: [f64; 2] = [0.3, 0.92];

/// What is asked of other commands.
type Call<'a> = dyn Fn(&str, Value) -> Result<Value> + 'a;

/// Commands of a timeline, until somebody stops them.
fn caller<'a>(app: &'a App, c: &'a Ctx, seq: &Sequence) -> impl Fn(&str, Value) -> Result<Value> + use<'a> {
    let tl = format!("timeline:{}", seq.id);
    move |tool, mut v| {
        ensure!(!(c.cancelled)(), "cancelled");
        v["timeline"] = json!(tl);
        Ok(app.call(c, tool, v)?.json)
    }
}
/// The track over one, where nothing lies from here to there; a new one where there is none.
fn above(p: &mut Project, seq: Id, track: Id, from: Time, to: Time) -> Result<Id> {
    let s = p.seq(seq).context("timeline")?;
    let i = s.video.iter().position(|t| t.id == track).context("no video track")?;
    let free = |t: &&Arc<Track>| !s.fixed(t) && !t.muted && t.clips.iter().all(|x| x.end() <= from || x.start >= to);
    match s.video.get(i + 1).filter(free).map(|t| t.id) {
        Some(t) => Ok(t),
        None => ed::add_track(p, seq, TrackKind::Video, Some(i + 1), ""),
    }
}
/// The picture of a clip once more, from here to there, so many free tracks above it; and these tracks, the lowest first.
fn again(p: &mut Project, seq: Id, clip: Id, from: Time, to: Time, n: usize) -> Result<(Id, Vec<Id>)> {
    let place = |p: &Project, id: Id| p.seq(seq).and_then(|s| s.video.iter().position(|t| t.id == id || t.index_of(id).is_some())).context("no video track");
    let mut track = p.seq(seq).context("timeline")?.video[place(p, clip)?].id;
    let mut tracks = vec![];
    for _ in 0..n {
        track = above(p, seq, track, from, to)?;
        tracks.push(track)
    }
    let d = place(p, track)? as i32 - place(p, clip)? as i32;
    // (what is outside of the part is not laid over what is there)
    let x = p.clip_mut(seq, clip)?.clone();
    let mut id = *ed::move_clips(p, seq, &[clip], Time::ZERO, d, ed::PlaceMode::Overwrite, true, false)?.first().context("nothing was copied")?;
    let mut gone = vec![];
    if from > x.start {
        gone.push(id);
        id = ed::split_clip(p, seq, id, from, false)?
    }
    if to < x.end() {
        gone.push(ed::split_clip(p, seq, id, to, false)?)
    }
    if !gone.is_empty() {
        ed::remove_clips(p, seq, &gone, false, false)?
    }
    let k = p.clip_mut(seq, id)?;
    (k.head, k.tail) = (None, None);
    Ok((id, tracks))
}
/// Nothing is seen of a clip but who or what is in it. Where that is, shares of its picture, and which of the two it is.
fn cut(call: &Call, clip: Id, name: &str, at: &str) -> Result<(Place, &'static str)> {
    let node = call("grade_node", json!({"op": "add", "clip": cid(clip), "label": "Cutout"}))?["address"].clone();
    let (o, place, which) = subject(call, clip, at, &node)?.with_context(|| format!("nobody and nothing stands out in '{name}'"))?;
    // what may be a part of it and may be not is none: no shadow of the background goes along
    for w in o["windows"].as_array().into_iter().flatten() {
        call("param_set", json!({"target": w, "values": {"matte_clip": SURE}}))?;
    }
    call("grade_node", json!({"op": "alpha_out", "clip": cid(clip), "node": node}))?;
    Ok((place, which))
}
fn frame(seq: &Sequence, t: Time) -> String {
    format!("{}f", seq.rate.to_frame(t))
}
fn bounds(b: &Place) -> Value {
    json!({"x": round(b[0], 4), "y": round(b[1], 4), "w": round(b[2] - b[0], 4), "h": round(b[3] - b[1], 4)})
}
/// `mask op=cut_out`.
pub(super) fn cut_out(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let x = seq.clip(a.clip("clip", app, &seq)?).cloned().context("no such clip")?;
    super::super::comp::pictures(&seq, &[x.id])?;
    ensure!(x.kind == ClipKind::Media, "'{}' is no recording and no photo", x.name);
    let at = a.time("at", app, &seq)?.unwrap_or_else(|| app.playhead(&seq));
    let at = if x.contains(at) { at } else { x.start };
    // over nothing it would stand in the dark: it stands over itself
    let i = seq.video.iter().position(|t| t.index_of(x.id).is_some()).context("no video track")?;
    let below = seq.video[..i].iter().filter(|t| !t.muted).flat_map(|t| &t.clips).any(|y| y.enabled && y.start < x.end() && y.end() > x.start);
    let copy = a.bool("above").unwrap_or(!below);
    let edge = a.f64("edge").filter(|e| *e > 0.0);
    let call = caller(app, c, &seq);
    let (o, info) = app.batch(a, "Cut out subject", || {
        let id = if copy { app.mutate(&Args::new(json!({}))?, "Cut out subject", |p| again(p, seq.id, x.id, x.start, x.end(), 1))?.0.0 } else { x.id };
        let (b, which) = cut(&call, id, &x.name, &frame(&seq, at))?;
        // an edge around it, as a sticker has
        if let Some(wide) = edge {
            call("fx", json!({"op": "add", "clip": cid(id), "type": "border", "values": {"width": wide, "color": a.get("color").cloned().unwrap_or(json!("#ffffff"))}}))?;
            call("fx", json!({"op": "add", "clip": cid(id), "type": "drop_shadow"}))?;
        }
        Ok(json!({"clip": cid(id), "of": cid(x.id), "subject": which, "bounds": bounds(&b)}))
    })?;
    Ok(with(info, o).into())
}
/// How large words are that reach from one side to the other, and where: at somebody's head and shoulders.
fn look(seq: &Sequence, text: &str, who: [f64; 2]) -> Value {
    let (w, h) = (seq.width.max(1) as f64, seq.height.max(1) as f64);
    let wide = text.lines().map(|l| l.chars().map(|c| if (c as u32) < 0x2e80 { 0.66 } else { 1.0 }).sum::<f64>()).fold(1.0, f64::max);
    let size = (0.84 * w / w.min(h) * 1080.0 / wide).clamp(70.0, 480.0);
    let y = (who[0] + 0.2 * (who[1] - who[0])).clamp(0.22, 0.62);
    json!({"size": size.round(), "weight": 900, "color": "#ffffff", "align": "center", "valign": "middle", "position": [0.5, round(y, 3)], "max_width": 0.98, "anim_in": "fade", "anim_out": "fade"})
}
/// `title op=behind`.
pub(crate) fn behind(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let text = a.str("text").unwrap_or("TITLE").trim().to_string();
    ensure!(!text.is_empty(), "text: the words");
    let at = a.time("at", app, &seq)?.unwrap_or_else(|| app.playhead(&seq));
    let x = match a.get("clip") {
        Some(_) => seq.clip(a.clip("clip", app, &seq)?).cloned(),
        None => crate::tools::introduce::seen(&seq, at),
    };
    let x = x.with_context(|| format!("no recording is seen at {}", tc(&seq, at)))?;
    super::super::comp::pictures(&seq, &[x.id])?;
    ensure!(x.kind == ClipKind::Media, "'{}' is no recording and no photo", x.name);
    let given = a.get("at").is_some();
    ensure!(!given || x.contains(at), "{} is not in {} '{}', which lies from {} to {}", tc(&seq, at), cid(x.id), x.name, tc(&seq, x.start), tc(&seq, x.end()));
    let dur = a.dur("dur", seq.rate)?;
    ensure!(dur.is_none_or(|d| d.secs() >= 0.5), "dur: at least half a second");
    let (from, to) = match (given, dur) {
        (false, None) if x.dur.secs() <= ALL => (x.start, x.end()),
        _ => {
            let from = if x.contains(at) { seq.rate.snap_down(at).max(x.start) } else { x.start };
            (from, (from + dur.unwrap_or(Time::from_secs(WORDS))).min(x.end()))
        }
    };
    let call = caller(app, c, &seq);
    let (o, info) = app.batch(a, "Text behind subject", || {
        let ((front, tracks), _) = app.mutate(&Args::new(json!({}))?, "Text behind subject", |p| again(p, seq.id, x.id, from, to, 2))?;
        let (b, which) = cut(&call, front, &x.name, &frame(&seq, (from + to) / 2))?;
        let s = app.project().seq(seq.id).cloned().context("timeline")?;
        // where they are in the frame
        let place = match Shot::seen(app, &s, front).and_then(|shot| lies(&s, &shot)) {
            Ok(l) => [b[1], b[3]].map(|y| 0.5 + (l.position[1] as f64 + (y - 0.5) * l.layer[1]) / s.height.max(1) as f64),
            Err(_) => [b[1], b[3]],
        };
        let mut values = look(&s, &text, place);
        for (k, v) in super::super::graphics::values(a) {
            values[k] = v
        }
        let t = call("title", json!({"op": "add", "text": text, "at": frame(&seq, from), "dur": frame(&seq, to - from), "track": s.track_label(tracks[0]), "values": values}))?;
        Ok(json!({"title": t["clip"], "front": cid(front), "of": cid(x.id), "subject": which}))
    })?;
    Ok(with(info, o).into())
}
/// Moves of a photo with depth.
pub(crate) const MOVES: &[&str] = &["zoom_in", "zoom_out", "pan_left", "pan_right"];

/// How large the picture and what is in front are at the beginning and the end, and how far each is moved to the side, shares of the frame.
fn moves(kind: &str, more: f64) -> [[f64; 4]; 2] {
    let half = 1.0 + (more - 1.0) * 0.5;
    match kind {
        "zoom_out" => [[GROWS, GROWS * more, 0.0, 0.0], [1.0, 1.0, 0.0, 0.0]],
        "pan_left" => [[GROWS, GROWS * half, 0.012, 0.03], [GROWS, GROWS * half, -0.012, -0.03]],
        "pan_right" => [[GROWS, GROWS * half, -0.012, -0.03], [GROWS, GROWS * half, 0.012, 0.03]],
        _ => [[1.0, 1.0, 0.0, 0.0], [GROWS, GROWS * more, 0.0, 0.0]],
    }
}
/// Where a photo lies that is larger than the frame, pixels: who is in it is seen, from the head down.
fn shown(b: &Place, layer: [f64; 2], size: [f64; 2]) -> [f64; 2] {
    let slack = [0, 1].map(|i| ((layer[i] - size[i]) / 2.0).max(0.0));
    let high = (b[3] - b[1]) * layer[1];
    let y = if high <= 0.8 * size[1] { -((b[1] + b[3]) / 2.0 - 0.5) * layer[1] } else { -0.36 * size[1] - (b[1] - 0.5) * layer[1] };
    [(-((b[0] + b[2]) / 2.0 - 0.5) * layer[0]).clamp(-slack[0], slack[0]), y.clamp(-slack[1], slack[1])]
}
/// The point of what is in front that goes with what is behind it: where it stands; who reaches out of the picture has none, and heads stay in it.
fn stands(b: &Place, layer: [f64; 2], p0: [f64; 2], size: [f64; 2], ends: &[[f64; 4]; 2]) -> [f64; 2] {
    let at = |x: f64, i: usize| p0[i] + (x - 0.5) * layer[i];
    let (top, bottom) = (at(b[1], 1), at(b[3], 1));
    let half = size[1] / 2.0;
    let mut y = if bottom > half * 0.94 { top + 0.2 * (bottom - top) } else { bottom };
    // how high the head comes, against the edge of the frame or where it is
    let least = (top - 0.02 * size[1]).min(-half * 0.92);
    for [g, m, ..] in ends {
        if m > g && g * y + m * (top - y) < least {
            y = y.min((m * top - least) / (m - g))
        }
    }
    [at((b[0] + b[2]) / 2.0, 0), y.max(top)]
}
/// `pan_zoom op=depth`.
pub(crate) fn depth(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let clips = a.need_clips("clips", app, &seq)?;
    super::super::comp::pictures(&seq, &clips)?;
    let kind = a.str("preset").unwrap_or(MOVES[0]).to_string();
    ensure!(MOVES.contains(&kind.as_str()), "preset: of a photo with depth one of {}", MOVES.join(", "));
    let more = a.f64("amount").unwrap_or(MORE);
    ensure!((1.02..=1.5).contains(&more), "amount: how much more what is in front grows, from 1.02 to 1.5, not {more}");
    let p = app.project();
    for id in &clips {
        let x = seq.clip(*id).context("no such clip")?;
        let photo = x.kind == ClipKind::Media && p.media.get(&x.media).is_some_and(|m| m.info.is_still());
        ensure!(photo, "{} '{}' is no photo", cid(*id), x.name);
        ensure!(x.dur.secs() >= 0.5, "{} '{}' is too short to move", cid(*id), x.name)
    }
    let vs = schemas::clip_video();
    let size = [seq.width.max(1) as f64, seq.height.max(1) as f64];
    let call = caller(app, c, &seq);
    let mut left = vec![];
    let (made, info) = app.batch(a, "3D photo", || {
        let mut made = vec![];
        for (n, id) in clips.iter().enumerate() {
            (c.progress)(n as f64 / clips.len() as f64, "looking at the photo");
            let x = seq.clip(*id).cloned().context("no such clip")?;
            let shot = Shot::seen(app, &seq, *id)?;
            let l = lies(&seq, &shot)?;
            // it fills the frame, unless somebody has laid it otherwise
            let fills = (0..2).any(|i| l.layer[i] + 0.5 < size[i]) && ["fit", "zoom", "position"].iter().all(|k| x.video.is_default(k));
            if fills {
                call("param_set", json!({"target": cid(*id), "values": {"fit": "fill"}}))?;
            }
            let ((front, _), _) = app.mutate(&Args::new(json!({}))?, "3D photo", |p| again(p, seq.id, *id, x.start, x.end(), 1))?;
            let (b, which) = match cut(&call, front, &x.name, &frame(&seq, x.start)) {
                Ok(v) => v,
                Err(e) if clips.len() == 1 || (c.cancelled)() => return Err(e),
                Err(e) => {
                    // (the others are done; this one stays as it was)
                    app.mutate(&Args::new(json!({}))?, "3D photo", |p| ed::remove_clips(p, seq.id, &[front], false, false))?;
                    if fills {
                        call("param_set", json!({"target": cid(*id), "reset": ["fit"]}))?;
                    }
                    left.push(json!({"clip": cid(*id), "why": format!("{e:#}")}));
                    continue;
                }
            };
            // behind it is what is around it
            call("fx", json!({"op": "add", "clip": cid(*id), "type": "remove", "values": {"what": which}}))?;
            call("mask", json!({"op": "make", "clip": cid(*id), "subject": which}))?;
            let s = app.project().seq(seq.id).cloned().context("timeline")?;
            let Lies { zoom, position, layer, .. } = lies(&s, &Shot::seen(app, &s, *id)?)?;
            let p0 = if fills { shown(&b, layer, size) } else { [position[0] as f64, position[1] as f64] };
            let ends = moves(&kind, more);
            let q = stands(&b, layer, p0, size, &ends);
            app.mutate(&Args::new(json!({}))?, "3D photo", |p| {
                for (id, k) in [(*id, 0), (front, 1)] {
                    let y = p.clip_mut(seq.id, id)?;
                    let when = [y.local_time(y.start), y.local_time(y.end())];
                    let (mut z, mut at) = (vec![], vec![]);
                    for (t, e) in when.into_iter().zip(&ends) {
                        let (g, m) = (e[0], e[k]);
                        // what it stands on goes with the rest
                        let place: [f64; 2] = std::array::from_fn(|i| g * q[i] - m * (q[i] - p0[i]) + if i == 0 { e[2 + k] * seq.width as f64 } else { 0.0 });
                        let key = |v: [f64; 2]| Keyframe { interp: Interp::Linear, ..Keyframe::vec(t, [v[0] as f32, v[1] as f32, 0.0, 0.0]) };
                        z.push(key([zoom[0] as f64 * m, zoom[1] as f64 * m]));
                        at.push(key(place))
                    }
                    y.video.replace_keys(vs, "zoom", z)?;
                    y.video.replace_keys(vs, "position", at)?
                }
                Ok(())
            })?;
            made.push(json!({"clip": cid(*id), "front": cid(front), "subject": which}))
        }
        ensure!(!made.is_empty(), "nobody and nothing stands out in these photos");
        Ok(made)
    })?;
    let mut o = with(info, json!({"made": made}));
    if !left.is_empty() {
        o["left"] = json!(left)
    }
    Ok(o.into())
}
