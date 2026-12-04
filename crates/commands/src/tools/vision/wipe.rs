//! `mask` op=wipe: a thing that passes the frame wipes it (trans-matte). When it has left a place for the last time, the next clip is seen there: those moments
//! are a picture, and the picture drives an image wipe.
use super::*;
use pn_media::{Image, ImageFormat};
use std::path::PathBuf;
use pn_vision::mask::{Mask, MaskTrack, SegmentOptions, Subject, chosen, file, segment, subject_at};

/// Longest side of the picture.
const SIZE: u32 = 960;
/// Less of the frame than this says nothing about the rest of it.
const LEAST: f64 = 0.05;

pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let name = a.need("target")?;
    let x = name.strip_prefix("transition:").or_else(|| name.strip_prefix("clip:")).unwrap_or(name);
    let (id, edge) = x.split_once('.').unwrap_or((x, "head"));
    let id = parse_id(id).with_context(|| format!("target: '{name}' is not an edit; use transition:12.head"))?;
    ensure!(matches!(edge, "head" | "tail"), "target: '{name}' is not an edit; use transition:{id}.head or transition:{id}.tail");
    ensure!(seq.clip(id).is_some(), "target: there is no clip:{id}");
    let (home, head) = ed::home_of(&seq, id, edge == "head");
    let k = seq.clip(home).context("target")?;
    let t = if head { k.head.as_ref() } else { k.tail.as_ref() };
    let t = t.cloned().with_context(|| format!("there is no transition on {name} yet: put one there, as long as the thing takes to pass (transition op=set, type=matte_wipe)"))?;
    let (track, i, _) = seq.find(home).context("target")?;
    ensure!(head, "{name} is the end of a clip that nothing follows: there is nothing to wipe to");
    let before = track.adjacent_prev(i).with_context(|| format!("nothing lies before clip:{home}: there is nothing that could be wiped away"))?.id;
    let rate = seq.rate;
    // the frames of the transition
    let from = k.start - t.dur.mul_f64(t.align as f64);
    let n = rate.to_frame_round(t.dur).max(2);
    // the clip as it goes on behind the cut
    let mut s = Shot::open(app, &seq, before)?;
    let more = (from + t.dur - s.clip.end()).max(Time::ZERO);
    if more > Time::ZERO {
        let mut long = (*s.clip).clone();
        long.dur += more;
        s.shows = pn_vision::keys::clip_frames(&long, rate, s.f.src.as_ref()).into_iter().map(|(key, frame)| (key - long.key_origin + long.start, key, frame)).collect();
        s.clip = Arc::new(long);
    }
    let end = s.f.src.frame_count() - 1;
    let all: Vec<(i64, usize)> = (0..s.shows.len())
        .filter_map(|j| {
            let f = rate.to_frame_round(s.shows[j].0 - from);
            (0..n).contains(&f).then_some((f, j))
        })
        .collect();
    ensure!(all.len() >= 2, "{name} leaves no frame of clip:{before} in which something could pass");
    let frame = |j: usize| s.shows[j].2.clamp(0, end);
    let (lo, hi) = (all.iter().map(|x| frame(x.1)).min().unwrap_or(0), all.iter().map(|x| frame(x.1)).max().unwrap_or(0));
    // the thing
    let at = match a.get("at") {
        Some(_) => s.index(app, a, "at")?,
        None => all[all.len() / 2].1,
    };
    let point = match a.get("point") {
        Some(_) => {
            let v: Vec<f64> = a.list("point").iter().filter_map(Value::as_f64).collect();
            ensure!(v.len() == 2, "point: [x, y] in fractions of the frame");
            Some(geom::apply(&s.to_source(at), [v[0], v[1]]).map(|v| v as f32))
        }
        None => None,
    };
    let size = a.u32("size").unwrap_or(640);
    let subject = match (a.str("subject"), point) {
        (Some("people"), _) => Subject::People,
        (Some("each_person"), _) => Subject::EachPerson,
        (Some("objects"), _) => Subject::Objects,
        (Some(x), _) => bail!("subject: {x} does not pass the frame; people, each_person or objects"),
        (None, Some(q)) => subject_at(&s.f.src, frame(at), s.f.view(), size, q)?.with_context(|| format!("nothing was recognised at {} in the frame {}", a.get("point").unwrap_or(&Value::Null), tc(&seq, s.shows[at].0)))?,
        (None, None) => Subject::Objects,
    };
    let of = match subject {
        Subject::People => OutlineOf::People,
        Subject::EachPerson => OutlineOf::EachPerson,
        _ => OutlineOf::Objects,
    };
    let o = Outline { of, at: point, frame: if point.is_some() { frame(at) } else { 0 }, first: lo, last: hi, size, quad: None };
    // made before?
    let t_of = match MaskTrack::load(&file(s.f.media.pictured(), s.f.stream, &o), s.f.media.pictured()) {
        Ok(t) => t,
        Err(_) => {
            let part = Part { c, what: "segmenting".into(), from: 0.0, to: 0.95 };
            let set = SegmentOptions { subject, size, ..Default::default() };
            let tracks = part.run(|ctl| segment(&s.f.src, s.f.media.pictured(), s.f.stream, lo, hi, s.f.view(), &set, ctl))?;
            let t = chosen(tracks, &o).context("nothing that passes was recognised in these frames; subject and point say what it is")?;
            s.f.src.unchanged()?;
            t.keep(&o)?;
            t
        }
    };
    let (w, h) = pn_vision::frames::fit_size(seq.width.max(1), seq.height.max(1), SIZE);
    let masks: Vec<(i64, Mask, geom::Mat3)> = all.iter().filter_map(|(f, j)| Some((*f, t_of.get(frame(*j))?, s.to_source(*j)))).collect();
    let (passed, share) = passed(&masks, n, w, h);
    ensure!(
        share >= LEAST,
        "what passes covers {:.1} % of the frame in all: too little to wipe it. A longer transition, or something larger (point picks it)",
        share * 100.0
    );
    let mut res = json!({"edit": format!("transition:{home}.head"), "from": cid(before), "to": cid(home), "covers": round(share, 3), "frames": n});
    if a.bool("dry_run") == Some(true) {
        return Ok(res.into());
    }
    // the picture lies beside the project, as what was rendered in place does
    ensure!(!p.path.is_empty(), "the project has no place yet: save it, so that the picture of the wipe can lie beside it");
    let dir = PathBuf::from(&p.path).parent().unwrap_or(std::path::Path::new("/")).join("Wipes");
    let path = pn_engine::job::free_path(&dir.join(format!("Wipe {home}.png")));
    crate::files::allowed(app, &path, false)?;
    life::check()?;
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot make {}", dir.display()))?;
    let img = Image { w, h, px: passed.iter().map(|v| [*v, *v, *v, 1.0]).collect(), color_space: "rec709".into() };
    // never over anything: what has the name by then keeps it, and the picture gets the next one
    let path = write_output(&path, &pn_media::encode_image(&img, ImageFormat::Png16, 1.0)?, Taken::Number)?;
    let m = pn_engine::import::item(&path)?;
    let sid = seq.id;
    let r = app.mutate(a, "Wipe by what passes", |p| {
        let media = p.add_media(MediaItem { bin: p.media.get(&s.clip.media).map_or(0, |m| m.bin), ..m.clone() });
        let clip = p.clip_mut(sid, home)?;
        let tr = clip.head.as_mut().context("the transition is gone")?;
        let d = schemas::transition("matte_wipe").context("transition")?;
        let mut params = ParamSet::default();
        for id in ["softness", "border", "border_color", "missing"] {
            if tr.kind == "matte_wipe" || ["border", "border_color", "missing"].contains(&id) {
                params.take(id, &tr.params)
            }
        }
        if tr.kind != "matte_wipe" {
            params.set_f(d, "softness", 3.0)?;
        }
        // evenly: when a place is wiped is what the picture says
        params.set_json(d, "ease", &json!("linear"), None)?;
        // (a wipe fills the frame as the picture does that was made for it)
        params.set_json(d, "fit", &json!("stretch"), None)?;
        params.set_text("media", &format!("media:{media}"));
        tr.kind = "matte_wipe".into();
        tr.params = params;
        Ok(media)
    });
    let (media, info) = match r {
        Ok(x) => x,
        Err(e) => {
            // nothing uses it
            let _ = std::fs::remove_file(&path);
            return Err(e);
        }
    };
    res["media"] = json!(mid(media));
    res["path"] = json!(path);
    Ok(with(info, res).into())
}
/// For every place of the frame the share of the transition after which what passes has left it for the last time; a place that it never covers goes with the
/// nearest one that it does. And how much of the frame it covers. `masks`: frame of the transition, what covers, frame -> picture of the mask (0..1).
fn passed(masks: &[(i64, Mask, geom::Mat3)], n: i64, w: u32, h: u32) -> (Vec<f32>, f64) {
    let (w, h) = (w as usize, h as usize);
    let mut at = vec![-1f32; w * h];
    for (f, m, to) in masks {
        for y in 0..h {
            for x in 0..w {
                let q = geom::apply(to, [(x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64]);
                if (0.0..=1.0).contains(&q[0]) && (0.0..=1.0).contains(&q[1]) && m.at([q[0] as f32, q[1] as f32]) > 0.5 {
                    at[y * w + x] = at[y * w + x].max((*f + 1) as f32 / n as f32)
                }
            }
        }
    }
    let share = at.iter().filter(|v| **v >= 0.0).count() as f64 / at.len().max(1) as f64;
    if share == 0.0 {
        return (vec![1.0; w * h], 0.0);
    }
    // where the nearest one is, carried along the rows and the columns and back (a distance transform of two passes)
    let mut near: Vec<Option<(i32, i32)>> = at.iter().enumerate().map(|(i, v)| (*v >= 0.0).then_some(((i % w) as i32, (i / w) as i32))).collect();
    let d = |x: usize, y: usize, p: (i32, i32)| (x as i32 - p.0).pow(2) + (y as i32 - p.1).pow(2);
    let mut take = |x: usize, y: usize, dx: i32, dy: i32| {
        let (u, v) = (x as i32 + dx, y as i32 + dy);
        if u < 0 || v < 0 || u >= w as i32 || v >= h as i32 {
            return;
        }
        if let Some(p) = near[v as usize * w + u as usize] {
            let own = &mut near[y * w + x];
            if own.is_none_or(|o| d(x, y, p) < d(x, y, o)) {
                *own = Some(p)
            }
        }
    };
    for _ in 0..2 {
        for y in 0..h {
            (0..w).for_each(|x| [(-1, 0), (0, -1), (-1, -1), (1, -1)].into_iter().for_each(|(a, b)| take(x, y, a, b)));
            (0..w).rev().for_each(|x| take(x, y, 1, 0))
        }
        for y in (0..h).rev() {
            (0..w).rev().for_each(|x| [(1, 0), (0, 1), (1, 1), (-1, 1)].into_iter().for_each(|(a, b)| take(x, y, a, b)));
            (0..w).for_each(|x| take(x, y, -1, 0))
        }
    }
    let out = near.iter().map(|p| p.map_or(1.0, |(x, y)| at[y as usize * w + x as usize].max(0.0))).collect();
    (out, share)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A disc that goes from left to right at an even pace: a place is wiped when the disc's rim has left it; beside its way places go with it.
    #[test]
    fn a_place_is_wiped_when_what_passes_has_left_it() {
        let (w, h) = (160u32, 90u32);
        let n = 20i64;
        // middle of the disc in frame f, radius: shares of the width
        let mid = |f: i64| (f as f64 + 0.5) / n as f64 * 1.4 - 0.2;
        let r = 0.18;
        let disc = |f: i64| Mask { w, h, v: (0..w * h).map(|i| { let (x, y) = (((i % w) as f64 + 0.5) / w as f64, ((i / w) as f64 + 0.5) / w as f64); if (x - mid(f)).hypot(y - 0.28) < r { 255 } else { 0 } }).collect() };
        let masks: Vec<_> = (0..n).map(|f| (f, disc(f), geom::Mat3::ID)).collect();
        let (v, share) = passed(&masks, n, w, h);
        assert!((0.55..0.75).contains(&share), "{share}");
        for x in (4..w as usize - 30).step_by(9) {
            // on its way: the last frame in which the disc's left rim has not passed it
            let u = (x as f64 + 0.5) / w as f64;
            let last = (0..n).filter(|f| (u - mid(*f)).abs() < r).max().unwrap();
            let got = v[50 * w as usize + x];
            assert!((got - (last + 1) as f32 / n as f32).abs() < 0.051, "{x}: {got} instead of frame {last}");
        }
        // off its way: not before the one on its way that is nearest, and later the further right
        let row: Vec<f32> = (4..w as usize - 30).step_by(9).map(|x| v[3 * w as usize + x]).collect();
        assert!(row.windows(2).all(|p| p[1] >= p[0]) && row[0] > 0.0 && row[row.len() - 1] > row[0] + 0.4, "{row:?}");
        // what lies elsewhere in the picture lies elsewhere in the frame
        let half = geom::Mat3([0.5, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
        let (z, _) = passed(&masks.iter().map(|m| (m.0, m.1.clone(), half)).collect::<Vec<_>>(), n, w, h);
        assert!((z[50 * w as usize + 100] - v[50 * w as usize + 50]).abs() < 0.06, "{} {}", z[50 * w as usize + 100], v[50 * w as usize + 50]);
        assert_eq!(passed(&[], n, w, h).1, 0.0);
    }
}
