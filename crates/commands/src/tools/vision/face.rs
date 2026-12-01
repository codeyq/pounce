//! `mask` op=add shape=face: the outline of an effect is a face of its clip, found in every picture of it and followed. What is skin elsewhere (hands, a
//! second person, wood) is left as it is: the effect works in the face alone.
use super::*;
use pn_vision::apple;
use pn_vision::faces::{self, FaceTracker};
use pn_vision::frames::{Order, Want, read};
use pn_vision::geom::Box2;
use pn_vision::keys::fit_keys;

/// Pictures without it that are bridged: for a moment nobody is recognised.
const BRIDGE: usize = 12;
/// Where an outline is of which nothing is to be seen.
const AWAY: [f64; 2] = [4.0, 4.0];

/// One after the other, without breaks longer than a moment, and in between what lies between.
fn stretches(v: &[(usize, Box2)]) -> Vec<Vec<(usize, Box2)>> {
    let mut out: Vec<Vec<(usize, Box2)>> = vec![];
    for (i, b) in v {
        match out.last_mut().and_then(|p| p.last().copied().map(|l| (p, l))) {
            Some((p, l)) if i - l.0 <= BRIDGE => p.extend((l.0 + 1..=*i).map(|k| (k, l.1.lerp(b, (k - l.0) as f32 / (i - l.0) as f32)))),
            _ => out.push(vec![(*i, *b)]),
        }
    }
    out
}
/// The places without the trembling of a detector: a mean over five pictures.
fn calm(v: &[(usize, Box2)]) -> Vec<(usize, Box2)> {
    (0..v.len())
        .map(|i| {
            let r = i.min(v.len() - 1 - i).min(2);
            let near = &v[i - r..=i + r];
            let n = near.len() as f32;
            let m = |f: &dyn Fn(&Box2) -> f32| near.iter().map(|x| f(&x.1)).sum::<f32>() / n;
            (v[i].0, Box2::new(m(&|b| b.x), m(&|b| b.y), m(&|b| b.w), m(&|b| b.h)))
        })
        .collect()
}
/// Keys of the outline (place, size) that lies on `b` at first, for these stretches of a clip that shows `shows`.
fn keys(shows: &[(Time, Time, i64)], runs: &[Vec<(usize, Box2)>], b: &Box2) -> (Vec<Keyframe>, Vec<Keyframe>) {
    let c = b.center();
    let (mut pos, mut size) = (vec![], vec![]);
    let hold = |t: Time, v: [f64; 2]| Keyframe { interp: Interp::Hold, ..Keyframe::vec(t, [v[0] as f32, v[1] as f32, 0.0, 0.0]) };
    if runs.first().is_some_and(|r| r[0].0 > 0) {
        pos.push(hold(shows[0].1, AWAY))
    }
    for r in runs {
        let t: Vec<Time> = r.iter().map(|x| shows[x.0].1).collect();
        let at: Vec<[f64; 2]> = r.iter().map(|x| [(x.1.center()[0] - c[0]) as f64, (x.1.center()[1] - c[1]) as f64]).collect();
        let k: Vec<[f64; 1]> = r.iter().map(|x| [((x.1.w * x.1.h) as f64 / ((b.w * b.h) as f64).max(1e-9)).sqrt()]).collect();
        pos.extend(fit_keys(&t, &at, [1e-3; 2]));
        size.extend(fit_keys(&t, &k, [5e-3]));
        if let Some(x) = shows.get(r[r.len() - 1].0 + 1) {
            pos.push(hold(x.1, AWAY))
        }
    }
    (pos, size)
}
/// What is found in a clip: for each person the boxes by number of the shown frame.
struct Seen {
    people: Vec<Vec<(usize, Box2)>>,
    /// Timeline time, key time, source frame of every frame that it shows.
    shows: Vec<(Time, Time, i64)>,
    /// The one that is asked about, and the way from its place in the frame of the timeline to the picture.
    here: usize,
    to_source: geom::Mat3,
    looked: usize,
}
fn of_a_still(seq: &SequenceRef, clip: &Clip, m: &MediaItem) -> Result<Seen> {
    let i = pn_media::load_image(std::path::Path::new(&m.path))?;
    let rgb: Vec<u8> = i.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    let p = pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb);
    let key = clip.local_time(clip.start);
    let (w, h) = (seq.width.max(1), seq.height.max(1));
    let g = pn_render::geometry(clip, key, i.w as f64, i.h as f64, seq, w, h);
    Ok(Seen {
        people: apple::faces(&p, false, false)?.into_iter().filter(|f| f.confidence >= 0.5).map(|f| vec![(0, f.bounds)]).collect(),
        shows: vec![(clip.start, key, 0)],
        here: 0,
        to_source: g.inv.mul(&geom::scaling(w as f64, h as f64)),
        looked: 1,
    })
}
fn of_a_movie(app: &App, c: &Ctx, a: &Args, seq: &SequenceRef, clip: Id) -> Result<Seen> {
    let s = Shot::open(app, seq, clip)?;
    let here = s.index(app, a, "at")?;
    let (first, last) = s.used();
    let part = Part { c, what: format!("looking for faces in {}", s.f.media.name), from: 0.0, to: 0.9 };
    let mut t = FaceTracker::new(s.f.media.info.fingerprint);
    let mut looked = 0usize;
    part.run(|ctl| {
        let step = if s.f.fps() > 40.0 { 2 } else { 1 };
        read(&s.f.src, Order::new(first, last).every(step), &Want::picture(1280, s.f.view()), ctl, |f| {
            let p = f.picture.context("no picture")?;
            looked += 1;
            t.add(f.index, &p, &apple::faces(&p, true, true)?)?;
            Ok(true)
        })
    })?;
    let tracks = t.finish();
    // the same person, before and after something in front
    let who = faces::group(&tracks, &Default::default());
    let all: std::collections::BTreeSet<usize> = who.iter().copied().collect();
    let ctl = Ctl { progress: &|_| {}, cancelled: &|| (c.cancelled)() };
    let mut people = vec![];
    for p in all {
        let mine: Vec<_> = tracks.iter().zip(&who).filter(|x| *x.1 == p).map(|x| x.0).collect();
        // one sighting of little confidence is a pattern in the leaves
        if !mine.iter().any(|t| t.samples.len() > 1 || t.samples.iter().any(|s| s.confidence >= 0.75)) {
            continue;
        }
        let mut v: Vec<(i64, Box2)> = mine.iter().flat_map(|t| t.samples.iter().map(|s| (s.frame, s.bounds))).collect();
        v.sort_by_key(|x| x.0);
        v.dedup_by_key(|x| x.0);
        // followed where it is not recognised for a moment (a turned head), and not beyond where it was seen first and last
        let (Some(lo), Some(hi)) = (v.first().map(|x| x.0), v.last().map(|x| x.0)) else { continue };
        let mut all = super::covering::complete(&s, &v, &ctl)?;
        all.retain(|x| (lo..=hi).contains(&x.0));
        let at = super::privacy::on_clip(&s, &all);
        if !at.is_empty() {
            people.push(at)
        }
    }
    Ok(Seen { people, to_source: s.to_source(here), shows: s.shows, here, looked })
}
pub(super) fn add(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let target = a.need("target")?;
    let id = target.strip_prefix("fx:").unwrap_or(target).parse::<Id>().ok();
    ensure!(
        !id.is_some_and(|f| seq.picture_fx().chain(app.project().groups.iter().flat_map(|g| &g.fx)).any(|e| e.id == f)),
        "{target} is an effect of a track, a timeline or a group: a face is found in the pictures of one clip; put the effect on the clip"
    );
    let (clip, f) = super::super::graphics::fx_of(&seq, target)?;
    let c0 = seq.clip(clip).cloned().context("clip")?;
    let e = c0.fx.iter().find(|x| x.id == f).cloned().context("fx")?;
    ensure!(e.masks.is_empty(), "{target} has outlines already, and all of them move together: delete them first (mask op=delete), or add the effect once more");
    let still = app.project().read_by(&c0).filter(|m| c0.kind == ClipKind::Media && m.info.is_still());
    let Seen { people, shows, here, to_source, looked } = match still {
        Some(m) => of_a_still(&seq, &c0, &m)?,
        None => of_a_movie(app, c, a, &seq, clip)?,
    };
    let n = people.len();
    let chosen = match a.get("point").and_then(Value::as_array) {
        Some(p) => {
            let p: Vec<f64> = p.iter().filter_map(Value::as_f64).collect();
            ensure!(p.len() == 2, "point: x, y from 0 to 1 of the frame");
            let q = geom::apply(&to_source, [p[0], p[1]]);
            // the one that is there, or the nearest within its own size
            let far = |v: &[(usize, Box2)]| -> f64 {
                v.iter().min_by_key(|x| x.0.abs_diff(here)).filter(|x| x.0.abs_diff(here) <= BRIDGE).map_or(f64::MAX, |x| {
                    let m = x.1.center();
                    ((q[0] - m[0] as f64) / x.1.w as f64).hypot((q[1] - m[1] as f64) / x.1.h as f64)
                })
            };
            let best = people.into_iter().min_by(|x, y| far(x).total_cmp(&far(y))).filter(|x| far(x) < 1.0);
            Some(best.with_context(|| format!("there is no face at {}, {} in clip:{clip} at {}", p[0], p[1], tc(&seq, shows[here].0)))?)
        }
        None => {
            let size = |v: &[(usize, Box2)]| v.iter().map(|x| (x.1.w * x.1.h) as f64).sum::<f64>();
            people.into_iter().max_by(|x, y| size(x).total_cmp(&size(y)))
        }
    };
    let at = chosen.with_context(|| format!("no face was found in clip:{clip} ({looked} pictures were looked at); outline it by hand with shape=ellipse"))?;
    let runs: Vec<_> = stretches(&at).iter().map(|r| calm(r)).collect();
    let seen: usize = runs.iter().map(Vec::len).sum();
    // as it is where it was asked for, else where it is largest
    let all: Vec<&(usize, Box2)> = runs.iter().flatten().collect();
    let b = all.iter().find(|x| x.0 == here).or(all.iter().max_by(|x, y| (x.1.w * x.1.h).total_cmp(&(y.1.w * y.1.h)))).map(|x| x.1).context("face")?;
    let (pos, scale) = keys(&shows, &runs, &b);
    // a detector tells the face from the brows to the chin: the outline has the forehead as well, and ends softly
    let m = b.center();
    let pts = pn_model::vector::ellipse([m[0], m[1] - 0.10 * b.h], [0.56 * b.w, 0.70 * b.h]);
    let (r, info) = app.mutate(a, "Face of effect", |p| {
            let new = p.new_id();
            let e = p.clip_mut(seq.id, clip)?.fx.iter_mut().find(|x| x.id == f).context("the effect is gone")?;
            ensure!(e.masks.is_empty(), "somebody gave {target} an outline meanwhile");
            let mut shape = pn_model::vector::VShape { name: "Face".into(), ..pn_model::vector::VShape::new(new, pts) };
            let soft = (0.10 * b.h * 1080.0).clamp(2.0, 120.0);
            shape.states.iter_mut().flat_map(|s| &mut s.points).for_each(|p| p.feather = [soft, soft]);
            super::super::comp::apply_shape(&mut shape, a)?;
            e.masks.push(Arc::new(shape));
            super::attach::put_keys(&mut e.mask_params, schemas::window(), "track_pos", &pos)?;
            super::attach::put_keys(&mut e.mask_params, schemas::window(), "track_scale", &scale)?;
            Ok(json!({"fx": format!("fx:{f}"), "shape": new}))
        })?;
    let mut out = with(info, r);
    out["face"] = json!([m[0], m[1], b.w, b.h]);
    out["seen"] = json!({"frames": seen, "of": shows.len()});
    if n > 1 {
        out["others"] = json!(n - 1)
    }
    Ok(out.into())
}
