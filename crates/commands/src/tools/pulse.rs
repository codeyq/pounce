//! `pan_zoom op=beats`: pictures go with the music. On its beats they come closer for a moment (zoom) or shake, and between them they are as they were.
use super::*;
use pn_model::schemas::cv;
use pn_model::{Interp, Keyframe};

/// No two pulses are nearer than this, seconds: where the beats are, every second or fourth one.
const APART: f64 = 0.4;
/// How long a pulse lasts at most, seconds, and at most this share of the time to the next one.
const LONG: f64 = 0.3;
const SHARE: f64 = 0.6;
/// Nor does one begin so near to the end of a clip, seconds.
const FROM_END: f64 = 0.15;
pub(crate) const KINDS: &[&str] = &["zoom", "shake"];
/// How far a pulse goes at full strength: a fifth closer, a shake by 5 % of the width; and the strength when nothing is said (8 % and 2 %).
const ZOOM: f64 = 0.2;
const SHAKE: f64 = 0.05;
const STRENGTH: f64 = 0.4;
/// It comes at once and goes softly.
const OUT: [f32; 4] = [0.15, 0.6, 0.35, 1.0];

/// Those of the beats that pulse: all, or every second, fourth, eighth one.
fn struck(beats: &[f64]) -> Vec<f64> {
    let mut d: Vec<f64> = beats.windows(2).map(|w| w[1] - w[0]).collect();
    d.sort_by(f64::total_cmp);
    let Some(mid) = d.get(d.len() / 2) else { return beats.to_vec() };
    let n = [1usize, 2, 4, 8].into_iter().find(|n| *mid * *n as f64 >= APART).unwrap_or(8);
    beats.iter().step_by(n).copied().collect()
}
/// A clip whose picture can pulse; else why not.
fn able(t: &Track, c: &Clip, shaking: bool) -> Result<(), &'static str> {
    match () {
        _ if t.kind != TrackKind::Video || !c.has_source() => Err("is no picture of a recording"),
        _ if t.locked => Err("is on a locked track"),
        _ if ["zoom", "position", "anchor"].iter().any(|k| c.video.animated(k)) => Err("moves already"),
        // (it would turn with every shake)
        _ if shaking && c.video.b(schemas::clip_video(), cv::ORIENT, c.key_origin) => Err("turns along its path"),
        _ => Ok(()),
    }
}
/// Keyframes of the zoom (`shake` false) or of the position of a clip whose value is `base`, that pulse at `at` (seconds of the timeline, in order).
fn keys(c: &Clip, rate: FrameRate, at: &[f64], base: [f32; 2], shake: Option<f32>, amount: f32) -> Vec<Keyframe> {
    let frame = rate.frame_dur();
    let local = |s: f64| c.local_time(rate.snap(Time::from_secs(s)));
    let v = |x: f32, y: f32| [x, y, 0.0, 0.0];
    let mut out = vec![Keyframe::vec(c.key_origin, v(base[0], base[1]))];
    for (i, b) in at.iter().enumerate() {
        let next = at.get(i + 1).copied().unwrap_or(c.end().secs());
        let long = Time::from_secs((LONG).min(SHARE * (next - b)));
        let t = local(*b);
        if t - frame > out.last().map_or(Time::ZERO, |k| k.t) {
            out.push(Keyframe::vec(t - frame, v(base[0], base[1])))
        }
        match shake {
            None => {
                let k = 1.0 + amount;
                out.push(Keyframe { ease: OUT, ..Keyframe::vec(t, v(base[0] * k, base[1] * k)).with(Interp::Bezier) });
            }
            Some(d) => {
                // one way and back, less each time; the way turns from beat to beat
                let a = (i as f32 * 2.399_963).sin_cos();
                for (j, k) in [1.0f32, -0.5, 0.25].into_iter().enumerate() {
                    let at = t + Time::from_secs(long.secs() * j as f64 / 3.0);
                    out.push(Keyframe { ease: OUT, ..Keyframe::vec(at, v(base[0] + d * k * a.0, base[1] + d * k * a.1)).with(Interp::Bezier) });
                }
            }
        }
        out.push(Keyframe::vec(t + long, v(base[0], base[1])));
    }
    out
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let kind = a.str("kind").unwrap_or("zoom");
    ensure!(KINDS.contains(&kind), "kind: zoom (it comes closer on a beat) or shake");
    let shaking = kind == "shake";
    let strength = a.f64("strength").unwrap_or(STRENGTH);
    ensure!(strength > 0.0 && strength <= 1.0, "strength {}: more than 0, at most 1", strength);
    let amount = strength * if shaking { SHAKE } else { ZOOM };
    let chosen: Vec<Id> = match a.get("clips").or(a.get("clip")) {
        Some(_) => a.need_clips("clips", app, &seq)?,
        None => seq.video.iter().find(|t| !t.muted && t.clips.iter().any(|c| c.has_source())).map_or(vec![], |t| t.clips.iter().map(|c| c.id).collect()),
    };
    let (found, music) = story::seen::beats(app, &seq, None);
    let found = found.with_context(|| format!("there is no music with a beat on the timeline: {music}"))?;
    let struck = struck(&found);
    let sc = schemas::clip_video();
    let (mut plan, mut left) = (vec![], vec![]);
    let p = app.project();
    let d = amount * seq.width as f64;
    for id in chosen {
        let Some((t, _, c)) = seq.find(id) else { continue };
        let at: Vec<f64> = struck.iter().copied().filter(|b| *b >= c.start.secs() && *b < c.end().secs() - FROM_END).collect();
        match (able(t, c, shaking), at.is_empty()) {
            (Err(why), _) => left.push(json!({"clip": cid(id), "why": why})),
            (Ok(()), true) => left.push(json!({"clip": cid(id), "why": "has no beat inside"})),
            (Ok(()), false) if !shaking => plan.push((c.clone(), at, (1.0, [0.0; 2]))),
            (Ok(()), false) => match room::of(&p, &seq, c, &room::moments(&seq, c, &at), d) {
                Some(r) => plan.push((c.clone(), at, r)),
                None => left.push(json!({"clip": cid(id), "why": "would show its edge while it shakes"})),
            },
        }
    }
    ensure!(!plan.is_empty(), "no clip of these can go with the beat{}", left.first().map_or(String::new(), |x| format!(": {} {}", x["clip"].as_str().unwrap_or(""), x["why"].as_str().unwrap_or(""))));
    let label = if shaking { "Shake to the beat" } else { "Pulse to the beat" };
    let (made, info) = everyday::edited(app, a, &seq, label, "", |p| {
        let mut out = vec![];
        for (c, at, (k, pos)) in &plan {
            let zoom = c.video.v2(sc, cv::ZOOM, c.key_origin);
            let x = p.clip_mut(seq.id, c.id)?;
            if shaking {
                // a little closer all the time, about the middle of what is seen, so that no edge shows while it shakes that did not show before
                let k = *k as f32;
                x.video.set_json(sc, "zoom", &json!([zoom.x * k, zoom.y * k]), None)?;
                x.video.replace_keys(sc, "position", keys(c, seq.rate, at, *pos, Some(d as f32), amount as f32))?;
                out.push(json!({"clip": cid(c.id), "pulses": at.len(), "larger": (k * 1000.0).round() / 1000.0}))
            } else {
                x.video.replace_keys(sc, "zoom", keys(c, seq.rate, at, [zoom.x, zoom.y], None, amount as f32))?;
                out.push(json!({"clip": cid(c.id), "pulses": at.len()}))
            }
        }
        Ok(out)
    })?;
    let mut o = json!({"clips": made, "music": music});
    if !left.is_empty() {
        o["left"] = json!(left)
    }
    Ok(with(info, o).into())
}

/// How much larger a picture has to be, so that it can go `d` px from its place in every direction and nothing of the frame that it covered stops being covered:
/// on a wide frame as on an upright one, of a picture of another shape than the frame, moved, turned, cropped or sized within its frame.
mod room {
    use super::*;
    use pn_color::Mat3;
    type P = [f64; 2];
    /// It is not made more than twice as large for a shake.
    const MOST: f64 = 2.0;
    /// The moments at which a picture shakes, by its own time: every frame of every shake where something of it is animated, else one.
    pub(super) fn moments(seq: &Sequence, c: &Clip, at: &[f64]) -> Vec<Time> {
        if !c.video.iter().any(|x| c.video.animated(&x.id)) {
            return vec![c.key_origin];
        }
        let frame = seq.rate.frame_dur();
        let mut out = vec![];
        for (i, b) in at.iter().enumerate() {
            let next = at.get(i + 1).copied().unwrap_or(c.end().secs());
            let (t, long) = (c.local_time(seq.rate.snap(Time::from_secs(*b))), Time::from_secs(LONG.min(SHARE * (next - b))));
            let mut u = t;
            while u <= t + long {
                out.push(u);
                u = u + frame;
            }
        }
        out
    }
    /// (times its zoom, its position then) so that it can shake by `d` px at `moments`: it grows about the middle of what is seen of it. None: not even twice
    /// as large, or a part of it lies behind the camera.
    pub(super) fn of(p: &Project, seq: &Sequence, c: &Clip, moments: &[Time], d: f64) -> Option<(f64, [f32; 2])> {
        let src = everyday::source(p, seq, c);
        let (w, h) = (seq.width as f64, seq.height as f64);
        let frame = vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
        // what it covers as it is, at every moment
        let seen: Vec<Vec<P>> = moments.iter().map(|lt| {
            let (moving, window) = drawn(p, seq, c, *lt, src)?;
            let s = within(&within(&frame, &moving), window.as_deref().unwrap_or(&frame));
            Some(s)
        }).collect::<Option<_>>()?;
        let Some(first) = seen.iter().find(|s| s.len() >= 3) else { return Some((1.0, pos(c, c.key_origin))) };
        let q = first.iter().fold([0.0; 2], |a, v| [a[0] + v[0] / first.len() as f64, a[1] + v[1] / first.len() as f64]);
        let at = |k: f64| -> Option<Clip> {
            let sc = schemas::clip_video();
            let (z, o) = (c.video.v2(sc, cv::ZOOM, c.key_origin), pos(c, c.key_origin));
            let mut x = c.clone();
            let to = [o[0] as f64 + (k - 1.0) * (w / 2.0 + o[0] as f64 - q[0]), o[1] as f64 + (k - 1.0) * (h / 2.0 + o[1] as f64 - q[1])];
            x.video.set_json(sc, "zoom", &json!([z.x as f64 * k, z.y as f64 * k]), None).ok()?;
            x.video.set_json(sc, "position", &json!(to), None).ok()?;
            Some(x)
        };
        let holds = |k: f64| -> bool {
            let Some(x) = at(k) else { return false };
            moments.iter().zip(&seen).all(|(lt, s)| match drawn(p, seq, &x, *lt, src) {
                Some((moving, _)) => s.iter().all(|v| depth(*v, &moving) >= d + 1e-3),
                None => false,
            })
        };
        let k = if holds(1.0) {
            1.0
        } else {
            if !holds(MOST) {
                return None;
            }
            let (mut lo, mut hi) = (1.0, MOST);
            for _ in 0..40 {
                let m = (lo + hi) / 2.0;
                if holds(m) { hi = m } else { lo = m }
            }
            hi
        };
        Some((k, pos(&at(k)?, c.key_origin)))
    }
    fn pos(c: &Clip, lt: Time) -> [f32; 2] {
        let v = c.video.v2(schemas::clip_video(), cv::POSITION, lt);
        [v.x, v.y]
    }
    /// A clip's picture in the frame at `lt`, px of the timeline: what of it is drawn and moves with it (with its crop, its picture as it is sized within its
    /// frame), and the window of a crop that stays in the frame. None: a part of it is behind the camera.
    fn drawn(p: &Project, seq: &Sequence, c: &Clip, lt: Time, (sw, sh): (f64, f64)) -> Option<(Vec<P>, Option<Vec<P>>)> {
        let sc = schemas::clip_video();
        let (w, h) = (seq.width as f64, seq.height as f64);
        let m = pn_render::geometry(c, lt, sw, sh, seq, seq.width, seq.height).inv.inverse();
        let crop = c.video.get(sc, cv::CROP, lt).map(f64::from);
        let stays = crop != [0.0; 4] && c.video.b(sc, cv::CROP_STAYS, lt);
        let (fw, fh) = if crop == [0.0; 4] { (1.0, 1.0) } else { everyday::fitted(p, seq, c, lt) };
        let uv = if stays || crop == [0.0; 4] { [0.0, 0.0, 1.0, 1.0] } else { [crop[0] / fw, crop[2] / fh, 1.0 - crop[1] / fw, 1.0 - crop[3] / fh] };
        let rect = |r: [f64; 4]| vec![[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]];
        let mut moving = through(&m, &rect(uv))?;
        if let Some(t) = pn_render::sizing::to_picture(c, lt, seq, sw, sh) {
            // the picture within its own frame
            moving = within(&moving, &through(&m.mul(&t.inverse()), &rect([0.0, 0.0, 1.0, 1.0]))?);
        }
        let window = stays.then(|| rect([(w - fw) / 2.0 + crop[0], (h - fh) / 2.0 + crop[2], (w + fw) / 2.0 - crop[1], (h + fh) / 2.0 - crop[3]]));
        Some((moving, window))
    }
    /// Points of a picture (0..1) in the frame; None if one lies behind the camera.
    fn through(m: &Mat3, uv: &[P]) -> Option<Vec<P>> {
        uv.iter().map(|v| {
            let r = m.apply([v[0], v[1], 1.0]);
            (r[2] > 1e-6).then(|| [r[0] / r[2], r[1] / r[2]])
        }).collect()
    }
    /// The way round a polygon goes: 1 or -1, 0 if it has no area.
    fn turn(poly: &[P]) -> f64 {
        let a: f64 = (0..poly.len()).map(|i| { let (p, q) = (poly[i], poly[(i + 1) % poly.len()]); p[0] * q[1] - q[0] * p[1] }).sum();
        if a.abs() < 1e-12 { 0.0 } else { a.signum() }
    }
    /// What of a polygon lies within a convex one.
    fn within(poly: &[P], by: &[P]) -> Vec<P> {
        let t = turn(by);
        if t == 0.0 {
            return vec![];
        }
        (0..by.len()).fold(poly.to_vec(), |all, i| {
            let (a, b) = (by[i], by[(i + 1) % by.len()]);
            let side = |p: P| t * ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]));
            let mut out = vec![];
            for j in 0..all.len() {
                let (p, q) = (all[j], all[(j + 1) % all.len()]);
                let (sp, sq) = (side(p), side(q));
                if sp >= 0.0 {
                    out.push(p)
                }
                if (sp >= 0.0) != (sq >= 0.0) {
                    let k = sp / (sp - sq);
                    out.push([p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k])
                }
            }
            out
        })
    }
    /// How far a point lies inside a convex polygon, px (less than 0: outside).
    fn depth(v: P, poly: &[P]) -> f64 {
        let t = turn(poly);
        if t == 0.0 {
            return f64::MIN;
        }
        (0..poly.len()).filter_map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            (l > 1e-9).then(|| t * ((b[0] - a[0]) * (v[1] - a[1]) - (b[1] - a[1]) * (v[0] - a[0])) / l)
        }).fold(f64::MAX, f64::min)
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        /// A square of 10 inside one of 20 lies 5 px deep at its corners; what of it lies within the other is itself.
        #[test]
        fn depth_and_within() {
            let sq = |a: f64, b: f64| vec![[a, a], [b, a], [b, b], [a, b]];
            assert!((depth([5.0, 5.0], &sq(0.0, 20.0)) - 5.0).abs() < 1e-9);
            assert!((depth([5.0, 5.0], &sq(0.0, 20.0).into_iter().rev().collect::<Vec<_>>()) - 5.0).abs() < 1e-9);
            assert!(depth([-1.0, 5.0], &sq(0.0, 20.0)) < 0.0);
            assert_eq!(within(&sq(5.0, 15.0), &sq(0.0, 20.0)).len(), 4);
            let cut = within(&sq(10.0, 30.0), &sq(0.0, 20.0));
            assert!(cut.iter().all(|v| (10.0..=20.0).contains(&v[0]) && (10.0..=20.0).contains(&v[1])), "{cut:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// At 120 beats a minute every beat pulses; at 240, every second one.
    #[test]
    fn pulses_are_not_too_near() {
        let at = |bpm: f64| (0..16).map(|i| i as f64 * 60.0 / bpm).collect::<Vec<_>>();
        assert_eq!(struck(&at(120.0)).len(), 16);
        assert_eq!(struck(&at(240.0)).len(), 8);
    }
}
