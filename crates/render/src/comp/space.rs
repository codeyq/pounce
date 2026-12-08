//! Nodes of space: from a graph to what stands there at the moments of a picture, what it is made of, and from where it is seen.
use super::*;
use crate::three::{self, From_, Job, Light, Look, Mat, Moment, Picture, Sky, Thing, kind};
use pn_three::math::{looking, sub, unit};
use pn_three::solid::Shape;
use crate::titles::body;
use pn_model::schemas::tt;
use pn_three::{Camera, M34, solid};

/// What is gathered of a scene at one moment.
#[derive(Clone, Default)]
struct Got {
    things: Vec<Thing>,
    names: Vec<String>,
    lights: Vec<Light>,
    cam: Option<Camera>,
    sky: Option<(Sky, M34)>,
}
/// What surfaces of a scene are made of: the same at every moment of a picture.
#[derive(Clone, Default)]
struct Made {
    mats: Vec<Mat>,
    pictures: Vec<Picture>,
    ins: Vec<Vid>,
    by_node: HashMap<(usize, Id), u32>,
    full: bool,
    files: Vec<String>,
}
impl Made {
    fn mat(&mut self, m: Mat) -> u32 {
        // (equal ones are one)
        if let Some(i) = self.mats.iter().position(|x| *x == m) {
            return i as u32;
        }
        if self.mats.len() >= three::MATERIALS {
            self.full = true;
            return 0;
        }
        self.mats.push(m);
        self.mats.len() as u32 - 1
    }
    fn picture(&mut self, p: Picture) -> i32 {
        put(&mut self.pictures, p)
    }
}
fn put(list: &mut Vec<Picture>, p: Picture) -> i32 {
        let same = |a: &Picture| {
            a.part == p.part
                && match (&a.from, &p.from) {
                    (From_::Input(i), From_::Input(j)) => i == j,
                    (From_::File(_, i), From_::File(_, j)) => i == j,
                    _ => false,
                }
        };
        if let Some(i) = list.iter().position(same) {
            return i as i32;
        }
        if list.len() >= 255 {
            return -1;
        }
        list.push(p);
        list.len() as i32 - 1
}
/// Channel of a picture in a material.
const RED: i32 = 1 << 8;

fn d3(v: [f32; 4]) -> [f64; 3] {
    [v[0] as f64, v[1] as f64, v[2] as f64]
}
/// Where a node puts what it makes.
fn place(p: &P) -> M34 {
    let pivot = d3(p.v("pivot"));
    M34::moved(d3(p.v("position"))).mul(&M34::moved(pivot)).mul(&M34::faced(d3(p.v("turn")))).mul(&M34::scaled(d3(p.v("scale")))).mul(&M34::moved(pivot.map(|v| -v)))
}
/// Without what is not a turn and a way.
fn rigid(m: &M34) -> M34 {
    let z = unit(m.col(2));
    let x = unit(m.col(0));
    let y = unit(pn_three::math::cross(z, x));
    let x = pn_three::math::cross(y, z);
    let t = m.col(3);
    M34([[x[0], y[0], z[0], t[0]], [x[1], y[1], z[1], t[1]], [x[2], y[2], z[2], t[2]]])
}
pub(super) fn camera(p: &P, m: &M34) -> Camera {
    let mut c = Camera {
        fov: p.f("fov") as f64,
        flat: (p.i("type") == 1).then_some(p.f("height") as f64),
        shift: [p.v("shift")[0] as f64, p.v("shift")[1] as f64],
        focus: p.f("focus") as f64,
        lens: p.f("lens") as f64,
        near: p.f("near") as f64,
        far: if p.f("far") > 0.0 { p.f("far") as f64 } else { 1e9 },
        place: M34::ID,
    };
    let at = d3(p.v("position"));
    let target = d3(p.v("target"));
    let turn = match p.on("aim") {
        true => looking(sub(target, at)).mul(&M34::turned([0.0, 0.0, p.v("turn")[2] as f64])),
        false => M34::turned(d3(p.v("turn"))),
    };
    if p.on("at_target") {
        // (along its axis)
        c.focus = pn_three::math::dot(sub(target, at), turn.col(2)).max(0.01)
    }
    c.place = rigid(&m.mul(&M34::moved(at)).mul(&turn));
    c
}
/// Light of sRGB swatches in other primaries.
fn gamut_rows(space: ColorSpace) -> [[f32; 4]; 3] {
    let m = Gamut::Rec709.to(space.gamut);
    [0, 1, 2].map(|i| m.row(i)).map(|r| [r[0] as f32, r[1] as f32, r[2] as f32, 0.0])
}
impl<'a> Build<'a, '_> {
    /// Straight linear light of a swatch as reflectance, or as light of a white surface.
    fn reflectance(&self, c: [f32; 4]) -> [f32; 3] {
        let l = Gamut::Rec709.to(self.of.space.space.gamut).apply([0, 1, 2].map(|i| Transfer::Srgb.decode(c[i] as f64)));
        l.map(|v| v as f32)
    }
    /// The light of a white surface that a light of intensity 1 faces.
    fn white(&self) -> f32 {
        if self.of.space.scene { 1.0 } else { self.swatch(WHITE_SWATCH)[..3].iter().fold(0.0, |a: f32, b| a.max(*b)) }
    }
    fn own_light(&self, c: [f32; 4]) -> [f32; 3] {
        let k = self.white();
        self.reflectance(c).map(|v| v * k)
    }
    /// A swatch as it looks, straight.
    fn shown_color(&self, c: [f32; 4]) -> [f32; 3] {
        let s = self.swatch([c[0], c[1], c[2], 1.0]);
        [s[0], s[1], s[2]]
    }
    /// The part of the frame that the picture of a loader is in; everything is in all of it.
    fn part_of(&self, v: Vid) -> [f32; 4] {
        const ALL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
        let Op::Layer(i) = &self.ir.vals[v].op else { return ALL };
        let s = &self.ir.layers[*i];
        let l = &s.layer;
        let Some(m) = self.plan.project.media.get(&l.clip.media).filter(|_| l.clip.kind == ClipKind::Media && s.placed.is_none()) else { return ALL };
        let Some(x) = m.info.video.get(l.clip.stream as usize).or(m.info.video.first()).filter(|x| x.width > 0 && x.height > 0) else { return ALL };
        let seq = &self.plan.seq;
        let (w, h) = plan::fitted(&l.clip, l.local_t, x.width as f64, x.height as f64, seq);
        let (kw, kh) = ((w / seq.width.max(1) as f64).min(1.0) * 0.5, (h / seq.height.max(1) as f64).min(1.0) * 0.5);
        [0.5 - kw, 0.5 - kh, 0.5 + kw, 0.5 + kh].map(|v| v as f32)
    }
    /// A picture of a port for a surface.
    fn surface_picture(&mut self, scope: usize, n: &CompNode, port: usize, t: Time, made: &mut Made, all: bool) -> Option<i32> {
        let id = n.input(port);
        if id == 0 {
            return None;
        }
        let mut v = match self.geo.get(&(scope, id, t)).cloned() {
            Some(g) => self.covered(&g, 0.0),
            None => self.memo.get(&(scope, id, t)).copied()?,
        };
        let mono = self.ir.vals[v].mono;
        let mask_port = n.info().and_then(|k| k.port(port)).is_some_and(|p| p.ty == PortType::Mask);
        if mask_port && !mono {
            v = self.as_mask(v)
        }
        let part = if all { [0.0, 0.0, 1.0, 1.0] } else { self.part_of(v) };
        let i = made.ins.iter().position(|x| *x == v).unwrap_or_else(|| {
            made.ins.push(v);
            made.ins.len() - 1
        });
        let i = made.picture(Picture { from: From_::Input(i), part, premultiplied: !self.ir.vals[v].mono });
        (i >= 0).then_some(if self.ir.vals[v].mono { i | RED } else { i })
    }
    /// What a material node says, as a place in the list. `deep`: materials of materials.
    fn material(&mut self, scope: usize, id: Id, t: Time, made: &mut Made, deep: usize) -> Option<u32> {
        let n = self.scopes[scope].graph.node(id).filter(|_| id != 0 && deep < 16)?;
        if let Some(i) = made.by_node.get(&(scope, id)) {
            return Some(*i);
        }
        let k = n.info().filter(|k| k.out == PortType::Material)?;
        if !n.enabled {
            return match k.ports.iter().position(|p| p.ty == PortType::Material) {
                Some(i) => self.material(scope, n.input(i), t, made, deep + 1),
                None => None,
            };
        }
        let set = self.params(n, t).into_owned();
        let p = P::new(k.schema, &set, t);
        let tex = |b: &mut Self, made: &mut Made, id: &str| k.port_named(id).and_then(|i| b.surface_picture(scope, n, i, t, made, false)).unwrap_or(-1);
        let c = if p.has("color") { p.v("color") } else { [1.0; 4] };
        let o = if p.has("opacity") { p.pct("opacity") } else { 1.0 };
        let rc = self.reflectance(c);
        let mut m = Mat::new(kind::PBR, [rc[0], rc[1], rc[2], c[3] * o]);
        match n.kind.as_str() {
            "mat.pbr" | "mat.blinn" | "mat.phong" => {
                m.t0[0] = tex(self, made, "color");
                // (a picture is the colour; the swatch tints it)
                if m.t0[0] >= 0 && set.is_default("color") && !set.animated("color") {
                    m.color[..3].copy_from_slice(&[1.0; 3])
                }
                m.t0[3] = tex(self, made, "bump");
                m.a[3] = p.f("bump");
                m.t1[2] = tex(self, made, "opacity");
                let g = self.shown_color(p.v("glow"));
                let gain = p.f("glow_gain");
                m.emit = [g[0] * gain, g[1] * gain, g[2] * gain, kind::PBR];
                if n.kind == "mat.pbr" {
                    m.a[0] = p.pct("rough");
                    m.a[1] = p.pct("metal");
                    let f = p.f("ior") as f64;
                    m.a[2] = (((f - 1.0) / (f + 1.0)).powi(2)) as f32;
                    m.t0[1] = tex(self, made, "rough");
                    m.t0[2] = tex(self, made, "metal");
                    // a mask says all of it
                    if m.t0[1] >= 0 {
                        m.a[0] = 1.0
                    }
                    if m.t0[2] >= 0 {
                        m.a[1] = 1.0
                    }
                    m.t1[0] = tex(self, made, "normal");
                    m.b[1] = p.f("normals");
                    m.t1[1] = tex(self, made, "glow");
                    if m.t1[1] >= 0 && m.emit[..3] == [0.0; 3] {
                        m.emit[..3].copy_from_slice(&[gain; 3])
                    }
                } else {
                    let s = self.reflectance(p.v("shine"));
                    let a = p.pct("amount");
                    m.spec = [s[0] * a, s[1] * a, s[2] * a, p.f("exponent").max(1.0)];
                    m.b[0] = if a > 0.0 { p.pct("reflect") / a } else { 0.0 };
                    if a <= 0.0 && p.f("reflect") > 0.0 {
                        // a mirror without a highlight
                        m.spec = [s[0] * 1e-4, s[1] * 1e-4, s[2] * 1e-4, p.f("exponent").max(1.0)];
                        m.b[0] = p.pct("reflect") * 1e4
                    }
                    m.t1[3] = tex(self, made, "shine");
                    m.emit[3] = if n.kind == "mat.blinn" { kind::BLINN } else { kind::PHONG }
                }
            }
            "mat.plain" => {
                let s = self.shown_color(c);
                m.t0[0] = tex(self, made, "color");
                let white = m.t0[0] >= 0 && set.is_default("color") && !set.animated("color");
                m.color = [s[0], s[1], s[2], c[3] * o];
                if m.t0[0] >= 0 {
                    // (light of the picture as it is, tinted)
                    let r = if white { [1.0; 3] } else { rc };
                    m.color[..3].copy_from_slice(&r)
                }
                m.a[0] = p.f("gain");
                m.emit[3] = kind::PLAIN
            }
            "mat.catcher" => {
                let s = self.shown_color(p.v("color"));
                m.color = [s[0], s[1], s[2], 1.0];
                m.b = [p.pct("reflect"), 1.0, -1.0, p.pct("density")];
                m.a[0] = p.pct("rough");
                m.emit[3] = kind::CATCHER
            }
            "mat.project" => {
                let mut got = Got::default();
                self.gather(scope, n.input(1), t, t, &M34::ID, &mut got, made, deep + 1);
                let cam = got.cam.unwrap_or_default();
                let elsewhere = self.material(scope, n.input(2), t, made, deep + 1);
                m.t0[0] = self.surface_picture(scope, n, 0, t, made, true).unwrap_or(-1);
                m.emit[3] = kind::PROJECT;
                m.color = [1.0, 1.0, 1.0, o];
                let k = 0.5 / cam.half();
                let inv = cam.place.inverse().unwrap_or(M34::ID).0;
                // rows that give places in frames of height 1 (times the distance)
                m.pj = [inv[0].map(|v| (v * k) as f32), inv[1].map(|v| (v * k) as f32), inv[2].map(|v| v as f32)];
                let at = cam.place.col(3);
                let z = cam.place.col(2);
                let flat = cam.flat.is_some();
                m.p0 = match flat {
                    true => [z[0] as f32, z[1] as f32, z[2] as f32, !p.on("backs") as u8 as f32],
                    false => [at[0] as f32, at[1] as f32, at[2] as f32, !p.on("backs") as u8 as f32],
                };
                m.p1 = [flat as u8 as f32, (self.h / self.w) as f32, (cam.shift[0] * self.h / self.w) as f32, cam.shift[1] as f32];
                m.m1[3] = [3.0, 2.0, 1.0, 0.0][p.i("edge").clamp(0, 3) as usize];
                m.b = [p.on("hidden") as u8 as f32, p.on("lit") as u8 as f32, elsewhere.map_or(-1.0, |i| i as f32), 1.0];
                // frames of height 1 that a px is, at distance 1
                m.m2[0] = k as f32;
                m.c[0] = 1.0
            }
            "mat.map" => {
                let i = self.material(scope, n.input(0), t, made, deep + 1)?;
                m = made.mats[i as usize];
                let (o, r, z) = (p.v("offset"), p.v("repeat"), p.v("size"));
                let a = p.rad("rotation") as f64;
                let (s, c) = a.sin_cos();
                // about the middle: repeated, turned, moved
                let row = |x: f64, y: f64, k: f64, off: f64| [(x * k) as f32, (y * k) as f32, ((-0.5 * x - 0.5 * y) * k + 0.5 - off) as f32];
                let (u, v) = (row(c, s, r[0] as f64, o[0] as f64), row(-s, c, r[1] as f64, o[1] as f64));
                m.m0 = [u[0], u[1], u[2], p.i("mapping") as f32];
                m.m1 = [v[0], v[1], v[2], p.i("wrap") as f32];
                m.m2 = [z[0], z[1], p.on("smooth") as u8 as f32, 0.0];
                if p.i("wrap") == 3 {
                    m.c[0] = 1.0
                }
            }
            _ => return None,
        }
        if (m.t0[0] >= 0 && m.t0[0] & !255 == 0) || m.t1[2] >= 0 || m.color[3] < 1.0 {
            m.c[0] = 1.0
        }
        let i = made.mat(m);
        made.by_node.insert((scope, id), i);
        Some(i)
    }
    fn plain(&mut self, made: &mut Made, c: [f32; 4], opacity: f32) -> u32 {
        let r = self.reflectance(c);
        let mut m = Mat::new(kind::PBR, [r[0], r[1], r[2], c[3] * opacity]);
        m.a = [0.5, 0.0, 0.04, 0.0];
        made.mat(m)
    }
    /// Another material, less opaque.
    fn thinner(&self, made: &mut Made, i: u32, opacity: f32) -> u32 {
        if opacity >= 1.0 {
            return i;
        }
        let mut m = made.mats[i as usize];
        m.color[3] *= opacity;
        m.c[0] = 1.0;
        made.mat(m)
    }
    /// What flows into a wire of things. `at`: the moment that numbers are of; `base`: that of the pictures.
    fn gather(&mut self, scope: usize, id: Id, at: Time, base: Time, m: &M34, got: &mut Got, made: &mut Made, deep: usize) {
        let Some(n) = self.scopes[scope].graph.node(id).filter(|_| id != 0 && deep < 64 && got.things.len() <= three::THINGS) else { return };
        let Some(k) = n.info().filter(|k| k.out == PortType::Scene) else { return };
        if !n.enabled {
            for i in 0..n.inputs.len() {
                if k.port(i).is_some_and(|p| p.ty == PortType::Scene) {
                    self.gather(scope, n.input(i), at, base, m, got, made, deep + 1)
                }
            }
            return;
        }
        let set = self.params(n, at).into_owned();
        let p = P::new(k.schema, &set, at);
        let name = n.title().to_string();
        let mut thing = |got: &mut Got, t: Thing| {
            got.things.push(t);
            got.names.push(name.clone())
        };
        match n.kind.as_str() {
            "3d.shape" => {
                let shape = match p.i("shape") {
                    0 => Shape::Box,
                    1 => Shape::Ball,
                    2 => Shape::Cylinder,
                    3 => Shape::Cone,
                    4 => Shape::Torus(p.pct("inner") as f64),
                    5 => Shape::Capsule,
                    6 => Shape::Plane,
                    _ => Shape::Disc,
                };
                let mesh = three::bodies::of(shape, d3(p.v("size")), p.i("segments").clamp(3, 512) as usize);
                let mat = match self.material(scope, n.input(0), base, made, 0) {
                    Some(i) => i,
                    None => self.plain(made, p.v("color"), 1.0),
                };
                let mat = self.thinner(made, mat, p.pct("opacity"));
                thing(got, Thing { mesh, place: m.mul(&place(&p)), mats: vec![mat], casts: p.on("casts"), seen: true, object: n.id as u32, cut: None })
            }
            "3d.image" => {
                let frame = [self.w / self.px, self.h / self.px];
                let crop = p.on("crop");
                let Some(tex) = self.surface_picture(scope, n, 0, base, made, !crop) else { return };
                let part = made.pictures[(tex & 255) as usize].part;
                let size = [(part[2] - part[0]) as f64 * frame[0], (part[3] - part[1]) as f64 * frame[1]];
                let w = if p.f("width") > 0.0 { p.f("width") as f64 } else { size[0] };
                let h = w * size[1] / size[0].max(1e-9);
                let mat = match self.material(scope, n.input(1), base, made, 0) {
                    Some(i) => i,
                    None => {
                        let mut q = Mat::new(if p.on("lit") { kind::PBR } else { kind::PLAIN }, [1.0; 4]);
                        q.a = [1.0, 0.0, 0.0, 0.0];
                        q.t0[0] = tex;
                        // (a plane ends where its picture ends)
                        q.m1[3] = 2.0;
                        q.c[0] = 1.0;
                        made.mat(q)
                    }
                };
                let mat = self.thinner(made, mat, p.pct("opacity"));
                let mesh = three::bodies::of(Shape::Plane, [1.0, 1.0, 0.0], 4);
                thing(got, Thing { mesh, place: m.mul(&place(&p)).mul(&M34::scaled([w, h, w.max(h)])), mats: vec![mat], casts: p.on("casts"), seen: true, object: n.id as u32, cut: None })
            }
            "3d.text" => {
                let given: [Option<u32>; 4] = std::array::from_fn(|i| self.material(scope, n.input(i), base, made, 0));
                let clip = Clip { runs: n.runs.clone(), ..Default::default() };
                let full = titles::with_runs(&set, &clip).into_owned();
                let m = *m;
                self.letters(&full, at, base, &m, given, got, made, n.id as u32, &name);
            }
            "3d.model" => {
                let given = self.material(scope, n.input(0), base, made, 0);
                let m = m.mul(&place(&p));
                self.model(&set, &p, n, at, &m, given, got, made)
            }
            "3d.points" => {
                let text = set.text("points");
                if text.is_empty() {
                    return;
                }
                let r = p.f("dots") as f64 * 0.5;
                let key = hash64(text.as_bytes(), r.to_bits());
                let mesh = three::bodies::kept(key, || {
                    let mut s = pn_three::Soup::default();
                    pn_model::comp_space::points_of(text).iter().for_each(|q| s.ball(q.map(f64::from), r, u32::MAX));
                    pn_three::Mesh::new(s)
                });
                let mat = match self.material(scope, n.input(0), base, made, 0) {
                    Some(i) => i,
                    None => {
                        // (marks: as bright as they are, whatever the light)
                        let c = self.shown_color(p.v("color"));
                        made.mat(Mat::new(kind::PLAIN, [c[0], c[1], c[2], p.v("color")[3]]))
                    }
                };
                thing(got, Thing { mesh, place: m.mul(&place(&p)), mats: vec![mat], casts: p.on("casts"), seen: true, object: n.id as u32, cut: None })
            }
            "deep.to_points" => {
                // the samples of the deep picture as marks, where a camera of that field of view saw them
                let Some(d) = self.deep_at(scope, n.input(0), base) else { return };
                let (unit, r) = (p.f("unit") as f64, p.f("dots") as f64 * 0.5);
                let at = crate::comp::deep::points(&d, crate::comp::deep::fit(&d, self.w, self.h).k / self.px, p.f("fov") as f64, unit, p.on("every"), p.i("most").max(1) as usize);
                let key = hash64(bytemuck::cast_slice(&at.iter().flatten().copied().collect::<Vec<f64>>()), r.to_bits());
                let mesh = three::bodies::kept(key, || {
                    let mut s = pn_three::Soup::default();
                    at.iter().for_each(|q| s.ball(*q, r, u32::MAX));
                    pn_three::Mesh::new(s)
                });
                let c = self.shown_color(p.v("color"));
                let mat = made.mat(Mat::new(kind::PLAIN, [c[0], c[1], c[2], p.v("color")[3]]));
                thing(got, Thing { mesh, place: *m, mats: vec![mat], casts: false, seen: true, object: n.id as u32, cut: None })
            }
            "3d.camera" if got.cam.is_none() => got.cam = Some(camera(&p, m)),
            "3d.camera" => {}
            "3d.light" => {
                let (a, b) = (m.point(d3(p.v("position"))), m.point(d3(p.v("target"))));
                let d = unit(sub(b, a)).map(|v| v as f32);
                let c = self.own_light(p.v("color")).map(|v| v * p.f("intensity"));
                let outer = (p.f("cone") as f64 * 0.5).to_radians();
                let inner = outer * (1.0 - p.pct("soft") as f64);
                let ty = p.i("type");
                // the sun is as large as it is at the distance from its place to where it shines
                let far = pn_three::math::len(sub(b, a)).max(1e-6);
                let radius = p.f("size") as f64 * 0.5 / if ty == 0 { far } else { 1.0 };
                got.lights.push(Light {
                    pos: [a[0] as f32, a[1] as f32, a[2] as f32, ty as f32],
                    dir: [d[0], d[1], d[2], outer.cos() as f32],
                    color: [c[0], c[1], c[2], inner.cos() as f32],
                    more: [radius as f32, p.f("falloff"), p.f("reach"), if p.on("shadows") { p.pct("density") } else { 0.0 }],
                })
            }
            "3d.sky" if got.sky.is_none() => {
                let pic = self.surface_picture(scope, n, 0, base, made, false).unwrap_or(-1);
                let k = p.f("intensity");
                // (a picture has its light; a colour is light of a white surface)
                let c = if pic >= 0 { self.reflectance(p.v("color")) } else { self.own_light(p.v("color")) }.map(|v| v * k);
                let turn = m.mul(&M34::turned(d3(p.v("turn"))));
                let back = rigid(&turn).inverse().unwrap_or(M34::ID);
                got.sky = Some((Sky { color: c, picture: pic, seen: p.on("seen"), lights: p.on("light") }, back))
            }
            "3d.merge" => {
                if p.on("show") {
                    let m = m.mul(&place(&p));
                    for i in n.inputs.clone() {
                        self.gather(scope, i, at, base, &m, got, made, deep + 1)
                    }
                }
            }
            "3d.material" => {
                let from = got.things.len();
                self.gather(scope, n.input(0), at, base, m, got, made, deep + 1);
                let only: Vec<String> = set.text("only").split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect();
                let mat = self.material(scope, n.input(1), base, made, 0);
                for i in from..got.things.len() {
                    let name = got.names[i].to_lowercase();
                    if !only.is_empty() && !only.iter().any(|o| name.contains(o)) {
                        continue;
                    }
                    let t = &mut got.things[i];
                    if let Some(x) = mat {
                        t.mats.iter_mut().for_each(|v| *v = x)
                    }
                    t.casts &= p.on("casts");
                    t.seen &= p.on("seen")
                }
            }
            _ => {}
        }
    }
    /// The letters of a title as things; px of a 1080-line frame that a point of it is.
    fn letters(&mut self, p: &ParamSet, at: Time, base: Time, m: &M34, given: [Option<u32>; 4], got: &mut Got, made: &mut Made, object: u32, name: &str) -> f64 {
        let s = schemas::title();
        // (its animation runs over what shows it)
        let half = self.plan.seq.rate.frame_dur().secs() * 0.5;
        let (from, long) = self.of.clip.life_run();
        let speed = if self.user.speed.abs() < 1e-9 { 1.0 } else { self.user.speed };
        let when = body::When { t: at, tau: (self.of.seq_t - from).secs() + half + (at - base).secs() / speed, dur: long.secs() };
        let b = body::bodies(p, when, self.w as u32, self.h as u32);
        if b.missing > 0 {
            self.warn(format!("{} letters are pictures and have no body", b.missing))
        }
        if b.blurred {
            self.warn("letters of bodies are not blurred as they come and go (blur, defocus): they are sharp".to_string())
        }
        // what flat letters have and bodies have not
        let on = |i: usize| p.get(s, i, base)[0] > 0.0;
        let not: Vec<&str> = [(tt::STROKE_WIDTH, "outline"), (tt::BOX, "background box"), (tt::LINE, "accent line"), (tt::FILL, "gradient fill"), (tt::GLOW, "glow"), (tt::INNER, "inner shadow")]
            .into_iter()
            .filter(|(i, _)| on(*i))
            .map(|x| x.1)
            .collect();
        if !not.is_empty() {
            self.warn(format!("letters of bodies have no {}: what the title sets of it is not drawn", not.join(", ")))
        }
        let get = |i: usize| p.get(s, i, base);
        let (rough, metal) = (get(tt::D3_ROUGH), get(tt::D3_METAL));
        // turned as a whole about the middle of the text
        let mid = [(b.area[0] + b.area[2]) * 0.5, (b.area[1] + b.area[3]) * 0.5, p.get(s, tt::D3_DEPTH, at)[0] as f64 * 0.5];
        let v = p.get(s, tt::D3_TURN, at);
        let whole = M34::moved([mid[0], mid[1], mid[2] + p.get(s, tt::D3_AWAY, at)[0] as f64]).mul(&M34::faced(d3(v))).mul(&M34::moved(mid.map(|v| -v)));
        let m = m.mul(&whole);
        let face = |b: &Self, made: &mut Made, c: [f32; 4], alpha: f32, i: usize| {
            let r = b.reflectance(c);
            let mut q = Mat::new(kind::PBR, [r[0], r[1], r[2], c[3] * alpha]);
            q.a = [rough[i] / 100.0, metal[i] / 100.0, 0.04, 0.0];
            // (a letter that is seen through is so once: from its front)
            q.m2[3] = 1.0;
            made.mat(q)
        };
        for l in b.list {
            let mats: Vec<u32> = [solid::FRONT, solid::SIDE, solid::BEVEL, solid::BACK]
                .into_iter()
                .map(|k| {
                    let own = match k {
                        solid::FRONT => (l.color, 0),
                        solid::SIDE => (get(tt::D3_SIDE), 1),
                        solid::BEVEL => (get(tt::D3_BEVEL_COLOR), 2),
                        _ => (get(tt::D3_BACK), 3),
                    };
                    match given[k as usize] {
                        Some(i) if l.alpha < 1.0 => {
                            let k = self.thinner(made, i, l.alpha);
                            let mut q = made.mats[k as usize];
                            q.m2[3] = 1.0;
                            made.mat(q)
                        }
                        Some(i) => i,
                        // (the front's coverage is that of all of it)
                        None => face(self, made, [own.0[0], own.0[1], own.0[2], own.0[3] * if k == solid::FRONT { 1.0 } else { l.color[3] }], l.alpha, own.1),
                    }
                })
                .collect();
            // (what is cut off lies in the plane of the title, before it is turned)
            let cut = l.cut.and_then(|c| Some(Box::new(three::Cut { to: m.inverse()?, wipe: c.wipe, clip: c.clip })));
            got.things.push(Thing { mesh: l.mesh, place: m.mul(&l.place), mats, casts: true, seen: true, object, cut });
            got.names.push(name.to_string())
        }
        b.point
    }
    /// A title by itself: its letters, the light, the wall and the camera that it says.
    pub(super) fn titled(&mut self, p: &ParamSet, t: Time) -> Vid {
        let s = schemas::title();
        let get = |i: usize, t: Time| p.get(s, i, t);
        let mut made = Made::default();
        let shutter = get(tt::D3_BLUR, t)[0] as f64;
        let moves = shutter > 0.0 && body::moves(p);
        let n = if moves { 16 } else { 1 };
        let mut all = vec![];
        let mut point = 1.0;
        for i in 0..n {
            let at = if moves { t + self.step.mul_f64(shutter * ((i as f64 + 0.5) / n as f64 - 0.5)) } else { t };
            let mut got = Got::default();
            point = self.letters(p, at, t, &M34::ID, [None; 4], &mut got, &mut made, 1, "");
            let f = |i: usize| get(i, at)[0] as f64;
            let home = pn_three::math::home(f(tt::D3_FOV));
            let away = f(tt::D3_AWAY);
            got.cam = Some(Camera { place: M34::moved([0.0, 0.0, -home]), fov: f(tt::D3_FOV), focus: (home + away).max(1.0), lens: f(tt::D3_LENS), ..Camera::default() });
            let v = get(tt::D3_LIGHT, at);
            let ((sa, ca), (se, ce)) = ((v[0] as f64).to_radians().sin_cos(), (v[1] as f64).to_radians().sin_cos());
            // from there to here
            let d = [-sa * ce, se, ca * ce].map(|v| v as f32);
            let c = self.own_light(get(tt::D3_LIGHT_COLOR, at)).map(|v| v * f(tt::D3_LIGHT_GAIN) as f32);
            let size = (f(tt::D3_LIGHT_SIZE) * 0.5).to_radians().tan() as f32;
            got.lights.push(Light { pos: [0.0; 4], dir: [d[0], d[1], d[2], 0.0], color: [c[0], c[1], c[2], 0.0], more: [size, 0.0, 1.0, (f(tt::D3_SHADOW) > 0.5) as u8 as f32] });
            if f(tt::D3_WALL) > 0.5 && f(tt::D3_WALL_DARK) > 0.0 && f(tt::D3_SHADOW) > 0.5 {
                let mut q = Mat::new(kind::CATCHER, [0.0, 0.0, 0.0, 1.0]);
                q.b = [0.0, 1.0, -1.0, f(tt::D3_WALL_DARK) as f32 / 100.0];
                q.c[0] = 1.0;
                let mat = made.mat(q);
                let z = away + f(tt::D3_DEPTH) + f(tt::D3_WALL_AWAY);
                // as large as is seen of it
                let k = ((home + z) / home).max(1.0) * 1.5;
                let mesh = three::bodies::of(Shape::Plane, [1.0, 1.0, 0.0], 4);
                let side = [self.w / self.px * k, 1080.0 * k];
                got.things.push(Thing { mesh, place: M34::moved([0.0, 0.0, z]).mul(&M34::scaled([side[0], side[1], 1.0])), mats: vec![mat], casts: false, seen: true, object: 2, cut: None });
                got.names.push(String::new())
            }
            let mirror = f(tt::D3_MIRROR) as f32 / 100.0;
            if mirror > 0.0 {
                let w = self.white() * mirror;
                got.sky = Some((Sky { color: [w; 3], picture: three::STUDIO, seen: false, lights: false }, M34::ID))
            }
            all.push(got)
        }
        let samples = get(tt::D3_SAMPLES, t)[0].max(1.0) as u32;
        let amb = get(tt::D3_AMBIENT, t)[0] / 100.0 * self.white();
        let shadows = get(tt::D3_SHADOW, t)[0] > 0.5;
        let shot = Shot { samples, ambient: [amb; 3], shadows, helps: false, bounces: 1, ..Shot::default() };
        let (color, strength) = (get(tt::SHADOW_COLOR, t), get(tt::SHADOW_STRENGTH, t)[0] / 100.0);
        if get(tt::SHADOW, t)[0] <= 0.5 || color[3] <= 0.0 || strength <= 0.0 {
            return self.shot(all, made, shot);
        }
        // a shadow as flat letters have it, of what is seen of these: between them and the wall
        let walls = all.iter().any(|g| g.things.iter().any(|t| t.object == 2));
        let mut wall = None;
        if walls {
            let mut behind = all.clone();
            behind.iter_mut().for_each(|g| g.things.iter_mut().for_each(|t| t.seen = t.object == 2));
            wall = Some(self.shot(behind, made.clone(), shot.clone()));
            all.iter_mut().for_each(|g| g.things.retain(|t| t.object != 2))
        }
        let v = self.shot(all, made, shot);
        let offset = get(tt::SHADOW_OFFSET, t).map(|v| v as f64 * point);
        let far = offset[0].hypot(offset[1]);
        let set = [
            ("color", vec![color[0] as f64, color[1] as f64, color[2] as f64, color[3] as f64]),
            ("opacity", vec![100.0 * (strength as f64).min(1.0)]),
            ("angle", vec![if far > 0.0 { offset[0].atan2(-offset[1]).to_degrees() } else { 0.0 }]),
            ("distance", vec![far]),
            ("blur", vec![get(tt::SHADOW_BLUR, t)[0] as f64 * point]),
            ("spread", vec![(1.0 - 1.0 / strength.max(1.0) as f64) * 100.0]),
            ("only", vec![1.0]),
        ];
        let mut f = Effect::new(1, "drop_shadow");
        if let Some(s) = schemas::video_fx("drop_shadow") {
            for (id, v) in set {
                let v: [f32; 4] = std::array::from_fn(|i| v.get(i).copied().unwrap_or(0.0) as f32);
                if let Err(e) = f.params.set(s, id, v, None) {
                    self.warn(format!("{id}: {e:#}"))
                }
            }
        }
        let reach = crate::fx::domain(&f, t).map_or(0.0, |r| r as f64 * self.px);
        let rod = self.ir.rod(v).grown(reach, reach);
        let cast = self.ir.push(Op::Fx(Arc::new(f), t), &[v], &[], false, rod);
        let below = match wall {
            Some(w) => self.over(w, cast, None),
            None => cast,
        };
        self.over(below, v, None)
    }
    /// What a file has.
    fn model(&mut self, set: &ParamSet, p: &P, n: &CompNode, at: Time, m: &M34, given: Option<u32>, got: &mut Got, made: &mut Made) {
        let path = set.text("path");
        if path.is_empty() {
            return;
        }
        let l = match three::assets::load_chosen(std::path::Path::new(path), set.text("variants")) {
            Ok(l) => l,
            Err(e) => return self.warn(format!("{}: {e:#}", n.title())),
        };
        if !made.files.contains(&path.to_string()) {
            made.files.push(path.to_string())
        }
        let a = &l.asset;
        for note in &a.notes {
            self.warn(format!("{}: {note}", n.title()))
        }
        let mut t = p.f("start") as f64 + at.secs() * p.f("speed") as f64;
        // (from its first moment on)
        let long = a.length - a.begin;
        if long > 0.0 {
            t = if p.i("ends") == 1 { t.rem_euclid(long) } else { t.clamp(0.0, long) }
        }
        t += a.begin;
        // as large as it is said, about its middle as it begins
        let (scale, mid) = match (p.f("fit") as f64, a.bounds(0.0)) {
            (fit, Some([lo, hi])) if fit > 0.0 => {
                let long = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max).max(1e-12);
                (fit / long, [0, 1, 2].map(|k| (lo[k] + hi[k]) * 0.5))
            }
            _ => (p.f("unit") as f64, [0.0; 3]),
        };
        let base = m.mul(&M34::scaled([scale; 3])).mul(&M34::moved(mid.map(|v| -v))).mul(&a.turn);
        let (places, shown) = (a.places(t), a.shown());
        let only: Vec<String> = set.text("only").split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect();
        let space = self.of.space.space;
        let to = Gamut::Rec709.to(space.gamut);
        let light = move |c: [f32; 3]| if space.gamut == Gamut::Rec709 { c } else { to.apply(c.map(f64::from)).map(|v| v as f32) };
        let gain = self.white();
        let opacity = p.pct("opacity");
        let key = format!("{:?}", space.gamut);
        let mut surfaces: HashMap<usize, u32> = HashMap::new();
        let mut notes: Vec<String> = vec![];
        let dots = p.f("dots") as f64 / scale.abs().max(1e-12);
        let size = base.det().abs().cbrt();
        for (i, part) in a.parts.iter().enumerate() {
            let named = || only.is_empty() || only.iter().any(|o| part.name.to_lowercase().contains(o));
            if !shown[i] {
                continue;
            }
            if named() {
                for (k, b) in part.bodies.iter().enumerate() {
                    let mesh = l.mesh(i, k, t, &places, dots);
                    if mesh.is_empty() {
                        continue;
                    }
                    let mats: Vec<u32> = (0..mesh.mats.max(1) as usize)
                        .map(|j| {
                            let own = given.unwrap_or_else(|| {
                                let x = b.mats.get(j).or(b.mats.last()).copied().flatten().unwrap_or(0);
                                *surfaces.entry(x).or_insert_with(|| {
                                    let list = &mut made.pictures;
                                    let mut said = vec![];
                                    let mut q = l.surface(x, &light, gain, &mut |q| put(list, q), &key, &mut said);
                                    notes.extend(said);
                                    q.a[3] *= size as f32;
                                    made.mat(q)
                                })
                            });
                            self.thinner(made, own, opacity)
                        })
                        .collect();
                    // (what bones move lies where they are)
                    let alone = b.skin.and_then(|k| a.skins.get(k)).is_some_and(|k| k.bind.is_none());
                    let place = if alone { base } else { base.mul(&places[i]) };
                    got.things.push(Thing { mesh, place, mats, casts: p.on("casts"), seen: true, object: (n.id as u32).wrapping_mul(4099).wrapping_add(i as u32), cut: None });
                    got.names.push(format!("{}/{}", n.title(), part.name))
                }
            }
            if let Some(c) = part.camera.as_ref().filter(|_| p.on("camera") && got.cam.is_none() && named()) {
                let d = Camera::default();
                got.cam = Some(Camera {
                    place: rigid(&base.mul(&places[i])).mul(&pn_three::read::Y_UP),
                    fov: c.fov_at(t),
                    flat: c.flat.map(|h| h * size),
                    shift: c.shift,
                    focus: if c.focus > 0.0 { c.focus * size } else { d.focus },
                    lens: c.lens * size,
                    ..d
                })
            }
        }
        notes.sort();
        notes.dedup();
        for s in notes {
            self.warn(format!("{}: {s}", n.title()))
        }
        if p.on("lights") {
            self.lamps(&l, &base, &places, &shown, t, size, gain, &light, got, made)
        }
    }
    /// Lights of a file as it has them: what each gives at a unit of distance, falling off with the square of the distance where the file says so, of its
    /// size, shadows, colour temperature; surroundings with their picture. Few files say what their units are worth: the light that gives most where the
    /// things are (the middle of what is seen) is a light of 1 there, the others as much more or less as the file says.
    #[allow(clippy::too_many_arguments)]
    fn lamps(&mut self, l: &three::assets::Loaded, base: &M34, places: &[M34], shown: &[bool], t: f64, size: f64, gain: f32, light: &dyn Fn([f32; 3]) -> [f32; 3], got: &mut Got, made: &mut Made) {
        use pn_three::read::LampKind;
        let a = &l.asset;
        // (where the things are: of files with lights that fall off alone, as the box of all that is seen costs as much as its places)
        let local = a.parts.iter().enumerate().any(|(i, p)| shown[i] && p.light.is_some() && p.reach.as_ref().is_some_and(|r| r.unit > 0.0));
        let mid = if local { a.bounds(t).map(|[lo, hi]| a.turn.inverse().unwrap_or(M34::ID).point([0, 1, 2].map(|k| (lo[k] + hi[k]) * 0.5))) } else { None };
        let kelvin = |k: f64| -> [f64; 3] {
            if k <= 0.0 {
                return [1.0; 3];
            }
            let rgb = |k: f64| {
                let (x, y) = pn_color::matrix::cct_xy(k);
                Gamut::Rec709.to_xyz().inverse().apply([x / y, 1.0, (1.0 - x - y) / y])
            };
            let (c, w) = (rgb(k), rgb(6500.0));
            [0, 1, 2].map(|i| (c[i] / w[i].max(1e-9)).max(0.0))
        };
        // what each gives where the things are
        let lit: Vec<(usize, f64)> = a
            .parts
            .iter()
            .enumerate()
            .filter(|x| shown[x.0])
            .filter_map(|(i, x)| {
                let lamp = x.light.as_ref()?;
                let k = kelvin(x.reach.as_ref().map_or(0.0, |r| r.kelvin));
                let top = (0..3).map(|j| lamp.color[j] * k[j]).fold(0.0, f64::max);
                let unit = x.reach.as_ref().map_or(0.0, |r| r.unit);
                let far = match (unit > 0.0, mid) {
                    (true, Some(m)) => pn_three::math::len(sub(places[i].col(3), m)).max(unit * 1e-3),
                    _ => unit,
                };
                Some((i, if unit > 0.0 { top * (unit / far).powi(2) } else { top }))
            })
            .collect();
        let top = lit.iter().map(|x| x.1).fold(0.0, f64::max);
        if top <= 0.0 {
            return;
        }
        for (i, _) in lit {
            let x = &a.parts[i];
            let Some(lamp) = x.light.as_ref() else { continue };
            let reach = x.reach.as_deref().cloned().unwrap_or_default();
            let k = kelvin(reach.kelvin);
            let m = base.mul(&places[i]);
            let (at, d) = (m.col(3), unit(m.col(2)).map(|v| -v as f32));
            let c = light(std::array::from_fn(|j| (lamp.color[j] * k[j] / top) as f32)).map(|v| v * gain);
            if let (LampKind::Around, Some(pic)) = (lamp.kind, reach.picture) {
                let linear = matches!(&a.pictures[pic], pn_three::read::Source::File(f) if f.extension().is_some_and(|e| matches!(e.to_ascii_lowercase().to_str(), Some("exr" | "hdr"))));
                if let Some(img) = l.picture(pic, !linear).filter(|_| got.sky.is_none()) {
                    let img = if light([1.0, 0.0, 0.0]) == [1.0, 0.0, 0.0] { img.clone() } else { three::assets::in_light(img, light) };
                    let key = hash64(format!("sky {pic} {linear} {:?}", light([0.2, 0.3, 0.4]).map(f32::to_bits)).as_bytes(), l.stamp);
                    let n = put(&mut made.pictures, Picture { from: From_::File(img, key), part: [0.0, 0.0, 1.0, 1.0], premultiplied: false });
                    // (its middle along +z of its part, its top along +y: as the picture of surroundings has them, half a turn about the vertical)
                    let back = M34::scaled([-1.0, -1.0, 1.0]).mul(&rigid(&m).inverse().unwrap_or(M34::ID));
                    got.sky = Some((Sky { color: c, picture: n, seen: true, lights: true }, back));
                    continue;
                }
            }
            let ty = match lamp.kind {
                LampKind::Sun => 0.0,
                LampKind::Point => 1.0,
                LampKind::Spot => 2.0,
                LampKind::Around => 3.0,
            };
            let outer = (lamp.cone * 0.5).min(180.0).to_radians();
            // (of the sun its size is the angle across it, as a way: the radius of what it is at the distance of one)
            let radius = if lamp.kind == LampKind::Sun { (lamp.size.clamp(0.0, 179.0) * 0.5).to_radians().tan() } else { lamp.size * 0.5 * size };
            got.lights.push(Light {
                pos: [at[0] as f32, at[1] as f32, at[2] as f32, ty],
                dir: [d[0], d[1], d[2], outer.cos() as f32],
                color: [c[0], c[1], c[2], (outer * (1.0 - lamp.soft)).cos() as f32],
                more: [radius as f32, if reach.unit > 0.0 { 2.0 } else { 0.0 }, (reach.unit.max(1e-9) * size) as f32, reach.shadows as u8 as f32],
            })
        }
    }
    /// `3d.render`, or a thing or a material that is looked at alone (`n`: the node whose wire it is).
    pub(super) fn space(&mut self, k: &Key, n: &'a CompNode, p: &P, t: Time, mask: Option<Vid>) -> Vid {
        let below = self.image(k, n, 2);
        let v = self.scene(k.0, [n.input(0), n.input(1)], Some(p), t);
        self.over(below, v, mask)
    }
    /// What a node is seen from: a camera, what brings one, what is drawn with one.
    pub(super) fn camera_of(&mut self, scope: usize, id: Id, t: Time) -> Option<Camera> {
        let n = self.scopes[scope].graph.node(id)?;
        let ids = if n.kind == "3d.render" { vec![n.input(1), n.input(0)] } else { vec![id] };
        let mut made = Made::default();
        for id in ids.into_iter().filter(|i| *i != 0) {
            let mut got = Got::default();
            self.gather(scope, id, t, t, &M34::ID, &mut got, &mut made, 0);
            if got.cam.is_some() {
                return got.cam;
            }
        }
        None
    }
    /// What a node of things, or what draws them, is at a moment: things with their surfaces, lights, the camera (of what draws: its own, or the one from home).
    pub(super) fn scene_of(&mut self, scope: usize, id: Id, t: Time) -> Option<three::Seen> {
        let n = self.scopes[scope].graph.node(id)?;
        let drawn = n.kind == "3d.render";
        let (things, eye) = if drawn { (n.input(0), n.input(1)) } else { (id, 0) };
        let mut made = Made::default();
        let mut got = Got::default();
        if things != 0 {
            self.gather(scope, things, t, t, &M34::ID, &mut got, &mut made, 0);
        }
        if eye != 0 {
            let mut seen = Got::default();
            self.gather(scope, eye, t, t, &M34::ID, &mut seen, &mut made, 0);
            got.cam = seen.cam.or(got.cam)
        }
        if drawn && got.cam.is_none() {
            got.cam = Some(Camera::default())
        }
        // material by material, named by the node that makes it
        let gain = self.white().max(1e-6);
        let mut notes = vec![];
        let names: HashMap<u32, String> = made.by_node.iter().filter_map(|((s, node), m)| Some((*m, self.scopes.get(*s)?.graph.node(*node)?.title().to_string()))).collect();
        // pictures of files that lie on them, each once
        let gamut = self.of.space.space.gamut;
        let back = gamut.to(Gamut::Rec709);
        let column = |k: usize| back.apply(std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 }));
        let cols = [column(0), column(1), column(2)];
        let to: [[f32; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|k| if gamut == Gamut::Rec709 { (i == k) as u8 as f32 } else { cols[k][i] as f32 }));
        let mut pictures: Vec<three::SeenPicture> = vec![];
        let surfaces = made
            .mats
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let k = m.kind();
                let f = m.a[2].clamp(0.0, 0.99) as f64;
                let mut s = pn_three::read::Surface {
                    name: names.get(&(i as u32)).cloned().unwrap_or_else(|| format!("Surface{}", i + 1)),
                    color: [m.color[0] as f64, m.color[1] as f64, m.color[2] as f64, m.color[3] as f64],
                    rough: m.a[0].clamp(0.0, 1.0) as f64,
                    metal: m.a[1].clamp(0.0, 1.0) as f64,
                    ior: (1.0 + f.sqrt()) / (1.0 - f.sqrt()),
                    glow: [0, 1, 2].map(|j| (m.emit[j] / gain) as f64),
                    cut: (m.c[3] > 0.0).then_some(m.c[3] as f64),
                    ..Default::default()
                };
                if k == kind::PLAIN {
                    s.unlit = true;
                    s.color[..3].iter_mut().for_each(|v| *v *= (m.a[0] / gain) as f64)
                } else if k == kind::BLINN || k == kind::PHONG {
                    // (a highlight of that sharpness as a roughness: Blinn's exponent of GGX's width, 2 / a² - 2)
                    s.rough = (2.0 / (m.spec[3].max(1.0) as f64 + 2.0)).sqrt().sqrt();
                    s.ior = 1.5;
                    notes.push("Blinn and Phong materials are written as physical ones of their highlight".to_string())
                } else if k != kind::PBR {
                    notes.push("shadow catchers and projections are written as grey surfaces".to_string());
                    s.color = [0.5, 0.5, 0.5, 1.0]
                }
                use pn_three::read::{COLOR, COVER, GLOW, HEIGHT, METAL, NORMAL, ROUGH, Tex};
                for (t, slot) in m.t0.into_iter().zip([COLOR, ROUGH, METAL, HEIGHT]).chain(m.t1.into_iter().zip([NORMAL, GLOW, COVER])).filter(|x| x.0 >= 0) {
                    let Some(Picture { from: From_::File(image, name), part: [0.0, 0.0, 1.0, 1.0], .. }) = made.pictures.get((t & 0xff) as usize).filter(|_| t & three::OWN_EDGES != 0) else {
                        notes.push("pictures of the composition on surfaces are not written: their surfaces are as their numbers say".to_string());
                        continue;
                    };
                    let picture = match pictures.iter().position(|p| p.key == *name) {
                        Some(i) => i,
                        None => {
                            pictures.push(three::SeenPicture::new(*name, image.clone(), matches!(slot, COLOR | GLOW), to));
                            pictures.len() - 1
                        }
                    };
                    let row = |r: [f32; 4]| [r[0] as f64, r[1] as f64, r[2] as f64];
                    let map = match () {
                        _ if t & three::MAP_A != 0 => [row(m.pj[0]), row(m.pj[1])],
                        _ if t & three::MAP_B != 0 => [row(m.pj[2]), row(m.p0)],
                        _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                    };
                    s.pictures[slot] = Some(Tex { picture, channel: (t >> 8 & 15) as u8, map, wrap: [(t >> 12 & 3) as u8, (t >> 14 & 3) as u8], second: t & three::SECOND != 0 });
                    if slot == NORMAL {
                        s.normals = m.b[1] as f64
                    }
                }
                s
            })
            .collect();
        let things = got
            .things
            .iter()
            .zip(got.names.iter().chain(std::iter::repeat(&String::new())))
            .map(|(t, name)| three::SeenThing { name: if name.is_empty() { format!("Thing{}", t.object) } else { name.clone() }, object: t.object, mesh: t.mesh.clone(), place: t.place, surfaces: t.mats.iter().map(|m| *m as usize).collect(), seen: t.seen })
            .collect();
        let lights = got
            .lights
            .iter()
            .map(|l| three::SeenLight {
                kind: l.pos[3] as u8,
                at: [0, 1, 2].map(|k| l.pos[k] as f64),
                dir: [0, 1, 2].map(|k| l.dir[k] as f64),
                color: [0, 1, 2].map(|k| (l.color[k] / gain) as f64),
                cone: (l.dir[3].clamp(-1.0, 1.0) as f64).acos().to_degrees() * 2.0,
                soft: {
                    let (outer, inner) = ((l.dir[3].clamp(-1.0, 1.0) as f64).acos(), (l.color[3].clamp(-1.0, 1.0) as f64).acos());
                    if outer > 0.0 { (1.0 - inner / outer).clamp(0.0, 1.0) } else { 0.0 }
                },
                radius: l.more[0] as f64,
                falloff: l.more[1] as u8,
                reach: l.more[2] as f64,
                shadows: l.more[3] as f64,
            })
            .collect();
        if let Some((sky, _)) = got.sky {
            notes.push(if sky.picture >= 0 { "the picture of what is around is not written: its light is light from everywhere" } else { "what is around is written as light from everywhere" }.to_string())
        }
        notes.sort();
        notes.dedup();
        Some(three::Seen { things, lights, camera: got.cam, surfaces, pictures, sky: got.sky.map(|s| [0, 1, 2].map(|k| (s.0.color[k] / gain) as f64)), notes })
    }
    /// What is looked at alone: a thing, a light, a camera, a material.
    pub(super) fn looked_at_alone(&mut self, scope: usize, id: Id, t: Time) -> Option<Vid> {
        let out = self.scopes[scope].graph.node(id)?.out();
        match out {
            PortType::Scene => Some(self.scene(scope, [id, 0], None, t)),
            PortType::Material => {
                let mut made = Made::default();
                let mat = self.material(scope, id, t, &mut made, 0)?;
                let mesh = three::bodies::of(Shape::Ball, [760.0; 3], 96);
                let mut got = Got::default();
                got.things.push(Thing { mesh, place: M34::ID, mats: vec![mat], casts: true, seen: true, object: 1, cut: None });
                Some(self.drawn_scene(vec![got], made, None, t))
            }
            _ => None,
        }
    }
    /// A scene from a wire, with a camera from another one.
    fn scene(&mut self, scope: usize, [things, eye]: [Id; 2], p: Option<&P>, t: Time) -> Vid {
        let mut made = Made::default();
        let shutter = p.map_or(0.0, |p| p.f("shutter") as f64);
        let mut times = vec![t];
        if shutter > 0.0 {
            let n = p.map_or(2, |p| p.i("moments")).clamp(2, 64);
            times = (0..n).map(|i| t + self.step.mul_f64(shutter * ((i as f64 + 0.5) / n as f64 - 0.5))).collect()
        }
        let mut all: Vec<Got> = vec![];
        for at in times {
            let mut got = Got::default();
            self.gather(scope, things, at, t, &M34::ID, &mut got, &mut made, 0);
            if eye != 0 {
                let mut seen = Got::default();
                self.gather(scope, eye, at, t, &M34::ID, &mut seen, &mut made, 0);
                got.cam = seen.cam.or(got.cam)
            }
            all.push(got)
        }
        self.drawn_scene(all, made, p, t)
    }
    fn drawn_scene(&mut self, all: Vec<Got>, made: Made, p: Option<&P>, t: Time) -> Vid {
        let _ = t;
        let Some(p) = p else { return self.shot(all, made, Shot::default()) };
        let o = Shot {
            samples: p.i("samples").max(1) as u32,
            bounces: p.i("bounces"),
            shadows: p.on("shadows"),
            depth: p.on("depth"),
            two_sided: p.on("two_sided"),
            helps: p.on("default_light"),
            clamp: p.f("clamp"),
            opacity: p.pct("opacity"),
            pass: p.i("pass"),
            range: [p.f("from"), p.f("to")],
            ambient: self.own_light(p.v("ambient")),
            seed: p.i("seed").max(0) as u32,
        };
        self.shot(all, made, o)
    }
    fn shot(&mut self, all: Vec<Got>, made: Made, o: Shot) -> Vid {
        let full = o.samples;
        let samples = match self.plan.opts.quality {
            crate::Quality::Draft => (full / 4).clamp(full.min(4), 16),
            _ => full,
        };
        let mut ambient = o.ambient;
        let lit = all.iter().any(|g| !g.lights.is_empty() || g.sky.is_some_and(|s| s.0.lights)) || ambient != [0.0; 3];
        let mut moments: Vec<Moment> = vec![];
        let mut sky = None;
        let helps = !lit && o.helps;
        if helps {
            let w = self.white();
            ambient = [0.2 * w; 3]
        }
        for g in all {
            sky = sky.or(g.sky.map(|s| s.0));
            let mut lights = g.lights;
            if helps {
                let (w, d) = (self.white() * 0.9, unit([0.45, 0.6, 0.66]).map(|v| v as f32));
                lights.push(Light { pos: [0.0; 4], dir: [d[0], d[1], d[2], 0.0], color: [w, w, w, 0.0], more: [0.0, 0.0, 1.0, 1.0] })
            }
            moments.push(Moment { cam: g.cam.unwrap_or_default(), lights, things: g.things, sky: g.sky.map_or(M34::ID, |s| s.1) })
        }
        // what stands still is one moment
        if moments.windows(2).all(|w| same(&w[0], &w[1])) {
            moments.truncate(1)
        }
        let look = Look {
            samples,
            bounces: o.bounces,
            shadows: o.shadows,
            depth: o.depth && moments.iter().any(|m| m.cam.lens > 0.0),
            two_sided: o.two_sided,
            clamp: o.clamp * self.white(),
            opacity: o.opacity,
            pass: o.pass,
            range: o.range,
            ambient,
            seed: o.seed,
            frame: [self.w as f32, self.h as f32],
            gamut: gamut_rows(self.of.space.space),
        };
        let mut job = Job { moments, mats: made.mats, pictures: made.pictures, sky, look, files: made.files, area: self.frame, key: 0 };
        job.area = job.bounds();
        if made.full {
            self.warn(format!("more than {} materials: the first one stands for the others", three::MATERIALS))
        }
        for s in three::limited(&mut job) {
            self.warn(s)
        }
        if job.area.is_empty() || job.look.opacity <= 0.0 {
            return self.empty();
        }
        let mut b = vec![];
        job.write(&mut b);
        job.key = hash64(&b, 0x7370_6163);
        let rod = job.area;
        self.ir.push(Op::Space(Arc::new(job)), &made.ins, &[], false, rod)
    }
}
/// How a scene is drawn.
#[derive(Clone)]
struct Shot {
    samples: u32,
    bounces: i32,
    shadows: bool,
    depth: bool,
    two_sided: bool,
    /// A light where there is none.
    helps: bool,
    clamp: f32,
    opacity: f32,
    pass: i32,
    range: [f32; 2],
    ambient: [f32; 3],
    seed: u32,
}
impl Default for Shot {
    fn default() -> Shot {
        Shot { samples: 16, bounces: 2, shadows: true, depth: true, two_sided: true, helps: true, clamp: 4.0, opacity: 1.0, pass: 0, range: [0.0, 4000.0], ambient: [0.0; 3], seed: 1 }
    }
}
const WHITE_SWATCH: [f32; 4] = [1.0; 4];
fn same(a: &Moment, b: &Moment) -> bool {
    a.cam == b.cam
        && a.sky == b.sky
        && a.lights == b.lights
        && a.things.len() == b.things.len()
        && a.things.iter().zip(&b.things).all(|(x, y)| x.mesh.key == y.mesh.key && x.place == y.place && x.mats == y.mats && (x.casts, x.seen, x.object) == (y.casts, y.seen, y.object))
}
