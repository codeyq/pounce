//! `pan_zoom op=punch`: every other shot of somebody who speaks comes closer, around their face, so that jump cuts look meant. Long shots are cut where a
//! sentence begins first.
use super::*;
use pn_model::edit as ed;
use pn_model::schemas::cv;

/// How much closer, where nothing is said.
const CLOSER: f64 = 1.15;
/// A shot that is longer is cut, seconds; and nothing shorter than that is made.
const LONGEST: f64 = 8.0;
const SHORTEST: f64 = 2.0;

/// Where a shot is cut: where sentences begin (`begin`), so that no part is longer than that, if it can be had, and none is very short.
fn cuts(start: Time, end: Time, begin: &[Time], longest: f64) -> Vec<Time> {
    let (mut at, mut out) = (start, vec![]);
    let least = Time::from_secs(SHORTEST);
    while (end - at).secs() > longest {
        let mut able = begin.iter().copied().filter(|t| *t >= at + least && *t <= end - least).peekable();
        let Some(first) = able.peek().copied() else { break };
        at = able.take_while(|t| (*t - at).secs() <= longest).last().unwrap_or(first);
        out.push(at)
    }
    out
}
/// A clip that can come closer; else why not.
fn able(c: &Clip) -> Result<(), &'static str> {
    match () {
        _ if !matches!(c.kind, ClipKind::Media | ClipKind::Compound | ClipKind::Multicam) => Err("no recording"),
        _ if ["zoom", "position", "anchor"].iter().any(|k| c.video.animated(k)) => Err("moves already"),
        _ if ["rotation", "pitch", "yaw"].iter().any(|k| !c.video.is_default(k)) => Err("is turned"),
        _ => Ok(()),
    }
}
/// What a clip shows: shots of the same follow each other.
fn shows(c: &Clip) -> (ClipKind, Id, Id) {
    (c.kind, c.media, c.sequence)
}
/// Where the picture of a clip goes so that what is at `face` (0..1 of the frame) stays where it is while everything grows `k` times; a head whose top (`head`, 0..1) was in the
/// frame stays in it, and no edge of the picture comes into it.
fn stays(p: &Project, s: &Sequence, c: &Clip, face: [f64; 2], head: Option<f64>, k: f64) -> [f64; 2] {
    let lt = c.local_time(c.start);
    let now = c.video.value(schemas::clip_video(), "position", lt);
    let size = [s.width as f64, s.height as f64];
    let mut to = [0, 1].map(|i| now[i] as f64 + (face[i] * size[i] - size[i] / 2.0 - now[i] as f64) * (1.0 - k));
    if let Some(top) = head.filter(|t| *t > 0.0) {
        let at = size[1] / 2.0 + to[1] + k * (top * size[1] - size[1] / 2.0 - now[1] as f64);
        to[1] += (top.min(0.015) * size[1] - at).max(0.0)
    }
    if let Some((x0, y0, x1, y1)) = closeup::edges(p, s, c, lt) {
        for (i, (lo, hi)) in [(x0, x1), (y0, y1)].into_iter().enumerate() {
            let mid = size[i] / 2.0 + now[i] as f64;
            let at = |v: f64| size[i] / 2.0 + to[i] + k * (v - mid);
            if lo <= 0.5 && hi >= size[i] - 0.5 {
                let (a, b) = (at(lo), at(hi));
                to[i] += if a > 0.0 { -a } else if b < size[i] { size[i] - b } else { 0.0 }
            }
        }
    }
    to
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let k = a.f64("amount").unwrap_or(CLOSER);
    let longest = a.f64("longest").unwrap_or(LONGEST);
    let chosen = match a.get("clips") {
        Some(_) => a.need_clips("clips", app, &seq)?,
        // (the lowest track that shows recordings is where somebody speaks)
        None => seq.video.iter().find(|t| !t.muted && t.clips.iter().any(|c| able(c).is_ok())).map(|t| t.clips.iter().map(|c| c.id).collect()).unwrap_or_default(),
    };
    let pictures: Vec<Id> = chosen.into_iter().filter(|i| seq.find(*i).is_some_and(|f| f.0.kind == TrackKind::Video)).collect();
    ensure!(!pictures.is_empty(), "'{}' has no shots that could come closer", seq.name);
    let ((closer, cut, left), info) = app.batch(a, "Punch in", || {
        let none = Args::new(json!({}))?;
        // long shots are cut where a sentence begins
        let mut ids = pictures.clone();
        let mut cut = 0;
        if a.bool("split") != Some(false) {
            let p = app.project();
            let subs: Vec<&Clip> = seq.subs.iter().filter(|t| !t.muted).flat_map(|t| t.clips.iter().map(|c| &**c)).collect();
            let all: Vec<(Id, Vec<Time>)> = pictures.iter().filter_map(|i| seq.clip(*i)).filter(|x| able(x).is_ok()).map(|x| {
                let begin: Vec<Time> = story::sentences(&p, &subs, x).into_iter().map(|s| seq.rate.snap(s.0)).collect();
                (x.id, cuts(x.start, x.end(), &begin, longest))
            }).filter(|x| !x.1.is_empty()).collect();
            if !all.is_empty() {
                let (new, _) = app.mutate(&none, "Split", |p| {
                    let mut new = vec![];
                    for (id, at) in &all {
                        let mut last = *id;
                        for t in at {
                            last = ed::split_clip(p, seq.id, last, *t, true)?;
                            new.push(last)
                        }
                    }
                    Ok(new)
                })?;
                cut = new.len();
                ids.extend(new)
            }
        }
        let p = app.project();
        let s = p.seq(seq.id).cloned().context("timeline")?;
        // of shots of the same that follow each other every second one
        let sc = schemas::clip_video();
        let (mut set, mut left): (Vec<(Id, [f64; 2], [f64; 2])>, Vec<Value>) = (vec![], vec![]);
        for t in &s.video {
            let mut i = 0;
            while i < t.clips.len() {
                let mut end = i + 1;
                while end < t.clips.len() && shows(&t.clips[end]) == shows(&t.clips[i]) && t.clips[end].start - t.clips[end - 1].end() <= s.rate.frame_dur() {
                    end += 1
                }
                let run: Vec<&ClipRef> = t.clips[i..end].iter().collect();
                i = end;
                let mine: Vec<&ClipRef> = run.iter().copied().filter(|x| ids.contains(&x.id)).collect();
                for x in &mine {
                    if let Err(why) = able(x) {
                        left.push(json!({"clip": cid(x.id), "why": why}))
                    }
                }
                let mine: Vec<&ClipRef> = mine.into_iter().filter(|x| able(x).is_ok()).collect();
                // (the widest of them is how it was: what came closer before comes as close, not closer still)
                let wide = |x: &ClipRef| x.video.v2(sc, cv::ZOOM, x.key_origin).x;
                let Some(base) = mine.iter().copied().min_by(|a, b| wide(a).total_cmp(&wide(b))).cloned() else { continue };
                let (zoom, pos) = (base.video.v2(sc, cv::ZOOM, base.key_origin), base.video.v2(sc, cv::POSITION, base.key_origin));
                for x in mine.iter().skip(1).step_by(2) {
                    ensure!(!(c.cancelled)(), "cancelled");
                    let mut as_was = (***x).clone();
                    as_was.video.set_json(sc, "zoom", &json!([zoom.x, zoom.y]), None)?;
                    as_was.video.set_json(sc, "position", &json!([pos.x, pos.y]), None)?;
                    let mut q = (*s).clone();
                    if let Some(y) = q.clip_mut(x.id) {
                        *y = as_was.clone()
                    }
                    let (q, as_was) = (std::sync::Arc::new(q), std::sync::Arc::new(as_was));
                    let found = closeup::face(app, &q, &as_was, s.rate.snap(x.start + x.dur / 2)).ok();
                    // (hair is about a third of a face above it)
                    let head = found.as_ref().map(|f| f.at[1] - f.size[1] * 0.8);
                    let to = stays(&p, &s, &as_was, found.map_or([0.5, 0.45], |f| f.at), head, k);
                    set.push((x.id, [zoom.x as f64 * k, zoom.y as f64 * k], to));
                }
            }
        }
        if !set.is_empty() {
            app.mutate(&none, "Punch in", |p| {
                for (id, zoom, to) in &set {
                    let x = p.clip_mut(seq.id, *id)?;
                    x.video.set_json(sc, "zoom", &json!(zoom), None)?;
                    x.video.set_json(sc, "position", &json!(to), None)?;
                }
                Ok(())
            })?;
        }
        Ok((set.into_iter().map(|x| x.0).collect::<Vec<Id>>(), cut, left))
    })?;
    let mut o = json!({"closer": closer.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "cut": cut});
    if !left.is_empty() {
        o["left"] = json!(left)
    }
    if closer.is_empty() {
        o["note"] = json!("nothing came closer: shots come closer in turn where one recording goes on from shot to shot, and long shots are cut only where subtitles or a transcript say that a sentence begins (transcribe, subtitle)")
    }
    Ok(with(info, o).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// No part is very short; none is longer than it may be where a sentence begins early enough.
    #[test]
    fn shots_are_cut_between_sentences() {
        let s = |v: &[f64]| v.iter().map(|x| Time::from_secs(*x)).collect::<Vec<_>>();
        let of = |begin: &[f64], end: f64| cuts(Time::ZERO, Time::from_secs(end), &s(begin), 8.0).iter().map(|t| t.secs()).collect::<Vec<_>>();
        assert_eq!(of(&[1.0, 3.0, 5.0, 7.0, 9.0, 12.0, 14.0, 18.5], 20.0), [7.0, 14.0]);
        assert_eq!(of(&[], 20.0), [0.0; 0]);
        assert_eq!(of(&[1.0, 12.0], 20.0), [12.0]);
        assert_eq!(of(&[3.0], 7.5), [0.0; 0], "short enough as it is");
        assert_eq!(of(&[1.0, 19.5], 20.0), [0.0; 0], "nothing very short");
    }
}
