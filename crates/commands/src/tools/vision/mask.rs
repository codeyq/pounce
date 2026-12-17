//! `mask`: the outline of people and things, frame by frame, as windows of a node.
use super::*;
use crate::tools::color::find_window;
use pn_vision::frames::{Want, grab};
use pn_vision::mask::{self, Mask, MaskTrack, Named, Subject, asked, file, named, pieces, segment, subject_at};
use pn_vision::object::{BoxSample, BoxTrack};
use pn_vision::track::{Dof, PlaneSample, PlaneTrack, Status, WindowBase};
use std::path::PathBuf;

pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "add" if a.str("shape") == Some("face") => super::face::add(app, c, a),
        "add" | "set" | "delete" | "place" | "get" => super::super::graphics::fx_mask(app, a),
        "object" => object(app, c, a),
        "cut_out" => super::front::cut_out(app, c, a),
        "wipe" => super::wipe::run(app, c, a),
        "make" => again(app, c, a),
        "paint" => paint(app, a),
        "paint_clear" => paint_clear(app, a),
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
    file(f.media.pictured(), f.stream, o)
}
/// Masks of an outline that a clip needs and this Mac has not.
fn missing(s: &Shot, o: &Outline) -> Vec<Outline> {
    let (first, last) = s.used();
    let Some(o) = o.in_photo(s.f.media.id) else { return vec![] };
    pieces(&o, first, last).into_iter().filter(|o| !at_home(&s.f, o).is_file()).collect()
}
/// Whether the masks of an outline that a clip needs are there as this version finds them (`mask::WAY`).
fn today(s: &Shot, o: &Outline) -> bool {
    let (first, last) = s.used();
    o.in_photo(s.f.media.id).is_none_or(|o| pieces(&o, first, last).iter().all(|o| MaskTrack::is_of_today(&at_home(&s.f, o))))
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
        let (src, media, stream, view) = (&s.f.src, s.f.media.pictured(), s.f.stream, s.f.view());
        // a piece is what a name without a place and of a fixed length says; everything else has to be found
        // (one of a list is had from the list again, of a photo too)
        let of_group = s.f.media.info.is_still() && !o.listed || mask::is_piece(o);
        part.run(
            |ctl| if of_group { mask::make_piece(src, media, stream, view, o, ctl) } else { mask::make(src, media, stream, view, o, ctl) },
        )
        .with_context(|| format!("clip:{}", s.clip.id))?;
    }
    Ok(())
}
/// Finds what an outline asks for in each of these photos where that was not done before; how much of them it covers.
pub(in crate::tools) fn in_photos(app: &App, c: &Ctx, seq: &SequenceRef, clips: &[Id], o: &Outline) -> Result<Vec<f32>> {
    let shots: Vec<Shot> = clips.iter().map(|id| Shot::seen(app, seq, *id)).collect::<Result<_>>()?;
    let todo: Vec<(Shot, Outline)> = shots.iter().flat_map(|s| missing(s, o).into_iter().map(|o| (s.clone(), o))).collect();
    produce(c, &todo)?;
    let covers = |s: &Shot| {
        let o = o.in_photo(s.f.media.id)?;
        MaskTrack::load(&at_home(&s.f, &mask::piece(&o, s.shows[0].2)), s.f.media.pictured()).ok()?.get(s.shows[0].2).map(|m| m.area())
    };
    Ok(shots.iter().map(|s| covers(s).unwrap_or(0.0)).collect())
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
    ids.into_iter().map(|id| Shot::seen(app, seq, id)).collect()
}
fn list(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let s = Shot::seen(app, &seq, a.clip("clip", app, &seq)?)?;
    let pre = format!("{:016x}-{}-", s.f.media.pictured(), s.f.stream);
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
        .map(|f| match MaskTrack::load(f, s.f.media.pictured()) {
            Ok(t) => about(&s.f, &t, f),
            Err(e) => json!({"file": f, "error": format!("{e:#}")}),
        })
        .collect();
    let windows: Vec<Value> = outlines(&app.project(), &s.clip)
        .iter()
        .map(|x| json!({"window": format!("window:{}", x.window), "node": format!("node:{}/{}", x.owner, x.node), "outline": x.outline, "missing": !missing(&s, &x.outline).is_empty(), "earlier": missing(&s, &x.outline).is_empty() && !today(&s, &x.outline)}))
        .collect();
    Ok(json!({"clip": cid(s.clip.id), "windows": windows, "files": files}).into())
}
/// How near everything in the pictures of a clip is, guessed, or the sky in them: as windows of a node, when there is one.
fn of_whole(app: &App, c: &Ctx, a: &Args, s: &Shot, node: Option<Id>) -> Result<Out> {
    ensure!(
        ["point", "text", "from", "to", "handles", "size"].iter().all(|k| a.get(k).is_none()) && matches!(a.str("shape"), None | Some("outline")),
        "the depth and the sky are of everything in the picture: subject=depth and sky take clip, target and at"
    );
    let sky = a.str("subject") == Some("sky");
    let o = if sky { mask::sky() } else { mask::depth() };
    if a.bool("dry_run") != Some(true) {
        let todo: Vec<(Shot, Outline)> = missing(s, &o).into_iter().map(|o| (s.clone(), o)).collect();
        produce(c, &todo)?;
        app.engine.playback.invalidate()
    }
    let seq = s.seq.clone();
    let at = s.index(app, a, "at")?;
    let map = MaskTrack::load(&at_home(&s.f, &mask::piece(&o, s.shows[at].2)), s.f.media.pictured()).ok().and_then(|t| t.get(s.shows[at].2));
    let images = match &map {
        Some(m) => vec![overlay(&s.f, s.shows[at].2, std::slice::from_ref(m), if sky { format!("sky at {}", tc(&seq, s.shows[at].0)) } else { format!("depth at {}, a guess: the brighter the nearer", tc(&seq, s.shows[at].0)) })?],
        None => vec![],
    };
    let mut res = json!({"clip": cid(s.clip.id), "subject": o.of, "source": if sky { "found" } else { "guess" }, "at": s.time(at), "outline": o, "note": if sky { "found by what every place and its surroundings look like, and by its colours: look at it" } else { "a guess from the pictures (what moves more when the camera moves, what stands lower, what lies in haze): it orders what is near and far and measures no distances" }});
    if sky {
        res["covers"] = json!(map.as_ref().map(|m| round(m.area() as f64, 3)))
    }
    if let Some(node) = node {
        let (w, info) = windows(app, a, &seq, s.clip.id, vec![o], node)?;
        let id = w.first().and_then(|w| w.strip_prefix("window:")).and_then(parse_id);
        let home = id.and_then(|w| find_window(&app.project(), &*app.seq(a).ok()?, w).ok()).map(|x| x.1);
        res = with(with(info, res), json!({"window": w.first(), "windows": w, "node": home}));
    }
    Ok(Out { json: res, images })
}
/// Masks that are not on this Mac, from what the windows say.
fn again(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    // a clip, or every clip of the group that a node belongs to
    let shots = match group_of(app, &seq, a)? {
        Some((g, _)) => members(app, &seq, g)?,
        None => {
            // (a node says whose it is)
            let of_node = match a.str("target").filter(|_| a.bool("again") == Some(true) && a.get("clip").is_none()) {
                Some(t) => match params::resolve(app, &seq, t)? {
                    params::Target::Node(k, _) => Some(k),
                    _ => {
                        let clip = "<clip>";
                        bail!("target: use a node address, node:{clip}/<node> or node:<group>/<node> (group:<id> for its first one)")
                    }
                },
                None => None,
            };
            vec![Shot::seen(app, &seq, match of_node { Some(id) => id, None => a.clip("clip", app, &seq)? })?]
        }
    };
    if a.bool("again") == Some(true) {
        return anew(app, c, a, &seq, &shots);
    }
    let (mut todo, mut made) = (vec![], vec![]);
    for s in &shots {
        for x in outlines(&p, &s.clip) {
            let parts = missing(s, &x.outline);
            if !parts.is_empty() {
                made.push(format!("window:{}", x.window))
            }
            todo.extend(parts.into_iter().map(|o| (s.clone(), o)))
        }
        // what its effects go by, or what was asked for
        let mut wanted = pn_render::mattes::wanted(&p, &s.clip);
        wanted.extend(asked_for(a, &s.clip).filter(|o| !wanted.contains(o)));
        for o in wanted {
            let parts = missing(s, &o);
            if !parts.is_empty() {
                made.push(called(&o, &s.clip))
            }
            todo.extend(parts.into_iter().map(|o| (s.clone(), o)))
        }
    }
    made.sort();
    made.dedup();
    produce(c, &todo)?;
    // nothing in the project changed, but the picture did
    app.engine.playback.invalidate();
    let mut o = json!({"clips": shots.iter().map(|s| cid(s.clip.id)).collect::<Vec<_>>(), "made": made});
    if !made.is_empty() {
        o["note"] = json!("found as this version finds them: where an earlier version had made them they may lie otherwise, look at them")
    }
    Ok(o.into())
}
/// What was asked for by its kind, as the effects of this clip would have it.
fn asked_for(a: &Args, c: &Clip) -> Option<Outline> {
    let o = match a.str("subject") {
        Some("depth") => mask::depth(),
        Some("sky") => mask::sky(),
        Some("faces") => mask::faces(),
        _ => return None,
    };
    Some(Outline { way: c.way, ..o })
}
fn called(o: &Outline, c: &Clip) -> String {
    let what = match o.of {
        OutlineOf::Depth => "depth",
        OutlineOf::Sky => "sky",
        OutlineOf::Faces => "faces",
        OutlineOf::Surface => "surface",
        OutlineOf::People => "people",
        _ => "things",
    };
    format!("{what} of {}", cid(c.id))
}
/// `again`: masks that are there, too, as this version finds them (`mask::WAY`): those of the outlines of a clip or of a group, or of one node of it, and what the effects of the clip go by. One step; the
/// masks from before keep their files, and undo brings them back. What this version found itself already is left alone.
fn anew(app: &App, c: &Ctx, a: &Args, seq: &SequenceRef, shots: &[Shot]) -> Result<Out> {
    use crate::tools::photo::parts;
    let p = app.project();
    let group = group_of(app, seq, a)?;
    let only = match (group, a.str("target"), shots) {
        (Some((_, n)), _, _) => Some(n).filter(|n| *n != 0),
        (None, Some(t), [s]) => Some(node_of(app, seq, t, s.clip.id)?),
        _ => None,
    };
    let meant = |owner: Id, node: Id, s: &Shot| owner == group.map_or(s.clip.id, |g| g.0) && only.is_none_or(|n| n == node);
    let (mut todo, mut made) = (vec![], vec![]);
    // (an outline of a group is made again in each of its clips when it is of an earlier version in one)
    let (mut windows, mut clips, mut things, mut leads) = (std::collections::BTreeSet::new(), vec![], vec![], Default::default());
    for s in shots {
        windows.extend(outlines(&p, &s.clip).iter().filter(|x| meant(x.owner, x.node, s) && !today(s, &x.outline)).map(|x| (x.owner, x.node, x.window)))
    }
    for s in shots {
        for x in outlines(&p, &s.clip).into_iter().filter(|x| windows.contains(&(x.owner, x.node, x.window))) {
            made.push(format!("window:{}", x.window));
            todo.extend(missing(s, &Outline { way: mask::WAY, ..x.outline }).into_iter().map(|o| (s.clone(), o)))
        }
        // (a surface is followed by the corners that somebody set: `fx op=corners` does it anew)
        let mut wanted: Vec<Outline> = if only.is_none() { pn_render::mattes::wanted(&p, &s.clip) } else { vec![] };
        wanted.extend(asked_for(a, &s.clip).filter(|o| !wanted.contains(o)));
        wanted.retain(|o| o.of != OutlineOf::Surface);
        if wanted.iter().any(|o| !today(s, o)) {
            clips.push(s.clip.id);
            for o in wanted {
                made.push(called(&o, &s.clip));
                todo.extend(missing(s, &Outline { way: mask::WAY, ..o }).into_iter().map(|o| (s.clone(), o)))
            }
        }
        // what was pressed on in a photo is a stroke of its own
        for (owner, node, w) in parts::things(&p, &s.clip).into_iter().filter(|x| meant(x.0, x.1, s)) {
            for (i, _) in w.paint.iter().enumerate().filter(|(_, t)| t.media == s.f.media.id) {
                if let Some(t) = parts::found_again(&p, &w, i, &s.f.media, &mut leads)? {
                    made.push(format!("window:{}", w.id));
                    things.push((owner, node, w.id, i, t))
                }
            }
        }
    }
    made.sort();
    made.dedup();
    produce(c, &todo)?;
    let answer = json!({"clips": shots.iter().map(|s| cid(s.clip.id)).collect::<Vec<_>>(), "made": made});
    if made.is_empty() {
        return Ok(with(answer, json!({"note": "everything is as this version finds it already"})).into());
    }
    let r = app.mutate(a, "Make outlines again", |p| {
        for s in shots {
            bound::same(p, seq.id, &s.clip, bound::Same::Part)?
        }
        for id in &clips {
            p.clip_mut(seq.id, *id)?.way = mask::WAY
        }
        let mut of: std::collections::BTreeMap<Id, Vec<(Id, Id, Option<(usize, MaskStroke)>)>> = Default::default();
        windows.iter().for_each(|(o, n, w)| of.entry(*o).or_default().push((*n, *w, None)));
        things.iter().for_each(|(o, n, w, i, t)| of.entry(*o).or_default().push((*n, *w, Some((*i, t.clone())))));
        for (owner, list) in of {
            let node = list[0].0;
            ed::mutate_graph(p, seq.id, owner, node, |g| {
                for (n, w, t) in &list {
                    let w = crate::there::node(g, *n)?.windows.iter_mut().find(|x| x.id == *w).context("the window is gone")?;
                    match t {
                        None => w.outline.as_mut().context("the window is gone")?.way = mask::WAY,
                        Some((i, t)) => *w.paint.get_mut(*i).context("the window is gone")? = Arc::new(t.clone()),
                    }
                }
                Ok(())
            })?
        }
        Ok(())
    });
    let (_, info) = bound::kept(r, || "What was found again is not kept with a project: mask(op=make, again=true) finds it once more".into())?;
    app.engine.playback.invalidate();
    Ok(with(with(info, answer), json!({"note": "found as this version finds them; undo brings back those from before"})).into())
}
/// An outline window in the grade of a group: everything of a kind in each of its clips.
fn of_group(app: &App, c: &Ctx, a: &Args, seq: &SequenceRef, group: Id, node: Id) -> Result<Out> {
    ensure!(
        ["point", "text", "from", "to"].iter().all(|k| a.get(k).is_none()),
        "the window of a group is the outline of everybody (or everything) in each of its clips: point, text, from and to choose in one clip; use a node of that clip"
    );
    ensure!(
        matches!(a.str("shape"), None | Some("outline")),
        "shape: in the grade of a group only an outline can follow what each clip shows"
    );
    let of = match a.str("subject") {
        Some("each_person") => OutlineOf::EachPerson,
        Some("objects") => OutlineOf::Objects,
        Some("depth") => OutlineOf::Depth,
        Some("sky") => OutlineOf::Sky,
        _ => OutlineOf::People,
    };
    let o = if of == OutlineOf::Depth { mask::depth() } else if of == OutlineOf::Sky { mask::sky() } else { mask::open(of, a.u32("size").unwrap_or(960)) };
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
    let s = Shot::seen(app, &seq, a.clip("clip", app, &seq)?)?;
    let node = a.str("target").map(|t| node_of(app, &seq, t, s.clip.id)).transpose()?;
    if matches!(a.str("subject"), Some("depth" | "sky")) {
        return of_whole(app, c, a, &s, node);
    }
    ensure!(a.str("subject") != Some("faces"), "subject: the points of faces are no window; mask(op=make, subject=faces) finds them for the effect face");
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
    let place = point.map(|p| s.at_source(at, p).map(|v| v as f32));
    let h = (a.dur("handles", seq.rate)?.unwrap_or(Time::ZERO).max(Time::ZERO).secs() * s.f.fps()).round() as i64;
    let shown = s.shows[first..=end].iter().map(|x| x.2);
    let (lo, hi) = ((shown.clone().min().unwrap_or(0) - h).max(0), (shown.max().unwrap_or(0) + h).min(s.f.src.frame_count() - 1));
    if let Some(text) = a.str("text") {
        return by_name(app, c, a, &s, node, text, (first, at, end), (lo, hi));
    }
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
    let o = Outline {
        of,
        at: place,
        frame: if point.is_some() { here } else { 0 },
        first: lo,
        last: hi,
        size: a.u32("size").unwrap_or(960),
        ..Default::default()
    };
    let dry = a.bool("dry_run") == Some(true);
    let one = of == OutlineOf::People || point.is_some();
    // made before?
    let known = one.then(|| MaskTrack::load(&at_home(&s.f, &o), s.f.media.pictured()).ok()).flatten();
    let found: Vec<(Outline, MaskTrack)> = match known {
        Some(t) => vec![(o.clone(), t)],
        None => {
            let part = Part { c, what: "segmenting".into(), from: 0.0, to: 1.0 };
            let found = |o: &Outline, tracks: Option<Vec<MaskTrack>>, ctl: &Ctl| mask::find(&s.f.src, s.f.media.pictured(), s.f.stream, s.f.view(), o, tracks, ctl);
            let v: Vec<(Outline, MaskTrack)> = if one {
                let t = part.run(|ctl| found(&o, None, ctl))?;
                let t = match point {
                    Some(p) => Some(t.with_context(|| format!("nothing was recognised at [{}, {}] in the frame {}", p[0], p[1], tc(&seq, s.shows[at].0)))?),
                    None => t,
                };
                t.map(|t| (o.clone(), t)).into_iter().collect()
            } else {
                // (each is the list's own, and its outline says so: made again it is the same)
                let tracks = part.run(|ctl| segment(&s.f.src, s.f.media.pictured(), s.f.stream, o.first, o.last, s.f.view(), &mask::looks_for(&o), ctl))?;
                let w: Vec<Option<Outline>> = (0..tracks.len()).map(|k| outline(&tracks, k, &o, here)).collect();
                w.into_iter().zip(tracks).filter_map(|(o, t)| Some((Outline { listed: true, ..o? }, t))).collect()
            };
            s.f.src.unchanged()?;
            for (o, t) in v.iter().filter(|_| !dry) {
                t.keep(o)?
            }
            v
        }
    };
    finish(app, a, &s, node, of, found, (first, at, end))
}
/// What was found: told, shown, and put into a node.
fn finish(app: &App, a: &Args, s: &Shot, node: Option<Id>, of: OutlineOf, found: Vec<(Outline, MaskTrack)>, (first, at, end): (usize, usize, usize)) -> Result<Out> {
    let (seq, here) = (s.seq.clone(), s.shows[at].2);
    let mut out = vec![];
    for (o, t) in &found {
        let present = (o.first..=o.last).step_by(((o.last - o.first) / 400 + 1) as usize).map(|i| t.get(i)).collect::<Vec<_>>();
        let there: Vec<&Mask> = present.iter().flatten().filter(|m| m.area() > 5e-4).collect();
        let area = there.iter().map(|m| m.area() as f64).sum::<f64>() / there.len().max(1) as f64;
        out.push(with(
            about(&s.f, t, &at_home(&s.f, o)),
            json!({"outline": o, "present": round(there.len() as f64 / present.len().max(1) as f64, 3), "area": round(area, 4), "bounds_at": t.get(here).and_then(|m| m.bounds()), "point": point_of(t, &found, s, at)}),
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
                let (w, info) = window(app, a, s, &found[0].1, (first, at, end), node)?;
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
/// The `point` that asks for this one alone at the same moment: a place that only it covers, in the frame of the timeline. None: there is none in it.
fn point_of(t: &MaskTrack, found: &[(Outline, MaskTrack)], s: &Shot, at: usize) -> Option<[f64; 2]> {
    let here = s.shows[at].2;
    let others: Vec<Mask> = found.iter().filter(|x| !std::ptr::eq(&x.1, t)).filter_map(|x| x.1.get(here)).collect();
    let q = inner(&t.get(here)?, others.iter())?;
    let p = s.at_frame(at, q.map(|v| v as f64));
    p.iter().all(|v| (0.0..1.0).contains(v)).then(|| p.map(|v| round(v, 4)))
}
/// What is called so: each thing that stands in the frame is looked at by the classifier of the system, and those that it calls so are followed.
#[allow(clippy::too_many_arguments)]
fn by_name(app: &App, c: &Ctx, a: &Args, s: &Shot, node: Option<Id>, text: &str, span: (usize, usize, usize), (lo, hi): (i64, i64)) -> Result<Out> {
    let words = asked(text);
    ensure!(!words.is_empty(), "text: say what is to be found, in one or two words (person, dog, car)");
    let (at, size) = (span.1, a.u32("size").unwrap_or(960));
    let here = s.shows[at].2;
    let all: Vec<Named> = named(&s.f.src, here, s.f.view(), size)?;
    let sure = |n: &Named| n.is(&words);
    let best = all.iter().map(sure).fold(0.0, f32::max);
    // what is nearly as sure as the surest is meant as well
    let hits: Vec<&Named> = all.iter().filter(|n| sure(n) > 0.04 && sure(n) >= best * 0.3).collect();
    if hits.is_empty() {
        let seen: Vec<String> = all.iter().map(|n| n.labels.iter().take(3).map(|l| l.0.replace('_', " ")).collect::<Vec<_>>().join(" / ")).filter(|x| !x.is_empty()).collect();
        let time = tc(&s.seq, s.shows[at].0);
        ensure!(!seen.is_empty(), "nothing stands out from the background in the frame {time}");
        bail!("nothing in the frame {time} is called '{text}'; what stands there is called {}; point=[x, y] picks one whatever it is called", seen.join("; "))
    }
    let mut found: Vec<(Outline, MaskTrack)> = vec![];
    let dry = a.bool("dry_run") == Some(true);
    let kinds = [(Subject::EachPerson, OutlineOf::EachPerson), (Subject::Objects, OutlineOf::Objects)];
    let todo: Vec<_> = kinds.into_iter().filter(|k| hits.iter().any(|n| n.subject == k.0)).collect();
    for (i, (subject, of)) in todo.iter().enumerate() {
        let list: Vec<Outline> = hits
            .iter()
            .filter(|n| n.subject == *subject)
            .filter_map(|n| Some(Outline { of: *of, at: Some(inner(&n.mask, all.iter().filter(|x| !std::ptr::eq(*x, *n)).map(|x| &x.mask))?), frame: here, first: lo, last: hi, size, quad: None, ..Default::default() }))
            .collect();
        let part = Part { c, what: "segmenting".into(), from: i as f64 / todo.len() as f64, to: (i + 1) as f64 / todo.len() as f64 };
        let Some(any) = list.first() else { continue };
        found.extend(part.run(|ctl| {
            let tracks = segment(&s.f.src, s.f.media.pictured(), s.f.stream, lo, hi, s.f.view(), &mask::looks_for(any), ctl)?;
            let mut v = vec![];
            for o in &list {
                if let Some(t) = mask::find(&s.f.src, s.f.media.pictured(), s.f.stream, s.f.view(), o, Some(tracks.clone()), &Ctl { progress: &|_| {}, ..*ctl })? {
                    v.push((o.clone(), t))
                }
            }
            Ok(v)
        })?);
    }
    s.f.src.unchanged()?;
    for (o, t) in found.iter().filter(|_| !dry) {
        t.keep(o)?
    }
    let of = if todo.iter().any(|k| k.0 == Subject::Objects) { OutlineOf::Objects } else { OutlineOf::EachPerson };
    let mut o = finish(app, a, s, node, of, found, span)?;
    o.json["text"] = json!(text);
    o.json["called"] = json!(hits.iter().map(|n| n.labels.iter().find(|l| words.iter().any(|w| l.0 == *w || l.0.split('_').any(|p| p == w))).map(|l| json!([l.0, round(l.1 as f64, 3)]))).collect::<Vec<_>>());
    Ok(o)
}
/// A place that only this mask covers, near the middle of those.
fn inner<'a>(m: &Mask, others: impl Iterator<Item = &'a Mask> + Clone) -> Option<[f32; 2]> {
    let place = |i: usize| [((i as u32 % m.w) as f32 + 0.5) / m.w as f32, ((i as u32 / m.w) as f32 + 0.5) / m.h as f32];
    let own: Vec<[f32; 2]> = (0..m.v.len()).filter(|i| m.v[*i] >= 250).map(place).filter(|p| others.clone().all(|x| x.at(*p) < 0.4)).collect();
    let n = own.len().max(1) as f32;
    let mid = own.iter().fold([0.0f32; 2], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
    let d = |p: &[f32; 2]| (p[0] - mid[0]).powi(2) + (p[1] - mid[1]).powi(2);
    own.into_iter().min_by(|a, b| d(a).total_cmp(&d(b)))
}
/// The outline window that strokes are painted over, and of which clip they are.
struct Painted {
    seq: SequenceRef,
    owner: Id,
    node: Id,
    w: Window,
    clip: Id,
}
fn outline_window(app: &App, a: &Args) -> Result<Painted> {
    let seq = app.seq(a)?;
    let t = a.need("target")?;
    let id = t.strip_prefix("window:").and_then(parse_id).with_context(|| format!("target: '{t}' is not a window; use window:<id> (grade op=get lists them)"))?;
    let (owner, node) = find_window(&app.project(), &seq, id)?;
    // (of a set of photos: of the one that is named or shown)
    let shown = || {
        let t = app.playhead(&seq);
        seq.video.iter().flat_map(|t| &t.clips).find(|c| c.group == owner && c.contains(t)).map(|c| c.id)
    };
    let clip = match seq.clip(owner) {
        Some(c) => c.id,
        None if seq.album => match a.get("clip") {
            Some(_) => Some(a.clip("clip", app, &seq)?).filter(|c| seq.clip(*c).is_some_and(|c| c.group == owner)),
            None => shown(),
        }
        .with_context(|| format!("window:{id} is of a set of photos: clip says in which of them a stroke is"))?,
        None => bail!("window:{id} belongs to several clips: strokes are painted over the pictures of one, in the grade of a clip"),
    };
    let w = ed::graph_of(&app.project(), seq.id, owner, node.into()).and_then(|g| g.node(node)?.windows.iter().find(|w| w.id == id).cloned()).context("no such window")?;
    ensure!(w.kind == WindowType::Matte, "window:{id} is no outline: its shape is changed with grade_node(op=window_set)");
    Ok(Painted { seq, owner, node, w, clip })
}
/// How much of a stroke there is.
pub(in crate::tools) fn flow(a: &Args) -> Result<f32> {
    let f = a.f64("flow").unwrap_or(1.0);
    ensure!((0.01..=1.0).contains(&f), "flow: 0.01 to 1, how much of it one stroke makes");
    Ok(f as f32)
}
fn paint(app: &App, a: &Args) -> Result<Out> {
    let p = points(a, "points")?;
    ensure!(!p.is_empty(), "points: the stroke, [x, y] each");
    let Painted { seq, owner, node, w, clip } = outline_window(app, a)?;
    let s = Shot::seen(app, &seq, clip)?;
    let at = s.index(app, a, "at")?;
    ensure!(p.len() <= MaskStroke::POINTS, "points: at most {} of one stroke", MaskStroke::POINTS);
    ensure!(w.paint.len() < MaskStroke::MOST, "window:{} has {} strokes already: paint_clear takes them away", w.id, w.paint.len());
    let m = s.way(at);
    let (sw, sh) = s.f.size();
    let own = sw / sh.max(1.0);
    let r = a.f64("radius").unwrap_or(0.02);
    ensure!((0.0005..=1.0).contains(&r), "radius: 0.0005 to 1 heights of the frame");
    // as wide in the picture of the media as it is in the frame
    let (x, y) = (m.source(p[0]), m.source([p[0][0], p[0][1] + r]));
    let radius = ((y[0] - x[0]) * own).hypot(y[1] - x[1]) as f32;
    let here = s.shows[at].2;
    let (first, last) = match a.get("from").is_some() || a.get("to").is_some() {
        true => {
            let (i, j) = s.range(app, a)?;
            let f = s.shows[i..=j].iter().map(|x| x.2);
            (f.clone().min().unwrap_or(here).min(here), f.max().unwrap_or(here).max(here))
        }
        false => (here, here),
    };
    let line: Vec<[f32; 2]> = p.iter().map(|p| m.source(*p).map(|v| v as f32)).collect();
    // (of a photo the picture is kept: strokes come one after the other)
    let kept = match a.bool("to_edges") {
        Some(true) if s.f.src.frame_count() == 1 => mask::keep(&*crate::tools::photo_repair::picture(&s.f.media)?, &line, radius),
        Some(true) => {
            let f = pn_vision::frames::grab(&s.f.src, here, &pn_vision::frames::Want::picture(1280, s.f.view()))?;
            mask::keep(&f.picture.context("no picture")?, &line, radius)
        }
        _ => String::new(),
    };
    let stroke = Arc::new(MaskStroke {
        erase: a.bool("erase").unwrap_or(false),
        radius,
        soft: a.f64("soft").unwrap_or(0.5) as f32,
        frame: here,
        first,
        last,
        media: if clip == owner { 0 } else { s.clip.media },
        press: crate::tools::comp::pressure(a, line.len())?,
        points: line,
        kept,
        flow: flow(a)?,
        ..Default::default()
    });
    let (_, info) = app.mutate(a, "Paint over mask", |p| {
        bound::same(p, seq.id, &s.clip, bound::Same::Part)?;
        ed::mutate_graph(p, seq.id, owner, node, |g| {
            let x = g.nodes.iter_mut().flat_map(|n| n.windows.iter_mut()).find(|x| x.id == w.id).context("the window is gone")?;
            x.paint.push(stroke.clone());
            Ok(())
        })
    })?;
    Ok(with(info, json!({"window": format!("window:{}", w.id), "at": s.time(at), "strokes": w.paint.len() + 1, "frames": s.f.span(first, last)})).into())
}
fn paint_clear(app: &App, a: &Args) -> Result<Out> {
    let Painted { seq, owner, node, w, clip } = outline_window(app, a)?;
    let frame = match a.get("at") {
        Some(_) => {
            let s = Shot::seen(app, &seq, clip)?;
            let at = s.index(app, a, "at")?;
            Some(s.shows[at].2)
        }
        None => None,
    };
    // (in a set those of the other photos stay)
    let of = seq.clip(clip).filter(|_| clip != owner).map(|c| c.media);
    let stays = |x: &Arc<MaskStroke>| frame.is_some_and(|f| x.frame != f) || of.is_some_and(|m| x.media != 0 && x.media != m);
    let gone = w.paint.iter().filter(|x| !stays(x)).count();
    ensure!(gone > 0, "window:{} has no strokes{}", w.id, if frame.is_some() { " that were painted in that frame" } else { "" });
    let (_, info) = app.mutate(a, "Clear mask strokes", |p| {
        ed::mutate_graph(p, seq.id, owner, node, |g| {
            let x = g.nodes.iter_mut().flat_map(|n| n.windows.iter_mut()).find(|x| x.id == w.id).context("the window is gone")?;
            x.paint.retain(stays);
            Ok(())
        })
    })?;
    Ok(with(info, json!({"window": format!("window:{}", w.id), "removed": gone, "strokes": w.paint.len() - gone})).into())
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
        let c: Vec<P2> = [(b.x, b.y), (b.r(), b.y), (b.r(), b.b()), (b.x, b.b())].iter().map(|p| s.at_frame(i, [p.0 as f64, p.1 as f64])).collect();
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
