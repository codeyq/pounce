//! `motion_track op=camera`: the way of the camera that shot a clip, as a camera in space of a composition.
use super::attach::shot;
use super::*;
use pn_model::Keyframe;
use pn_three::math::{self, M34, V, add, cross, dot, len, mul, sub, unit};
use pn_three::solve::{self, Options, Pose, Solved, Track};
use pn_vision::features::{FeatureOptions, follow};
use pn_vision::keys::fit_keys;

/// px of a 1080-line frame between the first camera and what it looks at.
fn home(focal: f64) -> (f64, f64) {
    let fov = (2.0 * (0.5 / focal).atan()).to_degrees();
    (math::home(fov), fov)
}
/// From the space of the solver into that of the picture: turn, scale and way.
fn world(s: &Solved) -> (M34, f64, bool) {
    let Some(first) = s.poses.iter().flatten().next() else { return (M34::ID, 1.0, false) };
    let cam = first.camera();
    let (far, _) = home(s.focal);
    let eye = cam.col(3);
    let axis = cam.col(2);
    let mut depths: Vec<f64> = s.points.iter().map(|p| dot(sub(p.1, eye), axis)).filter(|d| *d > 0.0).collect();
    depths.sort_by(f64::total_cmp);
    let mid = depths.get(depths.len() / 2).copied().unwrap_or(1.0);
    let (axes, at, ground) = match solve::ground(s) {
        Some((c, n, _)) => {
            let y = mul(n, -1.0);
            let z = unit(sub(axis, mul(y, dot(axis, y))));
            let z = if len(z) > 0.5 { z } else { unit(cross(cam.col(0), y)) };
            let x = cross(y, z);
            // where it looks on the ground, if that is not far beyond what is known of it
            let k = dot(sub(c, eye), n) / dot(axis, n);
            let on = add(eye, mul(axis, k));
            let at = if dot(axis, n) < -0.02 && k > 0.0 && k < mid * 3.0 { on } else { c };
            ([x, y, z], at, true)
        }
        None => ([cam.col(0), cam.col(1), axis], add(eye, mul(axis, mid)), false),
    };
    let scale = far / len(sub(at, eye)).max(1e-12);
    let r = axes;
    let m = M34(std::array::from_fn(|i| [r[i][0] * scale, r[i][1] * scale, r[i][2] * scale, -dot(r[i], at) * scale]));
    (m, scale, ground)
}
/// Angles of a camera: up, right, clockwise.
fn angles(r: &M34) -> V {
    let m = &r.0;
    let x = (-m[1][2]).clamp(-1.0, 1.0).asin();
    [x.to_degrees(), m[0][2].atan2(m[2][2]).to_degrees(), m[1][0].atan2(m[1][1]).to_degrees()]
}
pub(super) fn camera(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let target = a.need("target")?;
    let (cid_, nid) = match target.strip_prefix("comp:").map(|t| t.split_once('/').map_or((t, ""), |x| x)) {
        Some((c, n)) if parse_id(c).is_some() => (parse_id(c).unwrap_or(0), parse_id(n)),
        _ => bail!("target: '{target}' is no composition; comp:<composition> makes a camera in it, comp:<composition>/<node> is a camera that is there"),
    };
    let p = app.project();
    let g = p.comp(cid_).with_context(|| format!("no comp:{cid_}"))?.clone();
    if let Some(n) = nid {
        let n = g.find(n).with_context(|| format!("comp:{cid_} has no node {n}"))?;
        ensure!(n.kind == "3d.camera", "{} is no camera: target is comp:{cid_}, or one of its cameras (kind 3d.camera)", n.title());
    }
    let clip = match a.get("clip") {
        Some(_) => a.clip("clip", app, &seq)?,
        None => {
            p.comp_users(cid_)
                .into_iter()
                .find(|u| u.0 == seq.id)
                .map(|u| u.1)
                .with_context(|| format!("timeline '{}' has no clip that uses comp:{cid_}", seq.name))?
        }
    };
    let user = seq.clip(clip).cloned().context("clip")?;
    let s = shot(app, a, &seq, clip, nid.map(|n| (cid_, n)))?;
    let (i0, i1) = s.range(app, a)?;
    let frames = || s.shows[i0..=i1].iter().map(|x| x.2);
    let (lo, hi) = (frames().min().unwrap_or(0), frames().max().unwrap_or(0));
    ensure!(hi - lo >= 4, "{} frames are too few: the way of a camera needs some seconds", hi - lo + 1);
    ensure!(hi - lo < 20_000, "more than 20000 frames: say with from and to which part");
    // places where nothing is followed: what moves by itself
    let asp = s.aspect();
    let out: Vec<[f64; 3]> = a
        .list("leave_out")
        .iter()
        .map(|v| serde_json::from_value::<[f64; 3]>(v.clone()).context("leave_out: [x, y, radius], 0..1 of the frame"))
        .collect::<Result<_>>()?;
    let inv = geom::inverse(&s.to_source(i0));
    let keep = |_: i64, q: P2| {
        let p = geom::apply(&inv, q);
        out.iter().all(|o| ((p[0] - o[0]) * asp).hypot(p[1] - o[1]) > o[2])
    };
    let stop = super::track::Stop { c, stopped: Default::default() };
    let progress = |x: f64| (c.progress)(x * 0.6, "following");
    let cancelled = || !stop.go();
    let ctl = Ctl { progress: &progress, cancelled: &cancelled };
    let found = follow(&s.f.src, lo, hi, &FeatureOptions::default(), &keep, &ctl)?;
    ensure!(!stop.stopped.get(), "cancelled; nothing was written");
    let tracks: Vec<Track> = found
        .iter()
        .map(|f| Track {
            seen: f
                .p
                .iter()
                .enumerate()
                .map(|(i, q)| {
                    let p = geom::apply(&inv, *q);
                    ((f.first - lo) as u32 + i as u32, [(p[0] - 0.5) * asp, p[1] - 0.5])
                })
                .filter(|x| (x.0 as i64) <= hi - lo)
                .collect(),
        })
        .collect();
    let fov = a.f64("fov");
    ensure!(fov.is_none_or(|v| (1.0..=175.0).contains(&v)), "fov: 1 to 175 degrees of the height of the frame");
    let o = Options { aspect: asp, focal: fov.map(|v| 0.5 / (v.to_radians() * 0.5).tan()), bends: a.bool("lens").unwrap_or(true), ..Default::default() };
    let told = |x: f64| {
        (c.progress)(0.6 + 0.4 * x, "solving");
        !stop.go()
    };
    let r = solve::run(&tracks, (hi - lo + 1) as usize, &o, &told).map_err(|e| anyhow!("{e}. {} places were followed; from and to choose a part, leave_out leaves out what moves by itself, fov says the field of view", tracks.len()))?;
    let (m, _, ground) = world(&r);
    let (_, view) = home(r.focal);
    // a camera that goes along its own view: the points flow out of one place, and how wide it sees cannot be told apart from how far they are
    let ahead = {
        let solved: Vec<Pose> = r.poses.iter().flatten().copied().collect();
        match (solved.first(), solved.last()) {
            (Some(p0), Some(p1)) if fov.is_none() && !r.turns => {
                let d = sub(p1.place(), p0.place());
                let axis = p0.camera().col(2);
                let share = dot(d, axis).abs() / len(d).max(1e-12);
                (len(d) > 1e-9 && share > 0.9).then_some(share)
            }
            _ => None,
        }
    };
    // keys at the moments that the composition shows
    let (mut at, mut place, mut turn) = (vec![], vec![], vec![]);
    let mut missing = 0;
    for x in &s.shows[i0..=i1] {
        let Some(pose) = r.poses.get((x.2 - lo) as usize).copied().flatten() else {
            missing += 1;
            continue;
        };
        let cam = pose.camera();
        let pos = m.point(cam.col(3));
        let axes = M34(std::array::from_fn(|i| {
            let row = [m.0[i][0], m.0[i][1], m.0[i][2]];
            let k = len(row);
            [dot(row, cam.col(0)) / k, dot(row, cam.col(1)) / k, dot(row, cam.col(2)) / k, 0.0]
        }));
        let mut q = angles(&axes);
        if let Some(l) = turn.last() as Option<&[f64; 3]> {
            // the angle that goes on from the one before
            for i in 0..3 {
                q[i] = l[i] + (q[i] - l[i] + 180.0).rem_euclid(360.0) - 180.0
            }
        }
        at.push(links::comp_time(&p, &user, x.0));
        place.push(if r.turns { [0.0, 0.0, -home(r.focal).0] } else { pos });
        turn.push(q)
    }
    ensure!(at.len() >= 2, "too few frames could be solved");
    let kp: Vec<Keyframe> = fit_keys(&at, &place, [0.05; 3]);
    let kt: Vec<Keyframe> = fit_keys(&at, &turn, [0.004; 3]);
    let cloud: Vec<u8> = r.points.iter().flat_map(|p| m.point(p.1)).flat_map(|v| (v as f32).to_le_bytes()).collect();
    let bent = r.k1.abs() > 0.003;
    let loader = g.nodes.iter().find(|n| n.kind == "media").map(|n| n.id);
    let (made, info) = app.mutate(a, "Track camera", |p| {
        let mut made = json!({});
        let new = |p: &mut Project, kind: &str, label: &str, set: ParamSet| ed::add_comp_node(p, cid_, &ed::NewNode { kind: kind.into(), label: label.into(), params: set, ..Default::default() });
        let cam = match nid {
            Some(n) => n,
            None => new(p, "3d.camera", "Tracked camera", ParamSet::default())?,
        };
        ed::mutate_comp(p, cid_, |_, g| {
            let n = g.find_mut(cam).context("the camera is gone")?;
            let sc = n.schema().context("schema")?;
            n.params.set_json(sc, "aim", &json!(false), None)?;
            n.params.set_json(sc, "type", &json!("perspective"), None)?;
            n.params.set_json(sc, "fov", &json!(view as f32), None)?;
            super::attach::put_keys(&mut n.params, sc, "position", &kp)?;
            super::attach::put_keys(&mut n.params, sc, "turn", &kt)
        })?;
        if nid.is_none() {
            let mut set = ParamSet::default();
            set.set_text("points", &pn_model::comp_space::points_text(&cloud));
            let pts = new(p, "3d.points", "Tracked points", set)?;
            let all = new(p, "3d.merge", "", ParamSet::default())?;
            ed::connect_comp_nodes(p, cid_, cam, all, 0)?;
            ed::connect_comp_nodes(p, cid_, pts, all, 1)?;
            let drawn = new(p, "3d.render", "", ParamSet::default())?;
            ed::connect_comp_nodes(p, cid_, all, drawn, 0)?;
            let mut last = drawn;
            if bent {
                // lines of the scene bend as those of the picture do
                let k = comp_kinds::kind("warp.lens").context("kind")?.schema;
                let mut set = ParamSet::default();
                set.set_json(k, "mode", &json!("distort"), None)?;
                set.set_json(k, "k1", &json!(r.k1 as f32), None)?;
                last = new(p, "warp.lens", "", set)?;
                ed::connect_comp_nodes(p, cid_, drawn, last, 0)?
            }
            if let Some(l) = loader {
                let was = p.comp(cid_).map_or(0, |g| g.output);
                let over = new(p, "merge", "", ParamSet::default())?;
                ed::connect_comp_nodes(p, cid_, l, over, 0)?;
                ed::connect_comp_nodes(p, cid_, last, over, 1)?;
                // what showed the footage shows what stands in it
                if was == l || was == 0 {
                    ed::connect_comp_nodes(p, cid_, over, 0, 0)?
                }
                made["over"] = json!(format!("comp:{cid_}/{over}"))
            }
            made["points"] = json!(format!("comp:{cid_}/{pts}"));
            made["scene"] = json!(format!("comp:{cid_}/{all}"));
            made["drawn_by"] = json!(format!("comp:{cid_}/{drawn}"))
        }
        made["camera"] = json!(format!("comp:{cid_}/{cam}"));
        Ok(made)
    })?;
    let px = r.error * 1080.0;
    let mut told = json!({
        "followed": tracks.len(), "used_points": r.points.len(), "frames": at.len(), "frames_missing": missing,
        "error_px": (px * 1000.0).round() / 1000.0, "fov": (view * 1000.0).round() / 1000.0, "focal_heights": (r.focal * 1e5).round() / 1e5, "k1": (r.k1 * 1e5).round() / 1e5,
        "ground": ground, "only_turns": r.turns, "keys": {"position": kp.len(), "turn": kt.len()},
    });
    if r.turns {
        told["note"] = json!("the camera turns and does not move: there is no depth, things stand wherever they are put")
    }
    if !ground && !r.turns {
        told["note"] = json!("no ground was found: space stands as the first frame sees it")
    }
    if let Some(share) = ahead {
        told["warnings"] = json!([format!(
            "the camera goes straight ahead along its view ({:.0} % of its way): how wide it sees cannot be told apart from how far things are, so its field of view ({:.1}°) and its way are a guess; give the field of view with fov",
            share * 100.0,
            view
        )]);
    }
    Ok(with(info, with(made, told)).into())
}
