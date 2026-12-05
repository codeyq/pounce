//! Values of a composition at a moment: operations, numbers, inputs. Equal values are one value; every value knows where it can be anything
//! but transparent (domain), and once the output is known, what region of it is wanted.
use crate::comp::raster;
use crate::*;

pub(crate) type Vid = usize;
pub(crate) type Row = [f32; 4];

/// A rectangle in frame pixels: x0, y0, x1, y1.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Area(pub [f64; 4]);
impl Area {
    pub const EMPTY: Area = Area([0.0; 4]);
    pub const ALL: Area = Area([-1e7, -1e7, 1e7, 1e7]);
    pub fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Area {
        Area([x0, y0, x1, y1])
    }
    pub fn is_empty(&self) -> bool {
        self.0[2] <= self.0[0] || self.0[3] <= self.0[1]
    }
    pub fn union(&self, o: &Area) -> Area {
        match (self.is_empty(), o.is_empty()) {
            (true, _) => *o,
            (_, true) => *self,
            _ => Area([self.0[0].min(o.0[0]), self.0[1].min(o.0[1]), self.0[2].max(o.0[2]), self.0[3].max(o.0[3])]),
        }
    }
    pub fn cut(&self, o: &Area) -> Area {
        let a = Area([self.0[0].max(o.0[0]), self.0[1].max(o.0[1]), self.0[2].min(o.0[2]), self.0[3].min(o.0[3])]);
        if a.is_empty() { Area::EMPTY } else { a }
    }
    pub fn grown(&self, x: f64, y: f64) -> Area {
        if self.is_empty() { *self } else { Area([self.0[0] - x, self.0[1] - y, self.0[2] + x, self.0[3] + y]) }
    }
    /// What a homography makes of it; None: it goes through the horizon.
    pub fn mapped(&self, m: &Mat3) -> Option<Area> {
        if self.is_empty() {
            return Some(*self);
        }
        let [x0, y0, x1, y1] = self.0;
        let mut o = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
            let p = m.apply([x, y, 1.0]);
            if p[2] < 1e-4 {
                return None;
            }
            let (x, y) = (p[0] / p[2], p[1] / p[2]);
            o = [o[0].min(x), o[1].min(y), o[2].max(x), o[3].max(y)]
        }
        Some(Area(o.map(|v| v.clamp(-1e7, 1e7))))
    }
    /// Whole pixels around it: x, y, width, height.
    pub fn pixels(&self) -> [i32; 4] {
        if self.is_empty() {
            return [0; 4];
        }
        let (x0, y0) = (self.0[0].floor() as i32, self.0[1].floor() as i32);
        [x0, y0, (self.0[2].ceil() as i32 - x0).max(1), (self.0[3].ceil() as i32 - y0).max(1)]
    }
    pub fn of_pixels(r: [i32; 4]) -> Area {
        Area([r[0] as f64, r[1] as f64, (r[0] + r[2]) as f64, (r[1] + r[3]) as f64])
    }
}
/// A pixel operation: a function of `comp.metal` with constants.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Px {
    pub name: &'static str,
    /// Looks at the position.
    pub pos: bool,
    /// Has numbers.
    pub nums: bool,
    pub lits: [i32; 5],
    pub n: u8,
}
impl Px {
    pub const fn new(name: &'static str) -> Px {
        Px { name, pos: false, nums: true, lits: [0; 5], n: 0 }
    }
    /// Without numbers.
    pub const fn plain(name: &'static str) -> Px {
        Px { name, pos: false, nums: false, lits: [0; 5], n: 0 }
    }
    pub const fn at(name: &'static str) -> Px {
        Px { name, pos: true, nums: true, lits: [0; 5], n: 0 }
    }
    pub fn lit(mut self, v: &[i32]) -> Px {
        self.lits[..v.len()].copy_from_slice(v);
        self.n = v.len() as u8;
        self
    }
}
/// Sampling through homographies, output pixel -> input pixel.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Xf {
    /// More than one: motion blur.
    pub maps: Vec<Mat3>,
    /// transparent, clamp, mirror, wrap
    pub edge: i32,
    /// auto, bilinear, bicubic, nearest
    pub filter: i32,
}
/// A kernel that looks around itself (`nodes.metal`), or the program of a custom node.
#[derive(Clone, Debug)]
pub(crate) struct Kern {
    pub name: &'static str,
    pub lits: Vec<i32>,
    /// How far around itself it looks, px; None: anywhere in its pictures.
    pub reach: Option<f64>,
    /// Its picture is the frame and goes on beyond its edges.
    pub frame: bool,
    pub code: Option<Arc<Result<pn_model::pixel_code::Program, pn_model::pixel_code::Problem>>>,
}
#[derive(Clone)]
pub(crate) enum Op {
    Empty,
    /// The picture of a layer (`Ir::layers`), in the light of the composition.
    Layer(usize),
    /// What the effect works on: now, or at another time (`Ir::echoes`).
    Input(Option<usize>),
    Px(Px),
    Xform(Xf),
    /// Standard deviations, px.
    Blur(f32, f32),
    /// Outward (> 0) or inward by so many px.
    Grow(f32),
    Raster(Arc<raster::Job>),
    /// Particles: squares of the frame; its inputs are pictures that they show or come from.
    Particles(Arc<super::cloud::Cloud>),
    /// Things in space; its inputs are pictures on surfaces.
    Space(Arc<crate::three::Job>),
    /// Holes filled from their surroundings (premultiplied, weight in alpha).
    Fill,
    Key(Box<super::keyer::KeyU>),
    Plate(Box<super::keyer::KeyU>),
    /// How like the pixel at a place every pixel is.
    Wand(super::keyer::Wand),
    Fx(Arc<Effect>, Time),
    Grade(Arc<Grade>, Time),
    Kern(Arc<Kern>),
    /// A mask of what was picked in the Cryptomatte of a file.
    Crypto(Arc<super::crypto::Pick>),
    /// Of optical flow: motion between its pictures, and what is made along it (whole frames).
    Flow(Arc<super::flow::Job>),
    /// The flat picture of a deep one; its inputs are the pictures that colour its samples.
    Deep(Arc<super::deep::Flat>),
}
/// How far a screen key and what fills holes look around themselves (px of a 1080-line frame).
const KEY_REACH: f64 = 64.0;
/// Of `Op::Input`: the picture behind a transition.
pub(crate) const AFTER: usize = usize::MAX - 1;
impl Op {
    /// A function of the same pixel of its inputs.
    pub fn inline(&self) -> bool {
        matches!(self, Op::Px(_) | Op::Empty)
    }
    /// Works on whole frames: only on them, or at least on them (`Ir::reach`).
    pub fn whole(&self) -> bool {
        matches!(self, Op::Layer(_) | Op::Input(_) | Op::Fx(..) | Op::Grade(..) | Op::Key(_) | Op::Plate(_) | Op::Wand(_) | Op::Fill | Op::Flow(_) | Op::Deep(_))
    }
    /// For the identity of pictures: all of it, or what kind of work it is. Without `..`, so that nothing is forgotten.
    pub fn write(&self, moment: bool, h: &mut Vec<u8>) {
        let put = |h: &mut Vec<u8>, x: &[f64]| {
            if moment {
                x.iter().for_each(|v| h.extend(v.to_bits().to_le_bytes()))
            }
        };
        let text = |h: &mut Vec<u8>, t: &str| {
            h.extend((t.len() as u64).to_le_bytes());
            h.extend(t.as_bytes())
        };
        match self {
            Op::Empty => h.push(0),
            Op::Layer(i) => {
                h.push(1);
                h.extend((*i as u64).to_le_bytes())
            }
            Op::Input(e) => {
                h.push(2);
                h.extend(e.map_or(0, |e| e as u64 + 1).to_le_bytes())
            }
            Op::Px(Px { name, pos, nums, lits, n }) => {
                h.extend([3, *pos as u8, *nums as u8, *n]);
                text(h, name);
                lits.iter().for_each(|l| h.extend(l.to_le_bytes()))
            }
            Op::Xform(Xf { maps, edge, filter }) => {
                h.extend([4, *edge as u8, *filter as u8]);
                h.extend((maps.len() as u64).to_le_bytes());
                maps.iter().for_each(|m| put(h, &m.0))
            }
            Op::Blur(x, y) => {
                h.push(5);
                put(h, &[*x as f64, *y as f64])
            }
            Op::Grow(r) => {
                h.push(6);
                put(h, &[*r as f64])
            }
            Op::Particles(c) => {
                let super::cloud::Cloud { list, style, add, image, area, key: _ } = &**c;
                h.extend([16, *style as u8, *add as u8, *image as u8]);
                if moment {
                    h.extend((list.len() as u64).to_le_bytes());
                    h.extend(bytemuck::cast_slice::<_, u8>(list))
                }
                put(h, &area.0)
            }
            Op::Space(j) => {
                h.push(17);
                if moment {
                    j.write(h)
                } else {
                    h.extend([j.moments.len() as u8, j.look.bounces as u8]);
                    h.extend((j.look.samples as u64).to_le_bytes())
                }
            }
            Op::Raster(j) => {
                h.push(7);
                let raster::Job { parts, even_odd, soft, expand, invert, stroke, key: _, area } = &**j;
                h.extend([*even_odd as u8, *invert as u8 | (*stroke as u8) << 1]);
                h.extend((parts.len() as u64).to_le_bytes());
                put(h, &[*soft, *expand]);
                put(h, &area.0);
                if moment {
                    h.extend(j.bytes())
                }
            }
            Op::Fill => h.push(8),
            Op::Wand(super::keyer::Wand { at, tolerance, softness, connected }) => {
                h.extend([13, *connected as u8]);
                put(h, &[at[0] as f64, at[1] as f64, *tolerance as f64, *softness as f64])
            }
            Op::Key(k) | Op::Plate(k) => {
                h.push(if matches!(self, Op::Key(_)) { 9 } else { 10 });
                if moment {
                    h.extend(bytemuck::bytes_of(&**k))
                }
            }
            Op::Fx(f, t) => {
                // (what is measured is of clips)
                let Effect { id: _, kind, enabled, params, comp, masks, mask_params, light: _ } = &**f;
                h.extend([11, *enabled as u8]);
                text(h, kind);
                if moment {
                    text(h, &serde_json::to_string(&(params, comp, masks, mask_params)).unwrap_or_default());
                    h.extend(t.0.to_le_bytes())
                }
            }
            Op::Kern(k) => {
                let Kern { name, lits, reach, frame, code } = &**k;
                h.extend([14, *frame as u8, reach.is_some() as u8]);
                text(h, name);
                lits.iter().for_each(|l| h.extend(l.to_le_bytes()));
                put(h, &[reach.unwrap_or(0.0)]);
                if let Some(Ok(p)) = code.as_deref() {
                    text(h, &p.msl())
                }
            }
            Op::Crypto(p) => {
                h.push(15);
                if moment {
                    text(h, &p.text())
                }
            }
            Op::Flow(j) => {
                h.push(18);
                j.write(h)
            }
            Op::Deep(f) => {
                h.push(19);
                if moment {
                    h.extend(f.key.to_le_bytes())
                }
            }
            Op::Grade(g, t) => {
                h.push(12);
                h.extend((g.nodes.len() as u64).to_le_bytes());
                if moment {
                    text(h, &serde_json::to_string(&**g).unwrap_or_default());
                    h.extend(t.0.to_le_bytes())
                }
            }
        }
    }
    /// A file it names can become another one without it saying so, and a plug-in of OpenFX goes by the clip that it is in: what is made of it is not kept.
    fn names_files(&self) -> bool {
        let file = |t: &str| !t.is_empty() && !t.starts_with("builtin:");
        match self {
            Op::Grade(g, _) => g.nodes.iter().any(|n| file(&n.lut)),
            Op::Fx(f, _) => f.kind == "lut" && file(f.params.text("path")) || f.kind.starts_with(pn_model::plugins::OFX),
            _ => false,
        }
    }
    fn hash(&self, h: &mut Vec<u8>) {
        let put = |h: &mut Vec<u8>, x: &[f64]| x.iter().for_each(|v| h.extend(v.to_bits().to_le_bytes()));
        match self {
            Op::Empty => h.push(0),
            Op::Layer(_) => h.push(1),
            Op::Input(_) => h.push(2),
            Op::Px(p) => {
                h.push(3);
                h.extend(p.name.as_bytes());
                p.lits.iter().for_each(|l| h.extend(l.to_le_bytes()))
            }
            Op::Xform(x) => {
                h.push(4);
                h.extend([x.edge as u8, x.filter as u8]);
                x.maps.iter().for_each(|m| put(h, &m.0))
            }
            Op::Blur(x, y) => {
                h.push(5);
                put(h, &[*x as f64, *y as f64])
            }
            Op::Grow(r) => {
                h.push(6);
                put(h, &[*r as f64])
            }
            Op::Particles(c) => {
                h.extend([16, c.image as u8]);
                h.extend(c.key.to_le_bytes())
            }
            Op::Space(j) => {
                h.push(17);
                h.extend(j.key.to_le_bytes())
            }
            Op::Raster(j) => {
                h.push(7);
                h.extend(j.key.to_le_bytes())
            }
            Op::Fill => h.push(8),
            Op::Wand(w) => {
                h.extend([13, w.connected as u8]);
                put(h, &[w.at[0] as f64, w.at[1] as f64, w.tolerance as f64, w.softness as f64])
            }
            Op::Key(k) => {
                h.push(9);
                h.extend(bytemuck::bytes_of(&**k))
            }
            Op::Plate(k) => {
                h.push(10);
                h.extend(bytemuck::bytes_of(&**k))
            }
            Op::Fx(f, t) => {
                h.push(11);
                h.extend(f.kind.as_bytes());
                if f.kind.starts_with(pn_model::plug::PLUG) {
                    h.extend(pn_model::plug::stamp_of(&f.kind).to_le_bytes())
                }
                if f.kind.starts_with(pn_model::plugins::OFX) {
                    h.extend(pn_media::ofx::stamp_of(&f.kind).to_le_bytes())
                }
                h.extend(serde_json::to_string(&f.params).unwrap_or_default().as_bytes());
                let moves = crate::fx::animates(f) || f.params.any_animated();
                if moves {
                    h.extend(t.0.to_le_bytes())
                }
            }
            Op::Kern(k) => {
                h.extend([14, k.frame as u8]);
                h.extend(k.name.as_bytes());
                k.lits.iter().for_each(|l| h.extend(l.to_le_bytes()));
                put(h, &[k.reach.unwrap_or(-1.0)]);
                if let Some(Ok(p)) = k.code.as_deref() {
                    h.extend(p.msl().as_bytes())
                }
            }
            Op::Crypto(p) => {
                h.push(15);
                h.extend(p.text().as_bytes())
            }
            Op::Flow(j) => {
                h.push(18);
                j.write(h)
            }
            Op::Deep(f) => {
                h.push(19);
                h.extend(f.key.to_le_bytes())
            }
            Op::Grade(g, t) => {
                h.push(12);
                h.extend(serde_json::to_string(&**g).unwrap_or_default().as_bytes());
                if g.nodes.iter().any(|n| n.params.any_animated() || n.windows.iter().any(|w| w.params.any_animated())) {
                    h.extend(t.0.to_le_bytes())
                }
            }
        }
    }
}
#[derive(Clone)]
pub(crate) struct Val {
    pub op: Op,
    pub ins: Vec<Vid>,
    pub u: Vec<Row>,
    pub mono: bool,
    /// Where it can be anything but zero.
    pub rod: Area,
    /// Says what it is, over frames and projects. None: cannot be said.
    pub hash: Option<u64>,
}
/// A layer a graph shows.
#[derive(Clone)]
pub(crate) struct Source {
    pub layer: Arc<Layer>,
    /// Through its output stage (pictures for a display), else in the scene light of its node space.
    pub shown: bool,
    /// The numbers that are stored, whatever they mean.
    pub data: bool,
    /// What is done to it: scale about the frame, as a homography of frame pixels; kept in the clip of the layer.
    pub placed: Option<Mat3>,
    pub hash: Option<u64>,
}
#[derive(Clone, Default)]
pub(crate) struct Ir {
    pub vals: Vec<Val>,
    pub layers: Vec<Source>,
    /// The layer of an effect at other times.
    pub echoes: Vec<Arc<Layer>>,
    pub(super) index: HashMap<u64, Vid>,
}
impl Ir {
    pub fn push(&mut self, op: Op, ins: &[Vid], u: &[Row], mono: bool, rod: Area) -> Vid {
        let own = match &op {
            Op::Layer(i) => self.layers[*i].hash,
            Op::Input(_) => None,
            op if op.names_files() => None,
            _ => Some(0),
        };
        let hash = own.and_then(|own| {
            let mut h = own.to_le_bytes().to_vec();
            op.hash(&mut h);
            for i in ins {
                h.extend(self.vals[*i].hash?.to_le_bytes())
            }
            h.extend(bytemuck::cast_slice::<f32, u8>(u.as_flattened()));
            h.push(mono as u8);
            Some(hash64(&h, 0x636f_6d70))
        });
        // the same within this graph, also of what has no name outside of it
        let mut h = vec![];
        op.hash(&mut h);
        match &op {
            Op::Layer(i) => h.extend(i.to_le_bytes()),
            Op::Input(e) => h.extend(e.map_or(0, |e| e + 1).to_le_bytes()),
            _ => {}
        }
        ins.iter().for_each(|i| h.extend(i.to_le_bytes()));
        h.extend(bytemuck::cast_slice::<f32, u8>(u.as_flattened()));
        h.push(mono as u8);
        let here = hash64(&h, 0x6865_7265);
        if let Some(i) = self.index.get(&here) {
            return *i;
        }
        self.vals.push(Val { op, ins: ins.to_vec(), u: u.to_vec(), mono, rod, hash });
        self.index.insert(here, self.vals.len() - 1);
        self.vals.len() - 1
    }
    pub fn rod(&self, v: Vid) -> Area {
        self.vals[v].rod
    }
    /// How far around itself a value looks (frame pixels) that does the same wherever a picture lies, and so keeps what lies outside of the frame.
    /// None: it is one of the frame.
    pub fn reach(&self, v: Vid, frame: &Area) -> Option<f64> {
        let px = frame.0[3] / 1080.0;
        match &self.vals[v].op {
            Op::Fx(f, t) => crate::fx::domain(f, *t).map(|r| if r > 0.0 { r as f64 * px + 2.0 } else { 0.0 }),
            Op::Grade(..) => Some(0.0),
            Op::Key(_) | Op::Fill => Some(KEY_REACH * px),
            _ => None,
        }
    }
    /// What is drawn of a value that works on whole frames: the frame, and beyond it what is wanted, as far as it is kept, with what that looks at.
    pub fn drawn(&self, v: Vid, want: Area, frame: Area) -> Area {
        let Some(reach) = self.reach(v, &frame) else { return frame };
        let (w, h) = (frame.0[2], frame.0[3]);
        let inside = |a: &Area| a.is_empty() || a.cut(&frame) == *a;
        let from = self.vals[v].ins.first().map_or(Area::EMPTY, |i| self.rod(*i));
        if inside(&want) && (reach == 0.0 || inside(&from)) || inside(&from.grown(reach, reach).cut(&want.grown(reach, reach))) {
            return frame;
        }
        let a = want.union(&frame).grown(reach, reach).cut(&Area::new(-w, -h, w * 2.0, h * 2.0)).cut(&from.grown(reach, reach).union(&frame));
        // what is halved and halved again lies on the same pixels as in the frame
        let [x0, y0, x1, y1] = a.0.map(|v| v / 16.0);
        Area::new(x0.floor() * 16.0, y0.floor() * 16.0, x1.ceil() * 16.0, y1.ceil() * 16.0)
    }
    /// The region wanted of every value, for a part of `out` over `frame`. None: not needed.
    pub fn regions(&self, out: Vid, frame: Area, part: Area, margin: f64) -> Vec<Option<Area>> {
        let mut want: Vec<Option<Area>> = vec![None; self.vals.len()];
        // beyond this nothing is kept, however far a transform looks
        let (w, h) = (frame.0[2], frame.0[3]);
        let limit = Area::new(-w, -h, w * 2.0, h * 2.0);
        want[out] = Some(part.cut(&self.vals[out].rod));
        for v in (0..=out).rev() {
            let Some(r) = want[v] else { continue };
            let x = &self.vals[v];
            for (k, i) in x.ins.iter().enumerate() {
                let need = match &x.op {
                    Op::Xform(f) => {
                        let mut a = Area::EMPTY;
                        for m in &f.maps {
                            a = a.union(&r.mapped(m).unwrap_or(Area::ALL))
                        }
                        if f.edge != 0 {
                            a = self.vals[*i].rod
                        }
                        a.grown(3.0, 3.0)
                    }
                    Op::Blur(sx, sy) => r.grown((*sx as f64 * 4.0).ceil() + 2.0, (*sy as f64 * 4.0).ceil() + 2.0),
                    Op::Kern(k) => match k.reach {
                        Some(x) => r.grown(x, x),
                        None => self.vals[*i].rod,
                    },
                    // (their pictures as they are, wherever the particles lie)
                    Op::Particles(_) | Op::Space(_) => self.vals[*i].rod.union(&frame),
                    Op::Grow(g) => r.grown(g.abs() as f64 + 2.0, g.abs() as f64 + 2.0),
                    op if op.whole() => self.drawn(v, r, frame),
                    _ => r,
                };
                let _ = k;
                let kept = need.cut(&limit).cut(&self.vals[*i].rod.grown(margin, margin));
                let need = match self.vals[*i].op.whole() {
                    true if self.reach(*i, &frame).is_some() => kept.union(&frame),
                    true => frame,
                    false => kept,
                };
                want[*i] = Some(want[*i].map_or(need, |w| w.union(&need)));
            }
        }
        want
    }
}
