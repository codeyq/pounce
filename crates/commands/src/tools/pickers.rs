//! White, grey and black pickers: a place of the picture says what it should be. The grey picker turns the white balance (temperature and tint)
//! until the place has no colour; the white and the black picker set gain and lift of the wheels, per channel, so that the place has no colour and
//! stands at diffuse white or at black. What other places do follows from the tool that was moved: gain holds black, lift holds white.
use super::*;
use crate::part::{fit, graph_input, part};
use pn_color::{ColorSpace, Gamut};
use pn_model::edit as ed;
use pn_render::grade::balance_matrix;

#[derive(Copy, Clone, PartialEq, Debug)]
enum Kind {
    White,
    Grey,
    Black,
}
/// Reflectance of white.
const WHITE: f64 = 0.9;
/// Width of what is picked, as a part of the frame's height.
const PLACE: f64 = 0.02;
/// The wheels of a node as they act on a channel: `((c + lift (1 - c)) gain)^(1/gamma) + offset`.
#[derive(Copy, Clone, Debug)]
struct Wheels {
    lift: [f64; 3],
    gamma: [f64; 3],
    gain: [f64; 3],
    offset: [f64; 3],
}
impl Wheels {
    fn of(v: impl Fn(&str) -> [f32; 4]) -> Wheels {
        let sum = |x: [f32; 4]| std::array::from_fn(|c| (x[c] + x[3]) as f64);
        let mul = |x: [f32; 4]| std::array::from_fn(|c| (x[c] * x[3]) as f64);
        Wheels { lift: sum(v("lift")), gamma: mul(v("gamma")), gain: mul(v("gain")), offset: sum(v("offset")) }
    }
    fn apply(&self, c: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|k| {
            let x = (c[k] + self.lift[k] * (1.0 - c[k])) * self.gain[k];
            (if x > 0.0 { x.powf(1.0 / self.gamma[k].max(0.02)) } else { x }) + self.offset[k]
        })
    }
    /// Gain that takes `c` to `to` in every channel.
    fn gain_for(&self, c: [f64; 3], to: f64) -> [f64; 3] {
        std::array::from_fn(|k| self.before_gamma(k, to) / (c[k] + self.lift[k] * (1.0 - c[k])))
    }
    /// Lift that takes `c` to `to`.
    fn lift_for(&self, c: [f64; 3], to: f64) -> [f64; 3] {
        std::array::from_fn(|k| (self.before_gamma(k, to) / self.gain[k].max(1e-6) - c[k]) / (1.0 - c[k]))
    }
    fn before_gamma(&self, k: usize, to: f64) -> f64 {
        let x = to - self.offset[k];
        if x > 0.0 { x.powf(self.gamma[k].max(0.02)) } else { x }
    }
}
/// Temperature and tint at which linear light `c` is neutral: the two logarithms of its ratios go to zero (Newton, in the limits of the sliders).
pub(super) fn neutral(g: Gamut, c: [f64; 3], limit: f64) -> [f64; 2] {
    let off = |v: [f64; 2]| {
        let l = balance_matrix(g, 0.0, v[0] as f32, v[1] as f32).apply(c);
        [(l[0].max(1e-9) / l[1].max(1e-9)).ln(), (l[2].max(1e-9) / l[1].max(1e-9)).ln()]
    };
    let mut v = [0.0f64; 2];
    for _ in 0..40 {
        let e = off(v);
        if e[0].abs().max(e[1].abs()) < 1e-7 {
            break;
        }
        const H: f64 = 0.5;
        let (a, b) = (off([v[0] + H, v[1]]), off([v[0], v[1] + H]));
        let j = [[(a[0] - e[0]) / H, (b[0] - e[0]) / H], [(a[1] - e[1]) / H, (b[1] - e[1]) / H]];
        let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        if det.abs() < 1e-12 {
            break;
        }
        let step = [(e[0] * j[1][1] - e[1] * j[0][1]) / det, (e[1] * j[0][0] - e[0] * j[1][0]) / det];
        // a far cast is approached in steps the matrix is nearly straight over
        for (v, s) in v.iter_mut().zip(step) {
            *v = (*v - s.clamp(-40.0, 40.0)).clamp(-limit, limit);
        }
    }
    v
}
/// The node up to its wheels: what the white and the black picker look at.
fn graph_before_wheels(g: &Grade, node: Id) -> Grade {
    let mut g = crate::part::graph_curve(g, node);
    if let Some(n) = g.node_mut(node) {
        for id in ["lift", "gamma", "gain", "offset", "lum_mix", "contrast", "pivot", "log_shadow", "log_mid", "log_high"] {
            n.params.reset(id)
        }
    }
    g
}
/// Mean light of a disc, in linear light of the node's space.
pub(super) fn light(px: &[[f32; 3]], (w, h): (u32, u32), xy: [f64; 2], size: f64, sp: ColorSpace) -> Option<[f64; 3]> {
    let (cx, cy, r) = (xy[0] * w as f64, xy[1] * h as f64, (size * 0.5 * h as f64).max(0.75));
    let (mut sum, mut n) = ([0f64; 3], 0.0);
    for y in (cy - r).floor().max(0.0) as u32..((cy + r).ceil() as u32).min(h) {
        for x in (cx - r).floor().max(0.0) as u32..((cx + r).ceil() as u32).min(w) {
            let c = px[(y * w + x) as usize];
            if (x as f64 + 0.5 - cx).hypot(y as f64 + 0.5 - cy) <= r && c.iter().all(|v| v.is_finite()) {
                sum = std::array::from_fn(|k| sum[k] + sp.tf.decode(c[k] as f64));
                n += 1.0;
            }
        }
    }
    (n > 0.0).then(|| sum.map(|v| v / n))
}
/// `grade(op=pick_white | pick_grey | pick_black)`.
pub(super) fn pick(app: &App, a: &Args, seq: &SequenceRef, owner: Id, node: Option<Id>) -> Result<Out> {
    let kind = match a.op() {
        "pick_white" => Kind::White,
        "pick_black" => Kind::Black,
        _ => Kind::Grey,
    };
    let xy = a.list("xy").iter().map(|v| v.as_f64().context("xy: two numbers of 0..1")).collect::<Result<Vec<_>>>()?;
    ensure!(xy.len() == 2 && xy.iter().all(|v| (0.0..=1.0).contains(v)), "xy is the place in the frame: [x, y] of 0..1 from the top left");
    let keep = a.bool("keep").unwrap_or(false);
    let p = app.project();
    let clip = seq.clip(owner);
    let at = a.time("at", app, seq)?.unwrap_or_else(|| clip.map_or(seq.duration() / 2, |c| c.start + c.dur / 2));
    if let Some(c) = clip {
        if let Some((t, _, _)) = seq.find(owner).filter(|f| f.0.kind != TrackKind::Video) {
            bail!("clip:{owner} on {} is {}: there is no picture to pick from", seq.track_label(t.id), if t.kind == TrackKind::Audio { "sound" } else { "a subtitle" })
        }
        ensure!(at >= c.start && at < c.end(), "clip:{owner} is not there at that time: {} is outside of it ({} to {})", tc(seq, at), tc(seq, c.start), tc(seq, c.end()));
    }
    // the corrector that is set: the named one, else the first
    let graph = match clip {
        Some(c) => c.grade.clone(),
        None if owner == seq.id => seq.grade.clone(),
        None => p
            .groups
            .iter()
            .find(|g| g.id == owner)
            .and_then(|g| [&g.pre, &g.post].into_iter().flatten().find(|x| node.is_none_or(|n| x.node(n).is_some())).cloned()),
    };
    let n = match (node, &graph) {
        (Some(n), Some(g)) => {
            let x = g.node(n).with_context(|| format!("no node:{owner}/{n}"))?;
            ensure!(x.kind == NodeType::Corrector, "node:{owner}/{n} is no corrector: it has no balance and no wheels");
            n
        }
        (Some(n), None) => bail!("no node:{owner}/{n}"),
        (None, Some(g)) => g.nodes.iter().find(|n| n.kind == NodeType::Corrector).map_or(0, |n| n.id),
        (None, None) => 0,
    };
    let (w, h) = fit(seq, 960, 960);
    let q = part(&p, seq, owner, seq.rate.snap_down(at), n, true, |g| match kind {
        Kind::Grey => graph_input(g, n),
        _ if g.node(n).is_some() => graph_before_wheels(g, n),
        _ => graph_input(g, n),
    })
    .context("there is no picture to pick from")?;
    let sp = q.space;
    let l = light(&q.pixels(&app.engine, w, h)?, (w, h), [xy[0], xy[1]], PLACE, sp).context("there is no picture at that place")?;
    let luma = |c: [f64; 3]| (0..3).map(|k| sp.gamut.luma()[k] * c[k]).sum::<f64>();
    ensure!(
        l.iter().any(|v| v.abs() > 1e-6) || kind == Kind::Black,
        "that place is empty or black: there is no colour to take the balance from"
    );
    // beyond what the camera records the channels are cut off one by one: what colour it had is gone
    let clipped = clip
        .and_then(|c| p.read_by(c))
        .and_then(|m| Some(pn_color::find_space(m.color_space())?.space.tf.sensor_clip()? * (m.exposure as f64).exp2()));
    if kind != Kind::Black {
        if let Some(top) = clipped {
            ensure!(
                l.iter().all(|v| *v < top * 0.97),
                "that place is clipped ({:.1} times white, the camera ends at {top:.1}): its colour is gone, pick a darker one",
                luma(l)
            );
        }
        ensure!(
            l.iter().all(|v| *v > 1e-5) && luma(l) > 0.004,
            "that place is too dark to say what colour the light has (under 0.4 % of white)"
        );
    }
    let s = schemas::node();
    let t = params::key_time(&p, seq, &params::Target::Node(owner, n), Some(at)).unwrap_or(at);
    let now = |id: &str| -> [f32; 4] {
        let d = s.find(id).map_or([0.0; 4], |i| s.defs[i].def);
        graph.as_ref().and_then(|g| g.node(n)).map_or(d, |x| x.params.value(s, id, t))
    };
    let mut sets: Vec<(&str, [f32; 4])> = vec![];
    let mut out = json!({});
    let within = |v: f64, [lo, hi]: [f32; 2]| (lo as f64..=hi as f64).contains(&v);
    let range = |id: &str| s.def(id).map_or([0.0, 0.0], |d| [d.min, d.max]);
    let mut far = vec![];
    match kind {
        Kind::Grey => {
            let limit = range("temp")[1] as f64;
            let v = neutral(sp.gamut, l, limit).map(|x| (x * 10.0).round() / 10.0);
            sets.push(("temp", [v[0] as f32, 0.0, 0.0, 0.0]));
            sets.push(("tint", [v[1] as f32, 0.0, 0.0, 0.0]));
            let done = balance_matrix(sp.gamut, 0.0, v[0] as f32, v[1] as f32).apply(l);
            let left = [done[0] / done[1] - 1.0, done[2] / done[1] - 1.0];
            if left.iter().any(|x| x.abs() > 0.01) {
                far.push("the cast is farther than temperature and tint reach: it is taken out as far as they go");
            }
            out["left"] = json!(left.map(r4));
        }
        _ => {
            let c = l.map(|x| sp.tf.encode(x));
            let k = Wheels::of(now);
            let level = match (keep, kind) {
                (true, _) => {
                    let o = k.apply(c).map(|x| sp.tf.decode(x));
                    sp.tf.encode(luma(o))
                }
                (_, Kind::White) => sp.tf.encode(WHITE),
                _ => sp.tf.encode(0.0),
            };
            let (id, v) = if kind == Kind::White {
                ensure!(
                    luma(l) > 0.03 && (0..3).all(|i| c[i] + k.lift[i] * (1.0 - c[i]) > 0.02),
                    "that place is too dark to be white ({:.1} % of it)",
                    luma(l) * 100.0
                );
                ("gain", k.gain_for(c, level))
            } else {
                ensure!(luma(l) < 0.3, "that place is too light to be black ({:.0} % of white)", luma(l) * 100.0);
                ("lift", k.lift_for(c, level))
            };
            // the ring holds what all channels share, the puck the colour
            let w = sp.gamut.luma();
            let all = if id == "gain" {
                (0..3).map(|i| w[i].max(0.0) * v[i].max(1e-6).ln()).sum::<f64>() / w.iter().map(|x| x.max(0.0)).sum::<f64>()
            } else {
                v.iter().sum::<f64>() / 3.0
            };
            let set: [f64; 4] = match id {
                "gain" => [v[0] / all.exp(), v[1] / all.exp(), v[2] / all.exp(), all.exp()],
                _ => [v[0] - all, v[1] - all, v[2] - all, all],
            };
            if !set.iter().all(|x| within(*x, range(id))) {
                far.push("the place is farther from there than the wheel reaches: it is moved as far as it goes");
            }
            sets.push((id, set.map(|x| ((x * 1e5).round() / 1e5) as f32)));
            out["level"] = json!(r4(level));
        }
    }
    let label = match kind {
        Kind::White => "Pick white",
        Kind::Grey => "Pick grey",
        Kind::Black => "Pick black",
    };
    let (_, info) = app.mutate(a, label, |p| {
        ed::mutate_graph(p, seq.id, owner, n, |g| {
            let id = if n == 0 { g.nodes.iter().find(|n| n.kind == NodeType::Corrector).context("no corrector node")?.id } else { n };
            let x = g.node_mut(id).context("no such node")?;
            for (k, v) in &sets {
                x.params.set(s, k, *v, Some(t))?
            }
            Ok(())
        })
    })?;
    let made = app.project();
    let id = match n {
        0 => made
            .seq(seq.id)
            .and_then(|s| s.clip(owner))
            .and_then(|c| c.grade.as_ref()?.nodes.iter().find(|n| n.kind == NodeType::Corrector).map(|n| n.id))
            .unwrap_or(0),
        n => n,
    };
    out["node"] = json!(format!("node:{owner}/{id}"));
    out["picked"] = json!({"xy": xy, "at": time_json(seq, at), "linear": l.map(r4), "light": r4(luma(l))});
    out["set"] = sets
        .iter()
        .map(|(k, v)| {
            (
                k.to_string(),
                if s.def(k).is_some_and(|d| d.ty.comps() > 1) { json!(v.map(|x| r4(x as f64))) } else { json!(r4(v[0] as f64)) },
            )
        })
        .collect::<serde_json::Map<_, _>>()
        .into();
    if !far.is_empty() {
        out["warnings"] = json!(far)
    }
    Ok(with(info, out).into())
}
fn r4(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::difference::{Lab, de2000};
    use pn_engine::Engine;
    use pn_media::{Image, ImageFormat};
    use pn_render::{Plan, Quality, RenderOpts, render_image};

    const SIZE: (u32, u32) = (480, 270);
    /// Upper half: a grey card and its neighbours in reflectance; lower half: colours.
    const GREYS: [f64; 6] = [0.9, 0.6, 0.36, 0.18, 0.09, 0.03];
    const COLOURS: [[f64; 3]; 6] =
        [[0.18, 0.08, 0.06], [0.54, 0.31, 0.24], [0.11, 0.19, 0.34], [0.1, 0.15, 0.05], [0.24, 0.22, 0.44], [0.13, 0.5, 0.41]];
    fn at(i: usize, colour: bool) -> [f64; 2] {
        [(i as f64 + 0.5) / 6.0, if colour { 0.75 } else { 0.25 }]
    }
    /// The card under a light that is not white, as a camera records it: synthetic, 16 bit, no noise.
    fn card(space: &str, cast: &dyn Fn([f64; 3]) -> [f64; 3]) -> Image {
        let sp = pn_color::space(space);
        let (w, h) = SIZE;
        let px = (0..w * h)
            .map(|k| {
                let (i, colour) = ((k % w * 6 / w) as usize, k / w >= h / 2);
                let l = if colour { Gamut::Rec709.to(sp.gamut).apply(COLOURS[i]) } else { [GREYS[i]; 3] };
                let c = cast(l).map(|x| sp.tf.encode(x).clamp(0.0, 1.0) as f32);
                [c[0], c[1], c[2], 1.0]
            })
            .collect();
        Image { w, h, px, color_space: "rec709".into() }
    }
    struct Rig {
        app: std::sync::Arc<App>,
        clip: Id,
    }
    impl Rig {
        fn new(name: &str, space: &str, img: &Image) -> Rig {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/pickers");
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(format!("{name}-{space}.png"));
            pn_media::save_image(&path, img, ImageFormat::Png16, 1.0).unwrap();
            let app = App::new(Engine::new());
            let mut r = Rig { app, clip: 0 };
            r.ok("media_import", json!({"paths": [path]}));
            let media = *r.app.engine.doc.snapshot().media.iter().next().unwrap().0;
            r.ok("color_manage", json!({"op": "input", "ids": [format!("media:{media}")], "space": space, "range": "full"}));
            r.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [SIZE.0, SIZE.1]}));
            r.ok("place", json!({"source": {"media": format!("media:{media}"), "in": "0", "out": "2"}}));
            r.clip = r.app.engine.doc.snapshot().active().unwrap().video[0].clips[0].id;
            r
        }
        fn ok(&self, tool: &str, a: Value) -> Value {
            self.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
        }
        fn err(&self, a: Value) -> String {
            match self.app.call(&Ctx::none(), "grade", a.clone()) {
                Ok(o) => panic!("{a} should fail: {}", o.json),
                Err(e) => format!("{e:#}"),
            }
        }
        fn pick(&self, op: &str, i: usize) -> Value {
            self.ok("grade", json!({"op": op, "clip": format!("clip:{}", self.clip), "xy": at(i, false), "at": "1"}))
        }
        /// The finished picture, Rec.709.
        fn shown(&self) -> Image {
            let p = self.app.engine.doc.snapshot();
            let s = p.active().unwrap().clone();
            let plan = Plan::build(&p, &s, Time::SECOND, &RenderOpts { quality: Quality::High, ..RenderOpts::new(SIZE.0, SIZE.1) });
            let set = self.app.engine.frames.collect(&plan);
            render_image(&pn_gpu::gpu().background, &plan, &self.app.engine.frames.lookup(&set)).unwrap().0
        }
    }
    /// L*a*b* of a patch, and its distance from the grey of the same lightness.
    fn patch(img: &Image, xy: [f64; 2]) -> ([f64; 3], f64) {
        let (cx, cy) = ((xy[0] * img.w as f64) as u32, (xy[1] * img.h as f64) as u32);
        let mut sum = [0f32; 4];
        for (x, y) in (0..81u32).map(|k| (cx + k % 9 - 4, cy + k / 9 - 4)) {
            let p = img.px[(y * img.w + x) as usize];
            sum = std::array::from_fn(|c| sum[c] + p[c] / 81.0);
        }
        let l = Lab::of("rec709-g24").at(sum.map(|x| x.clamp(0.0, 1.0)));
        (l, de2000(l, [l[0], 0.0, 0.0]))
    }
    type Cast = (&'static str, fn(Gamut, [f64; 3]) -> [f64; 3]);
    const CASTS: [Cast; 6] = [
        ("warm and green", |g, c| balance_matrix(g, 0.0, 45.0, -25.0).apply(c)),
        ("cold and magenta", |g, c| balance_matrix(g, 0.0, -60.0, 30.0).apply(c)),
        ("tungsten", |g, c| balance_matrix(g, 0.0, 110.0, 5.0).apply(c)),
        ("shade", |g, c| balance_matrix(g, 0.0, -90.0, -10.0).apply(c)),
        ("camera gains, warm", |_, c| [c[0] * 1.3, c[1], c[2] * 0.72]),
        ("camera gains, cold", |_, c| [c[0] * 0.75, c[1], c[2] * 1.28]),
    ];
    const CAMERAS: [&str; 6] = ["slog3-sgamut3cine", "nlog", "dlog-dgamut", "dlogm", "applelog", "gplog2"];
    /// The test of `color-auto` on a synthetic grey card: every cast, every camera, dE2000 <= 3 of the card and of its neighbours.
    #[test]
    fn the_grey_picker_takes_the_cast_off_a_grey_card() {
        let mut worst = (0.0f64, String::new());
        for (k, (name, cast)) in CASTS.iter().enumerate() {
            let space = CAMERAS[k % CAMERAS.len()];
            for space in [space, "slog3-sgamut3cine"] {
                let g = pn_color::space(space).gamut;
                let r = Rig::new(&format!("grey{k}"), space, &card(space, &|c| cast(g, c)));
                let before = patch(&r.shown(), at(3, false)).1;
                assert!(before > 4.0, "{name}: no cast to take off ({before:.2})");
                let o = r.pick("pick_grey", 3);
                assert!(o.get("warnings").is_none(), "{o}");
                let img = r.shown();
                for (i, v) in GREYS.iter().enumerate() {
                    let d = patch(&img, at(i, false)).1;
                    assert!(d < 3.0, "{name}, {space}: {v} is {d:.2} from grey, {o}");
                    if d > worst.0 {
                        worst = (d, format!("{name}, {space}, {v}"));
                    }
                }
                // as light as it was, and a second pick finds nothing to do
                let again = r.pick("pick_grey", 3);
                let t = |o: &Value, k: &str| o["set"][k].as_f64().unwrap();
                assert!((t(&o, "temp") - t(&again, "temp")).abs() < 0.3 && (t(&o, "tint") - t(&again, "tint")).abs() < 0.3, "{o} {again}");
            }
        }
        println!("worst: {:.2} ({})", worst.0, worst.1);
        assert!(worst.0 < 1.5, "{} {}", worst.0, worst.1);
    }
    #[test]
    fn white_and_black_stand_where_they_belong_and_have_no_colour() {
        let g = pn_color::space("slog3-sgamut3cine").gamut;
        // a little too dark, too flat and warm: 0.6 is the white of it, 0.09 the black
        let flat = |c: [f64; 3]| balance_matrix(g, -0.7, 30.0, 12.0).apply(c.map(|x| x * 0.9 + 0.03));
        let r = Rig::new("wb", "slog3-sgamut3cine", &card("slog3-sgamut3cine", &flat));
        let white = {
            let n = Rig::new("ref", "slog3-sgamut3cine", &card("slog3-sgamut3cine", &|c| c));
            patch(&n.shown(), at(0, false)).0[0]
        };
        let before = r.shown();
        assert!(patch(&before, at(0, false)).1 > 3.0 && patch(&before, at(5, false)).1 > 1.0);
        r.pick("pick_black", 5);
        r.pick("pick_white", 0);
        let img = r.shown();
        let ((w, dw), (k, dk)) = (patch(&img, at(0, false)), patch(&img, at(5, false)));
        assert!(dw < 3.0 && dk < 3.0, "white {dw:.2}, black {dk:.2} from grey");
        assert!((w[0] - white).abs() < 1.0, "white at L* {:.1}, diffuse white is {white:.1}", w[0]);
        assert!(k[0] < 2.0, "black at L* {:.1}", k[0]);
        // keep: the same light, no colour; the wheels alone are set
        let r = Rig::new("wbk", "slog3-sgamut3cine", &card("slog3-sgamut3cine", &flat));
        for (op, i) in [("pick_white", 1), ("pick_black", 4)] {
            let was = patch(&r.shown(), at(i, false)).0[0];
            let o = r.ok("grade", json!({"op": op, "clip": format!("clip:{}", r.clip), "xy": at(i, false), "at": "1", "keep": true}));
            let (l, d) = patch(&r.shown(), at(i, false));
            assert!(d < 3.0 && (l[0] - was).abs() < 1.0, "{op}: {d:.2} from grey, L* {was:.1} to {:.1}, {o}", l[0]);
        }
        let c = r.app.engine.doc.snapshot().active().unwrap().clip(r.clip).unwrap().clone();
        let n = &c.grade.as_ref().unwrap().nodes[0];
        assert!(n.params.is_default("temp") && !n.params.is_default("gain") && !n.params.is_default("lift"));
    }
    /// A node after others is balanced for what reaches it; one step back takes a pick off; an animated value gets a key.
    #[test]
    fn picks_are_edits_of_a_node_like_others() {
        let r = Rig::new("node", "nlog", &card("nlog", &|c| c));
        let c = format!("clip:{}", r.clip);
        r.ok("param_set", json!({"target": format!("node:{}/1", r.clip), "values": {"temp": 50, "tint": -20}}));
        let second = r.ok("grade_node", json!({"op": "add", "clip": c}))["node"].as_u64().unwrap();
        assert!(patch(&r.shown(), at(3, false)).1 > 4.0);
        let o = r.ok("grade", json!({"op": "pick_grey", "node": format!("node:{}/{second}", r.clip), "xy": at(3, false), "at": "1"}));
        assert_eq!(o["node"], format!("node:{}/{second}", r.clip));
        assert!(patch(&r.shown(), at(3, false)).1 < 1.0, "{o}");
        r.ok("history", json!({"op": "undo"}));
        assert!(patch(&r.shown(), at(3, false)).1 > 4.0);
        r.ok(
            "param_set",
            json!({"target": format!("node:{}/{second}", r.clip), "values": {"temp": {"keys": [{"t": 0, "v": 0}, {"t": 1.5, "v": 10}]}}}),
        );
        r.ok("grade", json!({"op": "pick_grey", "node": format!("node:{}/{second}", r.clip), "xy": at(3, false), "at": "1"}));
        let c = r.app.engine.doc.snapshot().active().unwrap().clip(r.clip).unwrap().clone();
        let n = c.grade.as_ref().unwrap().node(second).unwrap().clone();
        assert_eq!(n.params.keys("temp").map(|k| k.len()), Some(3));
        assert!(patch(&r.shown(), at(3, false)).1 < 1.0);
    }
    #[test]
    fn what_cannot_be_picked_says_why() {
        let sp = pn_color::space("slog3-sgamut3cine");
        let r = Rig::new(
            "no",
            "slog3-sgamut3cine",
            &card("slog3-sgamut3cine", &|c| {
                if c == [0.9; 3] {
                    [sp.tf.decode(0.95); 3]
                } else if c == [0.03; 3] {
                    [0.0005; 3]
                } else {
                    c
                }
            }),
        );
        let c = format!("clip:{}", r.clip);
        let e = |a: Value| {
            let mut v = json!({"op": "pick_grey", "clip": c, "xy": at(3, false), "at": "1"});
            a.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
            r.err(v)
        };
        assert!(e(json!({"xy": at(0, false)})).contains("clipped"), "{}", e(json!({"xy": at(0, false)})));
        assert!(e(json!({"xy": at(5, false)})).contains("too dark"));
        assert!(e(json!({"xy": [0.5]})).contains("xy"));
        assert!(e(json!({"xy": [1.5, 0.2]})).contains("xy"));
        assert!(e(json!({"at": "30"})).contains("not there at that time"));
        assert!(e(json!({"op": "pick_black", "xy": at(0, false)})).contains("too light"));
        // white balance ends somewhere: what it cannot reach is said
        let far = Rig::new("far", "slog3-sgamut3cine", &card("slog3-sgamut3cine", &|c| [c[0] * 2.6, c[1], c[2] * 0.25]));
        let o = far.pick("pick_grey", 3);
        assert!(o["warnings"][0].as_str().is_some_and(|w| w.contains("farther")), "{o}");
        assert!(e(json!({"op": "pick_white", "xy": at(5, false)})).contains("too dark"));
        let fx = r.ok("grade_node", json!({"op": "add", "clip": c, "kind": "parallel"}))["node"].clone();
        assert!(e(json!({"node": fx})).contains("no corrector"));
        assert_eq!(
            r.app.engine.doc.snapshot().active().unwrap().clip(r.clip).unwrap().grade.as_ref().unwrap().nodes[0].params,
            ParamSet::default(),
            "nothing was changed"
        );
    }
    #[test]
    fn newton_finds_the_white() {
        for g in [Gamut::DavinciWide, Gamut::Ap1, Gamut::Rec709] {
            for t in -3..=3 {
                for q in -3..=3 {
                    let (t, q) = (t as f64 * 30.0, q as f64 * 20.0);
                    let c = balance_matrix(g, 0.0, t as f32, q as f32).apply([0.18; 3]);
                    let v = neutral(g, c, 200.0);
                    let l = balance_matrix(g, 0.0, v[0] as f32, v[1] as f32).apply(c);
                    assert!((l[0] / l[1] - 1.0).abs() < 1e-4 && (l[2] / l[1] - 1.0).abs() < 1e-4, "{g:?} {t} {q}: {v:?} leaves {l:?}");
                }
            }
        }
    }
}
