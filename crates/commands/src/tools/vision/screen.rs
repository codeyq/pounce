//! `stabilize op=screen`: in a recording of a screen the picture comes closer to where something happens.
use super::dolly::{Lies, lies};
use super::*;
use pn_model::{Interp, Keyframe};
use pn_vision::busy::{self, Change};

/// How much closer it comes at most, if nobody says.
const CLOSER: f64 = 1.8;
/// It begins and ends slowly.
const EASE: [f32; 4] = [0.6, 0.0, 0.25, 1.0];

pub(super) fn run(app: &App, c: &Ctx, a: &Args, seq: &SequenceRef, clips: &[Id]) -> Result<Out> {
    let closer = a.f64("zoom").unwrap_or(CLOSER);
    ensure!((1.1..=4.0).contains(&closer), "zoom: from 1.1 to 4 times as close, not {closer}");
    let size = [seq.width.max(1) as f64, seq.height.max(1) as f64];
    let vs = schemas::clip_video();
    let (mut done, mut quiet) = (vec![], vec![]);
    for (id, (from, to)) in clips.iter().zip(clip_shares(seq, clips)) {
        let s = Shot::open(app, seq, *id)?;
        ensure!(s.clip.stabilization.is_none(), "clip:{id} is stabilised: what it shows is not where its source says; remove the stabilisation first");
        let Lies { zoom, position, layer, flip } = lies(seq, &s)?;
        let part = Part { c, what: format!("looking at {}", s.f.media.name), from, to };
        let (first, last) = s.used();
        let seen = part.step(0.0, 1.0, |ctl| busy::changes(&s.f.src, first, last, s.f.step(a, 6.0), ctl))?;
        // when it is shown
        let mut when: Vec<(f64, Change)> = vec![];
        let ahead = s.shows.windows(2).all(|w| w[0].2 <= w[1].2);
        for x in &seen {
            let i = if ahead { s.shows.partition_point(|y| y.2 < x.frame).min(s.shows.len() - 1) } else { (0..s.shows.len()).min_by_key(|i| (s.shows[*i].2 - x.frame).abs()).unwrap_or(0) };
            when.push((s.shows[i].1.secs(), *x))
        }
        when.sort_by(|a, b| a.0.total_cmp(&b.0));
        let places = busy::spots(&when);
        let (begin, end) = (s.shows[0].1, s.shows[s.shows.len() - 1].1);
        let course = busy::course(&places, begin.secs(), end.secs(), closer);
        if course.len() < 2 {
            quiet.push(json!({"clip": cid(*id), "why": "nothing happens in one place for long enough"}));
            continue;
        }
        let key = |t: f64, v: [f64; 2]| {
            // (a frame of the timeline)
            let i = s.shows.partition_point(|x| x.1.secs() < t - 1e-6).min(s.shows.len() - 1);
            Keyframe { interp: Interp::Bezier, ease: EASE, ..Keyframe::vec(s.shows[i].1, [v[0] as f32, v[1] as f32, 0.0, 0.0]) }
        };
        let mut keys: [Vec<Keyframe>; 2] = [vec![], vec![]];
        for k in &course {
            let at: [f64; 2] = std::array::from_fn(|i| {
                let room = ((layer[i] * k.zoom - size[i]) / 2.0).max((position[i] as f64).abs());
                (position[i] as f64 * k.zoom - (k.at[i] - 0.5) * layer[i] * k.zoom * flip[i]).clamp(-room, room)
            });
            for (list, v) in keys.iter_mut().zip([[zoom[0] as f64 * k.zoom, zoom[1] as f64 * k.zoom], at]) {
                let x = key(k.t, v);
                list.retain(|y| y.t != x.t);
                list.push(x)
            }
        }
        let most = course.iter().map(|k| k.zoom).fold(1.0, f64::max);
        done.push((*id, keys, json!({"clip": cid(*id), "places": places.len(), "closest": round(most, 2)})))
    }
    ensure!(!done.is_empty(), "nothing happens in one place for long enough: this is for recordings of a screen, in which somebody types or points at something");
    let mut left = bound::Left::default();
    let r = app.mutate(a, "Zoom in on screen", |p| {
        let mut n = 0;
        for (id, keys, _) in &done {
            let Some(k) = left.clip(p, seq, *id, bound::Same::Part) else { continue };
            for (what, v) in ["zoom", "position"].iter().zip(keys) {
                k.video.replace_keys(vs, what, v.clone())?
            }
            n += 1
        }
        left.some(n)
    });
    let (_, info) = bound::kept(r, || "What was found is not kept: stabilize(op=screen) looks again".into())?;
    let mut o = with(info, json!({"clips": done.iter().filter(|x| !left.has(x.0)).map(|x| x.2.clone()).collect::<Vec<_>>()}));
    if !quiet.is_empty() {
        o["quiet"] = json!(quiet)
    }
    left.say(&mut o);
    Ok(o.into())
}
