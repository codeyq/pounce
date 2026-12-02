//! Keyframes of what is no number (color-dynamics, color-roto): the curves of a node, the points of a window; and one keyframe of everything that a node has.
use super::params::Target;
use super::*;
use pn_model::edit as ed;
use pn_model::{schemas, shapes};

/// A curve between two, as points: it goes through what both have at every place where one of them has a point.
fn mixed(kind: CurveKind, a: &Curve, b: &Curve, k: f32) -> Curve {
    if a == b || k == 0.0 {
        return a.clone();
    }
    let tone = matches!(kind, CurveKind::Y | CurveKind::R | CurveKind::G | CurveKind::B);
    let at = |c: &Curve, x: f32| if c.is_empty() { if tone { x } else { 0.5 } } else { pn_color::eval_curve(c, x, !tone, if tone { x } else { 0.5 }) };
    let mut xs: Vec<f32> = a.iter().chain(b).map(|p| p[0]).collect();
    if tone && (a.is_empty() || b.is_empty()) {
        xs.extend([0.0, 1.0])
    }
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|y, x| (*y - *x).abs() < 1e-4);
    xs.into_iter().map(|x| [x, at(a, x) + (at(b, x) - at(a, x)) * k]).collect()
}
/// The curves of a node at a moment, to be shown and changed (between two keys the picture has the values of both, this is their points).
pub fn curves_at(n: &Node, t: Time) -> Curves {
    let (a, b, k) = n.curves_between(t);
    if k == 0.0 || a == b {
        return a.clone();
    }
    let mut out = Curves::default();
    for kind in CURVE_KINDS {
        *out.get_mut(kind) = mixed(kind, a.get(kind), b.get(kind), k)
    }
    out
}
/// Changes the curves of a node: with keys at `t`, without a time in all that it has.
pub fn change_curves(n: &mut Node, t: Option<Time>, f: &dyn Fn(&mut Curves)) -> Result<()> {
    match t {
        Some(t) => {
            let mut c = curves_at(n, t);
            f(&mut c);
            shapes::set_key(&mut n.params, schemas::node(), shapes::CURVES, &mut n.shapes, t, c, false)
        }
        None => {
            f(&mut n.curves);
            n.shapes.iter_mut().for_each(f);
            Ok(())
        }
    }
}
/// The points of a window at a moment, or of all its moments.
pub fn change_points(w: &mut Window, t: Option<Time>, points: Vec<[f32; 2]>) -> Result<()> {
    match t {
        Some(t) => shapes::set_key(&mut w.params, schemas::window(), shapes::POINTS, &mut w.shapes, t, points, false),
        None => {
            w.points = points;
            w.shapes.clear();
            w.params.reset(shapes::POINTS);
            Ok(())
        }
    }
}
fn has_points(w: &Window) -> Result<()> {
    ensure!(matches!(w.kind, WindowType::Polygon | WindowType::Bezier), "window:{} has no points: center, size and rotation have keyframes of their own; grade_node op=window_convert makes a curve of it", w.id);
    Ok(())
}
/// `keyframe op=add` of a shape: what is there now has a key.
pub(super) fn add(app: &App, a: &Args, seq: &Sequence, t: &Target, kt: Time, hold: bool) -> Result<Out> {
    let sid = seq.id;
    let ((), info) = app.mutate(a, "Keyframe add", |p| match t {
        Target::Node(c, n) => ed::mutate_graph(p, sid, *c, *n, |g| {
            let id = if *n == 0 { g.nodes.first().map(|n| n.id).unwrap_or(0) } else { *n };
            let x = crate::there::node(g, id)?;
            ensure!(x.kind == NodeType::Corrector, "node {id} has no curves: a corrector has");
            let now = curves_at(x, kt);
            shapes::set_key(&mut x.params, schemas::node(), shapes::CURVES, &mut x.shapes, kt, now, hold)
        }),
        Target::Window(w) => {
            let (owner, n) = super::color::find_window(p, &p.seq(sid).context("no timeline")?.clone(), *w)?;
            ed::mutate_graph(p, sid, owner, n, |g| {
                let x = g.nodes.iter_mut().flat_map(|n| n.windows.iter_mut()).find(|x| x.id == *w).context("no window")?;
                has_points(x)?;
                let now = x.points_at(kt).into_owned();
                shapes::set_key(&mut x.params, schemas::window(), shapes::POINTS, &mut x.shapes, kt, now, hold)
            })
        }
        _ => bail!("shapes are of nodes and of windows"),
    })?;
    Ok(info.into())
}
/// The sets of a node and its windows.
fn sets(x: &mut Node) -> Vec<(&mut ParamSet, &'static ParamSchema)> {
    let s = x.schema();
    let Node { params, windows, .. } = x;
    std::iter::once((params, s)).chain(windows.iter_mut().map(|w| (&mut w.params, schemas::window()))).collect()
}
/// One keyframe of a whole node: of everything that is set in it and in its windows, curves and outlines too. `add` holds what is there, `remove` takes the
/// keys of that moment, `clear` all of them.
pub(super) fn whole(app: &App, a: &Args, seq: &Sequence, t: &Target, kt: Option<Time>, interp: Option<Interp>) -> Result<Out> {
    let Target::Node(c, n) = t else { bail!("param is required (without it op=add, remove and clear are of a whole node: target node:<clip>/<node>)") };
    let op = a.op();
    ensure!(matches!(op, "add" | "remove" | "clear"), "param is required: without it only add, remove and clear are of a whole node");
    ensure!(kt.is_some() || op == "clear", "at is required");
    let tol = Time(seq.rate.frame_dur().0 / 2);
    let at = kt.unwrap_or_default();
    let (done, info) = app.mutate(a, &format!("Node keyframe {op}"), |p| {
        ed::mutate_graph(p, seq.id, *c, *n, |g| {
            let id = if *n == 0 { g.nodes.first().map(|n| n.id).unwrap_or(0) } else { *n };
            let x = crate::there::node(g, id)?;
            let mut done = 0;
            let key = |k: &mut Keyframe| {
                if let Some(i) = interp {
                    k.interp = i
                }
            };
            if op == "add" && x.kind == NodeType::Corrector && (x.curves != Curves::default() || !x.shapes.is_empty()) {
                let now = curves_at(x, at);
                shapes::set_key(&mut x.params, schemas::node(), shapes::CURVES, &mut x.shapes, at, now, false)?;
                done += 1
            }
            if op == "add" {
                for w in x.windows.iter_mut().filter(|w| !w.shapes.is_empty()) {
                    let now = w.points_at(at).into_owned();
                    shapes::set_key(&mut w.params, schemas::window(), shapes::POINTS, &mut w.shapes, at, now, false)?;
                    done += 1
                }
            }
            for (ps, s) in sets(x) {
                let ids: Vec<String> = ps.iter().map(|v| v.id.to_string()).filter(|i| s.def(i).is_some_and(|d| !matches!(d.ty, ParamType::Str))).collect();
                for id in ids {
                    let shape = id == shapes::CURVES || id == shapes::POINTS;
                    let Some(i) = s.find(&id) else { continue };
                    match op {
                        "add" => {
                            if !shape {
                                let now = ps.get(s, i, at);
                                ps.add_key(s, &id, Keyframe { interp: if s.defs[i].ty.discrete() { Interp::Hold } else { Interp::Linear }, ..Keyframe::vec(at, now) })?;
                                done += 1
                            }
                            if interp.is_some() && !s.defs[i].ty.discrete() {
                                ps.change_keys(s, &id, |_, l| {
                                    let mut l = l.to_vec();
                                    l.iter_mut().filter(|k| k.t == at).for_each(key);
                                    Ok(l)
                                })?;
                            }
                        }
                        "remove" => done += ps.remove_key(&id, at, tol) as usize,
                        _ if ps.animated(&id) => {
                            ps.clear_keys(s, &id, at);
                            done += 1
                        }
                        _ => {}
                    }
                }
            }
            ensure!(done > 0, "{}", if op == "add" { "nothing is set in the node: there is nothing that a keyframe would hold" } else { "the node has no keyframe there" });
            Ok(done)
        })
    })?;
    Ok(with(info, json!({"node": format!("node:{c}/{n}"), "params": done})).into())
}
