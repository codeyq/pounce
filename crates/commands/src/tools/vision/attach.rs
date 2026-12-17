//! `motion_track` for what lies on footage: nodes of a composition (outlines, shapes, planes), and titles and graphics that are attached to
//! something that moves.
use super::track::{Occluder, Reach, Stop, What, follow, on_screen, reach, summary, write_keys};
use super::*;
use pn_model::{Keyframe, links};
use pn_vision::keys::fit_keys;
use pn_vision::track::{Dof, PlaneSample, PlaneTrack, PointSample, PointTrack, Status, WindowBase};

/// The footage behind a clip: itself, or what a composition on it loads (seen without the transform of the clip, as its nodes see it).
pub(super) fn shot(app: &App, a: &Args, seq: &SequenceRef, id: Id, node: Option<(Id, Id)>) -> Result<Shot> {
    let clip = seq.clip(id).cloned().with_context(|| format!("no clip:{id} in timeline '{}'", seq.name))?;
    if clip.kind != ClipKind::Comp {
        return Shot::open(app, seq, id);
    }
    let p = app.project();
    let g = p.comp(clip.comp).context("its composition is missing")?;
    // the loader above the node, else the only one
    let above = |from: Id| -> Option<Id> {
        let g = g.graph_of(from)?;
        let (mut seen, mut todo) = (vec![], vec![from]);
        while let Some(n) = todo.pop() {
            let n = g.node(n)?;
            if n.kind == "media" {
                return Some(n.id);
            }
            if !seen.contains(&n.id) {
                seen.push(n.id);
                todo.extend(n.inputs.iter().rev().copied().filter(|i| *i != 0))
            }
        }
        None
    };
    let all: Vec<Id> = g.all_nodes().iter().filter(|n| n.kind == "media" && n.media != 0).map(|n| n.id).collect();
    let said = a.str("loader").and_then(|s| s.rsplit('/').next()).and_then(parse_id);
    let loader = said.or_else(|| node.and_then(|n| above(n.1))).or((all.len() == 1).then(|| all[0]));
    let loader =
        loader.with_context(|| format!("the composition of clip:{id} has {} loaders of media: say which one with loader", all.len()))?;
    let n = g.find(loader).filter(|n| n.kind == "media").with_context(|| format!("node {loader} loads no media"))?;
    let s = n.schema().context("loader")?;
    let speed = n.params.float(s, "speed", Time::ZERO) as f64;
    ensure!(speed > 0.0 && !n.params.animated("speed"), "node {loader} plays backwards or at a changing speed: track before that");
    let start = n.src_in + Time::from_secs(n.params.float(s, "start", Time::ZERO) as f64) + clip.key_origin.mul_f64(speed);
    let shown = Clip {
        id: clip.id,
        media: n.media,
        stream: n.stream,
        start: clip.start,
        dur: clip.dur,
        key_origin: clip.key_origin,
        src_in: start.max(Time::ZERO),
        speed,
        ..Default::default()
    };
    let m = p.media.get(&n.media).with_context(|| format!("media:{} is missing", n.media))?;
    let f = Footage::open(m, n.stream)?;
    let shows: Vec<_> = pn_vision::keys::clip_frames(&shown, seq.rate, f.src.as_ref())
        .into_iter()
        .map(|(key, frame)| (key - shown.key_origin + shown.start, key, frame))
        .collect();
    ensure!(!shows.is_empty(), "clip:{id} is empty");
    Ok(Shot { seq: seq.clone(), clip: std::sync::Arc::new(shown), f, shows, mixed: vec![], drawn: None, lie: Default::default() })
}
fn found(t: &PlaneTrack) -> Result<(usize, usize)> {
    let ok = |x: &PlaneSample| x.status != Status::Lost;
    ensure!(
        t.samples.iter().any(|x| ok(x) && x.frame != t.reference),
        "nothing could be followed: there is too little detail there, or it changes too fast; give a larger outline or start from another frame"
    );
    Ok((t.samples.iter().position(ok).unwrap_or(0), t.samples.iter().rposition(ok).unwrap_or(0)))
}
/// What is followed: an outline (`points`) or the place of the node itself.
fn region(a: &Args, own: Option<Region>) -> Result<Region> {
    let p = points(a, "points")?;
    match p.len() {
        0 => own.context("points: give the outline of what is followed, at least 3 places [x, y], or one place"),
        1 => Ok(Region::Ellipse { center: p[0], size: [0.05, 0.05], rotation: 0.0 }),
        2 => bail!("points: one place, or an outline of at least 3"),
        _ => Ok(Region::Polygon(p)),
    }
}
/// The motion that is measured, where the call says it.
pub(super) fn motion(a: &Args) -> Result<Option<Dof>> {
    Ok(match a.str("motion") {
        None => None,
        Some("translation") => Some(Dof::TRANSLATION),
        Some("similarity") => Some(Dof::SIMILARITY),
        Some("affine") => Some(Dof::AFFINE),
        Some("perspective") => Some(Dof::PERSPECTIVE),
        Some(m) => bail!("motion: '{m}' is none of translation, similarity, affine, perspective"),
    })
}
/// A region, behind what `occluder` says lies in front of it: an outline that stays, or a mask node whose outlines move.
pub(super) fn region_behind(app: &App, a: &Args, s: &Shot, region: Region, dof: Dof) -> Result<What> {
    let hidden: Occluder = match a.get("occluder") {
        None | Some(Value::Null) => return Ok(What::Region(region, dof)),
        Some(Value::Array(_)) => {
            let p = points(a, "occluder")?;
            ensure!(p.len() >= 3, "occluder: an outline has at least 3 places [x, y]");
            vec![vec![p]; s.shows.len()]
        }
        Some(Value::String(t)) => {
            let (cid_, nid) = t.strip_prefix("comp:").and_then(|t| t.split_once('/')).and_then(|(c, n)| Some((parse_id(c)?, parse_id(n)?))).with_context(|| format!("occluder: '{t}' is no mask node; use comp:<composition>/<node>, or an outline"))?;
            let p = app.project();
            let g = p.comp(cid_).with_context(|| format!("no comp:{cid_}"))?;
            let n = g.find(nid).with_context(|| format!("comp:{cid_} has no node {nid}"))?;
            let schema = n.schema().context("this version does not know the kind of that node")?;
            ensure!(matches!(n.kind.as_str(), "mask.ellipse" | "mask.rect" | "mask.path"), "occluder: {} has no outline; mask.ellipse, mask.rect and mask.path have", n.title());
            let user = p.comp_users(cid_).into_iter().find(|u| u.0 == s.seq.id).and_then(|u| s.seq.clip(u.1).cloned());
            let user = user.or_else(|| s.seq.clip(s.clip.id).cloned()).context("that composition is on no clip of this timeline")?;
            s.shows.iter().map(|x| outlines_of(n, schema, links::comp_time(&p, &user, x.0), s.aspect())).collect()
        }
        Some(v) => bail!("occluder: {v} is neither an outline nor a mask node"),
    };
    Ok(What::Behind(region, dof, hidden))
}
/// The outlines of a mask node at a moment, where its track has them, in fractions of the frame.
fn outlines_of(n: &pn_model::CompNode, schema: &'static pn_model::ParamSchema, t: Time, aspect: f64) -> Vec<Vec<P2>> {
    let v = |k: &str| n.params.value(schema, k, t);
    let f = |k: &str| n.params.float(schema, k, t) as f64;
    let mut list: Vec<Vec<P2>> = match n.kind.as_str() {
        "mask.ellipse" | "mask.rect" => {
            let (c, z, a) = (v("center"), v("size"), f("rotation").to_radians());
            let corner = |x: f64, y: f64| {
                let (x, y) = (x * z[0] as f64 * aspect, y * z[1] as f64);
                [c[0] as f64 + (x * a.cos() - y * a.sin()) / aspect, c[1] as f64 + x * a.sin() + y * a.cos()]
            };
            vec![if n.kind == "mask.rect" {
                vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)]
            } else {
                (0..48).map(|i| std::f64::consts::TAU * i as f64 / 48.0).map(|a| corner(a.cos(), a.sin())).collect()
            }]
        }
        _ => n
            .shapes
            .iter()
            .filter(|s| !s.off && !s.open)
            .map(|s| {
                let p = s.at(t);
                let p = if schema.def("curve").is_some() && n.params.float(schema, "curve", t) as i32 == 1 { pn_model::vector::b_spline(&p, false) } else { p };
                let m = p.len();
                (0..m)
                    .flat_map(|i| {
                        let (a, b) = (p[i], p[(i + 1) % m]);
                        (0..8).map(move |k| pn_model::vector::cubic(a.p.map(f64::from), a.h_out.map(f64::from), b.h_in.map(f64::from), b.p.map(f64::from), k as f64 / 8.0))
                    })
                    .collect()
            })
            .collect(),
    };
    let all: Vec<P2> = match n.kind.as_str() {
        "mask.ellipse" | "mask.rect" => vec![[v("center")[0] as f64, v("center")[1] as f64]],
        _ => n.shapes.iter().filter(|s| !s.off).flat_map(|s| s.at(t)).map(|p| p.p.map(f64::from)).collect(),
    };
    let k = all.len().max(1) as f64;
    let mid = [0, 1].map(|c| all.iter().map(|p| p[c]).sum::<f64>() / k);
    let (d, z, a) = (v("track_pos"), f("track_scale"), f("track_rotation").to_radians());
    for p in list.iter_mut().flatten() {
        let (x, y) = ((p[0] - mid[0]) * aspect * z, (p[1] - mid[1]) * z);
        *p = [mid[0] + d[0] as f64 + (x * a.cos() - y * a.sin()) / aspect, mid[1] + d[1] as f64 + x * a.sin() + y * a.cos()]
    }
    list
}
/// Several patterns, on the screen already, as one motion.
pub(super) fn joined(s: &Shot, r: Reach, p: &[P2], all: &[PlaneTrack], dof: Dof) -> Option<PlaneTrack> {
    let tracks: Vec<PointTrack> = p
        .iter()
        .zip(all)
        .map(|(p, t)| PointTrack {
            reference: r.at as i64,
            aspect: s.aspect(),
            samples: t.samples.iter().map(|x| PointSample { frame: x.frame, p: geom::apply(&geom::Mat3(x.matrix), *p), status: x.status, confidence: x.confidence }).collect(),
        })
        .collect();
    PointTrack::group(&tracks, dof)
}
/// Places, sizes and angles of a track as keyframes of any parameters: `export` names them.
pub(super) fn export(app: &App, a: &Args, s: &Shot, p: &[P2], t: &PlaneTrack) -> Result<Value> {
    use crate::tools::params::{Target, key_time, resolve, split_param, with_sets};
    let want = a.get("export").and_then(Value::as_object).filter(|m| !m.is_empty()).context("export: {position | x | y | rotation | scale: the address of a parameter}")?;
    let (a0, b0) = found(t)?;
    let samples = &t.samples[a0..=b0];
    let mid = [0, 1].map(|c| p.iter().map(|p| p[c]).sum::<f64>() / p.len() as f64);
    let project = app.project();
    let mut rows = vec![];
    for (what, address) in want {
        let address = address.as_str().with_context(|| format!("export.{what}: the address of a parameter"))?;
        ensure!(["position", "x", "y", "rotation", "scale"].contains(&what.as_str()), "export: a track has no '{what}'; it has position, x, y, rotation, scale");
        ensure!(p.len() > 1 || !matches!(what.as_str(), "rotation" | "scale"), "export.{what}: one point has a position only; give two or more");
        let (addr, param, _) = split_param(address);
        let param = param.with_context(|| format!("export.{what}: '{address}' names no parameter: write comp:5/7.center"))?;
        let target = resolve(app, &s.seq, &addr)?;
        ensure!(matches!(target, Target::Clip(_) | Target::Fx(_) | Target::Title(_) | Target::Generator(_) | Target::Node(..) | Target::CompNode(..) | Target::Window(_)), "export.{what}: {addr} has no parameters that move");
        let at: Vec<Time> = samples.iter().map(|x| key_time(&project, &s.seq, &target, Some(s.shows[x.frame as usize].0)).context("keyframes cannot stand there")).collect::<Result<_>>()?;
        rows.push((what.clone(), address.to_string(), target, param, at))
    }
    let (wh, hh) = (s.seq.width as f64, s.seq.height as f64);
    let (counts, info) = app.mutate(a, "Track to parameters", |q| {
        let mut counts = serde_json::Map::new();
        for (what, address, target, param, at) in &rows {
            let mut done = false;
            for n in with_sets(q, s.seq.id, target, |set, schema| {
                let Some(d) = schema.def(param) else { return Ok(0) };
                use pn_model::ParamType as T;
                let two = d.ty == T::Vec2;
                ensure!(matches!(d.ty, T::Vec2 | T::Float | T::Angle), "export.{what}: '{param}' takes no number and no place");
                ensure!(two || what != "position", "export.position: '{param}' is one number; export x or y there");
                ensure!(!two || matches!(what.as_str(), "position" | "scale"), "export.{what}: '{param}' is a place; export position there");
                // in pixels of the timeline from the middle, or in fractions of the frame
                let px = d.unit.starts_with("px");
                let place = |q: P2| if px { [(q[0] - 0.5) * wh, (q[1] - 0.5) * hh] } else { q };
                let base = set.value(schema, param, at[(t.reference - samples[0].frame).clamp(0, at.len() as i64 - 1) as usize]);
                let v: Vec<[f64; 2]> = samples
                    .iter()
                    .map(|x| {
                        let m = geom::Mat3(x.matrix);
                        let q = place(geom::apply(&m, mid));
                        let j = geom::jacobian(&m, mid);
                        // in pictures that are as wide as they are high
                        let k = s.aspect();
                        let (c, e) = (j[0], j[2] / k);
                        match what.as_str() {
                            "position" => q,
                            "x" => [q[0], 0.0],
                            "y" => [q[1], 0.0],
                            "rotation" => [base[0] as f64 + e.atan2(c).to_degrees(), 0.0],
                            _ => {
                                let z = (j[0] * j[3] - j[1] * j[2]).abs().sqrt();
                                [base[0] as f64 * z, if two { base[1] as f64 * z } else { 0.0 }]
                            }
                        }
                    })
                    .collect();
                let tol = match what.as_str() {
                    "rotation" => 0.02,
                    "scale" => 5e-4,
                    _ if px => 0.1,
                    _ => 1e-4,
                };
                let keys = if two { fit_keys(at, &v, [tol; 2]) } else { fit_keys(at, &v.iter().map(|x| [x[0]]).collect::<Vec<_>>(), [tol]) };
                put_keys(set, schema, d.id, &keys)?;
                Ok(keys.len())
            })? {
                if n > 0 {
                    done = true;
                    counts.insert(address.clone(), json!(n));
                }
            }
            ensure!(done, "export.{what}: '{address}' is no parameter");
        }
        Ok(counts)
    })?;
    Ok(with(info, json!({"exported": counts})))
}
/// op=node: a node of a composition follows the footage under it.
pub(super) fn node(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let target = a.need("target")?;
    if target.starts_with("fx:") {
        return effect(app, c, a, target);
    }
    let (cid_, nid) = target
        .strip_prefix("comp:")
        .and_then(|t| t.split_once('/'))
        .and_then(|(c, n)| Some((parse_id(c)?, parse_id(n)?)))
        .with_context(|| format!("target: '{target}' is not a node; use comp:<composition>/<node>"))?;
    let p = app.project();
    let g = p.comp(cid_).with_context(|| format!("no comp:{cid_}"))?.clone();
    let n = g.find(nid).with_context(|| format!("comp:{cid_} has no node {nid}"))?.clone();
    let schema = n.schema().context("this version does not know the kind of that node")?;
    let plane = matches!(n.kind.as_str(), "plane" | "corner_pin");
    // a picture that is placed: moved along with the thing, or against it so that the thing stands still
    let placed = matches!(n.kind.as_str(), "transform" | "merge");
    ensure!(
        plane || placed || schema.def("track_pos").is_some(),
        "{} cannot follow anything: plane, corner_pin, transform, merge, shape and mask nodes can",
        n.title()
    );
    let steady = a.bool("steady").unwrap_or(false);
    ensure!(placed || !steady, "steady is for transform and merge nodes; a plane node has mode=steady");
    let patterns = points(a, "patterns")?;
    ensure!(patterns.len() <= 64, "patterns: up to 64 places [x, y]");
    ensure!(patterns.is_empty() || a.get("points").is_none(), "points (an outline) or patterns (places that are followed one by one), not both");
    ensure!(patterns.is_empty() || a.get("occluder").is_none(), "occluder is for outlines; a pattern that is covered is found again by itself");
    ensure!(patterns.len() != 1 || !plane, "{} needs an outline, or four patterns", n.title());
    let clip = match a.get("clip") {
        Some(_) => a.clip("clip", app, &seq)?,
        None => p
            .comp_users(cid_)
            .into_iter()
            .find(|u| u.0 == seq.id)
            .map(|u| u.1)
            .with_context(|| format!("no clip of timeline '{}' uses comp:{cid_}", seq.name))?,
    };
    let user = seq.clip(clip).cloned().context("clip")?;
    let s = shot(app, a, &seq, clip, Some((cid_, nid)))?;
    let r = reach(app, a, &s)?;
    let t0 = links::comp_time(&p, &user, s.shows[r.at].0);
    // the outlines of the node say what it lies on
    let own = match n.kind.as_str() {
        "mask.ellipse" | "mask.rect" => {
            let v = |k: &str| n.params.value(schema, k, t0);
            let (c, sz) = (v("center"), v("size"));
            Some(Region::Ellipse {
                center: [c[0] as f64, c[1] as f64],
                size: [sz[0] as f64, sz[1] as f64],
                rotation: (v("rotation")[0] as f64).to_radians(),
            })
        }
        // (strokes: what lies under them, as wide as their brush)
        "paint" | "mask.paint" if !n.shapes.is_empty() => {
            let pts: Vec<P2> = n.shapes.iter().filter(|s| !s.off).flat_map(|s| s.at(t0)).map(|p| [p.p[0] as f64, p.p[1] as f64]).collect();
            let r = n.params.float(schema, "width", t0).max(24.0) as f64 / 2160.0;
            let asp = s.aspect();
            let of = |c: usize, x: f64, f: fn(f64, f64) -> f64, e: f64| pts.iter().map(|p| p[c]).fold(x, f) + e;
            let (x0, x1) = (of(0, f64::MAX, f64::min, -r / asp), of(0, f64::MIN, f64::max, r / asp));
            let (y0, y1) = (of(1, f64::MAX, f64::min, -r), of(1, f64::MIN, f64::max, r));
            (!pts.is_empty()).then(|| Region::Polygon(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]))
        }
        _ => {
            let pts: Vec<P2> = n
                .shapes
                .iter()
                .find(|s| !s.off && !s.open)
                .map(|s| s.at(t0))
                .unwrap_or_default()
                .iter()
                .map(|p| [p.p[0] as f64, p.p[1] as f64])
                .collect();
            (pts.len() > 2).then_some(Region::Polygon(pts))
        }
    };
    let stop = Stop { c, stopped: Default::default() };
    let dof = motion(a)?.unwrap_or(if plane { Dof::PERSPECTIVE } else { Dof::SIMILARITY });
    let t = if patterns.is_empty() {
        let region = region(a, own)?;
        let t = follow(c, &s, r, &region_behind(app, a, &s, region.clone(), dof)?, &stop, None)?;
        on_screen(&s, r, &t[0], &region)
    } else {
        let what = What::Look(patterns.clone(), super::track::adapt(a));
        let t = follow(c, &s, r, &what, &stop, None)?;
        let all: Vec<PlaneTrack> = patterns.iter().zip(&t).map(|(p, t)| on_screen(&s, r, t, &Region::Ellipse { center: *p, size: [0.02; 2], rotation: 0.0 })).collect();
        joined(&s, r, &patterns, &all, dof).context("patterns: they are in one place")?
    };
    let stopped = stop.kept(a)?;
    let (a0, b0) = found(&t)?;
    let samples = &t.samples[a0..=b0];
    let at: Vec<Time> = samples.iter().map(|x| links::comp_time(&p, &user, s.shows[x.frame as usize].0)).collect();
    let keys = |v: Vec<[f64; 2]>, tol: f64| fit_keys(&at, &v, [tol; 2]);
    let mut written: Vec<(&str, Vec<Keyframe>)> = vec![];
    if placed {
        // the place of the node at that frame as a map of the frame, in heights of it
        let k = s.aspect();
        let v = |id: &str| n.params.value(schema, id, t0);
        let pv = schema.def("pivot").map_or([0.5, 0.5], |_| [v("pivot")[0] as f64, v("pivot")[1] as f64]);
        let (c0, z0, r0) = (v("center"), v("scale"), (v("rotation")[0] as f64).to_radians());
        let (z, sq) = ((z0[0] as f64 * z0[1] as f64).abs().sqrt().max(1e-6), |p: P2| [p[0] * k, p[1]]);
        let own = {
            let m = geom::similarity(z * r0.cos(), z * r0.sin(), [0.0; 2]);
            let (p, q) = (geom::apply(&m, sq(pv)), sq([c0[0] as f64, c0[1] as f64]));
            geom::compose(&geom::translation([q[0] - p[0], q[1] - p[1]]), &m)
        };
        let mut rows: Vec<([f64; 2], f64, f64)> = vec![];
        let mut turn = r0;
        for x in samples {
            let m = geom::compose(&geom::scaling(k, 1.0), &geom::compose(&geom::Mat3(x.matrix), &geom::scaling(1.0 / k, 1.0)));
            let all = if steady { geom::compose(&own, &geom::inverse(&m)) } else { geom::compose(&m, &own) };
            let p = geom::apply(&all, sq(pv));
            let j = geom::jacobian(&all, sq(pv));
            let size = (j[0] * j[3] - j[1] * j[2]).abs().sqrt();
            // the angle that goes on from the one before
            let a = j[2].atan2(j[0]);
            turn += (a - turn + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            rows.push(([p[0] / k, p[1]], size / z, turn.to_degrees()))
        }
        written.push(("center", keys(rows.iter().map(|x| x.0).collect(), 1e-4)));
        written.push(("scale", keys(rows.iter().map(|x| [z0[0] as f64 * x.1, z0[1] as f64 * x.1]).collect(), 5e-4)));
        written.push(("rotation", fit_keys(&at, &rows.iter().map(|x| [x.2]).collect::<Vec<_>>(), [0.02])))
    } else if n.kind == "corner_pin" && patterns.len() == 4 {
        // every corner lies on a pattern of its own: clockwise, top left first
        for (id, p) in [("top_left", 0), ("top_right", 1), ("bottom_right", 2), ("bottom_left", 3)] {
            let v = samples.iter().map(|x| geom::apply(&geom::Mat3(x.matrix), patterns[p])).collect();
            written.push((id, keys(v, 1e-4)))
        }
    } else if plane {
        for (id, q) in [("top_left", [0.0, 0.0]), ("top_right", [1.0, 0.0]), ("bottom_left", [0.0, 1.0]), ("bottom_right", [1.0, 1.0])] {
            let base = n.params.value(schema, id, t0);
            // a corner pin keeps its corners on the thing, a plane starts from the whole frame
            let from = if n.kind == "corner_pin" { [base[0] as f64, base[1] as f64] } else { q };
            let v = samples.iter().map(|x| geom::apply(&geom::Mat3(x.matrix), from)).collect();
            written.push((id, keys(v, 1e-4)))
        }
    } else {
        // about the same middle as the renderer turns and scales
        let mid = match n.kind.as_str() {
            "mask.ellipse" | "mask.rect" | "shape" if n.shapes.is_empty() => n.params.value(schema, "center", t0),
            _ => {
                let pts: Vec<[f32; 2]> = n.shapes.iter().filter(|s| !s.off).flat_map(|s| s.at(t0)).map(|p| p.p).collect();
                let k = pts.len().max(1) as f32;
                [pts.iter().map(|p| p[0]).sum::<f32>() / k, pts.iter().map(|p| p[1]).sum::<f32>() / k, 0.0, 0.0]
            }
        };
        let of = PlaneTrack { center: [mid[0] as f64, mid[1] as f64], ..t.clone() };
        let frames: Vec<(Time, i64)> = samples.iter().zip(&at).map(|(x, t)| (*t, x.frame)).collect();
        let k = of.window_keys(&frames, WindowBase::default(), 3e-4);
        written.push(("track_pos", k.pos));
        written.push(("track_scale", k.scale));
        written.push(("track_rotation", k.rotation));
    }
    let (_, info) = app.mutate(a, "Track node", |p| {
        ed::mutate_comp(p, cid_, |_, g| {
            let n = g.find_mut(nid).context("the node is gone")?;
            for (id, k) in &written {
                put_keys(&mut n.params, schema, id, k)?
            }
            Ok(())
        })
    })?;
    let counts: serde_json::Map<String, Value> = written.iter().map(|(id, k)| (id.to_string(), json!(k.len()))).collect();
    Ok(with(info, with(summary(&s, &t), json!({"node": target, "at": s.time(r.at), "stopped": stopped, "keys": counts}))).into())
}
/// Where the outlines of an effect are at a moment: what is followed (the first of them), the middle of all, and how they are moved already.
fn outlines(e: &Effect, target: &str, t0: Time, asp: f64) -> Result<(Option<Region>, P2, WindowBase)> {
    let on: Vec<_> = e.masks.iter().filter(|m| !m.off).collect();
    ensure!(!on.is_empty(), "{target} has no outlines: mask op=add makes one");
    let mid = e.outlines_middle(t0).map(|m| m.map(f64::from)).with_context(|| format!("{target} has no outlines: mask op=add makes one"))?;
    let w = WindowBase::of(&Window { params: e.mask_params.clone(), ..Default::default() }, t0);
    let (co, si) = (w.rotation.to_radians().cos() * w.scale, w.rotation.to_radians().sin() * w.scale);
    let put = |p: P2| -> P2 {
        let d = [(p[0] - mid[0]) * asp, p[1] - mid[1]];
        [mid[0] + w.pos[0] + (d[0] * co - d[1] * si) / asp, mid[1] + w.pos[1] + d[0] * si + d[1] * co]
    };
    let first: Vec<P2> = on[0].at(t0).iter().map(|p| put([p.p[0] as f64, p.p[1] as f64])).collect();
    Ok(((first.len() > 2).then_some(Region::Polygon(first)), put(mid), w))
}
fn told(info: Value, target: &str, at: Value, stopped: bool, frames: usize, k: &pn_vision::track::WindowKeys) -> Value {
    with(
        info,
        json!({"fx": target, "at": at, "stopped": stopped, "frames": frames, "keys": {"track_pos": k.pos.len(), "track_scale": k.scale.len(), "track_rotation": k.rotation.len()}, "error_px": round(k.error * 1080.0, 3)}),
    )
}
/// The outlines of an effect of a track or of the timeline lie in its frame and move in its time: they follow what a clip shows there. Keys of other
/// times stay, so that one clip is followed after the other.
fn effect_of_frame(app: &App, c: &Ctx, a: &Args, seq: &SequenceRef, e: &Effect, target: &str) -> Result<Out> {
    let own = seq.video.iter().find(|t| t.fx.iter().any(|x| x.id == e.id));
    let clip = match a.get("clip") {
        Some(_) => a.clip("clip", app, seq)?,
        None => {
            let t = a.time("at", app, seq)?.unwrap_or_else(|| app.playhead(seq));
            let shown = |x: &&pn_model::ClipRef| x.kind == ClipKind::Media && x.enabled && x.contains(t);
            own.map_or_else(|| seq.video.iter().rev().collect::<Vec<_>>(), |t| vec![t])
                .into_iter()
                .find_map(|x| x.clips.iter().find(shown))
                .with_context(|| format!("there is no footage under {target} at {}: say with clip whose picture its outlines follow", tc(seq, t)))?
                .id
        }
    };
    let s = shot(app, a, seq, clip, None)?;
    let r = reach(app, a, &s)?;
    let (region_, place, w) = outlines(e, target, s.shows[r.at].0, s.aspect())?;
    let region = region(a, region_)?;
    let stop = Stop { c, stopped: Default::default() };
    let t = follow(c, &s, r, &super::track::What::Region(region.clone(), Dof::SIMILARITY), &stop, None)?;
    let stopped = stop.kept(a)?;
    let t = on_screen(&s, r, &t[0], &region);
    let (a0, b0) = found(&t)?;
    let frames: Vec<(Time, i64)> = t.samples[a0..=b0].iter().map(|x| (s.shows[x.frame as usize].0, x.frame)).collect();
    let k = PlaneTrack { center: place, ..t }.window_keys(&frames, w, 3e-4);
    let times: Vec<Time> = s.shows.iter().map(|x| x.0).collect();
    let (_, info) = app.mutate(a, "Track mask", |p| {
        let mut done = Err(anyhow!("the effect is gone"));
        super::super::params::with_fx(p, seq.id, e.id, |l, i| done = write_keys(&mut l[i].mask_params, &k, &["position", "scale", "rotation"], &times))?;
        done
    })?;
    Ok(with(told(info, target, s.time(r.at), stopped, frames.len(), &k), json!({"clip": cid(clip)})).into())
}
/// The outlines of an effect follow the picture of its clip. They lie on the picture itself, before its transform.
fn effect(app: &App, c: &Ctx, a: &Args, target: &str) -> Result<Out> {
    let seq = app.seq(a)?;
    let (clip, f) = match super::super::graphics::fx_of(&seq, target) {
        Ok(x) => x,
        Err(no) => {
            let id = target[3..].parse::<Id>().unwrap_or(0);
            if let Some(e) = seq.picture_fx().find(|x| x.id == id) {
                return effect_of_frame(app, c, a, &seq, e, target);
            }
            let p = app.project();
            ensure!(
                !p.groups.iter().any(|g| g.fx.iter().any(|x| x.id == id)),
                "{target} is an effect of a group: it works on every clip of it, and its outlines can follow none of them; put the effect on a clip, a track or the timeline"
            );
            return Err(no);
        }
    };
    let s = Shot::open(app, &seq, clip)?;
    let r = reach(app, a, &s)?;
    let e = s.clip.fx.iter().find(|x| x.id == f).cloned().context("fx")?;
    let key = |i: i64| s.shows[i as usize].1;
    let (sw, sh) = s.f.size();
    let asp = sw / sh;
    let (first, place, w) = outlines(&e, target, key(r.at as i64), asp)?;
    let region = region(a, first)?;
    // `follow` takes places in the frame of the timeline
    let shown = Region::Polygon(region.outline_px(sw, sh).iter().map(|p| s.at_frame(r.at, [p[0] / sw, p[1] / sh])).collect());
    let stop = Stop { c, stopped: Default::default() };
    let t = follow(c, &s, r, &super::track::What::Region(shown, Dof::SIMILARITY), &stop, None)?;
    let stopped = stop.kept(a)?;
    let (a0, b0) = found(&t[0])?;
    let of = PlaneTrack { center: place, aspect: asp, ..t[0].clone() };
    let (lo, hi) = (of.samples[a0].frame, of.samples[b0].frame);
    let frames: Vec<(Time, i64)> = s.shows[r.first..=r.end].iter().filter(|x| (lo..=hi).contains(&x.2)).map(|x| (x.1, x.2)).collect();
    let k = of.window_keys(&frames, w, 3e-4);
    let (_, info) = app.mutate(a, "Track mask", |p| {
        let e = p.clip_mut(seq.id, clip)?.fx.iter_mut().find(|x| x.id == f).context("the effect is gone")?;
        for (id, k) in [("track_pos", &k.pos), ("track_scale", &k.scale), ("track_rotation", &k.rotation)] {
            put_keys(&mut e.mask_params, schemas::window(), id, k)?
        }
        Ok(())
    })?;
    Ok(told(info, target, s.time(r.at), stopped, frames.len(), &k).into())
}
/// Keys of a parameter; one value where they are all the same.
pub(super) fn put_keys(p: &mut ParamSet, s: &'static pn_model::ParamSchema, id: &str, k: &[Keyframe]) -> Result<()> {
    match k {
        [] => p.reset(id),
        k if k.iter().all(|x| x.v == k[0].v) => {
            p.reset(id);
            p.set(s, id, k[0].v, None)?
        }
        // (all of them are found anew)
        k => p.replace_keys(s, id, k.to_vec())?,
    }
    Ok(())
}
/// What has a track already, and whose: a window of a clip's grade, the outlines of an effect of a clip.
enum Has {
    Window(Id, Id),
    Outlines(Id, Id),
}
impl Has {
    fn of(app: &App, seq: &SequenceRef, target: &str) -> Result<Has> {
        if let Some(w) = target.strip_prefix("window:").and_then(parse_id) {
            let (owner, _) = super::super::color::find_window(&app.project(), seq, w)?;
            ensure!(seq.clip(owner).is_some(), "{target} is not of a clip: what is attached goes with the picture of one");
            return Ok(Has::Window(owner, w));
        }
        ensure!(target.starts_with("fx:"), "target: '{target}' has no track that something could be attached to; a window (window:5) and an effect with outlines (fx:88) can");
        let (c, f) = super::super::graphics::fx_of(seq, target)?;
        Ok(Has::Outlines(c, f))
    }
    fn clip(&self) -> Id {
        let (Has::Window(c, _) | Has::Outlines(c, _)) = self;
        *c
    }
    /// The motion that was tracked, in the frame of the timeline; where it is away (nothing was found there) it is lost.
    fn motion(&self, s: &Shot, r: Reach, target: &str) -> Result<PlaneTrack> {
        let key = |i: usize| s.shows[i].1;
        let (asp, set, mid): (f64, pn_model::ParamSet, Box<dyn Fn(Time) -> P2>) = match self {
            // a window lies in the frame
            Has::Window(_, w) => {
                let g = s.clip.grade.as_ref().context("the clip has no grade")?;
                let w = g.nodes.iter().flat_map(|n| &n.windows).find(|x| x.id == *w).context("no such window")?.clone();
                let p = w.params.clone();
                (s.aspect(), p.clone(), Box::new(move |t| {
                    let c = p.v2(schemas::window(), pn_model::schemas::wp::CENTER, t);
                    [c.x as f64, c.y as f64]
                }))
            }
            // outlines lie on the picture
            Has::Outlines(_, f) => {
                let e = s.clip.fx.iter().find(|e| e.id == *f).context("fx")?.clone();
                let (sw, sh) = s.f.size();
                outlines(&e, target, key(r.at), sw / sh)?;
                let mid = move |t: Time| {
                    let pts: Vec<[f32; 2]> = e.masks.iter().filter(|m| !m.off).flat_map(|m| m.at(t)).map(|p| p.p).collect();
                    let k = pts.len().max(1) as f64;
                    [pts.iter().map(|p| p[0] as f64).sum::<f64>() / k, pts.iter().map(|p| p[1] as f64).sum::<f64>() / k]
                };
                let set = s.clip.fx.iter().find(|e| e.id == *f).context("fx")?.mask_params.clone();
                (sw / sh, set, Box::new(mid))
            }
        };
        ensure!(["track_pos", "track_scale", "track_rotation"].iter().any(|k| set.animated(k)), "{target} follows nothing yet: motion_track(op={}, target={target}) first", if target.starts_with("fx:") { "node" } else { "run" });
        let w = Window { params: set, ..Default::default() };
        // where its middle is, how it is turned and how large: a map of the frame, in heights of it
        let pose = |t: Time| {
            let (b, m) = (WindowBase::of(&w, t), mid(t));
            let (a, z) = (b.rotation.to_radians(), b.scale);
            let turn = geom::similarity(z * a.cos(), z * a.sin(), [0.0; 2]);
            (geom::compose(&geom::translation([(m[0] + b.pos[0]) * asp, m[1] + b.pos[1]]), &turn), b.pos)
        };
        let (from, at) = (pose(key(r.at)), |i: usize| pose(key(i)));
        let own = matches!(self, Has::Outlines(..));
        // where it is, in the frame (outlines lie on the picture, and go through what the clip does to that)
        let m = mid(key(r.at));
        let place = [m[0] + from.1[0], m[1] + from.1[1]];
        let center = if own { s.at_frame(r.at, place) } else { place };
        let about = [center[0] - 0.03, center[1] - 0.03, center[0] + 0.03, center[1] + 0.03];
        let mut out = PlaneTrack { reference: r.at as i64, aspect: s.aspect(), center: [0.5; 2], radius: 0.1, dof: Dof::SIMILARITY, samples: vec![] };
        for i in r.first..=r.end {
            let (m, pos) = at(i);
            let m = geom::compose(&geom::scaling(1.0 / asp, 1.0), &geom::compose(&geom::compose(&m, &geom::inverse(&from.0)), &geom::scaling(asp, 1.0)));
            let m = if own { s.went(r.at, i, &m, about) } else { m };
            let away = pos.iter().any(|p| p.abs() > 2.0);
            let status = if away { Status::Lost } else { Status::Tracked };
            out.push(PlaneSample { frame: i as i64, matrix: m.0, status, confidence: if away { 0.0 } else { 1.0 }, inliers: 0, visible: 0, residual: 0.0 });
        }
        out.center = center;
        Ok(out)
    }
}
/// op=attach: the clip `follower` (a title, a graphic, a picture) moves with something in the picture of `clip`.
pub(super) fn attach(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let has = a.str("target").map(|t| Has::of(app, &seq, t)).transpose()?;
    let clip = match &has {
        Some(h) => {
            let other = if a.get("clip").is_some() { Some(a.clip("clip", app, &seq)?) } else { None };
            ensure!(other.is_none_or(|c| c == h.clip()), "{} is of clip:{}, not of the clip that is named", a.str("target").unwrap_or(""), h.clip());
            h.clip()
        }
        None => a.clip("clip", app, &seq)?,
    };
    let to = a.clip("follower", app, &seq)?;
    let top = seq.clip(to).cloned().with_context(|| format!("no clip:{to}"))?;
    ensure!(clip != to, "a clip cannot be attached to itself");
    ensure!(seq.video.iter().any(|t| t.index_of(to).is_some()), "clip:{to} is not on a video track");
    let s = shot(app, a, &seq, clip, None)?;
    let r = reach(app, a, &s)?;
    let region = if has.is_some() { Region::Full } else { region(a, None)? };
    let (scales, turns, hides) = (a.bool("scale").unwrap_or(true), a.bool("rotate").unwrap_or(true), a.bool("occlude").unwrap_or(false));
    // what is attached may stay upright and as large as it is; the thing turns and grows all the same, and is only followed when that is known
    let dof = Dof::SIMILARITY;
    let stop = Stop { c, stopped: Default::default() };
    let (t, stopped) = match (&has, a.str("target")) {
        (Some(h), Some(target)) => (h.motion(&s, r, target)?, false),
        _ => {
            let t = follow(c, &s, r, &super::track::What::Region(region.clone(), dof), &stop, None)?;
            let stopped = stop.kept(a)?;
            (on_screen(&s, r, &t[0], &region), stopped)
        }
    };
    let (a0, b0) = found(&t)?;
    let (w, h) = (seq.width.max(1) as f64, seq.height.max(1) as f64);
    let v = schemas::clip_video();
    let lt = |i: i64| top.local_time(s.shows[i as usize].0);
    let t0 = lt(t.reference);
    let base = (top.video.value(v, "position", t0), top.video.value(v, "zoom", t0), top.video.float(v, "rotation", t0));
    let offset =
        a.get("offset").and_then(Value::as_array).map(|o| o.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).unwrap_or_default();
    ensure!(offset.is_empty() || offset.len() == 2, "offset: [x, y] pixels of the timeline");
    let off = [offset.first().copied().unwrap_or(0.0), offset.get(1).copied().unwrap_or(0.0)];
    let px = |q: P2| [q[0] * w, q[1] * h];
    let mut times = vec![];
    let (mut pos, mut zoom, mut rot) = (vec![], vec![], vec![]);
    for x in t.samples[a0..=b0].iter().filter(|x| x.status != Status::Lost) {
        // the motion near what is followed, in pixels: where its middle goes, how it turns and grows
        let m = geom::Mat3(x.matrix);
        let c0 = t.center;
        let (p0, p1) = (px(c0), px(geom::apply(&m, c0)));
        let e = 0.02;
        let (ex, ey) = (px(geom::apply(&m, [c0[0] + e / s.aspect(), c0[1]])), px(geom::apply(&m, [c0[0], c0[1] + e])));
        let (dx, dy) = ([(ex[0] - p1[0]) / (e * h), (ex[1] - p1[1]) / (e * h)], [(ey[0] - p1[0]) / (e * h), (ey[1] - p1[1]) / (e * h)]);
        let k = if scales { ((dx[0] * dy[1] - dx[1] * dy[0]).abs()).sqrt() } else { 1.0 };
        let a = if turns { (dx[1] - dy[0]).atan2(dx[0] + dy[1]) } else { 0.0 };
        // the middle of the attached picture keeps its place on the thing
        let mid = [w * 0.5 + base.0[0] as f64 + off[0] - p0[0], h * 0.5 + base.0[1] as f64 + off[1] - p0[1]];
        let q = [p1[0] + k * (a.cos() * mid[0] - a.sin() * mid[1]), p1[1] + k * (a.sin() * mid[0] + a.cos() * mid[1])];
        times.push(lt(x.frame));
        pos.push([q[0] - w * 0.5, q[1] - h * 0.5]);
        zoom.push([base.1[0] as f64 * k, base.1[1] as f64 * k]);
        rot.push([base.2 as f64 + a.to_degrees()])
    }
    // angles go on where they were
    for i in 1..rot.len() {
        let d: f64 = rot[i][0] - rot[i - 1][0];
        rot[i][0] -= 360.0 * (d / 360.0).round()
    }
    let keys = [
        ("position", fit_keys(&times, &pos, [0.15; 2])),
        ("zoom", fit_keys(&times, &zoom, [5e-4; 2])),
        ("rotation", fit_keys(&times, &rot, [0.02])),
    ];
    let lost: Vec<(Time, Time)> = {
        let mut v: Vec<(i64, i64)> = vec![];
        for x in t.samples.iter().filter(|x| x.status == Status::Lost) {
            match v.last_mut() {
                Some(l) if l.1 + 1 == x.frame => l.1 = x.frame,
                _ => v.push((x.frame, x.frame)),
            }
        }
        v.into_iter().map(|(a, b)| (lt(a), lt(b) + seq.rate.frame_dur())).collect()
    };
    let opacity = top.video.float(v, "opacity", t0);
    let (_, info) = app.mutate(a, "Attach to motion", |p| {
        let c = p.clip_mut(seq.id, to)?;
        for (id, k) in &keys {
            let skip = (*id == "zoom" && !scales) || (*id == "rotation" && !turns);
            if skip || k.is_empty() {
                continue;
            }
            c.video.replace_keys(v, id, k.clone())?
        }
        if hides && !lost.is_empty() {
            let hold = |t: Time, v: f32| Keyframe::new(t, v).with(pn_model::Interp::Hold);
            let mut k = vec![hold(lt(0).min(lost[0].0 - Time(1)), opacity)];
            for (a, b) in &lost {
                k.push(hold(*a, 0.0));
                k.push(hold(*b, opacity))
            }
            c.video.set_keys(v, "opacity", k)?
        }
        Ok(())
    })?;
    let counts: serde_json::Map<String, Value> = keys.iter().map(|(id, k)| (id.to_string(), json!(k.len()))).collect();
    Ok(with(
        info,
        with(summary(&s, &t), json!({"clip": cid(clip), "attached": cid(to), "at": s.time(r.at), "stopped": stopped, "keys": counts, "hidden": if hides { lost.len() } else { 0 }})),
    )
    .into())
}
