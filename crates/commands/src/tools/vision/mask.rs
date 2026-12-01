//! `mask`: the outline of people and things, frame by frame, as windows of a node.
use super::*;
use crate::tools::color::find_window;
use pn_vision::frames::{Want, grab};
use pn_vision::mask::{self, Mask, MaskTrack, SegmentOptions, Subject, chosen, file, pick, pieces, segment, subject_at};
use pn_vision::object::{BoxSample, BoxTrack};
use pn_vision::track::{Dof, PlaneSample, PlaneTrack, Status, WindowBase};
use std::path::PathBuf;

pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "add" if a.str("shape") == Some("face") => super::face::add(app, c, a),
        "add" | "set" | "delete" | "place" | "get" => super::super::graphics::fx_mask(app, a),
        "object" => object(app, c, a),
        "make" => again(app, c, a),
        "list" => list(app, a),
        _ => remove(a),
    }
}
fn folder() -> PathBuf {
    cache_dir().join("masks")
}
fn remove(a: &Args) -> Result<Out> {
    let files = a.strings("files");
    ensure!(!files.is_empty(), "files: which masks? mask(op=list) shows them");
    for f in &files {
        let p = abs_path(f);
        ensure!(p.parent() == Some(folder().as_path()) && p.file_name().is_some_and(|n| pn_base::cache::made("masks", &n.to_string_lossy())), "{f} is not a mask file of Pounce");
        if a.bool("dry_run") != Some(true) {
            life::check()?;
            std::fs::remove_file(&p).with_context(|| f.clone())?;
            life::did(|| format!("{f} was removed"))
        }
    }
    Ok(json!({"removed": files}).into())
}
/// An outline window that a clip goes through.
struct Through {
    /// Clip, or its group.
    owner: Id,
    node: Id,
    window: Id,
    outline: Outline,
}
/// Outline windows of a clip and of its group.
fn outlines(p: &Project, c: &Clip) -> Vec<Through> {
    let group = p.groups.iter().filter(|g| c.group != 0 && g.id == c.group).flat_map(|g| [(g.id, &g.pre), (g.id, &g.post)]);
    let mut v = vec![];
    for (owner, grade) in std::iter::once((c.id, &c.grade)).chain(group) {
        for n in grade.iter().flat_map(|g| &g.nodes) {
            for w in n.windows.iter().filter(|w| w.kind == WindowType::Matte) {
                v.extend(w.outline.clone().map(|outline| Through { owner, node: n.id, window: w.id, outline }))
            }
        }
    }
    v
}
fn at_home(f: &Footage, o: &Outline) -> PathBuf {
    file(f.media.info.fingerprint, f.stream, o)
}
/// Masks of an outline that a clip needs and this Mac has not.
fn missing(s: &Shot, o: &Outline) -> Vec<Outline> {
    let (first, last) = s.used();
    pieces(o, first, last).into_iter().filter(|o| !at_home(&s.f, o).is_file()).collect()
}
/// Makes masks of clips.
fn produce(c: &Ctx, todo: &[(Shot, Outline)]) -> Result<()> {
    let share = shares(todo.iter().map(|(s, o)| (o.last - o.first + 1) as f64 / s.f.fps()));
    for ((s, o), (from, to)) in todo.iter().zip(share) {
        let part = Part { c, what: format!("segmenting {}", s.f.media.name), from, to };
        // clips of one media share pieces
        if at_home(&s.f, o).is_file() {
            continue;
        }
        let (src, media, stream, view) = (&s.f.src, s.f.media.info.fingerprint, s.f.stream, s.f.view());
        // a piece is what a name without a place and of a fixed length says; everything else has to be found
        let of_group = o.at.is_none() && o.last - o.first + 1 == mask::PIECE && o.first % mask::PIECE == 0;
        part.run(
            |ctl| if of_group { mask::make_piece(src, media, stream, view, o, ctl) } else { mask::make(src, media, stream, view, o, ctl) },
        )
        .with_context(|| format!("clip:{}", s.clip.id))?;
    }
    Ok(())
}
/// The group that a target names, and the node (0: the first one of the grade before the clips' own, made when there is none).
fn group_of(app: &App, seq: &Sequence, a: &Args) -> Result<Option<(Id, Id)>> {
    let Some(t) = a.str("target") else { return Ok(None) };
    let p = app.project();
    let group = |id: Id| p.groups.iter().any(|g| g.id == id);
    if let Some(id) = t.strip_prefix("group:") {
        let id = parse_id(id).filter(|id| group(*id)).with_context(|| format!("target: there is no {t}"))?;
        return Ok(Some((id, 0)));
    }
    Ok(match params::resolve(app, seq, t)? {
        params::Target::Node(k, n) if group(k) => Some((k, n)),
        _ => None,
    })
}
/// Clips of footage that go through the grade of a group.
fn members(app: &App, seq: &SequenceRef, group: Id) -> Result<Vec<Shot>> {
    let ids: Vec<Id> =
        seq.video.iter().flat_map(|t| &t.clips).filter(|c| c.group == group && c.kind == ClipKind::Media).map(|c| c.id).collect();
    ids.into_iter().map(|id| Shot::open(app, seq, id)).collect()
}
fn list(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let s = Shot::open(app, &seq, a.clip("clip", app, &seq)?)?;
    let pre = format!("{:016x}-{}-", s.f.media.info.fingerprint, s.f.stream);
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&pre)))
        .collect();
    files.sort();
    let files: Vec<Value> = files
        .iter()
        .map(|f| match MaskTrack::load(f, s.f.media.info.fingerprint) {
            Ok(t) => about(&s.f, &t, f),
            Err(e) => json!({"file": f, "error": format!("{e:#}")}),
        })
        .collect();
    let windows: Vec<Value> = outlines(&app.project(), &s.clip)
        .iter()
        .map(|x| json!({"window": format!("window:{}", x.window), "node": format!("node:{}/{}", x.owner, x.node), "outline": x.outline, "missing": !missing(&s, &x.outline).is_empty()}))
        .collect();
    Ok(json!({"clip": cid(s.clip.id), "windows": windows, "files": files}).into())
}
/// Masks that are not on this Mac, from what the windows say.
fn again(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    // a clip, or every clip of the group that a node belongs to
    let shots = match group_of(app, &seq, a)? {
        Some((g, _)) => members(app, &seq, g)?,
        None => vec![Shot::open(app, &seq, a.clip("clip", app, &seq)?)?],
    };
    let (mut todo, mut made) = (vec![], vec![]);
    for s in &shots {
        for x in outlines(&p, &s.clip) {
            let parts = missing(s, &x.outline);
            if !parts.is_empty() {
                made.push(format!("window:{}", x.window))
            }
            todo.extend(parts.into_iter().map(|o| (s.clone(), o)))
        }
    }
    made.sort();
    made.dedup();
    produce(c, &todo)?;
    // nothing in the project changed, but the picture did
    app.engine.playback.invalidate();
    Ok(json!({"clips": shots.iter().map(|s| cid(s.clip.id)).collect::<Vec<_>>(), "made": made}).into())
}
/// An outline window in the grade of a group: everything of a kind in each of its clips.
fn of_group(app: &App, c: &Ctx, a: &Args, seq: &SequenceRef, group: Id, node: Id) -> Result<Out> {
    ensure!(
        a.get("point").is_none() && a.get("from").is_none() && a.get("to").is_none(),
        "the window of a group is the outline of everybody (or everything) in each of its clips: point, from and to choose in one clip; use a node of that clip"
    );
    ensure!(
        matches!(a.str("shape"), None | Some("outline")),
        "shape: in the grade of a group only an outline can follow what each clip shows"
    );
    let of = match a.str("subject") {
        Some("each_person") => OutlineOf::EachPerson,
        Some("objects") => OutlineOf::Objects,
        _ => OutlineOf::People,
    };
    let o = mask::open(of, a.u32("size").unwrap_or(960));
    let shots = members(app, seq, group)?;
    ensure!(!shots.is_empty(), "no clip of this group shows footage");
    if a.bool("dry_run") != Some(true) {
        let todo: Vec<(Shot, Outline)> = shots.iter().flat_map(|s| missing(s, &o).into_iter().map(|o| (s.clone(), o))).collect();
        produce(c, &todo)?
    }
    let (w, info) = windows(app, a, seq, group, vec![o.clone()], node)?;
    let clips: Vec<String> = shots.iter().map(|s| cid(s.clip.id)).collect();
    let id = w.first().and_then(|w| w.strip_prefix("window:")).and_then(parse_id);
    let node = id.and_then(|w| find_window(&app.project(), &*app.seq(a).ok()?, w).ok()).map(|x| x.1);
    Ok(with(info, json!({"clips": clips, "subject": of, "outline": o, "window": w.first(), "windows": w, "node": node})).into())
}
fn about(f: &Footage, t: &MaskTrack, file: &std::path::Path) -> Value {
    json!({"file": file, "subject": t.subject, "instance": t.instance, "frames": f.span(t.first, t.first + t.len() as i64 - 1), "size": [t.w, t.h], "bytes": t.bytes()})
}
/// What a track is of, so that it can be found again: a place that only it covers.
fn outline(tracks: &[MaskTrack], k: usize, o: &Outline, here: i64) -> Option<Outline> {
    if tracks.len() == 1 && o.of == OutlineOf::People {
        return Some(o.clone());
    }
    let t = &tracks[k];
    let mut frames: Vec<i64> = (t.first..t.first + t.len() as i64).collect();
    frames.sort_by_key(|f| (f - here).abs());
    frames.into_iter().take(200).find_map(|f| {
        let m = t.get(f).filter(|m| m.area() > 5e-4)?;
        let others: Vec<Mask> = tracks.iter().enumerate().filter(|x| x.0 != k).filter_map(|x| x.1.get(f)).collect();
        let place = |i: usize| [((i as u32 % m.w) as f32 + 0.5) / m.w as f32, ((i as u32 / m.w) as f32 + 0.5) / m.h as f32];
        let own: Vec<usize> = (0..m.v.len()).filter(|i| m.v[*i] >= 250 && others.iter().all(|x| x.at(place(*i)) < 0.4)).collect();
        // the one nearest to the middle of them
        let n = own.len().max(1) as f32;
        let mid = own.iter().map(|i| place(*i)).fold([0.0f32; 2], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
        let d = |p: [f32; 2]| (p[0] - mid[0]).powi(2) + (p[1] - mid[1]).powi(2);
        let best = own.into_iter().map(place).min_by(|a, b| d(*a).total_cmp(&d(*b)))?;
        Some(Outline { at: Some(best), frame: f, ..o.clone() })
    })
}
fn object(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    if let Some((g, n)) = group_of(app, &seq, a)? {
        return of_group(app, c, a, &seq, g, n);
    }
    let s = Shot::open(app, &seq, a.clip("clip", app, &seq)?)?;
    let node = a.str("target").map(|t| node_of(app, &seq, t, s.clip.id)).transpose()?;
    let point = match a.get("point") {
        Some(_) => {
            let v: Vec<f64> = a.list("point").iter().filter_map(Value::as_f64).collect();
            ensure!(v.len() == 2, "point: [x, y] in fractions of the frame");
            Some([v[0], v[1]])
        }
        None => None,
    };
    let (first, end) = s.range(app, a)?;
    let at = s.index(app, a, "at")?.clamp(first, end);
    let here = s.shows[at].2;
    let place = point.map(|p| geom::apply(&s.to_source(at), p).map(|v| v as f32));
    let of = match (a.str("subject"), place) {
        (Some("each_person"), _) => OutlineOf::EachPerson,
        (Some("objects"), _) => OutlineOf::Objects,
        (None, Some(q)) => match subject_at(&s.f.src, here, s.f.view(), a.u32("size").unwrap_or(960), q)? {
            Some(Subject::Objects) => OutlineOf::Objects,
            Some(_) => OutlineOf::EachPerson,
            None => bail!("nothing was recognised at {} in the frame {}", a.get("point").unwrap_or(&Value::Null), tc(&seq, s.shows[at].0)),
        },
        _ => OutlineOf::People,
    };
    let h = (a.dur("handles", seq.rate)?.unwrap_or(Time::ZERO).max(Time::ZERO).secs() * s.f.fps()).round() as i64;
    let shown = s.shows[first..=end].iter().map(|x| x.2);
    let o = Outline {
        of,
        at: place,
        frame: if point.is_some() { here } else { 0 },
        first: (shown.clone().min().unwrap_or(0) - h).max(0),
        last: (shown.max().unwrap_or(0) + h).min(s.f.src.frame_count() - 1),
        size: a.u32("size").unwrap_or(960),
    };
    let dry = a.bool("dry_run") == Some(true);
    let one = of == OutlineOf::People || point.is_some();
    // made before?
    let known = one.then(|| MaskTrack::load(&at_home(&s.f, &o), s.f.media.info.fingerprint).ok()).flatten();
    let found: Vec<(Outline, MaskTrack)> = match known {
        Some(t) => vec![(o.clone(), t)],
        None => {
            let part = Part { c, what: "segmenting".into(), from: 0.0, to: 1.0 };
            let set = SegmentOptions { subject: of.into(), size: o.size, ..Default::default() };
            let tracks =
                part.run(|ctl| segment(&s.f.src, s.f.media.info.fingerprint, s.f.stream, o.first, o.last, s.f.view(), &set, ctl))?;
            let v: Vec<(Outline, MaskTrack)> = match (point, one) {
                (Some(p), _) => {
                    let masks: Vec<Mask> = tracks.iter().map(|t| t.get(here).unwrap_or_else(|| Mask::empty(t.w, t.h))).collect();
                    ensure!(
                        o.at.is_some_and(|q| pick(&masks, q).is_some()),
                        "nothing was recognised at [{}, {}] in the frame {}",
                        p[0],
                        p[1],
                        tc(&seq, s.shows[at].0)
                    );
                    chosen(tracks, &o).map(|t| (o.clone(), t)).into_iter().collect()
                }
                _ => {
                    let w: Vec<Option<Outline>> = (0..tracks.len()).map(|k| outline(&tracks, k, &o, here)).collect();
                    w.into_iter().zip(tracks).filter_map(|(o, t)| Some((o?, t))).collect()
                }
            };
            s.f.src.unchanged()?;
            for (o, t) in v.iter().filter(|_| !dry) {
                t.keep(o)?
            }
            v
        }
    };
    let mut out = vec![];
    for (o, t) in &found {
        let present = (o.first..=o.last).step_by(((o.last - o.first) / 400 + 1) as usize).map(|i| t.get(i)).collect::<Vec<_>>();
        let there: Vec<&Mask> = present.iter().flatten().filter(|m| m.area() > 5e-4).collect();
        let area = there.iter().map(|m| m.area() as f64).sum::<f64>() / there.len().max(1) as f64;
        out.push(with(
            about(&s.f, t, &at_home(&s.f, o)),
            json!({"outline": o, "present": round(there.len() as f64 / present.len().max(1) as f64, 3), "area": round(area, 4), "bounds_at": t.get(here).and_then(|m| m.bounds())}),
        ));
    }
    let mut res = json!({"clip": cid(s.clip.id), "subject": of, "at": s.time(at), "masks": out});
    if found.is_empty() {
        res["note"] = json!(match of {
            OutlineOf::Objects => "nothing stands out from the background in these frames",
            _ => "nobody was recognised in these frames; subject=objects finds things",
        });
        return Ok(res.into());
    }
    let masks: Vec<Mask> = found.iter().filter_map(|x| x.1.get(here)).collect();
    let images = vec![overlay(&s.f, here, &masks, format!("{} masks at {}", masks.len(), tc(&seq, s.shows[at].0)))?];
    if let Some(node) = node {
        let (w, info) = match a.str("shape") {
            Some("circle" | "linear") => {
                ensure!(found.len() == 1, "{} subjects were found; point chooses the one that gets the window", found.len());
                let (w, info) = window(app, a, &s, &found[0].1, (first, at, end), node)?;
                (vec![w], info)
            }
            _ => {
                // the largest ones
                let most = pn_render::mattes::MAX;
                let n = found.len();
                let mut list: Vec<(f32, Outline)> = found.into_iter().map(|(o, t)| (t.get(o.frame).map_or(0.0, |m| m.area()), o)).collect();
                list.sort_by(|a, b| b.0.total_cmp(&a.0));
                list.truncate(most);
                if n > most {
                    res["note"] = json!(format!("{n} subjects were found; the windows follow the {most} largest, point chooses one"));
                }
                windows(app, a, &seq, s.clip.id, list.into_iter().map(|x| x.1).collect(), node)?
            }
        };
        let id = w.first().and_then(|w| w.strip_prefix("window:")).and_then(parse_id);
        let home = match id {
            Some(w) => find_window(&app.project(), &*app.seq(a)?, w).ok().map(|x| x.1),
            None => None,
        };
        res = with(with(info, res), json!({"window": w.first(), "windows": w, "node": home}));
    }
    Ok(Out { json: res, images })
}
/// Outline windows in a node.
fn windows(app: &App, a: &Args, seq: &Sequence, owner: Id, list: Vec<Outline>, node: Id) -> Result<(Vec<String>, Value)> {
    let r = app.mutate(a, "Outline window", |p| {
        if let Some(then) = seq.clip(owner) {
            bound::same(p, seq.id, then, bound::Same::Part)?
        }
        let ids: Vec<Id> = list.iter().map(|_| p.new_id()).collect();
        ed::mutate_graph(p, seq.id, owner, node, |g| {
            let n = if node == 0 { g.nodes.first().map_or(0, |n| n.id) } else { node };
            let x = crate::there::node(g, n)?;
            ensure!(matches!(x.kind, NodeType::Corrector | NodeType::Fx), "only correctors and effects have windows");
            for (id, o) in ids.iter().zip(&list) {
                let mut w = Window { id: *id, kind: WindowType::Matte, outline: Some(o.clone()), ..Default::default() };
                w.params.set(schemas::window(), "softness", [0.0; 4], None)?;
                x.windows.push(w);
            }
            Ok(())
        })?;
        Ok(ids)
    });
    let (ids, info) = bound::kept(r, || "The outlines that were found are not kept with a project: mask(op=object) finds them again".into())?;
    Ok((ids.iter().map(|i| format!("window:{i}")).collect(), info))
}
/// Node address -> node of this clip (0 = the first one, made when the clip has no grade).
fn node_of(app: &App, seq: &Sequence, t: &str, clip: Id) -> Result<Id> {
    match params::resolve(app, seq, t)? {
        params::Target::Node(k, n) if k == clip => Ok(n),
        params::Target::Node(k, _) => bail!("target: node of clip:{k}, but the mask is of clip:{clip}"),
        _ => bail!("target: use a node address, node:{clip}/<node> or node:<group>/<node> (group:<id> for its first one)"),
    }
}
/// A window that follows the box of a mask.
fn window(app: &App, a: &Args, s: &Shot, t: &MaskTrack, (first, at, end): (usize, usize, usize), node: Id) -> Result<(String, Value)> {
    // boxes of the shown frames; where the subject is missing the last known one stays
    let mut samples: Vec<(usize, Option<geom::Box2>)> = (first..=end).map(|i| (i, t.get(s.shows[i].2).and_then(|m| m.bounds()))).collect();
    let known: Vec<usize> = samples.iter().filter(|x| x.1.is_some()).map(|x| x.0).collect();
    let start = *known.iter().min_by_key(|i| i.abs_diff(at)).context("the subject is in none of the frames")?;
    for k in 0..samples.len() {
        if samples[k].1.is_none() {
            let i = samples[k].0;
            let near = known.iter().min_by_key(|j| j.abs_diff(i)).copied().unwrap_or(start);
            samples[k].1 = t.get(s.shows[near].2).and_then(|m| m.bounds())
        }
    }
    // in places of the timeline's frame
    let place = |i: usize, b: &geom::Box2| -> geom::Box2 {
        let m = geom::inverse(&s.to_source(i));
        let c: Vec<P2> =
            [(b.x, b.y), (b.r(), b.y), (b.r(), b.b()), (b.x, b.b())].iter().map(|p| geom::apply(&m, [p.0 as f64, p.1 as f64])).collect();
        let q = geom::bounds(&c);
        geom::Box2::new(q[0] as f32, q[1] as f32, (q[2] - q[0]) as f32, (q[3] - q[1]) as f32)
    };
    let boxes = BoxTrack {
        reference: start as i64,
        aspect: s.aspect(),
        samples: calm(
            samples
                .iter()
                .map(|(i, b)| BoxSample {
                    frame: *i as i64,
                    bounds: place(*i, &b.unwrap_or(geom::Box2::FULL)),
                    status: Status::Tracked,
                    confidence: 1.0,
                })
                .collect(),
        ),
    };
    let b = boxes.at(start as i64).context("no box")?.bounds;
    let plane: PlaneTrack = boxes.plane().context("no box")?;
    let keys: Vec<(Time, i64)> = plane.samples.iter().map(|x: &PlaneSample| (s.shows[x.frame as usize].1, x.frame)).collect();
    // the outline of a box is soft enough: two pixels of a 1080-line picture
    let keys = plane.window_keys(&keys, WindowBase::default(), 2e-3);
    let kind = if a.str("shape") == Some("linear") { WindowType::Linear } else { WindowType::Circle };
    // a circle around a box is larger than one inside it
    let grow = if kind == WindowType::Circle { 1.2 } else { 1.05 };
    let c = b.center();
    let r = app.mutate(a, "Window around the subject", |p| {
        bound::same(p, s.seq.id, &s.clip, bound::Same::Part)?;
        let id = p.new_id();
        ed::mutate_graph(p, s.seq.id, s.clip.id, node, |g| {
            let n = if node == 0 { g.nodes.first().map_or(0, |n| n.id) } else { node };
            let x = crate::there::node(g, n)?;
            ensure!(matches!(x.kind, NodeType::Corrector | NodeType::Fx), "only correctors and effects have windows");
            let mut w = Window { id, kind, ..Default::default() };
            let sc = schemas::window();
            w.params.set(sc, "center", [c[0], c[1], 0.0, 0.0], None)?;
            w.params.set(sc, "size", [b.w * 0.5 * grow, b.h * 0.5 * grow, 0.0, 0.0], None)?;
            keys.apply(&mut w, Dof { rotate: false, ..Dof::SIMILARITY })?;
            x.windows.push(w);
            Ok(())
        })?;
        Ok(id)
    });
    let (id, info) = bound::kept(r, || "What was found is not kept: mask(op=object) looks again".into())?;
    Ok((format!("window:{id}"), info))
}
/// Boxes without the flicker of an outline: the mean over a third of a second, shorter at the ends.
fn calm(v: Vec<BoxSample>) -> Vec<BoxSample> {
    const R: usize = 5;
    (0..v.len())
        .map(|i| {
            let r = R.min(i).min(v.len() - 1 - i);
            let w = &v[i - r..=i + r];
            let m = |f: fn(&geom::Box2) -> f32| w.iter().map(|x| f(&x.bounds)).sum::<f32>() / w.len() as f32;
            BoxSample { bounds: geom::Box2::new(m(|b| b.x), m(|b| b.y), m(|b| b.w), m(|b| b.h)), ..v[i] }
        })
        .collect()
}
/// The frame with its masks in colour.
fn overlay(f: &Footage, frame: i64, masks: &[Mask], label: String) -> Result<Image> {
    let p = grab(&f.src, frame, &Want::picture(960, f.view()))?.picture.context("no picture")?;
    let rgb = p.rgb();
    let (w, h) = (p.w, p.h);
    const INK: [[f32; 3]; 6] = [[1.0, 0.25, 0.2], [0.2, 0.7, 1.0], [0.3, 0.9, 0.3], [1.0, 0.8, 0.2], [0.8, 0.4, 1.0], [0.2, 0.9, 0.85]];
    let px = (0..w * h)
        .map(|i| {
            let uv = [((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32];
            let mut c: [f32; 3] = std::array::from_fn(|k| rgb[i as usize * 3 + k] as f32 / 255.0);
            for (n, m) in masks.iter().enumerate() {
                let a = m.at(uv) * 0.55;
                c = std::array::from_fn(|k| c[k] + (INK[n % INK.len()][k] - c[k]) * a);
            }
            [c[0], c[1], c[2], 1.0]
        })
        .collect();
    let img = pn_media::Image { w, h, px, color_space: "rec709".into() };
    Ok(Image { bytes: pn_media::encode_image(&img, pn_media::ImageFormat::Jpeg, 0.85)?, mime: "image/jpeg", label })
}
