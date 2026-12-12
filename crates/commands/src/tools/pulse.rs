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
fn able(t: &Track, c: &Clip) -> Result<(), &'static str> {
    match () {
        _ if t.kind != TrackKind::Video || !c.has_source() => Err("is no picture of a recording"),
        _ if t.locked => Err("is on a locked track"),
        _ if ["zoom", "position", "anchor"].iter().any(|k| c.video.animated(k)) => Err("moves already"),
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
    for id in chosen {
        let Some((t, _, c)) = seq.find(id) else { continue };
        let at: Vec<f64> = struck.iter().copied().filter(|b| *b >= c.start.secs() && *b < c.end().secs() - FROM_END).collect();
        match (able(t, c), at.is_empty()) {
            (Err(why), _) => left.push(json!({"clip": cid(id), "why": why})),
            (Ok(()), true) => left.push(json!({"clip": cid(id), "why": "has no beat inside"})),
            (Ok(()), false) => plan.push((c.clone(), at)),
        }
    }
    ensure!(!plan.is_empty(), "no clip of these can go with the beat{}", left.first().map_or(String::new(), |x| format!(": {} {}", x["clip"].as_str().unwrap_or(""), x["why"].as_str().unwrap_or(""))));
    let label = if shaking { "Shake to the beat" } else { "Pulse to the beat" };
    let (made, info) = everyday::edited(app, a, &seq, label, "", |p| {
        let mut out = vec![];
        for (c, at) in &plan {
            let zoom = c.video.v2(sc, cv::ZOOM, c.key_origin);
            let pos = c.video.v2(sc, cv::POSITION, c.key_origin);
            let x = p.clip_mut(seq.id, c.id)?;
            if shaking {
                // (a little closer all the time, so that no edge shows while it shakes)
                let k = 1.0 + 2.0 * amount as f32;
                x.video.set_json(sc, "zoom", &json!([zoom.x * k, zoom.y * k]), None)?;
                let d = (amount * seq.width as f64) as f32;
                x.video.replace_keys(sc, "position", keys(c, seq.rate, at, [pos.x, pos.y], Some(d), amount as f32))?;
            } else {
                x.video.replace_keys(sc, "zoom", keys(c, seq.rate, at, [zoom.x, zoom.y], None, amount as f32))?;
            }
            out.push(json!({"clip": cid(c.id), "pulses": at.len()}))
        }
        Ok(out)
    })?;
    let mut o = json!({"clips": made, "music": music});
    if !left.is_empty() {
        o["left"] = json!(left)
    }
    Ok(with(info, o).into())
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
