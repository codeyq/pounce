//! `place mode=close_up`: the same shot on a track above, closer, framed on a face.
use super::*;
use pn_model::edit as ed;
use pn_render::RenderOpts;
use std::sync::Arc;

/// Where the middle of the face comes to lie in the frame.
pub(crate) const TARGET: [f64; 2] = [0.5, 0.42];
const CLOSER: f64 = 1.6;

/// A face of the picture of a clip, in the frame of the timeline (0 to 1).
pub(super) struct Found {
    pub at: [f64; 2],
    pub size: [f64; 2],
}
pub(super) fn face(app: &App, seq: &SequenceRef, c: &ClipRef, t: Time) -> Result<Found> {
    // the clip alone, as it lies
    let mut one = (**seq).clone();
    for k in &mut one.video {
        let keep: Vec<ClipRef> = k.clips.iter().filter(|x| x.id == c.id).cloned().collect();
        let k = Arc::make_mut(k);
        (k.clips, k.muted, k.solo) = (keep, false, false);
    }
    one.subs.clear();
    let one = Arc::new(one);
    let (w, h) = pn_engine::Engine::fit_size(&one, 1280, 1280);
    let i = app.engine.render_frame(&one, t, &RenderOpts::new(w, h))?;
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    let p = pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb);
    let list = pn_vision::apple::faces(&p, false, false)?;
    let best = list.into_iter().filter(|f| f.confidence >= 0.5).max_by(|a, b| (a.bounds.w * a.bounds.h).total_cmp(&(b.bounds.w * b.bounds.h)));
    let b = best.with_context(|| format!("no face was found in '{}' at {}: choose another frame, or give point=[x, y] (parts of the frame)", c.name, tc(seq, t)))?.bounds;
    Ok(Found { at: [b.x as f64 + b.w as f64 / 2.0, b.y as f64 + b.h as f64 / 2.0], size: [b.w as f64, b.h as f64] })
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    ensure!(a.get("source").is_none() && a.get("sources").is_none(), "close_up takes the shot that is there: leave source out");
    let t = a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq));
    let t = seq.rate.snap_down(t);
    let clip = match a.get("clip") {
        Some(_) => seq.clip(a.clip("clip", app, &seq)?).cloned(),
        None => {
            let solo = seq.video.iter().any(|k| k.solo);
            seq.video.iter().rev().filter(|k| !k.muted && (!solo || k.solo)).filter_map(|k| k.at(t)).map(|x| x.1).find(|c| c.enabled && !matches!(c.kind, ClipKind::Title | ClipKind::Adjustment)).cloned()
        }
    };
    let c = clip.with_context(|| format!("there is no picture at {}", tc(&seq, t)))?;
    let (track, _, _) = seq.find(c.id).context("clip")?;
    ensure!(track.kind == TrackKind::Video, "'{}' is sound", c.name);
    ensure!(c.contains(t), "{} is not inside of '{}' ({} to {})", tc(&seq, t), c.name, tc(&seq, c.start), tc(&seq, c.end()));
    let k = a.f64("scale").unwrap_or(CLOSER);
    ensure!((1.05..=4.0).contains(&k), "scale is {k}: how much closer, 1.05 to 4");
    let len = a.dur("duration", seq.rate)?;
    let end = match len {
        Some(d) => (t + d).min(c.end()),
        None => c.end(),
    };
    ensure!(end > t, "nothing of '{}' is left behind {}", c.name, tc(&seq, t));
    let found = match a.list("point").iter().map(|v| v.as_f64()).collect::<Option<Vec<f64>>>() {
        Some(p) if p.len() == 2 => {
            ensure!(p.iter().all(|x| (0.0..=1.0).contains(x)), "point is two parts of the frame, 0 to 1");
            Found { at: [p[0], p[1]], size: [0.0; 2] }
        }
        Some(p) if !p.is_empty() => bail!("point is two parts of the frame, 0 to 1"),
        _ => face(app, &seq, &c, t)?,
    };
    let (w, h) = (seq.width as f64, seq.height as f64);
    let s = schemas::clip_video();
    let lt = c.local_time(t);
    let now = c.video.value(s, "position", lt);
    // (about the place of the picture: what is there goes k times as far from it)
    let far = [found.at[0] * w - w / 2.0 - now[0] as f64, found.at[1] * h - h / 2.0 - now[1] as f64];
    let bounds = edges(&app.project(), &seq, &c, lt);
    // no edge of the picture comes into the frame that was outside of it
    let inside = |mut to: [f64; 2]| {
        let mut limited = false;
        if let Some((x0, y0, x1, y1)) = bounds {
            for (i, (lo, hi, size)) in [(x0, x1, w), (y0, y1, h)].into_iter().enumerate() {
                let mid = size / 2.0 + now[i] as f64;
                let (lo2, hi2) = (size / 2.0 + to[i] + k * (lo - mid), size / 2.0 + to[i] + k * (hi - mid));
                if lo <= 0.5 && hi >= size - 0.5 && hi2 - lo2 >= size {
                    let by = if lo2 > 0.0 { -lo2 } else if hi2 < size { size - hi2 } else { 0.0 };
                    limited |= by.abs() > 0.5;
                    to[i] += by;
                }
            }
        }
        (to, limited)
    };
    let load = ed::copy_range(&app.project(), seq.id, t, end, &[track.id])?.context("nothing to place")?;
    let make = |p: &mut Project, to: [f64; 2]| -> Result<Vec<Id>> {
        let shift = [to[0] - now[0] as f64, to[1] - now[1] as f64];
        let ids = ed::paste_clips(p, seq.id, &load, t, ed::PlaceMode::PlaceOnTop, 0)?;
        for id in &ids {
            let x = p.clip_mut(seq.id, *id)?;
            let at = x.local_time(t);
            // (what moves goes on moving, k times as far)
            x.video.map_values(s, "position", at, &|_, v| [(now[0] as f64 + shift[0] + k * (v[0] - now[0]) as f64) as f32, (now[1] as f64 + shift[1] + k * (v[1] - now[1]) as f64) as f32, v[2], v[3]]);
            x.video.map_values(s, "zoom", at, &|_, v| [(v[0] as f64 * k) as f32, (v[1] as f64 * k) as f32, v[2], v[3]]);
            x.link = 0;
            (x.head, x.tail) = (None, None);
        }
        Ok(ids)
    };
    let (mut to, mut limited) = inside([TARGET[0] * w - w / 2.0 - k * far[0], TARGET[1] * h - h / 2.0 - k * far[1]]);
    // a face that is seen larger is found a little elsewhere: it is looked at again as it will be seen
    for _ in 0..if found.size[0] > 0.0 { 2 } else { 0 } {
        let mut draft = Project::clone(&app.project());
        let ids = make(&mut draft, to)?;
        let Some((q, x)) = draft.seq(seq.id).cloned().and_then(|q| { let x = q.clip(*ids.first()?).cloned()?; Some((q, x)) }) else { break };
        let Ok(seen) = face(app, &q, &x, t) else { break };
        let by = [(TARGET[0] - seen.at[0]) * w, (TARGET[1] - seen.at[1]) * h];
        // (another face than the one that is meant)
        if by[0].abs() > 0.15 * w || by[1].abs() > 0.15 * h || by[0].hypot(by[1]) < 0.002 * h {
            break;
        }
        (to, limited) = inside([to[0] + by[0], to[1] + by[1]]);
    }
    let (made, info) = app.mutate(a, "Close-up", |p| make(p, to))?;
    let on = app.project().seq(seq.id).and_then(|q| made.first().and_then(|c| q.find(*c).map(|f| q.track_label(f.0.id))));
    let r4 = |v: f64| (v * 1e4).round() / 1e4;
    let mut o = json!({"video": made.iter().map(|c| cid(*c)).collect::<Vec<_>>(), "track": on, "from": time_json(&seq, t), "to": time_json(&seq, end), "scale": k, "framed_on": [r4(found.at[0]), r4(found.at[1])]});
    if found.size[0] > 0.0 {
        o["face"] = json!({"size": [r4(found.size[0]), r4(found.size[1])]})
    }
    // where it lies now
    let lies = [r4((w / 2.0 + to[0] + k * far[0]) / w), r4((h / 2.0 + to[1] + k * far[1]) / h)];
    o["lies_at"] = json!(lies);
    if limited {
        o["limited"] = json!("the face is so near to the edge of the picture that it does not come to its place: no edge of the picture is shown")
    }
    Ok(with(info, o).into())
}
/// The picture of a clip in the frame: left, top, right, bottom; None where it is turned.
pub(super) fn edges(p: &Project, seq: &Sequence, c: &Clip, lt: Time) -> Option<(f64, f64, f64, f64)> {
    let s = schemas::clip_video();
    if ["rotation", "pitch", "yaw"].iter().any(|k| c.video.float(s, k, lt) != 0.0) {
        return None;
    }
    let (sw, sh) = match c.kind {
        ClipKind::Media => p.media.get(&c.media).and_then(|m| m.info.video.first()).map(|v| (v.width as f64, v.height as f64))?,
        ClipKind::Compound | ClipKind::Multicam => p.seq(c.sequence).map(|q| (q.width as f64, q.height as f64))?,
        _ => (seq.width as f64, seq.height as f64),
    };
    let g = pn_render::geometry(c, lt, sw, sh, seq, seq.width, seq.height);
    Some((g.bounds[0], g.bounds[1], g.bounds[2], g.bounds[3]))
}
