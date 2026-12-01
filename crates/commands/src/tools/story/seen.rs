//! A timeline as it is seen: which clip shows from frame to frame, what its footage is like, and how the pictures on both sides of a cut differ.
use super::*;
use pn_media::Image as Img;
use pn_render::RenderOpts;
use pn_story::judge::Seen;
use pn_story::plan::{Joint, joint};
use std::collections::HashMap;

/// What shows in a stretch of frames.
#[derive(Clone)]
pub struct Run {
    pub start: i64,
    pub end: i64,
    pub clip: ClipRef,
}
/// The highest clip with a picture of its own, frame by frame; and the stretches where there is none.
pub fn runs(s: &Sequence, from: i64, to: i64) -> (Vec<Run>, Vec<(i64, i64)>) {
    let f = |t: Time| s.rate.to_frame_round(t);
    let shows = |c: &Clip| c.enabled && matches!(c.kind, ClipKind::Media | ClipKind::Compound | ClipKind::Multicam | ClipKind::Generator | ClipKind::Comp);
    let tracks: Vec<&TrackRef> = s.video.iter().filter(|t| !t.muted).collect();
    let mut edges: Vec<i64> = tracks.iter().flat_map(|t| &t.clips).filter(|c| shows(c)).flat_map(|c| [f(c.start), f(c.end())]).chain([from, to]).filter(|x| (from..=to).contains(x)).collect();
    edges.sort_unstable();
    edges.dedup();
    let (mut out, mut gaps): (Vec<Run>, Vec<(i64, i64)>) = (vec![], vec![]);
    for w in edges.windows(2) {
        let t = s.rate.from_frame(w[0]);
        let top = tracks.iter().rev().find_map(|tr| tr.at(t).map(|x| x.1).filter(|c| shows(c)));
        match top {
            Some(c) => match out.last_mut() {
                Some(l) if l.end == w[0] && l.clip.id == c.id => l.end = w[1],
                _ => out.push(Run { start: w[0], end: w[1], clip: c.clone() }),
            },
            None => match gaps.last_mut() {
                Some(g) if g.1 == w[0] => g.1 = w[1],
                _ => gaps.push((w[0], w[1])),
            },
        }
    }
    (out, gaps)
}
/// Mean OKLab of a display picture, and lightness of its darkest and brightest tenth.
pub fn tint(app: &App, img: &Img) -> ([f32; 3], [f32; 2]) {
    let space = pn_color::space(&app.project().color_shown().output);
    let to = space.gamut.to(pn_color::Gamut::Rec709);
    let mut sum = [0.0f64; 3];
    let mut l = vec![];
    for p in img.px.iter().step_by(7) {
        let lin = to.apply([0, 1, 2].map(|k| space.tf.decode(p[k].clamp(0.0, 1.0) as f64)));
        let v = pn_vision::stats::oklab(lin);
        (0..3).for_each(|k| sum[k] += v[k]);
        l.push(v[0] as f32);
    }
    let n = l.len().max(1) as f64;
    l.sort_by(f32::total_cmp);
    let at = |q: f64| l.get(((l.len() as f64 - 1.0).max(0.0) * q) as usize).copied().unwrap_or(0.0);
    (sum.map(|v| (v / n) as f32), [at(0.1), at(0.9)])
}
pub struct Film {
    pub seen: Vec<Seen>,
    pub gaps: Vec<(i64, i64)>,
    /// Clips whose footage was not looked at.
    pub unknown: Vec<String>,
}
/// Everything the judge needs. `render`: light and colour of the finished pictures on both sides of every cut instead of those of the footage.
pub fn film(app: &App, c: &Ctx, seq: &SequenceRef, range: (i64, i64), render: bool) -> Result<Film> {
    let p = app.project();
    let (runs, gaps) = runs(seq, range.0, range.1);
    let mut facts: HashMap<Id, Option<Facts>> = HashMap::new();
    let mut unknown = vec![];
    for r in &runs {
        if r.clip.kind == ClipKind::Media {
            facts.entry(r.clip.media).or_insert_with(|| known(&p, r.clip.media));
        }
    }
    let src = |r: &Run, f: i64| r.clip.source_time(seq.rate.from_frame(f)).secs();
    let sample = |r: &Run, f: i64| -> Option<(&pn_story::facts::Shot, &pn_story::facts::Sample)> {
        let x = facts.get(&r.clip.media)?.as_ref()?;
        let t = src(r, f);
        let s = x.shots.iter().find(|s| t < s.end).or(x.shots.last())?;
        Some((s, s.near(t)?))
    };
    let mut seen: Vec<Seen> = vec![];
    let n = runs.len();
    let (w, h) = pn_engine::Engine::fit_size(seq, 320, 320);
    // None: media are missing there, a field stands for them
    let shoot = |f: i64| -> Result<Option<Img>> { Ok(super::super::view::real(super::super::view::shot(app, seq, seq.rate.from_frame(f), &RenderOpts::new(w, h))?).ok()) };
    for (i, r) in runs.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled");
        let media = r.clip.kind == ClipKind::Media;
        let last = r.end - 1;
        let here = facts.get(&r.clip.media).and_then(|x| x.as_ref()).filter(|_| media);
        let mut s = Seen {
            start: r.start,
            end: r.end,
            name: cid(r.clip.id),
            media: r.clip.media,
            from: src(r, r.start).min(src(r, last)),
            to: src(r, r.start).max(src(r, last)),
            drawn: !media,
            ..Default::default()
        };
        if media {
            match here {
                Some(_) => {
                    if let Some((shot, mid)) = sample(r, (r.start + last) / 2) {
                        s.print = Some(mid.print.clone());
                        let v: Vec<f32> = shot.within(s.from, s.to).map(|x| x.good).collect();
                        s.good = (!v.is_empty()).then(|| 0.5 * v.iter().sum::<f32>() / v.len() as f32 + 0.5 * shot.keeper);
                        // what the clip's own rotation leaves of it
                        s.tilt = shot.tilt.map(|t| t + r.clip.video.float(schemas::clip_video(), "rotation", r.clip.local_time(r.clip.start)));
                        let steady = r.clip.stabilization.is_some();
                        let k: Vec<f32> = shot.within(s.from, s.to).map(|x| x.shake).collect();
                        s.shake = (!steady && !k.is_empty()).then(|| k.iter().sum::<f32>() / k.len() as f32);
                    }
                }
                None => unknown.push(cid(r.clip.id)),
            }
        }
        if let Some(prev) = i.checked_sub(1).map(|k| &runs[k]).filter(|q| q.end == r.start) {
            let soft = r.clip.head.is_some() && seq.rate.to_frame_round(r.clip.start) == r.start || prev.clip.tail.is_some() && seq.rate.to_frame_round(prev.clip.end()) == prev.end;
            let known = sample(prev, prev.end - 1).zip(sample(r, r.start)).filter(|_| media && prev.clip.kind == ClipKind::Media).map(|(a, b)| joint(a.1, b.1));
            if !soft {
                let both = if render && media { shoot(prev.end - 1)?.zip(shoot(r.start)?) } else { None };
                if let Some((x, y)) = both {
                    let (a, b) = (tint(app, &x), tint(app, &y));
                    let mut j = known.unwrap_or(Joint { eye: f32::NAN, ..Default::default() });
                    j.light = (a.0[0] - b.0[0]).abs();
                    j.colour = (a.0[1] - b.0[1]).hypot(a.0[2] - b.0[2]);
                    if j.eye.is_nan() {
                        j.eye = 0.0
                    }
                    s.joint = Some(j);
                } else {
                    s.joint = known;
                }
            }
        }
        seen.push(s);
        (c.progress)((i + 1) as f64 / n.max(1) as f64, "looking at the cuts");
    }
    Ok(Film { seen, gaps, unknown })
}
/// Name of sound without a picture that lies beside the music, or None: what leads the cut then is not the music.
pub fn voice(p: &Project, seq: &Sequence) -> Option<String> {
    let alone = |c: &&ClipRef| c.enabled && c.kind == ClipKind::Media && c.dur > Time::SECOND && p.media.get(&c.media).is_some_and(|m| !m.info.has_video());
    let l: Vec<&ClipRef> = seq.audio.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).filter(alone).collect();
    let longest = l.iter().max_by_key(|c| (c.dur, c.id))?.media;
    l.iter().find(|c| c.media != longest).map(|c| c.name.clone())
}
/// Beats of music on the timeline, seconds: of the clip named, or of the longest clip of sound alone that has a pulse.
pub fn beats(app: &App, seq: &Sequence, media: Option<Id>) -> (Option<Vec<f64>>, String) {
    let p = app.project();
    let mut l: Vec<&ClipRef> = seq
        .audio
        .iter()
        .filter(|t| !t.muted)
        .flat_map(|t| &t.clips)
        .filter(|c| c.enabled && c.kind == ClipKind::Media && media.is_none_or(|m| m == c.media))
        .filter(|c| media.is_some() || p.media.get(&c.media).is_some_and(|m| !m.info.has_video()))
        .collect();
    l.sort_by_key(|c| (std::cmp::Reverse(c.dur), c.id));
    let mut why = String::from("no clip of sound alone is on the timeline");
    for c in l.iter().take(4) {
        let Some(m) = p.media.get(&c.media) else { continue };
        match music(app, m) {
            Ok(x) if x.confidence >= 0.3 || media.is_some() => {
                let v: Vec<f64> = x
                    .beats
                    .iter()
                    .map(|b| ((b - c.src_in.secs()) / c.speed.abs().max(1e-6)) + c.start.secs())
                    .filter(|t| *t >= c.start.secs() - 0.05 && *t <= c.end().secs() + 0.05)
                    .collect();
                return (Some(v), format!("{} ({:.1} bpm, confidence {:.2})", m.name, x.bpm, x.confidence));
            }
            Ok(x) => why = format!("{} has no clear pulse (confidence {:.2})", m.name, x.confidence),
            Err(e) => why = format!("{e:#}"),
        }
    }
    (None, why)
}
