//! `stabilize op=dolly`: while the camera comes or goes somebody stays as large as they are (a dolly zoom).
use super::*;
use pn_vision::dolly::{Course, follow};
use pn_vision::keys::fit_keys;
use pn_vision::reframe::sight;

/// Less than this is no move of a camera, and more is not made larger.
const LEAST: f64 = 1.08;
const MOST: f64 = 4.0;

/// How a clip lies in its frame where it begins.
pub(super) struct Lies {
    pub zoom: [f32; 4],
    pub position: [f32; 4],
    /// The size of its picture, pixels of the timeline.
    pub layer: [f64; 2],
    /// -1 where it is turned over.
    pub flip: [f64; 2],
}
/// Refuses a clip that shows what its source has somewhere else.
pub(super) fn lies(seq: &SequenceRef, s: &Shot) -> Result<Lies> {
    let (size, vs) = ([seq.width.max(1) as f64, seq.height.max(1) as f64], schemas::clip_video());
    let mut clip = Clip::clone(&s.clip);
    seq.spell_out(&mut clip);
    let now = clip.local_time(clip.start);
    for k in ["rotation", "pitch", "yaw", "anchor", "distort", "distort_edge"] {
        ensure!(!clip.video.animated(k) && clip.video.is_default(k), "the clip's {k} is changed: what it shows is not where its source says; reset it first")
    }
    // the picture before it is made larger
    let (sw, sh) = s.f.size();
    let k = match clip.video.i(vs, schemas::cv::FIT, now) {
        1 => [(size[0] / sw).max(size[1] / sh); 2],
        2 => [size[0] / sw, size[1] / sh],
        3 => [1.0; 2],
        _ => [(size[0] / sw).min(size[1] / sh); 2],
    };
    let flip = [schemas::cv::FLIP_H, schemas::cv::FLIP_V].map(|i| if clip.video.b(vs, i, now) { -1.0 } else { 1.0 });
    let (zoom, position) = (clip.video.value(vs, "zoom", now), clip.video.value(vs, "position", now));
    Ok(Lies { zoom, position, layer: [sw * k[0] * zoom[0] as f64, sh * k[1] * zoom[1] as f64], flip })
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args, seq: &SequenceRef, clips: &[Id]) -> Result<Out> {
    let size = [seq.width.max(1) as f64, seq.height.max(1) as f64];
    let vs = schemas::clip_video();
    let mut done = vec![];
    for (id, (from, to)) in clips.iter().zip(clip_shares(seq, clips)) {
        let s = Shot::open(app, seq, *id)?;
        ensure!(s.clip.stabilization.is_none(), "clip:{id} is stabilised: what it shows is not where its source says; remove the stabilisation first");
        let part = Part { c, what: format!("looking at {}", s.f.media.name), from, to };
        let (first, last) = s.used();
        let seen = part.step(0.0, 1.0, |ctl| sight(&s.f.src, first, last, s.f.step(a, 8.0), s.f.view(), ctl))?;
        let course = Course::of(&follow(&seen)).with_context(|| format!("clip:{id}: nobody is seen in it for long enough"))?;
        let Lies { zoom: z, position: p, layer, flip } = lies(seq, &s)?;
        let all: Vec<(f64, [f64; 2])> = s.shows.iter().map(|x| course.at(x.2)).collect();
        let (nearest, place) = all.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0)).context("the clip shows nothing")?;
        let farthest = all.iter().map(|x| x.0).fold(f64::MAX, f64::min);
        let most = nearest / farthest;
        ensure!(most >= LEAST, "clip:{id}: whoever is in it stays as large as they are: go towards them or away from them while you record");
        // they stay where they are when they are nearest; nothing but the picture is seen
        let home: [f64; 2] = std::array::from_fn(|i| p[i] as f64 + (place[i] - 0.5) * layer[i] * flip[i]);
        let t: Vec<Time> = s.shows.iter().map(|x| x.1).collect();
        let larger: Vec<f64> = all.iter().map(|x| (nearest / x.0).min(MOST)).collect();
        let at: Vec<[f64; 2]> = all.iter().zip(&larger).map(|(x, m)| std::array::from_fn(|i| {
            let room = ((layer[i] * m - size[i]) / 2.0).max((p[i] as f64).abs());
            (home[i] - (x.1[i] - 0.5) * layer[i] * m * flip[i]).clamp(-room, room)
        })).collect();
        let zoom: Vec<[f64; 2]> = larger.iter().map(|m| [z[0] as f64 * m, z[1] as f64 * m]).collect();
        let keys = [("zoom", fit_keys(&t, &zoom, [0.0015; 2])), ("position", fit_keys(&t, &at, [0.5; 2]))];
        done.push((*id, keys, json!({"clip": cid(*id), "larger": round(most.min(MOST), 2), "camera": if all[0].0 < all[all.len() - 1].0 { "comes nearer" } else { "goes away" }})))
    }
    let mut left = bound::Left::default();
    let r = app.mutate(a, "Dolly zoom", |p| {
        let mut n = 0;
        for (id, keys, _) in &done {
            let Some(k) = left.clip(p, seq, *id, bound::Same::Part) else { continue };
            for (what, v) in keys {
                k.video.replace_keys(vs, what, v.clone())?
            }
            n += 1
        }
        left.some(n)
    });
    let (_, info) = bound::kept(r, || "What was found is not kept: stabilize(op=dolly) looks again".into())?;
    let mut o = with(info, json!({"clips": done.iter().filter(|x| !left.has(x.0)).map(|x| x.2.clone()).collect::<Vec<_>>()}));
    left.say(&mut o);
    Ok(o.into())
}
