//! More nodes: filters, generated pictures, outlines and arrays, time, warps, channels, custom code (a part of `build`).
use super::*;
use crate::comp::shapes::{self, Geo, Item};
use pn_model::comp_kinds::Kind;
use pn_model::code_here;
use pn_model::pixel_code as code;

impl<'a> Build<'a, '_> {
    /// The ports and times a node of these reads; None: it reads as every other.
    pub(super) fn asked(&self, n: &CompNode, p: &ParamSet, t: Time) -> Option<Vec<(usize, Time)>> {
        let s = n.schema()?;
        let x = P::new(s, p, t);
        Some(match n.kind.as_str() {
            "time.switch" => vec![(self.switched(n, &x), t)],
            "time.fields" => {
                let other = t + self.step.mul_f64(x.f("apart") as f64);
                match x.i("mode") {
                    0 if n.input(1) != 0 => vec![(0, t), (1, t), (2, t)],
                    0 => vec![(0, t), (0, other), (2, t)],
                    _ => vec![(0, t), (2, t)],
                }
            }
            "shape.replicate" => {
                let mut v = vec![(1, t)];
                let step = x.f("time_step") as f64;
                let count = if step == 0.0 { 1 } else { replicas(&x).min(MOST_MOVED) };
                v.extend((0..count).map(|i| (0, t + self.step.mul_f64(step * i as f64))));
                v
            }
            _ => return self.flow_asked(n, &x, t),
        })
    }
    /// The port a switch shows; what is asked beyond them is the last one that is there.
    fn switched(&self, n: &CompNode, x: &P) -> usize {
        let last = n.inputs.iter().rposition(|i| *i != 0).unwrap_or(0);
        (x.i("input").max(1) as usize - 1).min(last)
    }
    /// The time a time node shows its picture of.
    pub(super) fn shown_time(&self, n: &CompNode, x: &P, t: Time) -> Option<Vec<Time>> {
        Some(match n.kind.as_str() {
            "time.stretch" => {
                let rate = self.plan.seq.rate;
                let f = x.f("frame") as f64;
                // frames of the timeline, in between them too
                vec![Time((f * rate.frame_dur().0 as f64).round() as i64)]
            }
            "time.average" => {
                let count = x.i("count").clamp(1, 16);
                let step = x.f("step") as f64;
                let first = match x.i("from") {
                    0 => -(count - 1) as f64 * 0.5,
                    1 => -(count - 1) as f64,
                    _ => 0.0,
                };
                (0..count).map(|i| t + self.step.mul_f64(step * (first + i as f64))).collect()
            }
            "time.keys" => {
                // what it is stretched to is the part of the composition's time that the clip that uses it shows, wherever that begins (backwards at its end)
                let (from, dur) = self.of.clip.life_run();
                let at = |tl| pn_model::links::User::new(&self.plan.project, self.user.clip, self.user.fx, self.user.comp, tl).ct;
                let (a, b) = (at(from), at(from + dur));
                let (from, long) = (a.min(b), if a == b { dur } else { (b - a).abs() });
                // (lengths are single floats and a stretch is a fraction: what falls on a frame but for what they round is that frame, not the one before)
                let rate = self.plan.seq.rate;
                let near = |t: Time| {
                    let f = rate.snap(t);
                    if (f - t).abs().0 * 1000 <= rate.frame_dur().0 { f } else { t }
                };
                let secs = |id: &str| near(Time::from_secs(x.f(id) as f64));
                let g = Comp { duration: secs("length"), intro: secs("intro"), outro: secs("outro"), ..Default::default() };
                vec![near(g.fitted(t - from, long).0)]
            }
            _ => return None,
        })
    }
    fn at_port(&mut self, k: &Key, n: &CompNode, port: usize, t: Time) -> Vid {
        match self.memo.get(&(k.0, n.input(port), t)) {
            Some(v) if n.input(port) != 0 => *v,
            _ => self.empty(),
        }
    }
    /// A kernel that looks around itself: how far in px (None: anywhere).
    pub(super) fn kern(&mut self, name: &'static str, ins: &[Vid], u: &[Row], lits: &[i32], reach: Option<f64>, edges: &Edges) -> Vid {
        let k = Kern { name, lits: lits.to_vec(), reach: if edges.all { None } else { reach }, frame: edges.on, code: None };
        self.ir.push(Op::Kern(Arc::new(k)), ins, u, false, edges.rod)
    }
    /// What lies beyond the picture: a picture of the frame may go on, a smaller one is nothing there and grows by what is done to it.
    pub(super) fn edges(&self, a: Vid, p: &P, grows: f64) -> Edges {
        let rod = self.ir.rod(a);
        let edge = if p.has("edge") { p.i("edge") } else { 0 };
        if edge != 0 && rod == self.frame {
            return Edges { mode: edge, on: true, rod: self.frame, all: edge > 1 };
        }
        Edges { mode: 0, on: false, rod: rod.grown(grows, grows), all: false }
    }
    fn luma4(&self, last: f32) -> Row {
        let l = self.luma();
        [l[0], l[1], l[2], last]
    }
    /// The light of a direction on the screen (clockwise from the right), so far above it; the vertical axis goes up.
    fn lit(p: &P) -> [f32; 3] {
        let (a, e) = (p.rad("angle"), p.f("elevation").to_radians());
        [e.cos() * a.cos(), -e.cos() * a.sin(), e.sin()]
    }
    /// What vectors of a picture are in px, sideways and downwards.
    fn vectors(&self, p: &P) -> [f32; 2] {
        let (x, y) = if p.i("unit") == 1 { (self.w, self.h) } else { (self.px, self.px) };
        let s = if p.has("scale") { p.f("scale") as f64 } else { 1.0 };
        [(x * s) as f32, (y * s * if p.on("flip_y") { -1.0 } else { 1.0 }) as f32]
    }
    pub(super) fn more(&mut self, k: &Key, n: &'a CompNode, kind: &Kind, p: &P, set: &ParamSet, mask: Option<Vid>) -> Option<Vid> {
        let t = k.2;
        let mid = [self.w as f32 * 0.5, self.h as f32 * 0.5];
        Some(match kind.id {
            // ---- filters
            "filter.defocus" | "filter.vari_blur" => {
                let a = self.image(k, n, 0);
                let vari = kind.id == "filter.vari_blur";
                let (r, aspect) = (p.f("radius") as f64 * self.px, p.f("aspect") as f64);
                let amount = if vari { self.mask(k, n, 1) } else { None };
                if r <= 0.5 || (vari && amount.is_none()) {
                    if vari && r > 0.5 {
                        self.warn(format!("{}: nothing says how much it blurs where: connect 'amount'", n.title()))
                    }
                    return Some(a);
                }
                let reach = r * aspect.max(1.0) + 1.0;
                let e = self.edges(a, p, reach);
                let mut ins = vec![a];
                ins.extend(amount);
                let v = self.kern("kn_disc", &ins, &[[r as f32, aspect as f32, 0.0, 0.0]], &[vari as i32, e.mode], Some(reach), &e);
                self.limited(a, v, mask)
            }
            "filter.vector_blur" => {
                let (a, b) = (self.image(k, n, 0), self.image(k, n, 1));
                let limit = p.f("limit") as f64 * self.px;
                let reach = limit * p.f("shutter") as f64 * (0.5 + p.f("center").abs() as f64 * 0.5) + 2.0;
                let e = self.edges(a, p, reach);
                let v = self.vectors(p);
                let u = [[v[0], v[1], limit as f32, p.i("samples").clamp(2, 64) as f32], [p.f("shutter"), p.f("center"), 0.0, 0.0]];
                if p.f("shutter") <= 0.0 || limit <= 0.0 {
                    return Some(a);
                }
                let r = self.kern("kn_vector_blur", &[a, b], &u, &[e.mode], Some(reach), &e);
                self.limited(a, r, mask)
            }
            "filter.convolve" => {
                let a = self.image(k, n, 0);
                let text = p.text("matrix");
                if text.is_empty() {
                    return Some(a);
                }
                let m = match pn_model::edit::matrix(text) {
                    Ok(m) => m,
                    Err(e) => {
                        self.warn(format!("{}: {e}; the picture is handed on", n.title()));
                        return Some(a);
                    }
                };
                let (w, h) = (m[0].len(), m.len());
                let sum: f64 = m.iter().flatten().sum();
                let by = match p.f("divide") as f64 {
                    d if d != 0.0 => d,
                    _ if sum.abs() > 1e-9 => sum,
                    _ => 1.0,
                };
                let step = (p.f("step") as f64 * self.px).max(1e-3);
                let reach = step * (w.max(h) / 2) as f64 + 1.0;
                let e = self.edges(a, p, reach);
                let mut u = vec![[w as f32, h as f32, (1.0 / by) as f32, p.f("offset")], [step as f32, p.f("alpha"), 0.0, 0.0]];
                let flat: Vec<f32> = m.iter().flatten().map(|x| *x as f32).collect();
                u.extend(flat.chunks(4).map(|c| std::array::from_fn(|i| c.get(i).copied().unwrap_or(0.0))));
                let r = self.kern("kn_convolve", &[a], &u, &[e.mode], Some(reach), &e);
                self.limited(a, r, mask)
            }
            "filter.rank" => {
                let a = self.image(k, n, 0);
                let r = (p.f("radius") as f64 * self.px).round();
                if r < 1.0 {
                    return Some(a);
                }
                // as many places as a tile holds, further apart where the window is larger (a draft: a quarter of a small one)
                let draft = self.plan.opts.quality == crate::Quality::Draft;
                let most = if draft { 4.0 } else { 24.0 };
                let step = (r / most).ceil().max(1.0);
                if step > 1.0 && !draft {
                    self.warn(format!("{}: in a picture of this size it looks at every {} pixel of its window", n.title(), if step == 2.0 { "second".to_string() } else { format!("{step}th") }))
                }
                let own = (r / step).round().clamp(1.0, most);
                let reach = own * step + 1.0;
                let e = self.edges(a, p, reach);
                let u = [[own as f32, p.pct("rank"), step as f32, p.f("window")]];
                let v = self.kern(if own > 8.0 { "kn_rank_wide" } else { "kn_rank" }, &[a], &u, &[e.mode], Some(reach), &e);
                self.limited(a, v, mask)
            }
            "filter.grow" => {
                let a = self.image(k, n, 0);
                let r = p.f("radius") as f64 * self.px;
                if r.abs() < 0.02 {
                    return Some(a);
                }
                let mono = self.ir.vals[a].mono;
                let whole = self.ir.rod(a) == self.frame && !mono;
                // beyond the frame footage goes on: what is not there is not the least
                let from = if whole {
                    let e = Edges { mode: 1, on: true, rod: self.frame.grown(r.abs() + 2.0, r.abs() + 2.0), all: false };
                    self.kern("kn_extend", &[a], &[], &[1], Some(r.abs() + 3.0), &e)
                } else {
                    a
                };
                let rod = self.ir.rod(a).grown(r.max(0.0) + 1.0, r.max(0.0) + 1.0);
                let mut v = self.ir.push(Op::Grow(r as f32), &[from], &[], mono, if whole { self.ir.rod(from) } else { rod });
                if whole {
                    let u = [[0.0, 0.0, self.w as f32, self.h as f32], [0.0; 4]];
                    v = self.px(Px::at("px_crop"), &[v], &u, false, self.frame)
                }
                self.limited(a, v, mask)
            }
            "filter.bump" => {
                let a = self.image(k, n, 0);
                let step = (p.f("step") as f64 * self.px).round().max(1.0);
                let e = self.edges(a, p, step + 1.0);
                let l = Build::lit(p);
                let u = [[p.f("height") * self.px as f32, step as f32, p.pct("ambient"), 0.0], [l[0], l[1], l[2], 0.0], self.luma4(0.0)];
                let v = self.kern("kn_bump", &[a], &u, &[e.mode, p.i("source"), p.i("output")], Some(step + 1.0), &e);
                self.limited(a, v, mask)
            }
            "filter.grain" => {
                let a = self.image(k, n, 0);
                if p.f("amount") <= 0.0 {
                    return Some(a);
                }
                let pitch = (p.f("size") as f64 * self.px * 0.5).max(1.0) as f32;
                let moment = if p.on("moves") { self.plan.seq.rate.to_frame_round(t).rem_euclid(1 << 20) as f32 } else { 0.0 };
                let u = [[p.pct("amount"), pitch, moment, p.f("seed")], [p.f("red"), p.f("green"), p.f("blue"), 0.0]];
                let v = self.px(Px::at("px_grain").lit(&[p.on("mono") as i32]), &[a], &u, false, self.ir.rod(a));
                self.limited(a, v, mask)
            }
            // ---- generated pictures
            "gen.background" => {
                let u = [self.swatch(p.v("color_a")), self.swatch(p.v("color_b")), self.swatch(p.v("color_c")), self.swatch(p.v("color_d")), [self.w as f32, self.h as f32, 0.0, 0.0]];
                self.px(Px::at("px_background").lit(&[p.i("type"), p.i("mix_in")]), &[], &u, false, Area::ALL)
            }
            "gen.plasma" => {
                let phase = (p.f("phase") as f64 + p.f("speed") as f64 * t.secs()).rem_euclid(4096.0) as f32;
                let u = [
                    self.swatch(p.v("color_a")),
                    self.swatch(p.v("color_b")),
                    self.swatch(p.v("color_c")),
                    [1.0 / (p.f("scale") * self.px as f32).max(0.5), phase, p.f("seed"), 0.0],
                    [mid[0], mid[1], 0.0, 0.0],
                ];
                self.px(Px::at("px_plasma"), &[], &u, false, Area::ALL)
            }
            "gen.fractal" => {
                let c = p.v("center");
                let one = 3.0 / (self.h * p.f("zoom") as f64);
                let a = p.rad("rotation") as f64;
                let q = p.v("constant");
                let u = [
                    self.swatch(p.v("color_a")),
                    self.swatch(p.v("color_b")),
                    self.swatch(p.v("inside")),
                    [c[0], c[1], (a.cos() * one) as f32, (a.sin() * one) as f32],
                    [q[0], q[1], p.i("iterations").clamp(4, 512) as f32, p.f("cycle")],
                    [mid[0], mid[1], 0.0, 0.0],
                ];
                self.px(Px::at("px_fractal").lit(&[p.i("type")]), &[], &u, false, Area::ALL)
            }
            "gen.sky" => {
                let [a, b, c, d, e] = SKIES[p.i("sky").clamp(0, 14) as usize];
                let zs = (90.0 - p.f("sun_elevation")).to_radians();
                let focal = self.w * 0.5 / (p.f("fov") as f64 * 0.5).to_radians().tan();
                let gold = |chi: f32| 1.0 + c * ((d * chi).exp() - (d * std::f32::consts::FRAC_PI_2).exp()) + e * chi.cos() * chi.cos();
                let zenith = gold(zs) * (1.0 + a * b.exp());
                let u = [
                    self.swatch(p.v("zenith")),
                    self.swatch(p.v("haze")),
                    self.swatch(p.v("ground")),
                    self.swatch(p.v("sun_color")),
                    [p.rad("direction"), focal as f32, p.f("horizon") * self.h as f32, mid[0]],
                    [p.rad("sun_azimuth"), zs, p.f("exposure").exp2(), p.f("sun_size").to_radians()],
                    [a, b, c, d],
                    [e, zenith.max(1e-4), 0.0, 0.0],
                ];
                self.px(Px::at("px_sky").lit(&[p.on("sun") as i32]), &[], &u, false, Area::ALL)
            }
            "shape.pattern" => {
                let (a, o) = (p.rad("rotation"), p.v("offset"));
                let u = [
                    self.swatch(p.v("color_a")),
                    self.swatch(p.v("color_b")),
                    [mid[0] + o[0] * self.px as f32, mid[1] + o[1] * self.px as f32, a.cos(), a.sin()],
                    [p.f("size") * self.px as f32, p.pct("share"), p.f("softness") * self.px as f32, 0.0],
                ];
                self.px(Px::at("px_pattern").lit(&[p.i("type")]), &[], &u, false, Area::ALL)
            }
            "shape.halftone" => {
                let a = self.image(k, n, 0);
                let size = (p.f("size") as f64 * self.px).max(2.0);
                let soft = self.blur(a, size * 0.25);
                let r = p.rad("rotation");
                let mut u = vec![
                    [size as f32, r.cos(), r.sin(), 0.0],
                    [mid[0], mid[1], 0.0, 0.0],
                    self.luma4(p.f("source")),
                    self.swatch(p.v("ink")),
                    self.swatch(p.v("white")),
                ];
                u.extend(shapes::dots());
                let e = Edges { mode: 0, on: false, rod: self.ir.rod(a), all: false };
                let v = self.kern("kn_halftone", &[soft], &u, &[p.i("dot"), p.on("paper") as i32, p.on("own") as i32], Some(size + 2.0), &e);
                self.limited(a, v, mask)
            }
            "shape.replicate" => {
                let count = replicas(p);
                let step = p.f("time_step") as f64;
                let places = self.replica_places(p, count);
                let size = p.f("scale") as f64;
                let (cx, cy) = (self.w * 0.5, self.h * 0.5);
                let about = move |s: f64| Mat3([s, 0., cx - s * cx, 0., s, cy - s * cy, 0., 0., 1.]);
                if size <= 0.0 {
                    let e = self.empty();
                    let a = self.at_port(k, n, 0, t);
                    return Some(self.limited(a, e, mask));
                }
                if step != 0.0 {
                    // other moments are other pictures: one after the other
                    if count > MOST_MOVED {
                        self.warn(format!("{}: copies of other moments are drawn up to the {MOST_MOVED}th", n.title()))
                    }
                    let mut r = self.empty();
                    for (i, (m, o)) in places.iter().take(MOST_MOVED).enumerate() {
                        let v = self.at_port(k, n, 0, t + self.step.mul_f64(step * i as f64));
                        let v = self.xform(v, &[m.mul(&about(size))], 0, 0);
                        r = self.merge(r, v, 0, 0, 0, [*o, 1.0, 0.0, 1.0])
                    }
                    let a = self.at_port(k, n, 0, t);
                    return Some(self.limited(a, r, mask));
                }
                let a = self.at_port(k, n, 0, t);
                let one = self.xform(a, &[about(size)], 0, 0);
                let mut rod = Area::EMPTY;
                let mut u = vec![[places.len() as f32, 0.0, 0.0, 0.0]];
                for (m, o) in &places {
                    rod = rod.union(&self.ir.rod(one).mapped(m).unwrap_or(Area::ALL));
                    let b = m.inverse().0;
                    u.push([b[0] as f32, b[1] as f32, b[2] as f32, *o]);
                    u.push([b[3] as f32, b[4] as f32, b[5] as f32, 0.0])
                }
                let e = Edges { mode: 0, on: false, rod: rod.grown(1.0, 1.0), all: true };
                let v = self.kern("kn_replicate", &[one], &u, &[], None, &e);
                self.limited(a, v, mask)
            }
            "particle.render" => self.particles(k, n, p, t, mask),
            "3d.render" => self.space(k, n, p, t, mask),
            // what a stream or a scene is made of is looked at by whoever draws it
            _ if matches!(kind.out, PortType::Particles | PortType::Scene | PortType::Material) => self.empty(),
            "shape.render" => {
                let below = self.image(k, n, 1);
                let g = self.geo_of(k, n, 0);
                let soft = p.f("softness") as f64 * self.px;
                let mut v = self.covered(&g, soft);
                if p.on("invert") {
                    v = self.scaled_mask(v, 1.0, true)
                }
                let o = p.pct("opacity");
                let c = self.swatch(p.v("fill_color"));
                let rod = self.ir.rod(v);
                let paint = match p.i("fill_type") {
                    0 => self.px(Px::new("px_color"), &[], &[c.map(|x| x * o)], false, Area::ALL),
                    ty => {
                        let d = self.swatch(p.v("fill_color_b"));
                        let u = [c.map(|x| x * o), d.map(|x| x * o), self.two_points(p, "fill_from", "fill_to")];
                        self.px(Px::at("px_gradient").lit(&[ty - 1]), &[], &u, false, Area::ALL)
                    }
                };
                let v = self.px(Px::new("px_alpha").lit(&[1]), &[paint, v], &[[0.0, 1.0, 0.0, 0.0]], false, rod);
                self.over(below, v, mask)
            }
            _ if kind.out == PortType::Shape => {
                let g = self.geometry(k, n, kind.id, p, set, t);
                self.geo.insert(*k, Arc::new(g));
                self.empty()
            }
            // ---- time
            "time.stretch" | "time.keys" => {
                let at = self.shown_time(n, p, t).and_then(|v| v.first().copied()).unwrap_or(t);
                let r = self.at_port(k, n, 0, at);
                let now = if mask.is_some() { self.at_port(k, n, 0, t) } else { r };
                self.limited(now, r, mask)
            }
            "time.average" => {
                let times = self.shown_time(n, p, t).unwrap_or_default();
                let list: Vec<Vid> = times.into_iter().map(|x| self.at_port(k, n, 0, x)).collect();
                let Some((first, rest)) = list.split_first() else { return Some(self.empty()) };
                let mut acc = *first;
                for (i, v) in rest.iter().enumerate() {
                    let rod = self.ir.rod(acc).union(&self.ir.rod(*v));
                    acc = self.px(Px::new("px_dissolve"), &[acc, *v], &[[1.0 / (i + 2) as f32, 0.0, 0.0, 0.0]], false, rod)
                }
                let now = if mask.is_some() { self.at_port(k, n, 0, t) } else { acc };
                self.limited(now, acc, mask)
            }
            "time.switch" => self.at_port(k, n, self.switched(n, p), t),
            "time.fields" => {
                let a = self.at_port(k, n, 0, t);
                let first = p.i("first");
                let r = match p.i("mode") {
                    0 => {
                        let b = if n.input(1) != 0 { self.at_port(k, n, 1, t) } else { self.at_port(k, n, 0, t + self.step.mul_f64(p.f("apart") as f64)) };
                        let rod = self.ir.rod(a).union(&self.ir.rod(b));
                        if a == b { a } else { self.px(Px { nums: false, ..Px::at("px_weave") }.lit(&[first]), &[a, b], &[], false, rod) }
                    }
                    m => {
                        let e = Edges { mode: 1, on: true, rod: self.ir.rod(a), all: false };
                        self.kern("kn_field", &[a], &[], &[if self.ir.rod(a) == self.frame { 1 } else { 0 }, m], Some(2.0), &e)
                    }
                };
                self.limited(a, r, mask)
            }
            // ---- warps
            "warp.grid" => {
                let a = self.image(k, n, 0);
                let (c, r) = (p.i("columns").clamp(1, 16) as usize, p.i("rows").clamp(1, 16) as usize);
                let Some(pts) = n.shapes.iter().find(|s| !s.off).map(|s| s.at(t)) else { return Some(a) };
                if pts.len() != (c + 1) * (r + 1) {
                    self.warn(format!("{}: it has {} points, a grid of {c} x {r} has {}", n.title(), pts.len(), (c + 1) * (r + 1)));
                    return Some(a);
                }
                let still = pts.iter().enumerate().all(|(i, q)| {
                    let want = [(i % (c + 1)) as f32 / c as f32, (i / (c + 1)) as f32 / r as f32];
                    (q.p[0] - want[0]).abs() < 1e-6 && (q.p[1] - want[1]).abs() < 1e-6
                });
                if still {
                    return Some(a);
                }
                let mut u = vec![[c as f32, r as f32, 0.0, 0.0], [self.w as f32, self.h as f32, 0.0, 0.0]];
                let at: Vec<[f32; 2]> = pts.iter().map(|q| [q.p[0] * self.w as f32, q.p[1] * self.h as f32]).collect();
                u.extend(at.chunks(2).map(|x| {
                    let b = x.get(1).copied().unwrap_or([0.0; 2]);
                    [x[0][0], x[0][1], b[0], b[1]]
                }));
                let e = self.anywhere(a, p);
                let v = self.kern("kn_grid", &[a], &u, &[e.mode, p.i("between")], None, &e);
                self.limited(a, v, mask)
            }
            "warp.displace" => {
                let (a, b) = (self.image(k, n, 0), self.image(k, n, 1));
                let m = p.v("amount");
                let limit = p.f("limit") as f64 * self.px;
                let e = self.edges(a, p, limit + 1.0);
                let c = p.v("center");
                let u = [
                    [m[0] * self.px as f32, m[1] * self.px as f32, p.f("zero"), limit as f32],
                    [c[0] * self.w as f32, c[1] * self.h as f32, 0.0, 0.0],
                    self.luma4(0.0),
                ];
                let v = self.kern("kn_displace", &[a, b], &u, &[e.mode, p.i("x"), p.i("y"), p.i("mode")], Some(limit + 2.0), &e);
                self.limited(a, v, mask)
            }
            "warp.vector" => {
                let (a, b) = (self.image(k, n, 0), self.image(k, n, 1));
                let limit = p.f("limit") as f64 * self.px;
                let e = self.edges(a, p, limit + 1.0);
                let (v, r) = (self.vectors(p), p.rad("rotation"));
                let u = [[v[0], v[1], limit as f32, 0.0], [r.cos(), r.sin(), 0.0, 0.0]];
                let v = self.kern("kn_vector_warp", &[a, b], &u, &[e.mode], Some(limit + 2.0), &e);
                self.limited(a, v, mask)
            }
            "warp.lens" => {
                let a = self.image(k, n, 0);
                let q = ["k1", "k2", "k3", "p1", "p2"].map(|i| p.f(i));
                if q == [0.0; 5] && p.f("scale") == 1.0 {
                    return Some(a);
                }
                let c = p.v("center");
                let one = 0.5 * self.w.hypot(self.h);
                let u = [[c[0] * self.w as f32, c[1] * self.h as f32, one as f32, 1.0 / p.f("scale")], [q[0], q[1], q[2], 0.0], [q[3], q[4], 0.0, 0.0]];
                let e = self.anywhere(a, p);
                let v = self.kern("kn_lens", &[a], &u, &[e.mode, p.i("mode")], None, &e);
                self.limited(a, v, mask)
            }
            "warp.polar" => {
                let a = self.image(k, n, 0);
                let c = p.v("center");
                let u = [[c[0] * self.w as f32, c[1] * self.h as f32, p.f("radius") * self.px as f32, p.rad("rotation")], [self.w as f32, self.h as f32, 0.0, 0.0]];
                let e = self.anywhere(a, p);
                let v = self.kern("kn_polar", &[a], &u, &[e.mode, p.i("mode")], None, &e);
                self.limited(a, v, mask)
            }
            // ---- channels
            "channel.swizzle" => {
                let (a, b) = (self.image(k, n, 0), self.image(k, n, 1));
                let lits = [0, p.i("red"), p.i("green"), p.i("blue"), p.i("alpha")];
                let rod = if lits[1..].contains(&11) { Area::ALL } else { self.ir.rod(a).union(&self.ir.rod(b)) };
                let r = self.px(Px::new("px_channels").lit(&lits), &[a, b], &[self.luma_row()], false, rod);
                self.limited(a, r, mask)
            }
            "channel.depth" => {
                let a = self.image(k, n, 0);
                let below = self.mask(k, n, 1);
                let u = [[p.f("near"), p.f("far"), p.f("gamma"), p.f("invert")], self.luma4(0.0)];
                let v = self.px(Px::new("px_depth").lit(&[p.i("source")]), &[a], &u, true, Area::ALL);
                self.combine(below, v, p.i("combine"))
            }
            "channel.crypto" => {
                let below = self.mask(k, n, 0);
                let list = crate::comp::crypto::picked(set.text("pick"));
                let Some(path) = self.file_at(n, t).filter(|_| !list.is_empty()) else {
                    let v = self.px(Px::new("px_one"), &[], &[[0.0; 4]], true, Area::EMPTY);
                    let v = self.scaled_mask(v, 1.0, p.on("invert"));
                    return Some(self.combine(below, v, p.i("combine")));
                };
                let pick = crate::comp::crypto::Pick { written: crate::comp::crypto::written(&path), path, layer: set.text("layer").into(), picked: list };
                let v = self.ir.push(Op::Crypto(Arc::new(pick)), &[], &[], true, self.frame);
                let v = self.scaled_mask(v, 1.0, p.on("invert"));
                self.combine(below, v, p.i("combine"))
            }
            "channel.relight" => {
                let (a, b) = (self.image(k, n, 0), self.image(k, n, 1));
                let l = Build::lit(p);
                let c = self.swatch(p.v("color"));
                let s = p.f("strength");
                let u = [[l[0], l[1], l[2], p.f("ambient")], [c[0] * s, c[1] * s, c[2] * s, 0.0]];
                let r = self.px(Px::new("px_relight").lit(&[p.i("stored"), p.on("flip_y") as i32, p.on("normalize") as i32]), &[a, b], &u, false, self.ir.rod(a));
                self.limited(a, r, mask)
            }
            "custom" => {
                let a = self.image(k, n, 0);
                let text = set.text(code::CODE);
                if text.is_empty() {
                    return Some(a);
                }
                let program = code::program(text);
                let prog = match &*program {
                    Ok(x) => x,
                    Err(e) => {
                        self.warn(format!("{}: {e}; its first input is handed on", n.title()));
                        return Some(a);
                    }
                };
                // (code of a stranger reaches the compiler after a person has reviewed it on this Mac; a picture that is delivered waits while it is compiled apart)
                let may = if self.plan.opts.live { code_here::may_compile(text) } else { code_here::when_compiled(text, code_here::WAIT) };
                if let Err(why) = may {
                    self.warn(format!("{}: the program {}", n.title(), why.words()));
                    return Some(a);
                }
                let (b, c) = (self.image(k, n, 1), self.image(k, n, 2));
                let rate = self.plan.seq.rate;
                let mut u = vec![
                    [self.w as f32, self.h as f32, (self.w / self.px) as f32, (self.h / self.px) as f32],
                    [t.secs() as f32, rate.to_frame_round(t) as f32, 0.0, 0.0],
                    self.luma4(0.0),
                ];
                let s = code::schema(text);
                for d in &prog.params {
                    let v = if s.def(&d.id).is_some() { p.v(&d.id) } else { d.def };
                    u.push(if d.ty == ParamType::Color { self.swatch(v) } else { v })
                }
                let ins = [a, b, c];
                let reach = prog.reach.map(|r| r * self.px + 1.0);
                // what is made where nothing is cannot be said
                let k = Kern { name: "cx_main", lits: vec![], reach, frame: false, code: Some(program.clone()) };
                let v = self.ir.push(Op::Kern(Arc::new(k)), &ins, &u, false, Area::ALL);
                self.limited(a, v, mask)
            }
            "paint" => {
                let below = self.image(k, n, 0);
                let c = self.painted_cover(n, p, t);
                let c = self.scaled_mask(c, p.pct("opacity"), p.on("invert"));
                let r = match p.i("mode") {
                    0 => {
                        let color = self.swatch(p.v("color"));
                        let v = self.px(Px::new("px_color"), &[], &[color], false, Area::ALL);
                        let rod = self.ir.rod(c);
                        let v = self.px(Px::new("px_alpha").lit(&[1]), &[v, c], &[[0.0, 1.0, 0.0, 0.0]], false, rod);
                        self.merge(below, v, 0, 0, 0, [1.0, 1.0, 0.0, 1.0])
                    }
                    1 => {
                        let from = self.got(k, n, 1).unwrap_or(below);
                        let o = p.v("offset");
                        // what is painted is what lies that far away
                        let m = Mat3([1., 0., -(o[0] as f64) * self.px, 0., 1., -(o[1] as f64) * self.px, 0., 0., 1.]);
                        let v = self.xform(from, &[m], 0, 0);
                        self.limited(below, v, Some(c))
                    }
                    2 => {
                        let v = self.image(k, n, 1);
                        self.limited(below, v, Some(c))
                    }
                    _ => {
                        let v = self.empty();
                        self.limited(below, v, Some(c))
                    }
                };
                self.limited(below, r, mask)
            }
            "router" => self.image(k, n, 0),
            "router.mask" => match self.mask(k, n, 0) {
                Some(v) => v,
                None => self.px(Px::new("px_one"), &[], &[[0.0; 4]], true, Area::EMPTY),
            },
            _ => return None,
        })
    }
    /// What the strokes of a paint node cover: each along its line as far as it is written, with a brush that is as wide as the pressure was.
    fn painted_cover(&mut self, n: &CompNode, p: &P, t: Time) -> Vid {
        let k = p.f("track_scale") as f64;
        let r = p.f("width") as f64 * self.px * k * 0.5;
        let soft = p.f("softness") as f64;
        let on = || n.shapes.iter().filter(|s| !s.off);
        let all: Vec<pn_model::vector::VPoint> = on().flat_map(|s| s.at(t)).collect();
        let nothing = |b: &mut Self| b.px(Px::new("px_one"), &[], &[[0.0; 4]], true, Area::EMPTY);
        if all.is_empty() || r <= 0.0 {
            return nothing(self);
        }
        let count = all.len() as f64;
        let mid = [0, 1].map(|c| all.iter().map(|q| q.p[c] as f64).sum::<f64>() / count);
        let m = self.tracked(p, [mid[0] * self.w, mid[1] * self.h]);
        let (w, h) = (self.w, self.h);
        let map = |q: Pt| {
            let r = m.apply([q[0] * w, q[1] * h, 1.0]);
            [r[0] / r[2], r[1] / r[2]]
        };
        // (the feather of a point is what the pressure there lacks of all)
        let lines: Vec<(Line, ShapeOp, f32)> = on()
            .map(|s| {
                let mut l = outline::line(&s.at(t), s.open, &map, 1.0, 0.05);
                if l.feather.is_empty() {
                    l.feather = vec![[0.0; 2]; l.pts.len()]
                }
                (l, s.op, s.opacity)
            })
            .collect();
        let lengths: Vec<f64> = lines.iter().map(|l| shapes::length(&l.0)).collect();
        let total: f64 = lengths.iter().sum();
        let (a, b) = (p.pct("write_start") as f64, p.pct("write_end") as f64);
        let turn = p.on("in_turn");
        let mut before = 0.0;
        let mut acc: Option<Vid> = None;
        for ((l, op, opacity), len) in lines.into_iter().zip(lengths) {
            let (x, y) = if turn { ((a * total - before).max(0.0), (b * total - before).min(len)) } else { (a * len, b * len) };
            before += len;
            // a place is there as soon as it is its turn
            let dot = len <= 0.0 && (if turn { b * total >= before && b > 0.0 } else { b > 0.0 }) && a <= 0.0;
            let mut l = match dot {
                true => l,
                false if y - x <= 0.0 => continue,
                false => shapes::part(&l, x, y),
            };
            if l.pts.len() == 1 {
                l.pts.push(l.pts[0]);
                l.feather.push(l.feather[0])
            }
            let pressure: Vec<f64> = l.feather.iter().map(|f| (1.0 - f[0]).clamp(0.0, 1.0)).collect();
            let mean = pressure.iter().sum::<f64>() / pressure.len().max(1) as f64;
            l.feather = pressure
                .iter()
                .map(|q| {
                    let r = if p.on("pressure_width") { r * q } else { r };
                    [r, r * soft]
                })
                .collect();
            l.closed = false;
            let share = if p.on("pressure_opacity") { opacity * mean as f32 } else { opacity };
            let j = Job::strokes(vec![l], share);
            let rod = j.area;
            let v = self.ir.push(Op::Raster(Arc::new(j)), &[], &[], true, rod);
            acc = match (acc, op) {
                (None, ShapeOp::Subtract | ShapeOp::Intersect) => None,
                (None, _) => Some(v),
                (Some(a), op) => Some(self.combine(Some(a), v, op as i32)),
            }
        }
        match acc {
            Some(v) => v,
            None => nothing(self),
        }
    }
    /// The picture file that the media of a node shows at a time.
    fn file_at(&mut self, n: &CompNode, t: Time) -> Option<String> {
        let m = self.plan.project.media.get(&n.media)?;
        let f = crate::comp::crypto::picture_at(m, n.src_in + t, self.plan.seq.rate)?.to_string_lossy().to_string();
        if m.info.is_still() && n.kind == "channel.crypto" {
            crate::comp::crypto::hold(&f)
        }
        Some(f)
    }
    /// Reads anywhere in its picture, and is of the frame.
    fn anywhere(&self, a: Vid, p: &P) -> Edges {
        let frame = self.ir.rod(a) == self.frame;
        let mode = if frame { p.i("edge") } else { 0 };
        Edges { mode, on: frame, rod: if frame && mode == 1 { self.frame } else { Area::ALL }, all: true }
    }
    fn replica_places(&self, p: &P, count: usize) -> Vec<(Mat3, f32)> {
        let k = self.px;
        let tr = |x: f64, y: f64| Mat3([1., 0., x, 0., 1., y, 0., 0., 1.]);
        let turn = |a: f64, s: f64| Mat3([a.cos() * s, -a.sin() * s, 0., a.sin() * s, a.cos() * s, 0., 0., 0., 1.]);
        let c = p.v("center");
        let c = [c[0] as f64 * self.w, c[1] as f64 * self.h];
        let s = p.v("spacing");
        let s = [s[0] as f64 * k, s[1] as f64 * k];
        let (cols, rows) = (p.i("columns").clamp(1, 64) as usize, p.i("rows").clamp(1, 64) as usize);
        let sweep = p.rad("sweep") as f64;
        let start = p.rad("start") as f64;
        let closed = (sweep.abs() - std::f64::consts::TAU).abs() < 1e-6;
        let last = p.pct("last_opacity");
        (0..count)
            .map(|i| {
                let x = i as f64;
                let (d, a) = match p.i("layout") {
                    0 => ([(i % cols) as f64 - (cols - 1) as f64 * 0.5, (i / cols) as f64 - (rows - 1) as f64 * 0.5].map(|v| v), 0.0),
                    1 => {
                        let n = if closed { count as f64 } else { (count - 1).max(1) as f64 };
                        let a = start + sweep * x / n;
                        ([a.sin(), -a.cos()], a)
                    }
                    _ => ([x, x], s[1].atan2(s[0])),
                };
                let at = match p.i("layout") {
                    1 => [d[0] * p.f("radius") as f64 * k, d[1] * p.f("radius") as f64 * k],
                    _ => [d[0] * s[0], d[1] * s[1]],
                };
                let a = if p.on("orient") { a } else { 0.0 } + p.rad("rotation_step") as f64 * x;
                let m = tr(c[0] + at[0], c[1] + at[1]).mul(&turn(a, (p.f("scale_step") as f64).powf(x))).mul(&tr(-self.w * 0.5, -self.h * 0.5));
                (m, if count > 1 { 1.0 + (last - 1.0) * i as f32 / (count - 1) as f32 } else { 1.0 })
            })
            .collect()
    }
    // -------------------------------------------------------------- outlines
    pub(super) fn geo_of(&mut self, k: &Key, n: &CompNode, port: usize) -> Arc<Geo> {
        let id = n.input(port);
        self.geo.get(&(k.0, id, k.2)).filter(|_| id != 0).cloned().unwrap_or_default()
    }
    /// What an outline covers.
    pub(super) fn covered(&mut self, g: &Geo, soft: f64) -> Vid {
        match g {
            Geo::Item(i) => {
                if i.lines.is_empty() {
                    return self.px(Px::new("px_one"), &[], &[[0.0; 4]], true, Area::EMPTY);
                }
                let j = Job::new(vec![Part { lines: i.lines.clone(), weight: i.weight }], i.even_odd, soft, 0.0, false);
                let rod = j.area;
                self.ir.push(Op::Raster(Arc::new(j)), &[], &[], true, rod)
            }
            Geo::Many(v) => {
                let mut v: std::borrow::Cow<[Geo]> = std::borrow::Cow::Borrowed(v);
                // (many small ones that are joined by an operation are lines like the others: a picture for each of them takes long)
                if v.iter().filter(|g| matches!(g, Geo::Bool(..))).count() > 8 {
                    v = v.iter().map(|g| if matches!(g, Geo::Bool(..)) { g.one().map_or_else(|| g.clone(), Geo::Item) } else { g.clone() }).collect::<Vec<_>>().into()
                }
                let simple: Vec<&Item> = v.iter().filter_map(|g| if let Geo::Item(i) = g { Some(i) } else { None }).filter(|i| !i.lines.is_empty()).collect();
                let mut acc = None;
                for even in [false, true] {
                    let parts: Vec<Part> = simple.iter().filter(|i| i.even_odd == even).map(|i| Part { lines: i.lines.clone(), weight: i.weight }).collect();
                    if !parts.is_empty() {
                        let j = Job::new(parts, even, soft, 0.0, false);
                        let rod = j.area;
                        let x = self.ir.push(Op::Raster(Arc::new(j)), &[], &[], true, rod);
                        acc = Some(self.combine(acc, x, 0))
                    }
                }
                for g in v.iter().filter(|g| !matches!(g, Geo::Item(_))) {
                    let x = self.covered(g, soft);
                    acc = Some(self.combine(acc, x, 0))
                }
                match acc {
                    Some(v) => v,
                    None => self.px(Px::new("px_one"), &[], &[[0.0; 4]], true, Area::EMPTY),
                }
            }
            Geo::Bool(op, a, b) => {
                let (a, b) = (self.covered(a, soft), self.covered(b, soft));
                self.combine(Some(a), b, *op)
            }
        }
    }
    fn geometry(&mut self, k: &Key, n: &CompNode, id: &str, p: &P, set: &ParamSet, t: Time) -> Geo {
        let px = self.px;
        let tr = |x: f64, y: f64| Mat3([1., 0., x, 0., 1., y, 0., 0., 1.]);
        let turn = |a: f64, s: f64| Mat3([a.cos() * s, -a.sin() * s, 0., a.sin() * s, a.cos() * s, 0., 0., 0., 1.]);
        let tol = 0.01;
        let placed = |pts: Vec<Vec<Pt>>| -> Geo {
            let c = p.v("center");
            let m = tr(c[0] as f64 * self.w, c[1] as f64 * self.h).mul(&turn(p.rad("rotation") as f64, 1.0));
            Geo::item(pts.into_iter().map(Line::closed).collect()).mapped(&m)
        };
        let size = || {
            let s = p.v("size");
            (s[0] as f64 * px, s[1] as f64 * px)
        };
        match id {
            "shape.rect" => {
                let (w, h) = size();
                placed(vec![outline::rectangle(w, h, p.f("radius") as f64 * px, tol)])
            }
            "shape.ellipse" => {
                let (w, h) = size();
                placed(vec![outline::ellipse(w, h, tol)])
            }
            "shape.polygon" | "shape.star" => {
                let (w, h) = size();
                let star = id == "shape.star";
                let inner = if star { p.pct("inner") as f64 } else { 1.0 };
                placed(vec![outline::rounded(&outline::star(w, h, p.i("sides").max(3) as usize, inner, !star), p.f("radius") as f64 * px, tol)])
            }
            "shape.text" => {
                let face = crate::text_ffi::Face::resolve(set.text("font"), p.i("weight").clamp(1, 1000) as u16, p.on("italic"), 100.0).0;
                let lines = shapes::text(set.text("text"), &face, p.f("size") as f64 * px / 100.0, p.f("tracking") as f64 / 1000.0, tol);
                let c = p.v("center");
                let m = tr(c[0] as f64 * self.w, c[1] as f64 * self.h).mul(&turn(p.rad("rotation") as f64, 1.0));
                Geo::Many(lines.into_iter().map(|l| Geo::item(l).mapped(&m)).collect())
            }
            "shape.path" => {
                let (w, h) = (self.w, self.h);
                let lines: Vec<Line> = n
                    .shapes
                    .iter()
                    .filter(|o| !o.off)
                    .map(|o| {
                        let mut l = outline::line(&o.at(t), o.open, &|q| [q[0] * w, q[1] * h], px, tol);
                        l.feather.clear();
                        l
                    })
                    .collect();
                let mut g = Geo::item(lines);
                if let Geo::Item(i) = &mut g {
                    i.even_odd = p.on("even_odd")
                }
                g
            }
            "shape.outline" => {
                let g = self.geo_of(k, n, 0);
                let st = Stroke {
                    width: p.f("width") as f64 * px,
                    join: [Join::Miter, Join::Round, Join::Bevel][p.i("join").clamp(0, 2) as usize],
                    cap: [Cap::Butt, Cap::Round, Cap::Square][p.i("cap").clamp(0, 2) as usize],
                    miter: p.f("miter") as f64,
                };
                let trim = [p.pct("trim_start") as f64, p.pct("trim_end") as f64, p.pct("trim_offset") as f64];
                let dash = [p.f("dash") as f64 * px, p.f("gap") as f64 * px, p.f("dash_offset") as f64 * px];
                let plain = g.work() > shapes::WORK;
                if plain {
                    self.warn(format!("{}: there are too many outlines to take out what lies inside of them: every line is drawn", n.title()))
                }
                let left = std::cell::Cell::new(shapes::MOST_LINES);
                let out = g.outlined(
                    &|l| {
                        if left.get() == 0 {
                            return vec![];
                        }
                        let Some(l) = l.trimmed(trim[0], trim[1], trim[2]) else { return vec![] };
                        let list = if dash[0] > 0.0 { l.dashed(dash[0], dash[1], dash[2]) } else { vec![l] };
                        let most = left.get();
                        left.set(most - list.len().min(most));
                        list.iter().take(most).flat_map(|l| outline::stroke(l, &st, tol)).collect()
                    },
                    plain,
                );
                if left.get() == 0 {
                    self.warn(format!("{}: more than {} lines, the first of them are drawn", n.title(), shapes::MOST_LINES))
                }
                out
            }
            "shape.boolean" => {
                let (a, b) = (self.geo_of(k, n, 0), self.geo_of(k, n, 1));
                // in the order of `px_combine`
                Geo::Bool([0, 1, 2, 3][p.i("op").clamp(0, 3) as usize], a, b)
            }
            "shape.merge" => {
                let all: Vec<Geo> = (0..n.inputs.len()).filter(|i| n.input(*i) != 0).map(|i| Geo::clone(&self.geo_of(k, n, i))).collect();
                Geo::Many(all).flat()
            }
            "shape.transform" => {
                let g = self.geo_of(k, n, 0);
                let (o, s, c) = (p.v("offset"), p.v("scale"), p.v("pivot"));
                let c = [c[0] as f64 * self.w, c[1] as f64 * self.h];
                let m = tr(c[0] + o[0] as f64 * px, c[1] + o[1] as f64 * px)
                    .mul(&turn(p.rad("rotation") as f64, 1.0))
                    .mul(&Mat3::diag(s[0] as f64, s[1] as f64, 1.0))
                    .mul(&tr(-c[0], -c[1]));
                g.mapped(&m)
            }
            "shape.jitter" => {
                let g = self.geo_of(k, n, 0);
                let q = p.v("position");
                g.jittered(&shapes::Jitter {
                    position: [q[0] as f64 * px, q[1] as f64 * px],
                    rotation: p.f("rotation").to_radians() as f64,
                    scale: p.pct("scale") as f64,
                    points: p.f("points") as f64 * px,
                    seed: p.i("seed") as u32,
                })
            }
            "shape.grid" => {
                let g = self.geo_of(k, n, 0);
                let (c, r) = (p.i("columns").clamp(1, 64), p.i("rows").clamp(1, 64));
                let s = p.v("spacing");
                let m: Vec<Mat3> = (0..c * r)
                    .map(|i| tr(((i % c) as f64 - (c - 1) as f64 * 0.5) * s[0] as f64 * px, ((i / c) as f64 - (r - 1) as f64 * 0.5) * s[1] as f64 * px))
                    .collect();
                self.copies(&g, &m, n)
            }
            "shape.duplicate" => {
                let g = self.geo_of(k, n, 0);
                let (o, c) = (p.v("offset"), p.v("center"));
                let c = [c[0] as f64 * self.w, c[1] as f64 * self.h];
                let m: Vec<Mat3> = (0..p.i("copies").clamp(1, 512))
                    .map(|i| {
                        let x = i as f64;
                        tr(o[0] as f64 * px * x, o[1] as f64 * px * x)
                            .mul(&tr(c[0], c[1]))
                            .mul(&turn(p.rad("rotation") as f64 * x, (p.f("scale") as f64).powf(x)))
                            .mul(&tr(-c[0], -c[1]))
                    })
                    .collect();
                self.copies(&g, &m, n)
            }
            "shape.connect" => {
                let g = self.geo_of(k, n, 0);
                let at = g.middles();
                let (d, w) = (p.f("distance") as f64 * px, p.f("width") as f64 * px);
                let pairs: Vec<(usize, usize)> = match p.i("mode") {
                    0 => (1..at.len()).map(|i| (i - 1, i)).collect(),
                    1 if at.len() > 2 => (0..at.len()).map(|i| (i, (i + 1) % at.len())).collect(),
                    1 => (1..at.len()).map(|i| (i - 1, i)).collect(),
                    m => (0..at.len()).flat_map(|i| (i + 1..at.len()).map(move |j| (i, j))).filter(|(i, j)| m == 3 || outline::len(outline::sub(at[*i], at[*j])) <= d).collect(),
                };
                if pairs.len() > shapes::MOST {
                    self.warn(format!("{}: {} lines, the first {} are drawn", n.title(), pairs.len(), shapes::MOST))
                }
                let st = Stroke { width: w, join: Join::Round, cap: Cap::Butt, miter: 4.0 };
                let lines = pairs.into_iter().take(shapes::MOST).map(|(i, j)| {
                    let l = Line { pts: vec![at[i], at[j]], closed: false, feather: vec![] };
                    Geo::item(outline::stroke(&l, &st, tol).into_iter().map(Line::closed).collect())
                });
                Geo::Many(lines.collect())
            }
            _ => Geo::default(),
        }
    }
    fn copies(&mut self, g: &Geo, m: &[Mat3], n: &CompNode) -> Geo {
        let own = g.count().max(1);
        let most = (shapes::MOST / own).max(1);
        if m.len() > most {
            self.warn(format!("{}: {} outlines, the first {} copies are drawn", n.title(), m.len() * own, most))
        }
        Geo::Many(m.iter().take(most).map(|m| g.mapped(m)).collect()).flat()
    }
}
/// Copies of other moments.
const MOST_MOVED: usize = 32;
fn replicas(p: &P) -> usize {
    match p.i("layout") {
        0 => (p.i("columns").clamp(1, 64) * p.i("rows").clamp(1, 64)) as usize,
        _ => p.i("copies").clamp(1, 256) as usize,
    }
}
/// What a filter does at the edges of its picture.
pub(super) struct Edges {
    pub mode: i32,
    /// The picture is the frame, which goes on.
    pub on: bool,
    pub rod: Area,
    /// It may read at the other side.
    pub all: bool,
}
/// a, b, c, d, e of the fifteen types of sky: CIE S 011/E:2003 (ISO 15469:2004), Spatial distribution of daylight — CIE standard general sky, table 1.
const SKIES: [[f32; 5]; 15] = [
    [4.0, -0.70, 0.0, -1.0, 0.0],
    [4.0, -0.70, 2.0, -1.5, 0.15],
    [1.1, -0.8, 0.0, -1.0, 0.0],
    [1.1, -0.8, 2.0, -1.5, 0.15],
    [0.0, -1.0, 0.0, -1.0, 0.0],
    [0.0, -1.0, 2.0, -1.5, 0.15],
    [0.0, -1.0, 5.0, -2.5, 0.30],
    [0.0, -1.0, 10.0, -3.0, 0.45],
    [-1.0, -0.55, 2.0, -1.5, 0.15],
    [-1.0, -0.55, 5.0, -2.5, 0.30],
    [-1.0, -0.55, 10.0, -3.0, 0.45],
    [-1.0, -0.32, 10.0, -3.0, 0.45],
    [-1.0, -0.32, 16.0, -3.0, 0.30],
    [-1.0, -0.15, 16.0, -3.0, 0.30],
    [-1.0, -0.15, 24.0, -2.8, 0.15],
];
