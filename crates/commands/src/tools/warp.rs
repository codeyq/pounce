//! `grade op=warp` (color-mesh-warp): colours of a node taken to others, pins, and where a colour of the picture lies.
use super::*;
use pn_model::edit as ed;
use pn_render::warp;

/// "hue_sat" | "chroma_luma".
fn plane(a: &Args) -> Result<WarpPlane> {
    Ok(match a.str("plane") {
        None | Some("hue_sat") => WarpPlane::HueSat,
        Some("chroma_luma") => WarpPlane::ChromaLuma,
        Some(x) => bail!("plane: hue_sat or chroma_luma, not '{x}'"),
    })
}
fn points(a: &Args, plane: WarpPlane) -> Result<Vec<WarpPoint>> {
    let range = a.f64("range").unwrap_or(0.25);
    ensure!((0.02..=2.0).contains(&range), "range: 0.02 to 2, as far as a point reaches (the saturation is 1 at the rim)");
    a.list("points")
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let v: Vec<f64> = p.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
            ensure!(matches!(v.len(), 2 | 4) && p.as_array().is_some_and(|l| l.len() == v.len()), "points[{i}]: [from, from, to, to] takes a colour to another, [at, at] is a pin that stays; not {p}");
            let wide = |x: f64, y: f64| match plane {
                WarpPlane::HueSat => (-1.0..=2.0).contains(&x) && (0.0..=1.5).contains(&y),
                WarpPlane::ChromaLuma => (-1.0..=1.0).contains(&x) && (0.0..=warp::TOP).contains(&y),
            };
            let what = if plane == WarpPlane::HueSat { "hue 0 to 1 and saturation 0 to 1" } else { "chroma -1 to 1 and lightness 0 to 1.5" };
            ensure!(v.chunks(2).all(|c| wide(c[0], c[1])), "points[{i}]: {what}");
            let at = |k: usize| [v[k] as f32, v[k + 1] as f32];
            let pin = v.len() == 2;
            Ok(WarpPoint { plane, from: at(0), to: at(if pin { 0 } else { 2 }), range: range as f32, pin })
        })
        .collect()
}
fn view(n: &Node) -> Value {
    json!(n.warp.iter().map(|w| json!({"plane": w.plane, "from": w.from, "to": if w.pin { Value::Null } else { json!(w.to) }, "range": w.range, "pin": w.pin})).collect::<Vec<_>>())
}
/// The mesh of a plane: its lines' crossings, and where they go. Of hue and saturation 12 hues by 5 saturations, of the other 9 by 7.
pub fn mesh(points: &[WarpPoint], plane: WarpPlane, smooth: f64, share: f64) -> Vec<([f64; 2], [f64; 2])> {
    let f = warp::Field::new(plane, points, smooth).unwrap_or_default();
    let go = |p: [f64; 2]| {
        let d = f.at(p);
        (p, [p[0] + d[0] * share, p[1] + d[1] * share])
    };
    match plane {
        WarpPlane::HueSat => (0..12).flat_map(|h| (1..=5).map(move |s| [h as f32 / 12.0, s as f32 / 5.0])).map(|p| go(warp::polar(p))).collect(),
        WarpPlane::ChromaLuma => (0..7).flat_map(|y| (0..9).map(move |x| [x as f64 / 4.0 - 1.0, y as f64 / 3.0 - 1.0])).map(go).collect(),
    }
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    if a.get("xy").is_some() {
        // where a colour of the picture lies
        let (owner, node) = super::color::graph_args(app, a, &seq)?;
        let node = node.context("node is required")?;
        let xy: Vec<f64> = a.list("xy").iter().filter_map(Value::as_f64).collect();
        ensure!(xy.len() == 2 && xy.iter().all(|v| (0.0..=1.0).contains(v)), "xy: [x, y] of the frame, 0 to 1");
        let t = match a.time("at", app, &seq)? {
            Some(t) => crate::there::inside(&seq, t)?,
            None => app.playhead(&seq),
        };
        let src = crate::key_pick::source(&app.engine, &app.project(), &seq, owner, node, t)?;
        let c = src.mean(xy[0] as f32, xy[1] as f32, 1);
        let p = app.project();
        let n = super::color::ed_node(&p, &seq, owner, node).context("no such node")?;
        let light = src.space.gamut.to(pn_color::Gamut::Rec709).apply([0, 1, 2].map(|i| src.space.tf.decode(c[i] as f64)));
        let kt = super::params::key_time(&p, &seq, &super::params::Target::Node(owner, node), Some(t)).unwrap_or_default();
        let axis = n.params.float(schemas::node(), "warp_axis", kt) as f64;
        let r = |v: [f32; 2]| v.map(|x| (x as f64 * 1e4).round() / 1e4);
        return Ok(json!({"hue_sat": r(warp::hue_sat(light)), "chroma_luma": r(warp::chroma_luma(light, axis))}).into());
    }
    let to = super::color::node_targets(app, &seq, a)?;
    if a.get("points").is_none() {
        let p = app.project();
        let all: Vec<Value> = to
            .iter()
            .map(|(o, n)| {
                let x = super::color::ed_node(&p, &seq, *o, *n).unwrap_or_default();
                let s = x.params.float(schemas::node(), "warp_smooth", Time::ZERO) as f64 / 100.0;
                let plane = plane(a).unwrap_or_default();
                let far = warp::Field::new(plane, &x.warp, s).map_or(1.0, |f| (f.share * 1e3).round() / 1e3);
                json!({"node": format!("node:{o}/{n}"), "points": view(&x), "share_of_the_way": far, "mesh": mesh(&x.warp, plane, s, 1.0).iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>()})
            })
            .collect();
        return Ok(json!({"warps": all}).into());
    }
    let plane = plane(a)?;
    let new = points(a, plane)?;
    let add = match a.str("mode") {
        None | Some("replace") => false,
        Some("add") => true,
        Some(m) => bail!("mode: replace or add, not '{m}'"),
    };
    let (_, info) = app.mutate(a, "Warp", |p| {
        for (owner, n) in &to {
            ed::mutate_graph(p, seq.id, *owner, *n, |g| {
                let nid = if *n == 0 { g.output } else { *n };
                let x = crate::there::node(g, nid)?;
                ensure!(x.kind == NodeType::Corrector, "node {nid} is no corrector: colours are warped by correctors");
                if !add {
                    x.warp.retain(|w| w.plane != plane)
                }
                // one that begins where another did is meant instead of it
                x.warp.retain(|w| w.plane != plane || !new.iter().any(|y| (w.from[0] - y.from[0]).abs() < 1e-3 && (w.from[1] - y.from[1]).abs() < 1e-3));
                x.warp.extend(new.iter().cloned());
                let count = x.warp.iter().filter(|w| w.plane == plane).count();
                ensure!(count <= warp::MOST, "a warp has at most {} points and pins of one plane, this would be {count}", warp::MOST);
                Ok(())
            })?
        }
        Ok(())
    })?;
    Ok(with(info, json!({"nodes": to.iter().map(|(o, n)| format!("node:{o}/{n}")).collect::<Vec<_>>()})).into())
}
